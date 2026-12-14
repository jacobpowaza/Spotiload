use std::sync::Arc;

use serde_json::Value;
use url::Url;

use super::{license_label, Access, Audio, Context, Link, Track};
use crate::{
    error::{Error, Kind, Result},
    tags::{parse_year, Metadata},
    title,
};

/// `(item, optional file)` from a details or download link.
pub fn item(url: &Url) -> Option<(String, Option<String>)> {
    // The URL's path is percent-encoded; query pairs decode, so borrow that machinery.
    let decode = |s: &str| {
        let s = s.replace('+', "%2B");
        url::form_urlencoded::parse(format!("k={s}").as_bytes())
            .next()
            .map(|(_, v)| v.into_owned())
    };
    let mut parts = url.path_segments()?.filter(|s| !s.is_empty());
    if !matches!(parts.next()?, "details" | "download") {
        return None;
    }
    let id = parts.next()?.to_string();
    let file = parts
        .map(|p| decode(p).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("/");
    Some((id, Some(file).filter(|f| !f.is_empty())))
}

fn first(v: &Value) -> String {
    let v = v.as_array().and_then(|a| a.first()).unwrap_or(v);
    v.as_str().unwrap_or_default().trim().to_string()
}

fn rank(name: &str) -> Option<u8> {
    let ext = name.rsplit('.').next()?.to_lowercase();
    ["flac", "wav", "aiff", "aif", "m4a", "mp3", "ogg"]
        .iter()
        .position(|e| *e == ext)
        .map(|p| p as u8)
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

fn duration(v: &Value) -> Option<f64> {
    let s = v.as_str()?;
    s.split(':')
        .try_fold(0.0, |acc, p| Some(acc * 60.0 + p.parse::<f64>().ok()?))
}

async fn metadata(ctx: &Context, id: &str) -> Result<Arc<Value>> {
    let mut cache = ctx.archive_item.lock().await;
    if let Some((cached, data)) = cache.as_ref() {
        if cached == id {
            return Ok(data.clone());
        }
    }
    let data: Value = ctx
        .http
        .get(format!("https://archive.org/metadata/{id}"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    if data["metadata"].is_null() {
        return Err(Error::new(Kind::BadLink, "This archive.org item doesn’t exist."));
    }
    let data = Arc::new(data);
    *cache = Some((id.to_string(), data.clone()));
    Ok(data)
}

/// Items list the same song in several formats; this keeps the best one of each, in track order.
fn songs(data: &Value) -> Vec<&Value> {
    // Derived files name the original they came from, e.g. `song_vbr.mp3` from `song.wav`.
    fn key(v: &Value) -> &str {
        let name = v["name"].as_str().unwrap_or_default();
        stem(v["original"].as_str().filter(|o| rank(o).is_some()).unwrap_or(name))
    }
    let mut best: Vec<&Value> = Vec::new();
    for f in data["files"].as_array().into_iter().flatten() {
        let Some(r) = f["name"].as_str().and_then(rank) else {
            continue;
        };
        // Streaming-only files can't be downloaded.
        if f["private"] == "true" {
            continue;
        }
        match best.iter_mut().find(|b| key(b) == key(f)) {
            Some(b) if rank(b["name"].as_str().unwrap_or_default()) > Some(r) => *b = f,
            Some(_) => {}
            None => best.push(f),
        }
    }
    best.sort_by_key(|f| f["name"].as_str().unwrap_or_default().to_lowercase());
    best
}

fn page(id: &str, file: &Value) -> Url {
    let mut u = Url::parse("https://archive.org/details/").expect("valid base");
    u.path_segments_mut()
        .expect("https URLs have paths")
        .pop_if_empty()
        .push(id)
        .extend(file["name"].as_str().unwrap_or_default().split('/'));
    u
}

fn parts(link: &Link) -> Result<(String, Option<String>)> {
    Url::parse(&link.url)
        .ok()
        .and_then(|u| item(&u))
        .ok_or_else(|| Error::new(Kind::BadLink, "Open an item on archive.org and copy its link."))
}

/// Links to every song in an item.
pub async fn tracks(ctx: &Context, link: &Link) -> Result<Vec<String>> {
    let (id, _) = parts(link)?;
    let data = metadata(ctx, &id).await?;
    let urls: Vec<String> = songs(&data).into_iter().map(|f| page(&id, f).into()).collect();
    if urls.is_empty() {
        return Err(Error::new(Kind::BadLink, "This item has no downloadable audio."));
    }
    Ok(urls)
}

pub async fn inspect(ctx: &Context, link: &Link) -> Result<Track> {
    let (id, wanted) = parts(link)?;
    let data = metadata(ctx, &id).await?;
    let meta = &data["metadata"];
    let songs = songs(&data);
    let file = match &wanted {
        Some(w) => songs
            .iter()
            .find(|f| f["name"].as_str().is_some_and(|n| stem(n) == stem(w))),
        None => songs.first(),
    };
    let Some(&file) = file else {
        return Err(Error::new(Kind::BadLink, "This item has no downloadable audio."));
    };
    let name = file["name"].as_str().unwrap_or_default();
    let display = Some(first(&file["title"]))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| stem(name.rsplit('/').next().unwrap_or(name)).replace('_', " "));
    let mut audio = page(&id, file);
    audio.set_path(&audio.path().replacen("/details/", "/download/", 1));

    let creator = Some(first(&file["artist"]))
        .filter(|a| !a.is_empty())
        .unwrap_or_else(|| first(&meta["creator"]));
    let (artist, title) = title::split(&display, &creator);
    let license = license_label(&first(&meta["licenseurl"]));
    Ok(Track {
        service: link.service,
        label: link.label,
        url: page(&id, file).into(),
        metadata: Metadata {
            title,
            artist,
            album: Some(first(&file["album"]))
                .filter(|a| !a.is_empty())
                .unwrap_or_else(|| first(&meta["title"])),
            genre: Some(first(&file["genre"]))
                .filter(|g| !g.eq_ignore_ascii_case("unknown"))
                .unwrap_or_default(),
            year: parse_year(&first(&meta["date"])).or_else(|| parse_year(&first(&meta["year"]))),
            track: first(&file["track"]).split('/').next().and_then(|t| t.parse().ok()),
        },
        duration: duration(&file["length"]),
        artwork: Some(format!("https://archive.org/services/img/{id}")),
        access: Access::Open,
        note: license.unwrap_or_else(|| "No licence listed".into()),
        audio: Some(Audio::File {
            url: audio,
            ext: name.rsplit('.').next().unwrap_or("mp3").to_lowercase(),
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_links() {
        let p = |s: &str| item(&Url::parse(s).unwrap());
        assert_eq!(p("https://archive.org/details/AA104"), Some(("AA104".into(), None)));
        assert_eq!(
            p("https://archive.org/download/x/CD1/a%20b.mp3"),
            Some(("x".into(), Some("CD1/a b.mp3".into())))
        );
        assert_eq!(p("https://archive.org/about"), None);
    }

    #[test]
    fn durations() {
        assert_eq!(duration(&"3:05".into()), Some(185.0));
        assert_eq!(duration(&"12.5".into()), Some(12.5));
        assert_eq!(duration(&"n/a".into()), None);
    }
}

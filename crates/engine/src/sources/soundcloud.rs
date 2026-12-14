use std::{collections::HashMap, path::Path};

use serde_json::Value;
use tokio::sync::Mutex;
use url::Url;

use super::{identify, license_label, save_segments, Access, Audio, Context, Link, Track, MAX_TRACKS, RESERVED};
use crate::{
    error::{Error, Kind, Result},
    tags::{parse_year, Metadata},
    title,
};

const API: &str = "https://api-v2.soundcloud.com";

/// The public identifier SoundCloud's web player sends with every request.
#[derive(Default)]
pub struct ClientId(Mutex<Option<String>>);

impl ClientId {
    async fn get(&self, http: &reqwest::Client, refresh: bool) -> Result<String> {
        let mut cached = self.0.lock().await;
        if let (Some(id), false) = (cached.as_ref(), refresh) {
            return Ok(id.clone());
        }
        let page = http
            .get("https://soundcloud.com/")
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        let scripts: Vec<&str> = page
            .split('"')
            .filter(|s| s.starts_with("https://a-v2.sndcdn.com/assets/") && s.ends_with(".js"))
            .collect();
        for script in scripts.iter().rev() {
            let js = http.get(*script).send().await?.text().await?;
            if let Some(id) = find_id(&js) {
                *cached = Some(id.clone());
                return Ok(id);
            }
        }
        Err(Error::attach(
            "SoundCloud changed something and downloads aren’t working. You can add your own file.",
        ))
    }

    /// GETs an API URL, refreshing the identifier once if it has rotated.
    async fn json(&self, http: &reqwest::Client, url: &str, query: &[(&str, &str)]) -> Result<reqwest::Response> {
        for refresh in [false, true] {
            let id = self.get(http, refresh).await?;
            let res = http.get(url).query(query).query(&[("client_id", &id)]).send().await?;
            if res.status().as_u16() != 401 {
                return Ok(res);
            }
        }
        Err(Error::attach(
            "SoundCloud declined the request. You can add your own file.",
        ))
    }
}

fn find_id(js: &str) -> Option<String> {
    js.match_indices("client_id").find_map(|(i, m)| {
        let rest = js[i + m.len()..].trim_start_matches([':', '=', '"', ' ']);
        let id: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        (id.len() == 32).then_some(id)
    })
}

/// Share links (on.soundcloud.com) redirect to the real page.
pub async fn follow(ctx: &Context, link: &Link) -> Result<Link> {
    identify(ctx.http.get(&link.url).send().await?.url().as_str())
}

async fn resolve(ctx: &Context, link: &Link) -> Result<(Url, Value)> {
    let link = if link.url.contains("on.soundcloud.com") {
        follow(ctx, link).await?
    } else {
        link.clone()
    };
    let mut page = Url::parse(&link.url).map_err(Error::internal)?;
    // Keep private-share tokens in the path, drop tracking parameters.
    page.set_query(None);
    page.set_fragment(None);
    let res = ctx
        .client_id
        .json(&ctx.http, &format!("{API}/resolve"), &[("url", page.as_str())])
        .await?;
    if matches!(res.status().as_u16(), 403 | 404) {
        return Err(Error::new(Kind::BadLink, "This is private, removed, or doesn’t exist."));
    }
    Ok((page, res.error_for_status()?.json().await?))
}

/// Links to every track in a set.
pub async fn tracks(ctx: &Context, link: &Link) -> Result<Vec<String>> {
    let (_, set) = resolve(ctx, link).await?;
    let all = set["tracks"]
        .as_array()
        .ok_or_else(|| Error::new(Kind::BadLink, "This set is empty or unavailable."))?;
    // Only the first few tracks arrive complete; the rest are bare IDs to look up.
    let order: Vec<u64> = all
        .iter()
        .filter_map(|t| t["id"].as_u64())
        .take(MAX_TRACKS * 2)
        .collect();
    let mut found: HashMap<u64, String> = HashMap::new();
    let mut keep = |t: &Value| {
        if let (Some(id), Some(url)) = (t["id"].as_u64(), t["permalink_url"].as_str()) {
            found.insert(id, url.to_string());
        }
    };
    all.iter().for_each(&mut keep);
    let missing: Vec<String> = all
        .iter()
        .filter(|t| t["permalink_url"].is_null())
        .filter_map(|t| Some(t["id"].as_u64()?.to_string()))
        .collect();
    for ids in missing.chunks(50) {
        let res = ctx
            .client_id
            .json(&ctx.http, &format!("{API}/tracks"), &[("ids", &ids.join(","))])
            .await?;
        let page: Value = res.error_for_status()?.json().await?;
        page.as_array().into_iter().flatten().for_each(&mut keep);
    }
    let urls: Vec<String> = order.iter().filter_map(|id| found.remove(id)).collect();
    if urls.is_empty() {
        return Err(Error::new(Kind::BadLink, "This set is empty or unavailable."));
    }
    Ok(urls)
}

pub async fn inspect(ctx: &Context, link: &Link) -> Result<Track> {
    let (page, t) = resolve(ctx, link).await?;
    if t["kind"] != "track" {
        return Err(Error::new(Kind::BadLink, "That link isn’t a track."));
    }

    let s = |v: &Value| v.as_str().unwrap_or_default().trim().to_string();
    let publisher = &t["publisher_metadata"];
    let (guessed_artist, title) = title::split(&s(&t["title"]), &s(&t["user"]["username"]));
    let artist = Some(s(&publisher["artist"]))
        .filter(|a| !a.is_empty())
        .unwrap_or(guessed_artist);
    let year = ["release_date", "display_date", "created_at"]
        .iter()
        .find_map(|k| parse_year(t[*k].as_str()?));

    let stream = pick_stream(&t);
    let license = license_label(t["license"].as_str().unwrap_or_default());
    let creator_allows = t["downloadable"] == true;
    let (access, note) = match (&stream, license, creator_allows) {
        (None, ..) => (
            Access::Attach,
            "SoundCloud only offers a protected stream or a preview of this track.".to_string(),
        ),
        (_, Some(l), _) => (Access::Open, l),
        (_, _, true) => (Access::Open, "Downloads enabled by the artist".into()),
        _ => (Access::Open, RESERVED.into()),
    };
    let artwork = t["artwork_url"]
        .as_str()
        .or_else(|| t["user"]["avatar_url"].as_str())
        .map(|a| a.replace("-large.", "-t500x500."));

    Ok(Track {
        service: link.service,
        label: link.label,
        url: page.into(),
        metadata: Metadata {
            title,
            artist,
            album: s(&publisher["album_title"]),
            genre: s(&t["genre"]),
            year,
            track: None,
        },
        duration: t["full_duration"]
            .as_f64()
            .or_else(|| t["duration"].as_f64())
            .map(|ms| ms / 1000.0),
        artwork,
        access,
        note,
        audio: stream.map(|url| Audio::SoundcloudStream { url }),
    })
}

/// The best unencrypted, full-length AAC stream. Encrypted (DRM) and snippet streams are never used.
fn pick_stream(t: &Value) -> Option<String> {
    if matches!(t["policy"].as_str(), Some("BLOCK" | "SNIP")) {
        return None;
    }
    let best = t["media"]["transcodings"]
        .as_array()?
        .iter()
        .filter(|x| {
            x["snipped"] != true
                && x["format"]["protocol"] == "hls"
                && x["format"]["mime_type"]
                    .as_str()
                    .is_some_and(|m| m.starts_with("audio/mp4"))
        })
        .max_by_key(|x| {
            let digits: String = x["preset"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .filter(char::is_ascii_digit)
                .collect();
            digits.parse::<u32>().unwrap_or(0)
        })?;
    let url = Url::parse_with_params(
        best["url"].as_str()?,
        t["track_authorization"].as_str().map(|a| ("track_authorization", a)),
    );
    Some(url.ok()?.into())
}

pub async fn download(ctx: &Context, stream: &str, path: &Path, progress: &(dyn Fn(f32) + Send + Sync)) -> Result<()> {
    let res: Value = ctx
        .client_id
        .json(&ctx.http, stream, &[])
        .await?
        .error_for_status()?
        .json()
        .await?;
    let playlist = res["url"]
        .as_str()
        .ok_or_else(|| Error::attach("SoundCloud isn’t offering this track’s audio right now."))?;
    let base = Url::parse(playlist).map_err(Error::internal)?;
    let body = ctx
        .http
        .get(base.clone())
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let urls = parse_playlist(&base, &body)?;
    save_segments(&ctx.http, urls, path, progress).await
}

fn parse_playlist(base: &Url, body: &str) -> Result<Vec<Url>> {
    let mut urls = Vec::new();
    for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if line.starts_with("#EXT-X-KEY") && !line.contains("METHOD=NONE") {
            return Err(Error::attach(
                "This track’s audio is protected, so it can’t be downloaded.",
            ));
        }
        let target = match line.strip_prefix("#EXT-X-MAP:") {
            Some(attrs) => attrs.split("URI=\"").nth(1).and_then(|r| r.split('"').next()),
            None if line.starts_with('#') => None,
            None => Some(line),
        };
        if let Some(t) = target {
            urls.push(base.join(t).map_err(Error::internal)?);
        }
    }
    if urls.is_empty() {
        return Err(Error::attach("SoundCloud isn’t offering this track’s audio right now."));
    }
    Ok(urls)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist() {
        let base = Url::parse("https://x.test/a/list.m3u8").unwrap();
        let ok = parse_playlist(
            &base,
            "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4?a=1\"\n#EXTINF:10,\ndata0.m4s\n",
        )
        .unwrap();
        assert_eq!(
            ok.iter().map(Url::as_str).collect::<Vec<_>>(),
            ["https://x.test/a/init.mp4?a=1", "https://x.test/a/data0.m4s"]
        );
        let locked = parse_playlist(&base, "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"k\"\nd.m4s").unwrap_err();
        assert_eq!(locked.kind, Kind::Attach);
    }

    #[test]
    fn never_picks_encrypted_or_snipped() {
        let t = serde_json::json!({"policy":"ALLOW","track_authorization":"t","media":{"transcodings":[
            {"url":"https://a.test/enc","preset":"aac_256k","snipped":false,"format":{"protocol":"ctr-encrypted-hls","mime_type":"audio/mp4"}},
            {"url":"https://a.test/snip","preset":"aac_256k","snipped":true,"format":{"protocol":"hls","mime_type":"audio/mp4"}},
            {"url":"https://a.test/96","preset":"aac_96k","snipped":false,"format":{"protocol":"hls","mime_type":"audio/mp4"}},
            {"url":"https://a.test/160","preset":"aac_160k","snipped":false,"format":{"protocol":"hls","mime_type":"audio/mp4"}}]}});
        assert_eq!(pick_stream(&t).unwrap(), "https://a.test/160?track_authorization=t");
    }

    #[test]
    fn client_id() {
        assert_eq!(
            find_id(r#"a,client_id:"wxLlZcas4jKNLlZmdZi1Ujsn5eqAoikV",b"#)
                .unwrap()
                .len(),
            32
        );
        assert!(find_id(r#"client_id:e.id"#).is_none());
    }
}

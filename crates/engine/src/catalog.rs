//! Public catalogue lookups: fills in album details and finds cover art.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    error::Result,
    tags::{parse_year, Metadata},
    title::similarity,
};

#[derive(Debug, Clone, Serialize)]
pub struct Match {
    pub metadata: Metadata,
    pub artwork: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Cover {
    pub thumb: String,
    pub full: String,
    pub title: String,
    pub subtitle: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct ItunesItem {
    track_name: String,
    artist_name: String,
    collection_name: String,
    primary_genre_name: String,
    release_date: String,
    track_number: Option<u32>,
    track_time_millis: Option<f64>,
    artwork_url100: Option<String>,
}

#[derive(Deserialize)]
struct ItunesPage {
    results: Vec<ItunesItem>,
}

async fn itunes(http: &reqwest::Client, term: &str, entity: &str, limit: u32) -> Result<Vec<ItunesItem>> {
    let page: ItunesPage = http
        .get("https://itunes.apple.com/search")
        .query(&[
            ("term", term),
            ("media", "music"),
            ("entity", entity),
            ("limit", &limit.to_string()),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(page.results)
}

/// Finds the catalogue entry for a song, or `None` unless the match is convincing:
/// wrong metadata is worse than missing metadata.
pub async fn lookup(http: &reqwest::Client, title: &str, artist: &str, duration: Option<f64>) -> Result<Option<Match>> {
    if title.trim().is_empty() {
        return Ok(None);
    }
    match itunes(http, &format!("{artist} {title}"), "song", 15).await {
        Ok(items) => Ok(best(items, |i| {
            score(
                (&i.track_name, &i.artist_name),
                (title, artist),
                duration,
                i.track_time_millis.map(|ms| ms / 1000.0),
            )
        })
        .map(|i| Match {
            artwork: i.artwork_url100.as_deref().map(itunes_artwork),
            metadata: Metadata {
                title: i.track_name,
                artist: i.artist_name,
                album: album_name(&i.collection_name),
                genre: i.primary_genre_name,
                year: parse_year(&i.release_date),
                track: i.track_number,
            },
        })),
        // iTunes allows about 20 searches a minute, which a bulk run uses up quickly.
        Err(_) => deezer_lookup(http, title, artist, duration).await,
    }
}

fn album_name(s: &str) -> String {
    s.trim_end_matches(" - Single").trim_end_matches(" - EP").to_string()
}

fn best<T>(items: Vec<T>, score: impl Fn(&T) -> Option<f32>) -> Option<T> {
    items
        .into_iter()
        .filter_map(|i| score(&i).map(|s| (s, i)))
        // `max_by` keeps the last of equals; reversing keeps the service's own ranking.
        .rev()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, i)| i)
}

/// `None` unless it is convincingly the same recording.
fn score(found: (&str, &str), wanted: (&str, &str), duration: Option<f64>, found_duration: Option<f64>) -> Option<f32> {
    let (t, a) = (similarity(found.0, wanted.0), similarity(found.1, wanted.1));
    if t < 0.6 || a < 0.5 {
        return None;
    }
    let time = match (duration, found_duration) {
        (Some(d), Some(f)) => match (d - f).abs() {
            x if x < 3.0 => 0.3,
            x if x < 15.0 => 0.1,
            x if x > 60.0 => return None,
            _ => 0.0,
        },
        _ => 0.0,
    };
    Some(t + a + time)
}

async fn deezer_get(http: &reqwest::Client, path: &str, query: &[(&str, &str)]) -> Result<Value> {
    Ok(http
        .get(format!("https://api.deezer.com/{path}"))
        .query(query)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

async fn deezer_lookup(
    http: &reqwest::Client,
    title: &str,
    artist: &str,
    duration: Option<f64>,
) -> Result<Option<Match>> {
    let page = deezer_get(http, "search", &[("q", &format!("{artist} {title}")), ("limit", "15")]).await?;
    let items = page["data"].as_array().cloned().unwrap_or_default();
    let name = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let found = best(items, |i| {
        score(
            (&name(&i["title"]), &name(&i["artist"]["name"])),
            (title, artist),
            duration,
            i["duration"].as_f64(),
        )
    });
    let Some(i) = found else { return Ok(None) };
    // Track number, year and genre need a second look; they're optional, so failures don't matter.
    let (track, album) = tokio::join!(
        async {
            deezer_get(http, &format!("track/{}", i["id"]), &[])
                .await
                .unwrap_or_default()
        },
        async {
            deezer_get(http, &format!("album/{}", i["album"]["id"]), &[])
                .await
                .unwrap_or_default()
        },
    );
    Ok(Some(Match {
        artwork: text(&i["album"]["cover_xl"]),
        metadata: Metadata {
            title: name(&i["title"]),
            artist: name(&i["artist"]["name"]),
            album: album_name(&name(&i["album"]["title"])),
            genre: name(&album["genres"]["data"][0]["name"]),
            year: parse_year(&name(&album["release_date"])),
            track: track["track_position"].as_u64().map(|n| n as u32),
        },
    }))
}

fn itunes_artwork(url: &str) -> String {
    url.replace("100x100bb", "1200x1200bb")
}

/// Official album art, from iTunes and then Deezer.
pub async fn albums(http: &reqwest::Client, query: &str) -> Result<Vec<Cover>> {
    let (apple, deezer) = tokio::join!(itunes(http, query, "album", 24), deezer(http, query));
    // The services fail independently; only report an error when neither answered.
    if let (Err(e), Err(_)) = (&apple, &deezer) {
        return Err(e.clone());
    }
    let apple = apple.unwrap_or_default().into_iter().filter_map(|i| {
        let art = i.artwork_url100?;
        Some(Cover {
            thumb: art.replace("100x100bb", "300x300bb"),
            full: itunes_artwork(&art),
            title: i.collection_name,
            subtitle: i.artist_name,
        })
    });
    let mut seen = std::collections::HashSet::new();
    Ok(apple
        .chain(deezer.unwrap_or_default())
        .filter(|c| seen.insert((c.title.to_lowercase(), c.subtitle.to_lowercase())))
        .collect())
}

/// Square pictures from anywhere on the web, through Bing: Google answers only full browsers.
/// `page` counts from zero.
pub async fn images(http: &reqwest::Client, query: &str, page: u32) -> Result<Vec<Cover>> {
    const PAGE: u32 = 35;
    let html = http
        .get("https://www.bing.com/images/async")
        .query(&[
            ("q", query),
            ("qft", "+filterui:aspect-square"),
            ("first", &(page * PAGE).to_string()),
            ("count", &PAGE.to_string()),
        ])
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(parse_images(&html))
}

/// Each result carries its details as JSON in an attribute, followed by its size as text.
fn parse_images(html: &str) -> Vec<Cover> {
    let mut seen = std::collections::HashSet::new();
    html.split("class=\"iusc\"")
        .skip(1)
        .filter_map(|part| {
            let json = part.split_once(" m=\"")?.1.split_once('"')?.0;
            let v: Value = serde_json::from_str(&unescape(json)).ok()?;
            let size = part
                .split_once("class=\"nowrap\">")
                .and_then(|(_, rest)| dimensions(rest.split_once('<')?.0));
            // The filter lets some through that would lose a lot when cropped.
            if size.is_some_and(|(w, h)| w.abs_diff(h) * 10 > w.max(h)) {
                return None;
            }
            let site = text(&v["purl"])
                .and_then(|u| {
                    Some(
                        url::Url::parse(&u)
                            .ok()?
                            .host_str()?
                            .trim_start_matches("www.")
                            .to_string(),
                    )
                })
                .unwrap_or_default();
            Some(Cover {
                thumb: text(&v["turl"])?,
                full: text(&v["murl"])?,
                // Matching words are wrapped in private-use characters.
                title: text(&v["t"])?.replace(['\u{e000}', '\u{e001}'], ""),
                subtitle: match size {
                    Some((w, h)) => format!("{w} × {h} · {site}"),
                    None => site,
                },
            })
        })
        .filter(|c| seen.insert(c.full.clone()))
        .collect()
}

fn dimensions(s: &str) -> Option<(u32, u32)> {
    let s = unescape(s);
    let (w, h) = s.split_once('×')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

fn unescape(s: &str) -> String {
    [
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&#215;", "×"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&amp;", "&"),
    ]
    .iter()
    .fold(s.to_string(), |s, (from, to)| s.replace(from, to))
}

async fn deezer(http: &reqwest::Client, query: &str) -> Result<Vec<Cover>> {
    let page = deezer_get(http, "search/album", &[("q", query), ("limit", "18")]).await?;
    Ok(list(&page["data"], |v| {
        Some(Cover {
            thumb: text(&v["cover_medium"])?,
            full: text(&v["cover_xl"])?,
            title: text(&v["title"])?,
            subtitle: text(&v["artist"]["name"]).unwrap_or_default(),
        })
    }))
}

fn list<T>(v: &Value, f: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    v.as_array().into_iter().flatten().filter_map(f).collect()
}

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_square_images() {
        let item = |url: &str, size: &str| {
            format!(
                r#"<a class="iusc" style="" m="{{&quot;purl&quot;:&quot;https://www.a.test/x&quot;,&quot;murl&quot;:&quot;{url}&quot;,&quot;turl&quot;:&quot;https://t.test/1?id=1&amp;pid=2&quot;,&quot;t&quot;:&quot;12\&quot; LP&quot;}}"></a><span class="nowrap">{size}</span>"#
            )
        };
        let page = [
            item("https://a.test/1.jpg", "1000&#215;1000"),
            item("https://a.test/1.jpg", "1000&#215;1000"),
            item("https://a.test/2.jpg", "1600&#215;900"),
            r#"<a class="iusc" m="{broken"></a>"#.into(),
        ]
        .concat();
        let found = parse_images(&page);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "12\" LP");
        assert_eq!(found[0].thumb, "https://t.test/1?id=1&pid=2");
        assert_eq!(found[0].subtitle, "1000 × 1000 · a.test");
        assert!(parse_images("<html></html>").is_empty());
    }

    /// Needs the network: `cargo test -p engine -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn finds_images_on_the_web() {
        let http = reqwest::Client::new();
        let first = images(&http, "sayso says che alternative cover", 0).await.unwrap();
        let second = images(&http, "sayso says che alternative cover", 1).await.unwrap();
        assert!(first.len() > 20, "{}", first.len());
        assert!(second.iter().any(|c| first.iter().all(|f| f.full != c.full)));
    }

    /// Needs the network: `cargo test -p engine -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn deezer_fills_every_field() {
        let m = deezer_lookup(&reqwest::Client::new(), "The Village", "New Order", Some(277.0))
            .await
            .unwrap()
            .unwrap();
        assert!(m.metadata.year.is_some() && m.metadata.track.is_some(), "{m:?}");
        assert!(!m.metadata.genre.is_empty() && m.artwork.is_some(), "{m:?}");
        let none = deezer_lookup(&reqwest::Client::new(), "qwzx plonk", "nobody", None)
            .await
            .unwrap();
        assert!(none.is_none());
    }
}

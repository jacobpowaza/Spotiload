use serde_json::Value;
use url::Url;

use super::{license_label, Access, Audio, Context, Link, Track, RESERVED};
use crate::{
    error::{Error, Kind, Result},
    tags::{parse_year, Metadata},
    title,
};

const API: &str = "https://api.audius.co/v1";
const APP: (&str, &str) = ("app_name", "spotiload");

/// Links to every track in a playlist or album.
pub async fn tracks(ctx: &Context, link: &Link) -> Result<Vec<String>> {
    let missing = || Error::new(Kind::BadLink, "This playlist is empty or unavailable.");
    let res = ctx
        .http
        .get(format!("{API}/resolve"))
        .query(&[("url", link.url.as_str()), APP])
        .send()
        .await?;
    if res.status().as_u16() == 404 {
        return Err(missing());
    }
    let body: Value = res.error_for_status()?.json().await?;
    let data = &body["data"];
    let id = data[0]["id"]
        .as_str()
        .or_else(|| data["id"].as_str())
        .ok_or_else(missing)?;
    let res = ctx
        .http
        .get(format!("{API}/playlists/{id}/tracks"))
        .query(&[APP])
        .send()
        .await?;
    let body: Value = res.error_for_status()?.json().await?;
    let urls: Vec<String> = body["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| Some(format!("https://audius.co{}", t["permalink"].as_str()?)))
        .collect();
    if urls.is_empty() {
        Err(missing())
    } else {
        Ok(urls)
    }
}

pub async fn inspect(http: &reqwest::Client, link: &Link) -> Result<Track> {
    let res = http
        .get(format!("{API}/resolve"))
        .query(&[("url", link.url.as_str()), APP])
        .send()
        .await?;
    if res.status().as_u16() == 404 {
        return Err(Error::new(Kind::BadLink, "This track doesn’t exist on Audius."));
    }
    let body: Value = res.error_for_status()?.json().await?;
    let t = &body["data"];
    let (Some(id), Some(raw_title)) = (t["id"].as_str(), t["title"].as_str()) else {
        return Err(Error::new(Kind::BadLink, "Open a single track and copy its link."));
    };

    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let (artist, title) = title::split(raw_title, &s(&t["user"]["name"]));
    let downloadable = t["is_downloadable"] == true && t["is_download_gated"] != true;
    let (access, note) = if t["is_stream_gated"] == true {
        (Access::Attach, "The artist limits who can play this track.".to_string())
    } else if let Some(l) = license_label(&s(&t["license"])) {
        (Access::Open, l)
    } else if downloadable {
        (Access::Open, "Downloads enabled by the artist".into())
    } else {
        (Access::Open, RESERVED.into())
    };
    let url = Url::parse_with_params(&format!("{API}/tracks/{id}/stream"), [APP]).map_err(Error::internal)?;
    Ok(Track {
        service: link.service,
        label: link.label,
        url: link.url.clone(),
        metadata: Metadata {
            title,
            artist,
            genre: s(&t["genre"]),
            year: parse_year(&s(&t["release_date"])),
            ..Default::default()
        },
        duration: t["duration"].as_f64(),
        artwork: t["artwork"]["1000x1000"].as_str().map(String::from),
        access,
        note,
        audio: (access != Access::Attach).then(|| Audio::File { url, ext: "mp3".into() }),
    })
}

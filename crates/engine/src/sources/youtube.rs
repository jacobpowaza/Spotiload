//! YouTube supplies details only. Its servers refuse audio to clients that don't pass
//! YouTube's own attestation check, and this app doesn't try to get around that.

use serde::Deserialize;
use url::Url;

use super::{Access, Link, Track};
use crate::{
    error::{Error, Kind, Result},
    tags::Metadata,
    title,
};

pub fn video_id(url: &Url) -> Option<String> {
    let mut path = url.path_segments()?;
    let id = if url.host_str()? == "youtu.be" {
        path.next()?.to_string()
    } else {
        match path.next()? {
            "watch" => url.query_pairs().find(|(k, _)| k == "v")?.1.into_owned(),
            "shorts" | "live" | "embed" | "v" => path.next()?.to_string(),
            _ => return None,
        }
    };
    (id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then_some(id)
}

#[derive(Deserialize)]
struct Oembed {
    title: String,
    author_name: String,
}

pub async fn inspect(http: &reqwest::Client, link: &Link) -> Result<Track> {
    let res = http
        .get("https://www.youtube.com/oembed")
        .query(&[("format", "json"), ("url", &link.url)])
        .send()
        .await?;
    if matches!(res.status().as_u16(), 400..=404) {
        return Err(Error::new(
            Kind::BadLink,
            "This video is private, removed, or doesn’t exist.",
        ));
    }
    let info: Oembed = res.error_for_status()?.json().await?;
    let id = link.url.rsplit('=').next().unwrap_or_default();
    let (artist, title) = title::split(&info.title, &info.author_name);
    Ok(Track {
        service: link.service,
        label: link.label,
        url: link.url.clone(),
        metadata: Metadata {
            title,
            artist,
            ..Default::default()
        },
        duration: None,
        artwork: Some(best_thumbnail(http, id).await),
        access: Access::Attach,
        note: "YouTube doesn’t let apps download audio. Add your own file and we’ll do the rest.".into(),
        audio: None,
    })
}

/// Older videos have no full-resolution thumbnail.
async fn best_thumbnail(http: &reqwest::Client, id: &str) -> String {
    let max = format!("https://i.ytimg.com/vi/{id}/maxresdefault.jpg");
    match http.head(&max).send().await {
        Ok(r) if r.status().is_success() => max,
        _ => format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
    }
}

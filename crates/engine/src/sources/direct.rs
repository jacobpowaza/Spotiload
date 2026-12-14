use url::Url;

use super::{Access, Audio, Link, Track};
use crate::{
    error::{Error, Kind, Result},
    tags::Metadata,
    title,
};

const EXTENSIONS: &[&str] = &["mp3", "m4a", "mp4", "aac", "flac", "wav", "aif", "aiff", "ogg", "oga"];

fn extension(content_type: &str, url: &Url) -> Option<String> {
    let mime = content_type.split(';').next().unwrap_or_default().trim().to_lowercase();
    let from_mime = match mime.as_str() {
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => "m4a",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => "wav",
        "audio/ogg" | "application/ogg" => "ogg",
        "audio/aac" | "audio/aacp" => "aac",
        "audio/aiff" | "audio/x-aiff" => "aiff",
        _ => "",
    };
    if !from_mime.is_empty() {
        return Some(from_mime.into());
    }
    // Some hosts serve audio as a generic download; a web page is never audio whatever its name.
    let ext = url.path().rsplit_once('.')?.1.to_lowercase();
    (EXTENSIONS.contains(&ext.as_str()) && !mime.starts_with("text/")).then_some(ext)
}

pub async fn inspect(http: &reqwest::Client, link: &Link) -> Result<Track> {
    // GET rather than HEAD, which many file hosts reject. The body isn't read.
    let res = http.get(&link.url).send().await?.error_for_status()?;
    let url = res.url().clone();
    let content_type = res
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let ext = extension(content_type, &url).ok_or_else(|| {
        Error::new(
            Kind::BadLink,
            "There’s no audio file at this link. Try SoundCloud, Audius, archive.org or a direct link to a file.",
        )
    })?;
    let name = url.path_segments().and_then(|mut s| s.next_back()).unwrap_or_default();
    let name = url::form_urlencoded::parse(format!("k={}", name.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    let stem = name
        .rsplit_once('.')
        .map_or(name.as_str(), |(s, _)| s)
        .replace('_', " ");
    let (artist, title) = title::split(&stem, "");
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
        artwork: None,
        access: Access::Open,
        note: format!("From {}", url.host_str().unwrap_or("the web")),
        audio: Some(Audio::File { url, ext }),
    })
}

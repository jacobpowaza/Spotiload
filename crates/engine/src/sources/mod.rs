//! Each source turns a link into a [`Track`] and, where the service permits it, audio.

mod archive;
mod audius;
mod direct;
mod soundcloud;
mod youtube;

use std::path::{Path, PathBuf};

use futures_util::{StreamExt, TryStreamExt};
use serde::Serialize;
use tokio::io::AsyncWriteExt;
use url::Url;

use crate::{
    error::{Error, Kind, Result},
    tags::Metadata,
};

/// Connection state shared by every source.
#[derive(Default)]
pub struct Context {
    pub http: reqwest::Client,
    client_id: soundcloud::ClientId,
    /// The last archive.org item, since a whole album's tracks are opened one after another.
    archive_item: tokio::sync::Mutex<Option<(String, std::sync::Arc<serde_json::Value>)>>,
}

impl Context {
    pub fn new(http: reqwest::Client) -> Self {
        Self {
            http,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    Youtube,
    Soundcloud,
    Archive,
    Audius,
    Direct,
}

#[derive(Debug, Clone, Serialize)]
pub struct Link {
    pub service: Service,
    pub label: &'static str,
    pub url: String,
    /// False when the service only supplies details and the user must bring the audio.
    pub has_audio: bool,
    /// The link names a set or playlist rather than one track.
    pub collection: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// The service plays the full track to anyone.
    Open,
    /// Not available from the service; the user attaches a file.
    Attach,
}

#[derive(Debug, Clone, Serialize)]
pub struct Track {
    pub service: Service,
    pub label: &'static str,
    pub url: String,
    pub metadata: Metadata,
    pub duration: Option<f64>,
    pub artwork: Option<String>,
    pub access: Access,
    /// Human-readable licence or availability note.
    pub note: String,
    #[serde(skip)]
    pub audio: Option<Audio>,
}

/// How to fetch the audio.
#[derive(Debug, Clone)]
pub enum Audio {
    File { url: Url, ext: String },
    SoundcloudStream { url: String },
}

pub fn identify(input: &str) -> Result<Link> {
    let bad = || Error::new(Kind::BadLink, "That doesn’t look like a link.");
    let input = input.trim();
    let with_scheme = if input.contains("://") {
        input.to_string()
    } else {
        format!("https://{input}")
    };
    let mut url = Url::parse(&with_scheme).map_err(|_| bad())?;
    let host = url
        .host_str()
        .unwrap_or_default()
        .trim_start_matches("www.")
        .to_lowercase();
    if !matches!(url.scheme(), "http" | "https") || !host.contains('.') || input.contains(char::is_whitespace) {
        return Err(bad());
    }
    let link = |service, label, url: String, has_audio| {
        Ok(Link {
            service,
            label,
            url,
            has_audio,
            collection: false,
        })
    };
    let set = |service, label, url: String| {
        Ok(Link {
            service,
            label,
            url,
            has_audio: true,
            collection: true,
        })
    };

    match host.as_str() {
        "youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtu.be" | "youtube-nocookie.com" => {
            let id = youtube::video_id(&url).ok_or_else(|| {
                Error::new(
                    Kind::BadLink,
                    "Open a single video and copy its link. Channels and playlists aren’t supported.",
                )
            })?;
            link(
                Service::Youtube,
                "YouTube",
                format!("https://www.youtube.com/watch?v={id}"),
                false,
            )
        }
        "soundcloud.com" | "m.soundcloud.com" | "on.soundcloud.com" => {
            if host != "on.soundcloud.com" {
                let _ = url.set_host(Some("soundcloud.com"));
                let parts: Vec<_> = url
                    .path_segments()
                    .into_iter()
                    .flatten()
                    .filter(|s| !s.is_empty())
                    .collect();
                match parts[..] {
                    [_, "sets", _, ..] => return set(Service::Soundcloud, "SoundCloud set", url.into()),
                    [] | [_] | [_, "sets" | "tracks" | "albums" | "likes" | "reposts" | "popular-tracks"] => {
                        return Err(Error::new(
                            Kind::BadLink,
                            "Copy the link to a track or a set. Whole profiles aren’t supported.",
                        ));
                    }
                    _ => {}
                }
            }
            link(Service::Soundcloud, "SoundCloud", url.into(), true)
        }
        "archive.org" => match archive::item(&url) {
            None => Err(Error::new(
                Kind::BadLink,
                "Open an item on archive.org and copy its link.",
            )),
            Some((_, None)) => set(Service::Archive, "Internet Archive", url.into()),
            Some(_) => link(Service::Archive, "Internet Archive", url.into(), true),
        },
        "audius.co" if url.path().contains("/playlist/") || url.path().contains("/album/") => {
            set(Service::Audius, "Audius playlist", url.into())
        }
        "audius.co" => link(Service::Audius, "Audius", url.into(), true),
        "spotify.com" | "open.spotify.com" | "spotify.link" => Err(Error::new(
            Kind::BadLink,
            "Spotify links are already in Spotify. Paste a link to audio you have from somewhere else.",
        )),
        _ => link(Service::Direct, "Web audio", url.into(), true),
    }
}

/// Most songs taken from one paste, which keeps memory and the services' patience in bounds.
pub const MAX_TRACKS: usize = 100;

#[derive(Debug, Clone, Serialize)]
pub struct Expanded {
    /// One link per song, in order, without duplicates.
    pub links: Vec<Link>,
    /// Links that couldn't be used, with the reason.
    pub problems: Vec<Problem>,
    /// Songs left out because of [`MAX_TRACKS`].
    pub dropped: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Problem {
    pub url: String,
    pub error: Error,
}

/// Finds every link in pasted text and replaces sets and playlists with their tracks.
pub async fn expand(ctx: &Context, text: &str) -> Result<Expanded> {
    let (mut links, mut problems) = (Vec::new(), Vec::new());
    for word in words(text) {
        let found = match identify(word) {
            Ok(l) if l.collection => match l.service {
                Service::Soundcloud => soundcloud::tracks(ctx, &l).await,
                Service::Archive => archive::tracks(ctx, &l).await,
                _ => audius::tracks(ctx, &l).await,
            },
            // A short share link only reveals whether it's a set once it is followed.
            Ok(l) if l.url.contains("on.soundcloud.com") => match soundcloud::follow(ctx, &l).await {
                Ok(l) if l.collection => soundcloud::tracks(ctx, &l).await,
                other => other.map(|l| vec![l.url]),
            },
            other => other.map(|l| vec![l.url]),
        };
        match found {
            Ok(urls) => links.extend(urls.iter().filter_map(|u| identify(u).ok())),
            Err(error) => problems.push(Problem {
                url: word.to_string(),
                error,
            }),
        }
    }
    let mut seen = std::collections::HashSet::new();
    links.retain(|l| seen.insert(l.url.clone()));
    let dropped = links.len().saturating_sub(MAX_TRACKS);
    links.truncate(MAX_TRACKS);
    Ok(Expanded {
        links,
        problems,
        dropped,
    })
}

/// Pasted lists are separated by lines, spaces or commas, often with titles mixed in.
fn words(text: &str) -> Vec<&str> {
    let all: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
        .flat_map(|w| {
            w.split(",http").enumerate().map(move |(i, part)| {
                if i == 0 {
                    part
                } else {
                    // Re-attach the `http` the split consumed.
                    let at = part.as_ptr() as usize - w.as_ptr() as usize - 4;
                    &w[at..at + 4 + part.len()]
                }
            })
        })
        .map(|w| w.trim_matches([',', ';', '(', ')', '[', ']']))
        .filter(|w| !w.is_empty())
        .collect();
    match all.iter().any(|w| w.contains("://")) {
        true => all.into_iter().filter(|w| w.contains("://")).collect(),
        false => all,
    }
}

pub async fn inspect(ctx: &Context, link: &Link) -> Result<Track> {
    match link.service {
        Service::Youtube => youtube::inspect(&ctx.http, link).await,
        Service::Soundcloud => soundcloud::inspect(ctx, link).await,
        Service::Archive => archive::inspect(ctx, link).await,
        Service::Audius => audius::inspect(&ctx.http, link).await,
        Service::Direct => direct::inspect(&ctx.http, link).await,
    }
}

/// Downloads into `dir` and returns the file path.
pub async fn download(
    ctx: &Context,
    audio: &Audio,
    dir: &Path,
    progress: &(dyn Fn(f32) + Send + Sync),
) -> Result<PathBuf> {
    match audio {
        Audio::File { url, ext } => {
            let path = dir.join(format!("source.{ext}"));
            save(&ctx.http, url.as_str(), &path, progress).await?;
            Ok(path)
        }
        Audio::SoundcloudStream { url } => {
            let path = dir.join("source.m4a");
            soundcloud::download(ctx, url, &path, progress).await?;
            Ok(path)
        }
    }
}

const MAX_BYTES: u64 = 1 << 30;

async fn save(http: &reqwest::Client, url: &str, path: &Path, progress: &(dyn Fn(f32) + Send + Sync)) -> Result<()> {
    let res = http.get(url).send().await?.error_for_status()?;
    let total = res.content_length().unwrap_or(0);
    let mut file = tokio::io::BufWriter::new(tokio::fs::File::create(path).await?);
    let mut stream = res.bytes_stream();
    let mut got = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        got += chunk.len() as u64;
        if got > MAX_BYTES {
            return Err(Error::new(Kind::Network, "That file is over 1 GB, which is too large."));
        }
        file.write_all(&chunk).await?;
        if total > 0 {
            progress(got as f32 / total as f32);
        }
    }
    file.flush().await?;
    Ok(())
}

/// Fetches HLS segments concurrently but writes them in order.
async fn save_segments(
    http: &reqwest::Client,
    urls: Vec<Url>,
    path: &Path,
    progress: &(dyn Fn(f32) + Send + Sync),
) -> Result<()> {
    let total = urls.len() as f32;
    let mut file = tokio::io::BufWriter::new(tokio::fs::File::create(path).await?);
    let mut parts = futures_util::stream::iter(
        urls.into_iter()
            .map(|u| async move { http.get(u).send().await?.error_for_status()?.bytes().await }),
    )
    .buffered(8);
    let mut done = 0.0;
    while let Some(bytes) = parts.try_next().await? {
        file.write_all(&bytes).await?;
        done += 1.0;
        progress(done / total);
    }
    file.flush().await?;
    Ok(())
}

/// `Creative Commons BY-SA`-style label from a licence URL or slug.
fn license_label(s: &str) -> Option<String> {
    let s = s.to_lowercase();
    if s.contains("publicdomain") || s.contains("no-rights-reserved") || s.contains("cc0") {
        return Some("Public domain".into());
    }
    let code = match s.split_once("/licenses/") {
        Some((_, rest)) => rest.split('/').next()?.to_string(),
        None => s.strip_prefix("cc-")?.to_string(),
    };
    Some(format!("Creative Commons {}", code.to_uppercase()))
}

const RESERVED: &str = "All rights reserved";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_links_in_pasted_text() {
        assert_eq!(
            words("https://a.co/1\nhttps://b.co/2, https://c.co/3"),
            ["https://a.co/1", "https://b.co/2", "https://c.co/3"]
        );
        assert_eq!(
            words("https://a.co/1,https://b.co/2"),
            ["https://a.co/1", "https://b.co/2"]
        );
        assert_eq!(words("My mix: (https://a.co/1) is good"), ["https://a.co/1"]);
        assert_eq!(words("https://a.co/x,y.mp3"), ["https://a.co/x,y.mp3"]);
        assert_eq!(words("soundcloud.com/a/b"), ["soundcloud.com/a/b"]);
        assert!(words(" \n ").is_empty());
    }

    #[test]
    fn recognises_collections() {
        let c = |s: &str| identify(s).unwrap().collection;
        assert!(c("https://soundcloud.com/a/sets/b"));
        assert!(c("https://archive.org/details/AA104"));
        assert!(c("https://audius.co/a/playlist/b"));
        assert!(!c("https://soundcloud.com/a/b"));
        assert!(!c("https://archive.org/details/AA104/01.flac"));
    }
}

//! Link in, tagged audio file out. The Tauri app and the development server are both thin
//! wrappers around [`Engine`].

pub mod audio;
pub mod catalog;
pub mod error;
pub mod folder;
pub mod library;
pub mod sources;
pub mod tags;
pub mod title;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use base64::{prelude::BASE64_STANDARD, Engine as _};
use serde::{Deserialize, Serialize};

pub use audio::encode::{Format, Options};
use audio::{analyze, decode::Codec, encode};
use catalog::{Cover, Match};
use error::{Error, Kind, Result};
use folder::{Entry, Folder};
use library::{Details, Images, Library, Saved, Song};
use sources::{Access, Expanded, Link, Track};
use tags::Metadata;

/// The audio behind an open item, once it is on disk.
#[derive(Debug, Clone, Serialize)]
pub struct AudioDetails {
    pub duration: f64,
    pub peaks: Vec<f32>,
    pub lufs: Option<f64>,
    /// Change in dB that normalising the whole track would apply.
    pub normalize_db: f64,
    pub codec: &'static str,
    pub kbps: Option<u32>,
    pub lossless: bool,
    pub sample_rate: u32,
    /// The format that keeps this audio as it is.
    pub format: Option<Format>,
    /// Tags already inside the file, which beat anything guessed from a page title.
    pub embedded: Option<Metadata>,
    /// `data:` URL.
    pub cover: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Opened {
    pub id: u64,
    pub track: Option<Track>,
}

#[derive(Debug, Deserialize)]
pub struct Job {
    pub options: Options,
    pub metadata: Metadata,
    /// Base64 JPEG or PNG.
    pub cover: Option<String>,
}

/// A song in Spotify's folder, with the library entry it was made from, if any.
#[derive(Debug, Clone, Serialize)]
pub struct File {
    #[serde(flatten)]
    pub entry: Entry,
    pub song: Option<String>,
}

/// What to remember about a finished song. Images are base64 JPEG.
#[derive(Debug, Deserialize)]
pub struct Keep {
    #[serde(flatten)]
    pub details: Details,
    pub cover: Option<String>,
    pub thumb: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Reopened {
    pub id: u64,
    pub audio: AudioDetails,
    pub song: Song,
    /// `data:` URL.
    pub cover: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Finished {
    pub filename: String,
    pub bytes: u64,
    pub format: &'static str,
    /// True when the original audio was kept without re-encoding.
    pub untouched: bool,
}

#[derive(Default)]
struct Item {
    audio: Option<sources::Audio>,
    access: Option<Access>,
    source: Option<PathBuf>,
    /// A copy the web view can play, with its MIME type.
    playable: Option<(PathBuf, &'static str)>,
    output: Option<PathBuf>,
    /// The library entry this item came from or was kept as.
    song: Option<String>,
    /// The file in Spotify's folder this item was opened from or saved as.
    file: Option<Saved>,
    /// Permille of the current stage.
    progress: Arc<AtomicU32>,
}

pub struct Engine {
    dir: PathBuf,
    ctx: sources::Context,
    library: Arc<Library>,
    scanned: Arc<folder::Cache>,
    items: Mutex<HashMap<u64, Item>>,
    next: AtomicU64,
}

impl Engine {
    /// `dir` is scratch space, cleared on every start. `library` holds kept songs.
    pub fn new(dir: impl Into<PathBuf>, library: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into().join("spotiload-work");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let http = reqwest::Client::builder()
            .user_agent("Mozilla/5.0 (compatible; Spotiload/0.1)")
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(20))
            .build()?;
        Ok(Self {
            dir,
            ctx: sources::Context::new(http),
            library: Arc::new(Library::new(library.into())?),
            scanned: Default::default(),
            items: Default::default(),
            next: AtomicU64::new(1),
        })
    }

    pub fn identify(&self, url: &str) -> Result<Link> {
        sources::identify(url)
    }

    /// Every song in pasted text, with sets and playlists opened up.
    pub async fn expand(&self, text: &str) -> Result<Expanded> {
        sources::expand(&self.ctx, text).await
    }

    /// Reads a link's details. Nothing is downloaded yet.
    pub async fn open_link(&self, url: &str) -> Result<Opened> {
        let link = sources::identify(url)?;
        let track = sources::inspect(&self.ctx, &link).await?;
        let id = self.insert(Item {
            audio: track.audio.clone(),
            access: Some(track.access),
            ..Default::default()
        })?;
        Ok(Opened { id, track: Some(track) })
    }

    /// Starts an item from a file the user already has.
    pub async fn open_file(&self, name: &str, bytes: Vec<u8>) -> Result<(Opened, AudioDetails)> {
        let id = self.insert(Item::default())?;
        match self.attach(id, name, bytes).await {
            Ok(details) => Ok((Opened { id, track: None }, details)),
            Err(e) => {
                self.close(id);
                Err(e)
            }
        }
    }

    pub async fn attach(&self, id: u64, name: &str, bytes: Vec<u8>) -> Result<AudioDetails> {
        let ext: String = Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bin")
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(5)
            .collect::<String>()
            .to_lowercase();
        self.progress_handle(id)?;
        let path = self.item_dir(id).join(format!("attached.{ext}"));
        tokio::fs::write(&path, bytes).await?;
        self.load(id, path).await
    }

    /// Downloads and analyses the item's audio.
    pub async fn fetch(&self, id: u64) -> Result<AudioDetails> {
        let audio = self
            .with(id, |i| i.audio.clone().filter(|_| i.access == Some(Access::Open)))?
            .ok_or_else(|| Error::attach("Add an audio file to continue."))?;
        let progress = self.progress_handle(id)?;
        let path = sources::download(&self.ctx, &audio, &self.item_dir(id), &|p| set(&progress, p)).await?;
        self.load(id, path).await
    }

    async fn load(&self, id: u64, path: PathBuf) -> Result<AudioDetails> {
        let work = self.item_dir(id);
        let (source, playable, details) = blocking(move || {
            let a = analyze::analyze(&path, 0.0, None, true)?;
            let size = std::fs::metadata(&path)?.len();
            let embedded = tags::read(&path);
            let playable = playable(&path, &work, a.info.codec)?;
            // Playback may need a repackaged copy, but conversion always starts from the original.
            let details = AudioDetails {
                duration: a.duration,
                normalize_db: 20.0 * f64::from(a.gain()).log10(),
                lufs: a.lufs,
                codec: a.info.codec_name,
                kbps: (a.info.codec != Codec::Lossless)
                    .then(|| (size as f64 * 8.0 / a.duration / 1000.0).round() as u32),
                lossless: a.info.codec == Codec::Lossless,
                sample_rate: a.info.sample_rate,
                format: encode::format_of(&path, a.info.codec),
                cover: embedded.as_ref().and_then(|e| e.cover.as_deref()).map(data_url),
                embedded: embedded.map(|e| e.metadata),
                peaks: a.peaks,
            };
            Ok((path, playable, details))
        })
        .await?;
        self.with(id, |i| {
            i.source = Some(source);
            i.playable = Some(playable);
            i.output = None;
        })?;
        Ok(details)
    }

    /// `(mime type, bytes)` the web view can play.
    pub async fn preview(&self, id: u64) -> Result<(&'static str, Vec<u8>)> {
        let (path, mime) = self
            .with(id, |i| i.playable.clone())?
            .ok_or_else(|| Error::internal("The audio isn’t ready yet."))?;
        Ok((mime, tokio::fs::read(path).await?))
    }

    pub async fn lookup(&self, title: &str, artist: &str, duration: Option<f64>) -> Result<Option<Match>> {
        catalog::lookup(&self.ctx.http, title, artist, duration).await
    }

    /// Pictures from all over the web, a page at a time.
    pub async fn images(&self, query: &str, page: u32) -> Result<Vec<Cover>> {
        catalog::images(&self.ctx.http, query, page).await
    }

    /// Official album covers.
    pub async fn albums(&self, query: &str) -> Result<Vec<Cover>> {
        catalog::albums(&self.ctx.http, query).await
    }

    /// Fetches artwork natively, since most image hosts block cross-origin reads.
    pub async fn image(&self, url: &str) -> Result<Vec<u8>> {
        let bad = || Error::new(Kind::Network, "That image couldn’t be loaded.");
        if !url.starts_with("https://") {
            return Err(bad());
        }
        let mut res = self.ctx.http.get(url).send().await?.error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = res.chunk().await? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > 25 << 20 {
                return Err(bad());
            }
        }
        Ok(bytes)
    }

    pub async fn convert(&self, id: u64, job: Job) -> Result<Finished> {
        let source = self
            .with(id, |i| i.source.clone())?
            .ok_or_else(|| Error::attach("Add an audio file to continue."))?;
        if job.metadata.title.trim().is_empty() {
            return Err(Error::internal("Add a title first."));
        }
        let cover = job
            .cover
            .map(|c| BASE64_STANDARD.decode(c))
            .transpose()
            .map_err(|_| Error::internal("The cover image is damaged."))?;
        let progress = self.progress_handle(id)?;
        let out_dir = self.item_dir(id).join("out");
        let format = job.options.format;
        let filename = filename(&job.metadata, format);
        let path = out_dir.join(&filename);
        let dst = path.clone();
        let outcome = blocking(move || {
            let _ = std::fs::remove_dir_all(&out_dir);
            std::fs::create_dir_all(&out_dir)?;
            let outcome = encode::convert(&source, &dst, &job.options, &|p| set(&progress, p * 0.98))?;
            tags::write(&dst, format, &job.metadata, cover)?;
            set(&progress, 1.0);
            Ok(outcome)
        })
        .await?;
        let bytes = std::fs::metadata(&path)?.len();
        self.with(id, |i| i.output = Some(path))?;
        Ok(Finished {
            filename,
            bytes,
            format: format.extension(),
            untouched: outcome == encode::Outcome::Copied,
        })
    }

    /// Everything in the library, newest first.
    pub fn library(&self) -> Result<Vec<Song>> {
        self.library.list()
    }

    /// Keeps a finished item so it can be reopened. Keeping it again, or keeping another item
    /// from the same link, updates the entry.
    pub async fn keep(&self, id: u64, keep: Keep) -> Result<Song> {
        let (source, key) = self.with(id, |i| (i.source.clone(), i.song.clone()))?;
        let source = source.ok_or_else(|| Error::internal("The audio isn’t ready yet."))?;
        let decode = |image: Option<String>| image.and_then(|i| BASE64_STANDARD.decode(i).ok());
        let images = Images {
            cover: decode(keep.cover),
            thumb: decode(keep.thumb),
        };
        let library = self.library.clone();
        let song = blocking(move || {
            let key = key
                .filter(|k| library.get(k).is_ok())
                .or_else(|| library.find_url(&keep.details.url));
            library.put(key, &source, keep.details, images)
        })
        .await?;
        self.with(id, |i| i.song = Some(song.key.clone()))?;
        Ok(song)
    }

    /// Opens a kept song as a new item.
    pub async fn reopen(&self, key: &str) -> Result<Reopened> {
        let song = self.library.get(key)?;
        let id = self.insert(Item {
            song: Some(song.key.clone()),
            ..Default::default()
        })?;
        let loaded = match self.library.checkout(&song, &self.item_dir(id)) {
            Ok(path) => self.load(id, path).await,
            Err(e) => Err(e),
        };
        match loaded {
            Ok(audio) => Ok(Reopened {
                id,
                audio,
                cover: self.library.cover(key).as_deref().map(data_url),
                song,
            }),
            Err(e) => {
                self.close(id);
                Err(e)
            }
        }
    }

    /// A small JPEG of a kept song's cover; empty if it has none.
    pub fn thumb(&self, key: &str) -> Vec<u8> {
        self.library.thumb(key).unwrap_or_default()
    }

    /// Removes a song from the library. Copies saved elsewhere are untouched.
    pub fn forget(&self, key: &str) -> Result<()> {
        self.library.remove(key)
    }

    /// Playable audio of a library song, without opening it.
    pub async fn song_preview(&self, key: &str) -> Result<(&'static str, Vec<u8>)> {
        self.peek(self.library.audio(key)?).await
    }

    /// Every song in Spotify's folder.
    pub async fn files(&self, folder: &Folder) -> Result<Vec<File>> {
        let (folder, library, scanned) = (folder.clone(), self.library.clone(), self.scanned.clone());
        blocking(move || {
            let made: HashMap<String, String> = library
                .list()?
                .into_iter()
                .filter_map(|s| Some((s.saved.filter(|p| folder.holds(p))?.name, s.key)))
                .collect();
            Ok(folder
                .scan(&scanned)?
                .into_iter()
                .map(|entry| File {
                    song: made.get(&entry.name).cloned(),
                    entry,
                })
                .collect())
        })
        .await
    }

    /// The cover inside a file; empty if it has none.
    pub async fn file_cover(&self, folder: &Folder, name: &str) -> Result<Vec<u8>> {
        let path = folder.find(name)?;
        blocking(move || Ok(tags::read(&path).and_then(|t| t.cover).unwrap_or_default())).await
    }

    pub async fn file_preview(&self, folder: &Folder, name: &str) -> Result<(&'static str, Vec<u8>)> {
        self.peek(folder.find(name)?).await
    }

    /// Opens a file from Spotify's folder for editing. The file itself changes only on
    /// [`save`](Self::save).
    pub async fn open_from(&self, folder: &Folder, name: &str) -> Result<(Opened, AudioDetails)> {
        let path = folder.find(name)?;
        let id = self.insert(Item {
            file: Some(folder.place(name)),
            ..Default::default()
        })?;
        let ext = folder::extension(&path).unwrap_or_default();
        let source = self.item_dir(id).join(format!("source.{ext}"));
        let loaded = match tokio::fs::copy(&path, &source).await {
            Ok(_) => self.load(id, source).await,
            Err(e) => Err(e.into()),
        };
        match loaded {
            Ok(audio) => Ok((Opened { id, track: None }, audio)),
            Err(e) => {
                self.close(id);
                Err(e)
            }
        }
    }

    /// Puts finished songs in Spotify's folder. With `replace`, songs already there are updated
    /// rather than added again.
    pub async fn save(&self, folder: &Folder, ids: &[u64], replace: bool) -> Result<()> {
        for &id in ids {
            let output = self.output(id)?;
            let (file, key) = self.with(id, |i| (i.file.clone(), i.song.clone()))?;
            let old = file
                .or_else(|| self.library.get(key.as_deref()?).ok()?.saved)
                .filter(|s| replace && folder.holds(s))
                .map(|s| s.name);
            let to = folder.clone();
            let name = blocking(move || to.put(&output, old.as_deref())).await?;
            let place = folder.place(&name);
            if let Some(key) = key {
                // The file is saved either way; this only helps the next save find it.
                let _ = self.library.set_saved(&key, place.clone());
            }
            self.with(id, |i| i.file = Some(place))?;
        }
        Ok(())
    }

    /// Deletes a song from Spotify's folder, and from the library if it was made here.
    pub fn delete_file(&self, folder: &Folder, name: &str) -> Result<()> {
        let made_from: Vec<Song> = self
            .library
            .list()?
            .into_iter()
            .filter(|s| s.saved.as_ref().is_some_and(|p| p.name == name && folder.holds(p)))
            .collect();
        folder.remove(name)?;
        made_from.iter().try_for_each(|s| self.library.remove(&s.key))
    }

    async fn peek(&self, path: PathBuf) -> Result<(&'static str, Vec<u8>)> {
        let dir = self
            .dir
            .join(format!("peek-{}", self.next.fetch_add(1, Ordering::Relaxed)));
        blocking(move || {
            std::fs::create_dir_all(&dir)?;
            let codec = match folder::extension(&path).as_deref() {
                Some("mp3") => Codec::Mp3,
                _ => Codec::Aac,
            };
            let read = playable(&path, &dir, codec).and_then(|(path, mime)| Ok((mime, std::fs::read(path)?)));
            let _ = std::fs::remove_dir_all(&dir);
            read
        })
        .await
    }

    /// The finished file, for the native exporter.
    pub fn output(&self, id: u64) -> Result<PathBuf> {
        self.with(id, |i| i.output.clone())?
            .ok_or_else(|| Error::internal("Nothing to export yet."))
    }

    pub fn progress(&self, id: u64) -> f32 {
        self.with(id, |i| i.progress.load(Ordering::Relaxed) as f32 / 1000.0)
            .unwrap_or(0.0)
    }

    /// Forgets an item and deletes its files.
    pub fn close(&self, id: u64) {
        self.items.lock().unwrap().remove(&id);
        let _ = std::fs::remove_dir_all(self.item_dir(id));
    }

    fn insert(&self, item: Item) -> Result<u64> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        std::fs::create_dir_all(self.item_dir(id))?;
        self.items.lock().unwrap().insert(id, item);
        Ok(id)
    }

    fn item_dir(&self, id: u64) -> PathBuf {
        self.dir.join(id.to_string())
    }

    fn with<T>(&self, id: u64, f: impl FnOnce(&mut Item) -> T) -> Result<T> {
        let mut items = self.items.lock().unwrap();
        items
            .get_mut(&id)
            .map(f)
            .ok_or_else(|| Error::internal("This track was closed."))
    }

    fn progress_handle(&self, id: u64) -> Result<Arc<AtomicU32>> {
        self.with(id, |i| {
            i.progress.store(0, Ordering::Relaxed);
            i.progress.clone()
        })
    }
}

fn set(progress: &AtomicU32, value: f32) {
    progress.store((value * 1000.0) as u32, Ordering::Relaxed);
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(Error::internal)?
}

/// A version of the file WebKit plays correctly. Fragmented MP4 reports wrong durations there,
/// so AAC is repackaged; formats WebKit doesn't know are encoded to AAC.
fn playable(src: &Path, dir: &Path, codec: Codec) -> Result<(PathBuf, &'static str)> {
    match folder::extension(src).as_deref().unwrap_or_default() {
        "mp3" if codec == Codec::Mp3 => return Ok((src.into(), "audio/mpeg")),
        "wav" => return Ok((src.into(), "audio/wav")),
        "flac" => return Ok((src.into(), "audio/flac")),
        _ => {}
    }
    let dst = dir.join("preview.m4a");
    let options = Options {
        format: Format::M4a,
        quality: None,
        start: 0.0,
        end: None,
        normalize: false,
    };
    encode::convert(src, &dst, &options, &|_| {})?;
    Ok((dst, "audio/mp4"))
}

fn data_url(bytes: &[u8]) -> String {
    let mime = if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else {
        "image/jpeg"
    };
    format!("data:{mime};base64,{}", BASE64_STANDARD.encode(bytes))
}

fn filename(m: &Metadata, format: Format) -> String {
    format!("{}.{}", stem(m), format.extension())
}

/// The file name a song gets, without its extension.
pub(crate) fn stem(m: &Metadata) -> String {
    let name = match (m.artist.trim(), m.title.trim()) {
        ("", t) => t.to_string(),
        (a, t) => format!("{a} - {t}"),
    };
    // File systems limit names to 255 bytes, not characters.
    let mut bytes = 0;
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"/\:*?"<>|"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .take_while(|c| {
            bytes += c.len_utf8();
            bytes <= 200
        })
        .collect();
    // A leading dot would hide the file.
    let safe = safe.trim().trim_start_matches('.').trim_end_matches('.');
    if safe.is_empty() { "Track" } else { safe }.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filenames_are_safe() {
        let f = |a: &str, t: &str| {
            filename(
                &Metadata {
                    artist: a.into(),
                    title: t.into(),
                    ..Default::default()
                },
                Format::Mp3,
            )
        };
        assert_eq!(f("AC/DC", "T.N.T."), "AC_DC - T.N.T.mp3");
        assert_eq!(f("", "../../etc"), "_.._etc.mp3");
        assert_eq!(f("", "..."), "Track.mp3");
        assert!(f("", &"夜".repeat(400)).len() <= 255);
    }

    #[test]
    fn identifies_links() {
        let ok = |s: &str| sources::identify(s).unwrap();
        assert_eq!(
            ok("youtu.be/aqz-KE-bpKQ?si=x").url,
            "https://www.youtube.com/watch?v=aqz-KE-bpKQ"
        );
        assert!(!ok("https://music.youtube.com/watch?v=aqz-KE-bpKQ&list=RD").has_audio);
        assert_eq!(ok("https://m.soundcloud.com/a/b").url, "https://soundcloud.com/a/b");
        assert_eq!(ok(" https://example.com/x.mp3 ").service, sources::Service::Direct);
        for bad in [
            "hello",
            "hello world.",
            "ftp://a.com/x.mp3",
            "https://youtube.com/@chan",
            "https://soundcloud.com/a",
            "https://open.spotify.com/track/1",
            "javascript:alert(1)",
        ] {
            assert_eq!(sources::identify(bad).unwrap_err().kind, Kind::BadLink, "{bad}");
        }
    }
}

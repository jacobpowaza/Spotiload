//! Songs kept on the device so they can be reopened and changed later.
//!
//! Each song is a folder holding the source audio, its cover and `song.json`. Keeping the source
//! rather than the finished file means a reopened song can be converted again without losing quality.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    audio::encode::Options,
    error::{Error, Result},
    tags::Metadata,
};

/// Where the last copy was saved, so a changed song can replace it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub folder: String,
    pub name: String,
    /// Its size, which tells it apart from another file that took the name later. Zero if unknown.
    #[serde(default)]
    pub bytes: u64,
}

/// What the app knows about a song when it is finished.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Details {
    pub metadata: Metadata,
    pub options: Options,
    /// Empty for songs that started from a file.
    #[serde(default)]
    pub url: String,
    /// Licence or origin, shown under the song.
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Song {
    pub key: String,
    #[serde(flatten)]
    pub details: Details,
    pub saved: Option<Saved>,
    /// Changes whenever the song does, so cached covers can be told apart.
    pub updated: u64,
    /// Space the song takes up.
    pub bytes: u64,
    audio: String,
}

pub struct Images {
    pub cover: Option<Vec<u8>>,
    pub thumb: Option<Vec<u8>>,
}

pub struct Library {
    dir: PathBuf,
    /// Held while a song is written, so two can't be given the same key.
    writing: Mutex<()>,
}

const INFO: &str = "song.json";
const COVER: &str = "cover.jpg";
const THUMB: &str = "thumb.jpg";

impl Library {
    pub fn new(dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&dir)?;
        // A folder without song.json was never finished, or was being replaced when the app quit.
        for entry in fs::read_dir(&dir)?.flatten() {
            if !entry.path().join(INFO).exists() || entry.file_name().to_string_lossy().contains('.') {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        Ok(Self {
            dir,
            writing: Mutex::new(()),
        })
    }

    /// Newest first. Unreadable entries are skipped.
    pub fn list(&self) -> Result<Vec<Song>> {
        let mut songs: Vec<Song> = fs::read_dir(&self.dir)?
            .flatten()
            .filter_map(|e| self.get(e.file_name().to_str()?).ok())
            .collect();
        songs.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.key.cmp(&a.key)));
        Ok(songs)
    }

    pub fn get(&self, key: &str) -> Result<Song> {
        let missing = |_| Error::internal("That song is no longer in your library.");
        let json = fs::read(self.folder(key)?.join(INFO)).map_err(missing)?;
        serde_json::from_slice(&json).map_err(Error::internal)
    }

    /// Adds a song, or replaces the one called `key`.
    pub fn put(&self, key: Option<String>, source: &Path, details: Details, images: Images) -> Result<Song> {
        // A poisoned lock guards no data, and a half-written folder is cleaned up on the next start.
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let now = now();
        let before = key.as_deref().and_then(|k| self.get(k).ok());
        let key = key.unwrap_or_else(|| self.unused(now));
        let dir = self.folder(&key)?;
        // Built beside the old version and swapped in, so a failure leaves the old one intact.
        let fresh = self.dir.join(format!("{key}.new"));
        let _ = fs::remove_dir_all(&fresh);
        fs::create_dir_all(&fresh)?;
        let ext = source.extension().and_then(|e| e.to_str()).unwrap_or("bin");
        let audio = format!("audio.{ext}");
        link(source, &fresh.join(&audio))?;
        for (name, data) in [(COVER, &images.cover), (THUMB, &images.thumb)] {
            if let Some(data) = data {
                fs::write(fresh.join(name), data)?;
            }
        }
        let bytes = fs::read_dir(&fresh)?
            .flatten()
            .filter_map(|f| f.metadata().ok())
            .map(|m| m.len())
            .sum();
        let song = Song {
            key,
            details,
            saved: before.and_then(|b| b.saved),
            updated: now,
            bytes,
            audio,
        };
        fs::write(fresh.join(INFO), serde_json::to_vec(&song).map_err(Error::internal)?)?;
        let _ = fs::remove_dir_all(&dir);
        fs::rename(&fresh, &dir)?;
        Ok(song)
    }

    pub fn find_url(&self, url: &str) -> Option<String> {
        let songs = self.list().ok()?;
        songs
            .into_iter()
            .find(|s| !url.is_empty() && s.details.url == url)
            .map(|s| s.key)
    }

    pub fn set_saved(&self, key: &str, saved: Saved) -> Result<()> {
        let mut song = self.get(key)?;
        song.saved = Some(saved);
        let dir = self.folder(key)?;
        let part = dir.join("song.part");
        fs::write(&part, serde_json::to_vec(&song).map_err(Error::internal)?)?;
        fs::rename(part, dir.join(INFO))?;
        Ok(())
    }

    /// Places the song's source audio in `dir`, returning its path.
    pub fn checkout(&self, song: &Song, dir: &Path) -> Result<PathBuf> {
        let to = dir.join(&song.audio);
        link(&self.folder(&song.key)?.join(&song.audio), &to)?;
        Ok(to)
    }

    /// Where the song's source audio is kept.
    pub fn audio(&self, key: &str) -> Result<PathBuf> {
        Ok(self.folder(key)?.join(self.get(key)?.audio))
    }

    pub fn cover(&self, key: &str) -> Option<Vec<u8>> {
        fs::read(self.folder(key).ok()?.join(COVER)).ok()
    }

    pub fn thumb(&self, key: &str) -> Option<Vec<u8>> {
        fs::read(self.folder(key).ok()?.join(THUMB)).ok()
    }

    pub fn remove(&self, key: &str) -> Result<()> {
        Ok(fs::remove_dir_all(self.folder(key)?)?)
    }

    /// Keys are always digits, which also keeps them from naming anything outside the library.
    fn folder(&self, key: &str) -> Result<PathBuf> {
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::internal("That song is no longer in your library."));
        }
        Ok(self.dir.join(key))
    }

    fn unused(&self, from: u64) -> String {
        (from..)
            .map(|n| n.to_string())
            .find(|k| !self.dir.join(k).exists())
            .expect("a free key")
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Source files are never modified in place, so sharing the data is safe and takes no extra space.
fn link(from: &Path, to: &Path) -> Result<()> {
    if fs::hard_link(from, to).is_err() {
        fs::copy(from, to)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A queue keeps several songs at once, often within the same millisecond.
    #[test]
    fn songs_kept_at_the_same_time_stay_separate() {
        let root = std::env::temp_dir().join(format!("spotiload-keys-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let library = Library::new(root.join("library")).unwrap();
        let source = root.join("source.mp3");
        fs::write(&source, b"audio").unwrap();
        let details: Details = serde_json::from_value(serde_json::json!({
            "metadata": Metadata::default(),
            "options": { "format": "mp3", "quality": null, "start": 0.0, "end": null, "normalize": false },
        }))
        .unwrap();
        for _ in 0..20 {
            std::thread::scope(|s| {
                for _ in 0..3 {
                    s.spawn(|| {
                        let images = Images {
                            cover: None,
                            thumb: None,
                        };
                        library.put(None, &source, details.clone(), images).unwrap();
                    });
                }
            });
        }
        assert_eq!(library.list().unwrap().len(), 60);
        fs::remove_dir_all(root).unwrap();
    }
}

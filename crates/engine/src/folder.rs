//! Spotify's folder of local files: what is in it, and changing it safely.

use std::{
    collections::HashMap,
    fs,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    sync::Mutex,
    time::UNIX_EPOCH,
};

use serde::Serialize;

use crate::{
    error::{Error, Result},
    library::Saved,
    stem,
    tags::{self, Metadata},
};

/// Formats the app can open again.
const AUDIO: [&str; 10] = ["mp3", "m4a", "m4b", "mp4", "aac", "flac", "wav", "aif", "aiff", "ogg"];
/// Enough for artist and album folders, while keeping a mistaken choice of folder from taking forever.
const DEPTH: usize = 3;
const LIMIT: usize = 5000;

#[derive(Debug, Clone)]
pub struct Folder {
    pub path: PathBuf,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    /// Path inside the folder.
    pub name: String,
    pub metadata: Metadata,
    pub duration: f64,
    pub bytes: u64,
    /// Milliseconds since 1970.
    pub updated: u64,
}

/// Entries already read, by path. Reading tags is only repeated for files that changed.
pub type Cache = Mutex<HashMap<PathBuf, Entry>>;

pub fn extension(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_ascii_lowercase())
}

fn is_audio(path: &Path) -> bool {
    extension(path).is_some_and(|e| AUDIO.contains(&e.as_str()))
}

fn missing() -> Error {
    Error::internal("That file is no longer in the folder.")
}

impl Folder {
    /// Newest first. Files that can't be read are listed under their file name.
    pub fn scan(&self, cache: &Cache) -> Result<Vec<Entry>> {
        let mut paths = Vec::new();
        // Only the folder itself has to be readable.
        fs::read_dir(&self.path)
            .map_err(|_| Error::internal("The Spotify folder couldn’t be opened. Connect it again."))?;
        collect(&self.path, DEPTH, &mut paths);
        let mut cache = cache.lock().unwrap();
        let mut fresh = HashMap::with_capacity(paths.len());
        for (path, meta) in paths {
            let Some(name) = path.strip_prefix(&self.path).ok().and_then(Path::to_str) else {
                continue;
            };
            let updated = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as u64);
            let known = cache
                .remove(&path)
                .filter(|e| e.bytes == meta.len() && e.updated == updated);
            let entry = known.unwrap_or_else(|| {
                let tags = tags::read(&path).unwrap_or_default();
                Entry {
                    name: name.to_string(),
                    metadata: tags.metadata,
                    duration: tags.duration,
                    bytes: meta.len(),
                    updated,
                }
            });
            fresh.insert(path, entry);
        }
        *cache = fresh;
        let mut entries: Vec<Entry> = cache.values().cloned().collect();
        entries.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.name.cmp(&b.name)));
        Ok(entries)
    }

    /// The full path of a listed file. Names that lead anywhere else are refused.
    pub fn find(&self, name: &str) -> Result<PathBuf> {
        let inside = Path::new(name).components().all(|c| matches!(c, Component::Normal(_)));
        let path = self.path.join(name);
        if name.is_empty() || !inside || !is_audio(&path) || !path.is_file() {
            return Err(missing());
        }
        Ok(path)
    }

    pub fn place(&self, name: &str) -> Saved {
        Saved {
            folder: self.name.clone(),
            name: name.to_string(),
            bytes: fs::metadata(self.path.join(name)).map_or(0, |m| m.len()),
        }
    }

    /// Whether a copy saved earlier is still here, unchanged.
    pub fn holds(&self, saved: &Saved) -> bool {
        saved.folder == self.name
            && self
                .find(&saved.name)
                .and_then(|p| Ok(fs::metadata(p)?.len()))
                .is_ok_and(|len| saved.bytes == 0 || saved.bytes == len)
    }

    pub fn remove(&self, name: &str) -> Result<()> {
        Ok(fs::remove_file(self.find(name)?)?)
    }

    /// Copies a finished song in and returns its name. It takes the place of `old` if that is
    /// still there, and never overwrites anything else: a second "Song.mp3" becomes "Song 2.mp3".
    pub fn put(&self, from: &Path, old: Option<&str>) -> Result<String> {
        let old = old.and_then(|o| self.find(o).ok());
        let dir = old.as_deref().and_then(Path::parent).unwrap_or(&self.path);
        let mut base = text(from.file_stem());
        // A file the user named themselves keeps its name; one named after its song follows it.
        if let Some(old) = &old {
            let current = text(old.file_stem());
            let given = tags::read(old).map(|t| stem(&t.metadata)).unwrap_or_default();
            let number = current.strip_prefix(&given).map(str::trim_start);
            if !number.is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())) {
                base = current;
            }
        }
        // Complete and hidden first, so a failure never leaves half a song or loses the old one.
        let part = dir.join(format!(".spotiload-{}.part", std::process::id()));
        let written = fs::copy(from, &part).map_err(Error::from).and_then(|_| {
            let target = free(dir, &base, &text(from.extension()), old.as_deref());
            let in_place = old.as_deref().is_some_and(|o| same(o, &target));
            fs::rename(&part, &target)?;
            if let Some(old) = old.as_deref().filter(|_| !in_place) {
                fs::remove_file(old)?;
            }
            Ok(target)
        });
        let target = written.inspect_err(|_| {
            let _ = fs::remove_file(&part);
        })?;
        let name = target.strip_prefix(&self.path).map_err(Error::internal)?;
        Ok(name.to_string_lossy().into_owned())
    }
}

fn text(s: Option<&std::ffi::OsStr>) -> String {
    s.unwrap_or_default().to_string_lossy().into_owned()
}

fn collect(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, fs::Metadata)>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let (path, hidden) = (entry.path(), entry.file_name().as_encoded_bytes().starts_with(b"."));
        let Ok(kind) = entry.file_type() else { continue };
        if hidden || out.len() >= LIMIT {
            continue;
        }
        if kind.is_dir() && depth > 1 {
            collect(&path, depth - 1, out);
        } else if kind.is_file() && is_audio(&path) {
            if let Ok(meta) = entry.metadata() {
                out.push((path, meta));
            }
        }
    }
}

/// The first unused name, counting the file being replaced as unused.
fn free(dir: &Path, base: &str, ext: &str, old: Option<&Path>) -> PathBuf {
    (1..)
        .map(|n| match n {
            1 => dir.join(format!("{base}.{ext}")),
            _ => dir.join(format!("{base} {n}.{ext}")),
        })
        .find(|p| fs::symlink_metadata(p).is_err() || old.is_some_and(|o| same(o, p)))
        .expect("a free name")
}

/// Compares the files rather than their names, which may differ only in case or accents' encoding.
fn same(a: &Path, b: &Path) -> bool {
    match (fs::metadata(a), fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

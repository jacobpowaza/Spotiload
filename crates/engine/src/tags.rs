use std::path::Path;

use lofty::{
    config::WriteOptions,
    file::TaggedFileExt,
    picture::{MimeType, Picture, PictureType},
    prelude::*,
    tag::{ItemKey, Tag, TagType},
};
use serde::{Deserialize, Serialize};

use crate::{
    audio::encode::Format,
    error::{Error, Result},
};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Metadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: Option<u32>,
    pub track: Option<u32>,
}

#[derive(Default)]
pub struct Embedded {
    pub metadata: Metadata,
    /// Seconds, or zero if the file doesn't say.
    pub duration: f64,
    pub cover: Option<Vec<u8>>,
}

/// Reads whatever tags a source file already carries. Missing or broken tags are not an error.
pub fn read(path: &Path) -> Option<Embedded> {
    let file = lofty::read_from_path(path).ok()?;
    let duration = file.properties().duration().as_secs_f64();
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else {
        return Some(Embedded {
            duration,
            ..Default::default()
        });
    };
    let text = |key| tag.get_string(key).unwrap_or_default().trim().to_string();
    let cover = tag
        .get_picture_type(PictureType::CoverFront)
        .or_else(|| tag.pictures().first())
        .map(|p| p.data().to_vec());
    Some(Embedded {
        metadata: Metadata {
            title: text(ItemKey::TrackTitle),
            artist: text(ItemKey::TrackArtist),
            album: text(ItemKey::AlbumTitle),
            genre: text(ItemKey::Genre),
            year: year(tag),
            track: tag.track(),
        },
        duration,
        cover,
    })
}

const DATES: [ItemKey; 3] = [ItemKey::RecordingDate, ItemKey::Year, ItemKey::ReleaseDate];

fn year(tag: &Tag) -> Option<u32> {
    DATES.into_iter().find_map(|k| parse_year(tag.get_string(k)?))
}

pub fn parse_year(s: &str) -> Option<u32> {
    s.get(..4)?.parse().ok().filter(|y| (1000..=9999).contains(y))
}

/// Sets the given details and cover, which must be JPEG or PNG. Anything else the file already
/// says about itself, such as lyrics or composer, is kept.
pub fn write(path: &Path, format: Format, m: &Metadata, cover: Option<Vec<u8>>) -> Result<()> {
    fn fail(e: impl std::fmt::Display) -> Error {
        Error::internal(format!("Couldn’t write tags: {e}"))
    }
    let kind = match format {
        Format::Mp3 | Format::Wav => TagType::Id3v2,
        Format::M4a => TagType::Mp4Ilst,
        Format::Flac => TagType::VorbisComments,
    };
    // A copied source may carry tags of several types; leave only ours.
    let mut old = lofty::read_from_path(path).ok();
    let types: Vec<TagType> = old.iter().flat_map(|f| f.tags().iter().map(|t| t.tag_type())).collect();
    let mut tag = old
        .as_mut()
        .and_then(|f| f.remove(kind))
        .unwrap_or_else(|| Tag::new(kind));
    for t in types {
        t.remove_from_path(path, WriteOptions::default()).map_err(fail)?;
    }

    // Compilations name a different album artist on purpose.
    let own_artist = tag
        .get_string(ItemKey::AlbumArtist)
        .is_none_or(|a| Some(a) == tag.get_string(ItemKey::TrackArtist));
    for (key, value) in [
        (ItemKey::TrackTitle, &m.title),
        (ItemKey::TrackArtist, &m.artist),
        (ItemKey::AlbumTitle, &m.album),
        (ItemKey::Genre, &m.genre),
    ]
    .into_iter()
    .chain(own_artist.then_some((ItemKey::AlbumArtist, &m.artist)))
    {
        tag.remove_key(key);
        if !value.trim().is_empty() {
            tag.insert_text(key, value.trim().to_string());
        }
    }
    if year(&tag) != m.year {
        for key in DATES {
            tag.remove_key(key);
        }
        if let Some(y) = m.year {
            tag.insert_text(ItemKey::RecordingDate, format!("{y:04}"));
        }
    }
    match m.track {
        Some(n) => tag.set_track(n),
        None => tag.remove_track(),
    }
    while !tag.pictures().is_empty() {
        tag.remove_picture(0);
    }
    if let Some(data) = cover {
        let mime = if data.starts_with(b"\x89PNG") {
            MimeType::Png
        } else {
            MimeType::Jpeg
        };
        tag.push_picture(
            Picture::unchecked(data)
                .pic_type(PictureType::CoverFront)
                .mime_type(mime)
                .build(),
        );
    }
    // ID3v2.3 is the version every player, Spotify included, reads reliably.
    tag.save_to_path(path, WriteOptions::default().use_id3v23(true))
        .map_err(fail)?;
    Ok(())
}

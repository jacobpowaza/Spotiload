//! A minimal M4A writer: one AAC track, `moov` first, with an edit list so trims and
//! encoder delay are sample-accurate. Also copies AAC out of another container untouched.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

use symphonia::core::{codecs::audio::well_known::CODEC_ID_AAC, formats::TrackType};

use super::decode::open_format;
use crate::error::{Error, Result};

const FRAME: u32 = 1024;

/// The audible window an MP4 edit list describes, in seconds of media time.
/// Symphonia ignores edit lists, so encoder delay would otherwise play as leading silence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edit {
    pub lead_in: f64,
    /// `None` when the file doesn't bound it, as in fragmented streams.
    pub length: Option<f64>,
}

pub fn read_edit(path: &Path) -> Option<Edit> {
    let mut file = File::open(path).ok()?;
    let mut moov = Vec::new();
    loop {
        let mut head = [0; 16];
        file.read_exact(&mut head[..8]).ok()?;
        let mut size = u32::from_be_bytes(head[..4].try_into().ok()?) as u64;
        let mut header = 8;
        if size == 1 {
            file.read_exact(&mut head[8..]).ok()?;
            size = u64::from_be_bytes(head[8..].try_into().ok()?);
            header = 16;
        }
        let body = size.checked_sub(header)?;
        match &head[4..8] {
            b"moov" => {
                // Real ones are a few MB at most, mostly artwork.
                file.take(body.min(64 << 20)).read_to_end(&mut moov).ok()?;
                break;
            }
            // An MP4 always opens with ftyp; give up quickly on other containers.
            kind if !kind.iter().all(|b| b.is_ascii_alphanumeric()) => return None,
            _ => file.seek(SeekFrom::Current(body.try_into().ok()?)).ok()?,
        };
    }
    let scale = |b: &[u8]| {
        let at = if *b.first()? == 1 { 20 } else { 12 };
        Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?)).filter(|s| *s > 0)
    };
    let movie_scale = scale(child(&moov, b"mvhd")?)? as f64;
    let mut rest = &moov[..];
    while let Some((kind, body, next)) = next_atom(rest) {
        rest = next;
        if kind != b"trak" {
            continue;
        }
        let mdia = child(body, b"mdia")?;
        if child(mdia, b"hdlr")?.get(8..12)? != b"soun" {
            continue;
        }
        let media_scale = scale(child(mdia, b"mdhd")?)? as f64;
        let elst = child(child(body, b"edts")?, b"elst")?;
        let wide = *elst.first()? == 1;
        let entry = if wide { 20 } else { 12 };
        for e in elst.get(8..)?.chunks_exact(entry) {
            let (length, start) = if wide {
                (
                    u64::from_be_bytes(e[..8].try_into().ok()?),
                    i64::from_be_bytes(e[8..16].try_into().ok()?),
                )
            } else {
                (
                    u32::from_be_bytes(e[..4].try_into().ok()?) as u64,
                    i32::from_be_bytes(e[4..8].try_into().ok()?) as i64,
                )
            };
            // A start of -1 is an empty edit, which only delays playback.
            if start >= 0 {
                return Some(Edit {
                    lead_in: start as f64 / media_scale,
                    length: (length > 0).then(|| length as f64 / movie_scale),
                });
            }
        }
        return None;
    }
    None
}

fn next_atom(b: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let size = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize;
    Some((b.get(4..8)?, b.get(8..size)?, &b[size..]))
}

fn child<'a>(mut b: &'a [u8], want: &[u8; 4]) -> Option<&'a [u8]> {
    while let Some((kind, body, rest)) = next_atom(b) {
        if kind == want {
            return Some(body);
        }
        b = rest;
    }
    None
}

pub struct AacTrack {
    pub sample_rate: u32,
    pub channels: u16,
    /// AudioSpecificConfig.
    pub asc: Vec<u8>,
    pub bitrate: u32,
    /// Encoded access units, concatenated.
    pub data: Vec<u8>,
    pub sizes: Vec<u32>,
    /// Samples to skip at the start of the first access unit.
    pub lead_in: u32,
    /// Audible samples after `lead_in`.
    pub length: u64,
}

/// Maps a range of audible time onto media time.
pub fn media_range(edit: Option<Edit>, start: f64, end: Option<f64>) -> (f64, Option<f64>) {
    let edit = edit.unwrap_or(Edit {
        lead_in: 0.0,
        length: None,
    });
    let end = match (end, edit.length) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    (start.max(0.0) + edit.lead_in, end.map(|e| e + edit.lead_in))
}

/// Copies AAC packets covering `start..end` without re-encoding. Returns `None` when the
/// source isn't plain 1024-sample AAC with a decoder config, so the caller can encode instead.
pub fn copy_aac(path: &Path, start: f64, end: Option<f64>) -> Result<Option<AacTrack>> {
    let mut format = open_format(path)?;
    let Some(track) = format.default_track(TrackType::Audio) else {
        return Ok(None);
    };
    let Some(params) = track.codec_params.as_ref().and_then(|p| p.audio()) else {
        return Ok(None);
    };
    let (Some(rate), Some(asc), Some(tb)) = (params.sample_rate, params.extra_data.as_ref(), track.time_base) else {
        return Ok(None);
    };
    // Object type 2 is AAC-LC; HE-AAC has different frame timing.
    let is_lc = asc.first().is_some_and(|b| b >> 3 == 2);
    if params.codec != CODEC_ID_AAC || !is_lc || tb.numer.get() != 1 || tb.denom.get() != rate {
        return Ok(None);
    }
    let channels = params.channels.as_ref().map_or(2, |c| c.count()) as u16;
    let (id, asc) = (track.id, asc.to_vec());

    let (start, end) = media_range(read_edit(path), start, end);
    let want_start = (start * rate as f64).round() as i64;
    let want_end = end.map_or(i64::MAX, |e| (e * rate as f64).round() as i64);
    let (mut data, mut sizes) = (Vec::new(), Vec::new());
    let (mut first, mut last) = (None, 0i64);
    while let Ok(Some(p)) = format.next_packet() {
        if p.track_id != id {
            continue;
        }
        let pts = p.pts.get();
        // One packet of pre-roll primes the decoder's overlap window.
        if pts + 2 * FRAME as i64 <= want_start {
            continue;
        }
        if pts >= want_end {
            break;
        }
        first.get_or_insert(pts);
        last = pts + FRAME as i64;
        sizes.push(p.data.len() as u32);
        data.extend_from_slice(&p.data);
    }
    let Some(first) = first else { return Ok(None) };
    let end = want_end.min(last);
    if end <= want_start {
        return Err(Error::audio("There’s no audio in that selection."));
    }
    let seconds = (last - first) as f64 / rate as f64;
    Ok(Some(AacTrack {
        sample_rate: rate,
        channels,
        asc,
        bitrate: (data.len() as f64 * 8.0 / seconds) as u32,
        data,
        sizes,
        lead_in: (want_start - first).max(0) as u32,
        length: (end - want_start.max(first)) as u64,
    }))
}

pub fn write(path: &Path, t: &AacTrack) -> Result<()> {
    // About one second per chunk, so players can seek without reading the whole file.
    let per_chunk = (t.sample_rate / FRAME).max(1) as usize;
    let chunk_bytes: Vec<u32> = t.sizes.chunks(per_chunk).map(|c| c.iter().sum()).collect();

    let ftyp = atom(b"ftyp", b"M4A \0\0\x02\0M4A mp42isom");
    // The offsets' values don't change the size of `moov`, so measure it first.
    let moov_len = moov(t, per_chunk, &vec![0; chunk_bytes.len()]).len();
    let mut offset = (ftyp.len() + moov_len + 8) as u32;
    let offsets: Vec<u32> = chunk_bytes
        .iter()
        .map(|len| {
            let at = offset;
            offset += len;
            at
        })
        .collect();

    let mut out = std::io::BufWriter::new(File::create(path)?);
    out.write_all(&ftyp)?;
    out.write_all(&moov(t, per_chunk, &offsets))?;
    out.write_all(&(t.data.len() as u32 + 8).to_be_bytes())?;
    out.write_all(b"mdat")?;
    out.write_all(&t.data)?;
    out.flush()?;
    Ok(())
}

fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 8);
    v.extend_from_slice(&(body.len() as u32 + 8).to_be_bytes());
    v.extend_from_slice(kind);
    v.extend_from_slice(body);
    v
}

/// Big-endian u32 fields.
fn w(fields: &[u32]) -> Vec<u8> {
    fields.iter().flat_map(|f| f.to_be_bytes()).collect()
}

fn moov(t: &AacTrack, per_chunk: usize, offsets: &[u32]) -> Vec<u8> {
    const MATRIX: [u32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];
    let rate = t.sample_rate;
    let media_len = t.sizes.len() as u32 * FRAME;
    let length = (t.length as u32).min(media_len.saturating_sub(t.lead_in));

    let mvhd = atom(
        b"mvhd",
        &[
            w(&[0, 0, 0, rate, length, 0x10000, 0x0100_0000, 0, 0]),
            w(&MATRIX),
            w(&[0; 6]),
            w(&[2]),
        ]
        .concat(),
    );
    let tkhd = atom(
        b"tkhd",
        &[
            w(&[7, 0, 0, 1, 0, length, 0, 0, 0, 0x0100_0000]),
            w(&MATRIX),
            w(&[0, 0]),
        ]
        .concat(),
    );
    let edts = atom(b"edts", &atom(b"elst", &w(&[0, 1, length, t.lead_in, 0x10000])));
    let mdhd = atom(b"mdhd", &w(&[0, 0, 0, rate, media_len, 0x55C4_0000]));
    let hdlr = atom(
        b"hdlr",
        &[&w(&[0, 0])[..], b"soun", &w(&[0, 0, 0]), b"SoundHandler\0"].concat(),
    );

    let stsd = atom(b"stsd", &[w(&[0, 1]), mp4a(t)].concat());
    let stts = atom(b"stts", &w(&[0, 1, t.sizes.len() as u32, FRAME]));
    let (n, per) = (t.sizes.len(), per_chunk);
    let tail = n % per;
    let mut stsc = vec![0, 1, 1, per.min(n) as u32, 1];
    if tail != 0 && n > per {
        stsc[1] = 2;
        stsc.extend([offsets.len() as u32, tail as u32, 1]);
    }
    let stsc = atom(b"stsc", &w(&stsc));
    let stsz = atom(b"stsz", &[w(&[0, 0, n as u32]), w(&t.sizes)].concat());
    let stco = atom(b"stco", &[w(&[0, offsets.len() as u32]), w(offsets)].concat());
    let stbl = atom(b"stbl", &[stsd, stts, stsc, stsz, stco].concat());

    let smhd = atom(b"smhd", &w(&[0, 0]));
    let dinf = atom(b"dinf", &atom(b"dref", &[w(&[0, 1]), atom(b"url ", &w(&[1]))].concat()));
    let minf = atom(b"minf", &[smhd, dinf, stbl].concat());
    let mdia = atom(b"mdia", &[mdhd, hdlr, minf].concat());
    let trak = atom(b"trak", &[tkhd, edts, mdia].concat());
    atom(b"moov", &[mvhd, trak].concat())
}

fn mp4a(t: &AacTrack) -> Vec<u8> {
    let dec_specific = [&[0x05, t.asc.len() as u8][..], &t.asc].concat();
    // objectTypeIndication 0x40 = AAC, streamType 0x15 = audio.
    let dec_config = [
        &[0x04, (13 + dec_specific.len()) as u8, 0x40, 0x15, 0, 0, 0][..],
        &w(&[t.bitrate, t.bitrate]),
        &dec_specific,
    ]
    .concat();
    let es = [
        &[0x03, (3 + dec_config.len() + 3) as u8, 0, 1, 0][..],
        &dec_config,
        &[0x06, 0x01, 0x02],
    ]
    .concat();
    let esds = atom(b"esds", &[w(&[0]), es].concat());
    atom(
        b"mp4a",
        &[
            w(&[0, 1, 0, 0]),
            t.channels.to_be_bytes().to_vec(),
            16u16.to_be_bytes().to_vec(),
            // The rate field is 16.16 fixed point; high rates live only in the decoder config.
            w(&[
                0,
                if t.sample_rate < 0x10000 {
                    t.sample_rate << 16
                } else {
                    0
                },
            ]),
            esds,
        ]
        .concat(),
    )
}

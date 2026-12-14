use std::{fs::File, path::Path};

use symphonia::core::{
    codecs::audio::{well_known::*, AudioCodecId, AudioDecoder, AudioDecoderOptions},
    errors::Error as SymError,
    formats::{probe::Hint, FormatOptions, FormatReader, SeekMode, SeekTo, TrackType},
    io::MediaSourceStream,
    meta::MetadataOptions,
    units::{Time, TimeBase},
};

use super::mp4;
use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Aac,
    Mp3,
    Lossless,
    OtherLossy,
}

impl Codec {
    fn from_id(id: AudioCodecId) -> Self {
        match id {
            CODEC_ID_AAC => Codec::Aac,
            CODEC_ID_MP3 => Codec::Mp3,
            CODEC_ID_VORBIS => Codec::OtherLossy,
            _ => Codec::Lossless,
        }
    }
}

#[derive(Debug, Clone)]
pub struct StreamInfo {
    pub codec: Codec,
    pub codec_name: &'static str,
    pub sample_rate: u32,
    pub channels: usize,
    pub bits: Option<u32>,
}

fn codec_name(id: AudioCodecId) -> &'static str {
    match id {
        CODEC_ID_AAC => "AAC",
        CODEC_ID_MP3 => "MP3",
        CODEC_ID_FLAC => "FLAC",
        CODEC_ID_ALAC => "ALAC",
        CODEC_ID_VORBIS => "Vorbis",
        _ => "PCM",
    }
}

pub(crate) fn open_format(path: &Path) -> Result<Box<dyn FormatReader>> {
    let file = File::open(path)?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    symphonia::default::get_probe()
        .probe(
            &hint,
            MediaSourceStream::new(Box::new(file), Default::default()),
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|_| Error::audio("This file isn’t in an audio format the app can read."))
}

/// Streams interleaved stereo f32 blocks from `start` to `end` seconds without
/// ever holding the whole track in memory.
pub struct PcmReader {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    pub info: StreamInfo,
    /// Frames still to drop before the trim start.
    skip: u64,
    /// Frames still to deliver before the trim end.
    remaining: u64,
    raw: Vec<f32>,
    block: Vec<f32>,
}

impl PcmReader {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_range(path, 0.0, None)
    }

    pub fn open_range(path: &Path, start: f64, end: Option<f64>) -> Result<Self> {
        let (start, end) = mp4::media_range(mp4::read_edit(path), start, end);
        let mut format = open_format(path)?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| Error::audio("There’s no audio track in this file."))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| Error::audio("This audio codec isn’t supported."))?
            .clone();
        let track_id = track.id;
        let time_base = track.time_base;
        let mut decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(|_| Error::audio("This audio codec isn’t supported."))?;

        // Container headers can omit or misstate rate and channels, so trust the first decoded packet.
        let mut raw = Vec::new();
        let (rate, channels) = loop {
            let packet = match format.next_packet() {
                Ok(Some(p)) if p.track_id == track_id => p,
                Ok(Some(_)) => continue,
                _ => return Err(Error::audio("This file has no playable audio in it.")),
            };
            if let Ok(buf) = decoder.decode(&packet) {
                let spec = (buf.spec().rate(), buf.spec().channels().count());
                buf.copy_to_vec_interleaved(&mut raw);
                if spec.0 > 0 && spec.1 > 0 {
                    break spec;
                }
            }
        };

        let info = StreamInfo {
            codec: Codec::from_id(params.codec),
            codec_name: codec_name(params.codec),
            sample_rate: rate,
            channels,
            bits: params.bits_per_sample,
        };
        let frames = |secs: f64| (secs.max(0.0) * rate as f64).round() as u64;
        let skip = frames(start);
        let remaining = end.map_or(u64::MAX, |e| frames(e).saturating_sub(skip));
        let mut reader = Self {
            format,
            decoder,
            track_id,
            info,
            skip,
            remaining,
            raw,
            block: Vec::new(),
        };

        // Seeking is only an optimisation for trims deep into a file; if it fails, decode-and-drop still works.
        if start > 5.0 {
            if let (Some(tb), Some(time)) = (time_base, Time::try_from_secs_f64(start - 1.0)) {
                if reader
                    .format
                    .seek(
                        SeekMode::Accurate,
                        SeekTo::Time {
                            time,
                            track_id: Some(track_id),
                        },
                    )
                    .is_ok()
                {
                    reader.decoder.reset();
                    reader.raw.clear();
                    match reader.resync(tb)? {
                        Some(position) => reader.skip = skip.saturating_sub(position),
                        None => reader.remaining = 0,
                    }
                }
            }
        }
        Ok(reader)
    }

    /// After a seek, decodes one packet and reports the frame position it starts at.
    fn resync(&mut self, tb: TimeBase) -> Result<Option<u64>> {
        // The first packet after a seek warms up the decoder's overlap state, so discard it.
        let mut warm = false;
        while let Ok(Some(packet)) = self.format.next_packet() {
            if packet.track_id != self.track_id {
                continue;
            }
            let Ok(buf) = self.decoder.decode(&packet) else {
                continue;
            };
            if !warm {
                warm = true;
                continue;
            }
            buf.copy_to_vec_interleaved(&mut self.raw);
            let time = tb.calc_time_saturating(packet.pts).as_secs_f64();
            return Ok(Some((time.max(0.0) * self.info.sample_rate as f64).round() as u64));
        }
        Ok(None)
    }

    /// Next block of interleaved stereo samples, or `None` at the end.
    pub fn next_block(&mut self) -> Result<Option<&[f32]>> {
        loop {
            if self.remaining == 0 {
                return Ok(None);
            }
            if self.raw.is_empty() && !self.fill()? {
                return Ok(None);
            }
            let ch = self.info.channels;
            let frames = (self.raw.len() / ch) as u64;
            let from = self.skip.min(frames);
            let to = from + (frames - from).min(self.remaining);
            self.skip -= from;
            self.remaining -= to - from;

            self.block.clear();
            for f in self.raw[from as usize * ch..to as usize * ch].chunks_exact(ch) {
                self.block.extend_from_slice(&to_stereo(f));
            }
            self.raw.clear();
            if !self.block.is_empty() {
                return Ok(Some(&self.block));
            }
        }
    }

    fn fill(&mut self) -> Result<bool> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Ok(false),
                // Truncated files end in an IO error; keep what was decoded.
                Err(SymError::IoError(_)) | Err(SymError::ResetRequired) => return Ok(false),
                Err(_) => return Err(Error::audio("The audio is damaged and can’t be decoded.")),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(buf) => {
                    if buf.spec().channels().count() != self.info.channels || buf.spec().rate() != self.info.sample_rate
                    {
                        return Err(Error::audio("The audio changes format partway through."));
                    }
                    buf.copy_to_vec_interleaved(&mut self.raw);
                    if !self.raw.is_empty() {
                        return Ok(true);
                    }
                }
                Err(SymError::DecodeError(_)) | Err(SymError::IoError(_)) => continue,
                Err(_) => return Err(Error::audio("The audio is damaged and can’t be decoded.")),
            }
        }
    }
}

fn to_stereo(frame: &[f32]) -> [f32; 2] {
    match *frame {
        [m] => [m, m],
        [l, r] => [l, r],
        // Surround: front pair plus attenuated centre, scaled so it cannot clip.
        [l, r, c, ..] => [(l + 0.707 * c) * 0.586, (r + 0.707 * c) * 0.586],
        [] => [0.0, 0.0],
    }
}

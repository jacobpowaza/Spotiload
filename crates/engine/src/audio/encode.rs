use std::{
    fs::File,
    io::{BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
    ptr::{null, null_mut},
};

use serde::{Deserialize, Serialize};

use super::{
    analyze::analyze,
    decode::{Codec, PcmReader},
    mp4::{self, AacTrack},
    CHANNELS,
};
use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Mp3,
    M4a,
    Flac,
    Wav,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Mp3 => "mp3",
            Format::M4a => "m4a",
            Format::Flac => "flac",
            Format::Wav => "wav",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Options {
    pub format: Format,
    /// kbps for MP3 and M4A, bit depth for FLAC and WAV. `None` means best available.
    pub quality: Option<u32>,
    #[serde(default)]
    pub start: f64,
    pub end: Option<f64>,
    #[serde(default)]
    pub normalize: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The original encoded audio was kept bit for bit.
    Copied,
    Encoded,
}

/// The format a file is already in, when it can be kept without re-encoding.
pub fn format_of(src: &Path, codec: Codec) -> Option<Format> {
    let mut head = [0; 12];
    File::open(src).ok()?.read_exact(&mut head).ok()?;
    match codec {
        Codec::Mp3 => Some(Format::Mp3),
        Codec::Aac => Some(Format::M4a),
        Codec::Lossless if head.starts_with(b"fLaC") => Some(Format::Flac),
        Codec::Lossless if head.starts_with(b"RIFF") => Some(Format::Wav),
        Codec::Lossless if &head[4..8] == b"ftyp" => Some(Format::M4a),
        _ => None,
    }
}

/// `progress` receives 0.0–1.0.
pub fn convert(src: &Path, dst: &Path, opts: &Options, progress: &dyn Fn(f32)) -> Result<Outcome> {
    let trimmed = opts.start > 0.0 || opts.end.is_some();

    // Best available means never re-encoding something that is already in the target codec.
    if opts.quality.is_none() && !opts.normalize {
        if opts.format == Format::M4a {
            if let Some(track) = mp4::copy_aac(src, opts.start, opts.end)? {
                mp4::write(dst, &track)?;
                return Ok(Outcome::Copied);
            }
        }
        let codec = PcmReader::open(src)?.info.codec;
        // AAC that copy_aac turned down is in a container that can't be kept as it is.
        if !trimmed && codec != Codec::Aac && format_of(src, codec) == Some(opts.format) {
            std::fs::copy(src, dst)?;
            return Ok(Outcome::Copied);
        }
    }

    let (gain, base) = if opts.normalize {
        let a = analyze(src, opts.start, opts.end, false)?;
        progress(0.3);
        (a.gain(), 0.3)
    } else {
        (1.0, 0.0)
    };

    let reader = PcmReader::open_range(src, opts.start, opts.end)?;
    let total = estimated_frames(src, opts, reader.info.sample_rate);
    let mut input = Input {
        reader,
        gain,
        done: 0,
        total,
        base,
        progress,
    };
    match opts.format {
        Format::Mp3 => mp3(&mut input, dst, opts.quality.unwrap_or(320))?,
        Format::M4a => aac(&mut input, dst, opts.quality.unwrap_or(256))?,
        Format::Flac => {
            let bits = input.depth(opts.quality);
            flac(input, dst, bits)?
        }
        Format::Wav => {
            let bits = input.depth(opts.quality);
            wav(&mut input, dst, bits)?
        }
    }
    Ok(Outcome::Encoded)
}

fn estimated_frames(src: &Path, opts: &Options, rate: u32) -> u64 {
    let end = opts.end.or_else(|| {
        use lofty::file::AudioFile;
        Some(lofty::read_from_path(src).ok()?.properties().duration().as_secs_f64())
    });
    end.map_or(0, |e| ((e - opts.start).max(0.0) * rate as f64) as u64)
}

struct Input<'a> {
    reader: PcmReader,
    gain: f32,
    done: u64,
    total: u64,
    base: f32,
    progress: &'a dyn Fn(f32),
}

impl Input<'_> {
    fn rate(&self) -> u32 {
        self.reader.info.sample_rate
    }

    /// 24-bit only helps when the source has more than 16 bits to keep.
    fn depth(&self, requested: Option<u32>) -> u32 {
        requested.unwrap_or(match self.reader.info.bits {
            Some(b) if b > 16 && self.reader.info.codec == Codec::Lossless => 24,
            _ => 16,
        })
    }

    fn next(&mut self, out: &mut Vec<f32>) -> Result<bool> {
        let Some(block) = self.reader.next_block()? else {
            return Ok(false);
        };
        out.extend(block.iter().map(|s| s * self.gain));
        self.done += (block.len() / CHANNELS) as u64;
        if self.total > 0 {
            let part = (self.done as f32 / self.total as f32).min(1.0);
            (self.progress)(self.base + part * (1.0 - self.base));
        }
        Ok(true)
    }
}

/// Float to integer with triangular dither, which hides rounding distortion in quiet passages.
struct Quantizer {
    scale: f32,
    seed: u32,
}

impl Quantizer {
    fn new(bits: u32) -> Self {
        Self {
            scale: (1u32 << (bits - 1)) as f32,
            seed: 0x9E37_79B9,
        }
    }
    fn noise(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32 - 0.5
    }
    fn get(&mut self, s: f32) -> i32 {
        // Digital silence stays silent.
        let dither = if s == 0.0 { 0.0 } else { self.noise() + self.noise() };
        (s * self.scale + dither).round().clamp(-self.scale, self.scale - 1.0) as i32
    }
}

fn wav(input: &mut Input, dst: &Path, bits: u32) -> Result<()> {
    let mut out = BufWriter::new(File::create(dst)?);
    out.write_all(&[0; 44])?;
    let mut q = Quantizer::new(bits);
    let bytes = bits as usize / 8;
    let (mut len, mut buf) = (0u64, Vec::new());
    while input.next(&mut buf)? {
        for s in buf.drain(..) {
            out.write_all(&q.get(s).to_le_bytes()[..bytes])?;
            len += bytes as u64;
        }
    }
    let len = u32::try_from(len)
        .ok()
        .filter(|l| *l < u32::MAX - 36)
        .ok_or_else(|| Error::audio("That’s too long for a WAV file. Choose FLAC instead."))?;
    let (rate, align) = (input.rate(), (bytes * CHANNELS) as u32);
    out.seek(SeekFrom::Start(0))?;
    out.write_all(b"RIFF")?;
    out.write_all(&(len + 36).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?;
    out.write_all(&(CHANNELS as u16).to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * align).to_le_bytes())?;
    out.write_all(&(align as u16).to_le_bytes())?;
    out.write_all(&(bits as u16).to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&len.to_le_bytes())?;
    out.flush()?;
    Ok(())
}

struct FlacSource<'a> {
    input: Input<'a>,
    q: Quantizer,
    bits: u32,
    float: Vec<f32>,
    error: Option<Error>,
}

impl flacenc::source::Source for FlacSource<'_> {
    fn channels(&self) -> usize {
        CHANNELS
    }
    fn bits_per_sample(&self) -> usize {
        self.bits as usize
    }
    fn sample_rate(&self) -> usize {
        self.input.rate() as usize
    }
    fn read_samples<F: flacenc::source::Fill>(
        &mut self,
        block_size: usize,
        dest: &mut F,
    ) -> std::result::Result<usize, flacenc::error::SourceError> {
        let want = block_size * CHANNELS;
        while self.float.len() < want {
            match self.input.next(&mut self.float) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    // flacenc can't carry our error, so stash it and end the stream.
                    self.error = Some(e);
                    break;
                }
            }
        }
        let n = want.min(self.float.len());
        let q = &mut self.q;
        let ints: Vec<i32> = self.float.drain(..n).map(|s| q.get(s)).collect();
        dest.fill_interleaved(&ints)?;
        Ok(n / CHANNELS)
    }
}

fn flac(input: Input, dst: &Path, bits: u32) -> Result<()> {
    use flacenc::{component::BitRepr, error::Verify};
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|_| Error::internal("invalid FLAC configuration"))?;
    let mut source = FlacSource {
        input,
        q: Quantizer::new(bits),
        bits,
        float: Vec::new(),
        error: None,
    };
    let stream = flacenc::encode_with_fixed_block_size(&config, &mut source, config.block_size);
    if let Some(e) = source.error {
        return Err(e);
    }
    let stream = stream.map_err(|_| Error::audio("FLAC encoding failed."))?;
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream
        .write(&mut sink)
        .map_err(|_| Error::audio("FLAC encoding failed."))?;
    let mut bytes = sink.as_slice().to_vec();
    // flacenc counts the short final block in STREAMINFO's minimum block size. The spec excludes
    // it, and strict decoders take min != max to mean a variable-block stream and fail.
    bytes.copy_within(10..12, 8);
    std::fs::write(dst, bytes)?;
    Ok(())
}

struct Lame(*mut mp3lame_sys::lame_global_flags);
impl Drop for Lame {
    fn drop(&mut self) {
        // SAFETY: the pointer came from lame_init and is closed exactly once.
        unsafe { mp3lame_sys::lame_close(self.0) };
    }
}

fn mp3(input: &mut Input, dst: &Path, kbps: u32) -> Result<()> {
    use mp3lame_sys::*;
    let failed = || Error::audio("MP3 encoding failed.");
    let rate = input.rate();
    // SAFETY: lame_init returns null or a valid handle, owned by `Lame` from here on.
    let lame = Lame(unsafe { lame_init() });
    if lame.0.is_null() {
        return Err(failed());
    }
    // MP3 tops out at 48 kHz; LAME resamples internally, staying in the source's rate family.
    let out_rate = match rate {
        0..=48_000 => rate,
        r if r % 44_100 == 0 => 44_100,
        _ => 48_000,
    };
    // SAFETY: the handle is valid and parameters are set before lame_init_params.
    let status = unsafe {
        lame_set_in_samplerate(lame.0, rate as i32);
        lame_set_out_samplerate(lame.0, out_rate as i32);
        lame_set_num_channels(lame.0, CHANNELS as i32);
        lame_set_brate(lame.0, kbps as i32);
        lame_set_quality(lame.0, 4);
        lame_set_bWriteVbrTag(lame.0, 1);
        lame_set_write_id3tag_automatic(lame.0, 0);
        lame_init_params(lame.0)
    };
    if status < 0 {
        return Err(failed());
    }

    let mut out = BufWriter::new(File::create(dst)?);
    let (mut pcm, mut buf) = (Vec::new(), Vec::new());
    while input.next(&mut pcm)? {
        let frames = pcm.len() / CHANNELS;
        // LAME's documented worst case.
        buf.resize(frames * 5 / 4 + 7200, 0u8);
        // SAFETY: `pcm` holds `frames` interleaved stereo frames and `buf` its stated length.
        let n = unsafe {
            lame_encode_buffer_interleaved_ieee_float(
                lame.0,
                pcm.as_ptr(),
                frames as i32,
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        out.write_all(
            buf.get(..usize::try_from(n).map_err(|_| failed())?)
                .ok_or_else(failed)?,
        )?;
        pcm.clear();
    }
    buf.resize(7200, 0);
    // SAFETY: as above.
    let n = unsafe { lame_encode_flush(lame.0, buf.as_mut_ptr(), buf.len() as i32) };
    out.write_all(
        buf.get(..usize::try_from(n).map_err(|_| failed())?)
            .ok_or_else(failed)?,
    )?;

    // The first frame is a placeholder for the LAME tag, which carries gapless and length info.
    buf.resize(7200, 0);
    // SAFETY: as above.
    let n = unsafe { lame_get_lametag_frame(lame.0, buf.as_mut_ptr(), buf.len()) };
    if n > 0 && n <= buf.len() {
        out.seek(SeekFrom::Start(0))?;
        out.write_all(&buf[..n])?;
    }
    out.flush()?;
    Ok(())
}

struct Fdk(fdk_aac_sys::HANDLE_AACENCODER);
impl Drop for Fdk {
    fn drop(&mut self) {
        // SAFETY: the handle came from aacEncOpen and is closed exactly once.
        unsafe { fdk_aac_sys::aacEncClose(&mut self.0) };
    }
}

fn aac(input: &mut Input, dst: &Path, kbps: u32) -> Result<()> {
    use fdk_aac_sys::*;
    let failed = || Error::audio("AAC encoding failed.");
    let rate = input.rate();
    if rate > 96_000 {
        return Err(Error::audio(
            "M4A supports up to 96 kHz. Choose MP3 or FLAC for this source.",
        ));
    }
    let mut handle = null_mut();
    // SAFETY: aacEncOpen writes a valid handle on success.
    if unsafe { aacEncOpen(&mut handle, 0x01, CHANNELS as u32) } != AACENC_ERROR_AACENC_OK {
        return Err(failed());
    }
    let enc = Fdk(handle);
    for (param, value) in [
        (AACENC_PARAM_AACENC_AOT, 2),
        (AACENC_PARAM_AACENC_SAMPLERATE, rate),
        (AACENC_PARAM_AACENC_CHANNELMODE, 2),
        (AACENC_PARAM_AACENC_CHANNELORDER, 1),
        (AACENC_PARAM_AACENC_BITRATE, kbps * 1000),
        (AACENC_PARAM_AACENC_AFTERBURNER, 1),
        (AACENC_PARAM_AACENC_TRANSMUX, 0),
    ] {
        // SAFETY: the handle is open.
        if unsafe { aacEncoder_SetParam(enc.0, param, value) } != AACENC_ERROR_AACENC_OK {
            return Err(failed());
        }
    }
    // SAFETY: a null-argument call applies the parameters; InfoStruct is plain data.
    let info = unsafe {
        if aacEncEncode(enc.0, null(), null(), null(), null_mut()) != AACENC_ERROR_AACENC_OK {
            return Err(failed());
        }
        let mut info: AACENC_InfoStruct = std::mem::zeroed();
        if aacEncInfo(enc.0, &mut info) != AACENC_ERROR_AACENC_OK {
            return Err(failed());
        }
        info
    };

    let mut track = AacTrack {
        sample_rate: rate,
        channels: CHANNELS as u16,
        asc: info.confBuf[..info.confSize as usize].to_vec(),
        bitrate: kbps * 1000,
        data: Vec::new(),
        sizes: Vec::new(),
        lead_in: info.nDelay,
        length: 0,
    };
    let mut q = Quantizer::new(16);
    let (mut float, mut pcm) = (Vec::new(), Vec::<i16>::new());
    let mut packet = vec![0u8; info.maxOutBufBytes.max(8192) as usize];
    let mut more = true;
    loop {
        while more && pcm.len() < info.frameLength as usize * CHANNELS {
            more = input.next(&mut float)?;
            track.length += (float.len() / CHANNELS) as u64;
            pcm.extend(float.drain(..).map(|s| q.get(s) as i16));
        }
        let feed = pcm.len().min(info.frameLength as usize * CHANNELS);
        // A sample count of -1 tells the encoder to flush its delay line.
        let count = if feed == 0 { -1 } else { feed as i32 };
        let mut in_ptr = pcm.as_mut_ptr().cast();
        let mut out_ptr = packet.as_mut_ptr().cast();
        let (mut in_id, mut out_id) = (
            AACENC_BufferIdentifier_IN_AUDIO_DATA as i32,
            AACENC_BufferIdentifier_OUT_BITSTREAM_DATA as i32,
        );
        let (mut in_size, mut out_size) = (feed as i32 * 2, packet.len() as i32);
        let (mut in_el, mut out_el) = (2, 1);
        let in_desc = AACENC_BufDesc {
            numBufs: 1,
            bufs: &mut in_ptr,
            bufferIdentifiers: &mut in_id,
            bufSizes: &mut in_size,
            bufElSizes: &mut in_el,
        };
        let out_desc = AACENC_BufDesc {
            numBufs: 1,
            bufs: &mut out_ptr,
            bufferIdentifiers: &mut out_id,
            bufSizes: &mut out_size,
            bufElSizes: &mut out_el,
        };
        let in_args = AACENC_InArgs {
            numInSamples: count,
            numAncBytes: 0,
        };
        // SAFETY: every descriptor points at live locals for the duration of the call.
        let (status, out_args) = unsafe {
            let mut out_args: AACENC_OutArgs = std::mem::zeroed();
            (
                aacEncEncode(enc.0, &in_desc, &out_desc, &in_args, &mut out_args),
                out_args,
            )
        };
        if status == AACENC_ERROR_AACENC_ENCODE_EOF {
            break;
        }
        if status != AACENC_ERROR_AACENC_OK {
            return Err(failed());
        }
        pcm.drain(..out_args.numInSamples as usize);
        if out_args.numOutBytes > 0 {
            track.sizes.push(out_args.numOutBytes as u32);
            track.data.extend_from_slice(&packet[..out_args.numOutBytes as usize]);
        }
    }
    if track.sizes.is_empty() {
        return Err(Error::audio("There’s no audio in that selection."));
    }
    mp4::write(dst, &track)
}

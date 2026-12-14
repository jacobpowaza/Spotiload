use std::path::Path;

use ebur128::{EbuR128, Mode};

use super::decode::{PcmReader, StreamInfo};
use crate::error::{Error, Result};

/// Matches the level Spotify aims for with its own catalogue.
pub const TARGET_LUFS: f64 = -14.0;
const CEILING_DB: f64 = -1.0;
const BARS: usize = 200;

#[derive(Debug, Clone)]
pub struct Analysis {
    pub info: StreamInfo,
    pub duration: f64,
    /// Peak per waveform bar, 0–1, scaled so the loudest bar is 1.
    pub peaks: Vec<f32>,
    /// `None` for silence or clips too short to measure.
    pub lufs: Option<f64>,
    pub true_peak_db: f64,
}

impl Analysis {
    /// Gain that reaches the target loudness without pushing peaks past the ceiling.
    pub fn gain(&self) -> f32 {
        let Some(lufs) = self.lufs else { return 1.0 };
        let db = (TARGET_LUFS - lufs).min(CEILING_DB - self.true_peak_db);
        10f64.powf(db / 20.0) as f32
    }
}

pub fn analyze(path: &Path, start: f64, end: Option<f64>, full: bool) -> Result<Analysis> {
    let mut reader = PcmReader::open_range(path, start, end)?;
    let info = reader.info.clone();
    let mut meter = EbuR128::new(2, info.sample_rate, Mode::I | Mode::TRUE_PEAK).map_err(Error::internal)?;

    // 50 fine buckets a second, reduced to a fixed bar count once the length is known.
    let bucket = (info.sample_rate as usize / 50).max(1) * 2;
    let (mut fine, mut peak, mut filled, mut samples) = (Vec::new(), 0f32, 0usize, 0u64);
    while let Some(block) = reader.next_block()? {
        samples += block.len() as u64;
        meter.add_frames_f32(block).map_err(Error::internal)?;
        if full {
            for s in block {
                peak = peak.max(s.abs());
                filled += 1;
                if filled == bucket {
                    fine.push(std::mem::take(&mut peak));
                    filled = 0;
                }
            }
        }
    }
    if samples == 0 {
        return Err(Error::audio("There’s no audio in that selection."));
    }
    if filled > 0 {
        fine.push(peak);
    }

    let lufs = meter.loudness_global().ok().filter(|l| l.is_finite() && *l > -70.0);
    let tp = (0..2).filter_map(|c| meter.true_peak(c).ok()).fold(1e-6, f64::max);
    Ok(Analysis {
        duration: samples as f64 / 2.0 / info.sample_rate as f64,
        info,
        peaks: reduce(&fine, BARS),
        lufs,
        true_peak_db: 20.0 * tp.log10(),
    })
}

fn reduce(fine: &[f32], bars: usize) -> Vec<f32> {
    if fine.is_empty() {
        return Vec::new();
    }
    let max = fine.iter().copied().fold(1e-6, f32::max);
    (0..bars)
        .map(|i| {
            let a = i * fine.len() / bars;
            let b = ((i + 1) * fine.len() / bars).clamp(a + 1, fine.len().max(a + 1));
            let slice = &fine[a.min(fine.len() - 1)..b.min(fine.len())];
            // RMS of the bucket peaks keeps dynamics visible on heavily compressed masters.
            let ms = slice.iter().map(|v| v * v).sum::<f32>() / slice.len().max(1) as f32;
            (ms.sqrt() / max).clamp(0.0, 1.0)
        })
        .collect()
}

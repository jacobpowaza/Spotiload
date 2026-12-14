pub mod analyze;
pub mod decode;
pub mod encode;
pub mod mp4;

/// Every encoder works on interleaved stereo.
pub const CHANNELS: usize = 2;

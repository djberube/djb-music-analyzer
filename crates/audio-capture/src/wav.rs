use std::path::Path;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum WavError {
    #[error("failed to open WAV file: {0}")]
    Open(#[from] hound::Error),
    #[error("unsupported bit depth: {0}")]
    UnsupportedBitDepth(u16),
}

pub struct AudioData {
    /// Mono f32 samples in the range [-1, 1].
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    /// Original channel count before mono mixdown.
    pub channels: usize,
}

pub struct WavDecoder;

impl WavDecoder {
    /// Decode a WAV file to a mono f32 sample buffer.
    ///
    /// Stereo and multi-channel files are mixed down by averaging channels.
    pub fn decode(path: &Path) -> Result<AudioData, WavError> {
        let mut reader = hound::WavReader::open(path)?;
        let spec = reader.spec();
        let channels = spec.channels as usize;

        let raw_samples: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => {
                reader.samples::<f32>().map(|s| s.unwrap_or(0.0)).collect()
            }
            hound::SampleFormat::Int => {
                let max = (1_i64 << (spec.bits_per_sample - 1)) as f32;
                match spec.bits_per_sample {
                    8 => reader
                        .samples::<i8>()
                        .map(|s| s.unwrap_or(0) as f32 / 128.0)
                        .collect(),
                    16 => reader
                        .samples::<i16>()
                        .map(|s| s.unwrap_or(0) as f32 / max)
                        .collect(),
                    24 | 32 => reader
                        .samples::<i32>()
                        .map(|s| s.unwrap_or(0) as f32 / max)
                        .collect(),
                    bits => return Err(WavError::UnsupportedBitDepth(bits)),
                }
            }
        };

        let mono: Vec<f32> = if channels == 1 {
            raw_samples
        } else {
            raw_samples
                .chunks_exact(channels)
                .map(|ch| ch.iter().sum::<f32>() / channels as f32)
                .collect()
        };

        Ok(AudioData {
            samples: mono,
            sample_rate: spec.sample_rate,
            channels,
        })
    }
}

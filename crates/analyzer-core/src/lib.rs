pub mod config;
pub mod error;
pub mod registry;
pub mod traits;
pub mod types;

pub use config::AnalyzerConfig;
pub use error::AnalyzerError;
pub use registry::{
    BeatDetectorRegistration, BpmEstimatorRegistration, KeyDetectorRegistration,
    PitchDetectorRegistration, PluginRegistry,
};
pub use traits::{BeatDetector, BpmEstimator, KeyDetector, PitchDetector};
pub use types::{AnalysisResult, Beat, FrequencyBands, KeyResult};

use std::path::Path;

use dsp_utils::{AgcState, ChromagramSmoother, FftEngine};

// Band indices in the 107-band MIDI layout (A0=0 … G9=106).
// Kick: A0 (MIDI 21, idx 0) – B1 (MIDI 35, idx 14)  ~27–62 Hz
// Sub-bass: B1 (MIDI 35, idx 14) – G3 (MIDI 55, idx 34)  ~62–196 Hz
// Hi-hat: D#8 (MIDI 111, idx 90) – G9 (MIDI 127, idx 106)  ~4978–12544 Hz
const KICK_BAND_LO: usize = 0;
const KICK_BAND_HI: usize = 15;
const SUB_BASS_BAND_LO: usize = 14;
const SUB_BASS_BAND_HI: usize = 35;
const HIHAT_BAND_LO: usize = 90;
const HIHAT_BAND_HI: usize = 107;

/// High-level orchestrator. Holds configuration and a plugin registry.
///
/// ```no_run
/// use analyzer_core::{Analyzer, AnalyzerConfig};
///
/// let mut analyzer = Analyzer::new(AnalyzerConfig::default()).unwrap();
/// let result = analyzer.analyze_file(std::path::Path::new("track.wav")).unwrap();
/// println!("BPM: {:?}", result.bpm);
/// ```
pub struct Analyzer {
    config: AnalyzerConfig,
    registry: PluginRegistry,
}

impl Analyzer {
    pub fn new(config: AnalyzerConfig) -> Result<Self, AnalyzerError> {
        let registry = PluginRegistry::from_inventory();
        Ok(Self { config, registry })
    }

    /// Analyze a WAV file and return a complete `AnalysisResult`.
    pub fn analyze_file(&mut self, path: &Path) -> Result<AnalysisResult, AnalyzerError> {
        let (samples, sample_rate) = decode_wav(path)?;
        self.analyze_samples(&samples, sample_rate)
    }

    /// Analyze an in-memory mono f32 sample buffer.
    pub fn analyze_samples(
        &mut self,
        samples: &[f32],
        sample_rate: u32,
    ) -> Result<AnalysisResult, AnalyzerError> {
        let cfg = self.config.clone();
        let short_buf_size = cfg.resolved_short_buf_size();

        let mut beat_det = self
            .registry
            .take_beat_detector(&cfg.beat_detector)
            .ok_or_else(|| AnalyzerError::UnknownBeatDetector(cfg.beat_detector.clone()))?;

        let mut bpm_est = self
            .registry
            .take_bpm_estimator(&cfg.bpm_estimator)
            .ok_or_else(|| AnalyzerError::UnknownBpmEstimator(cfg.bpm_estimator.clone()))?;
        bpm_est.set_prior(cfg.bpm_prior_center, cfg.bpm_prior_sigma);

        let mut key_det = self
            .registry
            .take_key_detector(&cfg.key_detector)
            .ok_or_else(|| AnalyzerError::UnknownKeyDetector(cfg.key_detector.clone()))?;

        let mut pitch_det = self
            .registry
            .take_pitch_detector(&cfg.pitch_detector)
            .ok_or_else(|| AnalyzerError::UnknownPitchDetector(cfg.pitch_detector.clone()))?;
        pitch_det.set_threshold(cfg.yin_threshold);

        let mut short_engine = FftEngine::new(short_buf_size);
        let mut long_engine = FftEngine::new(cfg.long_buf_size);
        // ~693-frame half-life for the visual spectrum AGC.
        let mut spectral_agc = AgcState::from_half_life(693.0);
        // EMA smoother for chromagram — α=0.07 gives ~14-frame (~650ms) smoothing.
        let mut chroma_smoother = ChromagramSmoother::new(0.07);

        let mut result = AnalysisResult::default();
        let mut last_bands = vec![0.0_f32; cfg.num_bands];
        let mut long_buf: Vec<f32> = Vec::with_capacity(cfg.long_buf_size);
        let mut last_key: Option<KeyResult> = None;

        for chunk in samples.chunks(short_buf_size) {
            if chunk.len() < short_buf_size {
                break;
            }

            // Short-window spectrum → beat and pitch detection
            let bands = dsp_utils::spectrum(
                chunk,
                &mut short_engine,
                sample_rate,
                cfg.num_bands,
                Some(&mut spectral_agc),
            );

            let beats = beat_det.process_frame(&bands, sample_rate);
            result.beats.extend(beats);

            if let Some(pitch) = pitch_det.detect(chunk, sample_rate) {
                result.pitch_hz = Some(pitch);
            }

            last_bands = bands;

            // Accumulate into long buffer for key detection
            long_buf.extend_from_slice(chunk);
            if long_buf.len() >= cfg.long_buf_size {
                let raw_chroma = dsp_utils::chromagram(
                    &long_buf[..cfg.long_buf_size],
                    &mut long_engine,
                    sample_rate,
                );
                let chroma = chroma_smoother.update(&raw_chroma);
                last_key = Some(key_det.detect(&chroma));
                long_buf.clear();
            }
        }

        // If there's a partial long buffer that wasn't processed, run it if it
        // is at least half full so we don't return None key for short tracks.
        if !long_buf.is_empty() && last_key.is_none() {
            let padded_len = long_buf.len().next_power_of_two().max(cfg.long_buf_size);
            let padded_len = padded_len.min(cfg.long_buf_size);
            if long_buf.len() >= padded_len / 2 {
                let mut padded = long_buf.clone();
                padded.resize(padded_len, 0.0);
                if padded.len() == cfg.long_buf_size {
                    let raw_chroma = dsp_utils::chromagram(&padded, &mut long_engine, sample_rate);
                    let chroma = chroma_smoother.update(&raw_chroma);
                    last_key = Some(key_det.detect(&chroma));
                }
            }
        }

        result.key = last_key;

        // Drop the bottom 75% of beats by absolute energy before BPM estimation.
        // Quiet-section detections are noise relative to the song's loud beats;
        // keeping only the top quartile gives the IOI histogram a cleaner signal.
        let mut energies: Vec<f32> = result.beats.iter()
            .filter_map(|b| b.energy)
            .collect();
        let bpm_beats = if energies.len() >= 8 {
            energies.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap());
            let cutoff = energies[(energies.len() as f32 * 0.75) as usize];
            let filtered: Vec<Beat> = result.beats.iter()
                .filter(|b| b.energy.map_or(true, |e| e >= cutoff))
                .cloned()
                .collect();
            if filtered.len() >= 4 { filtered } else { result.beats.clone() }
        } else {
            result.beats.clone()
        };
        result.bpm = bpm_est.estimate(&bpm_beats, sample_rate);

        let n_kick = (KICK_BAND_HI - KICK_BAND_LO).max(1);
        let n_sub = (SUB_BASS_BAND_HI - SUB_BASS_BAND_LO).max(1);
        let n_hi = (HIHAT_BAND_HI - HIHAT_BAND_LO).max(1);

        if last_bands.len() >= HIHAT_BAND_HI {
            result.frequency_bands.kick =
                last_bands[KICK_BAND_LO..KICK_BAND_HI].iter().sum::<f32>() / n_kick as f32;
            result.frequency_bands.sub_bass =
                last_bands[SUB_BASS_BAND_LO..SUB_BASS_BAND_HI].iter().sum::<f32>() / n_sub as f32;
            result.frequency_bands.hi_hat =
                last_bands[HIHAT_BAND_LO..HIHAT_BAND_HI].iter().sum::<f32>() / n_hi as f32;
        }

        self.registry.return_beat_detector(cfg.beat_detector, beat_det);
        self.registry.return_bpm_estimator(cfg.bpm_estimator, bpm_est);
        self.registry.return_key_detector(cfg.key_detector, key_det);
        self.registry.return_pitch_detector(cfg.pitch_detector, pitch_det);

        Ok(result)
    }
}

fn decode_wav(path: &Path) -> Result<(Vec<f32>, u32), AnalyzerError> {
    let mut reader = hound::WavReader::open(path)
        .map_err(|e| AnalyzerError::AudioDecode(e.to_string()))?;
    let spec = reader.spec();

    let raw_samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .map(|s| s.map_err(|e| AnalyzerError::AudioDecode(e.to_string())))
            .collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let max = (1_i64 << (spec.bits_per_sample - 1)) as f32;
            match spec.bits_per_sample {
                16 => reader
                    .samples::<i16>()
                    .map(|s| s.map(|v| v as f32 / max).map_err(|e| AnalyzerError::AudioDecode(e.to_string())))
                    .collect::<Result<_, _>>()?,
                24 | 32 => reader
                    .samples::<i32>()
                    .map(|s| s.map(|v| v as f32 / max).map_err(|e| AnalyzerError::AudioDecode(e.to_string())))
                    .collect::<Result<_, _>>()?,
                _ => return Err(AnalyzerError::AudioDecode(format!(
                    "unsupported bit depth: {}",
                    spec.bits_per_sample
                ))),
            }
        }
    };

    // Mix down to mono
    let channels = spec.channels as usize;
    let mono: Vec<f32> = if channels == 1 {
        raw_samples
    } else {
        raw_samples
            .chunks(channels)
            .map(|ch| ch.iter().sum::<f32>() / channels as f32)
            .collect()
    };

    Ok((mono, spec.sample_rate))
}

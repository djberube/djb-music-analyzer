use crate::types::{Beat, KeyResult};

/// Processes one short analysis frame (128 logarithmic spectrum bands) and
/// returns any beat onsets detected within that frame.
pub trait BeatDetector: Send + Sync {
    fn process_frame(&mut self, spectrum: &[f32], sample_rate: u32) -> Vec<Beat>;
    fn reset(&mut self);
    fn name(&self) -> &'static str;
}

/// Takes the full list of detected beats (with timestamps and strengths) and
/// the audio sample rate, and returns an estimated BPM.
///
/// Receives all beats at once after analysis is complete, rather than
/// incrementally, so it can reason about the whole distribution.
pub trait BpmEstimator: Send + Sync {
    fn estimate(&mut self, beats: &[Beat], sample_rate: u32) -> Option<f32>;
    fn name(&self) -> &'static str;

    /// Override the log-normal tempo prior used during estimation.
    ///
    /// `center_bpm` is the most likely BPM; `sigma` is the width in log₂-BPM
    /// units (0.6 = broad, 0.3 = narrow). For estimators without a prior this
    /// is a no-op.
    fn set_prior(&mut self, _center_bpm: f64, _sigma: f64) {}
}

/// Receives a 12-bin normalized chromagram and returns the detected musical key.
pub trait KeyDetector: Send + Sync {
    fn detect(&mut self, chroma: &[f32; 12]) -> KeyResult;
    fn name(&self) -> &'static str;
}

/// Receives raw mono samples and returns the fundamental frequency in Hz, or
/// `None` when the signal is unpitched or too quiet to detect reliably.
pub trait PitchDetector: Send + Sync {
    fn detect(&mut self, samples: &[f32], sample_rate: u32) -> Option<f32>;
    fn name(&self) -> &'static str;

    /// Override the detector's internal sensitivity threshold.
    ///
    /// For YIN this is the CMNDF dip threshold (0 < threshold ≤ 1). For other
    /// detectors this is a no-op unless they choose to implement it.
    fn set_threshold(&mut self, _threshold: f32) {}
}

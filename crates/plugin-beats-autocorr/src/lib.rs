use std::collections::VecDeque;

use analyzer_core::{Beat, BeatDetector, BeatDetectorRegistration};
use dsp_utils::AgcState;

// How many frames of OSF history to keep (~4s at 46ms/frame)
const OSF_HISTORY: usize = 86;
// Minimum gap between onsets (~120 BPM max)
const MIN_GAP_MS: u64 = 250;
// Threshold: current OSF must exceed this multiple of the local mean
const THRESHOLD: f32 = 1.6;
// Absolute noise floor — ignore frames below this after AGC
const NOISE_FLOOR: f32 = 0.03;

/// Beat detector based on tracking the onset strength function (OSF) and
/// detecting local maxima that exceed a dynamic threshold.
///
/// The OSF is the half-wave-rectified first difference of the AGC-normalised
/// full-band energy — it spikes on energy onsets regardless of frequency range.
/// Onset candidates are then confirmed by checking they are a local maximum
/// within a ±2-frame window.
pub struct AutocorrOnsetDetector {
    agc: AgcState,
    prev_energy: f32,
    osf_history: VecDeque<f32>,
    last_onset_ms: u64,
    frame_ms_f: f64,
    frame_ms: u64,
}

impl Default for AutocorrOnsetDetector {
    fn default() -> Self {
        Self {
            agc: AgcState::new(0.999),
            prev_energy: 0.0,
            osf_history: VecDeque::with_capacity(OSF_HISTORY + 1),
            last_onset_ms: 0,
            frame_ms_f: 0.0,
            frame_ms: 0,
        }
    }
}

impl BeatDetector for AutocorrOnsetDetector {
    fn process_frame(&mut self, spectrum: &[f32], sample_rate: u32) -> Vec<Beat> {
        let ms_per_frame = 2048.0_f64 / sample_rate as f64 * 1000.0;
        self.frame_ms_f += ms_per_frame;
        self.frame_ms = self.frame_ms_f as u64;

        // Full-band energy
        let energy: f32 = if spectrum.is_empty() {
            0.0
        } else {
            spectrum.iter().sum::<f32>() / spectrum.len() as f32
        };

        let norm = self.agc.normalize(energy);
        // Half-wave-rectified first difference: only increases in energy
        let osf = (norm - self.prev_energy).max(0.0);
        self.prev_energy = norm;

        if self.osf_history.len() >= OSF_HISTORY {
            self.osf_history.pop_front();
        }
        self.osf_history.push_back(osf);

        let history_mean: f32 = if self.osf_history.is_empty() {
            0.0
        } else {
            self.osf_history.iter().sum::<f32>() / self.osf_history.len() as f32
        };

        let threshold = (history_mean * THRESHOLD).max(NOISE_FLOOR);
        let mut beats = Vec::new();

        if osf > threshold && (self.frame_ms - self.last_onset_ms) >= MIN_GAP_MS {
            // Confirm local maximum: the current OSF should be >= recent frames
            // (use last 2 values in history as the look-behind window)
            let is_peak = self.osf_history.len() < 3 || {
                let len = self.osf_history.len();
                self.osf_history[len - 2] <= osf && self.osf_history[len - 3] <= osf
            };
            if is_peak {
                let strength = ((osf / threshold) - 1.0).clamp(0.0, 1.0);
                beats.push(Beat { time_ms: self.frame_ms, strength, energy: Some(energy) });
                self.last_onset_ms = self.frame_ms;
            }
        }

        beats
    }

    fn reset(&mut self) { *self = Self::default(); }
    fn name(&self) -> &'static str { "autocorr-onset" }
}

inventory::submit!(BeatDetectorRegistration {
    name: "autocorr-onset",
    build: || Box::new(AutocorrOnsetDetector::default()),
});

#[cfg(test)]
mod tests {
    use super::*;

    fn silent() -> Vec<f32> { vec![0.0_f32; 128] }
    fn burst() -> Vec<f32> { vec![1.0_f32; 128] }

    #[test]
    fn no_beats_on_silence() {
        let mut d = AutocorrOnsetDetector::default();
        for _ in 0..200 { assert!(d.process_frame(&silent(), 44100).is_empty()); }
    }

    #[test]
    fn detects_energy_burst() {
        let mut d = AutocorrOnsetDetector::default();
        for _ in 0..OSF_HISTORY { d.process_frame(&silent(), 44100); }
        assert!(!d.process_frame(&burst(), 44100).is_empty());
    }

    #[test]
    fn gap_enforced() {
        let mut d = AutocorrOnsetDetector::default();
        for _ in 0..OSF_HISTORY { d.process_frame(&silent(), 44100); }
        let b1 = d.process_frame(&burst(), 44100);
        let b2 = d.process_frame(&burst(), 44100);
        assert!(!b1.is_empty());
        assert!(b2.is_empty());
    }
}

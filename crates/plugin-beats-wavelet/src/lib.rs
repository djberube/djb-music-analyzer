use std::collections::VecDeque;

use analyzer_core::{Beat, BeatDetector, BeatDetectorRegistration};
use dsp_utils::{AgcState, hz_to_band};

// Haar-wavelet sub-band onset detector.
//
// The log spectrum is split into four sub-bands defined by Hz boundaries
// so the split points remain accurate across sample rates and FFT sizes:
//   sub-bass  : 20–80 Hz
//   low-mid   : 80–600 Hz
//   high-mid  : 600 Hz–6 kHz
//   presence  : 6 kHz–Nyquist
//
// For each sub-band we compute energy and apply a one-level Haar detail
// (the difference between the current and previous sub-band energy).
// Onsets are detected when the weighted sum of positive Haar details
// exceeds a dynamic threshold.  Low-frequency sub-bands are weighted
// more heavily, giving kick drums more influence while still responding
// to transients across the spectrum.

const HISTORY_FRAMES: usize = 43;
const THRESHOLD_RATIO: f32 = 1.5;
const MIN_DETAIL: f32 = 0.01;
const MIN_GAP_MS: u64 = 220;

// Hz boundaries and weights for the four sub-bands.
// Indices are computed at runtime via hz_to_band().
const BAND_HZ: [(f32, f32, f32); 4] = [
    (20.0,    80.0,   2.0),  // sub-bass   — highest weight (kick body)
    (80.0,   600.0,   1.5),  // low-mid    — snare / tom body
    (600.0, 6_000.0,  1.0),  // high-mid   — attack transients
    (6_000.0, 22_000.0, 0.75), // presence — hi-hats / cymbals
];

fn band_energy(spectrum: &[f32], lo: usize, hi: usize) -> f32 {
    let hi = hi.min(spectrum.len());
    if lo >= hi { return 0.0; }
    spectrum[lo..hi].iter().sum::<f32>() / (hi - lo) as f32
}

pub struct WaveletDetector {
    agcs: [AgcState; 4],
    prev_energies: [f32; 4],
    detail_history: VecDeque<f32>,
    last_beat_ms: u64,
    frame_ms_f: f64,
    frame_ms: u64,
}

impl Default for WaveletDetector {
    fn default() -> Self {
        Self {
            // ~693-frame (~32s @ 46ms/frame) half-life for all sub-bands.
            agcs: [
                AgcState::from_half_life(693.0),
                AgcState::from_half_life(693.0),
                AgcState::from_half_life(693.0),
                AgcState::from_half_life(693.0),
            ],
            prev_energies: [0.0; 4],
            detail_history: VecDeque::with_capacity(HISTORY_FRAMES + 1),
            last_beat_ms: 0,
            frame_ms_f: 0.0,
            frame_ms: 0,
        }
    }
}

impl BeatDetector for WaveletDetector {
    fn process_frame(&mut self, spectrum: &[f32], sample_rate: u32) -> Vec<Beat> {
        let n_bands = spectrum.len();
        // Frame duration: 2048 samples is the standard short window.
        let ms_per_frame = 2048.0_f64 / sample_rate as f64 * 1000.0;
        self.frame_ms_f += ms_per_frame;
        self.frame_ms = self.frame_ms_f as u64;

        // Compute weighted sum of positive Haar details across sub-bands.
        let mut weighted_detail = 0.0_f32;
        let mut weight_sum = 0.0_f32;

        for (i, &(lo_hz, hi_hz, w)) in BAND_HZ.iter().enumerate() {
            let lo = hz_to_band(lo_hz, sample_rate, n_bands);
            let hi = (hz_to_band(hi_hz, sample_rate, n_bands) + 1).min(n_bands);
            let raw = band_energy(spectrum, lo, hi);
            let norm = self.agcs[i].normalize(raw);
            let detail = (norm - self.prev_energies[i]).max(0.0);
            self.prev_energies[i] = norm;
            weighted_detail += detail * w;
            weight_sum += w;
        }

        let signal = if weight_sum > 0.0 { weighted_detail / weight_sum } else { 0.0 };

        if self.detail_history.len() >= HISTORY_FRAMES {
            self.detail_history.pop_front();
        }
        self.detail_history.push_back(signal);

        let mean = if self.detail_history.is_empty() {
            0.0
        } else {
            self.detail_history.iter().sum::<f32>() / self.detail_history.len() as f32
        };

        let threshold = mean * THRESHOLD_RATIO;
        let mut beats = Vec::new();

        let raw_energy = if spectrum.is_empty() { 0.0 } else {
            spectrum.iter().sum::<f32>() / spectrum.len() as f32
        };

        if signal > threshold
            && signal > MIN_DETAIL
            && (self.frame_ms - self.last_beat_ms) >= MIN_GAP_MS
        {
            let strength = ((signal / threshold) - 1.0).clamp(0.0, 1.0);
            beats.push(Beat { time_ms: self.frame_ms, strength, energy: Some(raw_energy) });
            self.last_beat_ms = self.frame_ms;
        }

        beats
    }

    fn reset(&mut self) { *self = Self::default(); }
    fn name(&self) -> &'static str { "wavelet" }
}

inventory::submit!(BeatDetectorRegistration {
    name: "wavelet",
    build: || Box::new(WaveletDetector::default()),
});

#[cfg(test)]
mod tests {
    use super::*;

    fn silent() -> Vec<f32> { vec![0.0; 128] }
    fn burst() -> Vec<f32> { vec![1.0; 128] }

    #[test]
    fn no_beats_on_silence() {
        let mut d = WaveletDetector::default();
        for _ in 0..200 {
            assert!(d.process_frame(&silent(), 44100).is_empty());
        }
    }

    #[test]
    fn detects_burst() {
        let mut d = WaveletDetector::default();
        for _ in 0..HISTORY_FRAMES { d.process_frame(&silent(), 44100); }
        assert!(!d.process_frame(&burst(), 44100).is_empty());
    }

    #[test]
    fn gap_enforced() {
        let mut d = WaveletDetector::default();
        for _ in 0..HISTORY_FRAMES { d.process_frame(&silent(), 44100); }
        let b1 = d.process_frame(&burst(), 44100);
        let b2 = d.process_frame(&burst(), 44100);
        assert!(!b1.is_empty());
        assert!(b2.is_empty());
    }
}

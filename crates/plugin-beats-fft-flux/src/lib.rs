use std::collections::VecDeque;

use analyzer_core::{Beat, BeatDetector, BeatDetectorRegistration};
use dsp_utils::AgcState;

// Broad spectral flux: sum positive differences across all 128 bins.
// Unlike spectral-flux (which only watches kick and hihat bands), this
// detector is sensitive to any sudden broadband energy increase, making
// it useful for detecting transients in dense mixes.

const HISTORY_FRAMES: usize = 43; // ~2 s at 46 ms/frame
const THRESHOLD_RATIO: f32 = 1.4;
const MIN_FLUX: f32 = 0.01;
const MIN_GAP_MS: u64 = 200;

pub struct FftFluxDetector {
    agc: AgcState,
    prev_spectrum: Vec<f32>,
    flux_history: VecDeque<f32>,
    last_beat_ms: u64,
    frame_ms_f: f64,
    frame_ms: u64,
}

impl Default for FftFluxDetector {
    fn default() -> Self {
        Self {
            agc: AgcState::new(0.999),
            prev_spectrum: Vec::new(),
            flux_history: VecDeque::with_capacity(HISTORY_FRAMES + 1),
            last_beat_ms: 0,
            frame_ms_f: 0.0,
            frame_ms: 0,
        }
    }
}

impl BeatDetector for FftFluxDetector {
    fn process_frame(&mut self, spectrum: &[f32], sample_rate: u32) -> Vec<Beat> {
        let ms_per_frame = 2048.0_f64 / sample_rate as f64 * 1000.0;
        self.frame_ms_f += ms_per_frame;
        self.frame_ms = self.frame_ms_f as u64;

        if self.prev_spectrum.len() != spectrum.len() {
            self.prev_spectrum = vec![0.0; spectrum.len()];
        }

        // Broad spectral flux: half-wave-rectified sum of per-bin differences.
        // AGC-normalise each bin independently so loud bins don't dominate.
        let flux: f32 = spectrum
            .iter()
            .zip(self.prev_spectrum.iter())
            .map(|(&cur, &prev)| {
                let norm_cur = self.agc.normalize(cur);
                (norm_cur - prev).max(0.0)
            })
            .sum::<f32>()
            / spectrum.len().max(1) as f32;

        // Update previous spectrum with AGC-normalised values
        for (p, &cur) in self.prev_spectrum.iter_mut().zip(spectrum.iter()) {
            *p = self.agc.normalize(cur);
        }

        if self.flux_history.len() >= HISTORY_FRAMES {
            self.flux_history.pop_front();
        }
        self.flux_history.push_back(flux);

        let mean = if self.flux_history.is_empty() {
            0.0
        } else {
            self.flux_history.iter().sum::<f32>() / self.flux_history.len() as f32
        };

        let threshold = mean * THRESHOLD_RATIO;
        let mut beats = Vec::new();

        let raw_energy = if spectrum.is_empty() { 0.0 } else {
            spectrum.iter().sum::<f32>() / spectrum.len() as f32
        };

        if flux > threshold
            && flux > MIN_FLUX
            && (self.frame_ms - self.last_beat_ms) >= MIN_GAP_MS
        {
            let strength = ((flux / threshold) - 1.0).clamp(0.0, 1.0);
            beats.push(Beat { time_ms: self.frame_ms, strength, energy: Some(raw_energy) });
            self.last_beat_ms = self.frame_ms;
        }

        beats
    }

    fn reset(&mut self) { *self = Self::default(); }
    fn name(&self) -> &'static str { "fft-flux" }
}

inventory::submit!(BeatDetectorRegistration {
    name: "fft-flux",
    build: || Box::new(FftFluxDetector::default()),
});

#[cfg(test)]
mod tests {
    use super::*;

    fn silent() -> Vec<f32> { vec![0.0; 128] }
    fn burst() -> Vec<f32> { vec![1.0; 128] }

    #[test]
    fn no_beats_on_silence() {
        let mut d = FftFluxDetector::default();
        for _ in 0..200 {
            assert!(d.process_frame(&silent(), 44100).is_empty());
        }
    }

    #[test]
    fn detects_broadband_burst() {
        let mut d = FftFluxDetector::default();
        for _ in 0..HISTORY_FRAMES { d.process_frame(&silent(), 44100); }
        assert!(!d.process_frame(&burst(), 44100).is_empty());
    }

    #[test]
    fn gap_enforced() {
        let mut d = FftFluxDetector::default();
        for _ in 0..HISTORY_FRAMES { d.process_frame(&silent(), 44100); }
        let b1 = d.process_frame(&burst(), 44100);
        let b2 = d.process_frame(&burst(), 44100);
        assert!(!b1.is_empty());
        assert!(b2.is_empty());
    }
}

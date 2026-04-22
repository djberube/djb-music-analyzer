use std::collections::VecDeque;

use analyzer_core::{Beat, BeatDetector, BeatDetectorRegistration};
use dsp_utils::{AgcState, hz_to_band};

// Kick-drum body and hi-hat frequency ranges in Hz.
// Band indices are computed at runtime from the sample rate so they remain
// accurate regardless of FFT size or sample rate.
const KICK_LO_HZ: f32 = 34.0;
const KICK_HI_HZ: f32 = 78.0;
const HIHAT_LO_HZ: f32 = 5_000.0;
const HIHAT_HI_HZ: f32 = 15_000.0;

// Onset fires when flux exceeds THRESHOLD × local mean energy
const KICK_FLUX_THRESHOLD: f32 = 1.5;
const KICK_MIN_GAP_MS: u64 = 250;

const HIHAT_FLUX_THRESHOLD: f32 = 1.3;
const HIHAT_MIN_GAP_MS: u64 = 60;

// Rolling window for dynamic threshold (~2s at 46ms/frame)
const MEAN_WINDOW: usize = 43;

pub struct SpectralFluxDetector {
    kick_agc: AgcState,
    hihat_agc: AgcState,

    kick_history: VecDeque<f32>,
    hihat_history: VecDeque<f32>,

    prev_kick_norm: f32,
    prev_hihat_norm: f32,

    last_kick_ms: u64,
    last_hihat_ms: u64,

    frame_ms_f: f64,
    frame_ms: u64,
}

impl Default for SpectralFluxDetector {
    fn default() -> Self {
        Self {
            // ~1386-frame (~64s @ 46ms/frame) half-life for kick — slow decay keeps
            // a stable reference across long quiet passages.
            kick_agc: AgcState::from_half_life(1386.0),
            // ~866-frame (~40s) half-life for hi-hat — slightly faster to track
            // the typically higher variance of hat energy.
            hihat_agc: AgcState::from_half_life(866.0),
            kick_history: VecDeque::with_capacity(MEAN_WINDOW + 1),
            hihat_history: VecDeque::with_capacity(MEAN_WINDOW + 1),
            prev_kick_norm: 0.0,
            prev_hihat_norm: 0.0,
            last_kick_ms: 0,
            last_hihat_ms: 0,
            frame_ms_f: 0.0,
            frame_ms: 0,
        }
    }
}

fn band_mean(spectrum: &[f32], lo: usize, hi: usize) -> f32 {
    let hi = hi.min(spectrum.len());
    if lo >= hi { return 0.0; }
    spectrum[lo..hi].iter().sum::<f32>() / (hi - lo) as f32
}

fn history_mean(hist: &VecDeque<f32>) -> f32 {
    if hist.is_empty() { return 0.0; }
    hist.iter().sum::<f32>() / hist.len() as f32
}

impl BeatDetector for SpectralFluxDetector {
    fn process_frame(&mut self, spectrum: &[f32], sample_rate: u32) -> Vec<Beat> {
        let n_bands = spectrum.len();
        // Frame duration: 2048 samples is the standard short window; this keeps
        // timing accurate when the caller uses the default frame size.
        let ms_per_frame = 2048.0_f64 / sample_rate as f64 * 1000.0;
        self.frame_ms_f += ms_per_frame;
        self.frame_ms = self.frame_ms_f as u64;

        let kick_lo = hz_to_band(KICK_LO_HZ, sample_rate, n_bands);
        let kick_hi = hz_to_band(KICK_HI_HZ, sample_rate, n_bands) + 1;
        let hihat_lo = hz_to_band(HIHAT_LO_HZ, sample_rate, n_bands);
        let hihat_hi = hz_to_band(HIHAT_HI_HZ, sample_rate, n_bands) + 1;

        let kick_raw = band_mean(spectrum, kick_lo, kick_hi);
        let hihat_raw = band_mean(spectrum, hihat_lo, hihat_hi);

        let kick_norm = self.kick_agc.normalize(kick_raw);
        let hihat_norm = self.hihat_agc.normalize(hihat_raw);

        let kick_flux = (kick_norm - self.prev_kick_norm).max(0.0);
        let hihat_flux = (hihat_norm - self.prev_hihat_norm).max(0.0);

        self.prev_kick_norm = kick_norm;
        self.prev_hihat_norm = hihat_norm;

        if self.kick_history.len() >= MEAN_WINDOW { self.kick_history.pop_front(); }
        self.kick_history.push_back(kick_flux);

        if self.hihat_history.len() >= MEAN_WINDOW { self.hihat_history.pop_front(); }
        self.hihat_history.push_back(hihat_flux);

        let kick_mean = history_mean(&self.kick_history);
        let hihat_mean = history_mean(&self.hihat_history);

        let mut beats = Vec::new();

        let kick_threshold = kick_mean * KICK_FLUX_THRESHOLD;
        if kick_flux > kick_threshold
            && kick_flux > 0.02
            && (self.frame_ms - self.last_kick_ms) >= KICK_MIN_GAP_MS
        {
            let strength = ((kick_flux / kick_threshold) - 1.0).clamp(0.0, 1.0);
            let energy = if spectrum.is_empty() { 0.0 } else {
                spectrum.iter().sum::<f32>() / spectrum.len() as f32
            };
            beats.push(Beat { time_ms: self.frame_ms, strength, energy: Some(energy) });
            self.last_kick_ms = self.frame_ms;
        }

        let hihat_threshold = hihat_mean * HIHAT_FLUX_THRESHOLD;
        if hihat_flux > hihat_threshold
            && hihat_flux > 0.02
            && (self.frame_ms - self.last_hihat_ms) >= HIHAT_MIN_GAP_MS
        {
            self.last_hihat_ms = self.frame_ms;
        }

        beats
    }

    fn reset(&mut self) { *self = Self::default(); }
    fn name(&self) -> &'static str { "spectral-flux" }
}

inventory::submit!(BeatDetectorRegistration {
    name: "spectral-flux",
    build: || Box::new(SpectralFluxDetector::default()),
});

#[cfg(test)]
mod tests {
    use super::*;

    fn silent() -> Vec<f32> { vec![0.0; 128] }

    fn kick_spike() -> Vec<f32> {
        let mut s = vec![0.0f32; 128];
        let lo = hz_to_band(KICK_LO_HZ, 44100, 128);
        let hi = hz_to_band(KICK_HI_HZ, 44100, 128) + 1;
        for i in lo..hi { s[i] = 1.0; }
        s
    }

    #[test]
    fn no_beats_on_silence() {
        let mut det = SpectralFluxDetector::default();
        for _ in 0..200 {
            assert!(det.process_frame(&silent(), 44100).is_empty());
        }
    }

    #[test]
    fn detects_kick_spike() {
        let mut det = SpectralFluxDetector::default();
        for _ in 0..MEAN_WINDOW { det.process_frame(&silent(), 44100); }
        assert!(!det.process_frame(&kick_spike(), 44100).is_empty());
    }

    #[test]
    fn gap_prevents_double_trigger() {
        let mut det = SpectralFluxDetector::default();
        for _ in 0..MEAN_WINDOW { det.process_frame(&silent(), 44100); }
        let b1 = det.process_frame(&kick_spike(), 44100);
        let b2 = det.process_frame(&kick_spike(), 44100);
        assert!(!b1.is_empty());
        assert!(b2.is_empty());
    }
}

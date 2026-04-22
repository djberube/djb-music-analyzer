use analyzer_core::{Beat, BeatDetector, BeatDetectorRegistration};
use dsp_utils::AgcState;
use std::collections::VecDeque;

const THRESHOLD_RATIO: f32 = 1.5;
const HISTORY_FRAMES: usize = 43;
const MIN_GAP_MS: u64 = 250;

/// Simple energy-threshold beat detector. Fires when the current frame's mean
/// band energy exceeds `THRESHOLD_RATIO × rolling mean`. Less accurate than
/// spectral flux on complex mixes but more predictable on clean, sparse signals.
pub struct EnergyDetector {
    agc: AgcState,
    history: VecDeque<f32>,
    last_beat_ms: u64,
    frame_ms_f: f64,
    frame_ms: u64,
}

impl Default for EnergyDetector {
    fn default() -> Self {
        Self {
            agc: AgcState::new(0.999),
            history: VecDeque::with_capacity(HISTORY_FRAMES + 1),
            last_beat_ms: 0,
            frame_ms_f: 0.0,
            frame_ms: 0,
        }
    }
}

impl BeatDetector for EnergyDetector {
    fn process_frame(&mut self, spectrum: &[f32], sample_rate: u32) -> Vec<Beat> {
        let ms_per_frame = 2048.0_f64 / sample_rate as f64 * 1000.0;
        self.frame_ms_f += ms_per_frame;
        self.frame_ms = self.frame_ms_f as u64;

        let energy = if spectrum.is_empty() {
            0.0
        } else {
            spectrum.iter().sum::<f32>() / spectrum.len() as f32
        };

        let norm = self.agc.normalize(energy);

        if self.history.len() >= HISTORY_FRAMES {
            self.history.pop_front();
        }
        self.history.push_back(norm);

        let mean = if self.history.is_empty() {
            0.0
        } else {
            self.history.iter().sum::<f32>() / self.history.len() as f32
        };

        let mut beats = Vec::new();
        if norm > mean * THRESHOLD_RATIO
            && (self.frame_ms - self.last_beat_ms) >= MIN_GAP_MS
            && mean > 1e-6
        {
            let strength = ((norm / (mean * THRESHOLD_RATIO)) - 1.0).min(1.0);
            beats.push(Beat { time_ms: self.frame_ms, strength, energy: Some(energy) });
            self.last_beat_ms = self.frame_ms;
        }

        beats
    }

    fn reset(&mut self) { *self = Self::default(); }
    fn name(&self) -> &'static str { "energy" }
}

inventory::submit!(BeatDetectorRegistration {
    name: "energy",
    build: || Box::new(EnergyDetector::default()),
});

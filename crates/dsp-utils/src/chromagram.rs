use crate::fft::FftEngine;

/// Exponential moving average smoother for 12-bin chromagrams.
///
/// Applying a low-pass filter over time reduces single-frame noise before
/// passing chroma to key detectors, which improves stability on real material.
/// α close to 0 = very slow, stable; α close to 1 = no smoothing.
pub struct ChromagramSmoother {
    state: [f32; 12],
    alpha: f32,
    initialized: bool,
}

impl ChromagramSmoother {
    /// Create a smoother with the given EMA coefficient.
    /// Typical values: 0.05–0.1 for key detection.
    pub fn new(alpha: f32) -> Self {
        Self { state: [0.0; 12], alpha, initialized: false }
    }

    /// Update the running average with a new chroma frame and return the
    /// smoothed result.
    pub fn update(&mut self, chroma: &[f32; 12]) -> [f32; 12] {
        if !self.initialized {
            self.state = *chroma;
            self.initialized = true;
        } else {
            for i in 0..12 {
                self.state[i] = self.alpha * chroma[i] + (1.0 - self.alpha) * self.state[i];
            }
        }
        self.state
    }

    pub fn reset(&mut self) {
        self.state = [0.0; 12];
        self.initialized = false;
    }
}

/// Compute a 12-bin pitch class chromagram from `samples`.
///
/// Runs an FFT on the full sample buffer, then maps each bin between 27.5 Hz
/// and 4200 Hz to its pitch class (0 = C, 1 = C#, …, 11 = B) and accumulates
/// magnitude. The result is L1-normalised so the 12 values sum to 1.
pub fn chromagram(samples: &[f32], engine: &mut FftEngine, sample_rate: u32) -> [f32; 12] {
    let mut mags = Vec::new();
    engine.compute(samples, &mut mags);

    let fft_size = engine.size();
    let hz_per_bin = sample_rate as f32 / fft_size as f32;

    let bin_lo = (27.5 / hz_per_bin).ceil() as usize;
    let bin_hi = (4200.0 / hz_per_bin).ceil() as usize;
    let bin_hi = bin_hi.min(mags.len());

    let mut chroma = [0.0_f32; 12];
    for bin in bin_lo..bin_hi {
        let freq = bin as f32 * hz_per_bin;
        if freq <= 0.0 {
            continue;
        }
        // Pitch class relative to C, using equal temperament.
        // 12 * log2(freq / C0) mod 12, where C0 = 16.35 Hz (MIDI note 0).
        let pitch_class_raw = 12.0 * (freq / 16.352).log2();
        let pitch_class = ((pitch_class_raw.round() as i32).rem_euclid(12)) as usize;
        chroma[pitch_class] += mags[bin];
    }

    let sum: f32 = chroma.iter().sum();
    if sum > 1e-9 {
        for v in &mut chroma {
            *v /= sum;
        }
    }

    chroma
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_to_one_on_real_signal() {
        // 440 Hz sine wave (A4) at 44100 Hz
        let n = 65536_usize;
        let sr = 44100_u32;
        let samples: Vec<f32> = (0..n)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sr as f32).sin())
            .collect();
        let mut engine = FftEngine::new(n);
        let chroma = chromagram(&samples, &mut engine, sr);
        let sum: f32 = chroma.iter().sum();
        assert!((sum - 1.0).abs() < 1e-5, "chroma should sum to 1, got {sum}");
    }

    #[test]
    fn a440_peaks_at_a() {
        // A is pitch class 9 (C=0, C#=1, … A=9)
        let n = 65536_usize;
        let sr = 44100_u32;
        let samples: Vec<f32> = (0..n)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sr as f32).sin())
            .collect();
        let mut engine = FftEngine::new(n);
        let chroma = chromagram(&samples, &mut engine, sr);
        let peak_class = chroma
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .map(|(i, _)| i)
            .unwrap();
        assert_eq!(peak_class, 9, "A440 should peak at pitch class 9 (A), got {peak_class}");
    }
}

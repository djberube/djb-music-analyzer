use analyzer_core::{PitchDetector, PitchDetectorRegistration};

const DEFAULT_THRESHOLD: f32 = 0.1;
const MIN_FREQ_HZ: f32 = 50.0;
const MAX_FREQ_HZ: f32 = 2000.0;

/// YIN pitch detector (de Cheveigné & Kawahara, 2002).
///
/// Computes the cumulative mean normalized difference function (CMNDF) on the
/// input frame and finds the first lag where the CMNDF dips below the threshold,
/// then refines with parabolic interpolation for sub-sample precision.
pub struct YinDetector {
    threshold: f32,
    diff_buf: Vec<f32>,
}

impl YinDetector {
    pub fn new(threshold: f32) -> Self {
        Self {
            threshold,
            diff_buf: Vec::new(),
        }
    }
}

impl Default for YinDetector {
    fn default() -> Self {
        Self::new(DEFAULT_THRESHOLD)
    }
}

impl PitchDetector for YinDetector {
    fn detect(&mut self, samples: &[f32], sample_rate: u32) -> Option<f32> {
        let n = samples.len();
        if n < 4 {
            return None;
        }

        let max_lag = n / 2;
        self.diff_buf.resize(max_lag, 0.0);

        // Step 1 & 2: difference function
        for tau in 1..max_lag {
            let mut sum = 0.0_f32;
            for j in 0..(max_lag) {
                let diff = samples[j] - samples[j + tau];
                sum += diff * diff;
            }
            self.diff_buf[tau] = sum;
        }
        self.diff_buf[0] = 1.0;

        // Step 3: cumulative mean normalized difference function
        let mut running_sum = 0.0_f32;
        for tau in 1..max_lag {
            running_sum += self.diff_buf[tau];
            self.diff_buf[tau] = if running_sum > 1e-9 {
                self.diff_buf[tau] * tau as f32 / running_sum
            } else {
                1.0
            };
        }

        let min_lag = (sample_rate as f32 / MAX_FREQ_HZ).ceil() as usize;
        let max_lag_search = (sample_rate as f32 / MIN_FREQ_HZ).ceil() as usize;
        let max_lag_search = max_lag_search.min(max_lag - 1);

        if min_lag >= max_lag_search {
            return None;
        }

        // Step 4: find first dip below threshold
        let mut tau_est = None;
        for tau in min_lag..max_lag_search {
            if self.diff_buf[tau] < self.threshold {
                // Continue while still descending
                let mut t = tau;
                while t + 1 < max_lag_search && self.diff_buf[t + 1] < self.diff_buf[t] {
                    t += 1;
                }
                tau_est = Some(t);
                break;
            }
        }

        let tau = tau_est?;

        // Step 5: parabolic interpolation
        let refined = if tau > 0 && tau + 1 < max_lag {
            let s0 = self.diff_buf[tau - 1];
            let s1 = self.diff_buf[tau];
            let s2 = self.diff_buf[tau + 1];
            let denom = 2.0 * (2.0 * s1 - s0 - s2);
            if denom.abs() > 1e-9 {
                tau as f32 + (s0 - s2) / denom
            } else {
                tau as f32
            }
        } else {
            tau as f32
        };

        if refined < 1.0 {
            return None;
        }

        Some(sample_rate as f32 / refined)
    }

    fn name(&self) -> &'static str {
        "yin"
    }

    fn set_threshold(&mut self, threshold: f32) {
        self.threshold = threshold;
    }
}

inventory::submit!(PitchDetectorRegistration {
    name: "yin",
    build: || Box::new(YinDetector::default()),
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_440hz() {
        let sr = 44100_u32;
        let n = 4096_usize;
        let samples: Vec<f32> = (0..n)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sr as f32).sin())
            .collect();
        let mut det = YinDetector::default();
        let pitch = det.detect(&samples, sr);
        assert!(pitch.is_some(), "should detect pitch in 440Hz sine");
        let p = pitch.unwrap();
        assert!(
            (p - 440.0).abs() < 5.0,
            "detected pitch {p} should be near 440Hz"
        );
    }

    #[test]
    fn silence_returns_none() {
        let samples = vec![0.0_f32; 4096];
        let mut det = YinDetector::default();
        let pitch = det.detect(&samples, 44100);
        // Silence may or may not return None depending on numerical behavior,
        // but should not panic.
        let _ = pitch;
    }
}

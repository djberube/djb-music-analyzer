/// Single-channel automatic gain control. Tracks a rolling peak with exponential
/// decay and normalizes values against it, making downstream analysis
/// volume-independent.
#[derive(Debug, Clone)]
pub struct AgcState {
    pub peak: f32,
    /// Per-frame decay factor, e.g. 0.9995 for kick, 0.9992 for hi-hat,
    /// 0.999 for the visual spectrum.
    pub decay: f32,
}

impl AgcState {
    pub fn new(decay: f32) -> Self {
        Self { peak: 1e-6, decay }
    }

    /// Create an AGC with a decay rate expressed as the number of frames for
    /// the peak envelope to fall to half its value.
    ///
    /// Equivalent to `decay = 0.5^(1 / half_life_frames)`.
    pub fn from_half_life(half_life_frames: f32) -> Self {
        let decay = 0.5_f32.powf(1.0 / half_life_frames);
        Self::new(decay)
    }

    /// Update the rolling peak with `value` and return the AGC-normalized result.
    pub fn normalize(&mut self, value: f32) -> f32 {
        if value > self.peak {
            self.peak = value;
        } else {
            self.peak *= self.decay;
            self.peak = self.peak.max(1e-6);
        }
        value / self.peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_to_one_at_peak() {
        let mut agc = AgcState::new(0.999);
        let v = agc.normalize(1.0);
        assert!((v - 1.0).abs() < 1e-5);
    }

    #[test]
    fn volume_independence() {
        let mut agc_quiet = AgcState::new(0.999);
        let mut agc_loud = AgcState::new(0.999);
        // Warm up both with several frames at different absolute levels
        for _ in 0..200 {
            agc_quiet.normalize(0.1);
            agc_loud.normalize(1.0);
        }
        let q = agc_quiet.normalize(0.1);
        let l = agc_loud.normalize(1.0);
        assert!((q - l).abs() < 0.05, "AGC should equalize: quiet={q}, loud={l}");
    }
}

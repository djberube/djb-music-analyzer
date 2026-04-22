/// Positive spectral flux: the sum of increases across bands from one frame to
/// the next. Decreases are ignored (clamped to zero) so this captures energy
/// onsets rather than the absolute difference between frames.
pub fn spectral_flux(prev: &[f32], curr: &[f32]) -> f32 {
    assert_eq!(prev.len(), curr.len(), "spectral_flux: band count mismatch");
    prev.iter()
        .zip(curr.iter())
        .map(|(&p, &c)| (c - p).max(0.0))
        .sum()
}

/// Root mean square energy of a sample slice.
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|s| s * s).sum();
    (sum_sq / samples.len() as f32).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flux_identical_spectra_is_zero() {
        let s = vec![0.5_f32; 128];
        assert_eq!(spectral_flux(&s, &s), 0.0);
    }

    #[test]
    fn flux_increasing_energy_is_positive() {
        let prev = vec![0.0_f32; 128];
        let curr = vec![1.0_f32; 128];
        assert!(spectral_flux(&prev, &curr) > 0.0);
    }

    #[test]
    fn flux_decreasing_energy_is_zero() {
        let prev = vec![1.0_f32; 128];
        let curr = vec![0.0_f32; 128];
        assert_eq!(spectral_flux(&prev, &curr), 0.0);
    }

    #[test]
    fn rms_silence() {
        let s = vec![0.0_f32; 1024];
        assert_eq!(rms(&s), 0.0);
    }

    #[test]
    fn rms_known_value() {
        // All samples at 1.0 → RMS = 1.0
        let s = vec![1.0_f32; 1024];
        let v = rms(&s);
        assert!((v - 1.0).abs() < 1e-5);
    }
}

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::agc::AgcState;
use crate::fft::FftEngine;

type BandKey = (usize, u32, usize); // (fft_size, sample_rate, n_bands)

static BAND_CACHE: OnceLock<Mutex<HashMap<BandKey, Vec<(usize, usize)>>>> = OnceLock::new();

/// Return the FFT bin index range `[lo, hi)` for each of the `n_bands`
/// logarithmic bands spanning 20 Hz to Nyquist. Results are cached.
pub fn log_band_boundaries(fft_size: usize, sample_rate: u32, n_bands: usize) -> Vec<(usize, usize)> {
    let cache = BAND_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = cache.lock().unwrap();
    let key = (fft_size, sample_rate, n_bands);
    if let Some(v) = map.get(&key) {
        return v.clone();
    }

    let nyquist = sample_rate as f32 / 2.0;
    let f_low: f32 = 20.0;
    let f_high: f32 = nyquist;
    let log_low = f_low.log2();
    let log_high = f_high.log2();

    let mut boundaries = Vec::with_capacity(n_bands);
    for i in 0..n_bands {
        let f_lo = 2.0_f32.powf(log_low + (log_high - log_low) * i as f32 / n_bands as f32);
        let f_hi = 2.0_f32.powf(log_low + (log_high - log_low) * (i + 1) as f32 / n_bands as f32);
        let bin_lo = (f_lo * fft_size as f32 / sample_rate as f32).round() as usize;
        let bin_hi = (f_hi * fft_size as f32 / sample_rate as f32)
            .round()
            .min(fft_size as f32 / 2.0) as usize;
        let bin_lo = bin_lo.min(fft_size / 2);
        let bin_hi = bin_hi.max(bin_lo + 1).min(fft_size / 2 + 1);
        boundaries.push((bin_lo, bin_hi));
    }

    map.insert(key, boundaries.clone());
    boundaries
}

/// Convert a frequency in Hz to the nearest log-band index for a spectrum with
/// `n_bands` bands spanning 20 Hz to Nyquist (`sample_rate / 2`).
///
/// Uses the same log₂ spacing as [`log_band_boundaries`]. Returns `0` for
/// frequencies below 20 Hz and `n_bands - 1` for frequencies above Nyquist.
pub fn hz_to_band(hz: f32, sample_rate: u32, n_bands: usize) -> usize {
    let nyquist = sample_rate as f32 / 2.0;
    let log_low = 20.0_f32.log2();
    let log_high = nyquist.log2();
    if hz <= 20.0 {
        return 0;
    }
    if hz >= nyquist {
        return n_bands.saturating_sub(1);
    }
    let t = (hz.log2() - log_low) / (log_high - log_low);
    ((t * n_bands as f32).round() as usize).min(n_bands.saturating_sub(1))
}

/// Full pipeline: raw samples → 128 logarithmic band energies.
///
/// Applies a Hann window, FFT, logarithmic binning, then optional AGC
/// normalization. The `engine` and its internal buffers are reused across calls.
pub fn spectrum(
    samples: &[f32],
    engine: &mut FftEngine,
    sample_rate: u32,
    n_bands: usize,
    agc: Option<&mut AgcState>,
) -> Vec<f32> {
    let mut mags = Vec::new();
    engine.compute(samples, &mut mags);

    let boundaries = log_band_boundaries(engine.size(), sample_rate, n_bands);
    let mut bands: Vec<f32> = boundaries
        .iter()
        .map(|&(lo, hi)| {
            let slice = &mags[lo..hi.min(mags.len())];
            if slice.is_empty() {
                0.0
            } else {
                slice.iter().sum::<f32>() / slice.len() as f32
            }
        })
        .collect();

    if let Some(agc) = agc {
        let peak_band = bands.iter().cloned().fold(0.0_f32, f32::max);
        let norm = agc.normalize(peak_band);
        let scale = if peak_band > 1e-9 { norm / peak_band } else { 1.0 };
        for b in &mut bands {
            *b *= scale;
        }
    }

    bands
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn band_count_matches() {
        let boundaries = log_band_boundaries(2048, 44100, 128);
        assert_eq!(boundaries.len(), 128);
    }

    #[test]
    fn boundaries_are_ordered() {
        let boundaries = log_band_boundaries(2048, 44100, 128);
        for (lo, hi) in &boundaries {
            assert!(lo < hi, "lo={lo} should be < hi={hi}");
        }
    }

    #[test]
    fn spectrum_length() {
        let mut engine = FftEngine::new(2048);
        let samples = vec![0.0_f32; 2048];
        let bands = spectrum(&samples, &mut engine, 44100, 128, None);
        assert_eq!(bands.len(), 128);
    }
}

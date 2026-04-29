use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::agc::AgcState;
use crate::fft::FftEngine;

type BandKey = (usize, u32, usize); // (fft_size, sample_rate, n_bands)

static BAND_CACHE: OnceLock<Mutex<HashMap<BandKey, Vec<(usize, usize)>>>> = OnceLock::new();

/// MIDI note number to center frequency in Hz. Standard equal temperament, A4 = 440 Hz.
pub fn midi_note_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)
}

/// Return the FFT bin index range `[lo, hi)` for each MIDI note from A0 (21)
/// to G9 (127), inclusive. Each band is bounded by the geometric midpoints
/// between adjacent note center frequencies. Results are cached.
///
/// When `n_bands` does not equal 107 (the MIDI A0–G9 count), falls back to
/// generic logarithmic spacing so callers using a custom band count still work.
pub fn log_band_boundaries(fft_size: usize, sample_rate: u32, n_bands: usize) -> Vec<(usize, usize)> {
    let cache = BAND_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = cache.lock().unwrap();
    let key = (fft_size, sample_rate, n_bands);
    if let Some(v) = map.get(&key) {
        return v.clone();
    }

    let nyquist = sample_rate as f32 / 2.0;
    // MIDI A0 = note 21, G9 = note 127  →  107 notes
    const MIDI_FIRST: u8 = 21;
    const MIDI_LAST: u8 = 127;
    const MIDI_COUNT: usize = (MIDI_LAST - MIDI_FIRST + 1) as usize; // 107

    let boundaries = if n_bands == MIDI_COUNT {
        // Build per-note center frequencies, then derive half-open band edges
        // as geometric midpoints between adjacent centers.
        let centers: Vec<f32> = (MIDI_FIRST..=MIDI_LAST)
            .map(midi_note_to_hz)
            .collect();

        let mut boundaries = Vec::with_capacity(MIDI_COUNT);
        for (i, &center) in centers.iter().enumerate() {
            // Lower edge: geometric mean of this and previous center (or half of
            // this center for the lowest note).
            let f_lo = if i == 0 {
                center / 2.0_f32.powf(1.0 / 24.0) // half-semitone below
            } else {
                (centers[i - 1] * center).sqrt()
            };
            // Upper edge: geometric mean of this and next center (or a
            // half-semitone above for the highest note).
            let f_hi = if i == MIDI_COUNT - 1 {
                center * 2.0_f32.powf(1.0 / 24.0) // half-semitone above
            } else {
                (center * centers[i + 1]).sqrt()
            };

            let f_hi = f_hi.min(nyquist);
            let bin_lo = (f_lo * fft_size as f32 / sample_rate as f32).round() as usize;
            let bin_hi = (f_hi * fft_size as f32 / sample_rate as f32).round() as usize;
            let bin_lo = bin_lo.min(fft_size / 2);
            let bin_hi = bin_hi.max(bin_lo + 1).min(fft_size / 2 + 1);
            boundaries.push((bin_lo, bin_hi));
        }
        boundaries
    } else {
        // Generic logarithmic fallback for non-standard band counts.
        let f_low: f32 = 20.0;
        let log_low = f_low.log2();
        let log_high = nyquist.log2();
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
        boundaries
    };

    map.insert(key, boundaries.clone());
    boundaries
}

/// Convert a frequency in Hz to the nearest band index.
///
/// For 107-band MIDI-note spectra (A0–G9) finds the MIDI note whose center
/// frequency is closest in log space. For other band counts uses the same log₂
/// spacing as the generic fallback in [`log_band_boundaries`].
pub fn hz_to_band(hz: f32, sample_rate: u32, n_bands: usize) -> usize {
    const MIDI_FIRST: u8 = 21;
    const MIDI_LAST: u8 = 127;
    const MIDI_COUNT: usize = (MIDI_LAST - MIDI_FIRST + 1) as usize;

    if n_bands == MIDI_COUNT {
        if hz <= midi_note_to_hz(MIDI_FIRST) {
            return 0;
        }
        if hz >= midi_note_to_hz(MIDI_LAST) {
            return MIDI_COUNT - 1;
        }
        // Find the note whose center is nearest in log space.
        let log_hz = hz.log2();
        let mut best = 0usize;
        let mut best_dist = f32::MAX;
        for note in MIDI_FIRST..=MIDI_LAST {
            let dist = (midi_note_to_hz(note).log2() - log_hz).abs();
            let idx = (note - MIDI_FIRST) as usize;
            if dist < best_dist {
                best_dist = dist;
                best = idx;
            }
        }
        return best;
    }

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
        let boundaries = log_band_boundaries(2048, 44100, 107);
        assert_eq!(boundaries.len(), 107);
    }

    #[test]
    fn boundaries_are_ordered() {
        let boundaries = log_band_boundaries(2048, 44100, 107);
        for (lo, hi) in &boundaries {
            assert!(lo < hi, "lo={lo} should be < hi={hi}");
        }
    }

    #[test]
    fn spectrum_length() {
        let mut engine = FftEngine::new(2048);
        let samples = vec![0.0_f32; 2048];
        let bands = spectrum(&samples, &mut engine, 44100, 107, None);
        assert_eq!(bands.len(), 107);
    }

    #[test]
    fn midi_a4_is_440hz() {
        let hz = midi_note_to_hz(69);
        assert!((hz - 440.0).abs() < 0.01, "A4 should be 440 Hz, got {hz}");
    }

    #[test]
    fn midi_a0_band_is_zero() {
        let band = hz_to_band(27.5, 44100, 107);
        assert_eq!(band, 0);
    }

    #[test]
    fn midi_a4_maps_to_correct_band() {
        // A4 = MIDI 69, which is index 69 - 21 = 48 in the A0-based layout
        let band = hz_to_band(440.0, 44100, 107);
        assert_eq!(band, 48);
    }
}

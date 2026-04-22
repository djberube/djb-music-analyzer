use analyzer_core::{Beat, BeatDetector, BeatDetectorRegistration};
use plugin_beats_autocorr::AutocorrOnsetDetector;
use plugin_beats_fft_flux::FftFluxDetector;
use plugin_beats_spectral_flux::SpectralFluxDetector;
use plugin_beats_wavelet::WaveletDetector;

// Fraction of the estimated beat interval used as the cluster merge window.
// 5% of a 500ms beat interval = 25ms; of a 300ms interval = 15ms.
const CLUSTER_WINDOW_FRAC: f64 = 0.05;

// Absolute bounds on the cluster window so it remains sensible when the BPM
// estimate is absent or extreme.
const CLUSTER_WINDOW_MIN_MS: u64 = 20;
const CLUSTER_WINDOW_MAX_MS: u64 = 100;

// Default cluster window used before enough beats have accumulated to estimate
// a beat interval.
const CLUSTER_WINDOW_DEFAULT_MS: u64 = 30;

// A beat is only emitted if at least this many detectors agreed on it.
// With 4 detectors, requiring 3 votes means three must agree — reduces false
// positives from off-beat transients that only two detectors catch.
const MIN_VOTES: usize = 3;

// Per-detector weights for computing the merged strength.
const WEIGHT_SPECTRAL_FLUX: f32 = 1.0;
const WEIGHT_AUTOCORR: f32 = 1.0;
const WEIGHT_FFT_FLUX: f32 = 0.8;
const WEIGHT_WAVELET: f32 = 0.9;

pub struct CombinedDetector {
    spectral_flux: SpectralFluxDetector,
    autocorr: AutocorrOnsetDetector,
    fft_flux: FftFluxDetector,
    wavelet: WaveletDetector,
    /// Timestamps of the last few confirmed output beats, used to estimate the
    /// current beat interval and scale the cluster window.
    recent_beat_times: std::collections::VecDeque<u64>,
}

impl Default for CombinedDetector {
    fn default() -> Self {
        Self {
            spectral_flux: SpectralFluxDetector::default(),
            autocorr: AutocorrOnsetDetector::default(),
            fft_flux: FftFluxDetector::default(),
            wavelet: WaveletDetector::default(),
            recent_beat_times: std::collections::VecDeque::with_capacity(9),
        }
    }
}

/// Estimate the median inter-beat interval from the last N beat timestamps.
/// Returns `None` if fewer than 2 beats are available.
fn median_ibi_ms(times: &std::collections::VecDeque<u64>) -> Option<f64> {
    if times.len() < 2 {
        return None;
    }
    let mut ibis: Vec<f64> = times
        .iter()
        .zip(times.iter().skip(1))
        .map(|(&a, &b)| (b - a) as f64)
        .collect();
    ibis.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap());
    Some(ibis[ibis.len() / 2])
}

fn cluster_window_ms(recent: &std::collections::VecDeque<u64>) -> u64 {
    if let Some(ibi) = median_ibi_ms(recent) {
        let w = (ibi * CLUSTER_WINDOW_FRAC).round() as u64;
        w.clamp(CLUSTER_WINDOW_MIN_MS, CLUSTER_WINDOW_MAX_MS)
    } else {
        CLUSTER_WINDOW_DEFAULT_MS
    }
}

/// Merge beats from multiple detectors into a single deduplicated list.
///
/// Algorithm:
///   1. Collect all (time_ms, strength, weight) tuples from every detector.
///   2. Sort by time.
///   3. Greedily cluster: any beat within `window_ms` of the cluster's
///      earliest timestamp is added to the cluster.
///   4. For each cluster, compute a weighted-average timestamp and strength,
///      then emit only if at least MIN_VOTES detectors contributed.
// (time_ms, strength, energy, detector_weight)
fn merge(tagged: &mut Vec<(u64, f32, f32, f32)>, window_ms: u64) -> Vec<Beat> {
    if tagged.is_empty() { return Vec::new(); }
    tagged.sort_unstable_by_key(|&(t, _, _, _)| t);

    let mut result = Vec::new();
    let mut i = 0;

    while i < tagged.len() {
        let cluster_start = tagged[i].0;
        let mut sum_time_w = 0.0_f64;
        let mut sum_strength_w = 0.0_f32;
        let mut sum_energy_w = 0.0_f32;
        let mut sum_w = 0.0_f32;
        let mut votes = 0usize;

        while i < tagged.len() && tagged[i].0 - cluster_start <= window_ms {
            let (t, s, e, w) = tagged[i];
            sum_time_w += t as f64 * w as f64;
            sum_strength_w += s * w;
            sum_energy_w += e * w;
            sum_w += w;
            votes += 1;
            i += 1;
        }

        if votes >= MIN_VOTES && sum_w > 0.0 {
            result.push(Beat {
                time_ms: (sum_time_w / sum_w as f64) as u64,
                strength: (sum_strength_w / sum_w).clamp(0.0, 1.0),
                energy: Some(sum_energy_w / sum_w),
            });
        }
    }

    result
}

impl BeatDetector for CombinedDetector {
    fn process_frame(&mut self, spectrum: &[f32], sample_rate: u32) -> Vec<Beat> {
        let sf_beats = self.spectral_flux.process_frame(spectrum, sample_rate);
        let ac_beats = self.autocorr.process_frame(spectrum, sample_rate);
        let ff_beats = self.fft_flux.process_frame(spectrum, sample_rate);
        let wv_beats = self.wavelet.process_frame(spectrum, sample_rate);

        let window_ms = cluster_window_ms(&self.recent_beat_times);

        let mut tagged: Vec<(u64, f32, f32, f32)> = Vec::new();

        for b in sf_beats { tagged.push((b.time_ms, b.strength, b.energy.unwrap_or(0.0), WEIGHT_SPECTRAL_FLUX)); }
        for b in ac_beats  { tagged.push((b.time_ms, b.strength, b.energy.unwrap_or(0.0), WEIGHT_AUTOCORR)); }
        for b in ff_beats  { tagged.push((b.time_ms, b.strength, b.energy.unwrap_or(0.0), WEIGHT_FFT_FLUX)); }
        for b in wv_beats  { tagged.push((b.time_ms, b.strength, b.energy.unwrap_or(0.0), WEIGHT_WAVELET)); }

        let beats = merge(&mut tagged, window_ms);

        // Track recent output beat times for adaptive window estimation.
        for b in &beats {
            if self.recent_beat_times.len() >= 8 {
                self.recent_beat_times.pop_front();
            }
            self.recent_beat_times.push_back(b.time_ms);
        }

        beats
    }

    fn reset(&mut self) {
        self.spectral_flux.reset();
        self.autocorr.reset();
        self.fft_flux.reset();
        self.wavelet.reset();
        self.recent_beat_times.clear();
    }

    fn name(&self) -> &'static str { "combined" }
}

inventory::submit!(BeatDetectorRegistration {
    name: "combined",
    build: || Box::new(CombinedDetector::default()),
});

#[cfg(test)]
mod tests {
    use super::*;

    fn silent() -> Vec<f32> { vec![0.0; 128] }
    fn burst() -> Vec<f32> { vec![1.0; 128] }

    #[test]
    fn no_beats_on_silence() {
        let mut d = CombinedDetector::default();
        for _ in 0..200 {
            assert!(d.process_frame(&silent(), 44100).is_empty());
        }
    }

    #[test]
    fn detects_burst() {
        let mut d = CombinedDetector::default();
        // Warm up all sub-detectors past their history windows
        for _ in 0..90 { d.process_frame(&silent(), 44100); }
        assert!(!d.process_frame(&burst(), 44100).is_empty());
    }

    #[test]
    fn merged_strength_is_normalized() {
        let mut d = CombinedDetector::default();
        for _ in 0..90 { d.process_frame(&silent(), 44100); }
        let beats = d.process_frame(&burst(), 44100);
        for b in &beats {
            assert!(b.strength >= 0.0 && b.strength <= 1.0);
        }
    }
}

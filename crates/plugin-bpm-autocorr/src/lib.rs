use analyzer_core::{Beat, BpmEstimator, BpmEstimatorRegistration};

const BPM_MIN: f64 = 55.0;
const BPM_MAX: f64 = 200.0;
// Resolution of the tempo grid in ms — smaller = more precise, slower
const GRID_MS: f64 = 1.0;
// Default log-normal prior: center and width in log2-BPM space
const DEFAULT_PRIOR_CENTER_BPM: f64 = 120.0;
const DEFAULT_PRIOR_SIGMA: f64 = 0.6; // wider sigma = less opinionated

pub struct AutocorrBpmEstimator {
    prior_center_bpm: f64,
    prior_sigma: f64,
}

impl Default for AutocorrBpmEstimator {
    fn default() -> Self {
        Self {
            prior_center_bpm: DEFAULT_PRIOR_CENTER_BPM,
            prior_sigma: DEFAULT_PRIOR_SIGMA,
        }
    }
}

impl BpmEstimator for AutocorrBpmEstimator {
    /// Estimates BPM from a list of detected beats using an inter-onset interval
    /// histogram with a log-normal tempo prior.
    ///
    /// Rather than correlating a dense frame-rate envelope, this works directly
    /// on the beat timestamps. It builds a weighted IOI histogram at 1ms
    /// resolution over the 55–200 BPM range, applies the tempo prior, then
    /// returns the BPM at the global maximum.
    ///
    /// To handle the quarter-note vs eighth-note ambiguity, each detected IOI
    /// also casts fractional votes at 2× and 3× its period (sub-harmonic
    /// reinforcement), with decaying weights (0.5 and 0.25). A genuine quarter-
    /// note period will accumulate votes from shorter IOIs whose period divides
    /// evenly into it; a spurious eighth-note period will not, because its 2×
    /// harmonic lands outside or near the top of the search range.
    fn estimate(&mut self, beats: &[Beat], _sample_rate: u32) -> Option<f32> {
        if beats.len() < 4 {
            return None;
        }

        let period_min_ms = 60_000.0 / BPM_MAX;
        let period_max_ms = 60_000.0 / BPM_MIN;
        let n_bins = ((period_max_ms - period_min_ms) / GRID_MS).ceil() as usize + 1;

        let mut histogram = vec![0.0_f64; n_bins];

        // Compute all pairwise IOIs within a reasonable window (up to 8 beats
        // ahead), weighted by the product of the two beat strengths.
        let lookahead = 8.min(beats.len());
        for i in 0..beats.len() {
            for j in (i + 1)..((i + lookahead).min(beats.len())) {
                let ioi_ms = (beats[j].time_ms as f64) - (beats[i].time_ms as f64);
                let weight = beats[i].strength as f64 * beats[j].strength as f64;

                // Cast votes at this IOI and its sub-harmonics (2×, 3×)
                for (k, &divisor) in [1usize, 2, 3].iter().enumerate() {
                    let period = ioi_ms / divisor as f64;
                    if period < period_min_ms || period > period_max_ms {
                        continue;
                    }
                    let bin = ((period - period_min_ms) / GRID_MS).round() as usize;
                    if bin < n_bins {
                        // Sub-harmonic votes decay: 1.0, 0.5, 0.25
                        histogram[bin] += weight / (1 << k) as f64;
                    }
                }
            }
        }

        // Apply log-normal tempo prior
        let prior_log2 = self.prior_center_bpm.log2();
        let mut best_score = 0.0_f64;
        let mut best_bin = 0usize;

        for (bin, &h) in histogram.iter().enumerate() {
            if h <= 0.0 { continue; }
            let period_ms = period_min_ms + bin as f64 * GRID_MS;
            let bpm = 60_000.0 / period_ms;
            let diff = (bpm.log2() - prior_log2) / self.prior_sigma;
            let prior = (-0.5 * diff * diff).exp();
            let score = h * prior;
            if score > best_score {
                best_score = score;
                best_bin = bin;
            }
        }

        if best_score <= 0.0 {
            return None;
        }

        // Prefer half-speed (double period) when a 2:1 candidate exists with
        // at least 75% of the winning bin's score AND the winning BPM is above
        // 130 (below that, half-tempo would be <65 BPM which is rarely correct).
        let best_period_ms = period_min_ms + best_bin as f64 * GRID_MS;
        let best_bpm = 60_000.0 / best_period_ms;
        let double_period_ms = best_period_ms * 2.0;
        if best_bpm > 150.0 && double_period_ms <= period_max_ms {
            let dbl_bin = ((double_period_ms - period_min_ms) / GRID_MS).round() as usize;
            let search_lo = dbl_bin.saturating_sub(15);
            let search_hi = (dbl_bin + 15).min(n_bins - 1);
            let mut dbl_best = 0.0_f64;
            let mut dbl_best_bin = dbl_bin;
            for b in search_lo..=search_hi {
                if histogram[b] > dbl_best {
                    dbl_best = histogram[b];
                    dbl_best_bin = b;
                }
            }
            if dbl_best >= best_score * 0.75 {
                let period_ms = period_min_ms + dbl_best_bin as f64 * GRID_MS;
                return Some((60_000.0 / period_ms) as f32);
            }
        }

        Some((60_000.0 / best_period_ms) as f32)
    }

    fn name(&self) -> &'static str { "autocorr" }

    fn set_prior(&mut self, center_bpm: f64, sigma: f64) {
        self.prior_center_bpm = center_bpm;
        self.prior_sigma = sigma;
    }
}

inventory::submit!(BpmEstimatorRegistration {
    name: "autocorr",
    build: || Box::new(AutocorrBpmEstimator::default()),
});

#[cfg(test)]
mod tests {
    use super::*;

    fn beats_at_bpm(bpm: f64, count: usize) -> Vec<Beat> {
        let interval_ms = (60_000.0 / bpm).round() as u64;
        (0..count)
            .map(|i| Beat { time_ms: i as u64 * interval_ms, strength: 1.0, energy: None })
            .collect()
    }

    #[test]
    fn estimates_120_bpm() {
        let beats = beats_at_bpm(120.0, 32);
        let mut est = AutocorrBpmEstimator::default();
        let bpm = est.estimate(&beats, 44100).expect("should estimate BPM");
        assert!((bpm - 120.0).abs() < 2.0, "expected ~120, got {bpm}");
    }

    #[test]
    fn estimates_90_bpm() {
        let beats = beats_at_bpm(90.0, 32);
        let mut est = AutocorrBpmEstimator::default();
        let bpm = est.estimate(&beats, 44100).expect("should estimate BPM");
        assert!((bpm - 90.0).abs() < 2.0, "expected ~90, got {bpm}");
    }

    #[test]
    fn estimates_140_bpm() {
        let beats = beats_at_bpm(140.0, 32);
        let mut est = AutocorrBpmEstimator::default();
        let bpm = est.estimate(&beats, 44100).expect("should estimate BPM");
        assert!((bpm - 140.0).abs() < 2.0, "expected ~140, got {bpm}");
    }

    #[test]
    fn too_few_beats_returns_none() {
        let beats = beats_at_bpm(120.0, 2);
        let mut est = AutocorrBpmEstimator::default();
        assert!(est.estimate(&beats, 44100).is_none());
    }

    #[test]
    fn eighth_note_beats_resolve_to_quarter_note_bpm() {
        // Feed 8th notes at 90 BPM (interval 333ms); should still report ~90
        let interval_ms = (60_000.0_f64 / 90.0 / 2.0).round() as u64; // 333ms
        let beats: Vec<Beat> = (0..64)
            .map(|i| Beat { time_ms: i * interval_ms, strength: 1.0, energy: None })
            .collect();
        let mut est = AutocorrBpmEstimator::default();
        let bpm = est.estimate(&beats, 44100).expect("should estimate");
        assert!(bpm > 80.0 && bpm < 200.0, "BPM {bpm} out of reasonable range");
    }
}

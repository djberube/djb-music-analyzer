#[derive(Debug, Clone)]
pub struct AnalyzerConfig {
    pub beat_detector: String,
    pub bpm_estimator: String,
    pub key_detector: String,
    pub pitch_detector: String,
    pub sample_rate: u32,
    /// Short analysis window in samples (beat/pitch detection). Default: 2048.
    ///
    /// When `None`, this is computed from `target_frame_ms` and `sample_rate`
    /// at analysis time so the frame duration stays constant across sample rates.
    pub short_buf_size: Option<usize>,
    /// Long analysis window in samples (key detection). Default: 262144.
    pub long_buf_size: usize,
    pub num_bands: usize,
    /// Subset of analyzers to run. Empty means all enabled.
    pub enabled_analyzers: Vec<String>,
    /// Target short-window frame duration in milliseconds. Used to compute
    /// `short_buf_size` when it is `None`. Default: 46.4 ms (~2048 @ 44.1 kHz).
    pub target_frame_ms: f32,
    /// YIN pitch-detection threshold. Lower = more sensitive but more false
    /// positives on noisy material. Default: 0.1.
    pub yin_threshold: f32,
    /// Log-normal BPM prior center in BPM. Default: 120.0.
    pub bpm_prior_center: f64,
    /// Log-normal BPM prior width in log₂-BPM units. Default: 0.6.
    pub bpm_prior_sigma: f64,
}

impl Default for AnalyzerConfig {
    fn default() -> Self {
        Self {
            beat_detector: "spectral-flux".into(),
            bpm_estimator: "autocorr".into(),
            key_detector: "krumhansl-schmuckler".into(),
            pitch_detector: "yin".into(),
            sample_rate: 44100,
            short_buf_size: None,
            long_buf_size: 262144,
            num_bands: 128,
            enabled_analyzers: vec![],
            target_frame_ms: 46.4,
            yin_threshold: 0.1,
            bpm_prior_center: 120.0,
            bpm_prior_sigma: 0.6,
        }
    }
}

impl AnalyzerConfig {
    /// Resolve the short buffer size: use the explicit value if set, otherwise
    /// derive from `target_frame_ms` and `sample_rate`.
    pub fn resolved_short_buf_size(&self) -> usize {
        if let Some(sz) = self.short_buf_size {
            return sz;
        }
        let exact = self.sample_rate as f32 * self.target_frame_ms / 1000.0;
        (exact.ceil() as usize).next_power_of_two().max(64)
    }
}

impl AnalyzerConfig {
    pub fn with_beat_detector(mut self, name: &str) -> Self {
        self.beat_detector = name.into();
        self
    }

    pub fn with_bpm_estimator(mut self, name: &str) -> Self {
        self.bpm_estimator = name.into();
        self
    }

    pub fn with_key_detector(mut self, name: &str) -> Self {
        self.key_detector = name.into();
        self
    }

    pub fn with_pitch_detector(mut self, name: &str) -> Self {
        self.pitch_detector = name.into();
        self
    }
}

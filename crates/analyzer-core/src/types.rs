use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AnalysisResult {
    pub bpm: Option<f32>,
    pub key: Option<KeyResult>,
    pub beats: Vec<Beat>,
    pub pitch_hz: Option<f32>,
    pub frequency_bands: FrequencyBands,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Beat {
    /// Onset time from the start of the audio, in milliseconds.
    pub time_ms: u64,
    /// Normalized onset strength, 0.0–1.0.
    pub strength: f32,
    /// Absolute frame energy at the time of this beat (pre-AGC, mean band level).
    /// Used for post-processing noise floor filtering.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub energy: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyResult {
    /// Note name, e.g. "C", "F#", "Bb".
    pub note: String,
    /// "major" or "minor".
    pub mode: String,
    /// Camelot wheel position, e.g. "8B".
    pub camelot: String,
    /// Pearson correlation confidence, 0.0–1.0.
    pub confidence: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FrequencyBands {
    /// 27–60 Hz: kick drum range.
    pub kick: f32,
    /// 60–200 Hz: sub-bass / bassline range.
    pub sub_bass: f32,
    /// 5000–12000 Hz: hi-hat / cymbal range.
    pub hi_hat: f32,
    /// All 128 logarithmic bands. Omitted from JSON when empty to keep output
    /// compact; populate with `--bands` flag if needed.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub full: Vec<f32>,
}

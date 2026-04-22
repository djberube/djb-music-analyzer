use thiserror::Error;

#[derive(Debug, Error)]
pub enum AnalyzerError {
    #[error("unknown beat detector: '{0}' (run list-analyzers to see available implementations)")]
    UnknownBeatDetector(String),

    #[error("unknown BPM estimator: '{0}' (run list-analyzers to see available implementations)")]
    UnknownBpmEstimator(String),

    #[error("unknown key detector: '{0}' (run list-analyzers to see available implementations)")]
    UnknownKeyDetector(String),

    #[error("unknown pitch detector: '{0}' (run list-analyzers to see available implementations)")]
    UnknownPitchDetector(String),

    #[error("audio decode error: {0}")]
    AudioDecode(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

use std::path::Path;

use analyzer_core::{Analyzer, AnalyzerConfig};

pub fn run(
    file: &Path,
    beat_detector: &str,
    bpm_estimator: &str,
    key_detector: &str,
    pitch_detector: &str,
    output: Option<&Path>,
    pretty: bool,
    include_bands: bool,
) -> anyhow::Result<()> {
    let config = AnalyzerConfig::default()
        .with_beat_detector(beat_detector)
        .with_bpm_estimator(bpm_estimator)
        .with_key_detector(key_detector)
        .with_pitch_detector(pitch_detector);

    let mut analyzer = Analyzer::new(config)?;
    let mut result = analyzer.analyze_file(file)?;

    if !include_bands {
        result.frequency_bands.full.clear();
    }

    let json = if pretty {
        serde_json::to_string_pretty(&result)?
    } else {
        serde_json::to_string(&result)?
    };

    match output {
        Some(path) => std::fs::write(path, &json)?,
        None => println!("{json}"),
    }

    Ok(())
}

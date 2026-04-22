mod commands;

use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

// Pull in all plugin crates so their inventory::submit! calls are linked.
use plugin_beats_autocorr as _;
use plugin_beats_combined as _;
use plugin_beats_energy as _;
use plugin_beats_fft_flux as _;
use plugin_beats_spectral_flux as _;
use plugin_beats_wavelet as _;
use plugin_bpm_autocorr as _;
use plugin_key_krumhansl as _;
use plugin_key_template as _;
use plugin_pitch_yin as _;

#[derive(Parser)]
#[command(
    name = "djb-music-analyzer",
    about = "Extract beats, BPM, key, and pitch from audio files",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Analyze an audio file and print results as JSON.
    Analyze {
        /// Path to a WAV file.
        file: PathBuf,

        /// Beat detector implementation to use.
        #[arg(long, default_value = "combined")]
        beat_detector: String,

        /// BPM estimator implementation to use.
        #[arg(long, default_value = "autocorr")]
        bpm_estimator: String,

        /// Key detector implementation to use.
        #[arg(long, default_value = "krumhansl-schmuckler")]
        key_detector: String,

        /// Pitch detector implementation to use.
        #[arg(long, default_value = "yin")]
        pitch_detector: String,

        /// Write output to a file instead of stdout.
        #[arg(long)]
        output: Option<PathBuf>,

        /// Output format.
        #[arg(long, default_value = "pretty", value_enum)]
        format: OutputFormat,

        /// Include all 128 frequency bands in output.
        #[arg(long)]
        bands: bool,
    },

    /// List all available analyzer implementations.
    ListAnalyzers,
}

#[derive(ValueEnum, Clone)]
enum OutputFormat {
    Json,
    Pretty,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match &cli.command {
        Commands::Analyze {
            file,
            beat_detector,
            bpm_estimator,
            key_detector,
            pitch_detector,
            output,
            format,
            bands,
        } => {
            commands::analyze::run(
                file,
                beat_detector,
                bpm_estimator,
                key_detector,
                pitch_detector,
                output.as_deref(),
                matches!(format, OutputFormat::Pretty),
                *bands,
            )?;
        }
        Commands::ListAnalyzers => {
            commands::list_analyzers::run();
        }
    }

    Ok(())
}

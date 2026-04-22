# djb-music-analyzer

Audio analysis library and CLI for extracting musical features from audio — beats, BPM, key, notes, and more — with output to JSON or in-memory structures.

Built around a plugin architecture: each analysis capability (beat detection, key detection, pitch tracking, etc.) is an independent plugin. Multiple implementations of the same capability can coexist, and the active implementation is user-selectable at runtime. Shared DSP primitives live in a utility crate consumed by all plugins.

## Features

- Beat and kick drum detection with BPM estimation
- Musical key detection via Krumhansl-Schmuckler chromagram correlation (Camelot wheel)
- Hi-hat and cymbal onset detection
- Frequency band energy extraction
- Plugin architecture: swap or extend any analyzer without touching the rest of the system
- Multiple implementations per capability, selectable by configuration or flag
- Use as a CLI (outputs JSON) or embed as a library (in-memory structs)

## Supported platforms

| OS | Audio backend |
|----|---------------|
| **Linux** | PulseAudio / PipeWire |
| **macOS** | Core Audio |
| **Windows** | WASAPI |

## Requirements

### Linux (Fedora/Bazzite)

```bash
sudo dnf install -y rust cargo alsa-lib-devel pulseaudio-libs-devel
```

### macOS

```bash
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### Windows

- Rust toolchain (rustup)
- [MSVC Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) or MinGW-w64

## Installation

### As a CLI

```bash
cargo install djb-music-analyzer
```

Or build from source:

```bash
git clone https://github.com/djberube/djb-music-analyzer
cd djb-music-analyzer
cargo build --release
./target/release/djb-music-analyzer --help
```

### As a library

```toml
[dependencies]
djb-music-analyzer = "0.1"
```

## Usage

### CLI

```bash
# Analyze a file and print all detected features as JSON
djb-music-analyzer analyze track.wav

# Select specific analyzers
djb-music-analyzer analyze track.wav --analyzers beats,key

# Choose a specific implementation for an analyzer
djb-music-analyzer analyze track.wav --beat-detector spectral-flux
djb-music-analyzer analyze track.wav --key-detector krumhansl-schmuckler

# List available analyzers and their implementations
djb-music-analyzer list-analyzers

# Write output to a file
djb-music-analyzer analyze track.wav --output results.json
```

### Flags

| Flag | Default | Description |
|------|---------|-------------|
| `--analyzers` | all | Comma-separated list of analyzers to run |
| `--beat-detector` | spectral-flux | Beat detector implementation to use |
| `--key-detector` | krumhansl-schmuckler | Key detector implementation to use |
| `--output` | stdout | Output file path (default: stdout) |
| `--format` | json | Output format: `json`, `pretty` |
| `--list-analyzers` | — | Print available analyzers and exit |

### Library

```rust
use djb_music_analyzer::{Analyzer, AnalyzerConfig, Feature};

let config = AnalyzerConfig::default()
    .with_beat_detector("spectral-flux")
    .with_key_detector("krumhansl-schmuckler");

let analyzer = Analyzer::new(config)?;
let result = analyzer.analyze_file("track.wav")?;

println!("BPM: {:.1}", result.bpm);
println!("Key: {}", result.key.camelot());
println!("Beats: {:?}", result.beats);
```

Or stream audio in real time:

```rust
use djb_music_analyzer::{Analyzer, AnalyzerConfig};

let analyzer = Analyzer::new(AnalyzerConfig::default())?;
let mut session = analyzer.start_stream()?;

// Feed audio frames as they arrive
session.push_samples(&samples)?;

// Read current analysis state
let state = session.current_state();
println!("BPM: {:.1}", state.bpm);
```

## Output format

```json
{
  "bpm": 140.2,
  "key": {
    "note": "C",
    "mode": "major",
    "camelot": "8B",
    "confidence": 0.87
  },
  "beats": [
    { "time_ms": 0, "strength": 0.91 },
    { "time_ms": 428, "strength": 0.76 }
  ],
  "sections": [
    { "start_ms": 0, "end_ms": 32000, "type": "intro" }
  ],
  "frequency_bands": {
    "sub_bass": 0.62,
    "kick": 0.88,
    "hi_hat": 0.44
  }
}
```

## Architecture

```
djb-music-analyzer/
  crates/
    analyzer-core/           Plugin registry, trait definitions, AnalysisResult types
    analyzer-cli/            CLI entry point, flag parsing, JSON serialization
    dsp-utils/               FFT, Hann window, chromagram, logarithmic band binning
    plugin-beats-spectral-flux/     Beat detector: spectral flux onset detection
    plugin-beats-energy/            Beat detector: simple energy threshold (alternative)
    plugin-key-krumhansl/           Key detector: Krumhansl-Schmuckler correlation
    plugin-key-template/            Key detector: template matching (alternative)
    plugin-pitch-yin/               Pitch tracker: YIN algorithm
    audio-capture/           Audio device enumeration and streaming (platform-specific)
```

The `analyzer-core` crate defines the `BeatDetector`, `KeyDetector`, and `PitchDetector` traits. Plugins implement these traits and register themselves with the plugin registry at startup. The CLI and library API both resolve implementations by name at runtime — adding a new implementation is a matter of writing a new crate that implements the appropriate trait and registering it.

`dsp-utils` provides the FFT, windowing, and spectral primitives shared across all analyzer plugins, so each plugin focuses purely on its detection algorithm rather than low-level signal processing.

## Audio pipeline

```
Audio Input (file or stream)
        |
        v
  audio-capture (platform-specific decoding/capture)
        |
        +---> Short buffer (2048 samples, ~46ms @ 44.1kHz)
        |         |
        |         +---> dsp_utils::spectrum() -> 128 logarithmic bands
        |         |         |
        |         |         +---> BeatDetector plugin (spectral flux or energy)
        |         |         +---> Band energy features (sub-bass, kick, hi-hat)
        |         |
        |         +---> Raw samples -> PitchDetector plugin (YIN or alternative)
        |
        +---> Long buffer (262144 samples, ~5.9s)
                  |
                  +---> dsp_utils::chromagram() (every ~2s)
                            |
                            +---> KeyDetector plugin (Krumhansl-Schmuckler or alternative)
                            +---> Camelot position + confidence score
```

## Beat detection

### Default: spectral flux (`plugin-beats-spectral-flux`)

**Kick drum (27-60 Hz)**

1. Compute average energy across kick frequency bands
2. AGC normalization against rolling peak (decay 0.9995/frame)
3. Exponential smoothing (alpha 0.35)
4. Flux: `normalized_energy - previous_smoothed`
5. Onset when flux > 0.30 and gap > 300ms
6. BPM estimated from average of last 8 kick intervals

**Hi-hat / Cymbal (5-12 kHz)**

Same spectral flux approach with adjusted parameters:
- Flux threshold: 0.30
- AGC decay: 0.9992
- Minimum gap: 60ms

**Alternative: energy threshold (`plugin-beats-energy`)**

A simpler implementation that computes RMS energy per frame and fires on threshold crossings. Less accurate for complex mixes, but faster and more predictable on clean signals. Select with `--beat-detector energy`.

## Key detection

### Default: Krumhansl-Schmuckler (`plugin-key-krumhansl`)

1. FFT on 262144-sample buffer (~5.9s, ~0.17Hz resolution)
2. For each FFT bin from 27.5 Hz to 4.2 kHz, compute pitch class and accumulate magnitude into the chromagram (0=C through 11=B)
3. Normalize chromagram (sum = 1)
4. Pearson correlation against all 24 Krumhansl-Schmuckler profiles (12 major + 12 minor)
5. Highest-correlating profile determines key and mode
6. Run every ~2 seconds; confidence score reported with each result

### Camelot wheel

| Camelot | Key | Mode |
|---------|-----|------|
| 1A / 1B | A♭ / C♭ | minor / major |
| 2A / 2B | E♭ / A♭ | minor / major |
| 3A / 3B | B♭ / E♭ | minor / major |
| 4A / 4B | F / B♭ | minor / major |
| 5A / 5B | C / F | minor / major |
| 6A / 6B | G / C | minor / major |
| 7A / 7B | D / G | minor / major |
| 8A / 8B | A / D | minor / major |
| 9A / 9B | E / A | minor / major |
| 10A / 10B | B / E | minor / major |
| 11A / 11B | F# / B | minor / major |
| 12A / 12B | D♭ / F# | minor / major |

### Alternative: template matching (`plugin-key-template`)**

A lighter-weight approach using static pitch-class templates rather than Krumhansl-Schmuckler profiles. Faster on short buffers; less accurate on dense mixes. Select with `--key-detector template`.

## Plugin system

Analyzers are discovered through the `inventory` crate. Each plugin crate calls `inventory::submit!` to register its implementation at link time — no manual registration step required.

```rust
// Inside plugin-beats-spectral-flux/src/lib.rs
inventory::submit!(BeatDetectorRegistration {
    name: "spectral-flux",
    build: || Box::new(SpectralFluxDetector::default()),
});
```

The core registry collects all registered implementations at startup:

```rust
// Inside analyzer-core/src/registry.rs
for reg in inventory::iter::<BeatDetectorRegistration> {
    registry.register_beat_detector(reg.name, (reg.build)());
}
```

To add a new beat detector, create a new crate, implement `BeatDetector`, submit a registration, and add it as a dependency of `analyzer-cli`. The CLI will expose it automatically via `--beat-detector <name>`.

## DSP utilities (`dsp-utils`)

Shared primitives available to all plugins:

| Function | Description |
|----------|-------------|
| `spectrum(samples, bands)` | FFT + Hann window + logarithmic band binning |
| `chromagram(samples)` | 12-bin pitch class energy from FFT |
| `hann_window(n)` | Precomputed Hann window coefficients |
| `log_band_boundaries(n)` | Logarithmic FFT bin boundaries, cached |
| `rms(samples)` | Root mean square energy |
| `spectral_flux(prev, curr)` | Frame-to-frame spectral difference |

Windowing coefficients and band boundaries are computed once and cached. Buffers are reused across calls to avoid allocation in the hot path.

## AGC (Automatic Gain Control)

Both beat detection and spectral analysis are volume-independent through per-channel AGC:

- **Spectral AGC**: normalizes 128 bands against rolling peak (decay 0.999/frame) — reacts to the structure of the mix, not absolute volume
- **Beat detector AGC**: separate normalization for kick (decay 0.9995) and hi-hat (decay 0.9992) channels

Analysis output is invariant to playback volume. A track analyzed at low gain produces the same BPM, key, and beat timestamps as the same track at full gain.

## Detected frequency ranges

| Feature | Hz range | Bands | Output field |
|---------|----------|-------|--------------|
| Kick drum | 27-60 Hz | 5-20 | `beats`, `bpm`, `frequency_bands.kick` |
| Sub-bass | 60-200 Hz | 20-39 | `frequency_bands.sub_bass` |
| Hi-hat / Cymbal | 5000-12000 Hz | 101-120 | `frequency_bands.hi_hat` |
| Key detection | 27.5-4200 Hz | Direct FFT | `key` |
| Full spectrum | 20-22050 Hz | 0-127 | `frequency_bands.*` |

## Building

```bash
# Build all crates
cargo build --release

# Build CLI only
cargo build --release -p analyzer-cli

# Run tests
cargo test --workspace

# Run with a file
cargo run --release -p analyzer-cli -- analyze track.wav
```

## Dependencies

| Crate | Purpose |
|-------|---------|
| [inventory](https://crates.io/crates/inventory) | Zero-cost plugin registration via distributed `submit!` |
| [rustfft](https://crates.io/crates/rustfft) | FFT implementation |
| [clap](https://crates.io/crates/clap) | CLI argument parsing |
| [serde / serde_json](https://crates.io/crates/serde) | JSON serialization |
| [cpal](https://crates.io/crates/cpal) | Cross-platform audio capture |
| [hound](https://crates.io/crates/hound) | WAV file decoding |

## License

MIT

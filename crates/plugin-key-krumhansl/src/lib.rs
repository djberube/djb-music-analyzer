use analyzer_core::{KeyDetector, KeyDetectorRegistration, KeyResult};

/// Krumhansl-Schmuckler key profiles (Krumhansl 1990).
/// Index 0 = C, 1 = C#/Db, …, 11 = B.
const MAJOR_PROFILE: [f32; 12] =
    [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR_PROFILE: [f32; 12] =
    [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];

/// Camelot wheel positions indexed by (root, is_minor).
/// root 0=C, 1=C#, …, 11=B.
fn camelot_position(root: usize, is_minor: bool) -> String {
    // Map (root, mode) → Camelot number + letter
    // Major keys (B side): C=8B, G=9B, D=10B, A=11B, E=12B, B=1B,
    //                       F#=2B, Db=3B, Ab=4B, Eb=5B, Bb=6B, F=7B
    // Minor keys (A side): A=8A, E=9A, B=10A, F#=11A, C#=12A, G#=1A,
    //                       Eb=2A, Bb=3A, F=4A, C=5A, G=6A, D=7A
    let (number, letter) = if !is_minor {
        // Major
        let n = match root {
            0 => 8,   // C
            1 => 3,   // Db/C#
            2 => 10,  // D
            3 => 5,   // Eb
            4 => 12,  // E
            5 => 7,   // F
            6 => 2,   // F#/Gb
            7 => 9,   // G
            8 => 4,   // Ab
            9 => 11,  // A
            10 => 6,  // Bb
            11 => 1,  // B
            _ => unreachable!(),
        };
        (n, 'B')
    } else {
        // Minor
        let n = match root {
            0 => 5,   // Cm
            1 => 12,  // C#m
            2 => 7,   // Dm
            3 => 2,   // Ebm
            4 => 9,   // Em
            5 => 4,   // Fm
            6 => 11,  // F#m
            7 => 6,   // Gm
            8 => 1,   // G#m/Abm
            9 => 8,   // Am
            10 => 3,  // Bbm
            11 => 10, // Bm
            _ => unreachable!(),
        };
        (n, 'A')
    };
    format!("{number}{letter}")
}

/// Rotate a 12-element profile left by `n` semitones (transpose).
fn rotate(profile: &[f32; 12], n: usize) -> [f32; 12] {
    let mut out = [0.0; 12];
    for i in 0..12 {
        out[i] = profile[(i + n) % 12];
    }
    out
}

/// Pearson correlation coefficient between two 12-bin vectors.
fn pearson(a: &[f32; 12], b: &[f32; 12]) -> f32 {
    let mean_a = a.iter().sum::<f32>() / 12.0;
    let mean_b = b.iter().sum::<f32>() / 12.0;

    let mut num = 0.0_f32;
    let mut denom_a = 0.0_f32;
    let mut denom_b = 0.0_f32;

    for i in 0..12 {
        let da = a[i] - mean_a;
        let db = b[i] - mean_b;
        num += da * db;
        denom_a += da * da;
        denom_b += db * db;
    }

    let denom = (denom_a * denom_b).sqrt();
    if denom < 1e-9 {
        0.0
    } else {
        num / denom
    }
}

#[derive(Default)]
pub struct KrumhanslDetector;

impl KeyDetector for KrumhanslDetector {
    fn detect(&mut self, chroma: &[f32; 12]) -> KeyResult {
        let mut best_r = f32::NEG_INFINITY;
        let mut best_root = 0usize;
        let mut best_minor = false;

        for root in 0..12 {
            let major_r = pearson(chroma, &rotate(&MAJOR_PROFILE, root));
            let minor_r = pearson(chroma, &rotate(&MINOR_PROFILE, root));

            if major_r > best_r {
                best_r = major_r;
                best_root = root;
                best_minor = false;
            }
            if minor_r > best_r {
                best_r = minor_r;
                best_root = root;
                best_minor = true;
            }
        }

        KeyResult {
            note: NOTE_NAMES[best_root].to_string(),
            mode: if best_minor { "minor" } else { "major" }.to_string(),
            camelot: camelot_position(best_root, best_minor),
            confidence: best_r.clamp(0.0, 1.0),
        }
    }

    fn name(&self) -> &'static str {
        "krumhansl-schmuckler"
    }
}

inventory::submit!(KeyDetectorRegistration {
    name: "krumhansl-schmuckler",
    build: || Box::new(KrumhanslDetector),
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pearson_identical_is_one() {
        let p = pearson(&MAJOR_PROFILE, &MAJOR_PROFILE);
        assert!((p - 1.0).abs() < 1e-5, "identical profiles should have r=1, got {p}");
    }

    #[test]
    fn pearson_range() {
        let p = pearson(&MAJOR_PROFILE, &MINOR_PROFILE);
        assert!(p >= -1.0 && p <= 1.0, "pearson out of range: {p}");
    }

    #[test]
    fn c_major_chromagram_returns_c_major() {
        // C major chromagram: energy concentrated in C, E, G (pitch classes 0, 4, 7)
        let mut chroma = [0.0_f32; 12];
        chroma[0] = 1.0; // C
        chroma[4] = 0.8; // E
        chroma[7] = 0.9; // G
        let sum: f32 = chroma.iter().sum();
        for v in &mut chroma {
            *v /= sum;
        }

        let mut det = KrumhanslDetector;
        let result = det.detect(&chroma);
        assert_eq!(result.note, "C");
        assert_eq!(result.mode, "major");
    }

    #[test]
    fn a_minor_chromagram_returns_a_minor() {
        // A minor: A, C, E (pitch classes 9, 0, 4)
        let mut chroma = [0.0_f32; 12];
        chroma[9] = 1.0; // A
        chroma[0] = 0.8; // C
        chroma[4] = 0.7; // E
        let sum: f32 = chroma.iter().sum();
        for v in &mut chroma {
            *v /= sum;
        }

        let mut det = KrumhanslDetector;
        let result = det.detect(&chroma);
        assert_eq!(result.mode, "minor");
    }
}

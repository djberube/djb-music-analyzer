use analyzer_core::{KeyDetector, KeyDetectorRegistration, KeyResult};

/// Binary pitch-class templates for major and minor keys. Each template has
/// a 1.0 for scale degrees present in that key and 0.0 for chromatic notes
/// not in the scale. Matching is by cosine similarity rather than Pearson
/// correlation, which is faster and more predictable on short buffers.
///
/// Major scale degrees relative to root: 0 2 4 5 7 9 11
const MAJOR_TEMPLATE: [f32; 12] = [1., 0., 1., 0., 1., 1., 0., 1., 0., 1., 0., 1.];
/// Natural minor: 0 2 3 5 7 8 10
const MINOR_TEMPLATE: [f32; 12] = [1., 0., 1., 1., 0., 1., 0., 1., 1., 0., 1., 0.];

const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];

fn camelot_position(root: usize, is_minor: bool) -> String {
    let (number, letter) = if !is_minor {
        let n = match root {
            0 => 8, 1 => 3, 2 => 10, 3 => 5, 4 => 12, 5 => 7,
            6 => 2, 7 => 9, 8 => 4, 9 => 11, 10 => 6, 11 => 1,
            _ => unreachable!(),
        };
        (n, 'B')
    } else {
        let n = match root {
            0 => 5, 1 => 12, 2 => 7, 3 => 2, 4 => 9, 5 => 4,
            6 => 11, 7 => 6, 8 => 1, 9 => 8, 10 => 3, 11 => 10,
            _ => unreachable!(),
        };
        (n, 'A')
    };
    format!("{number}{letter}")
}

fn rotate(template: &[f32; 12], n: usize) -> [f32; 12] {
    let mut out = [0.0; 12];
    for i in 0..12 {
        out[i] = template[(i + n) % 12];
    }
    out
}

fn cosine_similarity(a: &[f32; 12], b: &[f32; 12]) -> f32 {
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let mag_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let mag_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if mag_a < 1e-9 || mag_b < 1e-9 {
        0.0
    } else {
        dot / (mag_a * mag_b)
    }
}

#[derive(Default)]
pub struct TemplateDetector;

impl KeyDetector for TemplateDetector {
    fn detect(&mut self, chroma: &[f32; 12]) -> KeyResult {
        let mut best_score = f32::NEG_INFINITY;
        let mut best_root = 0usize;
        let mut best_minor = false;

        for root in 0..12 {
            let major_score = cosine_similarity(chroma, &rotate(&MAJOR_TEMPLATE, root));
            let minor_score = cosine_similarity(chroma, &rotate(&MINOR_TEMPLATE, root));

            if major_score > best_score {
                best_score = major_score;
                best_root = root;
                best_minor = false;
            }
            if minor_score > best_score {
                best_score = minor_score;
                best_root = root;
                best_minor = true;
            }
        }

        KeyResult {
            note: NOTE_NAMES[best_root].to_string(),
            mode: if best_minor { "minor" } else { "major" }.to_string(),
            camelot: camelot_position(best_root, best_minor),
            confidence: best_score.clamp(0.0, 1.0),
        }
    }

    fn name(&self) -> &'static str {
        "template"
    }
}

inventory::submit!(KeyDetectorRegistration {
    name: "template",
    build: || Box::new(TemplateDetector),
});

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

static CACHE: OnceLock<Mutex<HashMap<usize, Vec<f32>>>> = OnceLock::new();

/// Returns a Hann window of length `n`. The result is cached after the first
/// computation for a given size, so repeated calls with the same `n` are free.
pub fn hann_window(n: usize) -> Vec<f32> {
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = cache.lock().unwrap();
    if let Some(w) = map.get(&n) {
        return w.clone();
    }
    let window: Vec<f32> = (0..n)
        .map(|i| {
            let x = std::f32::consts::PI * i as f32 / (n - 1) as f32;
            (x.sin()).powi(2)
        })
        .collect();
    map.insert(n, window.clone());
    window
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_in_range() {
        let w = hann_window(1024);
        for v in &w {
            assert!(*v >= 0.0 && *v <= 1.0, "window value out of range: {v}");
        }
    }

    #[test]
    fn symmetric() {
        let w = hann_window(512);
        for i in 0..w.len() / 2 {
            let diff = (w[i] - w[w.len() - 1 - i]).abs();
            assert!(diff < 1e-6, "not symmetric at {i}: {} vs {}", w[i], w[w.len() - 1 - i]);
        }
    }

    #[test]
    fn cached() {
        let a = hann_window(256);
        let b = hann_window(256);
        assert_eq!(a, b);
    }
}

use rustfft::{num_complex::Complex, FftPlanner};
use std::sync::Arc;

use crate::window::hann_window;

pub struct FftEngine {
    fft: Arc<dyn rustfft::Fft<f32>>,
    scratch: Vec<Complex<f32>>,
    input: Vec<Complex<f32>>,
    size: usize,
}

impl FftEngine {
    /// Create an FFT engine whose frame size maintains approximately
    /// `target_ms` milliseconds of audio regardless of `sample_rate`.
    ///
    /// The size is rounded up to the next power of two so it stays
    /// compatible with radix-2 FFT algorithms.
    pub fn for_sample_rate(sample_rate: u32, target_ms: f32) -> Self {
        let exact = sample_rate as f32 * target_ms / 1000.0;
        let size = exact.ceil() as usize;
        // Round up to next power of two (minimum 64).
        let size = size.next_power_of_two().max(64);
        Self::new(size)
    }

    pub fn new(size: usize) -> Self {
        let mut planner = FftPlanner::new();
        let fft = planner.plan_fft_forward(size);
        let scratch_len = fft.get_inplace_scratch_len();
        Self {
            fft,
            scratch: vec![Complex::new(0.0, 0.0); scratch_len],
            input: vec![Complex::new(0.0, 0.0); size],
            size,
        }
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// Apply a Hann window to `samples`, run an in-place forward FFT, and write
    /// the magnitude spectrum (bins 0..size/2+1) into `out`. `out` is resized as
    /// needed but its allocations are reused across calls when the size matches.
    pub fn compute(&mut self, samples: &[f32], out: &mut Vec<f32>) {
        assert_eq!(
            samples.len(),
            self.size,
            "FftEngine::compute: expected {} samples, got {}",
            self.size,
            samples.len()
        );

        let window = hann_window(self.size);
        for (i, (&s, &w)) in samples.iter().zip(window.iter()).enumerate() {
            self.input[i] = Complex::new(s * w, 0.0);
        }

        self.fft
            .process_with_scratch(&mut self.input, &mut self.scratch);

        let n_out = self.size / 2 + 1;
        out.resize(n_out, 0.0);
        for (i, v) in out.iter_mut().enumerate() {
            *v = self.input[i].norm();
        }
    }
}

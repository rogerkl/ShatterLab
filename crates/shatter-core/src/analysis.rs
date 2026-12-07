//! Spectrograms, for comparing generated sounds with recordings.

use std::f32::consts::TAU;

/// Lowest level shown, in dBFS; maps to 0.
pub const DB_FLOOR: f32 = -110.0;
/// Lowest frequency of a logarithmic axis, in Hz.
pub const LOG_MIN_FREQ: f32 = 20.0;

#[derive(Clone, Copy, Debug)]
pub struct SpectrogramView {
    pub cols: usize,
    pub rows: usize,
    pub log_freq: bool,
    /// Top of the frequency axis, in Hz (capped at Nyquist).
    pub max_freq: f32,
}

/// Levels from 0 (DB_FLOOR or below) to 255 (0 dBFS), `rows × cols`, top row = highest
/// frequency, ready to colour into an image. A full-scale sine reads 0 dBFS.
pub fn spectrogram(samples: &[f32], sr: f32, view: &SpectrogramView) -> Vec<u8> {
    let (cols, rows) = (view.cols.max(1), view.rows.max(1));
    let n = if sr > 64_000.0 { 4096 } else { 2048 };
    let half = n / 2;
    let fft = Fft::new(n);
    let window: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (TAU * i as f32 / n as f32).cos()).collect();
    let max_freq = view.max_freq.clamp(100.0, sr / 2.0);
    let bin_hz = sr / n as f32;

    // FFT bins covered by each row, bottom row first.
    let ranges: Vec<(usize, usize)> = (0..rows)
        .map(|row| {
            let (a, b) = (row as f32 / rows as f32, (row + 1) as f32 / rows as f32);
            let (lo, hi) = if view.log_freq {
                let ratio = max_freq / LOG_MIN_FREQ;
                (LOG_MIN_FREQ * ratio.powf(a), LOG_MIN_FREQ * ratio.powf(b))
            } else {
                (max_freq * a, max_freq * b)
            };
            let b0 = ((lo / bin_hz).round() as usize).min(half - 1);
            let b1 = ((hi / bin_hz).round() as usize).clamp(b0 + 1, half);
            (b0, b1)
        })
        .collect();

    let norm = (4.0 / n as f32).powi(2);
    let mut out = vec![0u8; cols * rows];
    let (mut re, mut im) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut power = vec![0.0f32; half];
    for col in 0..cols {
        let center = ((col as f64 + 0.5) / cols as f64 * samples.len() as f64) as isize;
        let start = center - half as isize;
        for i in 0..n {
            let s = start + i as isize;
            re[i] = if s >= 0 && (s as usize) < samples.len() { samples[s as usize] * window[i] } else { 0.0 };
            im[i] = 0.0;
        }
        fft.forward(&mut re, &mut im);
        for b in 0..half {
            power[b] = (re[b] * re[b] + im[b] * im[b]) * norm;
        }
        for (row, &(b0, b1)) in ranges.iter().enumerate() {
            let p = power[b0..b1].iter().copied().fold(0.0f32, f32::max);
            let db = 10.0 * p.max(1e-20).log10();
            let level = ((db - DB_FLOOR) / -DB_FLOOR).clamp(0.0, 1.0);
            out[(rows - 1 - row) * cols + col] = (level * 255.0).round() as u8;
        }
    }
    out
}

/// Radix-2 complex FFT.
pub struct Fft {
    n: usize,
    cos: Vec<f32>,
    sin: Vec<f32>,
    rev: Vec<usize>,
}

impl Fft {
    /// `n` must be a power of two.
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && n >= 2, "FFT size must be a power of two");
        let bits = n.trailing_zeros();
        let rev = (0..n).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
        let (cos, sin) = (0..n / 2)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / n as f64;
                (a.cos() as f32, a.sin() as f32)
            })
            .unzip();
        Self { n, cos, sin, rev }
    }

    /// In-place forward transform.
    pub fn forward(&self, re: &mut [f32], im: &mut [f32]) {
        let n = self.n;
        assert!(re.len() == n && im.len() == n);
        for i in 0..n {
            let j = self.rev[i];
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut size = 2;
        while size <= n {
            let half = size / 2;
            let step = n / size;
            for start in (0..n).step_by(size) {
                for k in 0..half {
                    let (wr, wi) = (self.cos[k * step], -self.sin[k * step]);
                    let (a, b) = (start + k, start + k + half);
                    let tr = re[b] * wr - im[b] * wi;
                    let ti = re[b] * wi + im[b] * wr;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            size *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_finds_a_sine() {
        let n = 1024;
        let fft = Fft::new(n);
        let mut re: Vec<f32> = (0..n).map(|i| (TAU * 37.0 * i as f32 / n as f32).sin()).collect();
        let mut im = vec![0.0; n];
        fft.forward(&mut re, &mut im);
        let mag = |k: usize| (re[k] * re[k] + im[k] * im[k]).sqrt();
        assert!((mag(37) - n as f32 / 2.0).abs() < 1.0);
        assert!(mag(36) < 1e-2 && mag(100) < 1e-2);
    }

    #[test]
    fn full_scale_sine_reads_near_zero_db() {
        let sr = 48_000.0;
        let samples: Vec<f32> = (0..48_000).map(|i| (TAU * 1000.0 * i as f32 / sr).sin()).collect();
        let view = SpectrogramView { cols: 8, rows: 240, log_freq: false, max_freq: 24_000.0 };
        let img = spectrogram(&samples, sr, &view);
        let row = 239 - 10; // 1 kHz is row 10 of 240 at 100 Hz per row
        let level = img[row * 8 + 4];
        assert!(level >= 250, "level {level}");
        assert!(img[4] < 30, "top row should be quiet");
    }
}

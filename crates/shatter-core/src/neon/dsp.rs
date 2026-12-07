//! Core DSP primitives: StereoBuffer, damped complex-phasor modal oscillator, biquad filters, panning.

use std::f64::consts::PI;

pub struct StereoBuffer {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub sr: f32,
}

impl StereoBuffer {
    pub fn new(len: usize, sr: f32) -> Self {
        Self {
            left: vec![0.0; len],
            right: vec![0.0; len],
            sr,
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.left.len()
    }

    #[inline]
    pub fn add_sample(&mut self, idx: usize, l: f32, r: f32) {
        if idx < self.left.len() {
            self.left[idx] += l;
            self.right[idx] += r;
        }
    }

    /// Synthesizes an exponentially decaying sinusoid using a double-precision complex phasor.
    /// Includes a short half-sine contact attack ramp to avoid harsh aliasing clicks on soft impacts.
    #[allow(clippy::too_many_arguments)]
    pub fn add_damped_mode(
        &mut self,
        start_sample: usize,
        freq_hz: f32,
        amp: f32,
        t60_sec: f32,
        phase_rad: f32,
        attack_ms: f32,
        gain_l: f32,
        gain_r: f32,
    ) {
        let sr = self.sr as f64;
        let f = freq_hz as f64;
        if start_sample >= self.left.len()
            || f < 22.0
            || f > sr * 0.465
            || amp.abs() < 1e-6
            || t60_sec < 0.002
        {
            return;
        }

        // Decay until -66 dB (1.10 * T60) or end of buffer; scale early-exit by amplitude so quiet modes cull fast
        let db_headroom = (amp.abs() * 1200.0).max(1.0).log10() / 3.0; // 0..1.15
        let eff_span = (t60_sec as f64) * (db_headroom as f64).clamp(0.35, 1.12);
        let max_samples = (eff_span * sr) as usize;
        let end = (start_sample + max_samples).min(self.left.len());
        if end <= start_sample {
            return;
        }

        // r = exp(-ln(1000) / (t60 * sr))
        let r = (-6.907755278982137 / (t60_sec as f64 * sr)).exp();
        let w = 2.0 * PI * f / sr;
        let cr = r * w.cos();
        let ci = r * w.sin();

        let mut x = (amp as f64) * (phase_rad as f64).cos();
        let mut y = (amp as f64) * (phase_rad as f64).sin();

        let atk_samples = ((attack_ms as f64 * 0.001 * sr).round() as usize).clamp(1, 192);
        let gl = gain_l as f64;
        let gr = gain_r as f64;

        let left = &mut self.left[start_sample..end];
        let right = &mut self.right[start_sample..end];

        for i in 0..left.len() {
            let env = if i < atk_samples {
                0.5 - 0.5 * (PI * i as f64 / atk_samples as f64).cos()
            } else {
                1.0
            };
            let s = x * env;
            left[i] += (s * gl) as f32;
            right[i] += (s * gr) as f32;

            let nx = x * cr - y * ci;
            let ny = x * ci + y * cr;
            x = nx;
            y = ny;
        }
    }

    /// Synthesizes a pitch-gliding damped sinusoid (used for pre-crack glass tension creaks).
    #[allow(clippy::too_many_arguments)]
    pub fn add_gliding_mode(
        &mut self,
        start_sample: usize,
        freq_start: f32,
        freq_end: f32,
        amp: f32,
        dur_sec: f32,
        gain_l: f32,
        gain_r: f32,
    ) {
        let sr = self.sr as f64;
        if start_sample >= self.left.len() || dur_sec < 0.002 || amp.abs() < 1e-6 {
            return;
        }
        let len = (dur_sec as f64 * sr) as usize;
        let end = (start_sample + len).min(self.left.len());
        if end <= start_sample {
            return;
        }
        let n = end - start_sample;
        let mut phase = 0.0f64;
        let f0 = (freq_start as f64).clamp(25.0, sr * 0.45);
        let f1 = (freq_end as f64).clamp(25.0, sr * 0.45);
        let left = &mut self.left[start_sample..end];
        let right = &mut self.right[start_sample..end];
        for i in 0..n {
            let u = i as f64 / n as f64;
            let f = f0 + (f1 - f0) * u;
            // Smooth Hann-like rise + exponential decay
            let atk = (u * 12.0).min(1.0);
            let env = atk * (-5.5 * u).exp();
            let s = phase.sin() * (amp as f64) * env;
            left[i] += (s * gain_l as f64) as f32;
            right[i] += (s * gain_r as f64) as f32;
            phase += 2.0 * PI * f / sr;
        }
    }
}

/// Equal-power stereo panning from `pan` in [-1.0, 1.0] scaled by `stereo_width` in [0.0, 1.0].
#[inline]
pub fn pan_gains(pan: f32, stereo_width: f32) -> (f32, f32) {
    let p = (pan * stereo_width).clamp(-1.0, 1.0);
    let angle = (p + 1.0) * 0.25 * std::f32::consts::PI;
    (angle.cos(), angle.sin())
}

/// Standard 2-pole biquad filter (RBJ Audio EQ Cookbook).
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    pub fn bandpass(sr: f32, freq: f32, q: f32) -> Self {
        let f = freq.clamp(25.0, sr * 0.46);
        let q = q.max(0.25);
        let w0 = 2.0 * std::f32::consts::PI * f / sr;
        let alpha = w0.sin() / (2.0 * q);
        let cos_w0 = w0.cos();
        let a0 = 1.0 + alpha;
        Self {
            b0: alpha / a0,
            b1: 0.0,
            b2: -alpha / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    pub fn lowpass(sr: f32, freq: f32, q: f32) -> Self {
        let f = freq.clamp(25.0, sr * 0.46);
        let q = q.max(0.3);
        let w0 = 2.0 * std::f32::consts::PI * f / sr;
        let alpha = w0.sin() / (2.0 * q);
        let cos_w0 = w0.cos();
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 - cos_w0) * 0.5) / a0,
            b1: (1.0 - cos_w0) / a0,
            b2: ((1.0 - cos_w0) * 0.5) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    pub fn highpass(sr: f32, freq: f32, q: f32) -> Self {
        let f = freq.clamp(20.0, sr * 0.46);
        let q = q.max(0.3);
        let w0 = 2.0 * std::f32::consts::PI * f / sr;
        let alpha = w0.sin() / (2.0 * q);
        let cos_w0 = w0.cos();
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 + cos_w0) * 0.5) / a0,
            b1: -(1.0 + cos_w0) / a0,
            b2: ((1.0 + cos_w0) * 0.5) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    pub fn high_shelf(sr: f32, freq: f32, gain_db: f32) -> Self {
        let f = freq.clamp(200.0, sr * 0.45);
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * f / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let sqrt_a = a.sqrt();
        let alpha = sin_w0 * 0.5 * 2.0f32.sqrt(); // S = 1.0
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + 2.0 * sqrt_a * alpha;
        Self {
            b0: (a * ((a + 1.0) + (a - 1.0) * cos_w0 + 2.0 * sqrt_a * alpha)) / a0,
            b1: (-2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0)) / a0,
            b2: (a * ((a + 1.0) + (a - 1.0) * cos_w0 - 2.0 * sqrt_a * alpha)) / a0,
            a1: (2.0 * ((a - 1.0) - (a + 1.0) * cos_w0)) / a0,
            a2: ((a + 1.0) - (a - 1.0) * cos_w0 - 2.0 * sqrt_a * alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

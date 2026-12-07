//! Layer 5: Early Reflections, 8-Channel Hadamard FDN Reverb with Crystalline Shimmer,
//! Brightness Shelf, Reverse Mode, and Transparent Peak-Preserving Master Limiter.

use super::dsp::{Biquad, StereoBuffer};
use super::params::GlassParams;
use std::f32::consts::PI;

struct DelayLine {
    buf: Vec<f32>,
    write: usize,
}

impl DelayLine {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(4)],
            write: 0,
        }
    }

    #[inline]
    fn read(&self, delay: usize) -> f32 {
        let d = delay.min(self.buf.len() - 1);
        let idx = (self.write + self.buf.len() - d) % self.buf.len();
        self.buf[idx]
    }

    #[inline]
    fn read_frac(&self, delay: f32) -> f32 {
        let max_d = (self.buf.len() - 2) as f32;
        let d = delay.clamp(1.0, max_d);
        let d0 = d.floor() as usize;
        let frac = d - d0 as f32;
        let a = self.read(d0);
        let b = self.read(d0 + 1);
        a + (b - a) * frac
    }

    #[inline]
    fn write_advance(&mut self, x: f32) {
        self.buf[self.write] = x;
        self.write += 1;
        if self.write >= self.buf.len() {
            self.write = 0;
        }
    }
}

/// Simple dual-tap Hann-windowed granular pitch shifter (+12 semitones octave up) for shimmer reverb.
struct OctaveShimmer {
    line: DelayLine,
    phase: f32,
    win_len: f32,
}

impl OctaveShimmer {
    fn new(sr: f32) -> Self {
        let win_len = (0.045 * sr).round(); // 45 ms grain window
        Self {
            line: DelayLine::new((win_len as usize) * 2 + 16),
            phase: 0.0,
            win_len,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        self.line.write_advance(x);
        // For +1 octave (2x speed), read pointer advances 1 sample faster per sample -> delay shrinks by 1/sample
        let p1 = self.phase;
        let p2 = (self.phase + 0.5).fract();
        let d1 = 2.0 + (1.0 - p1) * self.win_len;
        let d2 = 2.0 + (1.0 - p2) * self.win_len;
        let w1 = 0.5 - 0.5 * (2.0 * PI * p1).cos();
        let w2 = 0.5 - 0.5 * (2.0 * PI * p2).cos();
        let out = self.line.read_frac(d1) * w1 + self.line.read_frac(d2) * w2;
        self.phase += 1.0 / self.win_len;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        out
    }
}

/// Fast orthogonal 8x8 Walsh-Hadamard transform (normalized by 1/sqrt(8)).
#[inline]
fn hadamard8(v: &mut [f32; 8]) {
    let mut a = [0.0f32; 8];
    for i in (0..8).step_by(2) {
        a[i] = v[i] + v[i + 1];
        a[i + 1] = v[i] - v[i + 1];
    }
    let mut b = [0.0f32; 8];
    for i in (0..8).step_by(4) {
        b[i] = a[i] + a[i + 2];
        b[i + 1] = a[i + 1] + a[i + 3];
        b[i + 2] = a[i] - a[i + 2];
        b[i + 3] = a[i + 1] - a[i + 3];
    }
    const INV_SQRT8: f32 = 0.35355338;
    for i in 0..4 {
        v[i] = (b[i] + b[i + 4]) * INV_SQRT8;
        v[i + 4] = (b[i] - b[i + 4]) * INV_SQRT8;
    }
}

pub fn apply_space_and_master(buf: &mut StereoBuffer, p: &GlassParams) {
    let sr = buf.sr;
    let n = buf.len();
    if n == 0 {
        return;
    }

    // 1. Brightness High-Shelf Tilt (0.5 = neutral 0 dB, 0.0 = -7 dB, 1.0 = +7 dB at 3.5 kHz)
    let shelf_db = (p.brightness - 0.5) * 14.0;
    if shelf_db.abs() > 0.15 {
        let mut shelf_l = Biquad::high_shelf(sr, 3500.0, shelf_db);
        let mut shelf_r = Biquad::high_shelf(sr, 3500.0, shelf_db);
        for i in 0..n {
            buf.left[i] = shelf_l.process(buf.left[i]);
            buf.right[i] = shelf_r.process(buf.right[i]);
        }
    }

    // 2. Early Reflections + 8-Channel Hadamard FDN Reverb (+ optional Shimmer)
    if p.reverb_wet > 0.005 || p.shimmer > 0.005 {
        let wet = p.reverb_wet.max(p.shimmer * 0.45);
        let dry = (1.0 - wet * 0.52).clamp(0.45, 1.0);
        let size_scale = 0.32 + 1.55 * p.room_size;

        // Early reflection taps (ms)
        let er_ms_l = [4.1f32, 9.7, 15.3, 22.8, 31.4, 41.2];
        let er_ms_r = [5.3f32, 11.2, 17.9, 25.1, 34.7, 45.6];
        let er_gains = [0.45f32, 0.34, 0.26, 0.20, 0.14, 0.10];
        let max_er = ((50.0 * size_scale * 0.001 * sr) as usize) + 16;
        let mut er_l = DelayLine::new(max_er);
        let mut er_r = DelayLine::new(max_er);

        // 8 mutually-prime FDN delay lengths in samples (scaled by room_size)
        let base_primes_ms = [17.3f32, 23.9, 31.1, 37.7, 43.3, 53.1, 61.9, 71.3];
        let mut fdn: Vec<DelayLine> = base_primes_ms
            .iter()
            .map(|&ms| DelayLine::new(((ms * size_scale * 0.001 * sr).round() as usize).max(32) + 8))
            .collect();
        let fdn_delays: Vec<usize> = base_primes_ms
            .iter()
            .map(|&ms| ((ms * size_scale * 0.001 * sr).round() as usize).max(32))
            .collect();

        // RT60 scales from 0.25s (tiny booth) to 5.5s (cathedral/canyon)
        let rt60 = 0.22 + 4.8 * p.room_size.powf(1.65) + 1.8 * p.shimmer;
        let mut fb_gains = [0.0f32; 8];
        for i in 0..8 {
            let d_sec = fdn_delays[i] as f32 / sr;
            fb_gains[i] = 10.0f32.powf((-3.0 * d_sec / rt60).max(-2.5)).min(0.985);
        }

        // One-pole HF damping inside each FDN branch (brighter for shimmer/crystal)
        let damp_coeff = (0.48 - 0.32 * p.brightness - 0.14 * p.shimmer).clamp(0.05, 0.65);
        let mut damp_state = [0.0f32; 8];

        let mut shim_l = OctaveShimmer::new(sr);
        let mut shim_r = OctaveShimmer::new(sr);
        let mut shim_lp_l = Biquad::lowpass(sr, 11500.0, 0.7);
        let mut shim_lp_r = Biquad::lowpass(sr, 11500.0, 0.7);

        let mut er_lp_l = 0.0f32;
        let mut er_lp_r = 0.0f32;

        for i in 0..n {
            let xl = buf.left[i];
            let xr = buf.right[i];

            er_l.write_advance(xl);
            er_r.write_advance(xr);

            let mut sum_er_l = 0.0f32;
            let mut sum_er_r = 0.0f32;
            for t in 0..6 {
                let dl = ((er_ms_l[t] * size_scale * 0.001 * sr) as usize).max(1);
                let dr = ((er_ms_r[t] * size_scale * 0.001 * sr) as usize).max(1);
                sum_er_l += er_l.read(dl) * er_gains[t];
                sum_er_r += er_r.read(dr) * er_gains[t];
            }
            er_lp_l += 0.55 * (sum_er_l - er_lp_l);
            er_lp_r += 0.55 * (sum_er_r - er_lp_r);

            // Read FDN delay outputs
            let mut tap = [0.0f32; 8];
            for ch in 0..8 {
                let raw = fdn[ch].read(fdn_delays[ch]);
                damp_state[ch] += (1.0 - damp_coeff) * (raw - damp_state[ch]);
                tap[ch] = damp_state[ch] * fb_gains[ch];
            }

            // Stereo sum from FDN taps
            let fdn_l = (tap[0] - tap[2] + tap[4] - tap[6]) * 0.55;
            let fdn_r = (tap[1] - tap[3] + tap[5] - tap[7]) * 0.55;

            // Optional octave-up crystalline shimmer fed back into FDN
            let (sh_l, sh_r) = if p.shimmer > 0.005 {
                let sl = shim_lp_l.process(shim_l.process(fdn_l + xl * 0.25)) * p.shimmer * 0.42;
                let sr_v = shim_lp_r.process(shim_r.process(fdn_r + xr * 0.25)) * p.shimmer * 0.42;
                (sl, sr_v)
            } else {
                (0.0, 0.0)
            };

            // Mix feedback matrix & inject input + shimmer
            hadamard8(&mut tap);
            let in_l = (xl + er_lp_l * 0.35 + sh_l) * 0.42;
            let in_r = (xr + er_lp_r * 0.35 + sh_r) * 0.42;
            for ch in 0..8 {
                let inj = if ch % 2 == 0 { in_l } else { in_r };
                fdn[ch].write_advance(tap[ch] + inj);
            }

            let rev_l = er_lp_l * 0.38 + fdn_l * 0.85 + sh_l * 0.55;
            let rev_r = er_lp_r * 0.38 + fdn_r * 0.85 + sh_r * 0.55;

            buf.left[i] = xl * dry + rev_l * wet;
            buf.right[i] = xr * dry + rev_r * wet;
        }
    }

    // 3. DC Blocker (18 Hz highpass — keeps full 24-60 Hz sub-bass intact)
    let mut dc_l = Biquad::highpass(sr, 18.0, 0.707);
    let mut dc_r = Biquad::highpass(sr, 18.0, 0.707);
    for i in 0..n {
        buf.left[i] = dc_l.process(buf.left[i]);
        buf.right[i] = dc_r.process(buf.right[i]);
    }

    // 4. Trim excessive dead silence at the tail (keep at least 0.45s and 120ms safety pad)
    let mut peak = 0.0f32;
    for i in 0..n {
        peak = peak.max(buf.left[i].abs()).max(buf.right[i].abs());
    }
    if peak > 1e-6 {
        let thresh = peak * 0.0008; // ~-62 dB below peak
        let mut last_active = (0.45 * sr) as usize;
        for i in (0..n).rev() {
            if buf.left[i].abs() >= thresh || buf.right[i].abs() >= thresh {
                last_active = i;
                break;
            }
        }
        let trim_len = (last_active + (0.14 * sr) as usize).min(n).max((0.45 * sr) as usize).min(n);
        buf.left.truncate(trim_len);
        buf.right.truncate(trim_len);
    }

    let n = buf.len();

    // 5. Reverse Mode (clean glass reassembly!)
    if p.reverse >= 0.5 {
        buf.left.reverse();
        buf.right.reverse();
        // Smooth 15ms fade-in and 25ms fade-out
        let fi = ((0.015 * sr) as usize).min(n / 4);
        for i in 0..fi {
            let g = i as f32 / fi.max(1) as f32;
            buf.left[i] *= g;
            buf.right[i] *= g;
        }
    }

    // Smooth 20ms tail fade-out to avoid end-of-buffer clicks
    let fo = ((0.025 * sr) as usize).min(n / 4);
    for i in 0..fo {
        let idx = n - 1 - i;
        let g = i as f32 / fo.max(1) as f32;
        buf.left[idx] *= g;
        buf.right[idx] *= g;
    }

    // 6. Transparent Peak Normalization + Soft-Knee Safety Limiter (preserves 18-23 dB crest factor!)
    let mut max_pk = 0.0f32;
    for i in 0..n {
        max_pk = max_pk.max(buf.left[i].abs()).max(buf.right[i].abs());
    }
    if max_pk > 1e-6 {
        // Normalize peak to ~0.92 (-0.72 dBFS), using very gentle soft clipping only if extreme spike
        let gain = 0.92 / max_pk;
        for i in 0..n {
            let l = buf.left[i] * gain;
            let r = buf.right[i] * gain;
            buf.left[i] = soft_limit(l);
            buf.right[i] = soft_limit(r);
        }
    }
}

#[inline]
fn soft_limit(x: f32) -> f32 {
    let ax = x.abs();
    if ax <= 0.88 {
        x
    } else {
        // Smooth asymptotic knee between 0.88 and 0.98
        let excess = (ax - 0.88) / 0.10;
        let limited = 0.88 + 0.10 * (excess / (1.0 + excess));
        limited.copysign(x)
    }
}

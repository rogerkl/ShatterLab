//! Signal-processing building blocks: filters, contact spectrum and reverb.

use std::f32::consts::TAU;

/// Coefficient for a one-pole lowpass `y += c * (x - y)` with cutoff `fc`.
#[inline]
pub fn one_pole_coef(fc: f32, sr: f32) -> f32 {
    1.0 - (-TAU * fc.clamp(1.0, 0.49 * sr) / sr).exp()
}

/// How strongly an impact with contact cutoff `fc` excites a mode at frequency `f`.
///
/// A short contact (hard materials) has a wide, flat force spectrum; a long, soft contact
/// rolls off above `fc`. Modelled as a 4th-order rolloff.
#[inline]
pub fn contact(f: f32, fc: f32) -> f32 {
    let x = f / fc;
    let x2 = x * x;
    1.0 / (1.0 + x2 * x2).sqrt()
}

/// Largest absolute sample value across both channels.
pub fn peak(left: &[f32], right: &[f32]) -> f32 {
    left.iter().chain(right).fold(0.0f32, |m, &x| m.max(x.abs()))
}

/// One-pole highpass, in place (removes DC and sub-sonic rumble).
pub fn highpass(buf: &mut [f32], fc: f32, sr: f32) {
    let c = one_pole_coef(fc, sr);
    let mut low = 0.0f32;
    for x in buf {
        low += c * (*x - low);
        *x -= low;
    }
}

/// Reverb decay time (RT60) for a room size in 0..=1, in seconds.
pub fn reverb_time(room: f32) -> f32 {
    0.35 + 7.5 * room * room
}

/// Stereo feedback-delay-network reverb, applied in place.
///
/// Eight delay lines mixed through a Hadamard matrix, with per-line gains set for the
/// requested RT60, damping inside the loop, a predelay and four input diffusers.
pub fn reverb(left: &mut [f32], right: &mut [f32], sr: f32, room: f32, mix: f32) {
    const BASE: [f32; 8] = [1427.0, 1781.0, 1973.0, 2099.0, 2557.0, 2879.0, 3251.0, 3511.0];
    const DIFFUSERS: [f32; 4] = [142.0, 107.0, 379.0, 277.0];
    const IN_SIGNS: [f32; 8] = [1.0, -1.0, 1.0, -1.0, -1.0, 1.0, -1.0, 1.0];

    let scale = sr / 48_000.0;
    let size = 0.45 + 1.55 * room;
    let rt60 = reverb_time(room);
    let lens = BASE.map(|b| ((b * size * scale) as usize).max(8));
    let gains = lens.map(|n| 10f32.powf(-3.0 * n as f32 / (rt60 * sr)));
    let mut lines = lens.map(|n| vec![0.0f32; n]);
    let mut pos = [0usize; 8];
    let mut low = [0.0f32; 8];
    let damp = one_pole_coef(9500.0 - 5500.0 * room, sr);
    let mut diffusers = DIFFUSERS.map(|b| Allpass::new(((b * scale * size.sqrt()) as usize).max(2), 0.62));
    let mut pre = vec![0.0f32; ((0.006 + 0.04 * room) * sr) as usize + 1];
    let mut pre_pos = 0;
    let wet = 0.5 * mix;
    let dry = 1.0 - 0.4 * mix;

    for (l, r) in left.iter_mut().zip(right.iter_mut()) {
        let delayed = pre[pre_pos];
        pre[pre_pos] = 0.5 * (*l + *r);
        pre_pos = (pre_pos + 1) % pre.len();
        let input = diffusers.iter_mut().fold(delayed, |x, ap| ap.process(x));

        let mut o = [0.0f32; 8];
        for j in 0..8 {
            o[j] = lines[j][pos[j]];
        }
        let out_l = o[0] - o[2] + o[4] - o[6];
        let out_r = o[1] - o[3] + o[5] - o[7];
        for j in 0..8 {
            low[j] += damp * (o[j] - low[j]);
            o[j] = low[j] * gains[j];
        }
        hadamard8(&mut o);
        for j in 0..8 {
            lines[j][pos[j]] = o[j] + input * IN_SIGNS[j];
            pos[j] += 1;
            if pos[j] == lens[j] {
                pos[j] = 0;
            }
        }
        *l = *l * dry + out_l * wet;
        *r = *r * dry + out_r * wet;
    }
}

/// Normalised 8-point Hadamard transform (energy preserving).
fn hadamard8(x: &mut [f32; 8]) {
    let mut h = 1;
    while h < 8 {
        for i in (0..8).step_by(h * 2) {
            for j in i..i + h {
                let (a, b) = (x[j], x[j + h]);
                x[j] = a + b;
                x[j + h] = a - b;
            }
        }
        h *= 2;
    }
    let s = 1.0 / 8f32.sqrt();
    for v in x.iter_mut() {
        *v *= s;
    }
}

/// Schroeder allpass diffuser.
struct Allpass {
    buf: Vec<f32>,
    pos: usize,
    g: f32,
}

impl Allpass {
    fn new(len: usize, g: f32) -> Self {
        Self { buf: vec![0.0; len], pos: 0, g }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let delayed = self.buf[self.pos];
        let w = x + self.g * delayed;
        self.buf[self.pos] = w;
        self.pos += 1;
        if self.pos == self.buf.len() {
            self.pos = 0;
        }
        delayed - self.g * w
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contact_rolls_off() {
        assert!((contact(100.0, 10_000.0) - 1.0).abs() < 1e-3);
        assert!((contact(10_000.0, 10_000.0) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
        assert!(contact(40_000.0, 10_000.0) < 0.07);
    }

    #[test]
    fn reverb_decays() {
        let sr = 48_000.0;
        let n = (sr * 3.0) as usize;
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        l[0] = 1.0;
        r[0] = 1.0;
        reverb(&mut l, &mut r, sr, 0.3, 1.0);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
        let early = peak(&l[1000..20_000], &r[1000..20_000]);
        let late = peak(&l[n - 4800..], &r[n - 4800..]);
        assert!(early > 0.0 && late < early * 0.01, "early {early}, late {late}");
    }
}

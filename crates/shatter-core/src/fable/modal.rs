//! The score (everything that will sound) and its rendering.
//! Ringing parts are damped sinusoids, rendered with a rotating phasor so the
//! inner loop needs no trigonometry. Contacts and cracks are short noise bursts.

use super::params::P;
use super::rng::Rng;

/// One decaying sinusoid.
pub struct Mode {
    pub t: f32,
    pub freq: f32,
    pub t60: f32,
    pub amp: f32,
    pub pan: f32,
}

/// One short filtered noise burst.
pub struct Click {
    pub t: f32,
    pub dur: f32,
    pub cutoff: f32,
    pub amp: f32,
    pub pan: f32,
}

#[derive(Default)]
pub struct Score {
    pub modes: Vec<Mode>,
    pub clicks: Vec<Click>,
}

/// Upper bound on inner-loop iterations spent on sinusoids, to keep render time bounded.
const MODE_BUDGET: u64 = 400_000_000;
const MAX_T60: f32 = 20.0;

fn pan_gains(pan: f32, width: f32) -> (f32, f32) {
    let p = (0.5 + (pan - 0.5) * width).clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    (p.cos(), p.sin())
}

pub fn render_score(score: &mut Score, p: &P, sr: f32, max_seconds: f32, rng: &mut Rng) -> (Vec<f32>, Vec<f32>) {
    let nyq = 0.45 * sr;
    score.modes.retain(|m| m.t < max_seconds && m.freq > 15.0 && m.freq < nyq && m.amp > 1e-5);
    score.clicks.retain(|c| c.t < max_seconds && c.amp > 1e-5);
    for m in &mut score.modes {
        m.t60 = m.t60.clamp(0.002, MAX_T60);
    }

    // Shimmer: split every sinusoid into a slightly detuned pair that beats.
    if p.shimmer > 0.001 {
        let mut extra = Vec::with_capacity(score.modes.len());
        for m in &mut score.modes {
            let d = p.shimmer * 0.012 * rng.range(0.3, 1.0);
            m.amp *= 0.6;
            extra.push(Mode { t: m.t, freq: m.freq * (1.0 + d), t60: m.t60, amp: m.amp, pan: 1.0 - m.pan });
            m.freq *= 1.0 - d;
        }
        score.modes.append(&mut extra);
    }

    let mut end = 0.1f32;
    for m in &score.modes {
        end = end.max(m.t + m.t60);
    }
    for c in &score.clicks {
        end = end.max(c.t + c.dur);
    }
    let len = ((end.min(max_seconds) + 0.05) * sr) as usize;
    let mut l = vec![0f32; len];
    let mut r = vec![0f32; len];

    // Stay inside the budget by dropping the quietest sinusoids first.
    score.modes.sort_unstable_by(|a, b| b.amp.total_cmp(&a.amp));
    let mut cost = 0u64;
    let mut keep = score.modes.len();
    for (i, m) in score.modes.iter().enumerate() {
        cost += (m.t60 * sr) as u64;
        if cost > MODE_BUDGET {
            keep = i;
            break;
        }
    }
    score.modes.truncate(keep);

    for m in &score.modes {
        let start = (m.t * sr) as usize;
        if start >= len {
            continue;
        }
        let n = ((m.t60 * sr) as usize).min(len - start);
        let decay = 10f32.powf(-3.0 / (m.t60 * sr));
        let w = std::f32::consts::TAU * m.freq / sr;
        let (c, s) = (decay * w.cos(), decay * w.sin());
        let (gl, gr) = pan_gains(m.pan, p.width);
        let (mut re, mut im) = (m.amp, 0f32);
        let (ol, or) = (&mut l[start..start + n], &mut r[start..start + n]);
        for i in 0..n {
            ol[i] += im * gl;
            or[i] += im * gr;
            let t = re * c - im * s;
            im = re * s + im * c;
            re = t;
        }
    }

    let mut noise = (rng.next_u64() as u32) | 1;
    for c in &score.clicks {
        let start = (c.t * sr) as usize;
        if start >= len {
            continue;
        }
        let n = ((c.dur * sr) as usize).max(4).min(len - start);
        let k = (-6.9 / n as f32).exp();
        let a_hi = 1.0 - (-std::f32::consts::TAU * c.cutoff.min(nyq) / sr).exp();
        let a_lo = 1.0 - (-std::f32::consts::TAU * (c.cutoff / 8.0).min(nyq) / sr).exp();
        let (gl, gr) = pan_gains(c.pan, p.width);
        let (mut env, mut lp1, mut lp2) = (c.amp, 0f32, 0f32);
        for i in 0..n {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let x = noise as i32 as f32 / 2_147_483_648.0;
            lp1 += a_hi * (x - lp1);
            lp2 += a_lo * (lp1 - lp2);
            let y = (lp1 - lp2) * env;
            env *= k;
            l[start + i] += y * gl;
            r[start + i] += y * gr;
        }
    }
    (l, r)
}

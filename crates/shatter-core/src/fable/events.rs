//! The stochastic part: when cracks happen, and when and how hard each shard lands.

use super::modal::{Click, Mode, Score};
use super::params::P;
use super::rng::Rng;

/// Time of the initial impact, leaving a short pre-roll.
pub const T0: f32 = 0.02;

pub struct Surface {
    pub click_cutoff: f32,
    pub click_gain: f32,
    pub modal_gain: f32,
    pub decay: f32,
    pub bounce: f32,
    pub thud: f32,
}

/// Concrete, tile, wood, carpet (same order as `params::SURFACE_NAMES`).
pub static SURFACES: [Surface; 4] = [
    Surface { click_cutoff: 6500.0, click_gain: 1.0, modal_gain: 1.0, decay: 1.0, bounce: 1.0, thud: 0.25 },
    Surface { click_cutoff: 9000.0, click_gain: 1.1, modal_gain: 1.1, decay: 1.2, bounce: 1.1, thud: 0.15 },
    Surface { click_cutoff: 4000.0, click_gain: 0.8, modal_gain: 0.8, decay: 0.8, bounce: 0.8, thud: 0.6 },
    Surface { click_cutoff: 1500.0, click_gain: 0.4, modal_gain: 0.25, decay: 0.4, bounce: 0.3, thud: 0.4 },
];

/// Overtone ratios of a free glass plate (approximate).
const PLATE: [f32; 6] = [1.0, 1.52, 2.31, 2.92, 3.71, 4.86];

/// First bending mode of a free glass plate: f = PLATE_K * thickness / length^2 (SI units).
pub const PLATE_K: f32 = 3440.0;

/// Cracking and shards knocking against each other right after the impact.
pub fn fracture(p: &P, rng: &mut Rng, score: &mut Score) {
    let count = ((p.fragments as f32 * (1.5 + 5.0 * p.intensity)) as usize).min(12_000);
    let tau = (0.025 + 0.12 * p.size.min(4.0)) * p.time_scale;
    let bright = p.bright_mul();
    for _ in 0..count {
        // A third of the cracking happens in the first instant; the rest trails off.
        let dt = if rng.f() < 0.35 { rng.exp(tau * 0.08) } else { rng.exp(tau) };
        let t = T0 + dt;
        let u = rng.f();
        let amp = p.intensity.max(0.05) * u * u * u * (0.25 + 0.75 * (-dt / tau).exp());
        let pan = rng.f();
        score.clicks.push(Click { t, dur: rng.range(0.0003, 0.002), cutoff: rng.log_range(3000.0, 11000.0) * bright, amp, pan });
        if rng.f() < 0.5 {
            score.modes.push(Mode {
                t,
                freq: rng.log_range(2000.0, 11000.0) * p.pitch_scale,
                t60: rng.range(0.004, 0.03) * p.decay_mul(),
                amp: amp * 0.5,
                pan,
            });
        }
    }
}

/// Shards falling, landing and bouncing.
pub fn debris(p: &P, rng: &mut Rng, score: &mut Score) {
    let surf = &SURFACES[p.surface];
    let g = 9.81 * p.gravity;
    // A harder hit breaks the glass into smaller pieces.
    let lmax = (p.size * 0.35 * (1.2 - 0.7 * p.intensity)).max(0.012);
    let lmin = (lmax * 0.06).max(0.003);
    let plate_k = PLATE_K * p.thickness * 1e-3;
    let decay_mul = p.decay_mul() * surf.decay;
    let tilt = 0.4 + 0.8 * p.brightness;
    let cutoff = surf.click_cutoff * p.bright_mul();

    for _ in 0..p.fragments {
        let len = rng.power_law(lmin, lmax, 1.6);
        // Plate pitch, levelling off for tiny shards so they stay audible.
        let raw = plate_k / (len * len) * rng.range(0.6, 1.5);
        let f1 = raw / (1.0 + raw / 9000.0) * p.pitch_scale;
        let pan = rng.f();
        let n_modes = if len > 0.5 * lmax { 6 } else if len > 0.2 * lmax { 4 } else { 3 };
        // A shard keeps its own pitches from bounce to bounce.
        let mut ratios = [0f32; 6];
        for (k, ratio) in ratios.iter_mut().enumerate().take(n_modes) {
            let harmonic = (k + 1) as f32;
            let plate = PLATE[k] * (1.0 + 0.12 * rng.bipolar());
            *ratio = harmonic + (plate - harmonic) * p.inharmonicity;
        }
        let thud_freq = rng.range(90.0, 260.0) * p.pitch_scale;

        // Most pieces let go at once; a few hang in the frame and drop later.
        let release = if rng.f() < 0.08 {
            rng.exp(0.6 * p.size.min(4.0).sqrt())
        } else {
            rng.exp(0.01 + 0.06 * p.size.min(4.0))
        };
        let height = p.drop_height * rng.range(0.5, 1.0) + p.size * 0.5 * rng.f();
        let fall = (2.0 * height / g).sqrt();
        let mut v = g * fall;
        let mut t = release + fall;
        let restitution = (p.bounce * surf.bounce * rng.range(0.6, 1.3)).clamp(0.0, 0.9);
        let rel = len / lmax;
        let mass = rel.powf(1.2);
        let mut wear = 1.0f32;

        for _ in 0..8 {
            let speed = (v / 4.43).min(2.0) * wear;
            let hit = mass * speed;
            if hit < 2e-3 {
                break;
            }
            let at = T0 + t * p.time_scale;
            let base_t60 = (0.02 + 0.5 * len) * decay_mul;
            for (k, ratio) in ratios.iter().enumerate().take(n_modes) {
                let freq = f1 * ratio;
                let weight = ((freq / 2000.0).powf(tilt) / (1.0 + 0.25 * k as f32)).clamp(0.05, 4.0);
                score.modes.push(Mode {
                    t: at,
                    freq,
                    t60: base_t60 / (1.0 + 0.35 * k as f32) / (1.0 + freq / 10_000.0),
                    amp: hit * weight * surf.modal_gain * 0.3,
                    pan,
                });
            }
            score.clicks.push(Click {
                t: at,
                dur: rng.range(0.0005, 0.002) * (1.0 + 10.0 * len),
                cutoff,
                amp: rel.powf(0.6) * speed * surf.click_gain * 0.3,
                pan,
            });
            if rel > 0.4 {
                score.modes.push(Mode { t: at, freq: thud_freq, t60: 0.04 * p.time_scale.sqrt(), amp: hit * surf.thud * 0.5, pan });
            }
            v *= restitution;
            t += 2.0 * v / g;
            wear *= rng.range(0.6, 1.0);
        }
    }
}

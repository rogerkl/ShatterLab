//! The deterministic layers around the impact: thump, pane ring and sub boom.

use super::events::{PLATE_K, SURFACES, T0};
use super::modal::{Click, Mode, Score};
use super::params::P;
use super::rng::Rng;

/// The object hitting the glass: a low thump plus a broadband click.
pub fn impact(p: &P, _rng: &mut Rng, score: &mut Score) {
    let size = p.size.clamp(0.05, 2.0);
    let freq = (150.0 / p.size.sqrt()).clamp(35.0, 400.0) * p.pitch_scale;
    let amp = p.intensity * size.powf(0.7) * 0.45;
    let t60 = (0.05 + 0.06 * size) * p.time_scale.sqrt();
    score.modes.push(Mode { t: T0, freq, t60, amp, pan: 0.5 });
    score.modes.push(Mode { t: T0, freq: freq * 1.6, t60: t60 * 0.6, amp: amp * 0.5, pan: 0.5 });
    score.clicks.push(Click { t: T0, dur: 0.006, cutoff: 6000.0 * p.bright_mul(), amp: 2.5 * p.intensity.max(0.1), pan: 0.5 });
}

/// The still-whole glass ringing for a moment before it lets go.
/// A gentle hit rings longer; a hard hit is cut off almost at once.
pub fn pane_ring(p: &P, rng: &mut Rng, score: &mut Score) {
    const N: usize = 14;
    let f_lo = (PLATE_K * p.thickness * 1e-3 / (p.size * p.size)).max(120.0);
    let f_hi = (f_lo * 40.0).min(9000.0);
    let soft = 1.0 - p.intensity;
    let t60 = (0.015 + 0.10 * soft * soft) * (0.5 + p.size.min(2.0)) * p.decay_mul();
    for _ in 0..N {
        let freq = rng.log_range(f_lo, f_hi) * p.pitch_scale;
        score.modes.push(Mode {
            t: T0,
            freq,
            t60: t60 * rng.range(0.5, 1.2),
            amp: 0.5 * p.intensity.max(0.05).sqrt() / (N as f32).sqrt(),
            pan: rng.range(0.3, 0.7),
        });
    }
}

/// Optional deep boom under the impact.
pub fn sub(p: &P, _rng: &mut Rng, score: &mut Score) {
    if p.sub <= 0.001 {
        return;
    }
    let t60 = (0.8 + 0.5 * p.size.min(3.0)) * p.time_scale.sqrt() * p.ring.sqrt();
    let pitch = p.pitch_scale.sqrt();
    let thud = SURFACES[p.surface].thud.max(0.5);
    for (freq, gain) in [(38.0, 1.0), (52.0, 0.7), (76.0, 0.35)] {
        score.modes.push(Mode { t: T0, freq: freq * pitch, t60: t60 * 38.0 / freq, amp: p.sub * 1.5 * gain * thud, pan: 0.5 });
    }
}

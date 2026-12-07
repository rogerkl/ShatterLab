//! **Fable** (Claude Fable 5.2): a score of events, rendered as sinusoids and noise bursts.
//!
//! The break is written as a score: an impact thump, the intact pane ringing for a moment,
//! cracking, then every shard falling, landing and bouncing with its own plate overtones.
//! Ringing parts are damped sinusoids, contacts are short filtered noise bursts. An
//! eight-line feedback-delay reverb follows; the result can be reversed.

mod events;
mod layers;
mod modal;
pub mod params;
pub mod presets;
mod rng;
mod space;

use params::P;
pub use params::PARAMS;
pub use presets::PRESETS;

/// Longest dry sound the engine will render; later events are dropped.
pub const MAX_SECONDS: f32 = 90.0;
/// Output peak after normalisation (about -1 dBFS).
pub const PEAK: f32 = 0.89;

/// Renders one sound. `values` follows the order of [`PARAMS`];
/// missing or out-of-range values are replaced or clamped.
pub fn render(values: &[f32], sample_rate: f32) -> crate::Render {
    let sr = sample_rate.clamp(8_000.0, 192_000.0);
    let p = P::from_values(values);
    let mut rng = rng::Rng::new(p.seed);
    let mut score = modal::Score::default();

    layers::impact(&p, &mut rng, &mut score);
    layers::pane_ring(&p, &mut rng, &mut score);
    events::fracture(&p, &mut rng, &mut score);
    events::debris(&p, &mut rng, &mut score);
    layers::sub(&p, &mut rng, &mut score);

    let (mut l, mut r) = modal::render_score(&mut score, &p, sr, MAX_SECONDS, &mut rng);
    space::reverb(&mut l, &mut r, &p, sr);

    // Remove the slow offset that many same-phase onsets add up to (20 Hz high-pass).
    let k = 1.0 - std::f32::consts::TAU * 20.0 / sr;
    for ch in [&mut l, &mut r] {
        let (mut x1, mut y1) = (0f32, 0f32);
        for x in ch.iter_mut() {
            y1 = *x - x1 + k * y1;
            x1 = *x;
            *x = y1;
        }
    }

    // Trim the silent tail, fade the cut, optionally reverse, normalise.
    let peak = l.iter().chain(r.iter()).fold(0f32, |m, x| m.max(x.abs()));
    if peak > 0.0 {
        let floor = peak * 3.2e-4;
        let last = (0..l.len()).rev().find(|&i| l[i].abs() > floor || r[i].abs() > floor).unwrap_or(0);
        let len = (last + (0.05 * sr) as usize).min(l.len()).max((0.1 * sr) as usize).min(l.len());
        l.truncate(len);
        r.truncate(len);
        let fade = ((0.02 * sr) as usize).min(len);
        for i in 0..fade {
            let g = i as f32 / fade as f32;
            l[len - 1 - i] *= g;
            r[len - 1 - i] *= g;
        }
        if p.reverse {
            l.reverse();
            r.reverse();
        }
        let gain = PEAK / peak;
        for x in l.iter_mut().chain(r.iter_mut()) {
            *x *= gain;
        }
    }
    let stats = crate::Stats { duration: l.len() as f32 / sr, fragments: Some(p.fragments as u32), resonant: None, events: None };
    crate::Render { left: l, right: r, sample_rate: sr, stats }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::{check_tables, defaults};
    use params::index_of;

    fn check(values: &[f32]) -> crate::Render {
        let out = render(values, 48_000.0);
        assert_eq!(out.left.len(), out.right.len());
        assert!(!out.left.is_empty());
        let peak = out.left.iter().chain(out.right.iter()).fold(0f32, |m, x| {
            assert!(x.is_finite());
            m.max(x.abs())
        });
        assert!(peak <= 1.0, "peak {peak}");
        assert!(peak > 0.5, "peak {peak}");
        assert!(out.left.len() as f32 <= (MAX_SECONDS + 10.0) * 48_000.0);
        out
    }

    #[test]
    fn tables_are_valid() {
        check_tables(PARAMS, PRESETS);
    }

    #[test]
    fn same_seed_same_sound() {
        let v = defaults(PARAMS);
        let (a, b) = (check(&v), check(&v));
        assert!(a.left == b.left && a.right == b.right);
        let mut v2 = v.clone();
        v2[index_of("seed").unwrap()] = 2.0;
        assert!(check(&v2).left != a.left);
    }

    #[test]
    fn every_preset_renders() {
        for preset in PRESETS {
            check(&preset.resolve(PARAMS));
        }
    }

    #[test]
    fn parameter_extremes_are_safe() {
        for (i, d) in PARAMS.iter().enumerate() {
            for value in [d.min, d.max] {
                let mut v = defaults(PARAMS);
                v[i] = value;
                check(&v);
            }
        }
        check(&PARAMS.iter().map(|d| d.min).collect::<Vec<_>>());
        check(&PARAMS.iter().map(|d| d.max).collect::<Vec<_>>());
        check(&[f32::NAN, f32::INFINITY, -1e9]);
    }

    #[test]
    fn time_scale_stretches_the_sound() {
        let mut v = defaults(PARAMS);
        v[index_of("room_mix").unwrap()] = 0.0;
        let normal = check(&v).left.len();
        v[index_of("time_scale").unwrap()] = 4.0;
        let slow = check(&v).left.len();
        assert!(slow as f32 > normal as f32 * 2.5, "{normal} -> {slow}");
    }
}

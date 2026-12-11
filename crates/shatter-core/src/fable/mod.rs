//! **Fable** (Claude Fable 5.2): event-driven modal synthesis of breaking glass.
//!
//! The work is split in two. `fracture` decides what happens: a seeded model breaks the
//! object into fragments with power-law sizes, gives each the bending modes its size and
//! thickness allow, and follows every fragment to rest, so that each contact becomes a timed
//! strike. `render` turns that scene into sound: every mode is a decaying phasor, driven by a
//! short burst of noise at each contact. Slow motion, pitch, harmonicity, tuning, bend and
//! drift are applied there, uniformly. This file adds distance, reverb, trimming and level.
//!
//! The constants were calibrated against recordings of breaking glass by measurement; see the
//! original project for the calibration tools.

mod dsp;
mod fracture;
mod material;
pub mod params;
pub mod presets;
mod render;
mod reverb;
mod rng;

use params::{Params, id};
pub use params::PARAMS;
pub use presets::PRESETS;

/// Longest render, in frames: two minutes at 48 kHz.
pub const MAX_FRAMES: usize = 48_000 * 120;

/// Gain used when normalisation is off, chosen so the default window pane
/// peaks a few decibels below full scale.
const FIXED_GAIN: f32 = 1.0 / 100.0;

/// Renders one sound. `values` follows the order of [`PARAMS`]; missing or out-of-range
/// values are replaced or clamped.
pub fn render(values: &[f32], sample_rate: f32) -> crate::Render {
    let (p, seed) = Params::from_values(values);
    render_layers(&p, seed, sample_rate, !0)
}

/// As `render`, but only the strike kinds whose bit is set in `kinds` (see
/// `fracture::kind`): one layer of the sound at a time.
fn render_layers(p: &Params, seed: u32, sample_rate: f32, kinds: u32) -> crate::Render {
    let sr = sample_rate.clamp(8_000.0, 192_000.0);
    let slow = p[id::SLOWMO];
    let follow = p[id::PITCH_FOLLOW];
    // True slow motion lowers every frequency and lengthens every ring by the
    // same factor; `follow` blends between that and leaving the pitch alone.
    let f_scale = slow.powf(-follow) * 2f32.powf(p[id::PITCH] / 12.0);
    let tau_scale = slow.powf(follow);
    let (bend, drift) = (p[id::BEND], p[id::DRIFT]);
    let down = (-bend).max(0.0) + (-drift).max(0.0);
    let f_top = 0.47 * sr / f_scale * 2f32.powf(down);

    let scene = fracture::build(p, seed, f_top);

    let dist = p[id::DISTANCE];
    let cfg = render::Cfg {
        sr,
        t_scale: slow as f64,
        f_scale,
        tau_scale,
        ring: p[id::RING],
        harmonic: p[id::HARMONIC],
        tune: p[id::TUNE],
        chord: p[id::CHORD] as usize,
        root: p[id::ROOT],
        bend,
        drift,
        width: p[id::WIDTH] * (1.0 - 0.6 * dist),
        t0: 0.003,
        kinds,
    };
    let reverb = p[id::REVERB];
    let room = p[id::ROOM];
    let max_len = (p[id::MAX_LEN] as f64).min(MAX_FRAMES as f64 / sr as f64);
    let tail = if reverb > 0.0 { room as f64 * 1.1 + 0.15 } else { 0.0 };
    let total = (render::estimate_len(&scene, &cfg) + tail + 0.05).min(max_len);
    let n = ((total * sr as f64) as usize).max(64);

    let mut left = vec![0.0f32; n];
    let mut right = vec![0.0f32; n];
    let mut strikes = Vec::new();
    render::render(&scene, &cfg, &mut left, &mut right, &mut strikes, &mut |_| {});

    // Distance: air and walls take the top end away.
    if dist > 0.0 {
        let fc = 1_500.0 + 20_000.0 * (1.0 - dist).powf(2.2);
        if fc < 0.45 * sr {
            dsp::lowpass(&mut left, fc, sr, 2);
            dsp::lowpass(&mut right, fc, sr, 2);
        }
    }
    if reverb > 0.0 {
        let wet = reverb * (1.0 + 1.5 * dist) * 1.4;
        reverb::apply(&mut left, &mut right, sr, room, 1.0 - 0.35 * reverb, wet);
    }
    dsp::highpass(&mut left, 20.0, sr, 2);
    dsp::highpass(&mut right, 20.0, sr, 2);

    // Trim the silent tail.
    let peak = dsp::peak(&left).max(dsp::peak(&right));
    let floor = peak * dsp::db_to_lin(-72.0);
    let mut end = n;
    while end > 1 && left[end - 1].abs() <= floor && right[end - 1].abs() <= floor {
        end -= 1;
    }
    let truncated = end == n && (n as f64) >= max_len * sr as f64 - 1.0;
    let end = (end + (0.03 * sr) as usize).min(n);
    left.truncate(end);
    right.truncate(end);
    let fade = (((if truncated { 0.08 } else { 0.015 }) * sr) as usize).min(end);
    for i in 0..fade {
        let g = i as f32 / fade as f32;
        left[end - 1 - i] *= g;
        right[end - 1 - i] *= g;
    }

    // Level.
    let level = dsp::db_to_lin(p[id::LEVEL]);
    if p[id::NORMALIZE] >= 0.5 {
        if peak > 0.0 {
            let g = level / peak;
            left.iter_mut().for_each(|x| *x *= g);
            right.iter_mut().for_each(|x| *x *= g);
        }
    } else {
        let g = FIXED_GAIN * level;
        let clip = |x: f32| {
            let a = x.abs();
            if a <= 0.7 { x } else { x.signum() * (0.7 + 0.3 * ((a - 0.7) / 0.3).tanh()) }
        };
        left.iter_mut().for_each(|x| *x = clip(*x * g));
        right.iter_mut().for_each(|x| *x = clip(*x * g));
    }

    if p[id::REVERSE] >= 0.5 {
        left.reverse();
        right.reverse();
    }

    let stats = crate::Stats {
        duration: end as f32 / sr,
        fragments: Some(scene.n_fragments),
        resonant: Some(scene.n_resonant),
        events: Some(scene.events.len() as u32),
    };
    crate::Render { left, right, sample_rate: sr, stats }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::{check_tables, defaults};
    use params::index_of;

    /// Renders at 24 kHz, as the original tests do, to keep them quick.
    fn quick(values: &[f32]) -> crate::Render {
        let out = render(values, 24_000.0);
        assert_eq!(out.left.len(), out.right.len());
        assert!(out.left.iter().chain(&out.right).all(|x| x.is_finite()));
        out
    }

    fn with(changes: &[(&str, f32)]) -> Vec<f32> {
        let mut v = defaults(PARAMS);
        for &(id, x) in changes {
            v[index_of(id).unwrap()] = x;
        }
        v
    }

    #[test]
    fn tables_are_valid() {
        check_tables(PARAMS, PRESETS);
        assert_eq!(PARAMS.len(), id::SEED + 1);
        assert_eq!(PARAMS[id::LEVEL].id, "level");
        assert_eq!(PARAMS[id::SEED].id, "seed");
    }

    #[test]
    fn same_seed_same_sound() {
        let a = quick(&with(&[("seed", 7.0)]));
        let b = quick(&with(&[("seed", 7.0)]));
        assert_eq!(a.left, b.left);
        assert_eq!(a.right, b.right);
        let c = quick(&with(&[("seed", 8.0)]));
        assert_ne!(a.left, c.left);
    }

    #[test]
    fn every_preset_renders_cleanly() {
        for preset in PRESETS {
            let mut v = preset.resolve(PARAMS);
            let max_len = index_of("max_len").unwrap();
            v[max_len] = v[max_len].min(6.0);
            let o = quick(&v);
            assert!(o.left.len() > 1_000, "{}: too short", preset.name);
            let mut peak = 0.0f32;
            let mut energy = 0.0f64;
            for (&l, &r) in o.left.iter().zip(&o.right) {
                peak = peak.max(l.abs()).max(r.abs());
                energy += (l * l + r * r) as f64;
            }
            // Normalised to -1 dB by default.
            assert!(peak <= 1.0 && peak > 0.5, "{}: peak {peak}", preset.name);
            assert!(energy > 1.0, "{}: silent", preset.name);
            assert!(o.stats.events.unwrap() > 100, "{}: too few strikes", preset.name);
        }
    }

    #[test]
    fn out_of_range_parameters_are_tolerated() {
        let mut v: Vec<f32> = PARAMS
            .iter()
            .enumerate()
            .map(|(i, d)| if i % 3 == 0 { f32::NAN } else if i % 3 == 1 { d.max * 1.0e6 + 1.0 } else { -1.0e9 })
            .collect();
        v[index_of("max_len").unwrap()] = 2.0;
        quick(&v);
    }

    #[test]
    fn slow_motion_stretches_time() {
        let a = quick(&with(&[("reverb", 0.0), ("max_len", 60.0), ("seed", 3.0)]));
        let b = quick(&with(&[("reverb", 0.0), ("max_len", 60.0), ("seed", 3.0), ("slowmo", 4.0)]));
        let ratio = b.left.len() as f32 / a.left.len() as f32;
        assert!(ratio > 2.5 && ratio < 6.0, "length ratio {ratio}");
    }

    #[test]
    fn reverse_mirrors_the_sound() {
        let a = quick(&with(&[("seed", 5.0)]));
        let b = quick(&with(&[("seed", 5.0), ("reverse", 1.0)]));
        assert_eq!(a.left.len(), b.left.len());
        let n = a.left.len();
        for i in (0..n).step_by(97) {
            assert_eq!(a.left[i], b.left[n - 1 - i]);
        }
    }

    #[test]
    fn layers_add_up_to_the_whole() {
        let (p, _) = Params::from_values(&with(&[("normalize", 0.0), ("level", -24.0), ("reverb", 0.0)]));
        let whole = render_layers(&p, 2, 24_000.0, !0);
        let mut sum = vec![0.0f32; whole.left.len()];
        for k in 0..9u32 {
            let part = render_layers(&p, 2, 24_000.0, (1 << k) | (1 << 9));
            for (s, x) in sum.iter_mut().zip(&part.left) {
                *s += *x;
            }
        }
        let err = whole.left.iter().zip(&sum).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        let peak = whole.left.iter().fold(0.0f32, |m, a| m.max(a.abs()));
        assert!(err < peak * 0.02, "layers differ from the whole by {err} (peak {peak})");
    }
}

//! **Neon** (Gemini 4 Neon): layered procedural synthesis.
//!
//! Five layers are mixed into one buffer: pre-crack creaks and the striker's impact with the
//! intact pane ringing, a dense burst of crack snaps, persistent modal shards with bounce and
//! avalanche physics, a sparkle of fine glass dust, and finally early reflections, a
//! shimmering feedback-delay reverb, brightness, reverse and a peak limiter.
//!
//! Ported unchanged from its own project, so it sounds the same. That includes its
//! rounded constants such as 6.28 for a random phase, which clippy would rather see as `TAU`.

#![allow(clippy::approx_constant)]

mod debris;
mod dsp;
mod fracture;
mod impact;
pub mod params;
pub mod presets;
mod rng;
mod shards;
mod space;

use dsp::StereoBuffer;
pub use params::{GlassParams, PARAMS};
pub use presets::PRESETS;
use rng::Rng;

/// Renders a complete stereo breaking-glass sound for the given parameters and seed.
fn synthesize(params: &GlassParams, seed: u64, sample_rate: f32) -> StereoBuffer {
    let p = params.sanitized();
    let sr = sample_rate.clamp(22050.0, 96000.0);
    let max_samples = ((p.max_duration * sr).round() as usize).clamp(4096, (12.5 * sr) as usize);

    let mut buf = StereoBuffer::new(max_samples, sr);
    let mut rng = Rng::new(seed);

    // Layer 1: Pre-crack stress, striker impact thud, intact-pane flex ring
    let t0 = impact::render_impact(&mut buf, &p, &mut rng);

    // Layer 2: High-density crack propagation burst & brittle snaps
    fracture::render_fracture_burst(&mut buf, t0, &p, &mut rng);

    // Layer 3: Persistent modal shards + 3D rigid-body bounce & avalanche physics
    shards::render_shards(&mut buf, t0, &p, &mut rng);

    // Layer 4: Fine glass-dust / micro-splinter sparkle layer
    debris::render_debris(&mut buf, t0, &p, &mut rng);

    // Layer 5: Brightness tilt, Early Reflections + 8-ch FDN Shimmer Reverb, Reverse, Master Limiter
    space::apply_space_and_master(&mut buf, &p);

    buf
}

/// Renders values in [`PARAMS`] order.
pub fn render(values: &[f32], sample_rate: f32) -> crate::Render {
    let values = crate::param::sanitize(PARAMS, values);
    let p = GlassParams::from_slice(&values[..params::SEED]).world_scaled();
    let buf = synthesize(&p, values[params::SEED] as u64, sample_rate);
    crate::Render {
        stats: crate::Stats {
            duration: buf.len() as f32 / buf.sr,
            fragments: Some(p.shard_count as u32),
            resonant: None,
            events: None,
        },
        sample_rate: buf.sr,
        left: buf.left,
        right: buf.right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::{Kind, check_tables, defaults};

    #[test]
    fn tables_are_valid() {
        check_tables(PARAMS, PRESETS);
        assert_eq!(PARAMS[params::SEED].kind, Kind::Seed);
        assert_eq!(params::SEED, PARAMS.len() - 1);
    }

    #[test]
    fn deterministic_seeded_render() {
        let v = defaults(PARAMS);
        let (a, b) = (render(&v, 48000.0), render(&v, 48000.0));
        assert_eq!(a.left, b.left);
        assert_eq!(a.right, b.right);
        let mut other = v.clone();
        other[params::SEED] += 1.0;
        assert_ne!(render(&other, 48000.0).left, a.left);
    }

    #[test]
    fn all_presets_finite_and_bounded() {
        for preset in PRESETS {
            let buf = render(&preset.resolve(PARAMS), 48000.0);
            assert!(buf.left.len() >= 10000, "{} too short", preset.name);
            let mut pk = 0.0f32;
            for (&l, &r) in buf.left.iter().zip(buf.right.iter()) {
                assert!(l.is_finite() && r.is_finite(), "NaN/inf in {}", preset.name);
                pk = pk.max(l.abs()).max(r.abs());
            }
            assert!(pk > 0.25 && pk <= 1.0, "{} peak out of bounds: {pk}", preset.name);
        }
    }

    #[test]
    fn extreme_parameter_corners_stable() {
        let low: Vec<f32> = PARAMS.iter().map(|s| s.min).collect();
        let high: Vec<f32> = PARAMS.iter().map(|s| s.max).collect();
        for v in [low, high] {
            let buf = render(&v, 48000.0);
            assert!(buf.left.len() >= 4096);
            assert!(buf.left.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
            assert!(buf.right.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
        }
    }
}

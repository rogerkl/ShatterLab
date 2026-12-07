//! **Opus** (Claude Opus 5.5): physically informed modal synthesis.
//!
//! The glass breaks into shards with power-law sizes; each shard is a bank of decaying
//! resonances (plate modes scaled by thickness / size²) that is struck again by every
//! collision, landing and bounce. Time, pitch and ring length are independent, so slow motion
//! stays clean. See [`synth`] for the details.

mod dsp;
pub mod params;
pub mod presets;
mod rng;
pub mod synth;

pub use params::{PARAMS, Params};
pub use presets::PRESETS;

/// Renders values in [`PARAMS`] order.
pub fn render(values: &[f32], sample_rate: f32) -> crate::Render {
    let out = synth::render(&Params::from_slice(values), sample_rate);
    crate::Render {
        left: out.left,
        right: out.right,
        sample_rate: out.sample_rate,
        stats: crate::Stats {
            duration: out.stats.duration,
            fragments: Some(out.stats.fragments),
            resonant: Some(out.stats.resonant),
            events: Some(out.stats.events),
        },
    }
}

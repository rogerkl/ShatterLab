//! ShatterLab: synthesised breaking glass, from a wine glass to a cathedral window.
//!
//! Three independent engines, each with its own parameters and presets, behind one
//! interface: [`ENGINES`]. Nothing is sampled, and rendering is deterministic: the same
//! engine, values and seed always give the same sound.
//!
//! Shared by all engines: the parameter and preset descriptions the page builds its controls
//! from ([`param`]), the chords and scales they tune to ([`tuning`]), the spectrogram
//! ([`analysis`]) and the mixing of several renders into a multi-impact sound ([`mix`]). Each engine keeps its own random generator, filters and
//! reverb, so it sounds exactly as it did on its own.

pub mod analysis;
pub mod fable;
pub mod mix;
pub mod neon;
pub mod opus;
pub mod param;
pub mod tuning;

pub use param::{Kind, ParamSpec, Preset, Random};

/// A rendered sound.
pub struct Render {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub sample_rate: f32,
    pub stats: Stats,
}

/// Facts about a render, for the status line. Engines report what they know.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Length in seconds.
    pub duration: f32,
    /// Shards.
    pub fragments: Option<u32>,
    /// Shards that ring audibly.
    pub resonant: Option<u32>,
    /// Breaks, collisions, landings and bounces.
    pub events: Option<u32>,
}

pub struct Engine {
    pub id: &'static str,
    pub name: &'static str,
    /// The model that wrote it.
    pub author: &'static str,
    pub description: &'static str,
    pub params: &'static [ParamSpec],
    pub presets: &'static [Preset],
    render: fn(&[f32], f32) -> Render,
}

impl Engine {
    /// Renders values in the order of [`Engine::params`]. Missing values take their
    /// defaults and everything is clamped to its range.
    pub fn render(&self, values: &[f32], sample_rate: f32) -> Render {
        (self.render)(values, sample_rate)
    }

    pub fn defaults(&self) -> Vec<f32> {
        param::defaults(self.params)
    }
}

/// All engines, in the order the page shows them.
pub static ENGINES: &[Engine] = &[
    Engine {
        id: "opus",
        name: "Opus",
        author: "Claude Opus 5.5",
        description: "Physically informed modal synthesis: every shard is a bank of plate resonances, struck again by each collision and bounce.",
        params: opus::PARAMS,
        presets: opus::PRESETS,
        render: opus::render,
    },
    Engine {
        id: "neon",
        name: "Neon",
        author: "Gemini 4 Neon",
        description: "Layered procedural synthesis: creaks and impact, a crack burst, bouncing modal shards, glass dust and a shimmering reverb.",
        params: neon::PARAMS,
        presets: neon::PRESETS,
        render: neon::render,
    },
    Engine {
        id: "fable",
        name: "Fable",
        author: "Claude Fable 5.2",
        description: "Event-driven modal synthesis: a fracture model follows every fragment to rest, and each contact drives its plate modes with a short rattle of noise.",
        params: fable::PARAMS,
        presets: fable::PRESETS,
        render: fable::render,
    },
];

pub fn engine(id: &str) -> Option<&'static Engine> {
    ENGINES.iter().find(|e| e.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engines_render_at_other_rates() {
        for e in ENGINES {
            let out = e.render(&e.defaults(), 44_100.0);
            assert_eq!(out.sample_rate, 44_100.0, "{}", e.id);
            assert_eq!(out.left.len(), out.right.len(), "{}", e.id);
            let seconds = out.left.len() as f32 / out.sample_rate;
            assert!((seconds - out.stats.duration).abs() < 0.01, "{}: {seconds} vs {:?}", e.id, out.stats);
            assert!(out.left.iter().chain(&out.right).all(|x| x.is_finite() && x.abs() <= 1.0), "{}", e.id);
        }
    }

    #[test]
    fn ids_are_unique() {
        for (i, e) in ENGINES.iter().enumerate() {
            assert!(ENGINES[..i].iter().all(|o| o.id != e.id));
            assert_eq!(engine(e.id).map(|f| f.name), Some(e.name));
        }
    }
}

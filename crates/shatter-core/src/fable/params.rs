//! Fable engine parameters: the [`PARAMS`] table and the typed view [`P`] the synthesis uses.

use crate::param::{Kind, ParamSpec, Random, sanitize};

pub const SURFACE_NAMES: &[&str] = &["Concrete", "Tile", "Wood", "Carpet"];

#[rustfmt::skip]
pub const PARAMS: &[ParamSpec] = &[
    ParamSpec::new("size", "Size", "Glass", [0.05, 5.0], 0.7, "m", Random::range(0.05, 5.0),
        "Largest dimension of the object that breaks.").log(),
    ParamSpec::new("thickness", "Thickness", "Glass", [1.0, 25.0], 4.0, "mm", Random::range(1.5, 15.0),
        "Thicker glass gives higher-pitched shards and a heavier hit.").log(),
    ParamSpec::new("intensity", "Impact intensity", "Glass", [0.0, 1.0], 0.7, "", Random::range(0.3, 1.0),
        "How hard it is hit: more cracking, smaller pieces, more thump."),
    ParamSpec::new("fragments", "Fragments", "Glass", [5.0, 3000.0], 300.0, "", Random::range(20.0, 1500.0),
        "Number of shards that fall.").kind(Kind::Count),
    ParamSpec::new("damping", "Damping", "Glass", [0.2, 5.0], 1.0, "×", Random::range(0.5, 2.5),
        "Material damping: higher makes shards ring shorter.").log(),
    ParamSpec::new("brightness", "Brightness", "Glass", [-1.0, 1.0], 0.0, "", Random::range(-0.6, 0.6),
        "Spectral tilt, from dark to bright."),
    ParamSpec::new("drop_height", "Drop height", "Fall", [0.05, 10.0], 1.2, "m", Random::range(0.2, 6.0),
        "How far the shards fall before hitting the floor.").log(),
    ParamSpec::new("surface", "Floor", "Fall", [0.0, 3.0], 0.0, "", Random::range(0.0, 3.0),
        "What the shards land on.").kind(Kind::Choice(SURFACE_NAMES)),
    ParamSpec::new("bounce", "Bounce", "Fall", [0.0, 0.8], 0.35, "", Random::range(0.1, 0.7),
        "How much shards rebound: more bounce gives longer clinking tails."),
    ParamSpec::new("width", "Stereo width", "Space", [0.0, 1.0], 0.7, "", Random::range(0.4, 1.0),
        "How far shards spread between left and right."),
    ParamSpec::new("room_size", "Room size", "Space", [0.0, 1.0], 0.3, "", Random::range(0.1, 0.9),
        "Reverb size and length."),
    ParamSpec::new("room_mix", "Room mix", "Space", [0.0, 1.0], 0.12, "", Random::range(0.05, 0.5),
        "Reverb amount."),
    ParamSpec::new("time_scale", "Time scale", "Creative", [0.1, 20.0], 1.0, "×", Random::range(0.8, 8.0).neutral(0.5),
        "Slow motion: stretches when things happen without lowering the pitch.").log(),
    ParamSpec::new("pitch_scale", "Pitch scale", "Creative", [0.1, 4.0], 1.0, "×", Random::range(0.3, 2.0).neutral(0.4),
        "Transposes everything: low values sound huge.").log(),
    ParamSpec::new("gravity", "Gravity", "Creative", [0.05, 5.0], 1.0, "g", Random::range(0.1, 2.0).neutral(0.5),
        "Low gravity gives slow falls and long, lazy bounces.").log(),
    ParamSpec::new("ring", "Ring length", "Creative", [0.2, 20.0], 1.0, "×", Random::range(0.5, 6.0).neutral(0.4),
        "How long every shard keeps ringing.").log(),
    ParamSpec::new("inharmonicity", "Inharmonicity", "Creative", [0.0, 1.0], 0.85, "", Random::range(0.0, 1.0).neutral(0.6),
        "100% gives glass-like overtones, 0% pure musical ones."),
    ParamSpec::new("sub", "Sub boom", "Creative", [0.0, 1.0], 0.0, "", Random::range(0.2, 0.9).neutral(0.6),
        "Adds a deep boom under the impact."),
    ParamSpec::new("shimmer", "Shimmer", "Creative", [0.0, 1.0], 0.0, "", Random::range(0.1, 0.8).neutral(0.6),
        "Detunes each overtone against itself for a beating, glistening tail."),
    ParamSpec::new("reverse", "Reverse", "Creative", [0.0, 1.0], 0.0, "", Random::range(0.0, 1.0).neutral(0.85),
        "Plays the finished sound backwards, reverb included.").kind(Kind::Toggle),
    ParamSpec::seed(1.0, "Same seed and settings give exactly the same sound."),
];

pub fn index_of(id: &str) -> Option<usize> {
    PARAMS.iter().position(|p| p.id == id)
}

/// Typed view of a sanitized value array.
pub struct P {
    pub size: f32,
    pub thickness: f32,
    pub intensity: f32,
    pub fragments: usize,
    pub damping: f32,
    pub brightness: f32,
    pub drop_height: f32,
    pub surface: usize,
    pub bounce: f32,
    pub width: f32,
    pub room_size: f32,
    pub room_mix: f32,
    pub time_scale: f32,
    pub pitch_scale: f32,
    pub gravity: f32,
    pub ring: f32,
    pub inharmonicity: f32,
    pub sub: f32,
    pub shimmer: f32,
    pub reverse: bool,
    pub seed: u64,
}

impl P {
    pub fn from_values(values: &[f32]) -> P {
        let v = sanitize(PARAMS, values);
        let g = |id: &str| v[index_of(id).expect("unknown parameter id")];
        P {
            size: g("size"),
            thickness: g("thickness"),
            intensity: g("intensity"),
            fragments: g("fragments") as usize,
            damping: g("damping"),
            brightness: g("brightness"),
            drop_height: g("drop_height"),
            surface: g("surface") as usize,
            bounce: g("bounce"),
            width: g("width"),
            room_size: g("room_size"),
            room_mix: g("room_mix"),
            time_scale: g("time_scale"),
            pitch_scale: g("pitch_scale"),
            gravity: g("gravity"),
            ring: g("ring"),
            inharmonicity: g("inharmonicity"),
            sub: g("sub"),
            shimmer: g("shimmer"),
            reverse: g("reverse") > 0.5,
            seed: g("seed") as u64,
        }
    }

    /// Decay-time multiplier shared by all ringing parts.
    pub fn decay_mul(&self) -> f32 {
        self.ring / self.damping * self.time_scale.sqrt()
    }

    /// Cutoff multiplier for noise parts.
    pub fn bright_mul(&self) -> f32 {
        2f32.powf(self.brightness * 1.5)
    }
}

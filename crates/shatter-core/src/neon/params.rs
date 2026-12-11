//! Neon engine parameters: the typed [`GlassParams`] the synthesis uses, and the [`PARAMS`]
//! table (same order, plus the seed) the page builds its controls from.

use crate::param::{Kind, ParamSpec, Random, sanitize};
use crate::tuning::{self, NOTE_NAMES, SCALE_NAMES};

/// Index of the seed in [`PARAMS`]; the synthesis parameters come before it.
pub const SEED: usize = 27;

const OBJECT: &str = "Object & material";
const IMPACT: &str = "Impact & fracture";
const PHYSICS: &str = "Physics & time";
const TONE: &str = "Creative & tone";
const SPACE: &str = "Space & output";

#[rustfmt::skip]
pub const PARAMS: &[ParamSpec] = &[
    ParamSpec::new("size", "Size", OBJECT, [0.0, 1.0], 0.44, "", Random::range(0.0, 1.0),
        "From a wine glass to a skyscraper monolith. Above 55% the pitch dives for colossal glass.")
        .bands(&[(0.16, "Tiny"), (0.36, "Medium"), (0.58, "Window"), (0.80, "Giant"), (1.0, "Colossal")]),
    ParamSpec::new("thickness", "Thickness", OBJECT, [0.0, 1.0], 0.46, "", Random::range(0.0, 1.0),
        "From a wafer-thin bulb to a heavy glass slab."),
    ParamSpec::new("scale", "World scale", OBJECT, [0.2, 40.0], 1.0, "×", Random::range(0.25, 8.0).neutral(0.5),
        "Scales every length at once, like filming a miniature or a giant: pitch drops in proportion, the glass rings longer, and falls and bounces take longer with the square root.")
        .log(),
    ParamSpec::new("material", "Material", OBJECT, [0.0, 1.0], 0.0, "", Random::range(0.0, 1.0),
        "Glass, crystal, ice or ceramic: changes pitch, ring and damping.")
        .bands(&[(0.16, "Soda glass"), (0.48, "Lead crystal"), (0.80, "Brittle ice"), (1.0, "Ceramic")]),
    ParamSpec::new("shard_count", "Shard count", OBJECT, [12.0, 350.0], 165.0, "", Random::range(18.0, 320.0),
        "Number of ringing shards simulated.")
        .kind(Kind::Count),
    ParamSpec::new("intensity", "Impact intensity", IMPACT, [0.05, 1.0], 0.82, "", Random::range(0.28, 1.0),
        "Strike force: burst density and how far shards scatter."),
    ParamSpec::new("striker_hardness", "Striker hardness", IMPACT, [0.0, 1.0], 0.55, "", Random::range(0.0, 1.0),
        "From a blunt thud to a sharp steel or bullet snap."),
    ParamSpec::new("pre_crack_stress", "Pre-crack tension", IMPACT, [0.0, 1.0], 0.05, "", Random::range(0.1, 0.88).neutral(0.5),
        "Hairline stress cracks and groans before the break."),
    ParamSpec::new("cascade_spread", "Cascade avalanche", IMPACT, [0.0, 1.0], 0.52, "", Random::range(0.0, 0.95),
        "From one instant burst to a long curtain of falling glass."),
    ParamSpec::new("time_scale", "Speed", PHYSICS, [0.12, 2.5], 1.0, "×", Random::range(0.18, 1.75).neutral(0.35),
        "Below 1× is slow motion: 0.25× is four times slower.")
        .log(),
    ParamSpec::new("pitch_coupling", "Pitch drop", PHYSICS, [0.0, 3.0], 0.0, "", Random::range(0.0, 2.4).neutral(0.35),
        "Drops the pitch toward sub-bass; deeper still in slow motion."),
    ParamSpec::new("gravity", "Gravity", PHYSICS, [0.02, 2.5], 1.0, "g", Random::range(0.05, 1.85).neutral(0.4),
        "1 g is Earth; near zero the shards float and collide.")
        .log(),
    ParamSpec::new("drop_height", "Drop height", PHYSICS, [0.05, 1.0], 0.65, "", Random::range(0.08, 1.0),
        "From a break on the floor to a drop of several storeys."),
    ParamSpec::new("surface_hardness", "Surface hardness", PHYSICS, [0.0, 1.0], 0.82, "", Random::range(0.15, 1.0),
        "What the shards land on: carpet damps them, concrete and tile let them bounce.")
        .bands(&[(0.25, "Carpet"), (0.62, "Wood"), (1.0, "Concrete")]),
    ParamSpec::new("harmonicity", "Harmonicity", TONE, [0.0, 1.0], 0.0, "", Random::range(0.0, 1.0).neutral(0.4),
        "Moves each shard's overtones from the irregular pattern of glass towards harmonic ones."),
    ParamSpec::new("tune", "Tuning amount", TONE, [0.0, 1.0], 0.0, "", Random::range(0.3, 1.0).neutral(0.6),
        "Pulls each shard's pitch towards the nearest note of the chord or scale. Harmonicity decides how far its overtones follow."),
    ParamSpec::new("chord", "Chord or scale", TONE, [0.0, tuning::LAST_SCALE], tuning::MAJOR_HEXATONIC, "", Random::range(0.0, tuning::LAST_SCALE),
        "Notes the tuning amount pulls towards: a chord, a scale, or a scale from Java, Japan, Okinawa, the Arab world or India. Slendro, pelog and the maqams lie between the keys of a piano.")
        .kind(Kind::Choice(SCALE_NAMES)),
    ParamSpec::new("root", "Root note", TONE, [0.0, 11.0], tuning::D, "", Random::range(0.0, 11.0),
        "Root of the chord or scale.")
        .kind(Kind::Choice(NOTE_NAMES)),
    ParamSpec::new("decay_scale", "Modal decay", TONE, [0.2, 4.0], 0.95, "×", Random::range(0.35, 3.4),
        "Ring time of every shard: short dry tinks to singing crystal clouds.")
        .log(),
    ParamSpec::new("shimmer", "Crystal shimmer", TONE, [0.0, 1.0], 0.0, "", Random::range(0.1, 0.82).neutral(0.48),
        "An octave-up crystalline feedback tail in the reverb."),
    ParamSpec::new("brightness", "Brightness", TONE, [0.0, 1.0], 0.54, "", Random::range(0.22, 0.88),
        "From warm and dark to sparkling; 50% is neutral."),
    ParamSpec::new("reverse", "Reverse", TONE, [0.0, 1.0], 0.0, "", Random::range(0.0, 1.0).neutral(0.85),
        "Plays the finished sound backwards: glass reassembling.")
        .kind(Kind::Toggle),
    ParamSpec::new("room_size", "Room size", SPACE, [0.0, 1.0], 0.38, "", Random::range(0.08, 0.98),
        "From a tight booth to a cathedral or glass canyon."),
    ParamSpec::new("reverb_wet", "Reverb mix", SPACE, [0.0, 1.0], 0.22, "", Random::range(0.06, 0.65),
        "Early reflections and an eight-line feedback delay network."),
    ParamSpec::new("stereo_width", "Stereo width", SPACE, [0.0, 1.0], 0.82, "", Random::range(0.35, 1.0),
        "From mono to a wide scatter of shards."),
    ParamSpec::new("max_duration", "Duration cap", SPACE, [0.5, 12.0], 4.2, "s", Random::range(1.8, 9.5).per("time_scale", 2.2),
        "Longest the sound may last; silence at the end is trimmed. Slow motion and a large world scale need more.")
        .step(0.1),
    ParamSpec::new("temper_uniformity", "Tempered pebbles", OBJECT, [0.0, 1.0], 0.06, "", Random::range(0.0, 1.0).neutral(0.3),
        "From jagged plate shards to the uniform pebbles of tempered glass."),
    ParamSpec::seed(2026.0, "Same settings and seed always give the same sound."),
];

#[derive(Clone, Copy, Debug)]
pub struct GlassParams {
    // Object & Material
    pub size: f32,              // 0.0 (tiny wine glass) .. 1.0 (colossal monolith)
    pub thickness: f32,         // 0.0 (wafer-thin) .. 1.0 (heavy plate/crystal)
    pub world: f32,             // 0.2 .. 40: every length times this
    pub material: f32,          // 0.0=Glass, 0.33=Crystal, 0.66=Ice, 1.0=Ceramic/Quartz
    pub shard_count: f32,       // 12.0 .. 350.0

    // Impact & Fracture
    pub intensity: f32,         // 0.0 .. 1.0
    pub striker_hardness: f32,  // 0.0 (blunt/soft) .. 1.0 (steel/bullet)
    pub pre_crack_stress: f32,  // 0.0 (instant) .. 1.0 (dramatic tension creaks before shatter)
    pub cascade_spread: f32,    // 0.0 (instant burst) .. 1.0 (long falling avalanche)

    // Physics & Time
    pub time_scale: f32,        // 0.12 (8x slow-mo) .. 2.5 (fast)
    pub pitch_coupling: f32,    // 0.0 (no drop) .. 3.0 (extreme sub-bass & slow-mo pitch drop)
    pub gravity: f32,           // 0.02 (near zero-G) .. 2.5 (heavy)
    pub drop_height: f32,       // 0.05 (floor) .. 1.0 (multi-story)
    pub surface_hardness: f32,  // 0.0 (carpet) .. 1.0 (concrete/tile)

    // Creative & Tone
    pub harmonicity: f32,       // 0.0 (inharmonic glass) .. 1.0 (harmonic overtones)
    pub tune: f32,              // 0.0 .. 1.0: pull toward the chord or scale
    pub chord: f32,             // index into tuning::SCALES
    pub root: f32,              // semitones above C
    pub decay_scale: f32,       // 0.2 .. 4.0 (T60 modal multiplier)
    pub shimmer: f32,           // 0.0 .. 1.0 (octave/fifth feedback shimmer)
    pub brightness: f32,        // 0.0 .. 1.0 (0.5 = neutral)
    pub reverse: f32,           // >= 0.5 reverses final audio

    // Space & Structure
    pub room_size: f32,         // 0.0 (dry) .. 1.0 (cathedral/canyon)
    pub reverb_wet: f32,        // 0.0 .. 1.0
    pub stereo_width: f32,      // 0.0 .. 1.0
    pub max_duration: f32,      // 0.5 .. 12.0 seconds
    pub temper_uniformity: f32, // 0.0 (jagged plate) .. 1.0 (uniform tempered pebbles)
}

impl Default for GlassParams {
    fn default() -> Self {
        Self::from_slice(&[])
    }
}

impl GlassParams {
    /// Builds parameters from values in [`PARAMS`] order (the seed, last, is not part of
    /// them). Missing values take their defaults; everything is clamped to its range.
    pub fn from_slice(s: &[f32]) -> Self {
        let v = sanitize(PARAMS, s);
        let g = |id: &str| v[PARAMS.iter().position(|p| p.id == id).expect("unknown parameter id")];
        Self {
            size: g("size"),
            thickness: g("thickness"),
            world: g("scale"),
            material: g("material"),
            shard_count: g("shard_count"),
            intensity: g("intensity"),
            striker_hardness: g("striker_hardness"),
            pre_crack_stress: g("pre_crack_stress"),
            cascade_spread: g("cascade_spread"),
            time_scale: g("time_scale"),
            pitch_coupling: g("pitch_coupling"),
            gravity: g("gravity"),
            drop_height: g("drop_height"),
            surface_hardness: g("surface_hardness"),
            harmonicity: g("harmonicity"),
            tune: g("tune"),
            chord: g("chord"),
            root: g("root"),
            decay_scale: g("decay_scale"),
            shimmer: g("shimmer"),
            brightness: g("brightness"),
            reverse: g("reverse"),
            room_size: g("room_size"),
            reverb_wet: g("reverb_wet"),
            stereo_width: g("stereo_width"),
            max_duration: g("max_duration"),
            temper_uniformity: g("temper_uniformity"),
        }
        .sanitized()
    }

    pub fn sanitized(self) -> Self {
        Self {
            size: self.size.clamp(0.0, 1.0),
            thickness: self.thickness.clamp(0.0, 1.0),
            world: self.world.clamp(0.2, 40.0),
            material: self.material.clamp(0.0, 1.0),
            shard_count: self.shard_count.clamp(12.0, 350.0),
            intensity: self.intensity.clamp(0.05, 1.0),
            striker_hardness: self.striker_hardness.clamp(0.0, 1.0),
            pre_crack_stress: self.pre_crack_stress.clamp(0.0, 1.0),
            cascade_spread: self.cascade_spread.clamp(0.0, 1.0),
            time_scale: self.time_scale.clamp(0.12, 2.5),
            pitch_coupling: self.pitch_coupling.clamp(0.0, 3.0),
            gravity: self.gravity.clamp(0.02, 2.5),
            drop_height: self.drop_height.clamp(0.05, 1.0),
            surface_hardness: self.surface_hardness.clamp(0.0, 1.0),
            harmonicity: self.harmonicity.clamp(0.0, 1.0),
            tune: self.tune.clamp(0.0, 1.0),
            chord: self.chord.clamp(0.0, tuning::LAST_SCALE).round(),
            root: self.root.clamp(0.0, 11.0).round(),
            decay_scale: self.decay_scale.clamp(0.2, 4.0),
            shimmer: self.shimmer.clamp(0.0, 1.0),
            brightness: self.brightness.clamp(0.0, 1.0),
            reverse: if self.reverse >= 0.5 { 1.0 } else { 0.0 },
            room_size: self.room_size.clamp(0.0, 1.0),
            reverb_wet: self.reverb_wet.clamp(0.0, 1.0),
            stereo_width: self.stereo_width.clamp(0.0, 1.0),
            max_duration: self.max_duration.clamp(0.5, 12.0),
            temper_uniformity: self.temper_uniformity.clamp(0.0, 1.0),
        }
    }

    /// Pitch drop multiplier from `pitch_coupling` (0.0..3.0) combined with `time_scale`.
    /// Works both as a direct sub-octave pitch drop at normal speed and amplified varispeed drop in slow-mo.
    pub fn pitch_drop_factor(&self) -> f32 {
        // Direct downward transposition: 0.0 -> 1.0x, 1.0 -> ~0.47x (-1.1 oct), 3.0 -> ~0.10x (-3.3 oct)
        let direct_drop = 2.0f32.powf(-1.1 * self.pitch_coupling);
        // Slow-motion varispeed coupling (only drops pitch when time_scale < 1.0; mild cap above 1.0)
        let varispeed = if self.time_scale < 1.0 {
            self.time_scale.powf(self.pitch_coupling)
        } else {
            self.time_scale.powf(self.pitch_coupling.min(0.5))
        };
        (direct_drop * varispeed).clamp(0.015, 2.0)
    }

    /// Global pitch factor accounting for size, thickness, material, and pitch drop / slow-mo coupling.
    /// In the realistic range (size 0.0..0.55), shard modal pitch stays realistically bright (4-10 kHz)
    /// because window panes and mirrors still shatter into thin bright splinters; above 0.55,
    /// pitch drops dramatically for colossal/cinematic monolith glass.
    pub fn global_pitch_factor(&self) -> f32 {
        let size_scale = if self.size <= 0.55 {
            // 0.0 (wine glass) -> 1.45x, 0.34 (mirror) -> 1.02x, 0.44 (window) -> 0.90x, 0.55 -> 0.78x
            1.45 * (0.54f32).powf(self.size / 0.55)
        } else {
            // 0.55 -> 0.78x smoothly diving to 0.14x at 1.0 (colossal skyscraper glass)
            let u = (self.size - 0.55) / 0.45;
            0.78 * (0.18f32).powf(u.powf(1.25))
        };
        // Thicker plates have slightly lower/weightier resonance (~0.82x..1.20x)
        let thick_scale = 1.15 - 0.30 * self.thickness;
        // Material slight pitch shift: crystal slightly higher, ice/ceramic slightly lower
        let mat_scale = if self.material < 0.33 {
            1.0 + 0.14 * (self.material / 0.33)
        } else if self.material < 0.66 {
            1.14 - 0.28 * ((self.material - 0.33) / 0.33)
        } else {
            0.86 - 0.14 * ((self.material - 0.66) / 0.34)
        };
        let drop = self.pitch_drop_factor();
        (size_scale * thick_scale * mat_scale * drop).clamp(0.012, 2.8) / self.world
    }

    /// Effective time stretch factor: > 1.0 means slower motion.
    pub fn time_stretch(&self) -> f32 {
        1.0 / self.time_scale.max(0.12) * self.world.sqrt()
    }

    /// World scale: frequencies fall in proportion to it (in [`Self::global_pitch_factor`]),
    /// times stretch with its square root (in [`Self::time_stretch`]), and rings last longer
    /// in proportion. A shard's ring already lengthens as the 0.38th power of its falling
    /// pitch, so the decay takes the rest.
    pub fn world_scaled(mut self) -> Self {
        self.decay_scale *= self.world.powf(0.62);
        self
    }

    /// Material-dependent Q multiplier & damping multiplier.
    pub fn material_q_factor(&self) -> f32 {
        // Glass=1.0 (Q~230), Crystal=1.65 (Q~380), Ice=0.52 (Q~120), Ceramic=0.72 (Q~165)
        if self.material < 0.33 {
            let t = self.material / 0.33;
            1.0 + 0.65 * t
        } else if self.material < 0.66 {
            let t = (self.material - 0.33) / 0.33;
            1.65 - 1.13 * t
        } else {
            let t = (self.material - 0.66) / 0.34;
            0.52 + 0.20 * t
        }
    }
}

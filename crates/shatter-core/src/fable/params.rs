//! Fable engine parameters: the [`PARAMS`] table the page builds its controls from, and the
//! indexed view [`Params`] the model reads with the [`id`] constants.
//!
//! The model's parameters come first, in the order of [`id`]; the seed is last.

use crate::param::{Kind, ParamSpec, Random, sanitize};
use core::ops::{Index, IndexMut};

pub mod id {
    pub const MATERIAL: usize = 0;
    pub const SIZE: usize = 1;
    pub const THICKNESS: usize = 2;
    pub const SCALE: usize = 3;
    pub const INTENSITY: usize = 4;
    pub const HARDNESS: usize = 5;
    pub const THUD: usize = 6;
    pub const FALL: usize = 7;
    pub const FLOOR: usize = 8;
    pub const BOUNCE: usize = 9;
    pub const DEBRIS: usize = 10;
    pub const DUST: usize = 11;
    pub const CASCADE: usize = 12;
    pub const CASCADE_TIME: usize = 13;
    pub const GRAVITY: usize = 14;
    pub const SLOWMO: usize = 15;
    pub const PITCH_FOLLOW: usize = 16;
    pub const RING: usize = 17;
    pub const REVERSE: usize = 18;
    pub const BRIGHTNESS: usize = 19;
    pub const PITCH: usize = 20;
    pub const HARMONIC: usize = 21;
    pub const TUNE: usize = 22;
    pub const CHORD: usize = 23;
    pub const ROOT: usize = 24;
    pub const BEND: usize = 25;
    pub const DRIFT: usize = 26;
    pub const SHIMMER: usize = 27;
    pub const WIDTH: usize = 28;
    pub const DISTANCE: usize = 29;
    pub const REVERB: usize = 30;
    pub const ROOM: usize = 31;
    pub const MAX_LEN: usize = 32;
    pub const NORMALIZE: usize = 33;
    pub const LEVEL: usize = 34;
    /// Not read by the model: the seed is passed on its own.
    pub const SEED: usize = 35;
}

/// Parameters the model reads (all but the seed).
pub const N: usize = id::SEED;

pub const MATERIAL_NAMES: &[&str] = &["Window pane", "Tempered", "Laminated", "Bottle", "Wine glass", "Light bulb"];
pub const FLOOR_NAMES: &[&str] = &["Concrete", "Tile", "Wood", "Carpet"];
pub const CHORD_NAMES: &[&str] = &[
    "Octaves",
    "Fifths",
    "Major",
    "Minor",
    "Major 9",
    "Minor 9",
    "Pentatonic",
    "Whole tone",
    "Diminished",
    "Harmonic series",
];
pub const NOTE_NAMES: &[&str] = &["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

const OBJECT: &str = "Object";
const IMPACT: &str = "Impact";
const DEBRIS: &str = "Debris";
const TIME: &str = "Time";
const TONE: &str = "Tone";
const SPACE: &str = "Space";
const OUTPUT: &str = "Output";

#[rustfmt::skip]
pub const PARAMS: &[ParamSpec] = &[
    ParamSpec::new("material", "Material", OBJECT, [0.0, 5.0], 0.0, "", Random::range(0.0, 5.0),
        "Kind of glass. It sets how the object rings before it fails, how it fragments and how much the pieces ring.")
        .kind(Kind::Choice(MATERIAL_NAMES)),
    ParamSpec::new("size", "Size", OBJECT, [0.03, 30.0], 0.6, "m", Random::range(0.06, 3.0),
        "Longest dimension of the object (the height of a bottle or glass). Bigger objects give more and larger shards, lower pitches and longer rings.")
        .log(),
    ParamSpec::new("thickness", "Thickness", OBJECT, [0.4, 60.0], 4.0, "mm", Random::range(1.0, 12.0),
        "Glass thickness. A shard's pitch rises with thickness and falls with the square of its length.")
        .log(),
    ParamSpec::new("scale", "World scale", OBJECT, [0.2, 40.0], 1.0, "×", Random::range(0.25, 8.0).neutral(0.5),
        "Scales every length at once, like filming a miniature or a giant: pitch drops in proportion and gravity-driven timing stretches with the square root.")
        .log(),
    ParamSpec::new("intensity", "Impact intensity", IMPACT, [0.0, 1.0], 0.6, "", Random::range(0.2, 1.0),
        "Impact energy. Low gives a crack and a few big pieces; high gives many small shards, a denser and brighter crash."),
    ParamSpec::new("hardness", "Striker hardness", IMPACT, [0.0, 1.0], 0.7, "", Random::range(0.2, 1.0),
        "Soft (a fist, a ball) to hard (a hammer, a stone). Hard strikers make a sharper, brighter first transient."),
    ParamSpec::new("thud", "Impact weight", IMPACT, [0.0, 1.0], 0.4, "", Random::range(0.1, 1.0),
        "Level of the low thump of the blow itself."),
    ParamSpec::new("fall", "Fall height", DEBRIS, [0.0, 8.0], 1.0, "m", Random::range(0.0, 3.0),
        "Height of the object above the floor when it breaks. Zero means it smashes on the floor."),
    ParamSpec::new("floor", "Floor", DEBRIS, [0.0, 3.0], 0.0, "", Random::range(0.0, 3.0),
        "Surface the pieces land on. It sets the brightness of each contact, how well pieces bounce and how quickly they stop ringing.")
        .kind(Kind::Choice(FLOOR_NAMES)),
    ParamSpec::new("bounce", "Bounciness", DEBRIS, [0.0, 1.0], 0.5, "", Random::range(0.2, 0.9),
        "How lively the pieces are after landing."),
    ParamSpec::new("debris", "Debris level", DEBRIS, [0.0, 1.5], 1.0, "", Random::range(0.5, 1.3),
        "Level of everything that happens on the floor. Zero leaves only the break itself."),
    ParamSpec::new("dust", "Fine debris", DEBRIS, [0.0, 1.0], 0.5, "", Random::range(0.2, 0.9),
        "Amount of tiny chips and splinters: the hiss and sizzle between the distinct pieces."),
    ParamSpec::new("cascade", "Cascade", DEBRIS, [0.0, 1.0], 0.4, "", Random::range(0.0, 0.8),
        "Share of the pieces that hang on at first and drop out afterwards, as glass does from a window frame. Zero means everything falls at once."),
    ParamSpec::new("cascade_time", "Cascade time", DEBRIS, [0.1, 10.0], 1.4, "s", Random::range(0.4, 4.0),
        "How long the hanging pieces keep falling. Together with Cascade this sets how long the crash goes on.")
        .log(),
    ParamSpec::new("gravity", "Gravity", DEBRIS, [0.05, 5.0], 1.0, "g", Random::range(0.15, 2.0).neutral(0.5),
        "Gravity relative to Earth. Low gravity gives long falls and slow, wide bounces.")
        .log(),
    ParamSpec::new("slowmo", "Slow motion", TIME, [0.25, 64.0], 1.0, "×", Random::range(0.5, 8.0).neutral(0.5),
        "Stretches the whole event in time. Values below 1 speed it up.")
        .log(),
    ParamSpec::new("pitch_follow", "Pitch follows speed", TIME, [0.0, 1.0], 1.0, "", Random::range(0.0, 1.0),
        "1 is true slow motion: everything drops in pitch like a slowed recording. 0 keeps every piece at its natural pitch and only spaces the events out."),
    ParamSpec::new("ring", "Ring time", TIME, [0.1, 30.0], 1.0, "×", Random::range(0.5, 6.0).neutral(0.4),
        "Multiplies how long the glass rings. High values freeze the crash into a shimmer.")
        .log(),
    ParamSpec::new("reverse", "Reverse", TIME, [0.0, 1.0], 0.0, "", Random::range(0.0, 1.0).neutral(0.85),
        "Play the finished sound backwards, including its reverb.")
        .kind(Kind::Toggle),
    ParamSpec::new("brightness", "Brightness", TONE, [-1.0, 1.0], 0.0, "", Random::range(-0.6, 0.6),
        "Sharpness of every contact. Negative values are duller and softer, positive values are harder and more brilliant."),
    ParamSpec::new("pitch", "Pitch", TONE, [-36.0, 36.0], 0.0, "st", Random::range(-18.0, 12.0).neutral(0.5),
        "Transposes all the glass without changing the timing."),
    ParamSpec::new("harmonic", "Harmonicity", TONE, [0.0, 1.0], 0.0, "", Random::range(0.2, 1.0).neutral(0.65),
        "Morphs each piece's overtones from the irregular pattern of a glass plate towards a musical harmonic series."),
    ParamSpec::new("tune", "Tuning amount", TONE, [0.0, 1.0], 0.0, "", Random::range(0.3, 1.0).neutral(0.65),
        "Pulls every partial towards the nearest note of the chosen chord."),
    ParamSpec::new("chord", "Chord", TONE, [0.0, 9.0], 5.0, "", Random::range(0.0, 9.0),
        "Notes used by the tuning amount.")
        .kind(Kind::Choice(CHORD_NAMES)),
    ParamSpec::new("root", "Root note", TONE, [0.0, 11.0], 2.0, "", Random::range(0.0, 11.0),
        "Root of the chord.")
        .kind(Kind::Choice(NOTE_NAMES)),
    ParamSpec::new("bend", "Strike bend", TONE, [-1.0, 1.0], 0.0, "oct", Random::range(-0.6, 0.6).neutral(0.75),
        "Each strike starts this far above (or below) its pitch and glides home."),
    ParamSpec::new("drift", "Pitch drift", TONE, [-2.0, 2.0], 0.0, "oct", Random::range(-1.0, 1.0).neutral(0.75),
        "The whole sound glides up or down by this much from start to end."),
    ParamSpec::new("shimmer", "Shimmer", TONE, [0.0, 1.0], 0.15, "", Random::range(0.0, 0.8),
        "Adds closely detuned twin partials that beat against each other."),
    ParamSpec::new("width", "Stereo width", SPACE, [0.0, 1.0], 0.7, "", Random::range(0.4, 1.0),
        "How far the pieces spread between the speakers."),
    ParamSpec::new("distance", "Distance", SPACE, [0.0, 1.0], 0.1, "", Random::range(0.0, 0.6),
        "Moves the listener away: less high end, narrower image, more room."),
    ParamSpec::new("reverb", "Reverb", SPACE, [0.0, 1.0], 0.1, "", Random::range(0.05, 0.5),
        "Amount of room sound."),
    ParamSpec::new("room", "Room decay", SPACE, [0.2, 20.0], 0.7, "s", Random::range(0.4, 5.0),
        "Reverberation time of the room.")
        .log(),
    ParamSpec::new("max_len", "Maximum length", OUTPUT, [1.0, 120.0], 15.0, "s", Random::range(8.0, 120.0).follows("slowmo", 15.0),
        "Upper limit for the rendered sound. Silence at the end is always trimmed.")
        .log(),
    ParamSpec::new("normalize", "Normalize", OUTPUT, [0.0, 1.0], 1.0, "", Random::keep(),
        "Scale the result so its peak sits at the output level.")
        .kind(Kind::Toggle),
    ParamSpec::new("level", "Output level", OUTPUT, [-24.0, 0.0], -1.0, "dB", Random::keep(),
        "Peak level when normalizing, otherwise a gain."),
    ParamSpec::seed(1.0, "Same settings and seed always give the same sound."),
];

/// The model's parameters, read with the [`id`] constants.
#[derive(Clone)]
pub struct Params(pub [f32; N]);

impl Index<usize> for Params {
    type Output = f32;
    fn index(&self, i: usize) -> &f32 {
        &self.0[i]
    }
}

impl IndexMut<usize> for Params {
    fn index_mut(&mut self, i: usize) -> &mut f32 {
        &mut self.0[i]
    }
}

impl Default for Params {
    fn default() -> Self {
        Params::from_values(&[]).0
    }
}

impl Params {
    /// The parameters and the seed from values in [`PARAMS`] order. Missing values take their
    /// defaults, everything is clamped to its range and non-finite values fall back to defaults.
    pub fn from_values(values: &[f32]) -> (Params, u32) {
        let v = sanitize(PARAMS, values);
        let mut p = [0.0; N];
        p.copy_from_slice(&v[..N]);
        (Params(p), v[id::SEED] as u32)
    }
}

pub fn index_of(id: &str) -> Option<usize> {
    PARAMS.iter().position(|p| p.id == id)
}

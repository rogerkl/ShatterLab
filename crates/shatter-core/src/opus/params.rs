//! Opus engine parameters.
//!
//! The parameter list is declared once; the macro generates both the [`Params`] struct and the
//! [`PARAMS`] table the web page builds its controls from, so the two can never disagree.

use crate::param::{Kind, ParamSpec, Random};
use crate::tuning::{self, NOTE_NAMES, SCALE_NAMES};

macro_rules! define_params {
    ($( $id:ident: $label:literal, $group:literal, [$min:expr, $max:expr], $default:expr, $step:expr, $kind:expr, $unit:literal,
        random [$rmin:expr, $rmax:expr] neutral $neutral:expr, $help:literal; )*) => {
        /// Every synthesis parameter, in the units shown in the UI.
        #[derive(Clone, Debug, PartialEq)]
        pub struct Params {
            $( pub $id: f32, )*
        }

        /// Parameter metadata, in the same order as the fields of [`Params`].
        pub const PARAMS: &[ParamSpec] = &[
            $( ParamSpec {
                id: stringify!($id), label: $label, group: $group, min: $min, max: $max,
                default: $default, step: $step, kind: { use Kind::*; $kind }, unit: $unit, help: $help,
                random: Random { min: $rmin, max: $rmax, neutral: $neutral, per: None, keep: false }, bands: &[],
            }, )*
        ];

        impl Default for Params {
            fn default() -> Self {
                Self { $( $id: $default, )* }
            }
        }

        impl Params {
            /// Values in [`PARAMS`] order.
            pub fn to_vec(&self) -> Vec<f32> {
                vec![$( self.$id, )*]
            }

            /// Builds parameters from values in [`PARAMS`] order. Missing values take their
            /// defaults; everything is clamped to its valid range.
            pub fn from_slice(values: &[f32]) -> Self {
                let defaults = Self::default();
                let mut it = values.iter().copied();
                Self { $( $id: it.next().unwrap_or(defaults.$id), )* }.sanitized()
            }

            pub fn get(&self, id: &str) -> Option<f32> {
                match id {
                    $( stringify!($id) => Some(self.$id), )*
                    _ => None,
                }
            }

            /// Sets a parameter by id, clamped. Returns false for an unknown id.
            pub fn set(&mut self, id: &str, value: f32) -> bool {
                match id {
                    $( stringify!($id) => self.$id = value, )*
                    _ => return false,
                }
                *self = self.clone().sanitized();
                true
            }

            /// Clamps every value to its valid range.
            pub fn sanitized(self) -> Self {
                let mut specs = PARAMS.iter();
                Self { $( $id: specs.next().map_or(self.$id, |s| s.clamp(self.$id)), )* }
            }
        }
    };
}

define_params! {
    size: "Size", "Glass", [0.03, 3.0], 0.5, 0.0, Log, "m", random [0.05, 2.5] neutral 0.0,
        "Width of the pane or object that breaks.";
    thickness: "Thickness", "Glass", [0.8, 12.0], 4.0, 0.0, Log, "mm", random [1.0, 10.0] neutral 0.0,
        "Glass thickness. Thicker glass rings higher and longer.";
    scale: "World scale", "Glass", [0.2, 40.0], 1.0, 0.0, Log, "×", random [0.25, 8.0] neutral 0.5,
        "Scales every length at once, like filming a miniature or a giant: pitch drops in proportion, the glass rings longer, and falls and bounces take longer with the square root.";
    debris: "Debris", "Glass", [0.0, 1.0], 0.5, 0.0, Linear, "", random [0.15, 0.9] neutral 0.0,
        "How much of the glass turns into small shards and grit.";
    ring: "Ring", "Glass", [0.2, 6.0], 1.0, 0.0, Log, "×", random [0.5, 3.0] neutral 0.0,
        "Multiplies how long every shard keeps ringing.";
    impact: "Intensity", "Impact", [0.0, 1.0], 0.6, 0.0, Linear, "", random [0.25, 1.0] neutral 0.0,
        "Force of the blow: how finely the glass shatters and how far shards fly.";
    hardness: "Hardness", "Impact", [0.0, 1.0], 0.7, 0.0, Linear, "", random [0.3, 1.0] neutral 0.0,
        "Hardness of whatever hits the glass. Harder hits are brighter.";
    crack: "Pre-crack", "Impact", [0.0, 1.0], 0.0, 0.0, Linear, "", random [0.2, 0.9] neutral 0.75,
        "Stress crackling that builds up before the break.";
    height: "Drop height", "Fall", [0.0, 4.0], 1.0, 0.0, Linear, "m", random [0.0, 2.5] neutral 0.0,
        "Height of the glass above the floor. 0 means it breaks on the floor.";
    floor: "Floor", "Fall", [0.0, 1.0], 0.8, 0.0, Linear, "", random [0.1, 1.0] neutral 0.0,
        "Floor hardness: 0 is carpet or grass, 1 is stone or tile.";
    time_scale: "Slow motion", "Cinematic", [1.0, 20.0], 1.0, 0.0, Log, "×", random [1.5, 8.0] neutral 0.5,
        "Stretches time without changing pitch.";
    pitch: "Pitch", "Cinematic", [-36.0, 24.0], 0.0, 0.1, Linear, "st", random [-18.0, 7.0] neutral 0.4,
        "Shifts every resonance up or down, independently of time.";
    sub: "Sub boom", "Cinematic", [0.0, 1.0], 0.0, 0.0, Linear, "", random [0.2, 0.9] neutral 0.5,
        "A low cinematic boom under the impact.";
    swell: "Reverse swell", "Cinematic", [0.0, 1.0], 0.0, 0.0, Linear, "", random [0.2, 0.9] neutral 0.65,
        "A reversed shimmer that rises into the impact.";
    harmonic: "Harmonicity", "Cinematic", [0.0, 1.0], 0.0, 0.0, Linear, "", random [0.2, 1.0] neutral 0.65,
        "Moves each shard's overtones from the irregular pattern of a glass plate towards a musical harmonic series.";
    tune: "Tuning amount", "Cinematic", [0.0, 1.0], 0.0, 0.0, Linear, "", random [0.3, 1.0] neutral 0.65,
        "Pulls the resonances toward the nearest note of the chord or scale.";
    chord: "Chord or scale", "Cinematic", [0.0, tuning::LAST_SCALE], tuning::MINOR_PENTATONIC, 1.0, Choice(SCALE_NAMES), "", random [0.0, tuning::LAST_SCALE] neutral 0.0,
        "Notes the tuning amount pulls towards: a chord, a scale, or a scale from Java, Japan, Okinawa, the Arab world or India. Slendro, pelog and the maqams lie between the keys of a piano.";
    root: "Root note", "Cinematic", [0.0, 11.0], tuning::A, 1.0, Choice(NOTE_NAMES), "", random [0.0, 11.0] neutral 0.0,
        "Root of the chord or scale.";
    glide: "Glide", "Cinematic", [-24.0, 24.0], 0.0, 0.1, Linear, "st/s", random [-12.0, 12.0] neutral 0.75,
        "Bends every resonance up or down while it rings.";
    room: "Room size", "Space", [0.0, 1.0], 0.35, 0.0, Linear, "", random [0.05, 1.0] neutral 0.0,
        "From a small room to a vast hall.";
    space: "Reverb", "Space", [0.0, 1.0], 0.2, 0.0, Linear, "", random [0.05, 0.7] neutral 0.0,
        "How much reverb is mixed in.";
    width: "Stereo width", "Space", [0.0, 1.0], 0.7, 0.0, Linear, "", random [0.4, 1.0] neutral 0.0,
        "How far the shards spread across the stereo field.";
    seed: "Seed", "Variation", [0.0, 99999.0], 1.0, 1.0, Seed, "", random [1.0, 99999.0] neutral 0.0,
        "Same settings and seed always give the same sound.";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_matches_struct() {
        let p = Params::default();
        let values = p.to_vec();
        assert_eq!(values.len(), PARAMS.len());
        for (spec, v) in PARAMS.iter().zip(&values) {
            assert_eq!(p.get(spec.id), Some(*v), "{}", spec.id);
            assert_eq!(spec.default, *v, "{}", spec.id);
            assert!(spec.min <= spec.default && spec.default <= spec.max, "{}", spec.id);
        }
        assert_eq!(Params::from_slice(&values), p);
    }

    #[test]
    fn tables_are_valid() {
        crate::param::check_tables(PARAMS, crate::opus::presets::PRESETS);
    }

    #[test]
    fn clamps_and_rejects_nan() {
        let mut values = Params::default().to_vec();
        values[0] = 1000.0;
        values[1] = f32::NAN;
        let p = Params::from_slice(&values);
        assert_eq!(p.size, PARAMS[0].max);
        assert_eq!(p.thickness, PARAMS[1].default);
        let mut p = Params::default();
        assert!(p.set("seed", 12.7));
        assert_eq!(p.seed, 13.0);
        assert!(!p.set("nope", 1.0));
    }
}

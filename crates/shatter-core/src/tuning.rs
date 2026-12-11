//! Chords and scales the engines can tune their partials to, shared by all of them.
//!
//! A scale is a set of notes within the octave, in semitones above the root, so it can fall
//! between the keys of a piano: slendro, pelog and the maqams do. The list starts with
//! Fable's original chords, in their original order, so its presets keep their meaning.

/// The notes of a chord or scale.
#[derive(Clone, Copy, Debug)]
pub enum Notes {
    /// Semitones above the root, ascending from 0, repeated in every octave.
    Steps(&'static [f32]),
    /// Whole-number multiples of the root, three octaves below middle C upwards.
    Harmonics,
}

pub struct Scale {
    pub name: &'static str,
    pub notes: Notes,
}

const fn steps(name: &'static str, notes: &'static [f32]) -> Scale {
    Scale { name, notes: Notes::Steps(notes) }
}

/// Seven tones of nine equal steps to the octave: the usual approximation of Central Javanese
/// pelog, which Surjodiningrat's measurements of 27 gamelans support.
const PELOG: [f32; 7] = [0.0, 12.0 / 9.0, 24.0 / 9.0, 48.0 / 9.0, 60.0 / 9.0, 72.0 / 9.0, 84.0 / 9.0];

#[rustfmt::skip]
pub static SCALES: [Scale; 26] = [
    steps("Octaves", &[0.0]),
    steps("Fifths", &[0.0, 7.0]),
    steps("Major", &[0.0, 4.0, 7.0]),
    steps("Minor", &[0.0, 3.0, 7.0]),
    steps("Major 9", &[0.0, 2.0, 4.0, 7.0, 11.0]),
    steps("Minor 9", &[0.0, 2.0, 3.0, 7.0, 10.0]),
    steps("Major pentatonic", &[0.0, 2.0, 4.0, 7.0, 9.0]),
    steps("Whole tone", &[0.0, 2.0, 4.0, 6.0, 8.0, 10.0]),
    steps("Diminished", &[0.0, 3.0, 6.0, 9.0]),
    Scale { name: "Harmonic series", notes: Notes::Harmonics },
    steps("Minor pentatonic", &[0.0, 3.0, 5.0, 7.0, 10.0]),
    steps("Major hexatonic", &[0.0, 2.0, 4.0, 7.0, 9.0, 11.0]),
    steps("Blues", &[0.0, 3.0, 5.0, 6.0, 7.0, 10.0]),
    steps("Hungarian minor", &[0.0, 2.0, 3.0, 6.0, 7.0, 8.0, 11.0]),
    // Average of measured Central Javanese gamelans (Surjodiningrat et al.): 0, 231, 474, 717
    // and 955 cents. Nearly equal steps of about 240 cents.
    steps("Slendro (Java)", &[0.0, 2.31, 4.74, 7.17, 9.55]),
    steps("Pelog (Java)", &PELOG),
    steps("Hirajōshi (Japan)", &[0.0, 2.0, 3.0, 7.0, 8.0]),
    steps("In (Japan)", &[0.0, 1.0, 5.0, 7.0, 8.0]),
    steps("Yo (Japan)", &[0.0, 2.0, 5.0, 7.0, 9.0]),
    steps("Iwato (Japan)", &[0.0, 1.0, 5.0, 6.0, 10.0]),
    steps("Ryūkyū (Okinawa)", &[0.0, 4.0, 5.0, 7.0, 11.0]),
    // Maqams with their neutral (three-quarter-tone) steps.
    steps("Rast (Arabic)", &[0.0, 2.0, 3.5, 5.0, 7.0, 9.0, 10.5]),
    steps("Bayati (Arabic)", &[0.0, 1.5, 3.0, 5.0, 7.0, 8.0, 10.0]),
    steps("Hijaz (Arabic)", &[0.0, 1.0, 4.0, 5.0, 7.0, 8.0, 10.0]),
    steps("Bhairav (India)", &[0.0, 1.0, 4.0, 5.0, 7.0, 8.0, 11.0]),
    steps("Todi (India)", &[0.0, 1.0, 3.0, 6.0, 7.0, 8.0, 11.0]),
];

/// The names of [`SCALES`], in order, for a choice parameter.
pub const SCALE_NAMES: &[&str] = &[
    "Octaves",
    "Fifths",
    "Major",
    "Minor",
    "Major 9",
    "Minor 9",
    "Major pentatonic",
    "Whole tone",
    "Diminished",
    "Harmonic series",
    "Minor pentatonic",
    "Major hexatonic",
    "Blues",
    "Hungarian minor",
    "Slendro (Java)",
    "Pelog (Java)",
    "Hirajōshi (Japan)",
    "In (Japan)",
    "Yo (Japan)",
    "Iwato (Japan)",
    "Ryūkyū (Okinawa)",
    "Rast (Arabic)",
    "Bayati (Arabic)",
    "Hijaz (Arabic)",
    "Bhairav (India)",
    "Todi (India)",
];

/// Highest scale index, for the parameter range.
pub const LAST_SCALE: f32 = (SCALE_NAMES.len() - 1) as f32;

pub const MINOR_9: f32 = 5.0;
pub const MINOR_PENTATONIC: f32 = 10.0;
pub const MAJOR_HEXATONIC: f32 = 11.0;

pub const NOTE_NAMES: &[&str] = &["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

pub const D: f32 = 2.0;
pub const A: f32 = 9.0;

/// Pulls `f` towards the nearest note of scale `scale` on root `root` (semitones above C) by
/// `amount`: 0 leaves it, 1 puts it on the note.
pub fn tune(f: f32, amount: f32, scale: usize, root: f32) -> f32 {
    let target = match SCALES[scale.min(SCALES.len() - 1)].notes {
        Notes::Harmonics => {
            let f0 = 32.703 * 2f32.powf(root / 12.0);
            (f / f0).round().max(1.0) * f0
        }
        Notes::Steps(notes) => {
            let fr = 16.3516 * 2f32.powf(root / 12.0);
            let st = 12.0 * (f / fr).log2();
            let oct = (st / 12.0).floor();
            let within = st - 12.0 * oct;
            // The root an octave up is a candidate too.
            let mut best = 12.0;
            let mut dist = 12.0 - within;
            for &d in notes {
                let dd = (d - within).abs();
                if dd < dist {
                    dist = dd;
                    best = d;
                }
            }
            fr * 2f32.powf((oct * 12.0 + best) / 12.0)
        }
    };
    f * (target / f).powf(amount)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_the_scales() {
        assert_eq!(SCALE_NAMES.len(), SCALES.len());
        for (name, scale) in SCALE_NAMES.iter().zip(&SCALES) {
            assert_eq!(*name, scale.name);
            if let Notes::Steps(notes) = scale.notes {
                assert_eq!(notes[0], 0.0, "{name}");
                assert!(notes.windows(2).all(|w| w[0] < w[1]) && notes.last() < Some(&12.0), "{name}");
            }
        }
        assert_eq!(SCALE_NAMES[MINOR_9 as usize], "Minor 9");
        assert_eq!(SCALE_NAMES[MINOR_PENTATONIC as usize], "Minor pentatonic");
        assert_eq!(SCALE_NAMES[MAJOR_HEXATONIC as usize], "Major hexatonic");
        assert_eq!(NOTE_NAMES[D as usize], "D");
        assert_eq!(NOTE_NAMES[A as usize], "A");
    }

    #[test]
    fn snaps_to_the_scale() {
        let a_minor = MINOR_PENTATONIC as usize;
        let cents = |f: f32, g: f32| 1200.0 * (f / g).log2();
        assert!(cents(tune(440.0, 1.0, a_minor, A), 440.0).abs() < 0.01);
        assert!(cents(tune(450.0, 1.0, a_minor, A), 440.0).abs() < 0.01);
        // C is in A minor pentatonic; C# is not, and goes to C or D.
        let c = 440.0 * 2f32.powf(3.0 / 12.0);
        assert!(cents(tune(c * 1.01, 1.0, a_minor, A), c).abs() < 0.01);
        assert!(cents(tune(450.0, 0.0, a_minor, A), 450.0).abs() < 0.001);
        // Halfway there in pitch at an amount of one half.
        assert!(cents(tune(450.0, 0.5, a_minor, A), 440.0 * (450.0f32 / 440.0).sqrt()).abs() < 0.01);
        // Slendro's second step lies 231 cents above the root, between two piano keys.
        let slendro = SCALE_NAMES.iter().position(|n| n.starts_with("Slendro")).unwrap();
        let d4 = 293.66;
        let step = d4 * 2f32.powf(2.31 / 12.0);
        assert!(cents(tune(step * 1.02, 1.0, slendro, D), step).abs() < 0.05);
        // The harmonic series of C1.
        let harmonics = SCALE_NAMES.iter().position(|n| *n == "Harmonic series").unwrap();
        assert!((tune(32.703 * 7.2, 1.0, harmonics, 0.0) - 32.703 * 7.0).abs() < 0.01);
    }
}

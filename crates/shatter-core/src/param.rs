//! Parameter and preset descriptions shared by all engines.
//!
//! Each engine lists its parameters as [`ParamSpec`]s and its presets as [`Preset`]s. The web
//! page builds its controls, presets and randomize buttons from these alone, so it needs no
//! engine-specific code.

/// What kind of value a parameter holds, and so which control the page shows for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Continuous, on a linear slider.
    Linear,
    /// Continuous, on a logarithmic slider (sizes, multipliers).
    Log,
    /// A whole number on a logarithmic slider (shard counts).
    Count,
    /// Off (0) or on (1).
    Toggle,
    /// One of a few named options, stored as the index.
    Choice(&'static [&'static str]),
    /// The random seed: a whole number with its own controls.
    Seed,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Linear => "linear",
            Kind::Log => "log",
            Kind::Count => "count",
            Kind::Toggle => "toggle",
            Kind::Choice(_) => "choice",
            Kind::Seed => "seed",
        }
    }

    /// Whether values are whole numbers.
    pub fn is_discrete(self) -> bool {
        !matches!(self, Kind::Linear | Kind::Log)
    }

    pub fn is_log(self) -> bool {
        matches!(self, Kind::Log | Kind::Count)
    }
}

/// How the randomize buttons pick a value.
#[derive(Clone, Copy, Debug)]
pub struct Random {
    /// Range to draw from, uniform in slider travel (so geometric for log parameters).
    /// Narrower than the full range, so random sounds are usually useful rather than extreme.
    pub min: f32,
    pub max: f32,
    /// Chance of staying at the default. Effects that are off by default use this, so a
    /// random sound doesn't switch every effect on at once.
    pub neutral: f32,
    /// Ties this parameter to another one: the value becomes `k × other^power`, give or take
    /// 25%, kept within `min..max`. Used for a length that has to fit the speed.
    pub per: Option<(&'static str, f32, f32)>,
    /// Randomize leaves this parameter alone, as if it were locked (output settings).
    pub keep: bool,
}

impl Random {
    pub const fn range(min: f32, max: f32) -> Self {
        Self { min, max, neutral: 0.0, per: None, keep: false }
    }

    /// Never randomized.
    pub const fn keep() -> Self {
        Self { min: 0.0, max: 1.0, neutral: 0.0, per: None, keep: true }
    }

    pub const fn neutral(self, chance: f32) -> Self {
        Self { neutral: chance, ..self }
    }

    /// `k / other`: for a duration that has to fit a speed.
    pub const fn per(self, param: &'static str, k: f32) -> Self {
        Self { per: Some((param, k, -1.0)), ..self }
    }

    /// `k × other`: for a duration that has to fit a time stretch.
    pub const fn follows(self, param: &'static str, k: f32) -> Self {
        Self { per: Some((param, k, 1.0)), ..self }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ParamSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    /// Display step; 0 means continuous.
    pub step: f32,
    pub kind: Kind,
    /// Unit the page formats the value with ("" shows a 0..1 value as a percentage).
    pub unit: &'static str,
    pub help: &'static str,
    pub random: Random,
    /// Names for ranges of the value, shown next to it: `(upper bound, name)`, ascending.
    pub bands: &'static [(f32, &'static str)],
}

impl ParamSpec {
    /// A continuous parameter. The other kinds are set with the builder methods.
    #[allow(clippy::too_many_arguments)]
    pub const fn new(
        id: &'static str,
        label: &'static str,
        group: &'static str,
        [min, max]: [f32; 2],
        default: f32,
        unit: &'static str,
        random: Random,
        help: &'static str,
    ) -> Self {
        Self { id, label, group, min, max, default, step: 0.0, kind: Kind::Linear, unit, help, random, bands: &[] }
    }

    pub const fn kind(self, kind: Kind) -> Self {
        Self { kind, ..self }
    }

    pub const fn log(self) -> Self {
        self.kind(Kind::Log)
    }

    pub const fn step(self, step: f32) -> Self {
        Self { step, ..self }
    }

    pub const fn bands(self, bands: &'static [(f32, &'static str)]) -> Self {
        Self { bands, ..self }
    }

    /// The seed parameter every engine has.
    pub const fn seed(default: f32, help: &'static str) -> Self {
        Self::new("seed", "Seed", "Variation", [0.0, 99_999.0], default, "", Random::range(1.0, 99_999.0), help)
            .kind(Kind::Seed)
            .step(1.0)
    }

    /// Clamps to the valid range and rounds whole-number kinds; non-finite values fall back
    /// to the default.
    pub fn clamp(&self, value: f32) -> f32 {
        if !value.is_finite() {
            return self.default;
        }
        let v = value.clamp(self.min, self.max);
        if self.kind.is_discrete() { v.round() } else { v }
    }
}

/// Values in table order, sanitized: missing or non-finite values take their defaults and
/// everything is clamped to its range.
pub fn sanitize(specs: &[ParamSpec], values: &[f32]) -> Vec<f32> {
    specs.iter().enumerate().map(|(i, s)| s.clamp(values.get(i).copied().unwrap_or(s.default))).collect()
}

pub fn defaults(specs: &[ParamSpec]) -> Vec<f32> {
    specs.iter().map(|s| s.default).collect()
}

pub struct Preset {
    pub name: &'static str,
    pub description: &'static str,
    /// Values that differ from the defaults. A preset that sets the seed picks one exact
    /// sound; one that doesn't keeps the current seed.
    pub values: &'static [(&'static str, f32)],
}

impl Preset {
    /// The defaults, overridden by this preset's values, in table order.
    pub fn resolve(&self, specs: &[ParamSpec]) -> Vec<f32> {
        let mut values = defaults(specs);
        for &(id, value) in self.values {
            let i = specs.iter().position(|s| s.id == id).unwrap_or_else(|| panic!("preset {} sets unknown parameter {id}", self.name));
            values[i] = specs[i].clamp(value);
        }
        values
    }
}

/// Checks an engine's tables: used by every engine's tests.
#[cfg(test)]
pub fn check_tables(specs: &[ParamSpec], presets: &[Preset]) {
    use std::collections::HashSet;
    let mut ids = HashSet::new();
    for s in specs {
        assert!(ids.insert(s.id), "duplicate id {}", s.id);
        assert!(s.min < s.max && s.min <= s.default && s.default <= s.max, "{}", s.id);
        assert_eq!(s.clamp(s.default), s.default, "{}: default not on a whole number", s.id);
        let r = s.random;
        assert!(r.keep || (s.min <= r.min && r.min < r.max && r.max <= s.max), "{}: random range", s.id);
        assert!((0.0..1.0).contains(&r.neutral), "{}", s.id);
        if s.kind.is_log() {
            assert!(s.min > 0.0, "{}: log scale from 0", s.id);
        }
        if let Kind::Choice(options) = s.kind {
            assert_eq!((s.min, s.max), (0.0, options.len() as f32 - 1.0), "{}", s.id);
        }
        if let Some((other, k, power)) = r.per {
            assert!(power.abs() == 1.0 && k > 0.0 && specs.iter().position(|o| o.id == other) < specs.iter().position(|o| o.id == s.id), "{}", s.id);
        }
        assert!(s.bands.windows(2).all(|w| w[0].0 < w[1].0), "{}: bands", s.id);
    }
    assert_eq!(specs.iter().filter(|s| s.kind == Kind::Seed).count(), 1, "exactly one seed");
    for p in presets {
        for &(id, v) in p.values {
            let s = specs.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("preset {} sets unknown {id}", p.name));
            assert_eq!(s.clamp(v), v, "preset {} sets {id} out of range", p.name);
        }
    }
}

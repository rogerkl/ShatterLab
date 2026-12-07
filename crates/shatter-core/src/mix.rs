//! Several renders mixed into one, each starting at its own time: a multi-impact sound.

use crate::{Render, Stats};

/// Adds renders together, each at its own offset. They must share one sample rate.
#[derive(Default)]
pub struct Mix {
    left: Vec<f32>,
    right: Vec<f32>,
    sample_rate: f32,
    /// The loudest render's own peak; the mix is turned down to it.
    peak: f32,
    /// Summed over the renders; `None` until the first is added.
    stats: Option<Stats>,
}

impl Mix {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `render`, starting `offset` seconds after the start of the mix.
    pub fn add(&mut self, render: &Render, offset: f32) {
        if self.stats.is_none() {
            self.sample_rate = render.sample_rate;
        }
        assert_eq!(render.sample_rate, self.sample_rate, "the renders in a mix share one sample rate");
        let start = (offset.max(0.0) * self.sample_rate).round() as usize;
        let end = start + render.left.len();
        if self.left.len() < end {
            self.left.resize(end, 0.0);
            self.right.resize(end, 0.0);
        }
        for (out, x) in self.left[start..end].iter_mut().zip(&render.left) {
            *out += x;
        }
        for (out, x) in self.right[start..end].iter_mut().zip(&render.right) {
            *out += x;
        }
        self.peak = self.peak.max(peak(&render.left, &render.right));

        let sum = |a: Option<u32>, b: Option<u32>| a.zip(b).map(|(a, b)| a + b);
        let s = render.stats;
        self.stats = Some(match self.stats {
            None => s,
            Some(t) => Stats {
                duration: 0.0, // Set by finish.
                fragments: sum(t.fragments, s.fragments),
                resonant: sum(t.resonant, s.resonant),
                events: sum(t.events, s.events),
            },
        });
    }

    /// The mix, turned down so that its peak is no louder than the loudest render on its own.
    /// Counts are summed, and a count is missing if any render lacks it.
    pub fn finish(mut self) -> Render {
        let mixed = peak(&self.left, &self.right);
        if mixed > self.peak && mixed > 0.0 {
            let gain = self.peak / mixed;
            for x in self.left.iter_mut().chain(self.right.iter_mut()) {
                *x *= gain;
            }
        }
        let mut stats = self.stats.unwrap_or_default();
        stats.duration = if self.sample_rate > 0.0 { self.left.len() as f32 / self.sample_rate } else { 0.0 };
        Render { left: self.left, right: self.right, sample_rate: self.sample_rate, stats }
    }
}

fn peak(left: &[f32], right: &[f32]) -> f32 {
    left.iter().chain(right).fold(0.0, |m, x| m.max(x.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ENGINES;

    fn render(left: Vec<f32>, events: Option<u32>) -> Render {
        let right = left.iter().map(|x| -x).collect();
        let stats = Stats { duration: 0.0, fragments: Some(10), resonant: None, events };
        Render { left, right, sample_rate: 10.0, stats }
    }

    #[test]
    fn adds_at_offsets_and_turns_down_to_the_loudest() {
        let mut mix = Mix::new();
        mix.add(&render(vec![0.5, 0.5, 0.5], Some(3)), 0.0);
        mix.add(&render(vec![0.4, 0.4], Some(4)), 0.2); // starts at sample 2
        let out = mix.finish();
        assert_eq!(out.left.len(), 4);
        assert_eq!(out.stats.duration, 0.4);
        // 0.5 + 0.4 = 0.9 at sample 2, turned down to 0.5.
        let gain = 0.5 / 0.9;
        let expected = [0.5 * gain, 0.5 * gain, 0.9 * gain, 0.4 * gain];
        for (got, want) in out.left.iter().zip(expected) {
            assert!((got - want).abs() < 1e-6, "{:?}", out.left);
        }
        assert_eq!(out.right[2], -out.left[2]);
        assert_eq!((out.stats.fragments, out.stats.resonant, out.stats.events), (Some(20), None, Some(7)));
    }

    #[test]
    fn one_render_comes_out_unchanged() {
        let e = &ENGINES[0];
        let one = e.render(&e.defaults(), 48_000.0);
        let mut mix = Mix::new();
        mix.add(&e.render(&e.defaults(), 48_000.0), 0.0);
        let out = mix.finish();
        assert_eq!(out.left, one.left);
        assert_eq!(out.right, one.right);
        assert_eq!(out.stats, one.stats);
    }

    #[test]
    fn mixes_engine_renders() {
        for e in ENGINES {
            let mut values = e.defaults();
            let seed = e.params.iter().position(|p| p.id == "seed").unwrap();
            let mut mix = Mix::new();
            let mut longest = 0.0f32;
            for (i, offset) in [0.0, 0.35, 0.1].into_iter().enumerate() {
                values[seed] = 100.0 + i as f32;
                let r = e.render(&values, 48_000.0);
                longest = longest.max(offset + r.stats.duration);
                mix.add(&r, offset);
            }
            let out = mix.finish();
            assert!((out.stats.duration - longest).abs() < 0.001, "{}", e.id);
            assert!(out.left.iter().chain(&out.right).all(|x| x.is_finite() && x.abs() <= 1.0), "{}", e.id);
        }
    }
}

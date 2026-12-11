//! Glass-break synthesis.
//!
//! The engine works in three steps:
//!
//! 1. **Fragments.** The glass breaks into shards with power-law sizes. Each shard gets up to
//!    eight resonant modes. A plate's lowest mode goes as thickness / size², so the smallest
//!    shards ring above hearing and are heard only as clicks; the tinkle comes from mid-size
//!    pieces and the body from the largest ones.
//! 2. **Events.** Every shard is struck when the glass breaks, may hit other shards in the air,
//!    then falls, lands and bounces in a geometric series of ever smaller hops. Hard landings
//!    can break pieces again. Bounces re-strike the *same* modes, as in real recordings.
//! 3. **Rendering.** Each event adds a filtered noise click and, for shards that ring, a bank
//!    of exponentially decaying sinusoids. The impact burst and the optional layers (pre-crack,
//!    reverse swell, sub boom) are mixed in, then reverb, then the result is normalised.
//!
//! Time (slow motion), pitch and ring time are independent, which is what makes the
//! cinematic settings possible without time-stretching artefacts.

// Per-lane DSP walks several parallel arrays by index on purpose.
#![allow(clippy::needless_range_loop)]

use super::dsp::{self, contact, one_pole_coef};
use super::params::Params;
use super::rng::Rng;
use crate::tuning;
use std::f32::consts::{PI, TAU};

/// Resonant modes per shard.
pub const LANES: usize = 8;
/// Longest sound the engine produces, in seconds.
pub const MAX_SECONDS: f32 = 60.0;

const GRAVITY: f32 = 9.81;
const MAX_FRAGMENTS: usize = 6000;
const MAX_SPLIT_FRAGMENTS: usize = 2000;
const MAX_AIR_COLLISIONS: usize = 3000;
/// Longest ring of any single mode, in seconds.
const MAX_T60: f32 = 24.0;
/// Quietest modal amplitude worth rendering.
const AMP_FLOOR: f32 = 3e-5;
/// Upper bound on resonator work (lanes × samples) per render, to keep renders interactive.
/// When exceeded, the quietest tails are cut first.
const MODAL_BUDGET: f64 = 160e6;
/// Lowest bending mode of a glass plate: f ≈ PLATE_K · thickness(mm) / size(m)².
const PLATE_K: f32 = 3.37;
/// Mode ratios of a free square plate: the starting point for small shards.
const PLATE_RATIOS: [f32; LANES] = [1.0, 1.46, 1.80, 2.58, 3.33, 4.53, 5.20, 6.15];
/// ln(1000): a T60 is the time to fall by this factor in amplitude.
const LN_1000: f32 = 6.907_755;
const OUTPUT_PEAK: f32 = 0.89;

// Independent random streams.
const S_SIZE: u64 = 1;
const S_MODES: u64 = 2;
const S_MOTION: u64 = 3;
const S_AIR: u64 = 4;
const S_STRIKE: u64 = 5;
const S_CRACK: u64 = 6;
const S_SPLIT: u64 = 7;
const S_SWELL: u64 = 8;
const S_NOISE: u64 = 9;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Length of the sound, in seconds.
    pub duration: f32,
    /// When the glass breaks, in seconds from the start (after any pre-crack or swell).
    pub impact_time: f32,
    /// Shards, including pieces that broke again on landing.
    pub fragments: u32,
    /// Shards with at least one audible resonance.
    pub resonant: u32,
    /// Breaks, collisions, landings and bounces.
    pub events: u32,
    /// Peak level before normalisation, in dB.
    pub peak_db: f32,
}

pub struct Render {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub sample_rate: f32,
    pub stats: Stats,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    Main,
    Crack,
}

#[derive(Clone)]
struct Fragment {
    size: f32,
    /// Stereo position, -1..1.
    x: f32,
    gl: f32,
    gr: f32,
    /// Relative loudness from size and thickness.
    loud: f32,
    /// Layer gain, set once every shard exists.
    gain: f32,
    /// Rendered mode frequencies (after pitch and tuning); 0 = silent lane.
    freq: [f32; LANES],
    /// Physical mode frequencies, which set brightness and decay.
    phys: [f32; LANES],
    t60: [f32; LANES],
    weight: [f32; LANES],
    resonant: bool,
    click_hp: f32,
    layer: Layer,
}

#[derive(Clone, Copy)]
struct Event {
    /// Physical seconds after the break (negative for pre-crack).
    t: f32,
    frag: u32,
    /// Distinguishes the events of one shard, for their random streams.
    salt: u32,
    amp: f32,
    /// Contact cutoff: how bright the hit is.
    fc: f32,
    /// Ring-time multiplier (resting on a soft floor damps the glass).
    damp: f32,
}

struct Floor {
    fc: f32,
    restitution: f32,
    damp: f32,
}

#[derive(Clone, Copy)]
struct Out {
    start: usize,
    gl: f32,
    gr: f32,
}

struct ModalSettings {
    sr: f32,
    threshold: f32,
    /// Semitones per second.
    glide: f32,
    nyquist: f32,
}

struct Burst {
    amp: f32,
    /// Attack, in samples.
    attack: f32,
    /// Decay time constant, in samples.
    tau: f32,
    lowpass: f32,
    highpass: f32,
}

struct ModalJob {
    start: usize,
    frag: u32,
    amps: [f32; LANES],
    t60: [f32; LANES],
}

struct Engine {
    p: Params,
    sr: f32,
    seed: u64,
    /// Frequency ratio from the pitch parameter.
    pitch: f32,
    nyquist: f32,
}

impl Engine {
    fn pan(&self, x: f32) -> (f32, f32) {
        let theta = (x.clamp(-1.0, 1.0) + 1.0) * PI / 4.0;
        (theta.cos(), theta.sin())
    }

    fn rendered_freq(&self, phys: f32) -> f32 {
        let f = phys * self.pitch;
        if self.p.tune > 0.0 { tuning::tune(f, self.p.tune, self.p.chord as usize, self.p.root) } else { f }
    }

    /// A shard of the given size (m) at stereo position `x`, with its modes.
    fn fragment(&self, size: f32, x: f32, rng: &mut Rng) -> Fragment {
        let h = self.p.thickness;
        let f1 = PLATE_K * h / (size * size);
        // Large pieces have many closely spaced modes: spread them up to a few kHz.
        let span = (6000.0 / f1).clamp(6.2, 60.0);
        let spread_mix = ((span - 6.2) / 8.0).clamp(0.0, 1.0);
        // Below the coincidence frequency a plate radiates poorly, so the low modes of big
        // pieces are heard much less than they vibrate. Thick glass gets there lower.
        let coincidence = 12_700.0 / h;
        let (gl, gr) = self.pan(x);
        let mut fr = Fragment {
            size,
            x,
            gl,
            gr,
            loud: (size / 0.05).powf(0.6) * (h / 4.0).sqrt(),
            gain: 1.0,
            freq: [0.0; LANES],
            phys: [0.0; LANES],
            t60: [0.0; LANES],
            weight: [0.0; LANES],
            resonant: false,
            click_hp: (1500.0 * (0.05 / size).sqrt() * self.pitch).clamp(80.0, 0.8 * self.nyquist),
            layer: Layer::Main,
        };
        let mut ratios = [0.0; LANES];
        let mut draws = [(0.0, 0.0); LANES];
        for lane in 0..LANES {
            let (u_ratio, u_weight, u_decay) = (rng.f32(), rng.f32(), rng.f32());
            ratios[lane] = if lane == 0 {
                1.0
            } else {
                let plate = PLATE_RATIOS[lane] * (0.9 + 0.2 * u_ratio);
                let spread = 1.3 * (span / 1.3).powf(u_ratio);
                plate.powf(1.0 - spread_mix) * spread.powf(spread_mix)
            };
            draws[lane] = (u_weight, u_decay);
        }
        if self.p.harmonic > 0.0 {
            harmonize(&mut ratios, self.p.harmonic);
        }
        for (lane, (&ratio, &(u_weight, u_decay))) in ratios.iter().zip(&draws).enumerate() {
            let phys = f1 * ratio;
            let freq = self.rendered_freq(phys);
            fr.phys[lane] = phys;
            // Glass has a near-constant loss factor, so ring time falls with frequency.
            fr.t60[lane] = (1400.0 / phys).min(4.0) * (0.7 + 0.6 * u_decay);
            if (20.0..self.nyquist).contains(&freq) {
                fr.freq[lane] = freq;
                let radiation = (phys / coincidence).min(1.0).sqrt();
                fr.weight[lane] = radiation * (0.35 + 0.65 * u_weight) / (1.0 + 0.25 * lane as f32);
            }
        }
        fr.resonant = fr.weight.iter().any(|&w| w > 0.0);
        fr
    }

    /// Adds the landing and bounces of a shard released at `t0` from height `y0` with
    /// upward speed `vy0`. Returns the landing time and impact speed.
    #[allow(clippy::too_many_arguments)]
    fn drop_and_bounce(
        &self,
        events: &mut Vec<Event>,
        frag: u32,
        loud: f32,
        size: f32,
        t0: f32,
        y0: f32,
        vy0: f32,
        floor: &Floor,
        r: &mut Rng,
    ) -> (f32, f32) {
        // A shard that starts on the floor still hops a little.
        let (y0, vy0) = if y0 <= 0.0 && vy0 < 0.15 { (0.0, 0.15 + vy0.abs()) } else { (y0.max(0.0), vy0) };
        let v_impact = (vy0 * vy0 + 2.0 * GRAVITY * y0).sqrt();
        let t_land = t0 + (vy0 + v_impact) / GRAVITY;
        // Lighter shards have shorter contacts, so they sound brighter.
        let fc = (floor.fc * (size / 0.05).powf(-0.25)).clamp(600.0, 20_000.0);
        let (mut v, mut t) = (v_impact, t_land);
        for n in 0..14u32 {
            let (u_amp, u_fc, u_e) = (r.f32(), r.f32(), r.f32());
            events.push(Event {
                t,
                frag,
                salt: 1 + n,
                amp: loud * (v / 4.4).powf(0.9) * (0.6 + 0.4 * u_amp),
                fc: fc * (0.75 + 0.5 * u_fc),
                damp: floor.damp,
            });
            v *= (floor.restitution * (0.6 + 0.65 * u_e)).min(0.75);
            if v < 0.1 {
                break;
            }
            t += 2.0 * v / GRAVITY;
        }
        (t_land, v_impact)
    }

    /// Resonators and events for the stress crackle before the break.
    /// Returns its length in physical seconds (0 when off).
    fn crack_layer(&self, frags: &mut Vec<Fragment>, events: &mut Vec<Event>) -> f32 {
        let p = &self.p;
        if p.crack <= 0.0 {
            return 0.0;
        }
        const SOURCES: usize = 6;
        let duration = 0.25 + 2.0 * p.crack;
        let first = frags.len();
        for s in 0..SOURCES {
            let mut r = Rng::stream(self.seed, S_CRACK, s as u64);
            let x = r.bipolar() * 0.5 * p.width;
            let (gl, gr) = self.pan(x);
            let mut fr = Fragment {
                size: 0.01,
                x,
                gl,
                gr,
                loud: 1.0,
                gain: 1.0,
                freq: [0.0; LANES],
                phys: [0.0; LANES],
                t60: [0.0; LANES],
                weight: [0.0; LANES],
                resonant: false,
                click_hp: (2000.0 * self.pitch).clamp(80.0, 0.8 * self.nyquist),
                layer: Layer::Crack,
            };
            for lane in 0..3 {
                let phys = 1200.0 * 7.5f32.powf(r.f32());
                let freq = self.rendered_freq(phys);
                fr.phys[lane] = phys;
                fr.t60[lane] = r.range(0.15, 0.8);
                if (20.0..self.nyquist).contains(&freq) {
                    fr.freq[lane] = freq;
                    fr.weight[lane] = r.range(0.4, 1.0);
                }
            }
            fr.resonant = fr.weight.iter().any(|&w| w > 0.0);
            frags.push(fr);
        }
        let count = 6 + (70.0 * p.crack) as usize;
        for j in 0..count {
            let mut r = Rng::stream(self.seed, S_CRACK, 1000 + j as u64);
            let u = r.f32();
            // Cubing clusters the cracks toward the moment of the break.
            let before = duration * u * u * u;
            let closeness = 1.0 - before / duration;
            let source = first + ((r.f32() * SOURCES as f32) as usize).min(SOURCES - 1);
            events.push(Event {
                t: -before,
                frag: source as u32,
                salt: j as u32,
                amp: (0.05 + 0.4 * closeness.powi(3)) * r.range(0.4, 1.0),
                fc: r.range(9000.0, 18_000.0),
                damp: 1.0,
            });
        }
        duration
    }
}

/// Renders a glass break.
pub fn render(params: &Params, sample_rate: f32) -> Render {
    let p = params.clone().sanitized();
    let sr = sample_rate.clamp(8_000.0, 192_000.0);
    // World scale: the same break, every length times `world`. Frequencies fall in proportion,
    // rings and contacts last longer in proportion, and anything gravity times (falls and
    // bounces) takes longer with the square root.
    let world = p.scale;
    let e = Engine { seed: p.seed as u64, pitch: 2f32.powf(p.pitch / 12.0) / world, nyquist: 0.45 * sr, sr, p };
    let p = &e.p;
    let k = p.time_scale;
    let world_time = world.sqrt();

    // --- Fragments -------------------------------------------------------------------------
    let mut frags: Vec<Fragment> = fragment_sizes(p, e.seed)
        .into_iter()
        .enumerate()
        .map(|(i, size)| {
            let mut r = Rng::stream(e.seed, S_MODES, i as u64);
            let x = r.bipolar() * p.width;
            e.fragment(size, x, &mut r)
        })
        .collect();
    let n_main = frags.len();

    // --- Events ----------------------------------------------------------------------------
    let mut events = Vec::with_capacity(n_main * 8);
    let t_burst = 0.004 + 0.035 * p.size.powf(0.7);
    let fc_strike = 3500.0 + 16_500.0 * p.hardness.powf(0.8);
    let floor = Floor {
        fc: 1200.0 * (16_000.0f32 / 1200.0).powf(p.floor),
        restitution: 0.1 + 0.45 * p.floor,
        damp: 0.2 + 0.8 * p.floor,
    };
    let drop_extent = p.size.min(2.0) * 0.9 * (p.height / 0.3).min(1.0);
    let mut splits = Vec::new();
    for i in 0..n_main {
        let mut r = Rng::stream(e.seed, S_MOTION, i as u64);
        let (u_release, u_vy, u_y, u_amp, u_split, u_ledge) = (r.f32(), r.f32(), r.f32(), r.f32(), r.f32(), r.f32());
        let (size, loud) = (frags[i].size, frags[i].loud);
        // The two largest pieces take the blow itself.
        let (t_release, strike) = if i < 2 { (0.0, 1.0) } else { (t_burst * u_release.powf(1.5), 0.4 + 0.6 * u_amp) };
        events.push(Event {
            t: t_release,
            frag: i as u32,
            salt: 0,
            amp: loud * (0.3 + 0.7 * p.impact) * strike,
            fc: fc_strike,
            damp: 1.0,
        });
        let vy0 = p.impact * (2.4 * u_vy - 0.6);
        // A quarter of the shards land early on the sill, the frame or each other, so the
        // sound never stops while the rest are still falling.
        let y0 = if u_ledge < 0.25 { p.height * u_ledge / 0.25 } else { p.height + u_y * drop_extent };
        let (t_land, v_impact) = e.drop_and_bounce(&mut events, i as u32, loud, size, t_release, y0, vy0, &floor, &mut r);
        let chance = ((v_impact - 3.0) / 5.0).clamp(0.0, 1.0) * p.floor * 0.6;
        if size > 0.012 && u_split < chance {
            splits.push((i, t_land, v_impact));
        }
    }

    // Hard landings break pieces again.
    for (j, &(parent, t_land, v_impact)) in splits.iter().enumerate() {
        let mut r = Rng::stream(e.seed, S_SPLIT, j as u64);
        let pieces = 2 + (r.f32() * 5.0) as usize;
        let (parent_size, parent_x) = (frags[parent].size, frags[parent].x);
        for _ in 0..pieces {
            if frags.len() >= n_main + MAX_SPLIT_FRAGMENTS {
                break;
            }
            let size = parent_size * r.range(0.12, 0.4);
            let x = (parent_x + r.bipolar() * 0.15 * p.width).clamp(-1.0, 1.0);
            let fr = e.fragment(size, x, &mut r);
            let (idx, loud) = (frags.len() as u32, fr.loud);
            frags.push(fr);
            events.push(Event {
                t: t_land,
                frag: idx,
                salt: 0,
                amp: loud * (v_impact / 4.4).min(2.0) * 0.8,
                fc: floor.fc.max(fc_strike),
                damp: floor.damp,
            });
            let hop = v_impact * r.range(0.08, 0.3);
            e.drop_and_bounce(&mut events, idx, loud, size, t_land, 0.0, hop, &floor, &mut r);
        }
    }

    // Shards colliding in the air just after the break.
    let n_air = (((n_main as f32) * p.impact * 0.3) as usize).min(MAX_AIR_COLLISIONS);
    for j in 0..n_air {
        let mut r = Rng::stream(e.seed, S_AIR, j as u64);
        let t = t_burst + r.f32().powi(2) * (0.04 + 0.2 * p.size.sqrt());
        for side in 0..2u32 {
            let i = ((r.f32() * n_main as f32) as usize).min(n_main - 1);
            events.push(Event {
                t,
                frag: i as u32,
                salt: 1000 + 2 * j as u32 + side,
                amp: frags[i].loud * 0.35 * p.impact * r.range(0.3, 1.0),
                fc: fc_strike * r.range(0.7, 1.1),
                damp: 1.0,
            });
        }
    }

    let crack_duration = e.crack_layer(&mut frags, &mut events);

    // Keep the overall shard level steady however many shards there are.
    let energy: f32 = frags.iter().filter(|f| f.layer == Layer::Main).map(|f| f.loud * f.loud).sum();
    let shard_gain = 2.5 / energy.sqrt().max(1e-6);
    for f in frags.iter_mut().filter(|f| f.layer == Layer::Main) {
        f.gain = shard_gain;
    }

    // --- Timeline --------------------------------------------------------------------------
    let swell_duration = if p.swell > 0.0 { 0.4 + 2.6 * p.swell } else { 0.0 };
    // At most 20 s of build-up, so the break itself always fits (the earliest crackles of a
    // slowed-down giant are left out).
    let pre_roll = 0.02 + (crack_duration * k.sqrt() * world_time).min(20.0).max(swell_duration);
    let max_frames = (MAX_SECONDS * sr) as usize;
    let impact_at = (pre_roll * sr) as usize;
    let to_sample = |t: f32| -> Option<usize> {
        let scaled = if t < 0.0 { t * k.sqrt() } else { t * k } * world_time;
        let n = impact_at as f64 + scaled as f64 * sr as f64;
        (n >= 0.0 && n < max_frames as f64).then_some(n as usize)
    };

    let mut left = vec![0.0f32; max_frames];
    let mut right = vec![0.0f32; max_frames];
    let crack_len = if crack_duration > 0.0 {
        (impact_at + ((2.0 * p.ring * k * world).min(10.0) * sr) as usize).min(max_frames)
    } else {
        0
    };
    let mut crack_l = vec![0.0f32; crack_len];
    let mut crack_r = vec![0.0f32; crack_len];
    let mut end_main = impact_at;
    let mut end_crack = 0;

    // --- Clicks, and the resonator work they trigger -----------------------------------------
    let click_stretch = k.sqrt() * world;
    let mut jobs = Vec::new();
    for ev in &events {
        let Some(start) = to_sample(ev.t) else { continue };
        let f = &frags[ev.frag as usize];
        let mut r = Rng::stream(e.seed, S_STRIKE, ((ev.frag as u64) << 20) | ev.salt as u64);
        let amp = ev.amp * f.gain;
        let click_seconds = (0.00025 + 0.0012 * (f.size / 0.05).sqrt().min(2.0)) * r.range(0.7, 1.3) * click_stretch;
        let burst = Burst {
            // Shards that ring put most of their energy into the ring; tiny ones only click.
            amp: amp * if f.resonant { 0.45 } else { 1.0 },
            attack: 0.0,
            tau: click_seconds * sr / 5.0,
            lowpass: one_pole_coef(ev.fc * e.pitch, sr),
            highpass: one_pole_coef(f.click_hp, sr),
        };
        let out = Out { start, gl: f.gl, gr: f.gr };
        match f.layer {
            Layer::Main => end_main = end_main.max(render_noise(&mut left, &mut right, out, &burst, &mut r)),
            Layer::Crack => end_crack = end_crack.max(render_noise(&mut crack_l, &mut crack_r, out, &burst, &mut r)),
        }
        if f.resonant {
            let mut job = ModalJob { start, frag: ev.frag, amps: [0.0; LANES], t60: [0.0; LANES] };
            for lane in 0..LANES {
                if f.weight[lane] > 0.0 {
                    // Where the shard is hit changes which modes speak.
                    job.amps[lane] = amp * f.weight[lane] * contact(f.phys[lane], ev.fc) * r.range(0.25, 1.0);
                    job.t60[lane] = (f.t60[lane] * p.ring * ev.damp * k * world).min(MAX_T60);
                }
            }
            jobs.push(job);
        }
    }

    let modal = ModalSettings { sr, threshold: modal_threshold(&jobs, sr), glide: p.glide, nyquist: e.nyquist };
    for job in &jobs {
        let f = &frags[job.frag as usize];
        let out = Out { start: job.start, gl: f.gl, gr: f.gr };
        match f.layer {
            Layer::Main => {
                end_main = end_main.max(render_modes(&mut left, &mut right, out, &f.freq, &job.amps, &job.t60, &modal));
            }
            Layer::Crack => {
                end_crack = end_crack.max(render_modes(&mut crack_l, &mut crack_r, out, &f.freq, &job.amps, &job.t60, &modal));
            }
        }
    }

    // --- The blow itself: a broadband burst and a low thump ---------------------------------
    let mut r = Rng::stream(e.seed, S_NOISE, 0);
    let stretch = k.powf(0.7) * world;
    let center = Out { start: impact_at, gl: std::f32::consts::FRAC_1_SQRT_2, gr: std::f32::consts::FRAC_1_SQRT_2 };
    let crash = Burst {
        amp: 0.6 * (0.3 + p.impact),
        attack: 0.0004 * sr,
        tau: (0.004 + 0.02 * p.size.sqrt()) * stretch * sr,
        lowpass: one_pole_coef(fc_strike * e.pitch, sr),
        highpass: one_pole_coef(120.0 * e.pitch.max(0.5), sr),
    };
    end_main = end_main.max(render_noise(&mut left, &mut right, center, &crash, &mut r));
    let thump = Burst {
        amp: 0.5 * p.impact * p.size.powf(0.3).min(1.3),
        attack: 0.001 * sr,
        tau: (0.012 + 0.02 * p.size.sqrt()) * stretch * sr,
        lowpass: one_pole_coef(400.0 * e.pitch.sqrt(), sr),
        highpass: one_pole_coef(40.0, sr),
    };
    end_main = end_main.max(render_noise(&mut left, &mut right, center, &thump, &mut r));

    // --- Optional layers, levelled against the main sound ------------------------------------
    let main_peak = dsp::peak(&left[..end_main], &right[..end_main]).max(1e-9);
    let mut end = end_main;

    if end_crack > 0 {
        let pk = dsp::peak(&crack_l[..end_crack], &crack_r[..end_crack]);
        if pk > 0.0 {
            let g = main_peak * (0.15 + 0.4 * p.crack) / pk;
            for i in 0..end_crack {
                left[i] += crack_l[i] * g;
                right[i] += crack_r[i] * g;
            }
            end = end.max(end_crack);
        }
    }
    drop((crack_l, crack_r));

    if swell_duration > 0.0 {
        let (sl, sr_) = swell_stem(&e, &frags, swell_duration);
        let pk = dsp::peak(&sl, &sr_);
        if pk > 0.0 {
            let g = main_peak * (0.3 + 0.5 * p.swell) / pk;
            // Played backwards, so it rises into the impact.
            for i in 0..sl.len().min(impact_at) {
                let j = impact_at - 1 - i;
                left[j] += sl[i] * g;
                right[j] += sr_[i] * g;
            }
        }
    }

    if p.sub > 0.0 {
        let boom = sub_stem(&e);
        let pk = boom.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        if pk > 0.0 {
            let g = main_peak * (0.2 + 0.9 * p.sub) / pk;
            let n = boom.len().min(max_frames - impact_at);
            for (i, b) in boom[..n].iter().enumerate() {
                left[impact_at + i] += b * g;
                right[impact_at + i] += b * g;
            }
            end = end.max(impact_at + n);
        }
    }

    // --- Space, clean-up and level ------------------------------------------------------------
    let mut total = end.min(max_frames);
    if p.space > 0.001 {
        total = (end + (dsp::reverb_time(p.room) * sr) as usize).min(max_frames);
        dsp::reverb(&mut left[..total], &mut right[..total], sr, p.room, p.space);
    }
    left.truncate(total);
    right.truncate(total);
    dsp::highpass(&mut left, 18.0, sr);
    dsp::highpass(&mut right, 18.0, sr);

    let peak = dsp::peak(&left, &right);
    let gain = if peak > 0.0 { OUTPUT_PEAK / peak } else { 1.0 };
    // Trim the inaudible tail (below -72 dB), then fade the last 20 ms.
    let quiet = peak * 2.5e-4;
    let mut len = total;
    while len > impact_at && left[len - 1].abs() < quiet && right[len - 1].abs() < quiet {
        len -= 1;
    }
    left.truncate(len);
    right.truncate(len);
    // The fade never reaches the loudest moment, which a very short sound has near its end.
    let peak_at = left.iter().zip(&right).rposition(|(l, r)| l.abs().max(r.abs()) >= peak).unwrap_or(0);
    let fade = ((0.02 * sr) as usize).min(len).min(len.saturating_sub(peak_at + 1));
    for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
        let tail = len - i;
        let g = if tail < fade { gain * tail as f32 / fade as f32 } else { gain };
        *l *= g;
        *r *= g;
    }
    left.shrink_to_fit();
    right.shrink_to_fit();

    let main = frags.iter().filter(|f| f.layer == Layer::Main);
    let stats = Stats {
        duration: len as f32 / sr,
        impact_time: impact_at as f32 / sr,
        fragments: main.clone().count() as u32,
        resonant: main.filter(|f| f.resonant).count() as u32,
        events: events.len() as u32,
        peak_db: 20.0 * peak.max(1e-9).log10(),
    };
    Render { left, right, sample_rate: sr, stats }
}

/// Shard sizes (m), largest first, then a truncated power law until the pane is used up.
fn fragment_sizes(p: &Params, seed: u64) -> Vec<f32> {
    let l_max = (p.size * (0.7 - 0.5 * p.impact)).max(0.006);
    let l_min = (0.0025 + 0.0006 * p.thickness).min(l_max * 0.5);
    // Higher exponent → more small pieces.
    let alpha = 1.6 + 1.3 * p.debris;
    let b = 1.0 - alpha;
    let (lo, hi) = (l_min.powf(b), l_max.powf(b));
    let target = p.size * p.size;
    // The two largest pieces. Even a violent break leaves a piece or two big enough to ring
    // (a bottle's base, a glass's foot), so they never ring higher than about 12 kHz unless
    // the object itself is too small for that.
    let l_audible = (PLATE_K * p.thickness / 12_000.0).sqrt().min(0.9 * p.size);
    let first = l_max.max(l_audible);
    let mut sizes = vec![first, (first * 0.7).max(l_min)];
    // They count against the pane at their natural size, so enlarging them doesn't use up
    // the area the small shards need.
    let mut area = l_max * l_max * 1.49;
    let mut i = 0;
    while area < target && sizes.len() < MAX_FRAGMENTS {
        let u = Rng::stream(seed, S_SIZE, i).f32();
        i += 1;
        let l = (lo + u * (hi - lo)).powf(1.0 / b);
        sizes.push(l);
        area += l * l;
    }
    sizes
}

/// Moves a shard's mode ratios towards a harmonic series by `amount` (0..1). Each mode goes
/// to its nearest harmonic, but in order and never two to one harmonic, so a small shard's
/// eight modes become harmonics 1 to 8 and a large shard's widely spread ones their nearest.
fn harmonize(ratios: &mut [f32; LANES], amount: f32) {
    let mut order: [usize; LANES] = std::array::from_fn(|i| i);
    order.sort_by(|&a, &b| ratios[a].total_cmp(&ratios[b]));
    let mut previous = 0.0f32;
    for lane in order {
        let harmonic = ratios[lane].round().max(previous + 1.0);
        previous = harmonic;
        ratios[lane] *= (harmonic / ratios[lane]).powf(amount);
    }
}

/// Samples a resonator bank keeps ringing above `threshold` (all lanes run in lockstep).
fn job_len(amps: &[f32; LANES], t60: &[f32; LANES], threshold: f32, sr: f32) -> usize {
    (0..LANES)
        .filter(|&l| amps[l] > threshold)
        .map(|l| (t60[l] * sr * (amps[l] / threshold).ln() / LN_1000) as usize)
        .max()
        .unwrap_or(0)
}

/// The quietest amplitude to render so that the resonator work fits [`MODAL_BUDGET`].
fn modal_threshold(jobs: &[ModalJob], sr: f32) -> f32 {
    let cost = |threshold: f32| -> f64 {
        jobs.iter().map(|j| job_len(&j.amps, &j.t60, threshold, sr) as f64).sum::<f64>() * LANES as f64
    };
    if cost(AMP_FLOOR) <= MODAL_BUDGET {
        return AMP_FLOOR;
    }
    let (mut lo, mut hi) = (AMP_FLOOR.ln(), 0.0f32);
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if cost(mid.exp()) > MODAL_BUDGET {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    hi.exp()
}

/// Adds a bank of exponentially decaying sinusoids (one shard's modes) starting at `out.start`.
/// Returns the sample after the last one written.
fn render_modes(
    left: &mut [f32],
    right: &mut [f32],
    out: Out,
    freqs: &[f32; LANES],
    amps: &[f32; LANES],
    t60: &[f32; LANES],
    s: &ModalSettings,
) -> usize {
    let mut re = [0.0f32; LANES];
    let mut im = [0.0f32; LANES];
    let mut cr = [0.0f32; LANES];
    let mut ci = [0.0f32; LANES];
    let mut decay = [0.0f32; LANES];
    let mut freq = *freqs;
    for lane in 0..LANES {
        if amps[lane] > s.threshold && freq[lane] > 0.0 {
            decay[lane] = (-LN_1000 / (t60[lane] * s.sr)).exp();
            let w = TAU * freq[lane] / s.sr;
            cr[lane] = decay[lane] * w.cos();
            ci[lane] = decay[lane] * w.sin();
            re[lane] = amps[lane];
        }
    }
    let len = job_len(amps, t60, s.threshold, s.sr).min(left.len().saturating_sub(out.start));
    if len == 0 {
        return out.start;
    }
    let (out_l, out_r) = (&mut left[out.start..out.start + len], &mut right[out.start..out.start + len]);

    // Each lane is a complex phasor z ← z·c, with |c| < 1 for the decay. Its imaginary part
    // starts at zero, so modes fade in from silence and never click.
    #[inline(always)]
    fn step(re: &mut [f32; LANES], im: &mut [f32; LANES], cr: &[f32; LANES], ci: &[f32; LANES]) -> f32 {
        let mut sum = 0.0;
        for lane in 0..LANES {
            let a = re[lane] * cr[lane] - im[lane] * ci[lane];
            let b = re[lane] * ci[lane] + im[lane] * cr[lane];
            re[lane] = a;
            im[lane] = b;
            sum += b;
        }
        sum
    }

    if s.glide == 0.0 {
        for (l, r) in out_l.iter_mut().zip(out_r.iter_mut()) {
            let v = step(&mut re, &mut im, &cr, &ci);
            *l += v * out.gl;
            *r += v * out.gr;
        }
    } else {
        const BLOCK: usize = 64;
        let ratio = 2f32.powf(s.glide * BLOCK as f32 / (12.0 * s.sr));
        for (bl, br) in out_l.chunks_mut(BLOCK).zip(out_r.chunks_mut(BLOCK)) {
            for (l, r) in bl.iter_mut().zip(br.iter_mut()) {
                let v = step(&mut re, &mut im, &cr, &ci);
                *l += v * out.gl;
                *r += v * out.gr;
            }
            for lane in 0..LANES {
                if decay[lane] == 0.0 {
                    continue;
                }
                freq[lane] *= ratio;
                if freq[lane] > s.nyquist || freq[lane] < 15.0 {
                    // Gliding out of range: silence the lane rather than alias.
                    decay[lane] = 0.0;
                    re[lane] = 0.0;
                    im[lane] = 0.0;
                    cr[lane] = 0.0;
                    ci[lane] = 0.0;
                    continue;
                }
                let w = TAU * freq[lane] / s.sr;
                cr[lane] = decay[lane] * w.cos();
                ci[lane] = decay[lane] * w.sin();
            }
        }
    }
    out.start + len
}

/// Adds a burst of band-limited noise. Returns the sample after the last one written.
fn render_noise(left: &mut [f32], right: &mut [f32], out: Out, b: &Burst, rng: &mut Rng) -> usize {
    let len = (b.attack + 6.0 * b.tau) as usize + 2;
    let end = (out.start + len).min(left.len());
    if out.start >= end {
        return out.start;
    }
    let decay = (-1.0 / b.tau.max(0.5)).exp();
    let rise_coef = if b.attack > 0.5 { (-3.0 / b.attack).exp() } else { 0.0 };
    let (mut rise, mut env) = (1.0f32, b.amp);
    let (mut s1, mut s2, mut low) = (0.0f32, 0.0f32, 0.0f32);
    for i in out.start..end {
        rise *= rise_coef;
        let x = rng.bipolar() * env * (1.0 - rise);
        env *= decay;
        s1 += b.lowpass * (x - s1);
        s2 += b.lowpass * (s1 - s2);
        low += b.highpass * (s2 - low);
        let y = s2 - low;
        left[i] += y * out.gl;
        right[i] += y * out.gr;
    }
    end
}

/// The reverse swell, rendered forwards (the caller reverses it): ringing shards plus a noise
/// wash that darkens as it decays, so it opens up as it rises.
fn swell_stem(e: &Engine, frags: &[Fragment], duration: f32) -> (Vec<f32>, Vec<f32>) {
    let sr = e.sr;
    let n = (duration * sr) as usize;
    let (mut left, mut right) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut rng = Rng::stream(e.seed, S_SWELL, 0);
    let modal = ModalSettings { sr, threshold: AMP_FLOOR, glide: e.p.glide, nyquist: e.nyquist };

    let ringing: Vec<&Fragment> = frags.iter().filter(|f| f.layer == Layer::Main && f.resonant).collect();
    let picks = ringing.len().min(24);
    for j in 0..picks {
        let f = ringing[if j < 2 { j } else { j * ringing.len() / picks }];
        let (mut amps, mut t60) = ([0.0f32; LANES], [0.0f32; LANES]);
        for lane in 0..LANES {
            if f.weight[lane] > 0.0 {
                amps[lane] = f.weight[lane] * rng.range(0.3, 1.0);
                t60[lane] = duration * rng.range(0.25, 0.6);
            }
        }
        render_modes(&mut left, &mut right, Out { start: 0, gl: f.gl, gr: f.gr }, &f.freq, &amps, &t60, &modal);
    }

    let decay = (-5.0 / n.max(1) as f32).exp();
    let (fc_hi, fc_lo) = ((14_000.0 * e.pitch.sqrt()).min(e.nyquist), 400.0);
    let mut env = 0.35f32;
    let (mut l1, mut l2, mut r1, mut r2, mut coef) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for i in 0..n {
        if i % 64 == 0 {
            let x = i as f32 / n as f32;
            coef = one_pole_coef(fc_hi * (fc_lo / fc_hi).powf(x), sr);
        }
        let (nl, nr) = (rng.bipolar() * env, rng.bipolar() * env);
        env *= decay;
        l1 += coef * (nl - l1);
        l2 += coef * (l1 - l2);
        r1 += coef * (nr - r1);
        r2 += coef * (r1 - r2);
        left[i] += l2;
        right[i] += r2;
    }
    (left, right)
}

/// A low boom whose pitch drops after the hit.
fn sub_stem(e: &Engine) -> Vec<f32> {
    let p = &e.p;
    let sr = e.sr;
    let k = p.time_scale;
    let ratio = e.pitch.sqrt().clamp(0.35, 1.6);
    let (f_hi, f_lo) = (95.0 * ratio, (36.0 * ratio).max(24.0));
    let t60 = ((0.8 + 0.8 * p.size.sqrt()) * k.sqrt()).min(12.0);
    let sweep = 0.09 * k.sqrt();
    let decay = (-LN_1000 / (t60 * sr)).exp();
    let attack = (-1.0 / (0.003 * sr)).exp();
    let (mut env, mut rise, mut phase) = (1.0f32, 1.0f32, 0.0f32);
    (0..(t60 * sr) as usize)
        .map(|i| {
            let t = i as f32 / sr;
            let f = f_lo + (f_hi - f_lo) * (-t / sweep).exp();
            phase += TAU * f / sr;
            if phase > TAU {
                phase -= TAU;
            }
            rise *= attack;
            // A touch of second harmonic keeps it audible on small speakers.
            let v = (phase.sin() + 0.25 * (2.0 * phase).sin()) * env * (1.0 - rise);
            env *= decay;
            v
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opus::params::PARAMS;
    use crate::opus::presets::PRESETS;

    const SR: f32 = 48_000.0;

    fn check(out: &Render, what: &str) {
        assert!(out.left.iter().chain(&out.right).all(|x| x.is_finite()), "{what}: non-finite samples");
        let pk = dsp::peak(&out.left, &out.right);
        assert!((pk - OUTPUT_PEAK).abs() < 0.01, "{what}: peak {pk}");
        assert!(out.stats.duration > 0.02 && out.stats.duration <= MAX_SECONDS, "{what}: {:?}", out.stats);
        assert_eq!(out.left.len(), out.right.len());
    }

    #[test]
    fn deterministic() {
        let p = Params::default();
        let (a, b) = (render(&p, SR), render(&p, SR));
        assert_eq!(a.left, b.left);
        assert_eq!(a.right, b.right);
        assert_eq!(a.stats, b.stats);
    }

    #[test]
    fn seed_changes_the_sound() {
        let a = render(&Params::default(), SR);
        let b = render(&Params { seed: 2.0, ..Params::default() }, SR);
        assert_ne!(a.left, b.left);
    }

    #[test]
    fn presets_render_cleanly() {
        for preset in PRESETS {
            check(&render(&Params::from_slice(&preset.resolve(PARAMS)), SR), preset.name);
        }
    }

    #[test]
    fn extremes_render_cleanly() {
        let low = Params::from_slice(&PARAMS.iter().map(|s| s.min).collect::<Vec<_>>());
        let high = Params::from_slice(&PARAMS.iter().map(|s| s.max).collect::<Vec<_>>());
        check(&render(&low, SR), "all minimum");
        check(&render(&high, SR), "all maximum");
        check(&render(&Params::default(), 44_100.0), "44.1 kHz");
    }

    #[test]
    fn small_shards_ring_higher() {
        let e = Engine { p: Params::default(), sr: SR, seed: 1, pitch: 1.0, nyquist: 0.45 * SR };
        let mut r = Rng::new(1);
        let big = e.fragment(0.2, 0.0, &mut r);
        let small = e.fragment(0.03, 0.0, &mut r);
        assert!(small.phys[0] > big.phys[0] * 10.0);
        // A 2 mm-thick, 5 mm chip rings far above hearing: click only.
        let mut thin = e.clone_with_thickness(2.0);
        thin.pitch = 1.0;
        assert!(!thin.fragment(0.005, 0.0, &mut r).resonant);
    }

    impl Engine {
        fn clone_with_thickness(&self, thickness: f32) -> Engine {
            Engine { p: Params { thickness, ..self.p.clone() }, sr: self.sr, seed: self.seed, pitch: self.pitch, nyquist: self.nyquist }
        }
    }

    #[test]
    fn harmonicity_gives_harmonic_ratios() {
        let near = |a: [f32; LANES], b: [f32; LANES]| a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-4 * y);
        let mut small = PLATE_RATIOS;
        harmonize(&mut small, 1.0);
        assert!(near(small, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]), "{small:?}");
        let mut large = [1.0, 31.7, 5.2, 9.4, 58.6, 5.4, 17.1, 2.2];
        harmonize(&mut large, 1.0);
        assert!(near(large, [1.0, 32.0, 5.0, 9.0, 59.0, 6.0, 17.0, 2.0]), "{large:?}");
        let mut half = PLATE_RATIOS;
        harmonize(&mut half, 0.5);
        assert!((half[1] - (1.46f32 * 2.0).sqrt()).abs() < 1e-5);
    }

    #[test]
    fn small_thick_objects_still_ring() {
        let p = Params { size: 0.05, thickness: 8.0, impact: 1.0, ..Params::default() };
        assert!(render(&p, SR).stats.resonant > 0);
    }
}

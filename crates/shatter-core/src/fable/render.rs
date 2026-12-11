//! Plays a scene: every body is a small bank of decaying sinusoids, struck
//! at the times the fracture model decided.
//!
//! A mode is a rotating, shrinking phasor (re, im). A strike adds to `re`, so
//! the audible part `im` starts at zero and there is never a discontinuity.
//! Because a phasor carries its own amplitude and phase, its frequency and
//! damping can change at any moment without a click — which is what lets a
//! shard ring freely in the air and choke when it touches the floor.

use super::dsp::{PI, TAU};
use super::fracture::{kind, Scene, M_CLICK, M_RING};

pub struct Cfg {
    pub sr: f32,
    /// Slow-motion factor applied to every event time.
    pub t_scale: f64,
    /// Frequency multiplier (slow motion and transposition).
    pub f_scale: f32,
    /// Decay-time multiplier that goes with the slow motion.
    pub tau_scale: f32,
    pub ring: f32,
    pub harmonic: f32,
    pub tune: f32,
    pub chord: usize,
    pub root: f32,
    pub bend: f32,
    pub drift: f32,
    pub width: f32,
    /// Silence before the first event, seconds.
    pub t0: f64,
    /// Bit mask of event kinds to render (for soloing layers).
    pub kinds: u32,
}

pub struct RenderStats {
    pub mode_samples: f64,
    pub modes: u32,
}

const CHORDS: [&[f32]; 9] = [
    &[0.0],
    &[0.0, 7.0],
    &[0.0, 4.0, 7.0],
    &[0.0, 3.0, 7.0],
    &[0.0, 2.0, 4.0, 7.0, 11.0],
    &[0.0, 2.0, 3.0, 7.0, 10.0],
    &[0.0, 2.0, 4.0, 7.0, 9.0],
    &[0.0, 2.0, 4.0, 6.0, 8.0, 10.0],
    &[0.0, 3.0, 6.0, 9.0],
];

/// Pull a frequency towards the nearest note of the chosen chord.
fn tune_freq(f: f32, cfg: &Cfg) -> f32 {
    let target = if cfg.chord >= CHORDS.len() {
        // Harmonic series on a low root.
        let f0 = 32.703 * 2f32.powf(cfg.root / 12.0);
        (f / f0).round().max(1.0) * f0
    } else {
        let fr = 16.3516 * 2f32.powf(cfg.root / 12.0);
        let st = 12.0 * (f / fr).log2();
        let oct = (st / 12.0).floor();
        let within = st - 12.0 * oct;
        let mut best = 12.0;
        let mut dist = 12.0 - within;
        for &d in CHORDS[cfg.chord] {
            let dd = (d - within).abs();
            if dd < dist {
                dist = dd;
                best = d;
            }
        }
        fr * 2f32.powf((oct * 12.0 + best) / 12.0)
    };
    f * (target / f).powf(cfg.tune)
}

/// Rendered frequency of a mode, after slow motion, harmonicity and tuning.
fn mode_freq(f: f32, harm: f32, f1: f32, ring: bool, cfg: &Cfg) -> f32 {
    let mut f = f * cfg.f_scale;
    if ring {
        if cfg.harmonic > 0.0 && f1 > 0.0 {
            let fh = f1 * cfg.f_scale * harm;
            f *= (fh / f).powf(cfg.harmonic);
        }
        if cfg.tune > 0.0 {
            f = tune_freq(f, cfg);
        }
    }
    f
}

/// Length in seconds needed to play the scene (before any reverb tail).
pub fn estimate_len(scene: &Scene, cfg: &Cfg) -> f64 {
    let mut end = 0.0f64;
    for b in &scene.bodies {
        if b.e0 == b.e1 {
            continue;
        }
        let last = &scene.events[b.e1 as usize - 1];
        let mut tau = 0.0f32;
        for m in &scene.modes[b.m0 as usize..b.m1 as usize] {
            let mut t = m.tau * cfg.tau_scale;
            if m.flags & M_RING != 0 {
                t *= cfg.ring;
                if last.damp.is_finite() && last.damp > 0.0 {
                    t /= last.damp;
                }
            }
            tau = tau.max(t);
        }
        let e = cfg.t0 + last.t * cfg.t_scale + (5.0 * tau).min(90.0) as f64;
        if e > end {
            end = e;
        }
    }
    end
}

const BLK: usize = 512;
const MOD_BLK: usize = 32;

/// The modes of one body, laid out four abreast so the inner loop vectorises.
#[derive(Default)]
struct Bank {
    n: usize,
    re: Vec<[f32; 4]>,
    im: Vec<[f32; 4]>,
    /// How strongly the force of a rough contact acts on each mode.
    inj: Vec<[f32; 4]>,
    /// How many more samples each group of four modes is worth running.
    qn: Vec<usize>,
    c: Vec<[f32; 4]>,
    s: Vec<[f32; 4]>,
    w0: Vec<f32>,
    cw: Vec<f32>,
    sw: Vec<f32>,
    rate: Vec<f32>,
    r: Vec<f32>,
    gain: Vec<f32>,
    f_phys: Vec<f32>,
    f_nom: Vec<f32>,
    f_out: Vec<f32>,
    flags: Vec<u8>,
}

impl Bank {
    fn clear(&mut self) {
        self.n = 0;
        self.re.clear();
        self.im.clear();
        self.inj.clear();
        self.c.clear();
        self.s.clear();
        self.w0.clear();
        self.cw.clear();
        self.sw.clear();
        self.rate.clear();
        self.r.clear();
        self.gain.clear();
        self.f_phys.clear();
        self.f_nom.clear();
        self.f_out.clear();
        self.flags.clear();
    }

    #[allow(clippy::too_many_arguments)]
    fn push(&mut self, w0: f32, rate: f32, gain: f32, f_phys: f32, f_nom: f32, f_out: f32, flags: u8) {
        self.w0.push(w0);
        self.cw.push(w0.cos());
        self.sw.push(w0.sin());
        self.rate.push(rate);
        self.r.push(1.0);
        self.gain.push(gain);
        self.f_phys.push(f_phys);
        self.f_nom.push(f_nom);
        self.f_out.push(f_out);
        self.flags.push(flags);
        self.n += 1;
    }

    fn finish(&mut self) {
        let nq = self.n.div_ceil(4);
        self.re.resize(nq, [0.0; 4]);
        self.im.resize(nq, [0.0; 4]);
        self.inj.resize(nq, [0.0; 4]);
        self.c.resize(nq, [0.0; 4]);
        self.s.resize(nq, [0.0; 4]);
    }

    /// Per-sample decay rate of mode k under the current contact damping.
    #[inline]
    fn rate_of(&self, k: usize, damp: f32) -> f32 {
        if self.flags[k] & M_RING != 0 {
            self.rate[k] * damp
        } else {
            self.rate[k]
        }
    }

    fn set_decay(&mut self, damp: f32) {
        for k in 0..self.n {
            let r = (-self.rate_of(k, damp)).exp();
            self.r[k] = r;
            self.c[k / 4][k % 4] = r * self.cw[k];
            self.s[k / 4][k % 4] = r * self.sw[k];
        }
    }

    /// Like `set_decay`, with the ring modes losing an extra factor every
    /// sample: a contact absorbing the ring over its short duration.
    fn set_choke(&mut self, damp: f32, extra: f32) {
        for k in 0..self.n {
            let mut r = (-self.rate_of(k, damp)).exp();
            if self.flags[k] & M_RING != 0 {
                r *= extra;
            }
            self.r[k] = r;
            self.c[k / 4][k % 4] = r * self.cw[k];
            self.s[k / 4][k % 4] = r * self.sw[k];
        }
    }

    /// Rotation coefficients with every frequency multiplied by `m`.
    fn set_rotation(&mut self, m: f32) {
        for k in 0..self.n {
            let w = (self.w0[k] * m).min(3.0);
            let r = self.r[k];
            self.c[k / 4][k % 4] = r * w.cos();
            self.s[k / 4][k % 4] = r * w.sin();
        }
    }

    fn scale_ring(&mut self, keep: f32) {
        for k in 0..self.n {
            if self.flags[k] & M_RING != 0 {
                self.re[k / 4][k % 4] *= keep;
                self.im[k / 4][k % 4] *= keep;
            }
        }
    }

    /// For each group of four modes, the samples until it has decayed below
    /// the culling threshold (at most `cap`). High modes die long before low
    /// ones, so most of a large shard falls silent early. Returns the longest.
    fn active_lens(&mut self, thr2: f32, damp: f32, cap: usize) -> usize {
        self.qn.clear();
        let mut longest = 0;
        for q in 0..self.re.len() {
            let mut n_max = 0.0f32;
            for j in 0..4 {
                let k = q * 4 + j;
                if k >= self.n {
                    break;
                }
                let m2 = self.re[q][j] * self.re[q][j] + self.im[q][j] * self.im[q][j];
                if m2 > thr2 {
                    n_max = n_max.max(0.5 * (m2 / thr2).ln() / self.rate_of(k, damp).max(1e-9));
                }
            }
            let n = if n_max <= 0.0 { 0 } else { (n_max.min(1.0e9) as usize + 1).min(cap) };
            self.qn.push(n);
            longest = longest.max(n);
        }
        longest
    }

    /// Clear the groups that stopped before `n` samples were up.
    fn drop_finished(&mut self, n: usize) {
        for q in 0..self.re.len() {
            if self.qn[q] < n {
                self.re[q] = [0.0; 4];
                self.im[q] = [0.0; 4];
            }
        }
    }
}

/// Advance four modes by `out.len()` samples, adding their sum to `out`.
#[inline(always)]
fn run_quad(re: &mut [f32; 4], im: &mut [f32; 4], c: &[f32; 4], s: &[f32; 4], out: &mut [f32]) {
    let (mut r, mut i) = (*re, *im);
    let (c, s) = (*c, *s);
    for o in out.iter_mut() {
        let mut nr = [0.0f32; 4];
        let mut ni = [0.0f32; 4];
        for j in 0..4 {
            nr[j] = r[j] * c[j] - i[j] * s[j];
            ni[j] = r[j] * s[j] + i[j] * c[j];
        }
        r = nr;
        i = ni;
        *o += (ni[0] + ni[1]) + (ni[2] + ni[3]);
    }
    *re = r;
    *im = i;
}

/// What the pitch is doing while a stretch is rendered (bend and drift).
#[derive(Clone, Copy)]
struct Glide {
    drift: f32,
    bend: f32,
    tau_bend: f32,
    /// Samples since the strike.
    since: usize,
    n_out: usize,
}

/// The force of a rough contact: a burst of noise that dies away. Glass does
/// not meet glass or floor in one clean knock. A piece lands on a corner,
/// tips over, chatters and scrapes, all within a few milliseconds, and it is
/// that rattle which drives its ring. Struck with a single impulse instead,
/// every contact comes out as a bare tick: hiss when there are many of them,
/// crackle when there are few.
struct Drive {
    noise: u32,
    level: f32,
    decay: f32,
}

impl Drive {
    /// A burst of `n` samples with decay time `tau` (in samples), scaled to
    /// carry the energy of a unit impulse.
    fn new(seed: u32, tau: f32, n: usize) -> Self {
        let d = (-1.0 / tau).exp();
        let d2 = d * d;
        // Uniform noise in -1..1 has a variance of one third.
        let energy = (1.0 - d2.powi(n as i32)) / (1.0 - d2) / 3.0;
        Drive { noise: seed | 1, level: 1.0 / energy.sqrt(), decay: d }
    }

    #[inline]
    fn fill(&mut self, out: &mut [f32]) {
        for o in out.iter_mut() {
            let x = xorshift(&mut self.noise);
            *o = ((x >> 8) as f32 * (2.0 / 16_777_216.0) - 1.0) * self.level;
            self.level *= self.decay;
        }
    }
}

/// Like `run_quad`, with the force `x` acting on each mode through `g`.
#[inline(always)]
fn run_quad_driven(
    re: &mut [f32; 4],
    im: &mut [f32; 4],
    c: &[f32; 4],
    s: &[f32; 4],
    g: &[f32; 4],
    x: &[f32],
    out: &mut [f32],
) {
    let (mut r, mut i) = (*re, *im);
    let (c, s, g) = (*c, *s, *g);
    for (o, &x) in out.iter_mut().zip(x) {
        let mut nr = [0.0f32; 4];
        let mut ni = [0.0f32; 4];
        for j in 0..4 {
            nr[j] = r[j] * c[j] - i[j] * s[j] + g[j] * x;
            ni[j] = r[j] * s[j] + i[j] * c[j];
        }
        r = nr;
        i = ni;
        *o += (ni[0] + ni[1]) + (ni[2] + ni[3]);
    }
    *re = r;
    *im = i;
}

/// Run the bank for `n` samples and add its output from sample `o` on.
#[allow(clippy::too_many_arguments)]
fn run(
    bank: &mut Bank,
    scratch: &mut [f32; BLK],
    out_l: &mut [f32],
    out_r: &mut [f32],
    o: usize,
    n: usize,
    gl: f32,
    gr: f32,
    glide: Option<Glide>,
    mut drive: Option<&mut Drive>,
    limited: bool,
) {
    let nq = bank.re.len();
    let blk = if glide.is_some() { MOD_BLK } else { BLK };
    let mut force = [0.0f32; BLK];
    let mut done = 0;
    while done < n {
        let len = blk.min(n - done);
        if let Some(g) = glide {
            let pos = (o + done) as f32 / g.n_out as f32;
            let oct = g.drift * pos + g.bend * (-((g.since + done) as f32) / g.tau_bend).exp();
            bank.set_rotation(2f32.powf(oct));
        }
        let buf = &mut scratch[..len];
        buf.fill(0.0);
        if let Some(d) = drive.as_deref_mut() {
            let x = &mut force[..len];
            d.fill(x);
            for q in 0..nq {
                run_quad_driven(&mut bank.re[q], &mut bank.im[q], &bank.c[q], &bank.s[q], &bank.inj[q], x, buf);
            }
        } else {
            for q in 0..nq {
                let l = if limited { len.min(bank.qn[q].saturating_sub(done)) } else { len };
                if l > 0 {
                    run_quad(&mut bank.re[q], &mut bank.im[q], &bank.c[q], &bank.s[q], &mut buf[..l]);
                }
            }
        }
        let at = o + done;
        for (j, &y) in buf.iter().enumerate() {
            out_l[at + j] += gl * y;
            out_r[at + j] += gr * y;
        }
        done += len;
    }
}

#[inline]
fn xorshift(x: &mut u32) -> u32 {
    *x ^= *x << 13;
    *x ^= *x >> 17;
    *x ^= *x << 5;
    *x
}

/// Render the scene into `out_l` / `out_r` (which must have equal length).
/// `vis` receives one (time s, frequency Hz, amplitude, kind) record per strike.
pub fn render(
    scene: &Scene,
    cfg: &Cfg,
    out_l: &mut [f32],
    out_r: &mut [f32],
    vis: &mut Vec<f32>,
    progress: &mut dyn FnMut(f32),
) -> RenderStats {
    let n_out = out_l.len();
    let sr = cfg.sr;
    let sr64 = sr as f64;
    let modulated = cfg.bend != 0.0 || cfg.drift != 0.0;
    // With downward bends or drift, modes above the audible band come into it.
    let down = (-cfg.bend).max(0.0) + (-cfg.drift).max(0.0);
    let f_hi = 0.47 * sr * 2f32.powf(down);
    let f_lo = 16.0 * 2f32.powf(-cfg.bend.max(0.0) - cfg.drift.max(0.0));
    let mut stats = RenderStats { mode_samples: 0.0, modes: 0 };

    // Loudest single strike in the scene; modes are dropped 100 dB below it.
    let mut amp_ref = 0.0f32;
    for b in &scene.bodies {
        let gmax = scene.modes[b.m0 as usize..b.m1 as usize].iter().fold(0.0f32, |m, x| m.max(x.gain));
        for ev in &scene.events[b.e0 as usize..b.e1 as usize] {
            amp_ref = amp_ref.max(ev.amp.abs() * gmax);
        }
    }
    let thr = (amp_ref * 1.0e-5).max(1.0e-20);
    let thr2 = thr * thr;
    const MAX_VIS: usize = 60_000 * 4;
    // How long a contact takes to absorb a ring: about 0.7 ms.
    let ramp = ((0.0007 * sr) as usize).max(8);

    let mut bank = Bank::default();
    let mut scratch = [0.0f32; BLK];
    let n_bodies = scene.bodies.len().max(1);
    for (bi, b) in scene.bodies.iter().enumerate() {
        if bi & 255 == 0 {
            progress(bi as f32 / n_bodies as f32);
        }
        if b.e0 == b.e1 || b.m0 == b.m1 {
            continue;
        }
        let evs = &scene.events[b.e0 as usize..b.e1 as usize];
        if (cfg.t0 + evs[0].t * cfg.t_scale) * sr64 >= n_out as f64 {
            continue;
        }
        bank.clear();
        let mut tau_low = 0.0f32;
        for m in &scene.modes[b.m0 as usize..b.m1 as usize] {
            let ring = m.flags & M_RING != 0;
            let f = mode_freq(m.f, m.harm, b.f1, ring, cfg);
            if !(f > f_lo && f < f_hi) {
                continue;
            }
            let tau = (m.tau * cfg.tau_scale * if ring { cfg.ring } else { 1.0 } * sr).max(1.5);
            if tau_low == 0.0 {
                tau_low = tau;
            }
            bank.push(TAU * f / sr, 1.0 / tau, m.gain, m.f, m.harm, f, m.flags);
        }
        if bank.n == 0 {
            continue;
        }
        bank.finish();
        stats.modes += bank.n as u32;
        // The bend glides home at a rate tied to how long the body rings.
        let tau_bend = (0.5 * tau_low).clamp(0.008 * sr, 0.35 * sr);
        let mut rnd: u32 = 0x9E37_79B9 ^ (bi as u32).wrapping_mul(0x85EB_CA6B) | 1;
        let mut damp = 1.0f32;
        bank.set_decay(damp);

        for (i, ev) in evs.iter().enumerate() {
            let n0f = (cfg.t0 + ev.t * cfg.t_scale) * sr64;
            if n0f >= n_out as f64 {
                break;
            }
            let n0 = n0f as usize;
            let n1 = if i + 1 < evs.len() {
                (((cfg.t0 + evs[i + 1].t * cfg.t_scale) * sr64) as usize).min(n_out)
            } else {
                n_out
            };

            let seg = n1.saturating_sub(n0);
            // The contact: absorb, change damping, strike. A ring that lost
            // its level within one sample would leave a step in the waveform,
            // which is heard as a click of its own. So the contact takes the
            // ring down over a fraction of a millisecond instead, and the new
            // strike goes through the same ramp.
            let mut n_ramp = 0usize;
            let mut boost = 1.0f32;
            if ev.keep < 1.0 {
                if seg >= 8 {
                    n_ramp = ramp.min(seg);
                    boost = 1.0 / ev.keep.max(0.25);
                } else {
                    bank.scale_ring(ev.keep);
                }
            }
            // A rough contact drives the body for a few milliseconds, after
            // the ramp; a clean one strikes it once.
            let tau_b = (ev.rough as f64 * cfg.t_scale * sr64) as f32;
            let n_burst = if tau_b >= 2.0 { ((3.0 * tau_b) as usize).min(seg - n_ramp) } else { 0 };
            let burst = n_burst >= 8;
            if burst {
                boost = 1.0;
                for q in bank.inj.iter_mut() {
                    *q = [0.0; 4];
                }
            }
            if ev.damp.is_finite() && ev.damp != damp {
                damp = ev.damp;
                if n_ramp == 0 {
                    bank.set_decay(damp);
                }
            }
            // The loudest mode of this strike.
            let mut best = 0.0f32;
            if ev.amp != 0.0 {
                // A muted layer still draws its random numbers, so soloing a
                // layer gives exactly its part of the full sound.
                let on = (cfg.kinds >> ev.kind) & 1 != 0;
                let mut f_best = 0.0f32;
                for k in 0..bank.n {
                    let x = xorshift(&mut rnd);
                    let u = (x >> 8) as f32 * (1.0 / 16_777_216.0);
                    let sign = if x & 0x80 != 0 { 1.0 } else { -1.0 };
                    let w = if bank.flags[k] & M_CLICK != 0 {
                        // A click answers best to contacts of its own duration.
                        ev.click
                            * if ev.tc > 0.0 {
                                let y = 2.0 * bank.f_nom[k] * ev.tc;
                                2.0 * y / (1.0 + y * y)
                            } else {
                                1.0
                            }
                    } else {
                        // A contact of duration tc cannot excite modes much
                        // above 1/tc; where it lands varies from strike to strike.
                        let y = 1.3 * bank.f_phys[k] * ev.tc;
                        (0.35 + 0.65 * u) / (1.0 + y * y)
                    };
                    if !on {
                        continue;
                    }
                    let a = ev.amp * bank.gain[k] * w;
                    let b = if bank.flags[k] & M_RING != 0 { boost } else { 1.0 };
                    if burst {
                        bank.inj[k / 4][k % 4] = a * sign;
                    } else {
                        bank.re[k / 4][k % 4] += a * b * sign;
                    }
                    if a.abs() > best {
                        best = a.abs();
                        f_best = bank.f_out[k];
                    }
                }
                if on && ev.kind != kind::CHOKE && vis.len() < MAX_VIS {
                    vis.extend_from_slice(&[(n0f / sr64) as f32, f_best, best, ev.kind as f32]);
                }
            }
            if seg == 0 {
                continue;
            }

            let a = (ev.pan * cfg.width + 1.0) * (PI / 4.0);
            let (gl, gr) = (a.cos(), a.sin());
            let glide = |since: usize| {
                modulated.then_some(Glide { drift: cfg.drift, bend: cfg.bend, tau_bend, since, n_out })
            };
            if n_ramp > 0 {
                bank.set_choke(damp, ev.keep.powf(1.0 / n_ramp as f32));
                run(&mut bank, &mut scratch, out_l, out_r, n0, n_ramp, gl, gr, glide(0), None, false);
                bank.set_decay(damp);
                stats.mode_samples += (n_ramp * bank.n) as f64;
            }
            let mut at = n_ramp;
            // A burst too faint to hear is not worth running, and a faint one
            // is cut off where it drops below what can be heard.
            let n_burst = if burst && best * best > thr2 {
                let reach = tau_b * (0.5 * (best * best / thr2).ln() + 1.0);
                n_burst.min(reach as usize).max(8)
            } else {
                0
            };
            if n_burst > 0 {
                // Its own stream of noise, so that muting a layer changes nothing else.
                let seed = (bi as u32).wrapping_mul(0x9E37_79B9) ^ (i as u32).wrapping_mul(0x85EB_CA6B);
                let mut drive = Drive::new(seed, tau_b, n_burst);
                run(&mut bank, &mut scratch, out_l, out_r, n0 + at, n_burst, gl, gr, glide(at), Some(&mut drive), false);
                stats.mode_samples += (n_burst * bank.n) as f64;
                at += n_burst;
            }
            let rest = seg - at;
            let n_run = bank.active_lens(thr2, damp, rest);
            if n_run > 0 {
                run(&mut bank, &mut scratch, out_l, out_r, n0 + at, n_run, gl, gr, glide(at), None, true);
                stats.mode_samples += 4.0 * bank.qn.iter().sum::<usize>() as f64;
            }
            bank.drop_finished(rest);
        }
    }
    progress(1.0);
    stats
}

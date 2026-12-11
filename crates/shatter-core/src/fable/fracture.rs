//! The fracture model: turns the parameters into a *scene* — a set of
//! resonating bodies and a list of timed strikes on them.
//!
//! Everything in the sound is a body with a few resonant modes: the intact
//! object, every shard, every chip, the floor, even the micro-cracks of the
//! fracture itself (very short, very damped modes). Nothing here produces
//! audio; `render` plays the scene. All times are physical seconds and all
//! frequencies physical hertz, so slow motion and pitch changes are applied
//! later, uniformly, by the renderer.

use super::dsp::{lerp, PI};
use super::material::{Floor, Material, FLOORS, MATERIALS};
use super::params::{id, Params};
use super::rng::Rng;

/// What a strike represents. Used for the event display and for soloing layers.
pub mod kind {
    pub const CRACK: u8 = 0;
    pub const BODY: u8 = 1;
    pub const RELEASE: u8 = 2;
    pub const AIR: u8 = 3;
    pub const LAND: u8 = 4;
    pub const BOUNCE: u8 = 5;
    pub const SETTLE: u8 = 6;
    pub const FLOOR: u8 = 7;
    pub const THUD: u8 = 8;
    /// A contact that only damps (not shown).
    pub const CHOKE: u8 = 9;
}

/// A ringing mode of the glass: follows ring time, tuning and contact damping.
pub const M_RING: u8 = 1;
/// The broadband click of a contact: a mode so damped it lasts a cycle or two.
pub const M_CLICK: u8 = 2;

#[derive(Clone, Copy)]
pub struct Mode {
    pub f: f32,
    pub tau: f32,
    pub gain: f32,
    /// Ring modes: harmonic number (nearest multiple of the body's lowest mode).
    /// Click modes: the click's true centre frequency, used to match contacts.
    pub harm: f32,
    pub flags: u8,
}

#[derive(Clone, Copy)]
pub struct Event {
    pub t: f64,
    pub body: u32,
    pub amp: f32,
    /// Contact time in seconds. Long contacts cannot excite high modes.
    pub tc: f32,
    /// Fraction of the body's ringing that survives this contact.
    pub keep: f32,
    /// Decay-rate multiplier from now on (1 = free, larger = resting on
    /// something). NaN leaves it unchanged.
    pub damp: f32,
    pub pan: f32,
    /// Level of this contact's click against its ring. A slow contact is a
    /// touch rather than a knock: it still nudges the ring but barely clicks.
    pub click: f32,
    /// How long the contact rattles, in seconds: the decay time of the burst
    /// of noise that drives the body. Zero is one clean impulse.
    pub rough: f32,
    pub kind: u8,
}

pub struct Body {
    pub m0: u32,
    pub m1: u32,
    pub e0: u32,
    pub e1: u32,
    /// Lowest ring mode (physical Hz); 0 for bodies without ring modes.
    pub f1: f32,
}

pub struct Scene {
    pub bodies: Vec<Body>,
    pub modes: Vec<Mode>,
    pub events: Vec<Event>,
    pub n_fragments: u32,
    /// Fragments with a ring mode in the audible range.
    pub n_resonant: u32,
    pub n_dust: u32,
    /// Time of the last strike (physical seconds).
    pub t_last: f64,
}

const RHO: f32 = 2500.0; // density of glass, kg/m^3
const A_REF: f32 = 25e-4; // reference fragment area: 5 cm x 5 cm
const MAX_FRAGS: usize = 12_000;
const MAX_DUST: usize = 8_000;

// Relative levels of the layers, set by comparing renders with recordings.
const L_RELEASE: f32 = 5.0;
const L_AIR: f32 = 1.0;
const L_LAND: f32 = 1.6;
const L_CRACK: f32 = 11.0;
const L_BODY: f32 = 0.8;
const L_THUD: f32 = 2.0;
const L_FLOOR: f32 = 12.0;
const L_CLICK: f32 = 3.0;
const L_DUST: f32 = 1.0;
/// Chips and splinters per ringing fragment at full "Fine debris".
const DUST_PER_FRAGMENT: f32 = 6.0;
/// How steeply radiation falls off below the coincidence frequency.
const RAD_SLOPE: f32 = 1.3;
/// Ring modes the whole scene may hold before shards get thinned out.
const MODE_BUDGET: f32 = 24_000.0;
/// Contact time of a fracture release relative to a glass-on-glass knock.
const SNAP: f32 = 0.35;
/// Speed (life-size m/s) above which a contact clicks at full strength.
const V_KNOCK: f32 = 2.5;
/// How long a contact rattles: the typical decay time of its force, seconds.
const ROUGH: f32 = 0.006;
/// Most contacts a single piece makes before it is taken to be at rest.
const MAX_BOUNCES: usize = 16;

#[derive(Clone, Copy)]
struct Frag {
    body: u32,
    s: f32,
    mass: f32,
    /// Loudness term: grows with the fragment's area.
    at: f32,
    /// Contact time against glass and against the floor.
    tc_g: f32,
    tc_f: f32,
    /// A cracked clump of tempered dice: crumbles when it lands.
    clump: bool,
    /// Where it ends up between the speakers.
    pan: f32,
    /// How firmly it lies once at rest. Most pieces end up flat on the floor,
    /// which stops their ring; some stay propped on an edge or on other glass
    /// and ring out. These are the last tinkles of a crash.
    rest: f32,
}

struct Builder {
    sc: Scene,
    mat: &'static Material,
    floor: &'static Floor,
    seed: u32,
    k: f32,
    l: f32,
    h: f32,
    fall: f32,
    g: f32,
    inten: f32,
    hard: f32,
    thud: f32,
    bounce: f32,
    debris: f32,
    dust: f32,
    /// Share of the pieces that hang on and drop later, and for how long.
    cascade: f32,
    cascade_t: f32,
    shimmer: f32,
    /// Contact-time multiplier from the brightness control.
    tc_mul: f32,
    f_top: f32,
    sigma_v: f32,
    v_stop: f32,
    spread: f32,
    p_gg: f32,
    floor_hard: f32,
    amp_w: f32,
    t_frac: f64,
    s_min: f32,
    s_max: f32,
    n_primary: usize,
    /// Share of each shard's modes that the scene can afford.
    mode_scale: f32,
    /// Click level of a piece of this thickness: thin glass is light and
    /// taps where thick glass knocks.
    click_h: f32,
    /// The first `n_ring` fragments are large enough to ring audibly.
    n_ring: usize,
    /// Chance that a contact right now lands on glass already down, for the
    /// piece being followed.
    pile: f32,
    frags: Vec<Frag>,
    zones: [u32; 3],
}

/// Build the scene. `f_top` is the highest physical frequency that can still
/// end up audible after slow motion and pitch shifts.
pub fn build(p: &Params, seed: u32, f_top: f32) -> Scene {
    let mat = &MATERIALS[(p[id::MATERIAL] as usize).min(MATERIALS.len() - 1)];
    let floor = &FLOORS[(p[id::FLOOR] as usize).min(FLOORS.len() - 1)];
    let k = p[id::SCALE];
    let l = p[id::SIZE] * k;
    let h = p[id::THICKNESS] * 1e-3 * k;
    let inten = p[id::INTENSITY];
    let sigma_v = (0.4 + 2.6 * inten) * k.sqrt();
    let area = mat.area_factor * l * l;
    // Chance that a piece lands on other glass instead of the floor: grows
    // with how densely the debris covers its landing zone.
    let cover = area / (PI * (0.35 * l + 0.25 * k + 0.2 * sigma_v).powi(2));
    let mut b = Builder {
        sc: Scene {
            bodies: Vec::new(),
            modes: Vec::new(),
            events: Vec::new(),
            n_fragments: 0,
            n_resonant: 0,
            n_dust: 0,
            t_last: 0.0,
        },
        mat,
        floor,
        seed,
        k,
        l,
        h,
        fall: p[id::FALL] * k,
        g: 9.81 * p[id::GRAVITY],
        inten,
        hard: p[id::HARDNESS],
        thud: p[id::THUD],
        bounce: p[id::BOUNCE],
        debris: p[id::DEBRIS],
        dust: p[id::DUST],
        cascade: p[id::CASCADE],
        cascade_t: p[id::CASCADE_TIME] * k.sqrt(),
        shimmer: p[id::SHIMMER],
        tc_mul: 2f32.powf(-1.5 * p[id::BRIGHTNESS]),
        f_top,
        sigma_v,
        v_stop: 0.22 * k.sqrt(),
        spread: 1.2 * l.max(k),
        p_gg: (0.06 + 0.45 * cover).min(0.55),
        floor_hard: (1e-4 / floor.tc).sqrt().clamp(0.15, 1.1),
        amp_w: 1.0,
        // The object fails sooner the harder it is hit.
        t_frac: (lerp(0.03, 0.0008, inten.powf(0.6)) * (l / 0.6).sqrt()) as f64,
        s_min: h,
        s_max: l,
        n_primary: 0,
        mode_scale: 1.0,
        click_h: (h / (0.004 * k)).sqrt().clamp(0.3, 1.5),
        n_ring: 0,
        pile: 0.0,
        frags: Vec::new(),
        zones: [0; 3],
    };
    b.floor_zones();
    b.impact();
    b.fragments();
    b.fine_debris();
    b.finish()
}

impl Builder {
    fn begin_body(&mut self) -> u32 {
        let i = self.sc.bodies.len() as u32;
        let m = self.sc.modes.len() as u32;
        self.sc.bodies.push(Body { m0: m, m1: m, e0: 0, e1: 0, f1: 0.0 });
        i
    }

    fn end_body(&mut self, b: u32, f1: f32) {
        let m = self.sc.modes.len() as u32;
        let body = &mut self.sc.bodies[b as usize];
        body.m1 = m;
        body.f1 = f1;
    }

    #[allow(clippy::too_many_arguments)]
    fn ev(&mut self, body: u32, t: f64, amp: f32, tc: f32, keep: f32, damp: f32, pan: f32, kind: u8) {
        self.sc.events.push(Event { t, body, amp, tc, keep, damp, pan, click: 1.0, rough: 0.0, kind });
    }

    /// How long the next contact rattles. No two are alike.
    fn rough(&self) -> f32 {
        let h = (self.sc.events.len() as u32).wrapping_mul(2_654_435_761) >> 16;
        ROUGH * self.k.sqrt() * (0.5 + 1.3 * h as f32 / 65_536.0)
    }

    /// A contact between pieces at full speed: a knock with its rattle.
    #[allow(clippy::too_many_arguments)]
    fn knock(&mut self, body: u32, t: f64, amp: f32, tc: f32, keep: f32, damp: f32, pan: f32, kind: u8) {
        let rough = self.rough();
        self.sc.events.push(Event { t, body, amp, tc, keep, damp, pan, click: 1.0, rough, kind });
    }

    /// A piece snapping free of the rest: abrupt, but not one clean impulse.
    fn snap(&mut self, body: u32, t: f64, amp: f32, tc: f32, damp: f32, pan: f32) {
        let rough = 0.3 * self.rough();
        self.sc.events.push(Event { t, body, amp, tc, keep: 1.0, damp, pan, click: 1.0, rough, kind: kind::RELEASE });
    }

    /// A contact at speed `vn` (life-size m/s): a knock with its rattle, whose
    /// noise is somewhat weaker against the ring when the contact is slow.
    #[allow(clippy::too_many_arguments)]
    fn hit(&mut self, body: u32, t: f64, amp: f32, tc: f32, keep: f32, damp: f32, pan: f32, kind: u8, vn: f32) {
        let click = (vn / V_KNOCK).min(1.0).powf(0.6);
        let rough = self.rough();
        self.sc.events.push(Event { t, body, amp, tc, keep, damp, pan, click, rough, kind });
    }

    // ---------------------------------------------------------------- floor

    /// Three patches of floor (left, centre, right), each a few low modes.
    fn floor_zones(&mut self) {
        let mut rng = Rng::stream(self.seed, 10, 0);
        for z in 0..3 {
            let b = self.begin_body();
            for &(f, q, gain) in self.floor.body {
                let f = f * rng.range(0.92, 1.08) / self.k.sqrt();
                self.sc.modes.push(Mode { f, tau: q / (PI * f), gain, harm: 0.0, flags: 0 });
            }
            self.end_body(b, 0.0);
            self.zones[z] = b;
        }
    }

    /// The floor's own thump under a landing piece, driven by its momentum.
    fn floor_hit(&mut self, t: f64, mass: f32, v: f32, tc: f32, pan: f32) {
        let z = (((pan + 1.0) * 1.5) as usize).min(2);
        let momentum = mass * v / self.k.powf(3.5);
        let level = momentum * self.floor.body_level * L_FLOOR * self.debris * self.amp_w;
        if level > 0.0 {
            self.ev(self.zones[z], t, level, tc, 1.0, f32::NAN, (z as f32 - 1.0) * 0.6, kind::FLOOR);
        }
    }

    // --------------------------------------------------------------- impact

    /// The blow, the object's own ring until it fails, and the fracture burst.
    fn impact(&mut self) {
        let mut rng = Rng::stream(self.seed, 1, 0);
        let mat = self.mat;
        let tc_s = lerp(3.5e-3, 0.12e-3, self.hard.powf(0.7)) * self.k * self.tc_mul;
        let area_n = mat.area_factor * (self.l / self.k).powi(2);
        let a_obj = (area_n / A_REF).sqrt();
        let blow = self.thud * (0.35 + 0.65 * self.inten) * L_THUD * a_obj;

        // 1. The low thump of the blow. An object smashed on the floor thumps
        //    the floor; otherwise the striker and whatever holds the glass.
        let dropped = self.fall < 0.02 * self.k && !mat.plate;
        if blow > 0.0 {
            if dropped {
                let level = 0.4 * blow * self.floor.body_level / 0.5;
                for z in 0..3 {
                    let w = if z == 1 { 1.0 } else { 0.5 };
                    self.ev(self.zones[z], 0.0, level * w, tc_s, 1.0, f32::NAN, (z as f32 - 1.0) * 0.6, kind::THUD);
                }
            } else {
                let b = self.begin_body();
                for &(f, q, gain) in &[(72.0f32, 4.0f32, 1.0f32), (128.0, 3.5, 0.7), (305.0, 3.0, 0.35)] {
                    let f = f * rng.range(0.8, 1.25) * (1.0 + 0.6 * self.hard) / self.k;
                    self.sc.modes.push(Mode { f, tau: q / (PI * f), gain, harm: 0.0, flags: 0 });
                }
                self.click_modes(&mut rng, tc_s, tc_s * 0.6, 0.5);
                self.end_body(b, 0.0);
                self.ev(b, 0.0, blow, tc_s, 1.0, f32::NAN, 0.0, kind::THUD);
            }
        }

        // 2. The intact object rings from the blow until it fails.
        let fb = mat.body_k * self.h / (self.l * self.l);
        let b = self.begin_body();
        let mut fs: Vec<f32> = Vec::new();
        if mat.plate {
            // Bending modes of a supported rectangular pane, f ~ m^2 + (a n)^2.
            let a2 = 1.33f32 * 1.33;
            let base = fb / (1.0 + a2);
            let mut all: Vec<f32> = Vec::new();
            for m in 1..=8 {
                for n in 1..=8 {
                    all.push(base * ((m * m) as f32 + a2 * (n * n) as f32));
                }
            }
            all.sort_by(|x, y| x.partial_cmp(y).unwrap());
            // A pane has hundreds of modes; keep a spread rather than the lowest few.
            for i in 0..mat.body_n {
                let j = ((i as f32).powf(1.35).round() as usize).min(all.len() - 1);
                fs.push(all[j]);
            }
        } else {
            for &r in mat.body_ratios.iter().take(mat.body_n) {
                fs.push(fb * r);
            }
        }
        for &f0 in &fs {
            let f = f0 * rng.range(0.97, 1.03);
            if f < self.f_top {
                self.sc.modes.push(Mode {
                    f,
                    tau: mat.body_q / (PI * f) / (1.0 + f / 6000.0),
                    gain: rng.range(0.5, 1.0) * (f / fb).powf(-0.15) * mat.body_level,
                    harm: (f / fb).round().max(1.0),
                    flags: M_RING,
                });
            }
        }
        if mat.cavity_level > 0.0 {
            let f = mat.cavity_k / self.l;
            self.sc.modes.push(Mode { f, tau: mat.cavity_q / (PI * f), gain: mat.cavity_level, harm: 0.0, flags: 0 });
        }
        self.end_body(b, fb);
        self.ev(b, 0.0, L_BODY * (0.5 + 0.8 * self.inten) * a_obj, tc_s, 1.0, 1.0, 0.0, kind::BODY);
        // Failure: most of the ring is lost and what remains is heavily damped.
        let keep = lerp(0.9, 0.04, self.inten.powf(0.6));
        let damp = 1.0 + 80.0 * self.inten.powf(1.5);
        self.ev(b, self.t_frac, 0.0, tc_s, keep, damp, 0.0, kind::CHOKE);

        // 3. The fracture itself: a burst of thousands of micro-cracks.
        let level = L_CRACK * mat.crack_level * (0.25 + self.inten) * a_obj;
        let n = ((300.0 + 2600.0 * self.inten) * mat.crack_level) as usize;
        self.crack_burst(&mut rng, self.t_frac * 0.5, n, mat.crack_tau * self.k, level, 0.0, 0.25);
        if mat.crackle_level > 0.0 {
            let n = (400.0 + 2600.0 * self.inten) as usize;
            let tau = mat.crackle_tau * self.k.sqrt();
            self.crack_burst(&mut rng, self.t_frac, n, tau, level * mat.crackle_level, 0.0, 0.4);
        }
    }

    /// A burst of `n` micro-crack ticks whose rate dies away over `tau`.
    /// Dense, they fuse into the noise of the crack; in slow motion they
    /// separate into a crackle.
    #[allow(clippy::too_many_arguments)]
    fn crack_burst(&mut self, rng: &mut Rng, t0: f64, n: usize, tau: f32, level: f32, pan: f32, spread: f32) {
        if n == 0 || level <= 0.0 {
            return;
        }
        let (lo, hi) = self.mat.crack_f;
        // Thicker glass cracks in bigger steps: lower, heavier ticks.
        let fs = (0.004 / self.h).sqrt().clamp(0.03, 1.25) / self.tc_mul.powf(0.4);
        let lo = lo * fs;
        // The crack is broadband far into ultrasound; that part only becomes
        // audible when the sound is slowed down.
        let hi = (hi * fs * 4.0).min(self.f_top * 0.95);
        if hi <= lo * 1.05 {
            return;
        }
        let nb = (n / 20).clamp(6, 96);
        let per = (n / nb).max(1);
        let amp = level / (n as f32).sqrt();
        for _ in 0..nb {
            let b = self.begin_body();
            for _ in 0..2 {
                let f = lo * (hi / lo).powf(rng.f());
                let q = rng.range(1.0, 2.6);
                self.sc.modes.push(Mode {
                    f,
                    tau: q / (PI * f),
                    gain: (f / lo).powf(-0.45),
                    harm: f,
                    flags: M_CLICK,
                });
            }
            self.end_body(b, 0.0);
            let bp = (pan + spread * rng.normal()).clamp(-1.0, 1.0);
            for _ in 0..per {
                let dt = if rng.f() < 0.2 { rng.exp(tau * 0.3) } else { rng.exp(tau) };
                // The crack slows as it runs out of stress: late ticks are
                // small ones, so the burst fades instead of thinning out.
                let late = 0.2 + 0.8 * (-dt / (1.5 * tau)).exp();
                let a = amp * late * (0.15 + 2.2 * rng.f().powi(3));
                let rough = 0.3 * self.rough();
                let t = t0 + dt as f64;
                self.sc.events.push(Event { t, body: b, amp: a, tc: 0.0, keep: 1.0, damp: f32::NAN, pan: bp, click: 1.0, rough, kind: kind::CRACK });
            }
        }
    }

    // ------------------------------------------------------------ fragments

    /// Bending modes of a flat shard of longest dimension `s`.
    ///
    /// The lowest mode of a free plate goes as thickness / length^2 (about
    /// 4 kHz for a 5 cm shard of 4 mm glass) and above it the modes are spread
    /// evenly at a spacing set by thickness / area. Returns (f1, area).
    fn shard_modes(&mut self, rng: &mut Rng, s: f32, aspect: f32, q_mult: f32) -> (f32, f32) {
        let mat = self.mat;
        let area = 0.7 * s * s / aspect;
        let shape = lerp(3400.0, 5400.0, ((aspect - 1.0) / 2.5).min(1.0)) * rng.range(0.85, 1.15);
        let f1 = shape * self.h / (s * s) * mat.stiff;
        if f1 >= self.f_top {
            return (f1, area);
        }
        let df = 3132.0 * self.h / area * mat.stiff;
        let n_exp = ((self.f_top - f1) / df).max(0.0) + 1.0;
        let cap = ((n_exp * self.mode_scale).ceil() as usize).clamp(6, 160);
        let n = (n_exp.ceil() as usize).min(cap);
        // Large shards have far more modes than we can afford; thin them out
        // with a spacing that grows geometrically, and let each kept mode
        // stand in for the ones it replaces.
        let r = if n_exp > cap as f32 { stride_ratio(n_exp, cap) } else { 1.0 };
        // Two reasons a mode can be hard to hear. Below `f_rad` the shard is
        // small against the wavelength. And below the coincidence frequency
        // `f_c` (about 3 kHz for 4 mm glass) bending waves travel slower than
        // sound, so the two faces of the plate cancel each other in the air.
        // The second is why breaking glass sounds bright rather than clangy.
        let f_rad = 343.0 / (PI * s);
        let f_c = 12.0 / self.h / mat.stiff;
        let q = mat.q * q_mult * rng.range(0.7, 1.3);
        // Pieces of a bottle or a glass are curved, which stiffens them and
        // lets them radiate lower down than a flat shard can.
        let slope = if mat.plate { RAD_SLOPE } else { 0.5 * RAD_SLOPE };
        let mut f = f1;
        let mut stride = 1.0f32;
        for j in 0..n {
            if f >= self.f_top {
                break;
            }
            let x = f / f_rad;
            let rad = x * x / (1.0 + x * x) * (f / f_c).min(1.0).powf(slope);
            let gain = rng.range(0.4, 1.0) * rad * stride.sqrt().min(6.0) * mat.ring_level;
            let tau = q / (PI * f);
            let harm = (f / f1).round().max(1.0);
            self.sc.modes.push(Mode { f, tau, gain, harm, flags: M_RING });
            // A near-degenerate twin: the two beat against each other.
            if j < 3 && rng.f() < 0.1 + 0.8 * self.shimmer {
                let det = 1.0 + rng.sign() * (0.002 + 0.012 * rng.f());
                self.sc.modes.push(Mode { f: f * det, tau, gain: gain * 0.8, harm, flags: M_RING });
            }
            f += df * rng.range(0.35, 1.65) * stride;
            stride *= r;
        }
        (f1, area)
    }

    /// The noise of a contact itself, apart from any ring: the piece knocked
    /// as a rigid lump, and whatever it lands on answering. Broad bands of
    /// noise near 1 / (2 x contact time), one for contacts with glass and one
    /// for contacts with the floor, and under them the duller body of the
    /// knock. Driven by the rattle of the contact these come out as a short
    /// rustle, not as a tick.
    fn click_modes(&mut self, rng: &mut Rng, tc_g: f32, tc_f: f32, level: f32) {
        for &(tc, lv, at) in &[(tc_g, 0.8f32, 1.0f32), (tc_f, 1.0, 1.0), (tc_f, 0.6, 0.22)] {
            let f_true = 0.5 / tc * rng.range(0.7, 1.4);
            // A click centred in ultrasound still has an audible skirt.
            let f_cap = self.f_top * rng.range(0.2, 0.7);
            let f = f_true.min(f_cap) * at;
            let q = rng.range(1.5, 3.6);
            let gain = level * lv * self.mat.click_level * (f / (f_true * at)).powf(0.3);
            self.sc.modes.push(Mode { f, tau: q / (PI * f), gain, harm: f_true * at, flags: M_CLICK });
        }
    }

    fn make_frag(&mut self, rng: &mut Rng, s: f32, aspect: f32, q_mult: f32) -> usize {
        let body = self.begin_body();
        let (f1, area) = self.shard_modes(rng, s, aspect, q_mult);
        let mass = RHO * self.h.min(s) * area;
        let tc_g = 55e-6 * (s / 0.05).sqrt() * (self.h / 0.004).sqrt() * self.tc_mul;
        let tc_f = self.floor.tc * (mass / 0.01).powf(0.33) * self.tc_mul;
        // Every mode of a shard takes about the same share of a blow: the
        // energy of the blow grows with the shard's area, and so does the
        // number of its modes. A large shard is louder because it has more
        // of them, and a piece too small to have any in the audible range
        // makes no ring at all. What it does make is the noise of the knock
        // itself, which grows with its size.
        let at = 1.0;
        let ct = (s / (0.05 * self.k)).min(1.5);
        self.click_modes(rng, tc_g, tc_f, L_CLICK * self.click_h * self.floor.click * ct / at);
        self.end_body(body, f1);
        let rest = if rng.f() < 0.2 { 0.15 } else { 1.0 };
        self.frags.push(Frag { body, s, mass, at, tc_g, tc_f, clump: q_mult < 0.5, pan: 0.0, rest });
        self.frags.len() - 1
    }

    /// Break the object into fragments and follow each one to rest.
    fn fragments(&mut self) {
        let mut rng = Rng::stream(self.seed, 2, 0);
        let mat = self.mat;
        let area_t = mat.area_factor * self.l * self.l;
        let (smin, smax, beta) = if mat.dice {
            (0.9 * self.h, self.h * lerp(3.2, 2.0, self.inten), 1.0)
        } else {
            let smax = self.l * lerp(mat.smax_lo, mat.smax_hi, self.inten.powf(0.8));
            ((self.h * mat.smin_h).min(smax * 0.3), smax, lerp(mat.beta_lo, mat.beta_hi, self.inten))
        };
        self.s_min = smin;
        self.s_max = smax;

        // Draw fragment sizes from a power law until the glass is used up.
        let mut sizes: Vec<(f32, f32, f32)> = Vec::new();
        let mut acc = 0.0f32;
        if mat.dice {
            // Some dice stay stuck together in cracked clumps.
            let clumps = area_t * 0.05;
            while acc < clumps && sizes.len() < 400 {
                let s = (self.h * rng.range(4.0, 18.0)).min(self.l * 0.3);
                let asp = rng.range(1.0, 1.8);
                acc += 0.7 * s * s / asp;
                sizes.push((s, asp, 0.12));
            }
        }
        while acc < area_t && sizes.len() < MAX_FRAGS {
            let s = rng.power_law(smin, smax, beta);
            let asp = if mat.dice { rng.range(1.0, 1.4) } else { 1.0 + 2.5 * rng.f().powi(2) };
            acc += 0.7 * s * s / asp;
            sizes.push((s, asp, 1.0));
        }
        // If the cap was hit, each fragment stands in for several.
        self.amp_w = (area_t / acc).max(1.0).sqrt();
        sizes.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        self.n_primary = sizes.len();
        // A shard has as many modes as its area allows. Count what the whole
        // scene would need and thin them out only if that is unaffordable.
        let mut want = 0.0f32;
        for &(s, asp, _) in &sizes {
            let f1 = 4000.0 * self.h / (s * s) * mat.stiff;
            if f1 < self.f_top {
                want += (self.f_top - f1) / (3132.0 * self.h / (0.7 * s * s / asp) * mat.stiff) + 1.0;
            }
        }
        self.mode_scale = (MODE_BUDGET / want.max(1.0)).min(1.0);

        let stay_p = lerp(mat.stay_lo, mat.stay_hi, self.inten);
        let sep = mat.sep_tau * self.k.sqrt() * (0.6 + 0.8 * (1.0 - self.inten));
        let tau_air = 0.10 * self.k.sqrt();
        // Hanging glass comes down in drops: a big shard lets go and takes the
        // small pieces around it along. (Sizes are sorted, so the big shards
        // come first and set the times.) Each drop is a small crash of its
        // own, which is what the end of a real break is made of.
        let mut drops: Vec<f64> = Vec::new();
        for (i, &(s, asp, qm)) in sizes.iter().enumerate() {
            let mut r = Rng::stream(self.seed, 3, i as u32);
            let fi = self.make_frag(&mut r, s, asp, qm);
            // Where on the object the piece comes from.
            let x0 = (r.normal() * 0.2).clamp(-0.6, 0.6);
            self.frags[fi].pan = x0;
            let fr = self.frags[fi];
            if self.sc.bodies[fr.body as usize].f1 < self.f_top {
                self.n_ring = fi + 1;
            }
            self.pile = 0.0;
            // Pieces snap apart over a few tens of milliseconds, big ones last.
            // Most snap free at once; the rest work loose over a longer moment.
            let slow = if r.f() < 0.4 { 4.0 } else { 1.0 };
            // (Two waits in a row: the rate builds up and then dies away.)
            let wait = 0.5 * sep * slow * (0.4 + 0.9 * s / smax);
            let t_rel = self.t_frac + (r.exp(wait) + r.exp(wait)) as f64;
            let rel = L_RELEASE * mat.release_level * (0.35 + 1.4 * self.inten) * r.range(0.3, 1.0) * fr.at * self.amp_w;
            // A fracture snapping through is far more abrupt than a knock.
            let tc_snap = fr.tc_g * SNAP;
            if r.f() < stay_p {
                // Held in the frame or by the interlayer: a short, damped ring.
                self.snap(fr.body, t_rel, rel, tc_snap, 5.0, x0);
                if r.f() < mat.late {
                    // ...and some of those drop out a moment later.
                    let delay = self.drop_delay(&mut r, &mut drops, false);
                    let t2 = t_rel + delay;
                    self.pile = self.pile_at(delay);
                    self.snap(fr.body, t2, rel * 0.3, tc_snap, 1.0, x0);
                    self.fall_and_land(fi, &mut r, t2, x0, 0.15);
                }
            } else if r.f() < (self.cascade * (0.25 + 2.0 * (s / smax).min(1.0))).min(0.95) {
                // Cracked but still hanging (it is mostly the big shards that
                // hang): a short, damped ring now...
                self.snap(fr.body, t_rel, rel, tc_snap, 5.0, x0);
                // ...then it works loose, scrapes past its neighbours and drops.
                let big = if mat.dice { fr.clump } else { s > 0.3 * smax };
                let delay = self.drop_delay(&mut r, &mut drops, big);
                let t2 = t_rel + delay;
                self.pile = self.pile_at(delay);
                self.snap(fr.body, t2, rel * 0.3, tc_snap, 1.0, x0);
                for _ in 0..r.poisson(1.0) {
                    let t = t2 + r.exp(0.3 * tau_air) as f64;
                    let a = rel * 0.3 * L_AIR * r.range(0.3, 1.0);
                    self.knock(fr.body, t, a, fr.tc_g, 0.85, f32::NAN, x0, kind::AIR);
                }
                self.fall_and_land(fi, &mut r, t2, x0, 0.15);
            } else {
                self.snap(fr.body, t_rel, rel, tc_snap, mat.crowd, x0);
                // Pieces grinding and clashing as the object comes apart.
                for _ in 0..r.poisson(0.8 + 2.2 * self.inten) {
                    let t = t_rel + r.exp(tau_air) as f64;
                    let a = rel * L_AIR * r.range(0.3, 1.0);
                    self.knock(fr.body, t, a, fr.tc_g, 0.85, f32::NAN, x0, kind::AIR);
                }
                self.fall_and_land(fi, &mut r, t_rel, x0, 1.0);
            }
        }
    }

    /// How long a hanging piece waits before it drops. Most go early and the
    /// rate thins out steadily until the cascade time is up; there are no
    /// stragglers after that.
    fn cascade_delay(&self, r: &mut Rng) -> f64 {
        let u = r.f();
        (0.04 * self.k.sqrt() + self.cascade_t * u * u) as f64
    }

    /// Hanging glass drops straight down onto what fell before it, so the
    /// later a piece comes, the likelier it lands on glass.
    fn pile_at(&self, delay: f64) -> f32 {
        0.2 + 0.65 * (delay as f32 / self.cascade_t.max(1e-3)).clamp(0.0, 1.0).sqrt()
    }

    /// When a hanging piece comes down. A big shard picks its own moment and
    /// starts a drop; a small piece leaves with one of those, so that it is
    /// heard as part of a fall of glass and not as a stray tick.
    fn drop_delay(&self, r: &mut Rng, drops: &mut Vec<f64>, big: bool) -> f64 {
        if big || drops.is_empty() {
            let d = self.cascade_delay(r);
            if drops.len() < 4096 {
                drops.push(d);
            }
            d
        } else {
            drops[r.below(drops.len())] + r.exp(0.02 * self.k.sqrt()) as f64
        }
    }

    /// A chip or splinter: a body that can only click.
    /// Returns (body, loudness, contact time on glass, contact time on the floor).
    fn make_chip(&mut self, r: &mut Rng) -> (u32, f32, f32, f32) {
        let s = if self.mat.dice { self.h * r.range(0.15, 0.6) } else { self.s_min * r.range(0.12, 0.7) };
        let area = 0.7 * s * s;
        let mass = RHO * area * self.h.min(s);
        let tc_g = 55e-6 * (s / 0.05).sqrt() * (self.h / 0.004).sqrt() * self.tc_mul;
        let tc_f = self.floor.tc * (mass / 0.01).powf(0.33) * self.tc_mul;
        let b = self.begin_body();
        self.click_modes(r, tc_g, tc_f, L_CLICK * self.click_h * self.floor.click);
        self.end_body(b, 0.0);
        let at = (s / (0.05 * self.k)) * self.amp_w * L_DUST;
        (b, at, tc_g, tc_f)
    }

    /// Ballistic flight from release to the floor.
    fn fall_and_land(&mut self, fi: usize, r: &mut Rng, t0: f64, x0: f32, v_scale: f32) {
        if self.debris <= 0.001 {
            return;
        }
        let y0 = self.fall + r.f() * self.mat.vert * self.l;
        // Something smashed on the floor scatters outwards, not upwards: its
        // pieces skid away low and are all down within a moment.
        let vy = if self.fall < 0.02 * self.k {
            0.35 * r.normal().abs() * self.sigma_v * v_scale
        } else {
            (0.2 + r.normal()) * self.sigma_v * v_scale
        };
        let vx = r.normal() * self.sigma_v * 0.8 * v_scale;
        let v_imp = (vy * vy + 2.0 * self.g * y0).sqrt();
        let t_fl = (vy + v_imp) / self.g;
        let pan = (x0 + vx * t_fl / self.spread).clamp(-1.0, 1.0);
        self.frags[fi].pan = pan;
        self.land(fi, r, t0 + t_fl as f64, v_imp, pan, 0);
    }

    /// First contact with the floor. Big pieces landing fast break again.
    fn land(&mut self, fi: usize, r: &mut Rng, t: f64, v: f32, pan: f32, depth: u32) {
        let fr = self.frags[fi];
        let vn = v / self.k.sqrt();
        let amp = vn * fr.at * self.floor.gain * self.debris * L_LAND * self.amp_w;
        if fr.clump {
            // A clump of tempered dice crumbles into a spray of ticks. The
            // blow goes into breaking it up, not into making it ring.
            self.knock(fr.body, t, amp * 0.4, fr.tc_f, 0.4, 14.0, pan, kind::LAND);
            self.floor_hit(t, fr.mass, v, fr.tc_f, pan);
            let n = (30.0 + 90.0 * fr.at).min(400.0) as usize;
            let level = 0.6 * L_CRACK * fr.at.sqrt() * (vn / 4.4).min(1.5) * self.debris;
            self.crack_burst(r, t, n, 0.012 * self.k.sqrt(), level, pan, 0.06);
            return;
        }
        if depth < 2 && fr.s > self.s_min * 2.5 {
            let p = ((fr.s / (0.09 * self.k)) * (vn / 4.4).powf(1.5) * self.mat.brittle * self.floor_hard - 0.2)
                .clamp(0.0, 0.9);
            if r.f() < p {
                // Most of the blow goes into breaking the piece, not ringing it.
                self.knock(fr.body, t, amp * 0.4, fr.tc_f, 0.5, 12.0, pan, kind::LAND);
                self.floor_hit(t, fr.mass, v, fr.tc_f, pan);
                let n = (20.0 + 60.0 * fr.at).min(260.0) as usize;
                let level = 0.5 * L_CRACK * fr.at.sqrt() * (vn / 4.4).min(1.5) * self.debris;
                self.crack_burst(r, t, n, 0.002 * self.k, level, pan, 0.05);
                let n_child = (2 + r.poisson(1.2 + 1.5 * p)).min(7);
                for _ in 0..n_child {
                    let s = (fr.s * r.range(0.22, 0.62)).max(self.s_min);
                    let asp = 1.0 + 2.0 * r.f().powi(2);
                    let ci = self.make_frag(r, s, asp, 1.0);
                    let c = self.frags[ci];
                    let tr = t + r.exp(0.002 * self.k.sqrt()) as f64;
                    let a = L_RELEASE * 0.4 * (vn / 4.4).min(1.5) * r.range(0.3, 1.0) * c.at * self.debris * self.amp_w;
                    self.snap(c.body, tr, a, c.tc_g * SNAP, 1.0, pan);
                    let vc = v * self.floor.e * r.range(0.4, 1.2);
                    let tn = tr + (2.0 * vc / self.g * r.range(0.3, 1.0)) as f64;
                    let cp = (pan + 0.08 * r.normal()).clamp(-1.0, 1.0);
                    self.frags[ci].pan = cp;
                    self.bounces(ci, r, tn, vc, cp, false);
                }
                // The break throws off splinters that patter down around it.
                let room = (MAX_DUST as u32).saturating_sub(self.sc.n_dust) as usize;
                let n_chip = ((self.dust * 24.0 * fr.at) as usize).min(48).min(room);
                for _ in 0..n_chip {
                    let (b, at, tc_g, tc_f) = self.make_chip(r);
                    let tr = t + r.exp(0.003 * self.k.sqrt()) as f64;
                    let a0 = L_RELEASE * 0.3 * (vn / 4.4).min(1.5) * r.range(0.3, 1.0) * at * self.debris;
                    self.snap(b, tr, a0, tc_g, f32::NAN, pan);
                    let vc = v * r.range(0.1, 0.5);
                    let tl = tr + (2.0 * vc / self.g * r.range(0.2, 1.0)) as f64;
                    let cp = (pan + 0.1 * r.normal()).clamp(-1.0, 1.0);
                    let vcn = vc / self.k.sqrt();
                    let a = vcn * at * self.floor.gain * self.debris * L_LAND;
                    self.hit(b, tl, a, tc_f, 1.0, f32::NAN, cp, kind::BOUNCE, vcn);
                    // Half of them come down on glass and make it ring.
                    if self.n_ring > 0 && r.f() < 0.5 {
                        let o = self.frags[r.below(self.n_ring)];
                        let ak = 0.6 * vcn * at.min(o.at) * self.debris * L_LAND * r.range(0.4, 1.0);
                        let d = (self.floor.rest_damp * 0.5 * o.rest).max(1.0);
                        self.hit(o.body, tl, ak, tc_g * 1.4, 0.9, d, o.pan, kind::BOUNCE, vcn);
                    }
                }
                self.sc.n_dust += n_chip as u32;
                return;
            }
        }
        self.bounces(fi, r, t, v, pan, true);
    }

    /// A piece bouncing to rest. It rings freely in the air; every contact
    /// absorbs part of that ring and adds a new strike. Shards are irregular,
    /// so each bounce keeps a different share of the speed.
    fn bounces(&mut self, fi: usize, r: &mut Rng, t: f64, v: f32, pan: f32, first_is_landing: bool) {
        let fr = self.frags[fi];
        let (mut t, mut v, mut pan) = (t, v, pan);
        let mut first_amp = 0.0;
        let propped = fr.rest;
        for n in 0..MAX_BOUNCES {
            let vn = v / self.k.sqrt();
            // By its second contact the rest of the glass is down as well.
            let p_glass = if n == 0 { self.p_gg } else { (2.0 * self.p_gg).min(0.85) };
            let on_glass = r.f() < p_glass.max(self.pile);
            let tc = if on_glass { fr.tc_g * 1.4 } else { fr.tc_f * (vn / 3.0).max(0.05).powf(-0.2) };
            // Small pieces skip about; big flat ones slap down and stay.
            let size = lerp(1.25, 0.6, ((fr.s / self.k - 0.02) / 0.12).clamp(0.0, 1.0));
            // Loose glass underneath takes the spring out of a landing.
            let lively = self.floor.e * (0.3 + 1.4 * self.bounce) * size * if on_glass { 0.8 } else { 1.0 };
            let e = (lively * r.range(0.45, 1.0)).min(0.9);
            let v_next = v * e;
            let last = v_next < self.v_stop || n == MAX_BOUNCES - 1;
            let amp = vn * fr.at * self.floor.gain * self.debris * L_LAND * self.amp_w;
            if n == 0 {
                first_amp = amp;
            }
            let keep = if on_glass { 0.75 } else { self.floor.keep };
            let rest = (self.floor.rest_damp * propped * if on_glass { 0.5 } else { 1.0 }).max(1.0);
            let kd = if n == 0 && first_is_landing { kind::LAND } else { kind::BOUNCE };
            // Loose glass gives under a landing; it does not knock like bare floor.
            let vk = if on_glass { 0.6 * vn } else { vn };
            self.hit(fr.body, t, amp, tc, keep, if last { rest } else { 1.0 }, pan, kd, vk);
            self.floor_hit(t, fr.mass * if on_glass { 0.3 } else { 1.0 }, v, tc, pan);
            let lim = self.n_ring.min(fi);
            if on_glass && lim > 0 {
                // The pieces underneath get knocked too. Lying on the floor
                // and struck by late arrivals, it is these that tinkle.
                for _ in 0..1 + r.poisson(1.2) {
                    let o = self.frags[r.below(lim)];
                    let a = 0.5 * vn * fr.at.min(o.at) * self.debris * L_LAND * self.amp_w * r.range(0.4, 1.0);
                    let dt = r.exp(0.004 * self.k.sqrt()) as f64;
                    let d = (self.floor.rest_damp * 0.5 * o.rest).max(1.0);
                    self.hit(o.body, t + dt, a, fr.tc_g * 1.4, 0.9, d, o.pan, kind::BOUNCE, vn);
                }
            }
            // No piece lands cleanly. A corner touches, the piece turns over
            // and the next corner comes down, quicker and quieter each time: a
            // short clatter, not a single tick.
            let mut t_slap = 0.0f32;
            let flat = (fr.s / (8.0 * self.h)).min(1.0);
            // (A piece too small to ring has its rattle in the contact itself.)
            let rings = self.sc.bodies[fr.body as usize].f1 < self.f_top;
            let n_clat = if rings { r.poisson(0.8 + 2.7 * flat).min(8) } else { r.poisson(0.5).min(1) };
            let mut dt = fr.s.max(2.0 * self.h) / v.max(0.3 * self.k.sqrt()) * r.range(0.4, 1.5);
            let shrink = r.range(0.55, 0.85);
            let mut fade = 1.0f32;
            for _ in 0..n_clat {
                t_slap += dt;
                dt *= shrink;
                fade *= r.range(0.55, 0.9);
                let d = if last { rest } else { 1.0 };
                self.hit(fr.body, t + t_slap as f64, amp * fade, tc, keep.sqrt(), d, pan, kind::BOUNCE, vk * fade);
            }
            if last {
                self.settle(&fr, r, t + t_slap as f64, amp, first_amp, tc, rest, pan);
                break;
            }
            t += (t_slap.max(2.0 * v_next / self.g * r.range(0.6, 1.0))) as f64;
            v = v_next;
            pan = (pan + 0.03 * r.normal()).clamp(-1.0, 1.0);
        }
    }

    /// What a piece does after its last bounce.
    #[allow(clippy::too_many_arguments)]
    fn settle(&mut self, fr: &Frag, r: &mut Rng, t: f64, amp: f32, first_amp: f32, tc: f32, rest: f32, pan: f32) {
        // A flat piece rocks to rest in an accelerating rattle, like a coin.
        if fr.s > 3.0 * self.h && r.f() < 0.45 {
            let n = 4 + r.below(7);
            let size = (fr.s / (0.05 * self.k)).sqrt().clamp(0.5, 3.0);
            let mut dt = r.range(0.012, 0.035) * size * self.k.sqrt() / (self.g / 9.81).sqrt();
            let rho = r.range(0.62, 0.82);
            let mut a = amp * 0.35;
            let mut tt = t;
            for _ in 0..n {
                tt += dt as f64;
                self.hit(fr.body, tt, a, tc, 0.7, rest * 0.5, pan, kind::SETTLE, 0.3 * V_KNOCK);
                dt *= rho;
                a *= 0.8;
            }
            self.ev(fr.body, tt + dt as f64, 0.0, tc, 0.6, rest, pan, kind::CHOKE);
        }
        // It may skid, scratching the floor in a fast train of small ticks.
        if r.f() < self.floor.skid {
            let n = 8 + r.below(30);
            let mut dt = r.range(0.0015, 0.004) * self.k.sqrt();
            let mut a = first_amp * r.range(0.04, 0.10);
            let mut tt = t;
            for _ in 0..n {
                tt += r.exp(dt) as f64;
                self.hit(fr.body, tt, a, tc * 0.6, 1.0, rest * 0.4, pan, kind::SETTLE, 0.3 * V_KNOCK);
                dt *= 1.07;
                a *= 0.93;
            }
        }
        // And now and then a piece that still rings shifts a little later.
        if self.sc.bodies[fr.body as usize].f1 < self.f_top && r.f() < 0.10 {
            let u = r.f();
            let tt = t + ((0.05 + 0.5 * u * u) * self.k.sqrt()) as f64;
            self.hit(fr.body, tt, first_amp * r.range(0.06, 0.18), tc, 0.8, rest, pan, kind::SETTLE, 0.3 * V_KNOCK);
        }
    }

    // ---------------------------------------------------------- fine debris

    /// Chips and splinters too small to ring in the audible range: each is
    /// only a click when it snaps off and another when it lands. Together
    /// they are the hiss and sizzle between the distinct pieces.
    fn fine_debris(&mut self) {
        if self.dust <= 0.0 {
            return;
        }
        let mat = self.mat;
        let n_frag = self.n_primary as f32;
        let want = self.dust * DUST_PER_FRAGMENT * n_frag.powf(0.9) * (0.3 + self.inten);
        let n = (want as usize).min(MAX_DUST);
        // If the cap was hit, each chip stands in for several.
        let w = (want / n.max(1) as f32).max(1.0).sqrt();
        let stay_p = lerp(mat.stay_lo, mat.stay_hi, self.inten);
        let sep = mat.sep_tau * self.k.sqrt() * (0.6 + 0.8 * (1.0 - self.inten));
        for i in 0..n {
            let mut r = Rng::stream(self.seed, 5, i as u32);
            let (b, at, tc_g, tc_f) = self.make_chip(&mut r);
            let at = at * w;
            let x0 = (r.normal() * 0.25).clamp(-0.7, 0.7);
            let t_rel = self.t_frac + (r.exp(sep * 0.4) + r.exp(sep * 0.4)) as f64;
            let rel = L_RELEASE * mat.release_level * 0.6 * (0.35 + 1.4 * self.inten) * r.range(0.3, 1.0) * at;
            self.snap(b, t_rel, rel, tc_g, f32::NAN, x0);
            if self.debris <= 0.001 || r.f() < stay_p {
                continue;
            }
            let y0 = self.fall + r.f() * mat.vert * self.l;
            let vy = if self.fall < 0.02 * self.k {
                0.35 * r.normal().abs() * self.sigma_v
            } else {
                (0.2 + r.normal()) * self.sigma_v
            };
            let vx = r.normal() * self.sigma_v * 0.9;
            let v_imp = (vy * vy + 2.0 * self.g * y0).sqrt();
            let t_fl = (vy + v_imp) / self.g;
            let pan = (x0 + vx * t_fl / self.spread).clamp(-1.0, 1.0);
            let vn = v_imp / self.k.sqrt();
            let a = vn * at * self.floor.gain * self.debris * L_LAND;
            let t_land = t_rel + t_fl as f64;
            self.hit(b, t_land, a, tc_f, 1.0, f32::NAN, pan, kind::LAND, vn);
            // Chips skip once or twice before they lie still.
            let e = (self.floor.e * (0.3 + 1.4 * self.bounce)).min(0.85);
            let (mut v, mut tt, mut aa) = (v_imp, t_land, a);
            for _ in 0..2 {
                let ee = e * r.range(0.4, 1.0);
                v *= ee;
                if v < self.v_stop {
                    break;
                }
                tt += (2.0 * v / self.g) as f64;
                aa *= ee;
                self.hit(b, tt, aa, tc_f, 1.0, f32::NAN, pan, kind::BOUNCE, v / self.k.sqrt());
            }
        }
        self.sc.n_dust += n as u32;
    }

    // --------------------------------------------------------------- finish

    fn finish(mut self) -> Scene {
        let sc = &mut self.sc;
        sc.n_fragments = self.frags.len() as u32;
        sc.n_resonant = self.frags.iter().filter(|f| sc.bodies[f.body as usize].f1 < self.f_top).count() as u32;
        sc.events.sort_by(|a, b| {
            a.body.cmp(&b.body).then(a.t.partial_cmp(&b.t).unwrap_or(core::cmp::Ordering::Equal))
        });
        let n = sc.events.len();
        let mut i = 0;
        let mut t_last = 0.0f64;
        while i < n {
            let b = sc.events[i].body;
            let mut j = i;
            while j < n && sc.events[j].body == b {
                if sc.events[j].t > t_last {
                    t_last = sc.events[j].t;
                }
                j += 1;
            }
            let body = &mut sc.bodies[b as usize];
            body.e0 = i as u32;
            body.e1 = j as u32;
            i = j;
        }
        sc.t_last = t_last;
        self.sc
    }
}

/// Ratio r such that `cap` modes with spacings 1, r, r^2, ... cover the same
/// span as `n_exp` evenly spaced modes.
fn stride_ratio(n_exp: f32, cap: usize) -> f32 {
    let terms = cap.saturating_sub(1).max(1) as i32;
    let (mut lo, mut hi) = (1.0f32, 4.0f32);
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        let mut sum = 0.0;
        let mut p = 1.0;
        for _ in 0..terms {
            sum += p;
            p *= mid;
        }
        if sum < n_exp {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

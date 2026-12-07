//! Layer 3: Persistent Modal Shards & 3D Rigid-Body Bounce / Avalanche Physics.
//! Calibrated to empirical measurements:
//! - Isolated shard modes median ~5.8 kHz (p10=1.8k, p90=14.5k), Q~231, T60 ~ f^-0.38
//! - Inharmonic ratios f2/f1 ~ 1.51x, f3/f1 ~ 2.22x, f4/f1 ~ 3.09x + split doublets (1.03-1.14x)
//! - Persistent modal frequencies across repeated bounces of the same physical shard.

use super::dsp::{pan_gains, Biquad, StereoBuffer};
use super::params::GlassParams;
use super::rng::Rng;

const MODES_PER_SHARD: usize = 6;

struct Shard {
    rel_size: f32, // 0.08 (tiny splinter) .. 1.0 (large chunk)
    freqs: [f32; MODES_PER_SHARD],
    base_weights: [f32; MODES_PER_SHARD],
    t60s: [f32; MODES_PER_SHARD],
    pan: f32,
    pan_vel: f32,
}

/// Gently quantizes frequency toward a luminous D-Lydian/Maj9 pentatonic lattice when harmonicity > 0.35.
fn apply_harmonic_quantize(freq: f32, harmonicity: f32) -> f32 {
    if harmonicity <= 0.30 || freq < 35.0 {
        return freq;
    }
    // Semitones relative to D (MIDI note % 12: D=2, E=4, F#=6, A=9, B=11, C#=1)
    const SCALE: [f32; 6] = [1.0, 2.0, 4.0, 6.0, 9.0, 11.0];
    let midi = 69.0 + 12.0 * (freq / 440.0).log2();
    let octave = (midi / 12.0).floor();

    let mut best_midi = midi;
    let mut best_dist = 999.0f32;
    for oct_off in -1..=1 {
        for &s in &SCALE {
            let cand = (octave + oct_off as f32) * 12.0 + s;
            let d = (cand - midi).abs();
            if d < best_dist {
                best_dist = d;
                best_midi = cand;
            }
        }
    }
    let target_f = 440.0 * 2.0f32.powf((best_midi - 69.0) / 12.0);
    let blend = ((harmonicity - 0.30) / 0.65).clamp(0.0, 1.0);
    let smooth = blend * blend * (3.0 - 2.0 * blend);
    freq * (target_f / freq).powf(smooth)
}

fn spawn_shard(p: &GlassParams, rng: &mut Rng, global_pitch: f32, q_mat: f32) -> Shard {
    // Blend power-law jagged shard distribution with uniform tempered-glass pebbles
    let jagged_size = 0.11 + 0.89 * rng.f32().powf(2.25);
    let pebble_size = (0.24 + rng.normal() * 0.045).clamp(0.14, 0.42);
    let rel_size = jagged_size * (1.0 - p.temper_uniformity) + pebble_size * p.temper_uniformity;

    // Fundamental scales inversely with shard linear dimension:
    // Calibrated so realistic glass shard modes peak in 4.5-12 kHz (median ~5.8 kHz):
    // Large chunk (1.0) -> ~1450 Hz, medium (0.4) -> ~3300 Hz, splinter (0.15) -> ~7900 Hz.
    // Even for colossal panes (size > 0.6), small splinters keep higher overtones at pitch_coupling=0,
    // while cranking Pitch Drop pulls the entire spectrum deep into sub-bass territory!
    let small_exp = 0.65 + 0.35 * (p.pitch_coupling / 1.5).min(1.0);
    let shard_pitch = if rel_size < 0.30 {
        global_pitch.powf(small_exp)
    } else {
        global_pitch
    };
    let raw_f1 = (1450.0 / rel_size.powf(0.88)) * shard_pitch * rng.range(0.86, 1.15);
    let f1 = apply_harmonic_quantize(raw_f1, p.harmonicity).clamp(24.0, 16000.0);

    // Calibrated inharmonic glass ratios vs. pure harmonic/crystalline ratios
    let inharm_base = [1.0f32, 1.51, 2.22, 3.09, 4.28, 5.65];
    let harm_base = [1.0f32, 1.50, 2.00, 3.00, 4.00, 5.00];

    let mut freqs = [0.0f32; MODES_PER_SHARD];
    let mut base_weights = [0.0f32; MODES_PER_SHARD];
    let mut t60s = [0.0f32; MODES_PER_SHARD];

    // Broken polygon symmetry creates split doublets (1.03-1.14x) in ~45% of real glass shards
    let has_doublet = p.harmonicity < 0.6 && rng.f32() < 0.48;
    let doublet_slot = if rng.f32() < 0.6 { 1 } else { 2 };

    for m in 0..MODES_PER_SHARD {
        let jitter = rng.range(0.87, 1.14);
        let inharm_r = if m == 0 { 1.0 } else { inharm_base[m] * jitter };
        let harm_r = harm_base[m];
        let ratio = if has_doublet && m == doublet_slot {
            let parent = freqs[m - 1] / f1.max(1.0);
            let dbl = parent * rng.range(1.03, 1.14);
            dbl * (1.0 - p.harmonicity) + harm_r * p.harmonicity
        } else {
            inharm_r * (1.0 - p.harmonicity) + harm_r * p.harmonicity
        };

        let fm = (f1 * ratio).clamp(24.0, 21500.0);
        freqs[m] = fm;

        // Higher modes carry bright crystalline presence (4-14 kHz band dominates real glass tails!)
        let mode_profile = match m {
            0 => 0.68,
            1 => 1.00,
            2 => 0.96,
            3 => 0.80,
            4 => 0.62,
            _ => 0.44,
        };
        base_weights[m] = mode_profile * rng.range(0.65, 1.35);

        // Frequency-dependent viscoelastic + radiation damping: T60(f) ~ f^-0.38
        // Calibrated to empirical dry-equivalent glass damping (at 5 kHz: ~210ms, at 1 kHz: ~385ms)
        let f_ref = (4500.0 / fm.max(180.0)).powf(0.38);
        let size_decay = rel_size.powf(0.22);
        let base_t60 = 0.21 * f_ref * size_decay * q_mat * p.decay_scale;
        t60s[m] = base_t60.clamp(0.018, 3.6);
    }

    let pan = rng.range(-0.95, 0.95);
    let pan_vel = rng.range(-0.22, 0.22);

    Shard {
        rel_size,
        freqs,
        base_weights,
        t60s,
        pan,
        pan_vel,
    }
}

/// Excites a persistent shard's fixed modal bank at `hit_sample` with surface-colored impulse.
#[allow(clippy::too_many_arguments)]
fn excite_shard(
    buf: &mut StereoBuffer,
    shard: &Shard,
    hit_sample: usize,
    energy: f32,
    pan: f32,
    surface_hardness: f32,
    brightness: f32,
    stereo_width: f32,
    rng: &mut Rng,
) {
    if hit_sample >= buf.len() || energy < 1e-4 {
        return;
    }
    let sr = buf.sr;
    let (gl, gr) = pan_gains(pan, stereo_width);

    // Surface hardness controls high-frequency rolloff & contact attack time
    // Concrete/tile (1.0): bright up to 20kHz, 0.10ms attack; Carpet (0.0): muffled >2.2kHz, 1.4ms attack
    let surf_cutoff = 1800.0 + 18500.0 * surface_hardness.powf(1.35);
    let atk_ms = 1.35 - 1.23 * surface_hardness;
    let bright_tilt = 0.55 + 0.95 * brightness;

    // 3A. Micro-contact click transient (gives physical "tink/clack" bite on floor/shard contact)
    let click_amp = energy * (0.14 + 0.34 * surface_hardness) * (0.65 + 0.5 * shard.rel_size);
    if click_amp > 5e-4 {
        let click_len = ((0.0005 + 0.0014 * (1.0 - surface_hardness)) * sr) as usize;
        let click_f = (shard.freqs[1] * 1.15).clamp(400.0, surf_cutoff.min(sr * 0.44));
        let mut bp = Biquad::bandpass(sr, click_f, 1.4);
        for k in 0..click_len.clamp(8, 128) {
            let u = k as f32 / click_len.max(1) as f32;
            let env = (-7.5 * u).exp();
            let v = bp.process(rng.bipolar()) * env * click_amp;
            buf.add_sample(hit_sample + k, v * gl, v * gr);
        }
    }

    // 3B. Persistent Modal Excitation (fixed frequencies, slight per-bounce orientation variation)
    for m in 0..MODES_PER_SHARD {
        let f = shard.freqs[m];
        if f > sr * 0.46 {
            continue;
        }
        // Soft surface low-pass attenuation for modes above surf_cutoff
        let surf_atten = if f > surf_cutoff {
            (surf_cutoff / f).powf(1.6)
        } else {
            1.0
        };
        // Brightness tilt above 3 kHz
        let bright_atten = if f > 3000.0 {
            1.0 + (bright_tilt - 1.0) * ((f - 3000.0) / 10000.0).min(1.0)
        } else {
            1.0
        };
        // Random impact point on shard excites modes slightly differently each bounce
        let orient_var = rng.range(0.50, 1.38);
        let mode_amp = energy * shard.base_weights[m] * orient_var * surf_atten * bright_atten * 0.36;

        // Soft carpet also slightly increases damping on resting contact
        let t60 = shard.t60s[m] * (0.45 + 0.55 * surface_hardness);
        buf.add_damped_mode(
            hit_sample,
            f,
            mode_amp,
            t60,
            rng.range(0.0, 6.28318),
            atk_ms,
            gl,
            gr,
        );
    }
}

pub fn render_shards(buf: &mut StereoBuffer, t0: usize, p: &GlassParams, rng: &mut Rng) {
    let sr = buf.sr;
    let n_shards = p.shard_count.round() as usize;
    let global_pitch = p.global_pitch_factor();
    let q_mat = p.material_q_factor();
    let stretch = p.time_stretch();

    // Normalize overall gain by sqrt(n_shards) so 20 shards and 300 shards stay well-balanced
    let pop_norm = 1.0 / (n_shards as f32 / 55.0).powf(0.45).max(0.65);
    let g_eff = 9.81 * p.gravity;
    let t0_sec = t0 as f32 / sr;
    let max_t_sec = p.max_duration - 0.04;

    // Cascade spread: window panes release shards over 0.1..1.5s; bottles release almost all at once
    let cascade_window = (0.015 + 1.85 * p.cascade_spread.powf(1.35)) * stretch;

    for i in 0..n_shards {
        let shard = spawn_shard(p, rng, global_pitch, q_mat);

        // 1. Release delay from parent glass body
        // ~30% detach immediately in the shockwave; remaining 70% follow cascade_spread
        let release_delay = if i % 3 == 0 || p.cascade_spread < 0.03 {
            rng.f32().powf(2.0) * (0.025 + 0.08 * p.cascade_spread) * stretch
        } else {
            rng.f32().powf(1.35) * cascade_window
        };
        let t_release = t0_sec + release_delay;
        if t_release >= max_t_sec {
            continue;
        }

        // Mass weighting: larger shards carry more acoustic power on impact
        let mass_weight = 0.42 + 0.95 * shard.rel_size.powf(0.75);
        let base_energy = (0.35 + 0.65 * p.intensity) * mass_weight * pop_norm;

        // 2. Initial fracture detachment ping (shard rings as it snaps free!)
        let init_pan = shard.pan * 0.45;
        excite_shard(
            buf,
            &shard,
            (t_release * sr) as usize,
            base_energy * rng.range(0.32, 0.72),
            init_pan,
            0.92, // glass-on-glass fracture is always hard!
            p.brightness,
            p.stereo_width,
            rng,
        );

        // 3. Trajectory: Near Zero-G floating collisions vs. Gravity Drop & Floor Bounces
        if p.gravity < 0.12 {
            // Floating / zero-G mode: gentle mid-air shard-on-shard clinks drifting across the stereo field
            let n_clinks = 2 + (rng.next_u64() % 4) as usize;
            let mut t_cur = t_release;
            let mut cur_pan = init_pan;
            let mut cur_e = base_energy * 0.65;
            for _ in 0..n_clinks {
                t_cur += rng.range(0.18, 1.15) * stretch.powf(0.7);
                if t_cur >= max_t_sec {
                    break;
                }
                cur_pan = (cur_pan + rng.range(-0.35, 0.35)).clamp(-1.0, 1.0);
                excite_shard(
                    buf,
                    &shard,
                    (t_cur * sr) as usize,
                    cur_e * rng.range(0.5, 1.15),
                    cur_pan,
                    0.95, // glass-on-glass clink
                    p.brightness,
                    p.stereo_width,
                    rng,
                );
                cur_e *= rng.range(0.62, 0.85);
            }
            continue;
        }

        // Physical fall from height h (meters)
        let h_meters = (0.06 + 2.6 * p.drop_height.powf(1.35)) * rng.range(0.45, 1.30);
        // Initial vertical velocity from explosion/impact scatter
        let vy0 = rng.range(-0.4, 1.4) * p.intensity;
        // Solve h + vy0 * t - 0.5 * g * t^2 = 0 -> t = (vy0 + sqrt(vy0^2 + 2gh)) / g
        let disc = (vy0 * vy0 + 2.0 * g_eff * h_meters).max(0.01);
        let t_fall = ((vy0 + disc.sqrt()) / g_eff) * stretch;
        let v_impact0 = disc.sqrt(); // m/s at first floor contact

        let mut t_hit = t_release + t_fall;
        let mut v_cur = v_impact0;
        let mut cur_pan = shard.pan;

        // Restitution (bounciness): hard tile = ~0.55-0.70, carpet = ~0.18-0.28
        let restitution = (0.20 + 0.48 * p.surface_hardness) * rng.range(0.72, 1.15);
        let max_bounces = if p.surface_hardness < 0.25 { 2 } else { 6 };

        // Optional mid-air shard-on-shard clink before hitting the floor (~22% of shards)
        if t_fall > 0.07 && rng.f32() < 0.22 {
            let t_mid = t_release + t_fall * rng.range(0.25, 0.75);
            if t_mid < max_t_sec {
                excite_shard(
                    buf,
                    &shard,
                    (t_mid * sr) as usize,
                    base_energy * rng.range(0.18, 0.45),
                    (init_pan + cur_pan) * 0.5,
                    0.95,
                    p.brightness,
                    p.stereo_width,
                    rng,
                );
            }
        }

        for b in 0..max_bounces {
            if t_hit >= max_t_sec || v_cur < 0.22 {
                break;
            }
            // Velocity-scaled impact energy (normalized around ~3.5 m/s)
            let vel_norm = (v_cur / 3.8).clamp(0.08, 1.45);
            let bounce_energy = base_energy * vel_norm * if b == 0 { 1.0 } else { 0.82 };

            excite_shard(
                buf,
                &shard,
                (t_hit * sr) as usize,
                bounce_energy,
                cur_pan,
                p.surface_hardness,
                p.brightness,
                p.stereo_width,
                rng,
            );

            // Rebound velocity & next bounce time
            v_cur *= restitution * rng.range(0.82, 1.05);
            let dt_bounce = (2.0 * v_cur / g_eff) * stretch;
            // Prevent unrealistically tiny infinite micro-bounces (< 12 ms)
            if dt_bounce < 0.014 * stretch.min(1.5) {
                // Final brief skitter/settle tap
                let t_settle = t_hit + rng.range(0.018, 0.045) * stretch;
                if t_settle < max_t_sec {
                    excite_shard(
                        buf,
                        &shard,
                        (t_settle * sr) as usize,
                        bounce_energy * 0.32,
                        cur_pan,
                        p.surface_hardness,
                        p.brightness,
                        p.stereo_width,
                        rng,
                    );
                }
                break;
            }
            t_hit += dt_bounce;
            cur_pan = (cur_pan + shard.pan_vel * dt_bounce.min(0.6)).clamp(-1.0, 1.0);
        }
    }
}

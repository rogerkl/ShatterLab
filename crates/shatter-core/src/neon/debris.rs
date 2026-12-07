//! Layer 4: Fine Debris / Glass Sand / Micro-Splinter Sparkle.
//! Uses a non-homogeneous Poisson velvet-noise impulse train through a lightweight
//! 10-band high-Q resonant filter bank to simulate thousands of microscopic splinters.

use super::dsp::{pan_gains, Biquad, StereoBuffer};
use super::params::GlassParams;
use super::rng::Rng;

const NUM_BANDS: usize = 10;

pub fn render_debris(buf: &mut StereoBuffer, t0: usize, p: &GlassParams, rng: &mut Rng) {
    let sr = buf.sr;
    let len = buf.len();
    if t0 >= len {
        return;
    }

    let pitch = p.global_pitch_factor().powf(0.62);
    let stretch = p.time_stretch();
    let q_mat = p.material_q_factor();

    // Fine debris settles from t0 through drop + cascade + settling tail
    let settle_dur = (0.35 + 1.2 * p.drop_height + 1.6 * p.cascade_spread) * stretch;
    let end_sample = (t0 + (settle_dur * sr) as usize).min(len);
    if end_sample <= t0 + 64 {
        return;
    }

    // 10 resonant high-frequency micro-splinter modes spanning 5.5 kHz .. 17.5 kHz
    let base_freqs: [f32; NUM_BANDS] = [
        5400.0, 6350.0, 7280.0, 8410.0, 9620.0, 10950.0, 12300.0, 13850.0, 15400.0, 17100.0,
    ];
    let q_val = (42.0 * q_mat * p.decay_scale.powf(0.35)).clamp(16.0, 140.0);

    let mut filters_l: Vec<Biquad> = Vec::with_capacity(NUM_BANDS);
    let mut filters_r: Vec<Biquad> = Vec::with_capacity(NUM_BANDS);
    for &bf in &base_freqs {
        let f = (bf * pitch * rng.range(0.95, 1.05)).clamp(220.0, sr * 0.45);
        filters_l.push(Biquad::bandpass(sr, f, q_val));
        filters_r.push(Biquad::bandpass(sr, (f * rng.range(0.985, 1.015)).clamp(220.0, sr * 0.45), q_val));
    }

    // Overall debris level scales with intensity, brightness, surface hardness, and tempered glass
    let debris_gain = (0.10 + 0.16 * p.intensity + 0.14 * p.temper_uniformity)
        * (0.45 + 0.85 * p.brightness)
        * (0.35 + 0.65 * p.surface_hardness);

    // Peak impulse rate (micro-splinters/sec): bursty early, then secondary hump on floor landing
    let peak_rate = (220.0 + 420.0 * p.intensity + 380.0 * p.temper_uniformity) / stretch.powf(0.55);
    let land_time = (0.14 + 0.55 * p.drop_height) * stretch;

    // Pre-schedule sparse Poisson micro-impulses (velvet noise) into per-band excitation streams
    // For efficiency, step through time using exponential inter-arrival times!
    let mut impulses: Vec<(usize, usize, f32, f32)> = Vec::new(); // (sample, band, amp_l, amp_r)
    let mut t_sec = 0.0f32;
    while t_sec < settle_dur {
        // Non-homogeneous rate envelope: initial fracture spray + floor landing dust cloud
        let env_init = (-t_sec / (0.14 * stretch + 0.35 * p.cascade_spread * stretch)).exp();
        let dt_land = (t_sec - land_time) / (0.18 * stretch + 0.45 * p.cascade_spread * stretch).max(0.05);
        let env_land = (-0.5 * dt_land * dt_land).exp() * 0.72;
        let env = (env_init + env_land).min(1.25);

        let local_rate = (peak_rate * env).max(6.0);
        let dt = rng.exp_interval(local_rate);
        t_sec += dt;
        if t_sec >= settle_dur {
            break;
        }
        let s_idx = t0 + (t_sec * sr) as usize;
        if s_idx >= end_sample {
            break;
        }
        let band = (rng.next_u64() as usize) % NUM_BANDS;
        let sign = if rng.next_u64() & 1 == 0 { 1.0 } else { -1.0 };
        let amp = sign * debris_gain * env * rng.range(0.35, 1.35);
        let (gl, gr) = pan_gains(rng.range(-0.95, 0.95), p.stereo_width);
        impulses.push((s_idx, band, amp * gl, amp * gr));
    }

    // Stream impulses through the 10-band resonator bank
    // Only process samples from t0 to end_sample + short ring tail (150ms)
    let tail_end = (end_sample + (0.15 * sr) as usize).min(len);
    let mut imp_cursor = 0usize;

    for s in t0..tail_end {
        let mut ex_l = [0.0f32; NUM_BANDS];
        let mut ex_r = [0.0f32; NUM_BANDS];
        while imp_cursor < impulses.len() && impulses[imp_cursor].0 == s {
            let (_, b, al, ar) = impulses[imp_cursor];
            ex_l[b] += al;
            ex_r[b] += ar;
            imp_cursor += 1;
        }
        let mut sum_l = 0.0f32;
        let mut sum_r = 0.0f32;
        for b in 0..NUM_BANDS {
            sum_l += filters_l[b].process(ex_l[b]);
            sum_r += filters_r[b].process(ex_r[b]);
        }
        buf.left[s] += sum_l;
        buf.right[s] += sum_r;
    }
}

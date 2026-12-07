//! Layer 1: Pre-crack stress tension, striker impact transient, and intact-body modal ring.

use super::dsp::{pan_gains, Biquad, StereoBuffer};
use super::params::GlassParams;
use super::rng::Rng;

/// Renders Layer 1 and returns the main shatter impact sample index `t0`.
pub fn render_impact(buf: &mut StereoBuffer, p: &GlassParams, rng: &mut Rng) -> usize {
    let sr = buf.sr;
    let pitch = p.global_pitch_factor();
    let stretch = p.time_stretch();

    // Pre-crack lead-in duration (0.005s tiny pad when stress=0, up to ~1.6s when stress=1)
    let lead_sec = if p.pre_crack_stress > 0.01 {
        0.05 + p.pre_crack_stress * 1.15 * stretch.powf(0.45).min(2.0)
    } else {
        0.004
    };
    let t0_sec = lead_sec.min(p.max_duration * 0.35);
    let t0 = (t0_sec * sr) as usize;

    // 1A. Pre-Crack Stress Cracks & Creaks (leading up to t0)
    if p.pre_crack_stress > 0.01 && t0_sec > 0.06 {
        let n_ticks = (6.0 + p.pre_crack_stress * 22.0) as usize;
        for i in 0..n_ticks {
            // Accelerating toward t0 using power curve
            let frac = (i as f32 + rng.range(0.0, 0.7)) / n_ticks as f32;
            let t = t0_sec * (1.0 - (1.0 - frac).powf(2.1));
            let s0 = (t * sr) as usize;
            let amp = (0.04 + 0.22 * frac * frac) * p.pre_crack_stress * (0.4 + 0.6 * p.intensity);
            let pan = rng.range(-0.35, 0.35);
            let (gl, gr) = pan_gains(pan, p.stereo_width * 0.7);

            // Razor-short hairline snap impulse (1..3 ms high-passed noise)
            let snap_len = ((0.0012 + rng.f32() * 0.0022) * sr) as usize;
            let hp_freq = (2400.0 * pitch.powf(0.55) * (0.7 + 0.8 * frac)).clamp(500.0, 14000.0);
            let mut hp = Biquad::bandpass(sr, hp_freq, 1.8);
            for k in 0..snap_len {
                let u = k as f32 / snap_len.max(1) as f32;
                let env = (-7.0 * u).exp();
                let v = hp.process(rng.bipolar()) * env * amp * 1.6;
                buf.add_sample(s0 + k, v * gl, v * gr);
            }

            // 2 short brittle tension pings
            for m in 0..2 {
                let f = (2800.0 + m as f32 * 2400.0)
                    * pitch.powf(0.65)
                    * (0.8 + 0.55 * frac)
                    * rng.range(0.85, 1.25);
                let t60 = (0.022 + 0.035 * p.decay_scale.min(1.5)) * (0.6 + 0.7 * rng.f32());
                buf.add_damped_mode(s0, f, amp * 0.45, t60, rng.range(0.0, 6.28), 0.12, gl, gr);
            }

            // Large objects emit eerie pitch-bending structural groans before bursting
            if p.size > 0.35 && i % 3 == 0 {
                let gf0 = (160.0 + 260.0 * (1.0 - p.size)) * (0.8 + 0.4 * frac);
                let gf1 = gf0 * rng.range(1.06, 1.24);
                let gdur = (0.045 + 0.11 * p.size) * stretch.powf(0.3).min(1.8);
                buf.add_gliding_mode(s0, gf0, gf1, amp * 0.28 * p.size, gdur, gl, gr);
            }
        }
    }

    // 1B. Main Impact Striker Transient & Low-Mid Body Thump (centered stereo ~0.78 correlation)
    let (imp_l, imp_r) = pan_gains(rng.range(-0.08, 0.08), p.stereo_width * 0.4);
    let imp_amp = 0.55 + 0.65 * p.intensity;

    // Low-mid thump: real mirrors & windows have 16-36% energy < 500 Hz in the first 25ms.
    // Scales strongly with object size, thickness, and pitch drop; extreme pitch drop reaches 26 Hz sub-bass.
    let drop_impact = p.pitch_drop_factor().powf(0.65);
    let body_weight = (0.18 + 0.85 * p.size.powf(0.75) + 0.25 * (p.pitch_coupling / 3.0))
        * (0.7 + 0.45 * p.thickness);
    let thump_f0 = (420.0 * (0.11f32).powf(p.size) * (0.8 + 0.4 * p.thickness) * drop_impact)
        .clamp(26.0, 750.0);
    let thump_t60 = (0.045 + 0.22 * p.size + 0.14 * (p.pitch_coupling / 3.0)) * stretch.powf(0.35).min(2.4);

    // Dual body thump modes (fundamental flex + 2nd panel mode)
    buf.add_damped_mode(
        t0,
        thump_f0,
        imp_amp * body_weight * 0.85,
        thump_t60,
        0.0,
        0.5 + 1.8 * (1.0 - p.striker_hardness),
        imp_l,
        imp_r,
    );
    buf.add_damped_mode(
        t0,
        thump_f0 * rng.range(1.62, 1.95),
        imp_amp * body_weight * 0.48,
        thump_t60 * 0.65,
        rng.range(0.0, 3.14),
        0.3 + 1.0 * (1.0 - p.striker_hardness),
        imp_l,
        imp_r,
    );

    // Broadband striker crack/impact burst (2-14 ms)
    let click_dur = (0.004 + 0.012 * (1.0 - p.striker_hardness * 0.5) + 0.010 * p.size)
        * stretch.powf(0.25).min(1.6);
    let click_len = (click_dur * sr) as usize;
    let click_center = (1200.0 + 5200.0 * p.striker_hardness) * pitch.powf(0.55);
    let mut bp_mid = Biquad::bandpass(sr, click_center.clamp(90.0, 11000.0), 0.75);
    let mut hp_crisp = Biquad::highpass(sr, (2600.0 * pitch.powf(0.55)).clamp(160.0, 9000.0), 0.7);
    let mut lp_thud = Biquad::lowpass(sr, (thump_f0 * 2.4).clamp(70.0, 1400.0), 0.85);

    for k in 0..click_len {
        let u = k as f32 / click_len.max(1) as f32;
        let env_fast = (-9.0 * u).exp();
        let env_body = (-4.5 * u).exp();
        let n = rng.bipolar();
        let crisp = hp_crisp.process(n) * env_fast * (0.28 + 0.55 * p.striker_hardness);
        let mid = bp_mid.process(n) * env_fast * 0.70;
        let thud = lp_thud.process(n) * env_body * body_weight * 0.65;
        let s = (crisp + mid + thud) * imp_amp * 0.95;
        // Slight L/R micro-decorrelation on broadband noise
        let n2 = rng.bipolar() * 0.14 * env_fast * imp_amp;
        buf.add_sample(t0 + k, s * imp_l + n2, s * imp_r - n2);
    }

    // 1C. Intact Pane / Vessel Brief Ring (quickly damped as cracks divide the glass!)
    let intact_base = (680.0 * (0.14f32).powf(p.size) * (0.78 + 0.45 * p.thickness) * drop_impact)
        .clamp(28.0, 1800.0);
    let intact_ratios = [1.0f32, 1.58, 2.34, 3.18, 4.45];
    for (idx, &rat) in intact_ratios.iter().enumerate() {
        let f = intact_base * rat * rng.range(0.94, 1.06);
        let a = imp_amp * (0.22 + 0.20 * (1.0 - p.temper_uniformity)) / (1.0 + idx as f32 * 0.55);
        // Intact modes die quickly (30-130ms) because fracture kills the full-pane boundary conditions
        let t60 = (0.038 + 0.085 * p.size) * p.decay_scale.powf(0.45) / (1.0 + idx as f32 * 0.35);
        let (gl, gr) = pan_gains(rng.range(-0.22, 0.22), p.stereo_width * 0.65);
        buf.add_damped_mode(t0, f, a, t60, rng.range(0.0, 6.28), 0.25, gl, gr);
    }

    t0
}

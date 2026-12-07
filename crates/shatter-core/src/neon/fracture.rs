//! Layer 2: High-density fracture propagation burst & brittle crack snaps (0 - 150 ms).
//! Calibrated to real-glass broadband noisiness (flatness 0.15-0.30) and ~35-60+ hits/s early density.

use super::dsp::{pan_gains, Biquad, StereoBuffer};
use super::params::GlassParams;
use super::rng::Rng;

pub fn render_fracture_burst(buf: &mut StereoBuffer, t0: usize, p: &GlassParams, rng: &mut Rng) {
    let sr = buf.sr;
    let pitch = p.global_pitch_factor();
    let stretch = p.time_stretch();
    let q_mat = p.material_q_factor();

    // Fracture propagation lasts ~25-110ms in real time, elongated by cascade_spread & slow-motion
    let burst_dur = (0.030 + 0.065 * p.size + 0.14 * p.cascade_spread) * stretch.powf(0.82);
    let n_cracks = ((26.0 + 68.0 * p.intensity + 45.0 * p.temper_uniformity + 0.22 * p.shard_count)
        .min(180.0)) as usize;

    let base_amp = (0.28 + 0.42 * p.intensity) / (n_cracks as f32).sqrt().max(1.0) * 3.8;

    for i in 0..n_cracks {
        // Skewed toward the beginning of the burst (dense shockwave front)
        let u = rng.f32().powf(1.85);
        let t_off = u * burst_dur;
        let s0 = t0 + (t_off * sr) as usize;
        if s0 >= buf.len() {
            continue;
        }

        // Amplitude decays across the fracture wave
        let wave_env = (-2.6 * u).exp();
        let amp = base_amp * wave_env * rng.range(0.45, 1.35);

        // Spread fracture cracks outward from center as wave propagates
        let spread = 0.25 + 0.70 * u;
        let (gl, gr) = pan_gains(rng.range(-spread, spread), p.stereo_width);

        // 2A. Short brittle noise snap (0.8 - 3.5 ms, filtered in 1.5 - 12 kHz)
        let snap_ms = rng.range(0.8, 3.2) * (1.0 + 0.6 * (1.0 - p.striker_hardness));
        let snap_len = ((snap_ms * 0.001 * sr) as usize).clamp(16, 480);
        let bp_f = (rng.range(1800.0, 9500.0) * pitch.powf(0.65) * (0.7 + 0.6 * p.brightness))
            .clamp(80.0, sr * 0.44);
        let mut bp = Biquad::bandpass(sr, bp_f, rng.range(1.2, 3.5));

        for k in 0..snap_len {
            let ku = k as f32 / snap_len as f32;
            let env = (-6.5 * ku).exp();
            let v = bp.process(rng.bipolar()) * env * amp * 1.15;
            buf.add_sample(s0 + k, v * gl, v * gr);
        }

        // 2B. 2-3 fast-damping brittle fracture modes (glues noisy crunch into ringing shards)
        let f_root = (rng.range(1400.0, 6200.0) * pitch).clamp(28.0, sr * 0.43);
        let ratios = [1.0f32, rng.range(1.38, 1.85), rng.range(2.1, 3.15)];
        for (m, &rat) in ratios.iter().enumerate() {
            let fm = f_root * rat;
            // Short fracture-edge ring (18-75ms, scaled by decay_scale & material Q)
            let t60 = (0.020 + 0.045 * rng.f32())
                * (4000.0 / fm.max(300.0)).powf(0.32)
                * q_mat.powf(0.5)
                * p.decay_scale.powf(0.55);
            let ma = amp * 0.48 / (1.0 + m as f32 * 0.55);
            buf.add_damped_mode(s0, fm, ma, t60, rng.range(0.0, 6.28), 0.14, gl, gr);
        }

        // 2C. Deep structural tearing snaps for giant glass sheets (size > 0.55)
        if p.size > 0.55 && i % 5 == 0 {
            let f_tear = rng.range(90.0, 380.0) * (1.2 - 0.6 * p.size);
            let t60 = (0.05 + 0.14 * p.size) * stretch.powf(0.3).min(2.0);
            buf.add_damped_mode(
                s0,
                f_tear,
                amp * 0.55 * (p.size - 0.45),
                t60,
                rng.range(0.0, 6.28),
                0.6,
                gl,
                gr,
            );
        }
    }
}

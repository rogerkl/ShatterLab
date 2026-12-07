//! Room: an eight-line feedback-delay reverb.

use super::params::P;

const BASE: [f32; 8] = [1117.0, 1361.0, 1559.0, 1801.0, 2099.0, 2371.0, 2687.0, 2971.0];

pub fn reverb(l: &mut Vec<f32>, r: &mut Vec<f32>, p: &P, sr: f32) {
    if p.room_mix <= 0.001 {
        return;
    }
    let rt60 = 0.25 + 5.0 * p.room_size * p.room_size;
    let len = l.len() + (rt60 * sr) as usize;
    l.resize(len, 0.0);
    r.resize(len, 0.0);

    let scale = (0.4 + 2.2 * p.room_size) * sr / 48_000.0;
    let mut lines: Vec<Vec<f32>> = Vec::with_capacity(8);
    let mut gains = [0f32; 8];
    for (i, base) in BASE.iter().enumerate() {
        let d = ((base * scale) as usize).max(8);
        gains[i] = 10f32.powf(-3.0 * d as f32 / (rt60 * sr));
        lines.push(vec![0.0; d]);
    }
    let mut idx = [0usize; 8];
    let mut lp = [0f32; 8];
    let damp = 0.35;
    let wet = p.room_mix * 0.6;

    for n in 0..len {
        let (xl, xr) = (l[n], r[n]);
        let mut outs = [0f32; 8];
        for i in 0..8 {
            outs[i] = lines[i][idx[i]];
        }
        let sum: f32 = outs.iter().sum();
        for i in 0..8 {
            let fb = outs[i] - 0.25 * sum;
            lp[i] += (1.0 - damp) * (fb - lp[i]);
            let input = if i % 2 == 0 { xl } else { xr };
            lines[i][idx[i]] = lp[i] * gains[i] + input * 0.5;
            idx[i] += 1;
            if idx[i] == lines[i].len() {
                idx[i] = 0;
            }
        }
        l[n] = xl + wet * (outs[0] + outs[2] + outs[4] + outs[6]);
        r[n] = xr + wet * (outs[1] + outs[3] + outs[5] + outs[7]);
    }
}

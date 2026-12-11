//! A stereo feedback-delay-network reverb: eight delay lines mixed through a
//! Householder matrix, with high frequencies dying faster than low ones.

const N: usize = 8;
const BASE_MS: [f32; N] = [31.3, 37.9, 43.3, 49.1, 56.9, 62.3, 70.1, 78.7];
const AP_MS: [[f32; 2]; 2] = [[5.1, 3.5], [4.7, 3.1]];

struct Delay {
    buf: Vec<f32>,
    i: usize,
}

impl Delay {
    fn new(len: usize) -> Self {
        Delay { buf: vec![0.0; len.max(1)], i: 0 }
    }

    #[inline]
    fn read(&self) -> f32 {
        self.buf[self.i]
    }

    #[inline]
    fn write(&mut self, x: f32) {
        self.buf[self.i] = x;
        self.i += 1;
        if self.i == self.buf.len() {
            self.i = 0;
        }
    }

    /// Schroeder all-pass around this delay.
    #[inline]
    fn allpass(&mut self, x: f32, g: f32) -> f32 {
        let d = self.read();
        let v = x + g * d;
        self.write(v);
        d - g * v
    }
}

/// Add reverb in place. `t60` is the decay time in seconds, `wet` the level
/// of the reverberant sound, `dry` the level of the direct sound.
pub fn apply(l: &mut [f32], r: &mut [f32], sr: f32, t60: f32, dry: f32, wet: f32) {
    // Longer decays come from larger rooms: stretch the delay lines too.
    let size = (t60 / 1.2).powf(0.45).clamp(0.5, 3.2);
    let t60_hf = (t60 * 0.4).max(0.12);
    let mut lines: Vec<Delay> = Vec::with_capacity(N);
    let mut gain = [0.0f32; N];
    let mut damp = [0.0f32; N];
    let mut lp = [0.0f32; N];
    for i in 0..N {
        let len = ((BASE_MS[i] * 1e-3 * size * sr) as usize) | 1;
        let g = 10f32.powf(-3.0 * len as f32 / (t60 * sr));
        let g_hf = 10f32.powf(-3.0 * len as f32 / (t60_hf * sr));
        let rho = g_hf / g;
        gain[i] = g;
        damp[i] = (1.0 - rho) / (1.0 + rho);
        lines.push(Delay::new(len));
    }
    let mut pre = [
        Delay::new(((0.010 + 0.008 * size) * sr) as usize),
        Delay::new(((0.012 + 0.009 * size) * sr) as usize),
    ];
    let mut ap: Vec<Delay> = Vec::new();
    for ch in AP_MS.iter() {
        for &ms in ch.iter() {
            ap.push(Delay::new((ms * 1e-3 * sr) as usize));
        }
    }
    let norm = 0.35;
    for n in 0..l.len() {
        let (xl, xr) = (l[n], r[n]);
        let mut il = pre[0].read();
        pre[0].write(xl);
        let mut ir = pre[1].read();
        pre[1].write(xr);
        il = ap[0].allpass(il, 0.6);
        il = ap[1].allpass(il, 0.6);
        ir = ap[2].allpass(ir, 0.6);
        ir = ap[3].allpass(ir, 0.6);

        let mut y = [0.0f32; N];
        let mut sum = 0.0;
        for i in 0..N {
            let x = lines[i].read();
            lp[i] = x + (lp[i] - x) * damp[i];
            y[i] = lp[i] * gain[i];
            sum += y[i];
        }
        let fb = sum * (2.0 / N as f32);
        let mut wl = 0.0;
        let mut wr = 0.0;
        for i in 0..N {
            let input = if i % 2 == 0 { il } else { ir };
            lines[i].write(y[i] - fb + input);
            let sign = if (i / 2) % 2 == 0 { 1.0 } else { -1.0 };
            if i % 2 == 0 {
                wl += sign * y[i];
            } else {
                wr += sign * y[i];
            }
        }
        l[n] = dry * xl + wet * norm * wl;
        r[n] = dry * xr + wet * norm * wr;
    }
}

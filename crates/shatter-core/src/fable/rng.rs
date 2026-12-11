//! Small deterministic random number generator (SplitMix64).
//!
//! Every part of the model draws from its own stream, derived from the seed and
//! a pair of stream ids. That keeps a sound recognisable while one parameter is
//! tweaked: changing the floor does not reshuffle the fragment sizes.

#[derive(Clone)]
pub struct Rng {
    s: u64,
}

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut r = Rng { s: mix(seed ^ 0x9E37_79B9_7F4A_7C15) };
        r.next_u64();
        r
    }

    /// Independent stream for (seed, purpose, index).
    pub fn stream(seed: u32, purpose: u32, index: u32) -> Self {
        let a = mix(seed as u64 ^ ((purpose as u64) << 32));
        Rng::new(a ^ mix(index as u64 ^ 0xD1B5_4A32_D192_ED03))
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.s = self.s.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix(self.s)
    }

    /// Uniform in [0, 1).
    #[inline]
    pub fn f(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) * (1.0 / 16_777_216.0)
    }

    #[inline]
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }

    #[inline]
    pub fn sign(&mut self) -> f32 {
        if self.next_u64() & 1 == 0 {
            1.0
        } else {
            -1.0
        }
    }

    #[inline]
    pub fn below(&mut self, n: usize) -> usize {
        (((self.next_u64() >> 32) * n as u64) >> 32) as usize
    }

    /// Standard normal (Box-Muller, one value per call).
    pub fn normal(&mut self) -> f32 {
        let u1 = (1.0 - self.f()).max(1e-7);
        let u2 = self.f();
        (-2.0 * u1.ln()).sqrt() * (core::f32::consts::TAU * u2).cos()
    }

    /// Exponential with the given mean.
    #[inline]
    pub fn exp(&mut self, mean: f32) -> f32 {
        -mean * (1.0 - self.f()).max(1e-7).ln()
    }

    pub fn poisson(&mut self, lambda: f32) -> u32 {
        if lambda <= 0.0 {
            return 0;
        }
        if lambda > 30.0 {
            return (lambda + lambda.sqrt() * self.normal()).round().max(0.0) as u32;
        }
        let l = (-lambda).exp();
        let mut k = 0;
        let mut p = 1.0;
        loop {
            p *= self.f();
            if p <= l {
                return k;
            }
            k += 1;
        }
    }

    /// Sample from p(x) ~ x^-beta on [lo, hi].
    pub fn power_law(&mut self, lo: f32, hi: f32, beta: f32) -> f32 {
        let u = self.f();
        if (beta - 1.0).abs() < 1e-3 {
            return lo * (hi / lo).powf(u);
        }
        let e = 1.0 - beta;
        let a = lo.powf(e);
        let b = hi.powf(e);
        (a + u * (b - a)).powf(1.0 / e)
    }
}

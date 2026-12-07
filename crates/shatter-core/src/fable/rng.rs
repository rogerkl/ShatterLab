//! Small seeded generator (splitmix64). Same seed, same sound.

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03);
        r.next_u64();
        r
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    pub fn f(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Uniform in [-1, 1).
    pub fn bipolar(&mut self) -> f32 {
        self.f() * 2.0 - 1.0
    }

    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }

    /// Log-uniform in [a, b).
    pub fn log_range(&mut self, a: f32, b: f32) -> f32 {
        a * (b / a).powf(self.f())
    }

    /// Exponentially distributed with the given mean.
    pub fn exp(&mut self, mean: f32) -> f32 {
        -mean * (1.0 - self.f()).max(1e-7).ln()
    }

    /// Power-law distributed (pdf ∝ x^-alpha) in [min, max]. alpha != 1.
    pub fn power_law(&mut self, min: f32, max: f32, alpha: f32) -> f32 {
        let e = 1.0 - alpha;
        let a = min.powf(e);
        let b = max.powf(e);
        (a + self.f() * (b - a)).powf(1.0 / e)
    }
}

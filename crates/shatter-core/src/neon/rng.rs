//! Deterministic Xoshiro256++ PRNG seeded via SplitMix64.
//! Zero external dependencies; bit-identical across native & wasm32 targets.

#[derive(Clone, Debug)]
pub struct Rng {
    s: [u64; 4],
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut sm = seed.wrapping_add(0x9e3779b97f4a7c15);
        let mut s = [0u64; 4];
        for slot in &mut s {
            sm = sm.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = sm;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            *slot = z ^ (z >> 31);
        }
        Self { s }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        let result = (self.s[0].wrapping_add(self.s[3]))
            .rotate_left(23)
            .wrapping_add(self.s[0]);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// Uniform float in [0.0, 1.0)
    #[inline]
    pub fn f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) * (1.0 / 16777216.0)
    }

    /// Uniform float in [lo, hi)
    #[inline]
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f32()
    }

    /// Uniform float in [-1.0, 1.0)
    #[inline]
    pub fn bipolar(&mut self) -> f32 {
        self.f32() * 2.0 - 1.0
    }

    /// Approximate standard normal (mean 0, std ~1) via Irwin-Hall (fast, no log/sin)
    #[inline]
    pub fn normal(&mut self) -> f32 {
        let sum = self.f32() + self.f32() + self.f32() + self.f32() - 2.0;
        sum * 1.7320508
    }

    /// Exponentially distributed positive value with mean `1.0 / lambda`
    #[inline]
    pub fn exp_interval(&mut self, rate: f32) -> f32 {
        let u = self.f32().max(1e-7);
        -u.ln() / rate.max(1e-4)
    }
}

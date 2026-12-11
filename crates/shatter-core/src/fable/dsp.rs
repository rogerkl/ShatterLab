//! Small DSP helpers shared by the engine.

pub const PI: f32 = core::f32::consts::PI;
pub const TAU: f32 = core::f32::consts::TAU;

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// One-pole low-pass, in place. `passes` cascades it for a steeper slope.
pub fn lowpass(buf: &mut [f32], fc: f32, sr: f32, passes: usize) {
    let a = (-TAU * fc / sr).exp();
    for _ in 0..passes {
        let mut z = 0.0f32;
        for x in buf.iter_mut() {
            z = *x + (z - *x) * a;
            *x = z;
        }
    }
}

/// One-pole high-pass, in place (removes DC and sub-audio rumble).
pub fn highpass(buf: &mut [f32], fc: f32, sr: f32, passes: usize) {
    let a = (-TAU * fc / sr).exp();
    for _ in 0..passes {
        let mut z = 0.0f32;
        for x in buf.iter_mut() {
            z = *x + (z - *x) * a;
            *x -= z;
        }
    }
}

pub fn peak(buf: &[f32]) -> f32 {
    buf.iter().fold(0.0f32, |m, &x| m.max(x.abs()))
}

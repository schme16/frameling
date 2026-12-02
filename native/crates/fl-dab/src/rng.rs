//! mulberry32, the small seedable source of 0 to 1 numbers the engine uses, so a stroke's scatter can be repeated.

#[derive(Clone, Debug)]
pub struct Rng {
    a: i32,
    /// A source that always says the same number (a look ahead must not spend the stroke's own numbers).
    fixed: Option<f64>,
}

impl Rng {
    /// `makeRng(seed)`: the seed is taken as a 32 bit integer, the way `seed | 0` does.
    pub fn new(seed: f64) -> Rng {
        Rng { a: to_i32(seed), fixed: None }
    }

    /// A source that always gives one half and never moves.
    pub fn half() -> Rng {
        Rng { a: 0, fixed: Some(0.5) }
    }

    pub fn next(&mut self) -> f64 {
        if let Some(v) = self.fixed {
            return v;
        }
        self.a = self.a.wrapping_add(0x6d2b79f5u32 as i32);
        let a = self.a;
        let mut t = (a ^ ((a as u32) >> 15) as i32).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ ((t as u32) >> 7) as i32).wrapping_mul(61 | t)) ^ t;
        (((t ^ ((t as u32) >> 14) as i32) as u32) as f64) / 4294967296.0
    }
}

/// `x | 0`: truncates toward zero and wraps to 32 bits (NaN and infinities are 0).
pub fn to_i32(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    let t = x.trunc();
    (t.rem_euclid(4294967296.0)) as u32 as i32
}

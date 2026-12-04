//! JavaScript's own numeric behaviour, where Rust's differs, so ports of the TypeScript give the same numbers.

/// `Math.hypot(a, b)` the way V8 works it out (scale by the biggest, Kahan sum, square root, scale back). The libm one
/// can differ in the last digit, and a last digit is enough to tip a comparison against an epsilon.
pub fn hypot(a: f64, b: f64) -> f64 {
    if a.is_infinite() || b.is_infinite() {
        return f64::INFINITY;
    }
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    let (a, b) = (a.abs(), b.abs());
    let max = if a > b { a } else { b };
    if max == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut comp = 0.0;
    for v in [a, b] {
        let n = v / max;
        let summand = n * n - comp;
        let prelim = sum + summand;
        comp = (prelim - sum) - summand;
        sum = prelim;
    }
    sum.sqrt() * max
}

/// `Math.round`: halves go up (towards +infinity), not away from zero.
pub fn round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// JavaScript truthiness of an optional number (`opts.span &&`): present, not zero, not NaN.
pub fn truthy(x: Option<f64>) -> bool {
    matches!(x, Some(v) if v != 0.0 && !v.is_nan())
}

/// `Math.max(lo, Math.min(hi, x))` with JS's NaN behaviour (NaN stays NaN).
pub fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    let m = if x.is_nan() || hi.is_nan() { f64::NAN } else if x < hi { x } else { hi };
    if m.is_nan() || lo.is_nan() { f64::NAN } else if m > lo { m } else { lo }
}

/// `Math.max(a, b)`: NaN wins.
pub fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a > b { a } else { b }
}

/// `Math.min(a, b)`: NaN wins.
pub fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a < b { a } else { b }
}

/// `Math.max(...xs)`: negative infinity for nothing, NaN if any is NaN.
pub fn max_of(xs: &[f64]) -> f64 {
    xs.iter().fold(f64::NEG_INFINITY, |a, &b| max(a, b))
}

/// `Math.min(...xs)`: infinity for nothing, NaN if any is NaN.
pub fn min_of(xs: &[f64]) -> f64 {
    xs.iter().fold(f64::INFINITY, |a, &b| min(a, b))
}

/// A number as JavaScript prints it (`String(x)`): `60`, `12.5`, `1e+21`.
pub fn num_to_string(x: f64) -> String {
    ryu_js::Buffer::new().format(x).to_owned()
}

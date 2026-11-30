//! The maths functions JavaScript has and Rust's std does not give the same last digit for: `Math.sin`, `Math.cos`,
//! `Math.atan2`, `Math.pow` (V8 uses fdlibm, which the `libm` crate is a port of), and the integer tricks hash code leans on.

/// `Math.sin`.
pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}
/// `Math.cos`.
pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}
/// `Math.atan2(y, x)`.
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}
/// `Math.pow(x, y)` (not Rust's `powf`, which can differ in the last digit, and not `**` with a negative base and a half).
pub fn pow(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}

/// `x | 0`: JavaScript's ToInt32 (wraps modulo 2^32, NaN and infinities give 0).
pub fn to_i32(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    let m = x.trunc() % 4294967296.0;
    (m as i64) as u32 as i32
}

/// `Math.sign`: -1, 0 (keeping the sign of zero), 1, or NaN.
pub fn sign(x: f64) -> f64 {
    if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { x }
}
/// `Math.tan`.
pub fn tan(x: f64) -> f64 {
    libm::tan(x)
}
/// `Math.atan`.
pub fn atan(x: f64) -> f64 {
    libm::atan(x)
}

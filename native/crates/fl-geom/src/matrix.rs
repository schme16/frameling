//! Plain 2D matrices, six numbers each (`src/geometry/matrix.ts`).
//! `[a, b, c, d, e, f]`: `x' = a*x + c*y + e`, `y' = b*x + d*y + f`, the same layout as canvas `setTransform`.

/// Six numbers: a, b, c, d, e, f.
pub type Matrix = [f64; 6];

/// Does nothing.
pub const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// Applies `b` first, then `a`.
pub fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

/// Moves by `(tx, ty)`.
pub fn translate(tx: f64, ty: f64) -> Matrix {
    [1.0, 0.0, 0.0, 1.0, tx, ty]
}

/// Scales about the origin.
pub fn scale_by(sx: f64, sy: f64) -> Matrix {
    [sx, 0.0, 0.0, sy, 0.0, 0.0]
}

/// Turns about the origin, in radians.
pub fn rotate_by(rad: f64) -> Matrix {
    let c = rad.cos();
    let s = rad.sin();
    [c, s, -s, c, 0.0, 0.0]
}

/// Runs a matrix around a fixed point instead of the origin.
pub fn about(m: &Matrix, cx: f64, cy: f64) -> Matrix {
    multiply(&translate(cx, cy), &multiply(m, &translate(-cx, -cy)))
}

/// Scales about `(cx, cy)`.
pub fn scale_about(sx: f64, sy: f64, cx: f64, cy: f64) -> Matrix {
    about(&scale_by(sx, sy), cx, cy)
}

/// Turns about `(cx, cy)`.
pub fn rotate_about(rad: f64, cx: f64, cy: f64) -> Matrix {
    about(&rotate_by(rad), cx, cy)
}

/// Where a matrix sends `(x, y)`.
pub fn apply(m: &Matrix, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// How much a matrix scales lengths on average (the square root of its area change). Used for line widths.
pub fn matrix_scale(m: &Matrix) -> f64 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
}

/// True when a matrix flips things over (a mirror image rather than a turn).
pub fn flips(m: &Matrix) -> bool {
    m[0] * m[3] - m[1] * m[2] < 0.0
}

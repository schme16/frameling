//! A scanline polygon rasteriser into a binary mask. No canvas, no DOM, so it runs anywhere. A port of
//! `src/geometry/raster.ts`.
//!
//! Pixel (i, j) covers [i, i+1] x [j, j+1] and is "inside" when its centre is. Rings are flat `[x0, y0, x1, y1, ...]`
//! slices, implicitly closed.

/// Which way overlaps count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillRule {
    /// Overlaps cancel.
    EvenOdd,
    /// Windings add.
    NonZero,
}

/// Sets `value` in `mask` (w x h) for every pixel inside the rings under the given rule. Several rings are one shape:
/// with even-odd the overlaps cancel, with non-zero their windings add (so give outer rings one orientation and holes
/// the other, or give every ring the same orientation to union them).
pub fn fill_rings<R: AsRef<[f64]>>(mask: &mut [u8], w: usize, h: usize, rings: &[R], rule: FillRule, value: u8) {
    // Row range and a difference array of how many crossings land on each row.
    let hf = h as f64;
    let mut rmin = h as i64;
    let mut rmax: i64 = -1;
    for ring in rings {
        let ring = ring.as_ref();
        let n = ring.len() >> 1;
        if n < 3 {
            continue;
        }
        let mut py = ring[2 * n - 1];
        for i in 0..n {
            let y = ring[2 * i + 1];
            let mut j0 = (py.min(y) - 0.5).ceil();
            let mut j1 = (py.max(y) - 0.5).ceil() - 1.0;
            if j0 < 0.0 {
                j0 = 0.0;
            }
            if j1 > hf - 1.0 {
                j1 = hf - 1.0;
            }
            if j0 <= j1 {
                if (j0 as i64) < rmin {
                    rmin = j0 as i64;
                }
                if (j1 as i64) > rmax {
                    rmax = j1 as i64;
                }
            }
            py = y;
        }
    }
    if rmax < rmin {
        return;
    }
    let rows = (rmax - rmin + 1) as usize;
    let mut off = vec![0i32; rows + 2];
    for ring in rings {
        let ring = ring.as_ref();
        let n = ring.len() >> 1;
        if n < 3 {
            continue;
        }
        let mut py = ring[2 * n - 1];
        for i in 0..n {
            let y = ring[2 * i + 1];
            let mut j0 = (py.min(y) - 0.5).ceil();
            let mut j1 = (py.max(y) - 0.5).ceil() - 1.0;
            if j0 < rmin as f64 {
                j0 = rmin as f64;
            }
            if j1 > rmax as f64 {
                j1 = rmax as f64;
            }
            if j0 <= j1 {
                off[(j0 as i64 - rmin + 1) as usize] += 1;
                off[(j1 as i64 - rmin + 2) as usize] -= 1;
            }
            py = y;
        }
    }
    // Difference array to per-row counts, then to start offsets.
    let mut counts = vec![0i32; rows];
    let mut run = 0;
    for r in 0..rows {
        run += off[r + 1];
        counts[r] = run;
    }
    off[0] = 0;
    for r in 0..rows {
        off[r + 1] = off[r] + counts[r];
    }
    let total = off[rows] as usize;
    let mut sx = vec![0.0f64; total];
    let mut sd = vec![0i8; total];
    let mut fill_pos = vec![0i32; rows];
    for ring in rings {
        let ring = ring.as_ref();
        let n = ring.len() >> 1;
        if n < 3 {
            continue;
        }
        let mut px = ring[2 * n - 2];
        let mut py = ring[2 * n - 1];
        for i in 0..n {
            let x = ring[2 * i];
            let y = ring[2 * i + 1];
            if y != py {
                let mut j0 = (py.min(y) - 0.5).ceil();
                let mut j1 = (py.max(y) - 0.5).ceil() - 1.0;
                if j0 < rmin as f64 {
                    j0 = rmin as f64;
                }
                if j1 > rmax as f64 {
                    j1 = rmax as f64;
                }
                if j0 <= j1 {
                    let slope = (x - px) / (y - py);
                    let dir: i8 = if y > py { 1 } else { -1 };
                    let (j0, j1) = (j0 as i64, j1 as i64);
                    for j in j0..=j1 {
                        let r = (j - rmin) as usize;
                        let k = (off[r] + fill_pos[r]) as usize;
                        fill_pos[r] += 1;
                        sx[k] = px + (j as f64 + 0.5 - py) * slope;
                        sd[k] = dir;
                    }
                }
            }
            px = x;
            py = y;
        }
    }
    for r in 0..rows {
        let s = off[r] as usize;
        let e = off[r + 1] as usize;
        if e - s < 2 {
            continue;
        }
        // Insertion sort of this row's crossings by x (rows hold a handful, so this beats anything fancier).
        for a in s + 1..e {
            let xv = sx[a];
            let dv = sd[a];
            let mut b = a as i64 - 1;
            while b >= s as i64 && sx[b as usize] > xv {
                sx[b as usize + 1] = sx[b as usize];
                sd[b as usize + 1] = sd[b as usize];
                b -= 1;
            }
            sx[(b + 1) as usize] = xv;
            sd[(b + 1) as usize] = dv;
        }
        let base = (r + rmin as usize) * w;
        match rule {
            FillRule::EvenOdd => {
                let mut a = s;
                while a + 1 < e {
                    span(mask, base, w, sx[a], sx[a + 1], value);
                    a += 2;
                }
            }
            FillRule::NonZero => {
                let mut wind = 0i32;
                for a in s..e - 1 {
                    wind += sd[a] as i32;
                    if wind != 0 {
                        span(mask, base, w, sx[a], sx[a + 1], value);
                    }
                }
            }
        }
    }
}

fn span(mask: &mut [u8], base: usize, w: usize, xa: f64, xb: f64, value: u8) {
    let mut a = (xa - 0.5).ceil();
    let mut b = (xb - 0.5).ceil();
    if a < 0.0 {
        a = 0.0;
    }
    if b > w as f64 {
        b = w as f64;
    }
    if a < b {
        mask[base + a as usize..base + b as usize].fill(value);
    }
}

/// Twice the signed area of a flat ring (positive is clockwise on screen, y down).
pub fn ring_area2(ring: &[f64]) -> f64 {
    let n = ring.len() >> 1;
    if n == 0 {
        return 0.0;
    }
    let mut a = 0.0;
    let mut px = ring[2 * n - 2];
    let mut py = ring[2 * n - 1];
    for i in 0..n {
        let x = ring[2 * i];
        let y = ring[2 * i + 1];
        a += px * y - x * py;
        px = x;
        py = y;
    }
    a
}

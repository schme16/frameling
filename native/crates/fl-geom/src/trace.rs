//! Marching squares: turns a binary mask into closed loops (`src/geometry/trace.ts`).
//!
//! Samples are pixel centres, and contour vertices sit on the midpoints between an inside and an outside sample, so
//! a loop hugs the pixel edges with the corners cut. Diagonal-only neighbours are not joined (the same 4-way
//! connectivity the flood fill uses), so a loop never pinches into a figure 8.
//!
//! Every loop has the inside on its right (y down). Outer boundaries therefore run clockwise on screen, with positive
//! `ring_area2`, and holes run the other way with negative.

/// Inclusive pixel bounds of the set pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaskBox {
    /// Left.
    pub x0: i64,
    /// Top.
    pub y0: i64,
    /// Right.
    pub x1: i64,
    /// Bottom.
    pub y1: i64,
}

/// Soft edges: with `field` (per pixel, the same size as the mask, for example alpha) each contour vertex slides along its
/// edge to where the field crosses `level`, so a loop follows the picture's anti-aliased edge to a fraction of a pixel
/// instead of hugging pixel edges. The mask still says which samples are inside (field at or above level).
#[derive(Debug, Clone, Copy)]
pub struct SoftEdge<'a> {
    /// The field, one value a pixel.
    pub field: &'a [f32],
    /// Where it counts as the edge.
    pub level: f64,
}

/// The loops of the set pixels in `mask` inside `bx`, as flat arrays of mask coordinates.
pub fn trace_mask(mask: &[u8], w: usize, _h: usize, bx: MaskBox, soft: Option<SoftEdge>) -> Vec<Vec<f64>> {
    let bw = bx.x1 - bx.x0 + 1;
    let bh = bx.y1 - bx.y0 + 1;
    if bw <= 0 || bh <= 0 {
        return Vec::new();
    }
    let (bw, bh) = (bw as usize, bh as usize);
    // Crop with one pixel of empty border so every contour closes inside the grid.
    let ww = bw + 2;
    let hh = bh + 2;
    let mut m = vec![0u8; ww * hh];
    let mut f: Option<Vec<f32>> = soft.map(|_| vec![0.0f32; ww * hh]);
    for y in 0..bh {
        let src = (bx.y0 as usize + y) * w + bx.x0 as usize;
        let dst = (y + 1) * ww + 1;
        m[dst..dst + bw].copy_from_slice(&mask[src..src + bw]);
        if let (Some(f), Some(s)) = (f.as_mut(), soft) {
            for x in 0..bw {
                f[dst + x] = s.field[src + x];
            }
        }
    }
    // Where between two samples the field crosses the level (0 to 1 from the first sample), or the midpoint.
    let cross = |a: usize, b: usize| -> f64 {
        let (Some(f), Some(s)) = (f.as_ref(), soft) else { return 0.5 };
        let fa = f[a] as f64 - s.level;
        let fb = f[b] as f64 - s.level;
        if fa == fb {
            return 0.5;
        }
        let t = fa / (fa - fb);
        if t < 0.0 { 0.0 } else if t > 1.0 { 1.0 } else { t }
    };
    let mut next = vec![-1i32; 2 * ww * hh];
    let mut starts: Vec<i32> = Vec::new();
    // The cases below are written walking with the inside on the left, so each link is stored backwards
    let mut link = |a: usize, b: usize| {
        next[b] = a as i32;
        starts.push(b as i32);
    };
    for y in 0..hh - 1 {
        for x in 0..ww - 1 {
            let i = y * ww + x;
            let tl = m[i] as usize;
            let tr = m[i + 1] as usize;
            let bl = m[i + ww] as usize;
            let br = m[i + ww + 1] as usize;
            let c = tl | (tr << 1) | (br << 2) | (bl << 3);
            if c == 0 || c == 15 {
                continue;
            }
            let t = i * 2;
            let b = (i + ww) * 2;
            let l = i * 2 + 1;
            let r = (i + 1) * 2 + 1;
            match c {
                1 => link(l, t),
                2 => link(t, r),
                3 => link(l, r),
                4 => link(r, b),
                5 => {
                    link(l, t);
                    link(r, b);
                }
                6 => link(t, b),
                7 => link(l, b),
                8 => link(b, l),
                9 => link(b, t),
                10 => {
                    link(t, r);
                    link(b, l);
                }
                11 => link(b, r),
                12 => link(r, l),
                13 => link(r, t),
                14 => link(t, l),
                _ => {}
            }
        }
    }
    let mut loops: Vec<Vec<f64>> = Vec::new();
    for &start in &starts {
        let start = start as usize;
        if next[start] < 0 {
            continue;
        }
        let mut lp: Vec<f64> = Vec::new();
        let mut cur = start;
        loop {
            let e = cur >> 1;
            let ex = (e % ww) as f64;
            let ey = (e / ww) as f64;
            // Edge ids are local sample coordinates, which sit one pixel in from the box because of the border
            // Odd ids run down from a sample, even ids run right from it.
            if cur & 1 == 1 {
                lp.push(ex + bx.x0 as f64 - 0.5);
                lp.push(ey + bx.y0 as f64 - 0.5 + cross(e, e + ww));
            } else {
                lp.push(ex + bx.x0 as f64 - 0.5 + cross(e, e + 1));
                lp.push(ey + bx.y0 as f64 - 0.5);
            }
            let n = next[cur];
            next[cur] = -2;
            if n < 0 {
                break;
            }
            cur = n as usize;
            if cur == start {
                break;
            }
        }
        loops.push(lp);
    }
    loops
}

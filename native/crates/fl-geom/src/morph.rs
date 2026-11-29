//! Binary morphology on w x h masks (one byte per pixel, 1 = set): an exact Euclidean distance transform, and a
//! disc dilation that gives exactly the same answer as thresholding it, but works on runs so a sparse mask (lines
//! on a big stage) costs next to nothing. A port of `src/geometry/morph.ts`.

const INF: f64 = 1e20;

/// Squared Euclidean distance from every pixel to the nearest set pixel of `src` (Felzenszwalb and Huttenlocher,
/// exact, linear time). Pixels with no set pixel anywhere get a huge value. Stored as f32, as the TypeScript does.
pub fn distance_transform(src: &[u8], w: usize, h: usize) -> Vec<f32> {
    let mut out: Vec<f32> = (0..w * h).map(|i| if src[i] != 0 { 0.0 } else { INF as f32 }).collect();
    let m = w.max(h);
    let mut f = vec![0.0f64; m];
    let mut d = vec![0.0f64; m];
    let mut v = vec![0i32; m];
    let mut z = vec![0.0f64; m + 1];
    let mut pass = |n: usize, f: &[f64], d: &mut [f64]| {
        let mut k: usize = 0;
        v[0] = 0;
        z[0] = -INF;
        z[1] = INF;
        for q in 1..n {
            let qf = q as f64;
            let vk = v[k] as f64;
            let mut s = (f[q] + qf * qf - (f[v[k] as usize] + vk * vk)) / (2.0 * qf - 2.0 * vk);
            while s <= z[k] && k > 0 {
                k -= 1;
                let vk = v[k] as f64;
                s = (f[q] + qf * qf - (f[v[k] as usize] + vk * vk)) / (2.0 * qf - 2.0 * vk);
            }
            k += 1;
            v[k] = q as i32;
            z[k] = s;
            z[k + 1] = INF;
        }
        k = 0;
        for q in 0..n {
            while z[k + 1] < q as f64 {
                k += 1;
            }
            let p = v[k] as usize;
            let dq = q as f64 - p as f64;
            d[q] = dq * dq + f[p];
        }
    };
    for x in 0..w {
        for y in 0..h {
            f[y] = out[y * w + x] as f64;
        }
        pass(h, &f, &mut d);
        for y in 0..h {
            out[y * w + x] = d[y] as f32;
        }
    }
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            f[x] = out[row + x] as f64;
        }
        pass(w, &f, &mut d);
        for x in 0..w {
            out[row + x] = d[x] as f32;
        }
    }
    out
}

/// Half widths of a disc of radius r: pixels (dx, dy) with dx^2 + dy^2 <= r^2, as hw[|dy|] = max dx.
pub fn disc_table(r: f64) -> Vec<i32> {
    let m = r.floor() as usize;
    (0..=m)
        .map(|dy| {
            let dy = dy as f64;
            ((r * r - dy * dy).max(0.0).sqrt() + 1e-9).floor() as i32
        })
        .collect()
}

/// ORs a horizontal run [x0, x1] (inclusive) on row y, swelled by a disc, into `dst`.
fn stamp_run(dst: &mut [u8], w: usize, h: usize, y: i64, x0: i64, x1: i64, hw: &[i32]) {
    let m = hw.len() as i64 - 1;
    for dy in -m..=m {
        let yy = y + dy;
        if yy < 0 || yy >= h as i64 {
            continue;
        }
        let e = hw[dy.unsigned_abs() as usize] as i64;
        let mut a = x0 - e;
        let mut b = x1 + e;
        if a < 0 {
            a = 0;
        }
        if b > w as i64 - 1 {
            b = w as i64 - 1;
        }
        if a <= b {
            let base = yy as usize * w;
            dst[base + a as usize..base + b as usize + 1].fill(1);
        }
    }
}

/// A copy of `src` dilated by a disc of radius r (pixels within r of a set pixel are set).
pub fn dilate(src: &[u8], w: usize, h: usize, r: f64) -> Vec<u8> {
    let mut dst = src.to_vec();
    if r < 1.0 {
        return dst;
    }
    let hw = disc_table(r);
    let n = w * h;
    let find = |from: usize, val: u8| -> Option<usize> { src[from..].iter().position(|&b| b == val).map(|p| p + from) };
    let mut pos = find(0, 1);
    while let Some(p) = pos {
        if p >= n {
            break;
        }
        let y = p / w;
        let row_end = (y + 1) * w;
        let end = match find(p, 0) {
            Some(e) if e <= row_end => e,
            _ => row_end,
        };
        stamp_run(&mut dst, w, h, y as i64, (p - y * w) as i64, end as i64 - 1 - (y * w) as i64, &hw);
        pos = if end >= n { None } else { find(end, 1) };
    }
    dst
}

/// ORs a disc-swelled copy of each span (flat `y, x0, x1` triples, x1 inclusive) into `dst`.
pub fn stamp_spans(dst: &mut [u8], w: usize, h: usize, spans: &[i32], count: usize, r: f64) {
    let hw = disc_table(r);
    for i in 0..count {
        stamp_run(dst, w, h, spans[3 * i] as i64, spans[3 * i + 1] as i64, spans[3 * i + 2] as i64, &hw);
    }
}

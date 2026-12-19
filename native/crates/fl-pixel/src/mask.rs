//! Pixel selection masks: which art pixels of a pixel layer are selected (`src/select/mask.ts`). A mask is one byte per pixel,
//! 1 = selected, and never changed in place by these functions; each returns a new one. Pure.

use fl_pen::js_round;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mask {
    pub width: usize,
    pub height: usize,
    /// 1 = selected. With a soft edge this is where the cover is half or more.
    pub bits: Vec<u8>,
    /// How much of each pixel is selected, 0 to 255, when the edge is feathered. None means every selected pixel is fully in.
    pub soft: Option<Vec<u8>>,
}

impl Mask {
    pub fn empty(width: usize, height: usize) -> Mask {
        Mask { width, height, bits: vec![0; width * height], soft: None }
    }

    pub fn full(width: usize, height: usize) -> Mask {
        Mask { width, height, bits: vec![1; width * height], soft: None }
    }
}

/// How much of each pixel is selected, 0 to 255, whether or not the edge is soft.
pub fn cover_of(m: &Mask) -> Vec<u8> {
    match &m.soft {
        Some(s) => s.clone(),
        None => m.bits.iter().map(|&b| if b != 0 { 255 } else { 0 }).collect(),
    }
}

/// A mask made from cover: the bits are where it is half or more, and the cover is kept only if some of it is part way.
pub fn from_cover(width: usize, height: usize, cover: Vec<u8>) -> Mask {
    let mut bits = vec![0u8; cover.len()];
    let mut part = false;
    for (i, &k) in cover.iter().enumerate() {
        if k >= 128 {
            bits[i] = 1;
        }
        if k > 0 && k < 255 {
            part = true;
        }
    }
    if part { Mask { width, height, bits, soft: Some(cover) } } else { Mask { width, height, bits, soft: None } }
}

/// One pixel of `before` and `after` mixed by cover `k` (0 to 255). A clear pixel takes the other's colour, so nothing darkens.
pub fn mix_pixel(before: [u8; 4], after: [u8; 4], k: u8) -> [u8; 4] {
    if k >= 255 {
        return after;
    }
    let t = k as f64 / 255.0;
    let (ba, aa) = (before[3] as f64, after[3] as f64);
    let a = ba + (aa - ba) * t;
    if a <= 0.0 {
        return [0; 4];
    }
    let (wb, wa) = (ba * (1.0 - t), aa * t);
    let mut out = [0u8; 4];
    for c in 0..3 {
        out[c] = js_round((before[c] as f64 * wb + after[c] as f64 * wa) / (wb + wa)).clamp(0.0, 255.0) as u8;
    }
    out[3] = js_round(a).clamp(0.0, 255.0) as u8;
    out
}

/// An inclusive box of art pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Box4 {
    pub x0: i64,
    pub y0: i64,
    pub x1: i64,
    pub y1: i64,
}

/// How a new selection meets the one already there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectOp {
    Replace,
    Add,
    Subtract,
    Intersect,
}

/// Every pixel in the box (corners in any order, clamped to the grid).
pub fn rect_mask(width: usize, height: usize, ax: i64, ay: i64, bx: i64, by: i64) -> Mask {
    let mut m = Mask::empty(width, height);
    let (x0, x1) = (ax.min(bx).max(0), ax.max(bx).min(width as i64 - 1));
    let (y0, y1) = (ay.min(by).max(0), ay.max(by).min(height as i64 - 1));
    for y in y0..=y1 {
        if x1 >= x0 {
            for x in x0..=x1 {
                m.bits[y as usize * width + x as usize] = 1;
            }
        }
    }
    m
}

/// Every pixel whose centre is inside the polygon (even-odd rule), the points in art pixel units.
pub fn polygon_mask(width: usize, height: usize, pts: &[(f64, f64)]) -> Mask {
    let mut m = Mask::empty(width, height);
    let n = pts.len();
    if n < 3 {
        return m;
    }
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in pts {
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    }
    let ys = (min_y.floor() as i64).max(0);
    let ye = (max_y.ceil() as i64).min(height as i64 - 1);
    let mut xs: Vec<f64> = Vec::new();
    for y in ys..=ye {
        let cy = y as f64 + 0.5;
        xs.clear();
        let mut j = n - 1;
        for i in 0..n {
            let (a, b) = (pts[i], pts[j]);
            j = i;
            if (a.1 <= cy) == (b.1 <= cy) {
                continue;
            }
            xs.push(a.0 + ((cy - a.1) / (b.1 - a.1)) * (b.0 - a.0));
        }
        xs.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
        let mut k = 0;
        while k + 1 < xs.len() {
            let from = ((xs[k] - 0.5).ceil() as i64).max(0);
            let to = ((xs[k + 1] - 0.5).ceil() as i64).min(width as i64);
            for x in from..to {
                m.bits[y as usize * width + x as usize] = 1;
            }
            k += 2;
        }
    }
    m
}

/// The magic wand: pixels the same colour as the one at (x, y). Empty pixels all count as one colour.
/// Every pixel you can see (any cover at all): what a click with Select picks when it picks the whole layer.
pub fn seen_mask(pixels: &[u8], width: usize, height: usize) -> Mask {
    let mut m = Mask::empty(width, height);
    for p in 0..width * height {
        m.bits[p] = (pixels[p * 4 + 3] != 0) as u8;
    }
    m
}

/// The piece of seen pixels the one at (x, y) belongs to, corners counting as touching (pixel-art lines run on the slant). Empty when
/// that pixel is see-through.
pub fn piece_mask(pixels: &[u8], width: usize, height: usize, x: i64, y: i64) -> Mask {
    let mut m = Mask::empty(width, height);
    if x < 0 || y < 0 || x >= width as i64 || y >= height as i64 || pixels[(y as usize * width + x as usize) * 4 + 3] == 0 {
        return m;
    }
    let mut stack = vec![(x, y)];
    while let Some((px, py)) = stack.pop() {
        let p = py as usize * width + px as usize;
        if m.bits[p] != 0 || pixels[p * 4 + 3] == 0 {
            continue;
        }
        m.bits[p] = 1;
        for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
            let (nx, ny) = (px + dx, py + dy);
            if nx >= 0 && ny >= 0 && nx < width as i64 && ny < height as i64 {
                stack.push((nx, ny));
            }
        }
    }
    m
}

#[cfg(test)]
mod seen_tests {
    use super::*;

    /// A 4 by 3 grid with these pixels covered.
    fn grid(on: &[(usize, usize)]) -> Vec<u8> {
        let mut px = vec![0u8; 4 * 3 * 4];
        for &(x, y) in on {
            px[(y * 4 + x) * 4 + 3] = 255;
        }
        px
    }

    fn picked(m: &Mask) -> Vec<(usize, usize)> {
        (0..m.bits.len()).filter(|&p| m.bits[p] != 0).map(|p| (p % 4, p / 4)).collect()
    }

    #[test]
    fn seen_mask_takes_every_covered_pixel() {
        let px = grid(&[(0, 0), (3, 2)]);
        assert_eq!(picked(&seen_mask(&px, 4, 3)), vec![(0, 0), (3, 2)]);
    }

    #[test]
    fn piece_mask_follows_corners_and_stops_at_gaps() {
        // (0,0) and (1,1) touch at a corner; (3,0) is on its own.
        let px = grid(&[(0, 0), (1, 1), (3, 0)]);
        assert_eq!(picked(&piece_mask(&px, 4, 3, 1, 1)), vec![(0, 0), (1, 1)]);
        assert_eq!(picked(&piece_mask(&px, 4, 3, 3, 0)), vec![(3, 0)]);
    }

    #[test]
    fn piece_mask_of_a_clear_pixel_or_off_the_grid_is_empty() {
        let px = grid(&[(0, 0)]);
        assert!(picked(&piece_mask(&px, 4, 3, 2, 2)).is_empty());
        assert!(picked(&piece_mask(&px, 4, 3, -1, 0)).is_empty());
        assert!(picked(&piece_mask(&px, 4, 3, 9, 0)).is_empty());
    }
}

pub fn wand_mask(pixels: &[u8], width: usize, height: usize, x: i64, y: i64, tolerance: f64, contiguous: bool) -> Mask {
    let mut m = Mask::empty(width, height);
    if x < 0 || y < 0 || x >= width as i64 || y >= height as i64 {
        return m;
    }
    let tol = js_round(tolerance).clamp(0.0, 255.0);
    let at = (y as usize * width + x as usize) * 4;
    let (tr, tg, tb, ta) = (pixels[at] as f64, pixels[at + 1] as f64, pixels[at + 2] as f64, pixels[at + 3] as f64);
    let same = |p: usize| -> bool {
        let i = p * 4;
        let a = pixels[i + 3] as f64;
        if ta == 0.0 && a == 0.0 {
            return true;
        }
        if ta == 0.0 || a == 0.0 {
            return (a - ta).abs() <= tol;
        }
        (pixels[i] as f64 - tr).abs() <= tol && (pixels[i + 1] as f64 - tg).abs() <= tol && (pixels[i + 2] as f64 - tb).abs() <= tol && (a - ta).abs() <= tol
    };
    if !contiguous {
        for p in 0..width * height {
            if same(p) {
                m.bits[p] = 1;
            }
        }
        return m;
    }
    let mut stack = vec![y as usize * width + x as usize];
    while let Some(p) = stack.pop() {
        if m.bits[p] != 0 {
            continue;
        }
        let row = p / width;
        let (mut l, mut r) = (p - row * width, p - row * width);
        while l > 0 && m.bits[row * width + l - 1] == 0 && same(row * width + l - 1) {
            l -= 1;
        }
        while r < width - 1 && m.bits[row * width + r + 1] == 0 && same(row * width + r + 1) {
            r += 1;
        }
        for i in l..=r {
            m.bits[row * width + i] = 1;
        }
        for ny in [row as i64 - 1, row as i64 + 1] {
            if ny < 0 || ny >= height as i64 {
                continue;
            }
            let mut open = false;
            for i in l..=r {
                let q = ny as usize * width + i;
                let ok = m.bits[q] == 0 && same(q);
                if ok && !open {
                    stack.push(q);
                }
                open = ok;
            }
        }
    }
    m
}

/// A new selection `b` combined with the old one `a` (None = nothing selected yet).
pub fn combine_masks(a: Option<&Mask>, b: Mask, op: SelectOp) -> Mask {
    let fits = a.is_some_and(|a| a.width == b.width && a.height == b.height);
    if op == SelectOp::Replace {
        return b;
    }
    let Some(a) = a.filter(|_| fits) else { return if op == SelectOp::Add { b } else { Mask::empty(b.width, b.height) } };
    if a.soft.is_some() || b.soft.is_some() {
        let (x, y) = (cover_of(a), cover_of(&b));
        let cover: Vec<u8> = (0..x.len())
            .map(|i| match op {
                SelectOp::Add => x[i].max(y[i]),
                SelectOp::Subtract => x[i].min(255 - y[i]),
                _ => x[i].min(y[i]),
            })
            .collect();
        return from_cover(a.width, a.height, cover);
    }
    let bits = a
        .bits
        .iter()
        .zip(&b.bits)
        .map(|(&x, &y)| match op {
            SelectOp::Add => x | y,
            SelectOp::Subtract => x & (y ^ 1),
            _ => x & y,
        })
        .collect();
    Mask { width: a.width, height: a.height, bits, soft: None }
}

pub fn invert_mask(m: &Mask) -> Mask {
    if m.soft.is_some() {
        let cover: Vec<u8> = cover_of(m).iter().map(|k| 255 - k).collect();
        return from_cover(m.width, m.height, cover);
    }
    Mask { width: m.width, height: m.height, bits: m.bits.iter().map(|b| b ^ 1).collect(), soft: None }
}

pub fn mask_count(m: &Mask) -> usize {
    m.bits.iter().map(|&b| b as usize).sum()
}

pub fn mask_empty(m: Option<&Mask>) -> bool {
    m.is_none_or(|m| m.bits.iter().all(|&b| b == 0))
}

/// The box round every selected pixel, or none.
pub fn mask_bounds(m: &Mask) -> Option<Box4> {
    let (mut x0, mut y0, mut x1, mut y1) = (m.width as i64, m.height as i64, -1i64, -1i64);
    for y in 0..m.height {
        let row = &m.bits[y * m.width..(y + 1) * m.width];
        let Some(first) = row.iter().position(|&b| b != 0) else { continue };
        let last = row.iter().rposition(|&b| b != 0).unwrap_or(first);
        x0 = x0.min(first as i64);
        x1 = x1.max(last as i64);
        y0 = y0.min(y as i64);
        y1 = y as i64;
    }
    (x1 >= 0).then_some(Box4 { x0, y0, x1, y1 })
}

pub fn mask_has(m: &Mask, x: i64, y: i64) -> bool {
    x >= 0 && y >= 0 && x < m.width as i64 && y < m.height as i64 && m.bits[y as usize * m.width + x as usize] == 1
}

/// The mask moved by whole pixels; whatever goes off the grid is dropped.
pub fn shift_mask(m: &Mask, dx: i64, dy: i64) -> Mask {
    if dx == 0 && dy == 0 {
        return m.clone();
    }
    let (w, h) = (m.width as i64, m.height as i64);
    let mut out = Mask::empty(m.width, m.height);
    if m.soft.is_some() {
        out.soft = Some(vec![0; m.width * m.height]);
    }
    for y in 0..h {
        let ny = y + dy;
        if ny < 0 || ny >= h {
            continue;
        }
        let (x0, x1) = ((-dx).max(0), w.min(w - dx));
        if x1 <= x0 {
            continue;
        }
        for x in x0..x1 {
            let (from, to) = ((y * w + x) as usize, (ny * w + x + dx) as usize);
            out.bits[to] = m.bits[from];
            if let (Some(o), Some(s)) = (out.soft.as_mut(), m.soft.as_ref()) {
                o[to] = s[from];
            }
        }
    }
    out
}

/// The selection's outline as line segments between selected and unselected pixels, in art pixel units: x0, y0, x1, y1 each.
pub fn mask_edges(m: &Mask) -> Vec<(f64, f64, f64, f64)> {
    let (w, h) = (m.width as i64, m.height as i64);
    let at = |x: i64, y: i64| if x >= 0 && y >= 0 && x < w && y < h { m.bits[(y * w + x) as usize] } else { 0 };
    let mut out = Vec::new();
    for y in 0..=h {
        let mut start = -1i64;
        for x in 0..=w {
            let edge = x < w && at(x, y - 1) != at(x, y);
            if edge && start < 0 {
                start = x;
            } else if !edge && start >= 0 {
                out.push((start as f64, y as f64, x as f64, y as f64));
                start = -1;
            }
        }
    }
    for x in 0..=w {
        let mut start = -1i64;
        for y in 0..=h {
            let edge = y < h && at(x - 1, y) != at(x, y);
            if edge && start < 0 {
                start = y;
            } else if !edge && start >= 0 {
                out.push((x as f64, start as f64, x as f64, y as f64));
                start = -1;
            }
        }
    }
    out
}

/// Only the selected pixels (the rest clear).
pub fn extract_pixels(pixels: &[u8], m: &Mask) -> Vec<u8> {
    let mut out = vec![0u8; pixels.len()];
    for i in 0..m.bits.len() {
        match &m.soft {
            Some(s) => {
                let k = s[i];
                if k == 0 {
                    continue;
                }
                out[i * 4..i * 4 + 3].copy_from_slice(&pixels[i * 4..i * 4 + 3]);
                out[i * 4 + 3] = js_round(pixels[i * 4 + 3] as f64 * k as f64 / 255.0) as u8;
            }
            None => {
                if m.bits[i] != 0 {
                    out[i * 4..i * 4 + 4].copy_from_slice(&pixels[i * 4..i * 4 + 4]);
                }
            }
        }
    }
    out
}

/// The pixels with the selected ones cleared.
pub fn clear_pixels(pixels: &[u8], m: &Mask) -> Vec<u8> {
    let mut out = pixels.to_vec();
    for i in 0..m.bits.len() {
        match &m.soft {
            Some(s) => {
                let k = s[i];
                if k == 0 {
                    continue;
                }
                let a = js_round(out[i * 4 + 3] as f64 * (255 - k) as f64 / 255.0) as u8;
                if a == 0 {
                    out[i * 4..i * 4 + 3].fill(0);
                }
                out[i * 4 + 3] = a;
            }
            None => {
                if m.bits[i] != 0 {
                    out[i * 4..i * 4 + 4].fill(0);
                }
            }
        }
    }
    out
}

/// `after` inside the selection and `before` outside it: how every edit is kept to the selection.
pub fn clip_to_mask(before: &[u8], after: &[u8], m: &Mask) -> Vec<u8> {
    let mut out = before.to_vec();
    for i in 0..m.bits.len() {
        let o = i * 4;
        match &m.soft {
            Some(s) => {
                if s[i] != 0 {
                    let c = mix_pixel([before[o], before[o + 1], before[o + 2], before[o + 3]], [after[o], after[o + 1], after[o + 2], after[o + 3]], s[i]);
                    out[o..o + 4].copy_from_slice(&c);
                }
            }
            None => {
                if m.bits[i] != 0 {
                    out[o..o + 4].copy_from_slice(&after[o..o + 4]);
                }
            }
        }
    }
    out
}

/// `src` moved by (dx, dy) and laid over `base`. Its clear pixels let the base show through.
pub fn overlay_pixels(base: &[u8], src: &[u8], width: usize, height: usize, dx: i64, dy: i64) -> Vec<u8> {
    let mut out = base.to_vec();
    for y in 0..height as i64 {
        let ny = y + dy;
        if ny < 0 || ny >= height as i64 {
            continue;
        }
        for x in 0..width as i64 {
            let j = (y as usize * width + x as usize) * 4;
            if src[j..j + 4] == [0, 0, 0, 0] {
                continue;
            }
            let nx = x + dx;
            if nx < 0 || nx >= width as i64 {
                continue;
            }
            let i = (ny as usize * width + nx as usize) * 4;
            if src[j + 3] == 255 || out[i + 3] == 0 {
                out[i..i + 4].copy_from_slice(&src[j..j + 4]);
            } else {
                // Part see-through over something: blend, so soft edges stay soft.
                let a = src[j + 3] as f64 / 255.0;
                let b = out[i + 3] as f64 / 255.0;
                let oa = a + b * (1.0 - a);
                for c in 0..3 {
                    out[i + c] = u8_clamped((src[j + c] as f64 * a + out[i + c] as f64 * b * (1.0 - a)) / oa);
                }
                out[i + 3] = u8_clamped(oa * 255.0);
            }
        }
    }
    out
}

/// The mask as an image (selected = opaque white).
pub fn mask_to_image(m: &Mask) -> Vec<u8> {
    let mut out = vec![0u8; m.bits.len() * 4];
    for i in 0..m.bits.len() {
        match &m.soft {
            Some(s) => {
                if s[i] != 0 {
                    out[i * 4..i * 4 + 3].fill(255);
                    out[i * 4 + 3] = s[i];
                }
            }
            None => {
                if m.bits[i] != 0 {
                    out[i * 4..i * 4 + 4].fill(255);
                }
            }
        }
    }
    out
}

/// Every pixel that isn't clear.
pub fn mask_from_alpha(pixels: &[u8], width: usize, height: usize) -> Mask {
    let mut m = Mask::empty(width, height);
    for i in 0..m.bits.len() {
        if pixels[i * 4 + 3] != 0 {
            m.bits[i] = 1;
        }
    }
    m
}

/// What a `Uint8ClampedArray` stores for a number: clamped, and rounded to the nearest whole number (halves to the even one).
pub fn u8_clamped(v: f64) -> u8 {
    if v.is_nan() { 0 } else { v.clamp(0.0, 255.0).round_ties_even() as u8 }
}

/// A mask on another grid: the part that fits stays where it is, at the top left (`resizeMask`).
pub fn resize_mask(m: &Mask, width: usize, height: usize) -> Mask {
    if m.width == width && m.height == height {
        return m.clone();
    }
    let mut out = Mask::empty(width, height);
    if m.soft.is_some() {
        out.soft = Some(vec![0; width * height]);
    }
    let w = width.min(m.width);
    for y in 0..height.min(m.height) {
        out.bits[y * width..y * width + w].copy_from_slice(&m.bits[y * m.width..y * m.width + w]);
        if let (Some(o), Some(src)) = (out.soft.as_mut(), m.soft.as_ref()) {
            o[y * width..y * width + w].copy_from_slice(&src[y * m.width..y * m.width + w]);
        }
    }
    out
}

/// Pixels on another grid, the same way (`resizePixels`).
pub fn resize_pixels(pixels: &[u8], width: usize, height: usize, to_w: usize, to_h: usize) -> Vec<u8> {
    if width == to_w && height == to_h {
        return pixels.to_vec();
    }
    let mut out = vec![0u8; to_w * to_h * 4];
    let w = width.min(to_w) * 4;
    for y in 0..height.min(to_h) {
        out[y * to_w * 4..y * to_w * 4 + w].copy_from_slice(&pixels[y * width * 4..y * width * 4 + w]);
    }
    out
}

/// The most a selection can grow, shrink or feather by in one go, in art pixels.
pub const MAX_REACH: f64 = 100.0;

/// The mask with its edge pushed out (r above 0) or in (r below 0) by that many pixels, as a hard edge (`growMask`).
pub fn grow_mask(m: &Mask, r: f64) -> Mask {
    let n = MAX_REACH.min(js_round(r.abs()));
    let (w, h) = (m.width, m.height);
    // Work on the part that is in (half cover or more); a soft edge is cut sharp first.
    if n < 1.0 {
        return Mask { width: w, height: h, bits: m.bits.clone(), soft: None };
    }
    if r > 0.0 {
        return Mask { width: w, height: h, bits: fl_geom::morph::dilate(&m.bits, w, h, n), soft: None };
    }
    let out: Vec<u8> = m.bits.iter().map(|b| b ^ 1).collect();
    // The edge of the picture doesn't eat in: only unselected pixels inside it push the selection back.
    let grown = fl_geom::morph::dilate(&out, w, h, n);
    Mask { width: w, height: h, bits: grown.iter().map(|b| b ^ 1).collect(), soft: None }
}

/// Coverage on a straight line of weights that add to 1: a bell curve of width `sigma`, cut at three sigma (`bellWeights`, 32 bit like the original).
pub fn bell_weights(sigma: f64) -> Vec<f32> {
    let reach = ((sigma * 3.0).ceil() as i64).max(1);
    let mut k = vec![0f32; (reach * 2 + 1) as usize];
    let mut sum = 0.0f64;
    for i in -reach..=reach {
        let v = (-((i * i) as f64) / (2.0 * sigma * sigma)).exp();
        k[(i + reach) as usize] = v as f32;
        sum += v;
    }
    for v in k.iter_mut() {
        *v = (*v as f64 / sum) as f32;
    }
    k
}

/// The edge made soft: the cover fades over about twice `radius` pixels, centred on where the edge was, so a feather of 4 fades from 4 pixels in
/// to 4 pixels out. Past the edge of the picture counts as more of the nearest pixel. A radius under half a pixel returns the mask as it was.
pub fn feather_mask(m: &Mask, radius: f64) -> Mask {
    let r = MAX_REACH.min(radius.max(0.0));
    if r < 0.5 {
        return m.clone();
    }
    let (w, h) = (m.width, m.height);
    let k = bell_weights(r / 2.0);
    let reach = ((k.len() - 1) / 2) as i64;
    let src = cover_of(m);
    let mut tmp = vec![0f32; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut v = 0.0f64;
            for i in -reach..=reach {
                let at = (x as i64 + i).clamp(0, w as i64 - 1) as usize;
                v += src[row + at] as f64 * k[(i + reach) as usize] as f64;
            }
            tmp[row + x] = v as f32;
        }
    }
    let mut out = vec![0u8; w * h];
    for x in 0..w {
        for y in 0..h {
            let mut v = 0.0f64;
            for i in -reach..=reach {
                let at = (y as i64 + i).clamp(0, h as i64 - 1) as usize;
                v += tmp[at * w + x] as f64 * k[(i + reach) as usize] as f64;
            }
            out[y * w + x] = js_round(v) as u8;
        }
    }
    from_cover(w, h, out)
}

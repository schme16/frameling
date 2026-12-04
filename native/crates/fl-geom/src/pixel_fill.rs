//! Flood fill for pixel drawings (RGBA bytes). Pure: the input array is never touched. A port of
//! `src/geometry/pixel-fill.ts`.

use crate::js::{max, min, round};

/// Red, green, blue, alpha, a byte each.
pub type Rgba = [u8; 4];

/// `#rgb`, `#rrggbb` or `#rrggbbaa` to RGBA bytes. Anything unreadable is opaque black.
pub fn parse_color(c: &str) -> Rgba {
    let t = c.trim_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}');
    let t = t.strip_prefix('#').unwrap_or(t);
    let mut h: Vec<char> = t.chars().collect();
    if h.len() == 3 || h.len() == 4 {
        h = h.iter().flat_map(|&x| [x, x]).collect();
    }
    if !(h.len() == 6 || h.len() == 8) || !h.iter().all(|c| c.is_ascii_hexdigit()) {
        return [0, 0, 0, 255];
    }
    let n = |i: usize| (h[i].to_digit(16).unwrap() * 16 + h[i + 1].to_digit(16).unwrap()) as u8;
    [n(0), n(2), n(4), if h.len() == 8 { n(6) } else { 255 }]
}

/// Which pixels a fill takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillMode {
    /// The connected area (4-way).
    #[default]
    Contiguous,
    /// Every pixel of the same colour.
    All,
}

/// What a pixel fill is told besides the colour.
#[derive(Debug, Clone, Copy, Default)]
pub struct PixelFillOptions<'a> {
    /// `Contiguous` fills the connected area (4-way); `All` recolours every pixel of the same colour.
    pub mode: FillMode,
    /// Tile mode: the area carries on across the edges (left meets right, top meets bottom).
    pub wrap: bool,
    /// How different a colour can be and still count as the clicked one, 0 (exact) to 255 per channel. Default 0.
    pub tolerance: Option<f64>,
    /// One byte per pixel; 1 is a wall (a line drawn on another layer). The fill never crosses or paints a wall.
    pub walls: Option<&'a [u8]>,
}

/// What a fill made.
#[derive(Debug, Clone, PartialEq)]
pub struct PixelFillResult {
    /// A new array.
    pub pixels: Vec<u8>,
    /// How many pixels changed.
    pub changed: usize,
}

/// Replaces the colour at (x, y) with `color`. By default only exact matches count (fully transparent pixels all count
/// as the same colour, whatever their hidden RGB); `tolerance` lets close colours count too, and `walls` marks pixels
/// the fill stops at.
pub fn flood_fill_pixels(src: &[u8], width: usize, height: usize, x: i64, y: i64, color: Rgba, opts: &PixelFillOptions) -> PixelFillResult {
    let mut out = src.to_vec();
    if x < 0 || y < 0 || x >= width as i64 || y >= height as i64 {
        return PixelFillResult { pixels: out, changed: 0 };
    }
    let (x, y) = (x as usize, y as usize);
    let at = (y * width + x) * 4;
    let (tr, tg, tb, ta) = (src[at], src[at + 1], src[at + 2], src[at + 3]);
    let [nr, ng, nb, na] = color;
    let walls = opts.walls.filter(|w| w.len() == width * height);
    // A click on a wall fills nothing.
    if walls.is_some_and(|w| w[y * width + x] != 0) {
        return PixelFillResult { pixels: out, changed: 0 };
    }
    let tol = max(0.0, min(255.0, round(opts.tolerance.unwrap_or(0.0))));
    let diff = |a: u8, b: u8| (a as f64 - b as f64).abs();
    let same = |i: usize| -> bool {
        if walls.is_some_and(|w| w[i >> 2] != 0) {
            return false;
        }
        if tol == 0.0 {
            return if ta == 0 { src[i + 3] == 0 } else { src[i] == tr && src[i + 1] == tg && src[i + 2] == tb && src[i + 3] == ta };
        }
        let a = src[i + 3];
        if ta == 0 && a == 0 {
            return true;
        }
        if ta == 0 || a == 0 {
            return diff(a, ta) <= tol;
        }
        diff(src[i], tr) <= tol && diff(src[i + 1], tg) <= tol && diff(src[i + 2], tb) <= tol && diff(a, ta) <= tol
    };
    // Painting the colour it already is changes nothing (with a tolerance, near colours still get tidied to it).
    if tol == 0.0 && (if ta == 0 { na == 0 } else { tr == nr && tg == ng && tb == nb && ta == na }) {
        return PixelFillResult { pixels: out, changed: 0 };
    }
    let mut changed = 0usize;
    let mut paint = |out: &mut [u8], i: usize| {
        if out[i] == nr && out[i + 1] == ng && out[i + 2] == nb && out[i + 3] == na {
            return;
        }
        out[i] = nr;
        out[i + 1] = ng;
        out[i + 2] = nb;
        out[i + 3] = na;
        changed += 1;
    };
    if opts.mode == FillMode::All {
        let mut i = 0;
        while i < src.len() {
            if same(i) {
                paint(&mut out, i);
            }
            i += 4;
        }
        return PixelFillResult { pixels: out, changed };
    }
    let mut seen = vec![0u8; width * height];
    if opts.wrap {
        // Neighbours wrap around. Tiles are small, so a plain 4-way walk is plenty.
        let mut todo = vec![y * width + x];
        while let Some(k) = todo.pop() {
            if seen[k] != 0 || !same(k * 4) {
                continue;
            }
            seen[k] = 1;
            paint(&mut out, k * 4);
            let cx = k % width;
            let cy = (k - cx) / width;
            todo.push(cy * width + ((cx + 1) % width));
            todo.push(cy * width + ((cx + width - 1) % width));
            todo.push(((cy + 1) % height) * width + cx);
            todo.push(((cy + height - 1) % height) * width + cx);
        }
        return PixelFillResult { pixels: out, changed };
    }
    let mut stack: Vec<(usize, usize)> = vec![(x, y)];
    while let Some((sx, sy)) = stack.pop() {
        let row = sy * width;
        if seen[row + sx] != 0 || !same((row + sx) * 4) {
            continue;
        }
        let mut a = sx;
        while a > 0 && seen[row + a - 1] == 0 && same((row + a - 1) * 4) {
            a -= 1;
        }
        let mut b = sx;
        while b < width - 1 && seen[row + b + 1] == 0 && same((row + b + 1) * 4) {
            b += 1;
        }
        for i in a..=b {
            seen[row + i] = 1;
            paint(&mut out, (row + i) * 4);
        }
        for ny in [sy as i64 - 1, sy as i64 + 1] {
            if ny < 0 || ny >= height as i64 {
                continue;
            }
            let ny = ny as usize;
            let mut in_run = false;
            for i in a..=b {
                let ok = seen[ny * width + i] == 0 && same((ny * width + i) * 4);
                if ok && !in_run {
                    stack.push((i, ny));
                }
                in_run = ok;
            }
        }
    }
    PixelFillResult { pixels: out, changed }
}

/// Every pixel that is the `target` colour (or close to it, by `tolerance` per channel; see-through pixels all count as one colour) takes
/// `color`, joined up or not. The same rule as a fill of `FillMode::All`, for a colour read from somewhere other than this picture
/// (the recolour bucket reaching other frames and layers).
pub fn recolour_like(src: &[u8], target: Rgba, color: Rgba, tolerance: f64) -> PixelFillResult {
    let [tr, tg, tb, ta] = target;
    let [nr, ng, nb, na] = color;
    let tol = max(0.0, min(255.0, round(tolerance)));
    let diff = |a: u8, b: u8| (a as f64 - b as f64).abs();
    let same = |p: &[u8]| -> bool {
        if tol == 0.0 {
            return if ta == 0 { p[3] == 0 } else { p[0] == tr && p[1] == tg && p[2] == tb && p[3] == ta };
        }
        if ta == 0 && p[3] == 0 {
            return true;
        }
        if ta == 0 || p[3] == 0 {
            return diff(p[3], ta) <= tol;
        }
        diff(p[0], tr) <= tol && diff(p[1], tg) <= tol && diff(p[2], tb) <= tol && diff(p[3], ta) <= tol
    };
    let mut out = src.to_vec();
    let mut changed = 0usize;
    for p in out.chunks_exact_mut(4) {
        if same(p) && !(p[0] == nr && p[1] == ng && p[2] == nb && p[3] == na) {
            p.copy_from_slice(&[nr, ng, nb, na]);
            changed += 1;
        }
    }
    PixelFillResult { pixels: out, changed }
}

/// Flood fills from several points in turn (a click and its mirror images), each on the result of the one before.
/// Points off the grid are skipped. `changed` is the total.
pub fn flood_fill_points(src: &[u8], width: usize, height: usize, points: &[(i64, i64)], color: Rgba, opts: &PixelFillOptions) -> PixelFillResult {
    let mut pixels: Vec<u8> = src.to_vec();
    let mut changed = 0;
    for &(x, y) in points {
        let r = flood_fill_pixels(&pixels, width, height, x, y, color, opts);
        if r.changed == 0 {
            continue;
        }
        pixels = r.pixels;
        changed += r.changed;
    }
    PixelFillResult { pixels, changed }
}

/// The most of the picture a layer can cover and still count as line art; past that it is a backdrop.
pub const BACKDROP_SHARE: f64 = 0.6;
/// How much of a pixel a line must cover (alpha, 0 to 255) to count as a wall.
pub const WALL_ALPHA: u8 = 32;

/// The walls for the bucket from other layers' pixels (each `w x h` RGBA, already drawn at this layer's pixel size):
/// a pixel is a wall where any layer has ink. A layer covering most of the picture is a backdrop, not line art, so it
/// is left out; otherwise a background would wall everything in. Returns `None` when there are no walls at all.
pub fn walls_from_layers(layers: &[&[u8]], w: usize, h: usize) -> Option<Vec<u8>> {
    let total = w * h;
    let mut walls = vec![0u8; total];
    let mut any = false;
    for px in layers {
        if px.len() < total * 4 {
            continue;
        }
        let ink = (0..total).filter(|&p| px[p * 4 + 3] >= WALL_ALPHA).count();
        if ink == 0 || ink as f64 > total as f64 * BACKDROP_SHARE {
            continue;
        }
        for p in 0..total {
            if px[p * 4 + 3] >= WALL_ALPHA {
                walls[p] = 1;
            }
        }
        any = true;
    }
    if any { Some(walls) } else { None }
}

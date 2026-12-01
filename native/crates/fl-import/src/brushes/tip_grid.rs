//! The picture tip editor's working copy (`src/brushes/tipGrid.ts`): a small grid of RGBA cells (up to 32 by 32, the most a picture tip holds) that
//! can be painted on, flipped, turned and filled, then turned back into the `PixelStamp` the pixel brush paints with. Every edit returns a new grid,
//! so undo is a list of them. Also makes a grid from a picture the person supplies (shrunk to fit, never bigger than 32 by 32 in memory). Held to
//! goldens from today's TypeScript (`goldens/pixelrest3/tip-grid.json.gz`).

use super::tip::tip_from_default;
use fl_dab::js_round;
use fl_dab::stamp::{parse_colour, PixelStamp, MAX_STAMP};
use std::collections::{HashMap, HashSet};

pub const MIN_GRID: usize = 1;
pub const MAX_GRID: usize = MAX_STAMP;

/// Cells fainter than this (out of 255) are empty.
const FAINT: u8 = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct TipGrid {
    pub w: usize,
    pub h: usize,
    /// w * h cells of red, green, blue, alpha. Alpha is how much paint the cell lays down.
    pub rgba: Vec<u8>,
}

pub type Cell = [u8; 4];

fn clamp_side(n: f64) -> usize {
    let v = if n.is_finite() { js_round(n) } else { MIN_GRID as f64 };
    v.clamp(MIN_GRID as f64, MAX_GRID as f64) as usize
}

fn at(g: &TipGrid, x: usize, y: usize) -> usize {
    (y * g.w + x) * 4
}

fn inside(g: &TipGrid, x: i64, y: i64) -> bool {
    x >= 0 && y >= 0 && (x as usize) < g.w && (y as usize) < g.h
}

pub fn new_grid(w: f64, h: f64) -> TipGrid {
    let (gw, gh) = (clamp_side(w), clamp_side(h));
    TipGrid { w: gw, h: gh, rgba: vec![0; gw * gh * 4] }
}

pub fn is_empty(g: &TipGrid) -> bool {
    g.rgba.chunks_exact(4).all(|c| c[3] <= FAINT)
}

pub fn cell_at(g: &TipGrid, x: i64, y: i64) -> Cell {
    if !inside(g, x, y) {
        return [0; 4];
    }
    let i = at(g, x as usize, y as usize);
    [g.rgba[i], g.rgba[i + 1], g.rgba[i + 2], g.rgba[i + 3]]
}

/// Puts one cell in the grid, in place (the editor copies the grid first). Off the grid does nothing.
pub fn set_cell(g: &mut TipGrid, x: i64, y: i64, c: Cell) {
    if !inside(g, x, y) {
        return;
    }
    let i = at(g, x as usize, y as usize);
    g.rgba[i..i + 4].copy_from_slice(&c);
}

/// A straight line of cells from one cell to another, in place, with no gaps however fast the pointer moved.
pub fn paint_line(g: &mut TipGrid, x0: f64, y0: f64, x1: f64, y1: f64, c: Cell) {
    let (mut x, mut y) = (js_round(x0) as i64, js_round(y0) as i64);
    let (ex, ey) = (js_round(x1) as i64, js_round(y1) as i64);
    let dx = (ex - x).abs();
    let dy = -(ey - y).abs();
    let sx = if x < ex { 1 } else { -1 };
    let sy = if y < ey { 1 } else { -1 };
    let mut err = dx + dy;
    for _ in 0..4 * MAX_GRID {
        set_cell(g, x, y, c);
        if x == ex && y == ey {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

/// Fills the patch of like cells under (x, y) with a colour, four ways, in place. Returns how many cells changed.
pub fn fill_from(g: &mut TipGrid, x: i64, y: i64, c: Cell) -> usize {
    if !inside(g, x, y) {
        return 0;
    }
    let from = cell_at(g, x, y);
    if from == c {
        return 0;
    }
    // Empty cells all count as one colour, whatever red, green and blue they carry.
    let is_clear = from[3] <= FAINT;
    let matches = |p: Cell| if is_clear { p[3] <= FAINT } else { p == from };
    let mut stack = vec![y as usize * g.w + x as usize];
    let mut n = 0;
    while let Some(k) = stack.pop() {
        let (cx, cy) = (k % g.w, k / g.w);
        if !matches(cell_at(g, cx as i64, cy as i64)) {
            continue;
        }
        set_cell(g, cx as i64, cy as i64, c);
        n += 1;
        if cx > 0 {
            stack.push(k - 1);
        }
        if cx < g.w - 1 {
            stack.push(k + 1);
        }
        if cy > 0 {
            stack.push(k - g.w);
        }
        if cy < g.h - 1 {
            stack.push(k + g.w);
        }
    }
    n
}

pub fn flip_across(g: &TipGrid) -> TipGrid {
    let mut o = new_grid(g.w as f64, g.h as f64);
    for y in 0..g.h {
        for x in 0..g.w {
            set_cell(&mut o, (g.w - 1 - x) as i64, y as i64, cell_at(g, x as i64, y as i64));
        }
    }
    o
}

pub fn flip_down(g: &TipGrid) -> TipGrid {
    let mut o = new_grid(g.w as f64, g.h as f64);
    for y in 0..g.h {
        for x in 0..g.w {
            set_cell(&mut o, x as i64, (g.h - 1 - y) as i64, cell_at(g, x as i64, y as i64));
        }
    }
    o
}

/// A quarter turn clockwise (the sides swap).
pub fn turn_right(g: &TipGrid) -> TipGrid {
    let mut o = new_grid(g.h as f64, g.w as f64);
    for y in 0..g.h {
        for x in 0..g.w {
            set_cell(&mut o, (g.h - 1 - y) as i64, x as i64, cell_at(g, x as i64, y as i64));
        }
    }
    o
}

/// Moves everything by whole cells; what goes off the edge is lost, and what comes in is empty.
pub fn shift(g: &TipGrid, dx: i64, dy: i64) -> TipGrid {
    let mut o = new_grid(g.w as f64, g.h as f64);
    for y in 0..g.h {
        for x in 0..g.w {
            set_cell(&mut o, x as i64 + dx, y as i64 + dy, cell_at(g, x as i64, y as i64));
        }
    }
    o
}

/// Turns paint into clear and clear into paint (in `c`), cell by cell: a negative of the shape. Shades flip too.
pub fn invert_shape(g: &TipGrid, c: Cell) -> TipGrid {
    let mut o = new_grid(g.w as f64, g.h as f64);
    for y in 0..g.h {
        for x in 0..g.w {
            let p = cell_at(g, x as i64, y as i64);
            let a = if p[3] <= FAINT { 255 } else { 255 - p[3] };
            let cell = if a <= FAINT { [0; 4] } else if p[3] <= FAINT { [c[0], c[1], c[2], a] } else { [p[0], p[1], p[2], a] };
            set_cell(&mut o, x as i64, y as i64, cell);
        }
    }
    o
}

/// Every cell with more than `level` paint becomes full and every other one empty: no shades left, so the edge is crisp.
pub fn harden(g: &TipGrid, level: u8) -> TipGrid {
    let mut o = g.clone();
    for c in o.rgba.chunks_exact_mut(4) {
        if c[3] >= level {
            c[3] = 255;
        } else {
            c.copy_from_slice(&[0, 0, 0, 0]);
        }
    }
    o
}

/// The grid on a canvas of another size, the drawing kept in the middle (or as near as the sides allow).
pub fn resize_grid(g: &TipGrid, w: f64, h: f64) -> TipGrid {
    let mut o = new_grid(w, h);
    let ox = ((o.w as f64 - g.w as f64) / 2.0).floor() as i64;
    let oy = ((o.h as f64 - g.h as f64) / 2.0).floor() as i64;
    for y in 0..g.h {
        for x in 0..g.w {
            set_cell(&mut o, x as i64 + ox, y as i64 + oy, cell_at(g, x as i64, y as i64));
        }
    }
    o
}

/// How many different colours the paint in the grid has.
pub fn colour_count(g: &TipGrid) -> usize {
    let mut seen = HashSet::new();
    for c in g.rgba.chunks_exact(4) {
        if c[3] > FAINT {
            seen.insert(((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32);
        }
    }
    seen.len()
}

// ---------------------------------------------------------------- to and from a stamp

/// The grid a picture tip is drawn on: its own colours when it keeps them, else black with the amount of paint as see-through.
pub fn grid_from_stamp(st: &PixelStamp) -> TipGrid {
    let mut g = new_grid(st.w as f64, st.h as f64);
    let cols: Vec<[u8; 4]> = st.colours.iter().map(|c| parse_colour(c)).collect();
    for y in 0..st.h {
        for x in 0..st.w {
            let k = st.cells[y * st.w + x] as usize;
            if k == 0 {
                continue;
            }
            let rgba = cols[k - 1];
            if st.keep {
                set_cell(&mut g, x as i64, y as i64, rgba);
            } else {
                set_cell(&mut g, x as i64, y as i64, [0, 0, 0, if st.soft { rgba[3] } else { 255 }]);
            }
        }
    }
    g
}

pub struct MadeTip {
    pub stamp: PixelStamp,
    /// The longer side of what you can see: the brush size that puts the picture down pixel for pixel.
    pub size: f64,
}

fn bounds(g: &TipGrid) -> Option<(usize, usize, usize, usize)> {
    let (mut x0, mut y0, mut x1, mut y1) = (g.w, g.h, 0usize, 0usize);
    let mut any = false;
    for y in 0..g.h {
        for x in 0..g.w {
            if g.rgba[at(g, x, y) + 3] > FAINT {
                any = true;
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    any.then_some((x0, y0, x1, y1))
}

/// The picture tip the grid makes. `colour` true keeps its colours (when it has more than one), false paints its shape in the colour you pick, with
/// the see-through of each cell as how much paint it lays down. None when nothing is drawn. The empty margin is trimmed, so "size" means the part
/// you can see.
pub fn stamp_from_grid(g: &TipGrid, colour: bool) -> Option<MadeTip> {
    let (bx0, by0, bx1, by1) = bounds(g)?;
    let (w, h) = (bx1 - bx0 + 1, by1 - by0 + 1);
    let size = w.max(h) as f64;
    if colour {
        let mut read = |x: usize, y: usize, out: &mut [f64; 4]| {
            let i = at(g, x, y);
            for k in 0..4 {
                out[k] = g.rgba[i + k] as f64;
            }
        };
        let t = tip_from_default(g.w, g.h, &mut read, true).ok()?;
        let size = t.stamp.w.max(t.stamp.h) as f64;
        return Some(MadeTip { stamp: t.stamp, size });
    }
    let mut crisp = true;
    'outer: for y in by0..=by1 {
        for x in bx0..=bx1 {
            let a = g.rgba[at(g, x, y) + 3];
            if a > FAINT && a < 250 {
                crisp = false;
                break 'outer;
            }
        }
    }
    let mut colours: Vec<String> = Vec::new();
    let mut index: HashMap<String, u16> = HashMap::new();
    let mut cells = vec![0u16; w * h];
    for y in 0..h {
        for x in 0..w {
            let a = g.rgba[at(g, bx0 + x, by0 + y) + 3];
            if a <= FAINT {
                continue;
            }
            // Crisp: every cell is paint. Soft: 32 levels is plenty to look smooth, and a full cell stays full.
            let level: u32 = if crisp || a >= 250 { 255 } else { 8u32.max(js_round(a as f64 / 255.0 * 31.0) as u32 * 8) };
            let key = format!("#000000{}", if level < 255 { format!("{level:02x}") } else { String::new() });
            let k = *index.entry(key.clone()).or_insert_with(|| {
                colours.push(key);
                colours.len() as u16
            });
            cells[y * w + x] = k;
        }
    }
    Some(MadeTip { stamp: PixelStamp { w, h, colours, cells, keep: false, soft: !crisp }, size })
}

// ---------------------------------------------------------------- from a picture

/// What to make of a picture with nothing see-through in it: the dark parts are the brush, the light parts, or the picture as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Dark,
    Light,
    Colours,
}

impl Reading {
    pub fn of(id: &str) -> Reading {
        match id {
            "light" => Reading::Light,
            "colours" => Reading::Colours,
            _ => Reading::Dark,
        }
    }
}

/// A picture (RGBA, any size) as a grid of at most 32 by 32, each cell the average of the patch under it. A picture already that small keeps its
/// pixels.
pub fn grid_from_picture(w: usize, h: usize, rgba: &[u8], how: Reading, has_clear: bool) -> TipGrid {
    let longer = w.max(h);
    let f = if longer > MAX_GRID { MAX_GRID as f64 / longer as f64 } else { 1.0 };
    // `Math.round` of a number that could be .5 goes up, so the grid is made with the same rounding.
    let mut g = new_grid(js_round(w as f64 * f).max(1.0), js_round(h as f64 * f).max(1.0));
    for cy in 0..g.h {
        let y0 = cy * h / g.h;
        let y1 = (y0 + 1).max((cy + 1) * h / g.h);
        for cx in 0..g.w {
            let x0 = cx * w / g.w;
            let x1 = (x0 + 1).max((cx + 1) * w / g.w);
            let (mut r, mut gr, mut b, mut a, mut l, mut n) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
            for y in y0..y1.min(h) {
                for x in x0..x1.min(w) {
                    let i = (y * w + x) * 4;
                    let pa = rgba[i + 3] as f64;
                    r += rgba[i] as f64 * pa;
                    gr += rgba[i + 1] as f64 * pa;
                    b += rgba[i + 2] as f64 * pa;
                    a += pa;
                    l += (0.2126 * rgba[i] as f64 + 0.7152 * rgba[i + 1] as f64 + 0.0722 * rgba[i + 2] as f64) * (pa / 255.0);
                    n += 1.0;
                }
            }
            if n == 0.0 {
                continue;
            }
            let alpha = a / n;
            if has_clear || how == Reading::Colours {
                // The picture's own shape and colours.
                if a > 0.0 {
                    set_cell(&mut g, cx as i64, cy as i64, [clamp8(js_round(r / a)), clamp8(js_round(gr / a)), clamp8(js_round(b / a)), clamp8(js_round(alpha))]);
                }
            } else {
                // Lightness is how much paint: dark parts first, or light parts first.
                let lum = l / n;
                let amount = if how == Reading::Dark { 255.0 - lum } else { lum };
                set_cell(&mut g, cx as i64, cy as i64, [0, 0, 0, clamp8(js_round(amount))]);
            }
        }
    }
    g
}

/// A number held to a byte the way a `Uint8ClampedArray` does it.
fn clamp8(v: f64) -> u8 {
    if v.is_nan() { 0 } else { v.clamp(0.0, 255.0) as u8 }
}

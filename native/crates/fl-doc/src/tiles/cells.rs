//! A tilemap's cells: what one holds (a tile key plus flip flags), and the edits on a flat array of cells (`src/tiles/model.ts`).

/// Mirror left to right.
pub const FLIP_X: u32 = 0x8000_0000;
/// Mirror top to bottom.
pub const FLIP_Y: u32 = 0x4000_0000;
/// Swap x and y (a diagonal mirror). With `FLIP_X` it turns a tile a quarter clockwise.
pub const FLIP_D: u32 = 0x2000_0000;
/// The low bits of a cell: the tile's key.
pub const KEY_MASK: u32 = 0x0fff_ffff;
/// The flag bits of a cell.
pub const FLAG_MASK: u32 = FLIP_X | FLIP_Y | FLIP_D;

pub const MIN_TILE: f64 = 1.0;
pub const MAX_TILE: f64 = 256.0;

pub fn cell_key(c: u32) -> u32 {
    c & KEY_MASK
}

pub fn cell_flags(c: u32) -> u32 {
    c & FLAG_MASK
}

/// A cell value for a tile key with flags (0 key = empty, whatever the flags).
pub fn make_cell(key: u32, flags: u32) -> u32 {
    if key > 0 { (key & KEY_MASK) | (flags & FLAG_MASK) } else { 0 }
}

/// A tile's orientation as a 2 x 2 matrix [a, b, c, d] acting on centred coordinates: (u, v) -> (a u + c v, b u + d v).
/// The diagonal mirror goes first, then left-right, then top-bottom (Tiled's order, which Godot shares).
pub fn flag_matrix(flags: u32) -> [i32; 4] {
    let mut m = [1, 0, 0, 1];
    if flags & FLIP_D != 0 {
        m = [0, 1, 1, 0];
    }
    if flags & FLIP_X != 0 {
        m = [-m[0], m[1], -m[2], m[3]];
    }
    if flags & FLIP_Y != 0 {
        m = [m[0], -m[1], m[2], -m[3]];
    }
    m
}

const ALL_FLAGS: [u32; 8] = [0, FLIP_X, FLIP_Y, FLIP_D, FLIP_X | FLIP_Y, FLIP_X | FLIP_D, FLIP_Y | FLIP_D, FLIP_X | FLIP_Y | FLIP_D];

/// The flags whose matrix is `m` (each of the 8 orientations has exactly one).
fn flags_of(m: [i32; 4]) -> u32 {
    ALL_FLAGS.iter().copied().find(|f| flag_matrix(*f) == m).unwrap_or(0)
}

/// `p` after `q`.
fn mul(p: [i32; 4], q: [i32; 4]) -> [i32; 4] {
    [p[0] * q[0] + p[2] * q[1], p[1] * q[0] + p[3] * q[1], p[0] * q[2] + p[2] * q[3], p[1] * q[2] + p[3] * q[3]]
}

/// The orientation after turning a quarter clockwise (on screen) from `flags`; `dir` -1 turns the other way.
pub fn rotate_flags(flags: u32, dir: i32) -> u32 {
    let r = if dir == 1 { [0, 1, -1, 0] } else { [0, -1, 1, 0] };
    flags_of(mul(r, flag_matrix(flags)))
}

/// The orientation after mirroring the (already turned) tile left to right (`x`), or top to bottom.
pub fn mirror_flags(flags: u32, x_axis: bool) -> u32 {
    let r = if x_axis { [-1, 0, 0, 1] } else { [1, 0, 0, -1] };
    flags_of(mul(r, flag_matrix(flags)))
}

/// `Math.round` (halves go up).
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `clampTile`: a tile size made to fit, 1 to 256 whole pixels (nothing sensible becomes 16).
pub fn clamp_tile(n: f64, default: f64) -> f64 {
    let r = js_round(n);
    let r = if r.is_nan() || r == 0.0 { default } else { r };
    r.clamp(MIN_TILE, MAX_TILE)
}

/// A grid start made to fit: a whole number from 0 up to the tile size minus 1.
pub fn clamp_grid(v: f64, tile: f64) -> f64 {
    let r = js_round(v);
    let r = if r.is_nan() { 0.0 } else { r };
    r.min(tile - 1.0).max(0.0)
}

pub fn in_map(columns: i64, rows: i64, x: i64, y: i64) -> bool {
    x >= 0 && y >= 0 && x < columns && y < rows
}

pub fn get_cell(cells: &[u32], columns: i64, rows: i64, x: i64, y: i64) -> u32 {
    if in_map(columns, rows, x, y) { cells.get((y * columns + x) as usize).copied().unwrap_or(0) } else { 0 }
}

/// Sets one cell in a cell array. Returns true if it changed.
pub fn set_cell(cells: &mut [u32], columns: i64, rows: i64, x: i64, y: i64, v: u32) -> bool {
    if !in_map(columns, rows, x, y) {
        return false;
    }
    let i = (y * columns + x) as usize;
    if cells[i] == v {
        return false;
    }
    cells[i] = v;
    true
}

/// Fills a rectangle of cells (corners in any order, clipped to the map). Returns how many changed.
#[allow(clippy::too_many_arguments)]
pub fn fill_cell_rect(cells: &mut [u32], columns: i64, rows: i64, x0: i64, y0: i64, x1: i64, y1: i64, v: u32) -> usize {
    let mut n = 0;
    let (ax, bx) = (x0.min(x1).max(0), x0.max(x1).min(columns - 1));
    let (ay, by) = (y0.min(y1).max(0), y0.max(y1).min(rows - 1));
    for y in ay..=by {
        for x in ax..=bx {
            if set_cell(cells, columns, rows, x, y, v) {
                n += 1;
            }
        }
    }
    n
}

/// Fills the connected run of cells that hold the same thing as (x, y), sideways and up and down. Returns how many changed.
pub fn flood_cells(cells: &mut [u32], columns: i64, rows: i64, x: i64, y: i64, v: u32) -> usize {
    if !in_map(columns, rows, x, y) {
        return 0;
    }
    let from = cells[(y * columns + x) as usize];
    if from == v {
        return 0;
    }
    let mut stack = vec![(y * columns + x) as usize];
    let mut n = 0;
    let cols = columns as usize;
    while let Some(i) = stack.pop() {
        if cells[i] != from {
            continue;
        }
        cells[i] = v;
        n += 1;
        let cx = i % cols;
        if cx > 0 {
            stack.push(i - 1);
        }
        if cx < cols - 1 {
            stack.push(i + 1);
        }
        if i >= cols {
            stack.push(i - cols);
        }
        if i + cols < cells.len() {
            stack.push(i + cols);
        }
    }
    n
}

/// The cells a straight line between two slots crosses (for dragging quickly).
pub fn cell_line(x0: i64, y0: i64, x1: i64, y1: i64) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let (mut x, mut y) = (x0, y0);
    loop {
        out.push((x, y));
        if x == x1 && y == y1 {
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
    out
}

/// A tilemap drawing's cells resized to a new grid (top-left stays put).
pub fn resize_cells(cells: &[u32], columns: i64, rows: i64, new_columns: i64, new_rows: i64) -> Vec<u32> {
    let mut next = vec![0u32; (new_columns * new_rows).max(0) as usize];
    for y in 0..new_rows.min(rows) {
        for x in 0..new_columns.min(columns) {
            next[(y * new_columns + x) as usize] = cells.get((y * columns + x) as usize).copied().unwrap_or(0);
        }
    }
    next
}

/// Keys of the tiles a map uses, in the order they first appear.
pub fn used_keys(cells: &[u32]) -> Vec<u32> {
    let mut seen = Vec::new();
    for &c in cells {
        if c != 0 && !seen.contains(&cell_key(c)) {
            seen.push(cell_key(c));
        }
    }
    seen
}

/// The smallest rectangle (inclusive) where two cell arrays differ, or None when they match.
pub fn changed_box(a: &[u32], b: &[u32], columns: i64) -> Option<(i64, i64, i64, i64)> {
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, -1i64, -1i64);
    for i in 0..a.len().min(b.len()) {
        if a[i] == b[i] {
            continue;
        }
        let (x, y) = (i as i64 % columns, i as i64 / columns);
        x0 = x0.min(x);
        x1 = x1.max(x);
        y0 = y0.min(y);
        y1 = y1.max(y);
    }
    (x1 >= 0).then_some((x0, y0, x1, y1))
}

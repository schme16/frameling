//! Cutting a picture into cells: a grid (by cell size, or by how many rows and columns, with a margin around and spacing between), or by
//! the empty gutters between the sprites (`src/pixel/import/slicing.ts`). Plain functions on RGBA pixels.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RawImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
    /// Which row and column of the picture it came from (for the order and for "a row is an animation").
    pub row: i64,
    pub col: i64,
    pub name: Option<String>,
    /// Milliseconds it shows, from a JSON or a GIF.
    pub delay: Option<f64>,
    /// The whole frame this was cut from, when a tool trimmed it (the cell sits at `offset` inside it).
    pub source: Option<(i64, i64)>,
    pub offset: Option<(i64, i64)>,
    pub rotated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridBy {
    Size,
    Count,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GridSpec {
    pub by: GridBy,
    pub cell_w: f64,
    pub cell_h: f64,
    pub cols: f64,
    pub rows: f64,
    /// Empty border around the whole grid, and empty space between cells.
    pub margin: f64,
    pub spacing: f64,
}

pub fn default_grid(w: usize, h: usize) -> GridSpec {
    GridSpec { by: GridBy::Size, cell_w: w.min(32) as f64, cell_h: h.min(32) as f64, cols: 1.0, rows: 1.0, margin: 0.0, spacing: 0.0 }
}

fn whole(n: f64) -> i64 {
    if n.is_finite() { n.floor().max(0.0) as i64 } else { 0 }
}

/// How many columns and rows a grid has, and the size of a cell, for a picture of this size: (cols, rows, cell_w, cell_h).
pub fn grid_shape(img_w: usize, img_h: usize, g: &GridSpec) -> (i64, i64, i64, i64) {
    let m = whole(g.margin);
    let sp = whole(g.spacing);
    let avail_w = (img_w as i64 - 2 * m).max(0);
    let avail_h = (img_h as i64 - 2 * m).max(0);
    if g.by == GridBy::Count {
        let cols = whole(g.cols).max(1);
        let rows = whole(g.rows).max(1);
        return (cols, rows, ((avail_w - sp * (cols - 1)) as f64 / cols as f64).floor().max(0.0) as i64, ((avail_h - sp * (rows - 1)) as f64 / rows as f64).floor().max(0.0) as i64);
    }
    let cw = whole(g.cell_w).max(1);
    let ch = whole(g.cell_h).max(1);
    ((((avail_w + sp) as f64 / (cw + sp) as f64).floor() as i64).max(0), (((avail_h + sp) as f64 / (ch + sp) as f64).floor() as i64).max(0), cw, ch)
}

/// The cells of a grid, row by row.
pub fn grid_cells(img_w: usize, img_h: usize, g: &GridSpec) -> Vec<Cell> {
    let (cols, rows, cw, ch) = grid_shape(img_w, img_h, g);
    let (m, sp) = (whole(g.margin), whole(g.spacing));
    let mut cells = Vec::new();
    if cw < 1 || ch < 1 {
        return cells;
    }
    for r in 0..rows {
        for c in 0..cols {
            cells.push(Cell { x: m + c * (cw + sp), y: m + r * (ch + sp), w: cw, h: ch, row: r, col: c, ..Default::default() });
        }
    }
    cells
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Background {
    Auto,
    Transparent,
    Corner,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AutoSpec {
    /// What counts as empty: transparent pixels, the colour of the top left corner, or whichever the picture has.
    pub background: Background,
    /// Empty rows or columns in a row it takes to split two sprites (1 or more).
    pub gutter: f64,
    /// Cut each cell down to its own pixels, also up and down (else cells in a row share the row's top and bottom).
    pub tight: bool,
    /// Pieces smaller than this many pixels across are specks and left out.
    pub min_size: f64,
}

pub fn default_auto() -> AutoSpec {
    AutoSpec { background: Background::Auto, gutter: 1.0, tight: false, min_size: 1.0 }
}

/// Which pixels are empty (1) for a picture and a background rule.
pub fn empty_mask(img: &RawImage, background: Background) -> Vec<u8> {
    let n = img.width * img.height;
    let p = &img.pixels;
    let mut mask = vec![0u8; n];
    let mut rule = background;
    if rule == Background::Auto {
        rule = Background::Corner;
        if (0..n).any(|i| p[i * 4 + 3] == 0) {
            rule = Background::Transparent;
        }
    }
    if rule == Background::Transparent {
        for i in 0..n {
            mask[i] = (p[i * 4 + 3] == 0) as u8;
        }
    } else if n > 0 {
        let (r, g, b, a) = (p[0], p[1], p[2], p[3]);
        for i in 0..n {
            let o = i * 4;
            mask[i] = if p[o + 3] == 0 && a == 0 { 1 } else { (p[o] == r && p[o + 1] == g && p[o + 2] == b && p[o + 3] == a) as u8 };
        }
    }
    mask
}

/// Runs of `true` in a list, joined when the gap between them is shorter than `gap`.
fn runs(has: &[bool], gap: i64) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let (mut start, mut last): (i64, i64) = (-1, -1);
    for (i, h) in has.iter().enumerate() {
        if !h {
            continue;
        }
        let i = i as i64;
        if start < 0 {
            start = i;
        } else if i - last - 1 >= gap {
            out.push((start as usize, last as usize));
            start = i;
        }
        last = i;
    }
    if start >= 0 {
        out.push((start as usize, last as usize));
    }
    out
}

/// Finds the sprites by the empty gutters between them: first the rows, then the sprites along each row.
pub fn auto_cells(img: &RawImage, spec: &AutoSpec) -> Vec<Cell> {
    let (width, height) = (img.width, img.height);
    let empty = empty_mask(img, spec.background);
    let gap = whole(spec.gutter).max(1);
    let row_has: Vec<bool> = (0..height).map(|y| (0..width).any(|x| empty[y * width + x] == 0)).collect();
    let mut cells = Vec::new();
    let mut row = 0;
    for (y0, y1) in runs(&row_has, gap) {
        let col_has: Vec<bool> = (0..width).map(|x| (y0..=y1).any(|y| empty[y * width + x] == 0)).collect();
        let mut found: Vec<Cell> = Vec::new();
        for (x0, x1) in runs(&col_has, gap) {
            let (mut tight_top, mut tight_bottom) = (y0, y1);
            let has_row = |y: usize| (x0..=x1).any(|x| empty[y * width + x] == 0);
            while tight_top < tight_bottom && !has_row(tight_top) {
                tight_top += 1;
            }
            while tight_bottom > tight_top && !has_row(tight_bottom) {
                tight_bottom -= 1;
            }
            let top = if spec.tight { tight_top } else { y0 };
            let bottom = if spec.tight { tight_bottom } else { y1 };
            let w = (x1 - x0 + 1) as i64;
            let h = (bottom - top + 1) as i64;
            if w.max((tight_bottom - tight_top + 1) as i64) < whole(spec.min_size).max(1) {
                continue;
            }
            found.push(Cell { x: x0 as i64, y: top as i64, w, h, row, col: found.len() as i64, ..Default::default() });
        }
        if !found.is_empty() {
            cells.extend(found);
            row += 1;
        }
    }
    cells
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellOrder {
    Rows,
    Columns,
    RowsBack,
    ColumnsBack,
}

/// The cells in the order the frames should play.
pub fn order_cells(cells: Vec<Cell>, order: CellOrder) -> Vec<Cell> {
    let mut list = cells;
    let by_rows = |a: &Cell, b: &Cell| a.row.cmp(&b.row).then(a.col.cmp(&b.col));
    let by_cols = |a: &Cell, b: &Cell| a.col.cmp(&b.col).then(a.row.cmp(&b.row));
    match order {
        CellOrder::Rows => list.sort_by(by_rows),
        CellOrder::Columns => list.sort_by(by_cols),
        CellOrder::RowsBack => {
            list.sort_by(by_rows);
            list.reverse();
        }
        CellOrder::ColumnsBack => {
            list.sort_by(by_cols);
            list.reverse();
        }
    }
    list
}

/// The pixels of one cell, as its own picture.
pub fn cut_cell(img: &RawImage, c: &Cell) -> RawImage {
    let (w, h) = (c.w.max(0) as usize, c.h.max(0) as usize);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let sy = c.y + y as i64;
        if sy < 0 || sy >= img.height as i64 {
            continue;
        }
        for x in 0..w {
            let sx = c.x + x as i64;
            if sx < 0 || sx >= img.width as i64 {
                continue;
            }
            let s = (sy as usize * img.width + sx as usize) * 4;
            out[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&img.pixels[s..s + 4]);
        }
    }
    RawImage { width: w, height: h, pixels: out }
}

/// A quarter turn counter-clockwise: undoes what a packing tool means by "rotated".
pub fn unrotate(img: &RawImage) -> RawImage {
    let (w, h) = (img.width, img.height);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let (nx, ny) = (y, w - 1 - x);
            out[(ny * h + nx) * 4..(ny * h + nx) * 4 + 4].copy_from_slice(&img.pixels[(y * w + x) * 4..(y * w + x) * 4 + 4]);
        }
    }
    RawImage { width: h, height: w, pixels: out }
}

pub fn is_blank(img: &RawImage) -> bool {
    img.pixels.chunks_exact(4).all(|p| p[3] == 0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    TopLeft,
    Centre,
    Bottom,
}

/// Puts pictures of different sizes on frames of one size, each placed by `align`. Same-sized pictures are unchanged.
pub fn on_equal_frames(images: Vec<RawImage>, align: Align) -> Vec<RawImage> {
    let w = images.iter().map(|i| i.width).max().unwrap_or(1).max(1);
    let h = images.iter().map(|i| i.height).max().unwrap_or(1).max(1);
    images
        .into_iter()
        .map(|img| {
            if img.width == w && img.height == h {
                return img;
            }
            let mut out = vec![0u8; w * h * 4];
            let ox = if align == Align::TopLeft { 0 } else { (w as i64 - img.width as i64).div_euclid(2) };
            let oy = match align {
                Align::Bottom => h as i64 - img.height as i64,
                Align::Centre => (h as i64 - img.height as i64).div_euclid(2),
                Align::TopLeft => 0,
            };
            for y in 0..img.height {
                let ty = y as i64 + oy;
                if ty < 0 || ty >= h as i64 {
                    continue;
                }
                for x in 0..img.width {
                    let tx = x as i64 + ox;
                    if tx < 0 || tx >= w as i64 {
                        continue;
                    }
                    let (s, o) = ((y * img.width + x) * 4, (ty as usize * w + tx as usize) * 4);
                    out[o..o + 4].copy_from_slice(&img.pixels[s..s + 4]);
                }
            }
            RawImage { width: w, height: h, pixels: out }
        })
        .collect()
}

/// Does this still picture look like a sheet of sprites? Three or more pieces of about the same size, found by the gutters.
pub fn looks_like_sheet(img: &RawImage) -> bool {
    let cells = auto_cells(img, &default_auto());
    if cells.len() < 3 || cells.len() > 4096 {
        return false;
    }
    let near = |list: Vec<i64>| *list.iter().max().unwrap() as f64 <= *list.iter().min().unwrap() as f64 * 1.5 + 2.0;
    near(cells.iter().map(|c| c.w).collect()) && near(cells.iter().map(|c| c.h).collect())
}

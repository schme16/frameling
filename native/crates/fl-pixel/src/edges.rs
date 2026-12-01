//! The edges of a grid of pixels, for the magnetic lasso (`src/select/magnetic.ts`, the pixel half). An edge is a line between two
//! neighbouring pixels of different colour, so the lines of the pixel grid are the only places an outline can run. The pointer snaps to
//! the corner of the strongest edge near it, and between two corners the outline walks along edges (a small A* search over the grid
//! lines). The search keeps its scores as 32 bit floats, as today's does, so ties break the same way. Pure.

type Pt = (f64, f64);

/// A colour change smaller than this (0 to 1) is not an edge: it is noise, or the same colour.
pub const MIN_EDGE: f64 = 0.06;

/// How different two pixels are, 0 (the same) to 1 (see-through against solid, or opposite colours). `a` and `b` are byte offsets.
pub fn pixel_diff(px: &[u8], a: usize, b: usize) -> f64 {
    let (aa, ab) = (px[a + 3] as f64, px[b + 3] as f64);
    if aa == 0.0 && ab == 0.0 {
        return 0.0;
    }
    let mut d = (aa - ab).abs();
    // Colour only matters where both pixels can be seen.
    if aa != 0.0 && ab != 0.0 {
        for k in 0..3 {
            d = d.max((px[a + k] as f64 - px[b + k] as f64).abs());
        }
    }
    d / 255.0
}

/// The edges of a grid of pixels (RGBA). Edges live on the grid lines: a vertex (i, j) is the corner at the top left of pixel (i, j). The
/// side of the picture is not an edge, so a trace does not get pulled onto the border of the canvas.
#[derive(Clone)]
pub struct PixelEdges {
    pub pixels: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

impl PixelEdges {
    pub fn new(pixels: Vec<u8>, width: usize, height: usize) -> PixelEdges {
        PixelEdges { pixels, width, height }
    }

    /// How much the pixel at (x, y) differs from the one at (u, v). The side of the picture is not an edge.
    pub fn diff(&self, x: i64, y: i64, u: i64, v: i64) -> f64 {
        let inside = |a: i64, b: i64| a >= 0 && b >= 0 && (a as usize) < self.width && (b as usize) < self.height;
        if !inside(x, y) || !inside(u, v) {
            return 0.0;
        }
        pixel_diff(&self.pixels, (y as usize * self.width + x as usize) * 4, (v as usize * self.width + u as usize) * 4)
    }

    /// The edge running right from vertex (i, j) to (i + 1, j): the line between the pixels above and below it.
    pub fn h(&self, i: i64, j: i64) -> f64 {
        self.diff(i, j - 1, i, j)
    }

    /// The edge running down from vertex (i, j) to (i, j + 1): the line between the pixels left and right of it.
    pub fn v(&self, i: i64, j: i64) -> f64 {
        self.diff(i - 1, j, i, j)
    }

    /// The strongest of the four edges meeting at vertex (i, j).
    pub fn strength(&self, i: i64, j: i64) -> f64 {
        self.h(i - 1, j).max(self.h(i, j)).max(self.v(i, j - 1)).max(self.v(i, j))
    }
}

/// The corner of an edge nearest `p` (cells), looking no further than `reach` (cells). Strong edges win over faint ones, and nearer ones
/// over farther ones. None when nothing there is an edge.
pub fn snap_to_vertex(e: &PixelEdges, p: Pt, reach: f64) -> Option<Pt> {
    let r = reach.max(1.0);
    let r2 = r * r;
    let i0 = (p.0 - r).floor().max(0.0) as i64;
    let i1 = ((p.0 + r).ceil()).min(e.width as f64) as i64;
    let j0 = (p.1 - r).floor().max(0.0) as i64;
    let j1 = ((p.1 + r).ceil()).min(e.height as f64) as i64;
    let mut best: Option<Pt> = None;
    let mut best_score = 0.0;
    let mut best_d = f64::INFINITY;
    for j in j0..=j1 {
        let dy = j as f64 - p.1;
        for i in i0..=i1 {
            let dx = i as f64 - p.0;
            let d2 = dx * dx + dy * dy;
            if d2 > r2 {
                continue;
            }
            let s = e.strength(i, j);
            if s < MIN_EDGE {
                continue;
            }
            let score = s * s * (1.0 - d2 / r2);
            if score > best_score || (score == best_score && d2 < best_d) {
                best_score = score;
                best_d = d2;
                best = Some((i as f64, j as f64));
            }
        }
    }
    best
}

/// Most grid lines across a search box. Anything wider is drawn straight rather than searched.
const MAX_SPAN: i64 = 96;
/// How far past the two corners the search may stray (cells).
const MARGIN: i64 = 4;

fn is_corner(p: Pt) -> bool {
    (p.0 - p.0.round()).abs() < 1e-6 && (p.1 - p.1.round()).abs() < 1e-6
}

/// JavaScript's `Math.round`.
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// A binary heap of (node, key) with the keys kept as 32 bit floats.
struct Heap {
    id: Vec<i32>,
    key: Vec<f32>,
    size: usize,
}

impl Heap {
    fn push(&mut self, node: i32, key: f64) {
        let mut k = self.size;
        self.size += 1;
        if self.id.len() < self.size {
            self.id.resize(self.size, 0);
            self.key.resize(self.size, 0.0);
        }
        while k > 0 {
            let parent = (k - 1) >> 1;
            if self.key[parent] as f64 <= key {
                break;
            }
            self.id[k] = self.id[parent];
            self.key[k] = self.key[parent];
            k = parent;
        }
        self.id[k] = node;
        self.key[k] = key as f32;
    }

    fn pop(&mut self) -> i32 {
        let top = self.id[0];
        self.size -= 1;
        let node = self.id[self.size];
        let key = self.key[self.size];
        let mut k = 0;
        loop {
            let mut c = 2 * k + 1;
            if c >= self.size {
                break;
            }
            if c + 1 < self.size && self.key[c + 1] < self.key[c] {
                c += 1;
            }
            if self.key[c] >= key {
                break;
            }
            self.id[k] = self.id[c];
            self.key[k] = self.key[c];
            k = c;
        }
        self.id[k] = node;
        self.key[k] = key;
        top
    }
}

/// The corners to walk from corner `a` to corner `b` (cells) along edges, both included, with the straight runs reduced to their ends.
/// None when the two are not joined by an unbroken edge near each other, or are too far apart to search; the caller draws a straight
/// line then.
pub fn wire_along(e: &PixelEdges, a: Pt, b: Pt) -> Option<Vec<Pt>> {
    if !is_corner(a) || !is_corner(b) {
        return None;
    }
    let (ax, ay, bx, by) = (js_round(a.0) as i64, js_round(a.1) as i64, js_round(b.0) as i64, js_round(b.1) as i64);
    // A corner off the picture is not on any edge.
    if [ax, bx].iter().any(|x| *x < 0 || *x > e.width as i64) || [ay, by].iter().any(|y| *y < 0 || *y > e.height as i64) {
        return None;
    }
    if ax == bx && ay == by {
        return Some(vec![(ax as f64, ay as f64)]);
    }
    let x0 = (ax.min(bx) - MARGIN).max(0);
    let x1 = (e.width as i64).min(ax.max(bx) + MARGIN);
    let y0 = (ay.min(by) - MARGIN).max(0);
    let y1 = (e.height as i64).min(ay.max(by) + MARGIN);
    let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
    if bw > MAX_SPAN || bh > MAX_SPAN {
        return None;
    }
    let n = (bw * bh) as usize;
    let mut g_score = vec![f32::INFINITY; n];
    let mut done = vec![false; n];
    let mut came = vec![-1i32; n];
    let id = |i: i64, j: i64| ((j - y0) * bw + (i - x0)) as usize;
    let (start, goal) = (id(ax, ay), id(bx, by));
    let mut heap = Heap { id: Vec::new(), key: Vec::new(), size: 0 };
    let heur = |i: i64, j: i64| ((i - bx).abs() + (j - by).abs()) as f64;
    g_score[start] = 0.0;
    came[start] = -1;
    heap.push(start as i32, heur(ax, ay));
    let mut found = false;
    while heap.size > 0 {
        let cur = heap.pop() as usize;
        if done[cur] {
            continue;
        }
        done[cur] = true;
        if cur == goal {
            found = true;
            break;
        }
        let ci = x0 + (cur as i64 % bw);
        let cj = y0 + (cur as i64 / bw);
        let g = g_score[cur] as f64;
        // The four lines out of this corner, each walkable only if it really is an edge.
        for k in 0..4 {
            let ni = if k == 0 { ci + 1 } else if k == 1 { ci - 1 } else { ci };
            let nj = if k == 2 { cj + 1 } else if k == 3 { cj - 1 } else { cj };
            if ni < x0 || ni > x1 || nj < y0 || nj > y1 {
                continue;
            }
            let s = match k {
                0 => e.h(ci, cj),
                1 => e.h(ci - 1, cj),
                2 => e.v(ci, cj),
                _ => e.v(ci, cj - 1),
            };
            if s < MIN_EDGE {
                continue;
            }
            let next = id(ni, nj);
            if done[next] {
                continue;
            }
            // A stronger edge costs a little less, so the walk prefers the clearer line where two run side by side.
            let cost = 1.0 + 0.5 * (1.0 - s.min(1.0));
            if g + cost < g_score[next] as f64 {
                g_score[next] = (g + cost) as f32;
                came[next] = cur as i32;
                heap.push(next as i32, g + cost + heur(ni, nj));
            }
        }
    }
    if !found {
        return None;
    }
    let mut out: Vec<Pt> = Vec::new();
    let mut at = goal as i32;
    while at != -1 {
        out.push(((x0 + (at as i64 % bw)) as f64, (y0 + (at as i64 / bw)) as f64));
        at = came[at as usize];
    }
    out.reverse();
    Some(straighten(out))
}

/// Drops the corners that sit in the middle of a straight run.
pub fn straighten(pts: Vec<Pt>) -> Vec<Pt> {
    if pts.len() < 3 {
        return pts;
    }
    let mut out = vec![pts[0]];
    for i in 1..pts.len() - 1 {
        let (a, b, c) = (*out.last().expect("one is kept"), pts[i], pts[i + 1]);
        if (b.0 - a.0) * (c.1 - b.1) != (b.1 - a.1) * (c.0 - b.0) {
            out.push(b);
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}

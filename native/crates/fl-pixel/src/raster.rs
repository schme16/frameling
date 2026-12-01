//! Clean pixel shapes: lines, the clean line slopes, rectangles, ellipses and polygons, each plotted a pixel at a time
//! (`src/pixel/raster.ts`). Pure.

use fl_pen::js_round;

/// A pixel, as an art grid cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Px {
    pub x: i64,
    pub y: i64,
}

pub fn px(x: i64, y: i64) -> Px {
    Px { x, y }
}

/// A point in pixel units (a cell spans x to x + 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

pub type Plot<'a> = &'a mut dyn FnMut(i64, i64);

/// Bresenham, both ends included.
pub fn plot_line(mut x0: i64, mut y0: i64, x1: i64, y1: i64, plot: Plot) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        plot(x0, y0);
        if x0 == x1 && y0 == y1 {
            return;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

/// Every pixel on the straight line between two pixels (`bresenham`).
pub fn bresenham(x0: i64, y0: i64, x1: i64, y1: i64) -> Vec<Px> {
    let mut out = Vec::new();
    plot_line(x0, y0, x1, y1, &mut |x, y| out.push(px(x, y)));
    out
}

/// Pixel art's "clean" line slopes: every step the same length. Moves the end so the line from `a` uses the nearest one, in whole steps.
pub fn snap_clean_line(a: Px, b: Px) -> Px {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    if dx == 0 && dy == 0 {
        return b;
    }
    const RATIOS: [(i64, i64); 9] = [(1, 0), (0, 1), (1, 1), (2, 1), (1, 2), (3, 1), (1, 3), (4, 1), (1, 4)];
    let ang = (dy.abs() as f64).atan2(dx.abs() as f64);
    let mut best = RATIOS[0];
    let mut best_d = f64::INFINITY;
    for r in RATIOS {
        let d = ((r.1 as f64).atan2(r.0 as f64) - ang).abs();
        if d < best_d {
            best_d = d;
            best = r;
        }
    }
    let (rx, ry) = best;
    let (ax, ay) = (dx.abs(), dy.abs());
    let reach = |k: i64| (if rx != 0 { rx * k - 1 } else { 0 }, if ry != 0 { ry * k - 1 } else { 0 });
    let guess = 1.max(js_round(((ax + ay + 1) as f64) / ((rx + ry) as f64)) as i64);
    let (mut k, mut kd) = (guess, i64::MAX);
    for t in 1.max(guess - 2)..=guess + 2 {
        let (ex, ey) = reach(t);
        let d = (ex - ax).pow(2) + (ey - ay).pow(2);
        if d < kd {
            kd = d;
            k = t;
        }
    }
    let (ex, ey) = reach(k);
    px(a.x + if dx < 0 { -ex } else { ex }, a.y + if dy < 0 { -ey } else { ey })
}

/// A rectangle between two corner pixels (inclusive). `filled` plots the inside too.
pub fn plot_rect(x0: i64, y0: i64, x1: i64, y1: i64, filled: bool, plot: Plot) {
    let (ax, bx, ay, by) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
    for y in ay..=by {
        if filled || y == ay || y == by {
            for x in ax..=bx {
                plot(x, y);
            }
        } else {
            plot(ax, y);
            if bx != ax {
                plot(bx, y);
            }
        }
    }
}

/// Just the inside of a rectangle (everything but the edge pixels).
pub fn plot_rect_inside(x0: i64, y0: i64, x1: i64, y1: i64, plot: Plot) {
    let (ax, bx, ay, by) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
    for y in ay + 1..by {
        for x in ax + 1..bx {
            plot(x, y);
        }
    }
}

/// An ellipse that fits the box between two corner pixels (inclusive), any size (Zingl's algorithm). `fill` gets the spans inside.
pub fn plot_ellipse(x0: i64, y0: i64, x1: i64, y1: i64, plot: Plot, mut fill: Option<Plot>) {
    let (mut x0, mut x1) = if x0 > x1 { (x1, x0) } else { (x0, x1) };
    let (mut y0, mut y1) = if y0 > y1 { (y1, y0) } else { (y0, y1) };
    let mut a = x1 - x0;
    let b = y1 - y0;
    if a == 0 || b == 0 {
        return plot_line(x0, y0, x1, y1, plot);
    }
    let mut b1 = b & 1;
    let mut dx = 4 * (1 - a) * b * b;
    let mut dy = 4 * (b1 + 1) * a * a;
    let mut err = dx + dy + b1 * a * a;
    y0 += (b + 1) >> 1;
    y1 = y0 - b1;
    a = 8 * a * a;
    b1 = 8 * b * b;
    let mut span = |xa: i64, xb: i64, y: i64| {
        if let Some(f) = fill.as_mut() {
            for x in xa + 1..xb {
                f(x, y);
            }
        }
    };
    let (mut last_y0, mut last_y1) = (i64::MIN, i64::MIN);
    loop {
        plot(x1, y0);
        plot(x0, y0);
        plot(x0, y1);
        plot(x1, y1);
        if y0 != last_y0 {
            span(x0, x1, y0);
            last_y0 = y0;
        }
        if y1 != last_y1 && y1 != y0 {
            span(x0, x1, y1);
            last_y1 = y1;
        }
        let e2 = 2 * err;
        if e2 <= dy {
            y0 += 1;
            y1 -= 1;
            dy += a;
            err += dy;
        }
        if e2 >= dx || 2 * err > dy {
            x0 += 1;
            x1 -= 1;
            dx += b1;
            err += dx;
        }
        if x0 > x1 {
            break;
        }
    }
    // Very flat ellipses: finish the tips.
    while y0 - y1 <= b {
        plot(x0 - 1, y0);
        plot(x1 + 1, y0);
        y0 += 1;
        plot(x0 - 1, y1);
        plot(x1 + 1, y1);
        y1 -= 1;
    }
}

/// The box a drag makes between two pixels. Shift makes it square, Alt grows it from the first pixel as the centre.
pub fn drag_box(a: Px, b: Px, shift: bool, alt: bool) -> (Px, Px) {
    let (mut dx, mut dy) = (b.x - a.x, b.y - a.y);
    if shift {
        let m = dx.abs().max(dy.abs());
        dx = if dx < 0 { -1 } else { 1 } * m;
        dy = if dy < 0 { -1 } else { 1 } * m;
    }
    if alt {
        return (px(a.x - dx, a.y - dy), px(a.x + dx, a.y + dy));
    }
    (a, px(a.x + dx, a.y + dy))
}

/// A straight-sided shape as clean pixels. The fill takes every cell whose middle is inside (even-odd); the edge joins the corners' cells with plain lines.
pub fn plot_polygon(pts: &[Pt], closed: bool, edge: Option<Plot>, mut fill: Option<Plot>) {
    let n = pts.len();
    if n == 0 {
        return;
    }
    if let (Some(fill), true, true) = (fill.as_mut(), closed, n >= 3) {
        let (mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in pts {
            y0 = y0.min(p.y);
            y1 = y1.max(p.y);
        }
        let mut xs: Vec<f64> = Vec::new();
        for y in y0.floor() as i64..=y1.ceil() as i64 {
            let cy = y as f64 + 0.5;
            xs.clear();
            for i in 0..n {
                let (a, b) = (pts[i], pts[(i + 1) % n]);
                if (a.y <= cy) == (b.y <= cy) {
                    continue;
                }
                xs.push(a.x + ((cy - a.y) / (b.y - a.y)) * (b.x - a.x));
            }
            xs.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
            let mut k = 0;
            while k + 1 < xs.len() {
                let mut x = (xs[k] - 0.5).ceil() as i64;
                while x as f64 + 0.5 < xs[k + 1] {
                    fill(x, y);
                    x += 1;
                }
                k += 2;
            }
        }
    }
    let Some(edge) = edge else { return };
    let cell = |p: Pt| px(p.x.floor() as i64, p.y.floor() as i64);
    if n == 1 {
        let c = cell(pts[0]);
        edge(c.x, c.y);
        return;
    }
    let segs = if closed { n } else { n - 1 };
    for i in 0..segs {
        let (a, b) = (cell(pts[i]), cell(pts[(i + 1) % n]));
        plot_line(a.x, a.y, b.x, b.y, edge);
    }
}

/// The cells a closed outline covers: every cell whose middle is inside. Rows run top to bottom.
pub fn covered_cells(pts: &[Pt]) -> Vec<Px> {
    let mut out = Vec::new();
    plot_polygon(pts, true, None, Some(&mut |x, y| out.push(px(x, y))));
    out
}

/// The cells of a covered area within `depth` cells of its edge (steps up, down, left or right from a cell outside).
pub fn edge_ring(cells: &[Px], depth: i64) -> Vec<Px> {
    if cells.is_empty() {
        return Vec::new();
    }
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for c in cells {
        x0 = x0.min(c.x);
        y0 = y0.min(c.y);
        x1 = x1.max(c.x);
        y1 = y1.max(c.y);
    }
    let (w, h) = ((x1 - x0 + 3) as usize, (y1 - y0 + 3) as usize);
    let far = (w + h + 1) as i32;
    let mut d = vec![0i32; w * h];
    let at = |c: &Px| ((c.y - y0 + 1) as usize) * w + (c.x - x0 + 1) as usize;
    for c in cells {
        d[at(c)] = far;
    }
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            if d[i] != 0 {
                d[i] = d[i].min(d[i - 1] + 1).min(d[i - w] + 1);
            }
        }
    }
    for y in (1..=h - 2).rev() {
        for x in (1..=w - 2).rev() {
            let i = y * w + x;
            if d[i] != 0 {
                d[i] = d[i].min(d[i + 1] + 1).min(d[i + w] + 1);
            }
        }
    }
    cells.iter().filter(|c| d[at(c)] as i64 <= depth).copied().collect()
}

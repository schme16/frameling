//! Guides, grids and the pixel grid through the look-through camera (`engine.ts` `drawOverlay`, `drawPixelGrid`, `gridView.ts` `drawGrid`).
//!
//! The lines belong to the picked layer's art, so they are laid out in the art's own space and carried to the window by the camera's
//! matrix (`CanvasView::art_to_window`), which is how they sit on the cells and edges they measure. The page itself stays where the plain
//! view has it, so the lines are cut to the page's four corners as they fall in the window (a turned page is a tilted box, not a rectangle).
//! The rulers and a sharer's pointer do not go through the camera: they measure and point at the stage as the window shows it.

use egui::{pos2, Pos2};
use fl_doc::symbols::{apply_mat, invert, Mat};

pub type Pt = (f64, f64);
/// Left, top, right, bottom.
pub type Box4 = (f64, f64, f64, f64);

/// The page's four corners in the window, in order round it (`pageCorners`, but in window space).
#[derive(Clone, Copy, Debug)]
pub struct PageQuad {
    c: [Pos2; 4],
}

impl PageQuad {
    pub fn new(c: [Pos2; 4]) -> PageQuad {
        PageQuad { c }
    }

    /// Which way round the corners go: 1 or -1 (a flipped view runs the other way), so "inside" is the same side of every edge.
    fn winding(&self) -> f64 {
        let mut a = 0.0;
        for i in 0..4 {
            let (p, q) = (self.c[i], self.c[(i + 1) % 4]);
            a += p.x as f64 * q.y as f64 - q.x as f64 * p.y as f64;
        }
        if a < 0.0 { -1.0 } else { 1.0 }
    }

    /// The part of the segment `a`-`b` inside the page, or none (Cyrus-Beck against the four edges).
    pub fn clip(&self, a: Pos2, b: Pos2) -> Option<[Pos2; 2]> {
        let (ax, ay, dx, dy) = (a.x as f64, a.y as f64, b.x as f64 - a.x as f64, b.y as f64 - a.y as f64);
        let w = self.winding();
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for i in 0..4 {
            let (p, q) = (self.c[i], self.c[(i + 1) % 4]);
            let (ex, ey) = (q.x as f64 - p.x as f64, q.y as f64 - p.y as f64);
            // The inward side of this edge: the cross product of the edge with the point's offset, times the winding, is not negative.
            let side = |x: f64, y: f64| w * (ex * (y - p.y as f64) - ey * (x - p.x as f64));
            let (s0, s1) = (side(ax, ay), side(ax + dx, ay + dy));
            let slope = s1 - s0;
            if slope.abs() < 1e-12 {
                if s0 < 0.0 {
                    return None;
                }
                continue;
            }
            let t = -s0 / slope;
            if slope > 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return None;
            }
        }
        Some([pos2((ax + dx * t0) as f32, (ay + dy * t0) as f32), pos2((ax + dx * t1) as f32, (ay + dy * t1) as f32)])
    }

    /// Is the point inside the page, give or take `slack` window pixels.
    pub fn contains(&self, p: Pos2, slack: f64) -> bool {
        let w = self.winding();
        (0..4).all(|i| {
            let (a, b) = (self.c[i], self.c[(i + 1) % 4]);
            let (ex, ey) = (b.x as f64 - a.x as f64, b.y as f64 - a.y as f64);
            let len = ex.hypot(ey).max(1e-9);
            w * (ex * (p.y as f64 - a.y as f64) - ey * (p.x as f64 - a.x as f64)) / len >= -slack
        })
    }
}

/// The page, in the art's own space: the box round its four corners taken back through the camera (`pageCorners` and `boxOf`). With no
/// camera it is the page. A layer a camera has moved is shown a different part of its art, so the grid has to cover that part.
pub fn art_box(lens: Option<&Mat>, w: f64, h: f64) -> Box4 {
    let Some(m) = lens else { return (0.0, 0.0, w, h) };
    let inv = invert(m);
    let c = [apply_mat(&inv, 0.0, 0.0), apply_mat(&inv, w, 0.0), apply_mat(&inv, w, h), apply_mat(&inv, 0.0, h)];
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in c {
        x0 = x0.min(p.0);
        y0 = y0.min(p.1);
        x1 = x1.max(p.0);
        y1 = y1.max(p.1);
    }
    (x0, y0, x1, y1)
}

/// A guide's two ends in the art's own space: out past the page either way, as far as the window's edges at any sensible zoom
/// (`guides.ts` `line`). The camera carries them to the window like everything else on the layer.
pub fn guide_ends(axis_x: bool, at: f64, w: f64, h: f64) -> (Pt, Pt) {
    let reach = w.max(h) * 40.0;
    if axis_x { ((at, -reach), (at, reach)) } else { ((-reach, at), (reach, at)) }
}

/// The square grid's lines across a box: strictly inside it (the page's own edges are not grid lines), the lines anchored at the origin.
pub fn square_lines(step: f64, b: Box4) -> Vec<(Pt, Pt)> {
    let mut out = Vec::new();
    if !(step > 0.0) || !b.0.is_finite() || !b.2.is_finite() {
        return out;
    }
    let mut x = ((b.0 / step).floor() + 1.0) * step;
    while x < b.2 {
        out.push(((x, b.1), (x, b.3)));
        x += step;
    }
    let mut y = ((b.1 / step).floor() + 1.0) * step;
    while y < b.3 {
        out.push(((b.0, y), (b.2, y)));
        y += step;
    }
    out
}

/// The pixel grid's lines over a layer's own cells: `cols` by `rows` cells of `cell` pixels, the lines between them and round them.
pub fn cell_lines(cell: f64, cols: i64, rows: i64) -> Vec<(Pt, Pt)> {
    let mut out = Vec::with_capacity((cols + rows + 2) as usize);
    for i in 0..=cols {
        out.push(((i as f64 * cell, 0.0), (i as f64 * cell, rows as f64 * cell)));
    }
    for j in 0..=rows {
        out.push(((0.0, j as f64 * cell), (cols as f64 * cell, j as f64 * cell)));
    }
    out
}

/// Whether the pixel grid is worth drawing: a cell, as the camera scales it, is at least `min_px` window pixels across.
pub fn cell_shows(cell: f64, zoom: f64, lens: Option<&Mat>, min_px: f64) -> bool {
    cell * zoom * lens.map_or(1.0, fl_doc::camera::matrix_scale) >= min_px
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(w: f32, h: f32) -> PageQuad {
        PageQuad::new([pos2(0.0, 0.0), pos2(w, 0.0), pos2(w, h), pos2(0.0, h)])
    }

    #[test]
    fn a_line_is_cut_to_the_page_whichever_way_round_its_corners_run() {
        for q in [quad(200.0, 100.0), PageQuad::new([pos2(0.0, 0.0), pos2(0.0, 100.0), pos2(200.0, 100.0), pos2(200.0, 0.0)])] {
            let [a, b] = q.clip(pos2(-500.0, 50.0), pos2(900.0, 50.0)).unwrap();
            assert!((a.x - 0.0).abs() < 1e-3 && (b.x - 200.0).abs() < 1e-3 && a.y == 50.0, "{a:?} {b:?}");
            assert!(q.clip(pos2(-50.0, 130.0), pos2(300.0, 130.0)).is_none(), "a line past the page is gone");
            assert!(q.clip(pos2(-50.0, -30.0), pos2(-5.0, 400.0)).is_none(), "a line past a side is gone");
            let [a, b] = q.clip(pos2(10.0, 10.0), pos2(20.0, 20.0)).unwrap();
            assert_eq!((a, b), (pos2(10.0, 10.0), pos2(20.0, 20.0)), "a line inside is kept whole");
        }
    }

    #[test]
    fn a_tilted_page_cuts_lines_along_its_slanted_edges() {
        // A square turned a quarter-ish: corners at the middle of each side of a 100 box.
        let q = PageQuad::new([pos2(50.0, 0.0), pos2(100.0, 50.0), pos2(50.0, 100.0), pos2(0.0, 50.0)]);
        let [a, b] = q.clip(pos2(-10.0, 50.0), pos2(110.0, 50.0)).unwrap();
        assert!(a.x.abs() < 1e-3 && (b.x - 100.0).abs() < 1e-3);
        // Along the top the diamond is only a point wide; a bounding rectangle would have kept the whole line.
        assert!(q.clip(pos2(0.0, 10.0), pos2(100.0, 10.0)).map(|[a, b]| b.x - a.x).unwrap() < 21.0);
        assert!(q.clip(pos2(0.0, 2.0), pos2(10.0, 2.0)).is_none(), "the corner of the box is not on the page");
    }

    #[test]
    fn the_page_in_art_space_is_the_page_with_no_camera_and_what_the_camera_shows_with_one() {
        assert_eq!(art_box(None, 200.0, 100.0), (0.0, 0.0, 200.0, 100.0));
        // A camera zoomed in 2x about the middle shows half the art each way.
        let m: Mat = [2.0, 0.0, 0.0, 2.0, -200.0, -100.0];
        let b = art_box(Some(&m), 200.0, 100.0);
        assert_eq!(b, (100.0, 50.0, 200.0, 100.0));
        // Turned, the box is bigger than the page's share: it holds all four corners.
        let r = 45f64.to_radians();
        let m: Mat = [r.cos(), r.sin(), -r.sin(), r.cos(), 0.0, 0.0];
        let b = art_box(Some(&m), 100.0, 100.0);
        assert!(b.2 - b.0 > 100.0 * 1.4 && b.3 - b.1 > 100.0 * 1.4, "{b:?}");
    }

    #[test]
    fn the_square_grid_leaves_the_pages_own_edges_alone() {
        let l = square_lines(50.0, (0.0, 0.0, 200.0, 100.0));
        let xs: Vec<f64> = l.iter().filter(|s| s.0 .0 == s.1 .0).map(|s| s.0 .0).collect();
        let ys: Vec<f64> = l.iter().filter(|s| s.0 .1 == s.1 .1).map(|s| s.0 .1).collect();
        assert_eq!(xs, [50.0, 100.0, 150.0]);
        assert_eq!(ys, [50.0]);
        // A box that starts off the page keeps the same lines, not new ones.
        let l = square_lines(50.0, (-120.0, -30.0, 70.0, 60.0));
        assert!(l.iter().any(|s| s.0 .0 == -100.0) && l.iter().any(|s| s.0 .0 == 50.0) && l.iter().any(|s| s.0 .1 == 0.0));
    }

    #[test]
    fn the_pixel_grid_needs_cells_big_enough_as_the_camera_scales_them() {
        assert!(!cell_shows(4.0, 1.0, None, 6.0));
        let zoomed: Mat = [2.0, 0.0, 0.0, 2.0, 0.0, 0.0];
        assert!(cell_shows(4.0, 1.0, Some(&zoomed), 6.0), "a camera zoomed in makes the cells big enough");
        assert_eq!(cell_lines(4.0, 3, 2).len(), 4 + 3);
    }

    #[test]
    fn rulers_and_a_sharers_pointer_stay_on_the_page_whatever_the_camera_does() {
        use crate::app::canvas::view::View;
        use crate::app::canvas::CanvasView;
        use crate::app::sharing::{stage_point, ui::pointer_at};
        let mut c = CanvasView::new();
        c.win = (800.0, 600.0);
        c.ctl.view = View { zoom: 2.0, pan_x: 100.0, pan_y: 50.0 };
        let rect = egui::Rect::from_min_size(pos2(10.0, 20.0), egui::vec2(800.0, 600.0));
        let p = pos2(300.0, 250.0);
        let before = (stage_point(&c, p, rect), c.doc_to_window((0.0, 0.0), rect), c.doc_to_window((200.0, 100.0), rect));
        // A camera turned 30 degrees, zoomed in a little and moved.
        let r = 30f64.to_radians();
        c.lens = Some([1.4 * r.cos(), 1.4 * r.sin(), -1.4 * r.sin(), 1.4 * r.cos(), -60.0, 25.0]);
        let after = (stage_point(&c, p, rect), c.doc_to_window((0.0, 0.0), rect), c.doc_to_window((200.0, 100.0), rect));
        assert_eq!(before, after, "the stage, its ruler marks and a pointer on it stay where the window puts them");
        // The pointer travels as stage pixels and comes back to the window spot it came from, which is where a reviewer's dot is drawn.
        let back = pointer_at(&c, after.0, rect);
        assert!((back.x - p.x).abs() < 1e-3 && (back.y - p.y).abs() < 1e-3, "{back:?}");
        // The picked layer's art, which the tools work on, is somewhere else.
        let art = c.window_to_art(p, rect);
        assert!((art.0 - after.0 .0).hypot(art.1 - after.0 .1) > 5.0, "{art:?} {:?}", after.0);
    }
}

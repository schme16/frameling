//! The magnetic lasso (`src/select/magnetic.ts`, the vector side): a lasso that clings to the edge your drawing already has, so tracing
//! roughly round something lands on its outline. The pointer snaps to the nearest point on a shape's outline, and a point within a
//! third of the reach of a corner lands on the corner, so a trace round a square comes out square. What the pointer clung to on the way is
//! kept, so the stretch between two points follows the edge. (The pixel layers' edge walker waits for the pixel layers.)

use fl_doc::jv::{self, list, s};
use fl_doc::shape_geom::{flatten_sub_path, shape_bounds, typed_stroke};
use fl_doc::shape_kinds::ShapeKinds;
use serde_json::Value;

pub type Pt = (f64, f64);

/// A line a shape is drawn along.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub pts: Vec<Pt>,
    pub closed: bool,
}

/// The lines a shape is drawn along: a fill or a path gives its rings, a brush line its outline, and anything else (a symbol, text) the
/// box round it (`shapeOutlines`).
pub fn shape_outlines(doc: &Value, kinds: &ShapeKinds, sh: &Value) -> Vec<Ring> {
    match s(sh, "type") {
        Some("fill" | "path") => list(sh, "paths").iter().map(|sp| Ring { pts: flatten_sub_path(sp), closed: jv::has(sp, "closed") }).collect(),
        Some("stroke") => {
            let line: Vec<Pt> = typed_stroke(sh).map(|t| fl_geom::outline::stroke_outline_whole(&t).iter().map(|p| (p[0], p[1])).collect()).unwrap_or_default();
            if line.len() > 1 {
                vec![Ring { pts: line, closed: true }]
            } else {
                vec![Ring { pts: list(sh, "points").iter().map(|p| (jv::f(p, "x"), jv::f(p, "y"))).collect(), closed: false }]
            }
        }
        _ => {
            let b = shape_bounds(doc, kinds, sh);
            vec![Ring { pts: vec![(b.x, b.y), (b.x + b.w, b.y), (b.x + b.w, b.y + b.h), (b.x, b.y + b.h)], closed: true }]
        }
    }
}

/// The nearest point on any of the lines to `p`, within `reach`, or None. A point within a third of the reach of a line's corner lands on
/// the corner (`snapToRings`).
pub fn snap_to_rings(rings: &[Ring], p: Pt, reach: f64) -> Option<Pt> {
    let mut best: Option<(Pt, Pt, Pt, f64)> = None;
    let mut best_d = reach;
    for ring in rings {
        let pts = &ring.pts;
        let n = pts.len();
        if n < 2 {
            continue;
        }
        let last = if ring.closed { n } else { n - 1 };
        for i in 0..last {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len2 = dx * dx + dy * dy;
            let t = if len2 != 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let q = (a.0 + t * dx, a.1 + t * dy);
            let d = (p.0 - q.0).hypot(p.1 - q.1);
            if d <= best_d {
                best_d = d;
                best = Some((q, a, b, t));
            }
        }
    }
    let (q, a, b, t) = best?;
    let corner = reach / 3.0;
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    if len * t <= corner {
        return Some(a);
    }
    if len * (1.0 - t) <= corner {
        return Some(b);
    }
    Some(q)
}

/// The shapes of a drawing, with a cheap box round each so a snap only looks at the outlines near the pointer. The outlines are worked
/// out when first wanted.
pub struct Outlines {
    doc: Value,
    kinds: ShapeKinds,
    shapes: Vec<Value>,
    boxes: Vec<[f64; 4]>,
    rings: std::cell::RefCell<std::collections::HashMap<usize, std::rc::Rc<Vec<Ring>>>>,
}

impl Outlines {
    pub fn new(doc: &Value, shapes: &[Value]) -> Outlines {
        let kinds = super::kinds::kinds();
        // A brush line's box is its points and the most its width can add; the others have their own cheap box.
        let boxes = shapes
            .iter()
            .map(|sh| match s(sh, "type") {
                Some("stroke") => {
                    let pad = jv::f(&sh["brush"], "size") * 2.0 + jv::f(&sh["brush"]["tip"], "size") * 2.0 + 2.0;
                    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                    for p in list(sh, "points") {
                        let (x, y) = (jv::f(p, "x"), jv::f(p, "y"));
                        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                    }
                    [x0 - pad, y0 - pad, x1 + pad, y1 + pad]
                }
                _ => {
                    let b = shape_bounds(doc, &kinds, sh);
                    [b.x, b.y, b.x + b.w, b.y + b.h]
                }
            })
            .collect();
        Outlines { doc: doc.clone(), kinds, shapes: shapes.to_vec(), boxes, rings: Default::default() }
    }

    /// The outlines of the shapes within `reach` of a point.
    fn near(&self, p: Pt, reach: f64) -> Vec<std::rc::Rc<Vec<Ring>>> {
        let mut out = Vec::new();
        for (i, b) in self.boxes.iter().enumerate() {
            if p.0 >= b[0] - reach && p.0 <= b[2] + reach && p.1 >= b[1] - reach && p.1 <= b[3] + reach {
                let r = self.rings.borrow_mut().entry(i).or_insert_with(|| std::rc::Rc::new(shape_outlines(&self.doc, &self.kinds, &self.shapes[i]))).clone();
                out.push(r);
            }
        }
        out
    }

    fn snap(&self, p: Pt, reach: f64) -> Option<Pt> {
        let near = self.near(p, reach);
        let all: Vec<Ring> = near.iter().flat_map(|r| r.iter().cloned()).collect();
        snap_to_rings(&all, p, reach)
    }
}

/// The screen distance (px) the pointer has to travel along an edge before the trace fastens a point there by itself.
const FASTEN_PX: f64 = 70.0;
/// Snapped points closer together than this (screen px) are not both kept while tracing a vector outline.
const TRAIL_PX: f64 = 3.0;

fn gap(a: Pt, b: Pt) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn path_length(from: Pt, pts: &[Pt]) -> f64 {
    let mut at = from;
    let mut len = 0.0;
    for p in pts {
        len += gap(at, *p);
        at = *p;
    }
    len
}

/// One magnetic trace. `begin` it at the first click, `move_to` it with every pointer move, `place` a point by hand with a click, take the
/// last point `back`, and ask for the `outline` to close it. Points are fastened as you go (every so often along an edge, and on every
/// click), and `back` takes away the last fastened stretch.
pub struct MagneticTrace {
    src: Outlines,
    /// The points fastened so far, in order.
    pub pts: Vec<Pt>,
    /// The stretch from the last point to the pointer, which is not fastened yet.
    pub tail: Vec<Pt>,
    /// The point on an edge the pointer has clung to, or None when it is off on its own.
    pub target: Option<Pt>,
    cuts: Vec<usize>,
    via: Vec<Pt>,
    key: Option<[f64; 5]>,
}

impl MagneticTrace {
    pub fn new(src: Outlines) -> MagneticTrace {
        MagneticTrace { src, pts: Vec::new(), tail: Vec::new(), target: None, cuts: Vec::new(), via: Vec::new(), key: None }
    }

    /// Starts at the first click. `reach` is in document pixels, as are all the points.
    pub fn begin(&mut self, p: Pt, reach: f64) {
        self.pts.clear();
        self.cuts.clear();
        self.reset();
        let at = self.src.snap(p, reach).unwrap_or(p);
        self.pts.push(at);
        self.cuts.push(1);
    }

    /// The stretch between two points along an edge: where the pointer clung on the way, then the end.
    fn link(&self, to: Pt, via: &[Pt]) -> Vec<Pt> {
        match via.last() {
            Some(l) if *l == to => via.to_vec(),
            _ => [via, &[to][..]].concat(),
        }
    }

    /// The pointer is at `p`. `zoom` turns screen distances into document ones.
    pub fn move_to(&mut self, p: Pt, reach: f64, zoom: f64) {
        let Some(&from) = self.pts.last() else { return };
        let t = self.src.snap(p, reach);
        self.target = t;
        let Some(t) = t else {
            self.tail = vec![p];
            self.via.clear();
            self.key = None;
            return;
        };
        let lv = self.via.last().copied().unwrap_or(from);
        if gap(lv, t) > reach * 6.0 {
            self.via.clear();
        } else if gap(lv, t) >= TRAIL_PX / zoom && self.via.len() < 400 {
            self.via.push(t);
        }
        let k = [t.0, t.1, from.0, from.1, self.via.len() as f64];
        if self.key != Some(k) {
            self.tail = self.link(t, &self.via);
            self.key = Some(k);
        }
        if path_length(from, &self.tail) >= FASTEN_PX / zoom {
            self.fasten();
        }
    }

    /// A click at `p`: fastens a point there (on the edge it clings to), ahead of the stretch since the last one.
    pub fn place(&mut self, p: Pt, reach: f64, zoom: f64) {
        let before = self.pts.len();
        self.move_to(p, reach, zoom);
        // The move already fastened a point on the edge, which is what this click was asking for.
        if self.pts.len() != before {
            return;
        }
        if self.target.is_none() {
            self.tail = vec![p];
        }
        self.fasten();
    }

    /// Takes the last fastened stretch back. False when only the start is left, so there is nothing to take back.
    pub fn back(&mut self) -> bool {
        if self.cuts.len() <= 1 {
            return false;
        }
        self.cuts.pop();
        self.pts.truncate(*self.cuts.last().expect("one is left"));
        self.reset();
        true
    }

    /// The outline once closed: the points, the stretch to the pointer when it is clinging to an edge, and the way back to the start along
    /// the edge when there is one. The straight line from the end to the start is left implicit.
    pub fn outline(&self) -> Vec<Pt> {
        let mut out = self.pts.clone();
        if self.target.is_some() {
            for p in &self.tail {
                if out.last() != Some(p) {
                    out.push(*p);
                }
            }
        }
        if let (Some(&first), Some(&last)) = (out.first(), out.last()) {
            if first != last {
                for p in self.link(first, &[]) {
                    if p != first {
                        out.push(p);
                    }
                }
            }
        }
        out
    }

    fn fasten(&mut self) {
        let before = self.pts.len();
        for p in self.tail.clone() {
            if self.pts.last() != Some(&p) {
                self.pts.push(p);
            }
        }
        if self.pts.len() != before {
            self.cuts.push(self.pts.len());
        }
        self.reset();
    }

    fn reset(&mut self) {
        self.tail.clear();
        self.via.clear();
        self.key = None;
        self.target = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Vec<Ring> {
        vec![Ring { pts: vec![(100.0, 100.0), (200.0, 100.0), (200.0, 200.0), (100.0, 200.0)], closed: true }]
    }

    #[test]
    fn a_point_beside_an_edge_lands_on_it() {
        assert_eq!(snap_to_rings(&square(), (150.0, 94.0), 10.0), Some((150.0, 100.0)));
        assert_eq!(snap_to_rings(&square(), (150.0, 80.0), 10.0), None);
    }

    #[test]
    fn near_a_corner_it_lands_on_the_corner() {
        assert_eq!(snap_to_rings(&square(), (102.0, 96.0), 12.0), Some((100.0, 100.0)));
    }

    #[test]
    fn the_closing_side_of_a_ring_counts_and_an_open_line_has_none() {
        assert_eq!(snap_to_rings(&square(), (96.0, 150.0), 10.0), Some((100.0, 150.0)));
        let open = vec![Ring { pts: vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)], closed: false }];
        assert_eq!(snap_to_rings(&open, (50.0, 60.0), 10.0), None);
    }
}

//! A port of the npm package polygon-clipping 0.15.x (a Martinez-style sweep line), which is what Frameling's
//! booleans run on. Same rounder, same comparators, same splay trees and same output ring order, so every result
//! matches today's code vertex for vertex. Sweep events, segments and points live in arenas and refer to each other by
//! index, where the JS refers to objects (so "same point object" becomes "same point index").
//!
//! Anywhere the JS would throw (bad input, a ring it cannot close, a TypeError from a stale segment) the Rust returns
//! `Err(ClipError)`, so a caller can retry on a coarser grid the way merge.ts does.

mod robust;
mod splay;

use robust::orient2d;
use splay::{Tree, NIL};
use std::collections::HashMap;
use std::rc::Rc;

pub type Pair = [f64; 2];
pub type Ring = Vec<Pair>;
pub type Polygon = Vec<Ring>;
pub type MultiPolygon = Vec<Polygon>;

#[derive(Debug, Clone, PartialEq)]
pub struct ClipError(pub String);

impl std::fmt::Display for ClipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for ClipError {}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Union,
    Intersection,
    Xor,
    Difference,
}

pub fn union(geom: &MultiPolygon, more: &[MultiPolygon]) -> Result<MultiPolygon, ClipError> {
    run(Op::Union, geom, more)
}
pub fn intersection(geom: &MultiPolygon, more: &[MultiPolygon]) -> Result<MultiPolygon, ClipError> {
    run(Op::Intersection, geom, more)
}
pub fn xor(geom: &MultiPolygon, more: &[MultiPolygon]) -> Result<MultiPolygon, ClipError> {
    run(Op::Xor, geom, more)
}
pub fn difference(subject: &MultiPolygon, clipping: &[MultiPolygon]) -> Result<MultiPolygon, ClipError> {
    run(Op::Difference, subject, clipping)
}

/// Wraps one Polygon as a MultiPolygon (the JS takes either).
pub fn multi(p: Polygon) -> MultiPolygon {
    vec![p]
}

const MAX_QUEUE_SIZE: usize = 1_000_000;
const MAX_SWEEPLINE_SEGMENTS: usize = 1_000_000;

/// Throws, the way the JS does. Caught again in `run`.
fn fail(msg: &str) -> ! {
    std::panic::resume_unwind(Box::new(ClipError(msg.to_string())))
}

// ---------------------------------------------------------------------------------------------------------------
// numbers

const EPSILON: f64 = f64::EPSILON;
const EPSILON_SQ: f64 = EPSILON * EPSILON;

/// FLP comparator
fn flp_cmp(a: f64, b: f64) -> i32 {
    if -EPSILON < a && a < EPSILON && -EPSILON < b && b < EPSILON {
        return 0;
    }
    let ab = a - b;
    if ab * ab < EPSILON_SQ * a * b {
        return 0;
    }
    if a < b { -1 } else { 1 }
}

fn default_cmp(a: f64, b: f64) -> i32 {
    if a > b {
        1
    } else if a < b {
        -1
    } else {
        0
    }
}

struct CoordRounder {
    tree: Tree<f64>,
}

impl CoordRounder {
    fn new() -> Self {
        let mut r = CoordRounder { tree: Tree::new(0.0) };
        // preseed with 0 so we don't end up with values < Number.EPSILON
        r.round(0.0);
        r
    }

    fn round(&mut self, coord: f64) -> f64 {
        let mut c = |a: f64, b: f64| default_cmp(a, b);
        let node = self.tree.add(coord, &mut c);
        if let Some(p) = self.tree.prev(node, &mut c) {
            let pk = self.tree.key(p);
            if flp_cmp(self.tree.key(node), pk) == 0 {
                self.tree.remove(coord, &mut c);
                return pk;
            }
        }
        if let Some(n) = self.tree.next(node, &mut c) {
            let nk = self.tree.key(n);
            if flp_cmp(self.tree.key(node), nk) == 0 {
                self.tree.remove(coord, &mut c);
                return nk;
            }
        }
        coord
    }
}

struct PtRounder {
    x: CoordRounder,
    y: CoordRounder,
}

impl PtRounder {
    fn new() -> Self {
        PtRounder { x: CoordRounder::new(), y: CoordRounder::new() }
    }
    fn round(&mut self, x: f64, y: f64) -> (f64, f64) {
        (self.x.round(x), self.y.round(y))
    }
}

#[derive(Clone, Copy)]
struct Bbox {
    llx: f64,
    lly: f64,
    urx: f64,
    ury: f64,
}

fn in_bbox(b: &Bbox, x: f64, y: f64) -> bool {
    b.llx <= x && x <= b.urx && b.lly <= y && y <= b.ury
}

fn bbox_overlap(b1: &Bbox, b2: &Bbox) -> Option<Bbox> {
    if b2.urx < b1.llx || b1.urx < b2.llx || b2.ury < b1.lly || b1.ury < b2.lly {
        return None;
    }
    let lower_x = if b1.llx < b2.llx { b2.llx } else { b1.llx };
    let upper_x = if b1.urx < b2.urx { b1.urx } else { b2.urx };
    let lower_y = if b1.lly < b2.lly { b2.lly } else { b1.lly };
    let upper_y = if b1.ury < b2.ury { b1.ury } else { b2.ury };
    Some(Bbox { llx: lower_x, lly: lower_y, urx: upper_x, ury: upper_y })
}

fn cross(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.1 - a.1 * b.0
}
fn dot(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.0 + a.1 * b.1
}
fn length(v: (f64, f64)) -> f64 {
    dot(v, v).sqrt()
}

fn sine_of_angle(shared: (f64, f64), base: (f64, f64), angle: (f64, f64)) -> f64 {
    let vbase = (base.0 - shared.0, base.1 - shared.1);
    let vangle = (angle.0 - shared.0, angle.1 - shared.1);
    cross(vangle, vbase) / length(vangle) / length(vbase)
}

fn cosine_of_angle(shared: (f64, f64), base: (f64, f64), angle: (f64, f64)) -> f64 {
    let vbase = (base.0 - shared.0, base.1 - shared.1);
    let vangle = (angle.0 - shared.0, angle.1 - shared.1);
    dot(vangle, vbase) / length(vangle) / length(vbase)
}

fn horizontal_intersection(pt: (f64, f64), v: (f64, f64), y: f64) -> Option<(f64, f64)> {
    if v.1 == 0.0 {
        return None;
    }
    Some((pt.0 + v.0 / v.1 * (y - pt.1), y))
}

fn vertical_intersection(pt: (f64, f64), v: (f64, f64), x: f64) -> Option<(f64, f64)> {
    if v.0 == 0.0 {
        return None;
    }
    Some((x, pt.1 + v.1 / v.0 * (x - pt.0)))
}

/// The intersection of two lines, each a base point and a vector. None for parallel ones.
fn line_intersection(pt1: (f64, f64), v1: (f64, f64), pt2: (f64, f64), v2: (f64, f64)) -> Option<(f64, f64)> {
    if v1.0 == 0.0 {
        return vertical_intersection(pt2, v2, pt1.0);
    }
    if v2.0 == 0.0 {
        return vertical_intersection(pt1, v1, pt2.0);
    }
    if v1.1 == 0.0 {
        return horizontal_intersection(pt2, v2, pt1.1);
    }
    if v2.1 == 0.0 {
        return horizontal_intersection(pt1, v1, pt2.1);
    }
    let kross = cross(v1, v2);
    if kross == 0.0 {
        return None;
    }
    let ve = (pt2.0 - pt1.0, pt2.1 - pt1.1);
    let d1 = cross(ve, v1) / kross;
    let d2 = cross(ve, v2) / kross;
    let x1 = pt1.0 + d2 * v1.0;
    let x2 = pt2.0 + d1 * v2.0;
    let y1 = pt1.1 + d2 * v1.1;
    let y2 = pt2.1 + d1 * v2.1;
    Some(((x1 + x2) / 2.0, (y1 + y2) / 2.0))
}

fn compare_points(a: (f64, f64), b: (f64, f64)) -> i32 {
    if a.0 < b.0 {
        return -1;
    }
    if a.0 > b.0 {
        return 1;
    }
    if a.1 < b.1 {
        return -1;
    }
    if a.1 > b.1 {
        return 1;
    }
    0
}

/// V8's Array.prototype.sort for short arrays (under 64 items: one run, then binary insertion), so an inconsistent
/// comparator gives the same order as in Node. Longer arrays fall back to a plain stable sort.
fn v8_sort(a: &mut Vec<usize>, cmp: &mut dyn FnMut(usize, usize) -> i32) {
    let n = a.len();
    if n < 2 {
        return;
    }
    if n >= 64 {
        a.sort_by(|x, y| cmp(*x, *y).cmp(&0));
        return;
    }
    // CountAndMakeRun
    let mut run_length = 2;
    let order = cmp(a[1], a[0]);
    let descending = order < 0;
    let mut previous = a[1];
    let mut idx = 2;
    while idx < n {
        let current = a[idx];
        let order = cmp(current, previous);
        if descending {
            if order >= 0 {
                break;
            }
        } else if order < 0 {
            break;
        }
        previous = current;
        run_length += 1;
        idx += 1;
    }
    if descending {
        a[0..run_length].reverse();
    }
    // BinaryInsertionSort from the end of the run
    let mut start = run_length;
    while start < n {
        let mut left = 0;
        let mut right = start;
        let pivot = a[start];
        while left < right {
            let mid = left + ((right - left) >> 1);
            if cmp(pivot, a[mid]) < 0 {
                right = mid;
            } else {
                left = mid + 1;
            }
        }
        let mut p = start;
        while p > left {
            a[p] = a[p - 1];
            p -= 1;
        }
        a[left] = pivot;
        start += 1;
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the arenas

struct Pt {
    x: f64,
    y: f64,
    /// None until the first sweep event is made on this point (JS: undefined).
    events: Option<Vec<usize>>,
}

struct Se {
    point: usize,
    is_left: bool,
    segment: usize,
    other_se: usize,
    consumed_by: Option<usize>,
}

struct State {
    rings: Vec<usize>,
    windings: Vec<i32>,
    multi_polys: Vec<usize>,
}

struct Seg {
    id: usize,
    left_se: usize,
    right_se: usize,
    rings: Option<Vec<usize>>,
    windings: Option<Vec<i32>>,
    ring_out: Option<usize>,
    consumed_by: Option<usize>,
    prev: Option<usize>,
    prev_in_result: Option<Option<usize>>,
    before_state: Option<Rc<State>>,
    after_state: Option<Rc<State>>,
    is_in_result: Option<bool>,
}

struct RingIn {
    poly: usize,
    is_exterior: bool,
}

struct PolyIn {
    multi_poly: usize,
}

struct MpIn {
    is_subject: bool,
}

struct RingOut {
    events: Vec<usize>,
    poly: Option<usize>,
    is_exterior: Option<bool>,
    enclosing: Option<Option<usize>>,
}

struct PolyOut {
    exterior: usize,
    interiors: Vec<usize>,
}

struct Ctx {
    /// How deep the ring-enclosing recursion is. The JS recurses without end on some degenerate input and throws a
    /// RangeError (which Frameling's merge.ts catches and retries on a coarser grid); this stands in for that.
    depth: usize,
    pts: Vec<Pt>,
    ses: Vec<Se>,
    segs: Vec<Seg>,
    rings_in: Vec<RingIn>,
    polys_in: Vec<PolyIn>,
    mps_in: Vec<MpIn>,
    rings_out: Vec<RingOut>,
    rounder: PtRounder,
    op: Op,
    num_multi_polys: usize,
}

struct MpBuilt {
    bbox: Bbox,
    events: Vec<usize>,
}

fn invalid() -> ! {
    fail("Input geometry is not a valid Polygon or MultiPolygon")
}

impl Ctx {
    fn new(op: Op) -> Self {
        Ctx {
            depth: 0,
            pts: Vec::new(),
            ses: Vec::new(),
            segs: Vec::new(),
            rings_in: Vec::new(),
            polys_in: Vec::new(),
            mps_in: Vec::new(),
            rings_out: Vec::new(),
            rounder: PtRounder::new(),
            op,
            num_multi_polys: 0,
        }
    }

    fn new_point(&mut self, x: f64, y: f64) -> usize {
        self.pts.push(Pt { x, y, events: None });
        self.pts.len() - 1
    }

    fn pxy(&self, p: usize) -> (f64, f64) {
        (self.pts[p].x, self.pts[p].y)
    }

    /// The coordinates of an event's point.
    fn exy(&self, se: usize) -> (f64, f64) {
        self.pxy(self.ses[se].point)
    }

    // --- sweep events

    /// SweepEvent constructor: the point's events list starts or grows.
    fn new_se(&mut self, point: usize, is_left: bool) -> usize {
        let id = self.ses.len();
        self.ses.push(Se { point, is_left, segment: NIL, other_se: NIL, consumed_by: None });
        match &mut self.pts[point].events {
            None => self.pts[point].events = Some(vec![id]),
            Some(v) => v.push(id),
        }
        id
    }

    fn compare_events(&mut self, a: usize, b: usize) -> i32 {
        let pt_cmp = compare_points(self.exy(a), self.exy(b));
        if pt_cmp != 0 {
            return pt_cmp;
        }
        if self.ses[a].point != self.ses[b].point {
            self.link(a, b);
        }
        if self.ses[a].is_left != self.ses[b].is_left {
            return if self.ses[a].is_left { 1 } else { -1 };
        }
        self.seg_compare(self.ses[a].segment, self.ses[b].segment)
    }

    fn link(&mut self, this: usize, other: usize) {
        let tp = self.ses[this].point;
        let op = self.ses[other].point;
        if op == tp {
            fail("Tried to link already linked events");
        }
        let other_events = self.pts[op].events.clone().unwrap();
        for evt in other_events {
            self.pts[tp].events.as_mut().unwrap().push(evt);
            self.ses[evt].point = tp;
        }
        self.check_for_consuming(this);
    }

    /// Do a pass over our linked events and check to see if any pair of segments match, and should be consumed.
    fn check_for_consuming(&mut self, this: usize) {
        let tp = self.ses[this].point;
        let num_events = self.pts[tp].events.as_ref().unwrap().len();
        for i in 0..num_events {
            let evt1 = self.pts[tp].events.as_ref().unwrap()[i];
            if self.segs[self.ses[evt1].segment].consumed_by.is_some() {
                continue;
            }
            for j in (i + 1)..num_events {
                let evt2 = self.pts[tp].events.as_ref().unwrap()[j];
                if self.ses[evt2].consumed_by.is_some() {
                    continue;
                }
                let p1 = self.ses[self.ses[evt1].other_se].point;
                let p2 = self.ses[self.ses[evt2].other_se].point;
                if p1 != p2 {
                    continue;
                }
                let s1 = self.ses[evt1].segment;
                let s2 = self.ses[evt2].segment;
                self.consume(s1, s2);
            }
        }
    }

    fn available_linked_events(&mut self, this: usize) -> Vec<usize> {
        let tp = self.ses[this].point;
        let all = self.pts[tp].events.clone().unwrap();
        let mut events = Vec::new();
        for evt in all {
            if evt != this {
                let seg = self.ses[evt].segment;
                if self.segs[seg].ring_out.is_none() && self.is_in_result(seg) {
                    events.push(evt);
                }
            }
        }
        events
    }

    /// Sorts linked events so the one giving the smallest left-side angle comes first.
    fn leftmost_sort(&mut self, this: usize, base_event: usize, events: &mut Vec<usize>) {
        let shared = self.exy(this);
        let base = self.exy(base_event);
        let mut cache: HashMap<usize, (f64, f64)> = HashMap::new();
        for &e in events.iter() {
            let next = self.ses[e].other_se;
            let np = self.exy(next);
            cache.insert(e, (sine_of_angle(shared, base, np), cosine_of_angle(shared, base, np)));
        }
        let mut cmp = |a: usize, b: usize| -> i32 {
            let (asine, acosine) = cache[&a];
            let (bsine, bcosine) = cache[&b];
            // both on or above x-axis
            if asine >= 0.0 && bsine >= 0.0 {
                if acosine < bcosine {
                    return 1;
                }
                if acosine > bcosine {
                    return -1;
                }
                return 0;
            }
            // both below x-axis
            if asine < 0.0 && bsine < 0.0 {
                if acosine < bcosine {
                    return -1;
                }
                if acosine > bcosine {
                    return 1;
                }
                return 0;
            }
            // one above x-axis, one below
            if bsine < asine {
                return -1;
            }
            if bsine > asine {
                return 1;
            }
            0
        };
        v8_sort(events, &mut cmp);
    }

    // --- segments

    fn new_segment(&mut self, left_se: usize, right_se: usize, rings: Vec<usize>, windings: Vec<i32>) -> usize {
        let id = self.segs.len() + 1;
        let s = self.segs.len();
        self.segs.push(Seg {
            id,
            left_se,
            right_se,
            rings: Some(rings),
            windings: Some(windings),
            ring_out: None,
            consumed_by: None,
            prev: None,
            prev_in_result: None,
            before_state: None,
            after_state: None,
            is_in_result: None,
        });
        self.ses[left_se].segment = s;
        self.ses[left_se].other_se = right_se;
        self.ses[right_se].segment = s;
        self.ses[right_se].other_se = left_se;
        s
    }

    fn segment_from_ring(&mut self, pt1: usize, pt2: usize, ring: usize) -> usize {
        let (left_pt, right_pt, winding);
        let c = compare_points(self.pxy(pt1), self.pxy(pt2));
        if c < 0 {
            left_pt = pt1;
            right_pt = pt2;
            winding = 1;
        } else if c > 0 {
            left_pt = pt2;
            right_pt = pt1;
            winding = -1;
        } else {
            fail("Tried to create degenerate segment");
        }
        let left_se = self.new_se(left_pt, true);
        let right_se = self.new_se(right_pt, false);
        self.new_segment(left_se, right_se, vec![ring], vec![winding])
    }

    fn replace_right_se(&mut self, seg: usize, new_right: usize) {
        self.segs[seg].right_se = new_right;
        self.ses[new_right].segment = seg;
        self.ses[new_right].other_se = self.segs[seg].left_se;
        let l = self.segs[seg].left_se;
        self.ses[l].other_se = new_right;
    }

    fn seg_bbox(&self, s: usize) -> Bbox {
        let (lx, y1) = self.exy(self.segs[s].left_se);
        let (rx, y2) = self.exy(self.segs[s].right_se);
        Bbox { llx: lx, lly: if y1 < y2 { y1 } else { y2 }, urx: rx, ury: if y1 > y2 { y1 } else { y2 } }
    }

    fn seg_vector(&self, s: usize) -> (f64, f64) {
        let l = self.exy(self.segs[s].left_se);
        let r = self.exy(self.segs[s].right_se);
        (r.0 - l.0, r.1 - l.1)
    }

    fn is_an_endpoint(&self, s: usize, p: (f64, f64)) -> bool {
        let l = self.exy(self.segs[s].left_se);
        let r = self.exy(self.segs[s].right_se);
        (p.0 == l.0 && p.1 == l.1) || (p.0 == r.0 && p.1 == r.1)
    }

    /// 1: the point lies above the segment, 0: colinear, -1: below.
    fn seg_compare_point(&self, s: usize, p: (f64, f64)) -> i32 {
        if self.is_an_endpoint(s, p) {
            return 0;
        }
        let l = self.exy(self.segs[s].left_se);
        let r = self.exy(self.segs[s].right_se);
        let v = self.seg_vector(s);
        // exactly vertical segments
        if l.0 == r.0 {
            if p.0 == l.0 {
                return 0;
            }
            return if p.0 < l.0 { 1 } else { -1 };
        }
        // nearly vertical segments with an intersection
        let y_dist = (p.1 - l.1) / v.1;
        let x_from_y_dist = l.0 + y_dist * v.0;
        if p.0 == x_from_y_dist {
            return 0;
        }
        // general case
        let x_dist = (p.0 - l.0) / v.0;
        let y_from_x_dist = l.1 + x_dist * v.1;
        if p.1 == y_from_x_dist {
            return 0;
        }
        if p.1 < y_from_x_dist { -1 } else { 1 }
    }

    /// Ordering of segments in the sweep line tree.
    fn seg_compare(&self, a: usize, b: usize) -> i32 {
        let sa = &self.segs[a];
        let sb = &self.segs[b];
        let (alx, aly) = self.exy(sa.left_se);
        let (blx, bly) = self.exy(sb.left_se);
        let (arx, ary) = self.exy(sa.right_se);
        let (brx, bry) = self.exy(sb.right_se);

        // check if they're even in the same vertical plane
        if brx < alx {
            return 1;
        }
        if arx < blx {
            return -1;
        }

        // is left endpoint of segment B the right-more?
        if alx < blx {
            if bly < aly && bly < ary {
                return 1;
            }
            if bly > aly && bly > ary {
                return -1;
            }
            let a_cmp_b_left = self.seg_compare_point(a, (blx, bly));
            if a_cmp_b_left < 0 {
                return 1;
            }
            if a_cmp_b_left > 0 {
                return -1;
            }
            let b_cmp_a_right = self.seg_compare_point(b, (arx, ary));
            if b_cmp_a_right != 0 {
                return b_cmp_a_right;
            }
            return -1;
        }

        // is left endpoint of segment A the right-more?
        if alx > blx {
            if aly < bly && aly < bry {
                return -1;
            }
            if aly > bly && aly > bry {
                return 1;
            }
            let b_cmp_a_left = self.seg_compare_point(b, (alx, aly));
            if b_cmp_a_left != 0 {
                return b_cmp_a_left;
            }
            let a_cmp_b_right = self.seg_compare_point(a, (brx, bry));
            if a_cmp_b_right < 0 {
                return 1;
            }
            if a_cmp_b_right > 0 {
                return -1;
            }
            return 1;
        }

        // the two left endpoints are in the same vertical plane
        if aly < bly {
            return -1;
        }
        if aly > bly {
            return 1;
        }

        // left endpoints are identical: check for colinearity by using the left-more right endpoint
        if arx < brx {
            let b_cmp_a_right = self.seg_compare_point(b, (arx, ary));
            if b_cmp_a_right != 0 {
                return b_cmp_a_right;
            }
        }
        if arx > brx {
            let a_cmp_b_right = self.seg_compare_point(a, (brx, bry));
            if a_cmp_b_right < 0 {
                return 1;
            }
            if a_cmp_b_right > 0 {
                return -1;
            }
        }
        if arx != brx {
            // are these two [almost] vertical segments with opposite orientation?
            let ay = ary - aly;
            let ax = arx - alx;
            let by = bry - bly;
            let bx = brx - blx;
            if ay > ax && by < bx {
                return 1;
            }
            if ay < ax && by > bx {
                return -1;
            }
        }

        // colinear segments with matching orientation: the one with the more left-more right endpoint is first
        if arx > brx {
            return 1;
        }
        if arx < brx {
            return -1;
        }
        if ary < bry {
            return -1;
        }
        if ary > bry {
            return 1;
        }
        // identical segments: creation order breaks the tie
        if sa.id < sb.id {
            return -1;
        }
        if sa.id > sb.id {
            return 1;
        }
        0
    }

    /// The first non-trivial intersection between two segments (in sweep line order), if there is one.
    fn get_intersection(&mut self, this: usize, other: usize) -> Option<usize> {
        let t_bbox = self.seg_bbox(this);
        let o_bbox = self.seg_bbox(other);
        let overlap = bbox_overlap(&t_bbox, &o_bbox)?;

        let tlp = self.ses[self.segs[this].left_se].point;
        let trp = self.ses[self.segs[this].right_se].point;
        let olp = self.ses[self.segs[other].left_se].point;
        let orp = self.ses[self.segs[other].right_se].point;
        let (tl, tr, ol, or) = (self.pxy(tlp), self.pxy(trp), self.pxy(olp), self.pxy(orp));

        let touches_other_lse = in_bbox(&t_bbox, ol.0, ol.1) && self.seg_compare_point(this, ol) == 0;
        let touches_this_lse = in_bbox(&o_bbox, tl.0, tl.1) && self.seg_compare_point(other, tl) == 0;
        let touches_other_rse = in_bbox(&t_bbox, or.0, or.1) && self.seg_compare_point(this, or) == 0;
        let touches_this_rse = in_bbox(&o_bbox, tr.0, tr.1) && self.seg_compare_point(other, tr) == 0;

        // do left endpoints match?
        if touches_this_lse && touches_other_lse {
            if touches_this_rse && !touches_other_rse {
                return Some(trp);
            }
            if !touches_this_rse && touches_other_rse {
                return Some(orp);
            }
            return None;
        }

        if touches_this_lse {
            if touches_other_rse && tl.0 == or.0 && tl.1 == or.1 {
                return None;
            }
            return Some(tlp);
        }

        if touches_other_lse {
            if touches_this_rse && tr.0 == ol.0 && tr.1 == ol.1 {
                return None;
            }
            return Some(olp);
        }

        // trivial intersection on right endpoints
        if touches_this_rse && touches_other_rse {
            return None;
        }

        // t-intersections on just one right endpoint
        if touches_this_rse {
            return Some(trp);
        }
        if touches_other_rse {
            return Some(orp);
        }

        // none of our endpoints intersect: look for a general intersection between the infinite lines
        let pt = line_intersection(tl, self.seg_vector(this), ol, self.seg_vector(other))?;
        if !in_bbox(&overlap, pt.0, pt.1) {
            return None;
        }
        let (rx, ry) = self.rounder.round(pt.0, pt.1);
        Some(self.new_point(rx, ry))
    }

    /// Splits a segment on a point. Returns the new sweep events.
    fn split(&mut self, seg: usize, point: usize) -> Vec<usize> {
        let mut new_events = Vec::new();
        let already_linked = self.pts[point].events.is_some();
        let new_left = self.new_se(point, true);
        let new_right = self.new_se(point, false);
        let old_right = self.segs[seg].right_se;
        self.replace_right_se(seg, new_right);
        new_events.push(new_right);
        new_events.push(new_left);
        let rings = self.segs[seg].rings.clone().unwrap_or_else(|| fail("TypeError: segment has no rings"));
        let windings = self.segs[seg].windings.clone().unwrap_or_else(|| fail("TypeError: segment has no windings"));
        let new_seg = self.new_segment(new_left, old_right, rings, windings);

        // when splitting a nearly vertical downward-facing segment, a new segment can come out vertical, in which
        // case its left and right events may need to be swapped
        if compare_points(self.exy(self.segs[new_seg].left_se), self.exy(self.segs[new_seg].right_se)) > 0 {
            self.swap_events(new_seg);
        }
        if compare_points(self.exy(self.segs[seg].left_se), self.exy(self.segs[seg].right_se)) > 0 {
            self.swap_events(seg);
        }

        if already_linked {
            self.check_for_consuming(new_left);
            self.check_for_consuming(new_right);
        }
        new_events
    }

    fn swap_events(&mut self, seg: usize) {
        let tmp = self.segs[seg].right_se;
        self.segs[seg].right_se = self.segs[seg].left_se;
        self.segs[seg].left_se = tmp;
        let (l, r) = (self.segs[seg].left_se, self.segs[seg].right_se);
        self.ses[l].is_left = true;
        self.ses[r].is_left = false;
        match &mut self.segs[seg].windings {
            Some(w) => {
                for x in w.iter_mut() {
                    *x *= -1;
                }
            }
            None => fail("TypeError: segment has no windings"),
        }
    }

    /// Consume another segment: take its rings under our wing. Used for perfectly overlapping segments.
    fn consume(&mut self, this: usize, other: usize) {
        let mut consumer = this;
        let mut consumee = other;
        while let Some(c) = self.segs[consumer].consumed_by {
            consumer = c;
        }
        while let Some(c) = self.segs[consumee].consumed_by {
            consumee = c;
        }
        let cmp = self.seg_compare(consumer, consumee);
        if cmp == 0 {
            return; // already consumed
        }
        // the winner of the consumption is the earlier segment according to sweep line ordering
        if cmp > 0 {
            std::mem::swap(&mut consumer, &mut consumee);
        }
        // make sure a segment doesn't consume its prev
        if self.segs[consumer].prev == Some(consumee) {
            std::mem::swap(&mut consumer, &mut consumee);
        }
        let crings = self.segs[consumee].rings.take().unwrap_or_else(|| fail("TypeError: segment has no rings"));
        let cwindings = self.segs[consumee].windings.take().unwrap_or_else(|| fail("TypeError: segment has no windings"));
        for i in 0..crings.len() {
            let ring = crings[i];
            let winding = cwindings[i];
            let rings = self.segs[consumer].rings.as_mut().unwrap_or_else(|| fail("TypeError: segment has no rings"));
            match rings.iter().position(|r| *r == ring) {
                None => {
                    rings.push(ring);
                    self.segs[consumer].windings.as_mut().unwrap().push(winding);
                }
                Some(index) => self.segs[consumer].windings.as_mut().unwrap()[index] += winding,
            }
        }
        self.segs[consumee].consumed_by = Some(consumer);

        // mark sweep events consumed as to maintain ordering in sweep event queue
        let (cl, cr) = (self.segs[consumer].left_se, self.segs[consumer].right_se);
        let (el, er) = (self.segs[consumee].left_se, self.segs[consumee].right_se);
        self.ses[el].consumed_by = Some(cl);
        self.ses[er].consumed_by = Some(cr);
    }

    /// The first segment in the previous segment chain that is in the result.
    fn prev_in_result(&mut self, s: usize) -> Option<usize> {
        let mut chain = Vec::new();
        let mut cur = s;
        let result;
        loop {
            if let Some(c) = self.segs[cur].prev_in_result {
                result = c;
                break;
            }
            chain.push(cur);
            match self.segs[cur].prev {
                None => {
                    result = None;
                    break;
                }
                Some(p) => {
                    if self.is_in_result(p) {
                        result = Some(p);
                        break;
                    }
                    cur = p;
                }
            }
        }
        for c in chain {
            self.segs[c].prev_in_result = Some(result);
        }
        result
    }

    fn before_state(&mut self, s: usize) -> Rc<State> {
        if let Some(b) = &self.segs[s].before_state {
            return b.clone();
        }
        let b = match self.segs[s].prev {
            None => Rc::new(State { rings: vec![], windings: vec![], multi_polys: vec![] }),
            Some(p) => {
                let seg = self.segs[p].consumed_by.unwrap_or(p);
                self.after_state(seg)
            }
        };
        self.segs[s].before_state = Some(b.clone());
        b
    }

    /// The state just after this segment. Walks the prev chain without recursion (it can be thousands long).
    fn after_state(&mut self, s: usize) -> Rc<State> {
        if let Some(a) = &self.segs[s].after_state {
            return a.clone();
        }
        let mut chain = Vec::new();
        let mut cur = s;
        loop {
            if self.segs[cur].after_state.is_some() {
                break;
            }
            chain.push(cur);
            if self.segs[cur].before_state.is_some() {
                break;
            }
            match self.segs[cur].prev {
                None => break,
                Some(p) => cur = self.segs[p].consumed_by.unwrap_or(p),
            }
        }
        for &c in chain.iter().rev() {
            let before = self.before_state(c);
            let mut rings_after = before.rings.clone();
            let mut windings_after = before.windings.clone();
            let rings = self.segs[c].rings.clone().unwrap_or_else(|| fail("TypeError: segment has no rings"));
            let windings = self.segs[c].windings.clone().unwrap_or_else(|| fail("TypeError: segment has no windings"));
            for i in 0..rings.len() {
                let ring = rings[i];
                let winding = windings[i];
                match rings_after.iter().position(|r| *r == ring) {
                    None => {
                        rings_after.push(ring);
                        windings_after.push(winding);
                    }
                    Some(index) => windings_after[index] += winding,
                }
            }
            // polys after
            let mut polys_after: Vec<usize> = Vec::new();
            let mut polys_exclude: Vec<usize> = Vec::new();
            for i in 0..rings_after.len() {
                if windings_after[i] == 0 {
                    continue; // non-zero rule
                }
                let ring = rings_after[i];
                let poly = self.rings_in[ring].poly;
                if polys_exclude.contains(&poly) {
                    continue;
                }
                if self.rings_in[ring].is_exterior {
                    polys_after.push(poly);
                } else {
                    if !polys_exclude.contains(&poly) {
                        polys_exclude.push(poly);
                    }
                    if let Some(index) = polys_after.iter().position(|p| *p == poly) {
                        polys_after.remove(index);
                    }
                }
            }
            // multi polys after
            let mut mps_after: Vec<usize> = Vec::new();
            for &p in &polys_after {
                let mp = self.polys_in[p].multi_poly;
                if !mps_after.contains(&mp) {
                    mps_after.push(mp);
                }
            }
            self.segs[c].after_state = Some(Rc::new(State { rings: rings_after, windings: windings_after, multi_polys: mps_after }));
        }
        self.segs[s].after_state.clone().unwrap()
    }

    /// Is this segment part of the final result?
    fn is_in_result(&mut self, s: usize) -> bool {
        if self.segs[s].consumed_by.is_some() {
            return false;
        }
        if let Some(r) = self.segs[s].is_in_result {
            return r;
        }
        let mps_before = self.before_state(s).multi_polys.clone();
        let mps_after = self.after_state(s).multi_polys.clone();
        let r = match self.op {
            Op::Union => (mps_before.is_empty()) != (mps_after.is_empty()),
            Op::Intersection => {
                let (least, most) = if mps_before.len() < mps_after.len() { (mps_before.len(), mps_after.len()) } else { (mps_after.len(), mps_before.len()) };
                most == self.num_multi_polys && least < most
            }
            Op::Xor => (mps_before.len() as i64 - mps_after.len() as i64).abs() % 2 == 1,
            Op::Difference => {
                let just_subject = |mps: &Vec<usize>| mps.len() == 1 && self.mps_in[mps[0]].is_subject;
                just_subject(&mps_before) != just_subject(&mps_after)
            }
        };
        self.segs[s].is_in_result = Some(r);
        r
    }

    // --- input

    fn build_ring(&mut self, geom_ring: &Ring, poly: usize, is_exterior: bool) -> (Bbox, Vec<usize>) {
        if geom_ring.is_empty() {
            invalid();
        }
        let ring = self.rings_in.len();
        self.rings_in.push(RingIn { poly, is_exterior });
        let (fx, fy) = self.rounder.round(geom_ring[0][0], geom_ring[0][1]);
        let first = self.new_point(fx, fy);
        let mut bbox = Bbox { llx: fx, lly: fy, urx: fx, ury: fy };
        let mut prev = first;
        let mut events = Vec::new();
        let mut push_segment = |ctx: &mut Ctx, a: usize, b: usize| {
            let s = ctx.segment_from_ring(a, b, ring);
            events.push(ctx.segs[s].left_se);
            events.push(ctx.segs[s].right_se);
        };
        for p in geom_ring.iter().skip(1) {
            let (x, y) = self.rounder.round(p[0], p[1]);
            let point = self.new_point(x, y);
            // skip repeated points
            if x == self.pts[prev].x && y == self.pts[prev].y {
                continue;
            }
            push_segment(self, prev, point);
            if x < bbox.llx {
                bbox.llx = x;
            }
            if y < bbox.lly {
                bbox.lly = y;
            }
            if x > bbox.urx {
                bbox.urx = x;
            }
            if y > bbox.ury {
                bbox.ury = y;
            }
            prev = point;
        }
        // add a segment from last to first if last is not the same as first
        if self.pts[first].x != self.pts[prev].x || self.pts[first].y != self.pts[prev].y {
            push_segment(self, prev, first);
        }
        (bbox, events)
    }

    fn build_poly(&mut self, geom_poly: &Polygon, multi_poly: usize) -> (Bbox, Vec<usize>) {
        if geom_poly.is_empty() {
            invalid();
        }
        let poly = self.polys_in.len();
        self.polys_in.push(PolyIn { multi_poly });
        let (mut bbox, mut events) = self.build_ring(&geom_poly[0], poly, true);
        for r in geom_poly.iter().skip(1) {
            let (rb, re) = self.build_ring(r, poly, false);
            if rb.llx < bbox.llx {
                bbox.llx = rb.llx;
            }
            if rb.lly < bbox.lly {
                bbox.lly = rb.lly;
            }
            if rb.urx > bbox.urx {
                bbox.urx = rb.urx;
            }
            if rb.ury > bbox.ury {
                bbox.ury = rb.ury;
            }
            events.extend(re);
        }
        (bbox, events)
    }

    fn build_multi(&mut self, geom: &MultiPolygon, is_subject: bool) -> MpBuilt {
        let mp = self.mps_in.len();
        self.mps_in.push(MpIn { is_subject });
        let mut bbox = Bbox { llx: f64::INFINITY, lly: f64::INFINITY, urx: f64::NEG_INFINITY, ury: f64::NEG_INFINITY };
        let mut events = Vec::new();
        for p in geom {
            let (pb, pe) = self.build_poly(p, mp);
            if pb.llx < bbox.llx {
                bbox.llx = pb.llx;
            }
            if pb.lly < bbox.lly {
                bbox.lly = pb.lly;
            }
            if pb.urx > bbox.urx {
                bbox.urx = pb.urx;
            }
            if pb.ury > bbox.ury {
                bbox.ury = pb.ury;
            }
            events.extend(pe);
        }
        MpBuilt { bbox, events }
    }

    // --- output

    fn ring_out_new(&mut self, events: Vec<usize>) -> usize {
        let id = self.rings_out.len();
        for &e in &events {
            let s = self.ses[e].segment;
            self.segs[s].ring_out = Some(id);
        }
        self.rings_out.push(RingOut { events, poly: None, is_exterior: None, enclosing: None });
        id
    }

    /// Computes and returns a series of closed rings from all the segments marked to be part of the result.
    fn ring_out_factory(&mut self, all_segments: &[usize]) -> Vec<usize> {
        let mut rings_out = Vec::new();
        for &segment in all_segments {
            if !self.is_in_result(segment) || self.segs[segment].ring_out.is_some() {
                continue;
            }
            let mut event = self.segs[segment].left_se;
            let mut next_event = self.segs[segment].right_se;
            let mut events = vec![event];
            let starting_point = self.ses[event].point;
            let mut intersection_les: Vec<(usize, usize)> = Vec::new(); // (index, point)

            // walk the chain of linked events to form a closed ring
            loop {
                let prev_event = event;
                event = next_event;
                events.push(event);

                // is the ring complete?
                if self.ses[event].point == starting_point {
                    break;
                }
                loop {
                    let mut available = self.available_linked_events(event);

                    // did we hit a dead end? This shouldn't happen.
                    if available.is_empty() {
                        let fp = self.exy(events[0]);
                        let lp = self.exy(events[events.len() - 1]);
                        fail(&format!("Unable to complete output ring starting at [{}, {}]. Last matching segment found ends at [{}, {}].", fp.0, fp.1, lp.0, lp.1));
                    }

                    // only one way to go, so continue on the path
                    if available.len() == 1 {
                        next_event = self.ses[available[0]].other_se;
                        break;
                    }

                    // we must have an intersection: check for a completed loop
                    let ev_point = self.ses[event].point;
                    let index_le = intersection_les.iter().position(|il| il.1 == ev_point);
                    if let Some(j) = index_le {
                        // found a completed loop: cut that off and make a ring
                        let removed = intersection_les.split_off(j);
                        let mut ring_events = events.split_off(removed[0].0);
                        let first_other = self.ses[ring_events[0]].other_se;
                        ring_events.insert(0, first_other);
                        ring_events.reverse();
                        let r = self.ring_out_new(ring_events);
                        rings_out.push(r);
                        continue;
                    }
                    // register the intersection
                    intersection_les.push((events.len(), ev_point));
                    // choose the left-most option to continue the walk
                    self.leftmost_sort(event, prev_event, &mut available);
                    next_event = self.ses[available[0]].other_se;
                    break;
                }
            }
            let r = self.ring_out_new(events);
            rings_out.push(r);
        }
        rings_out
    }

    fn compare_vector_angles(&self, base: usize, e1: usize, e2: usize) -> i32 {
        let (b, p1, p2) = (self.pxy(base), self.pxy(e1), self.pxy(e2));
        let res = orient2d(b.0, b.1, p1.0, p1.1, p2.0, p2.1);
        if res > 0.0 {
            return -1;
        }
        if res < 0.0 {
            return 1;
        }
        0
    }

    fn ring_geom(&mut self, ring: usize) -> Option<Vec<Pair>> {
        let events = self.rings_out[ring].events.clone();
        // remove superfluous points (ie extra points along a straight line)
        let mut prev_pt = self.ses[events[0]].point;
        let mut points = vec![prev_pt];
        for i in 1..events.len().saturating_sub(1) {
            let pt = self.ses[events[i]].point;
            let next_pt = self.ses[events[i + 1]].point;
            if self.compare_vector_angles(pt, prev_pt, next_pt) == 0 {
                continue;
            }
            points.push(pt);
            prev_pt = pt;
        }

        // ring was all (within rounding error of angle calc) colinear points
        if points.len() == 1 {
            return None;
        }

        // check if the starting point is necessary
        let pt = points[0];
        let next_pt = points[1];
        if self.compare_vector_angles(pt, prev_pt, next_pt) == 0 {
            points.remove(0);
        }
        points.push(points[0]);
        let exterior = self.is_exterior_ring(ring);
        let mut ordered = Vec::new();
        if exterior {
            for &p in points.iter() {
                ordered.push([self.pts[p].x, self.pts[p].y]);
            }
        } else {
            for &p in points.iter().rev() {
                ordered.push([self.pts[p].x, self.pts[p].y]);
            }
        }
        Some(ordered)
    }

    /// One level deeper; past what a JS stack holds it throws like JS does.
    fn enter(&mut self) {
        self.depth += 1;
        if self.depth > 4000 {
            fail("RangeError: Maximum call stack size exceeded");
        }
    }

    fn is_exterior_ring(&mut self, ring: usize) -> bool {
        if let Some(v) = self.rings_out[ring].is_exterior {
            return v;
        }
        self.enter();
        let v = match self.enclosing_ring(ring) {
            Some(e) => !self.is_exterior_ring(e),
            None => true,
        };
        self.depth -= 1;
        self.rings_out[ring].is_exterior = Some(v);
        v
    }

    fn enclosing_ring(&mut self, ring: usize) -> Option<usize> {
        if let Some(v) = self.rings_out[ring].enclosing {
            return v;
        }
        self.enter();
        let v = self.calc_enclosing_ring(ring);
        self.depth -= 1;
        self.rings_out[ring].enclosing = Some(v);
        v
    }

    /// The ring that encloses this one, if any.
    fn calc_enclosing_ring(&mut self, ring: usize) -> Option<usize> {
        // start with the earlier sweep line event so that the prevSeg chain doesn't lead us inside a loop of ours
        let events = self.rings_out[ring].events.clone();
        let mut left_most = events[0];
        for &evt in events.iter().skip(1) {
            if self.compare_events(left_most, evt) > 0 {
                left_most = evt;
            }
        }
        let mut prev_seg = self.prev_in_result(self.ses[left_most].segment);
        let mut prev_prev_seg = match prev_seg {
            Some(p) => self.prev_in_result(p),
            None => None,
        };
        loop {
            // no segment found, thus no ring can enclose us
            let ps = prev_seg?;
            // no segments below prev segment found, thus the ring of the prev segment must loop back around and enclose us
            let Some(pps) = prev_prev_seg else { return self.segs[ps].ring_out };
            // if the two segments are of different rings, the ring of the prev segment must either loop around us or
            // the ring of the prev prev seg, which would make us and the ring of the prev peers
            if self.segs[pps].ring_out != self.segs[ps].ring_out {
                let pps_ring = self.segs[pps].ring_out.unwrap_or_else(|| fail("TypeError: segment has no ring"));
                let ps_ring = self.segs[ps].ring_out;
                if self.enclosing_ring(pps_ring) != ps_ring {
                    return ps_ring;
                } else {
                    let r = ps_ring.unwrap_or_else(|| fail("TypeError: segment has no ring"));
                    return self.enclosing_ring(r);
                }
            }
            // two segments are from the same ring, so this was a peninsula of that ring: keep searching downward
            prev_seg = self.prev_in_result(pps);
            prev_prev_seg = match prev_seg {
                Some(p) => self.prev_in_result(p),
                None => None,
            };
        }
    }

    fn compose_polys(&mut self, rings: &[usize]) -> Vec<PolyOut> {
        let mut polys: Vec<PolyOut> = Vec::new();
        for &ring in rings {
            if self.rings_out[ring].poly.is_some() {
                continue;
            }
            if self.is_exterior_ring(ring) {
                self.rings_out[ring].poly = Some(polys.len());
                polys.push(PolyOut { exterior: ring, interiors: vec![] });
            } else {
                let enclosing = self.enclosing_ring(ring).unwrap_or_else(|| fail("TypeError: no enclosing ring"));
                if self.rings_out[enclosing].poly.is_none() {
                    self.rings_out[enclosing].poly = Some(polys.len());
                    polys.push(PolyOut { exterior: enclosing, interiors: vec![] });
                }
                let p = self.rings_out[enclosing].poly.unwrap();
                polys[p].interiors.push(ring);
                self.rings_out[ring].poly = Some(p);
            }
        }
        polys
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the sweep line

struct Sweep {
    c: Ctx,
    queue: Tree<usize>,
    tree: Tree<usize>,
    segments: Vec<usize>,
}

impl Sweep {
    fn q_insert(&mut self, e: usize) {
        let c = &mut self.c;
        self.queue.insert(e, &mut |a, b| c.compare_events(a, b));
    }
    fn q_remove(&mut self, e: usize) {
        let c = &mut self.c;
        self.queue.remove(e, &mut |a, b| c.compare_events(a, b));
    }
    fn q_pop(&mut self) -> Option<usize> {
        let c = &mut self.c;
        self.queue.pop(&mut |a, b| c.compare_events(a, b))
    }
    fn t_add(&mut self, s: usize) -> usize {
        let c = &self.c;
        self.tree.add(s, &mut |a, b| c.seg_compare(a, b))
    }
    fn t_find(&mut self, s: usize) -> Option<usize> {
        let c = &self.c;
        self.tree.find(s, &mut |a, b| c.seg_compare(a, b))
    }
    fn t_remove(&mut self, s: usize) {
        let c = &self.c;
        self.tree.remove(s, &mut |a, b| c.seg_compare(a, b));
    }
    fn t_prev(&mut self, n: usize) -> Option<usize> {
        let c = &self.c;
        self.tree.prev(n, &mut |a, b| c.seg_compare(a, b))
    }
    fn t_next(&mut self, n: usize) -> Option<usize> {
        let c = &self.c;
        self.tree.next(n, &mut |a, b| c.seg_compare(a, b))
    }

    fn process(&mut self, event: usize) -> Vec<usize> {
        let segment = self.c.ses[event].segment;
        let mut new_events: Vec<usize> = Vec::new();
        let is_left = self.c.ses[event].is_left;

        // if we've already been consumed by another segment, clean up our body parts and get out
        if self.c.ses[event].consumed_by.is_some() {
            if is_left {
                let o = self.c.ses[event].other_se;
                self.q_remove(o);
            } else {
                self.t_remove(segment);
            }
            return new_events;
        }

        let node = if is_left { Some(self.t_add(segment)) } else { self.t_find(segment) };
        let Some(node) = node else {
            let (l, r) = (self.c.exy(self.c.segs[segment].left_se), self.c.exy(self.c.segs[segment].right_se));
            fail(&format!("Unable to find segment #{} [{}, {}] -> [{}, {}] in SweepLine tree.", self.c.segs[segment].id, l.0, l.1, r.0, r.1));
        };
        let mut prev_node = node;
        let mut next_node = node;
        let prev_seg: Option<usize>;
        let next_seg: Option<usize>;

        // skip consumed segments still in tree
        loop {
            match self.t_prev(prev_node) {
                None => {
                    prev_seg = None;
                    break;
                }
                Some(n) => {
                    prev_node = n;
                    let k = self.tree.key(n);
                    if self.c.segs[k].consumed_by.is_none() {
                        prev_seg = Some(k);
                        break;
                    }
                }
            }
        }
        loop {
            match self.t_next(next_node) {
                None => {
                    next_seg = None;
                    break;
                }
                Some(n) => {
                    next_node = n;
                    let k = self.tree.key(n);
                    if self.c.segs[k].consumed_by.is_none() {
                        next_seg = Some(k);
                        break;
                    }
                }
            }
        }

        if is_left {
            // check for intersections against the previous segment in the sweep line
            let mut prev_my_splitter: Option<usize> = None;
            if let Some(ps) = prev_seg {
                if let Some(prev_inter) = self.c.get_intersection(ps, segment) {
                    let xy = self.c.pxy(prev_inter);
                    if !self.c.is_an_endpoint(segment, xy) {
                        prev_my_splitter = Some(prev_inter);
                    }
                    if !self.c.is_an_endpoint(ps, xy) {
                        let ne = self.split_safely(ps, prev_inter);
                        new_events.extend(ne);
                    }
                }
            }

            // check for intersections against the next segment in the sweep line
            let mut next_my_splitter: Option<usize> = None;
            if let Some(ns) = next_seg {
                if let Some(next_inter) = self.c.get_intersection(ns, segment) {
                    let xy = self.c.pxy(next_inter);
                    if !self.c.is_an_endpoint(segment, xy) {
                        next_my_splitter = Some(next_inter);
                    }
                    if !self.c.is_an_endpoint(ns, xy) {
                        let ne = self.split_safely(ns, next_inter);
                        new_events.extend(ne);
                    }
                }
            }

            // for simplicity, even if we find more than one intersection we only split on the 'earliest' one
            if prev_my_splitter.is_some() || next_my_splitter.is_some() {
                let my_splitter = match (prev_my_splitter, next_my_splitter) {
                    (None, n) => n.unwrap(),
                    (p, None) => p.unwrap(),
                    (Some(p), Some(n)) => {
                        let cmp_splitters = compare_points(self.c.pxy(p), self.c.pxy(n));
                        if cmp_splitters <= 0 { p } else { n }
                    }
                };
                // rounding errors can cause changes in ordering, so remove affected segments and right sweep events
                // before splitting
                let rse = self.c.segs[segment].right_se;
                self.q_remove(rse);
                new_events.push(rse);
                let ne = self.c.split(segment, my_splitter);
                new_events.extend(ne);
            }
            if !new_events.is_empty() {
                // we found some intersections, so re-do the current event to make sure sweep line ordering is
                // totally consistent for later use with the segment 'prev' pointers
                self.t_remove(segment);
                new_events.push(event);
            } else {
                // done with left event
                self.segments.push(segment);
                self.c.segs[segment].prev = prev_seg;
            }
        } else {
            // since we're about to be removed from the sweep line, check for intersections between our previous
            // and next segments
            if let (Some(ps), Some(ns)) = (prev_seg, next_seg) {
                if let Some(inter) = self.c.get_intersection(ps, ns) {
                    let xy = self.c.pxy(inter);
                    if !self.c.is_an_endpoint(ps, xy) {
                        let ne = self.split_safely(ps, inter);
                        new_events.extend(ne);
                    }
                    if !self.c.is_an_endpoint(ns, xy) {
                        let ne = self.split_safely(ns, inter);
                        new_events.extend(ne);
                    }
                }
            }
            self.t_remove(segment);
        }
        new_events
    }

    /// Safely split a segment that is currently in the data structures (one other than the one being processed).
    fn split_safely(&mut self, seg: usize, pt: usize) -> Vec<usize> {
        // rounding errors can cause changes in ordering, so remove affected segments and right sweep events first
        self.t_remove(seg);
        let right_se = self.c.segs[seg].right_se;
        self.q_remove(right_se);
        let mut new_events = self.c.split(seg, pt);
        new_events.push(right_se);
        // splitting can trigger consumption
        if self.c.segs[seg].consumed_by.is_none() {
            self.t_add(seg);
        }
        new_events
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the operation

pub fn run(op: Op, geom: &MultiPolygon, more: &[MultiPolygon]) -> Result<MultiPolygon, ClipError> {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_inner(op, geom, more)));
    match result {
        Ok(v) => Ok(v),
        Err(payload) => match payload.downcast::<ClipError>() {
            Ok(e) => Err(*e),
            Err(other) => std::panic::resume_unwind(other),
        },
    }
}

fn run_inner(op: Op, geom: &MultiPolygon, more: &[MultiPolygon]) -> MultiPolygon {
    let mut ctx = Ctx::new(op);

    // convert inputs to multipolys
    let mut multipolys = vec![ctx.build_multi(geom, true)];
    for g in more {
        multipolys.push(ctx.build_multi(g, false));
    }
    ctx.num_multi_polys = multipolys.len();

    // bbox optimisation for difference: drop clipping multipolygons that miss the subject's bbox
    if op == Op::Difference {
        let subject_bbox = multipolys[0].bbox;
        let mut i = 1;
        while i < multipolys.len() {
            if bbox_overlap(&multipolys[i].bbox, &subject_bbox).is_some() {
                i += 1;
            } else {
                multipolys.remove(i);
            }
        }
    }

    // bbox optimisation for intersection: any pair of multipolygons that do not overlap means an empty result
    if op == Op::Intersection {
        for i in 0..multipolys.len() {
            for j in (i + 1)..multipolys.len() {
                if bbox_overlap(&multipolys[i].bbox, &multipolys[j].bbox).is_none() {
                    return vec![];
                }
            }
        }
    }

    let mut sweep = Sweep { c: ctx, queue: Tree::new(0), tree: Tree::new(0), segments: Vec::new() };

    // put segment endpoints in a priority queue
    for mp in &multipolys {
        for &e in &mp.events {
            sweep.q_insert(e);
            if sweep.queue.size() > MAX_QUEUE_SIZE {
                fail("Infinite loop when putting segment endpoints in a priority queue (queue size too big).");
            }
        }
    }

    // pass the sweep line over those endpoints
    let mut prev_queue_size = sweep.queue.size();
    let mut node = sweep.q_pop();
    while let Some(evt) = node {
        if sweep.queue.size() == prev_queue_size {
            fail("Unable to pop() a SweepEvent from the queue.");
        }
        if sweep.queue.size() > MAX_QUEUE_SIZE {
            fail("Infinite loop when passing sweep line over endpoints (queue size too big).");
        }
        if sweep.segments.len() > MAX_SWEEPLINE_SEGMENTS {
            fail("Infinite loop when passing sweep line over endpoints (too many sweep line segments).");
        }
        let new_events = sweep.process(evt);
        for e in new_events {
            if sweep.c.ses[e].consumed_by.is_none() {
                sweep.q_insert(e);
            }
        }
        prev_queue_size = sweep.queue.size();
        node = sweep.q_pop();
    }

    // collect and compile segments we're keeping into a multipolygon
    let segments = std::mem::take(&mut sweep.segments);
    let mut c = sweep.c;
    let rings_out = c.ring_out_factory(&segments);
    let polys = c.compose_polys(&rings_out);
    let mut out: MultiPolygon = Vec::new();
    for p in &polys {
        let Some(ext) = c.ring_geom(p.exterior) else { continue };
        let mut poly = vec![ext];
        for &i in &p.interiors {
            if let Some(g) = c.ring_geom(i) {
                poly.push(g);
            }
        }
        out.push(poly);
    }
    out
}

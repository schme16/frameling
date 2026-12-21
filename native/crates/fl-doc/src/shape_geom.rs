//! The parts of the shape geometry (`src/canvas/geometry.ts`) that Repeat and posing lean on: how far a shape reaches, and
//! a shape moved about by a matrix. Pure functions on the plain document and its shapes, in document pixels.
//!
//! An instance measures against the symbol it shows, so these take the document (the TypeScript reads the store's, and
//! tests point it elsewhere). A shape of a registered kind (text, particles) asks the kinds. Hit testing, handles and the
//! magnetic outlines are left out: they are for the tools.

use serde_json::Value;

use fl_format::types::StrokeShape;
use fl_geom::matrix::{apply, matrix_scale, multiply, Matrix};

use crate::jv::{self, f, list, num, obj, s, with};
use crate::shape_kinds::{ShapeBox, ShapeKinds};
use crate::symbols::{decompose, origin_of, symbol_content, transform_matrix};

const CURVE_STEPS: usize = 14;

/// A point.
pub type Pt = (f64, f64);

fn cubic_at(p0: Pt, p1: Pt, p2: Pt, p3: Pt, t: f64) -> Pt {
    let u = 1.0 - t;
    let a = u * u * u;
    let b = 3.0 * u * u * t;
    let c = 3.0 * u * t * t;
    let d = t * t * t;
    (a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0, a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1)
}

fn pt_of(p: &Value) -> Pt {
    (f(p, "x"), f(p, "y"))
}

fn ctrl(p: &Value, k: &str) -> Option<Pt> {
    p.get(k).filter(|c| jv::truthy(Some(c))).map(pt_of)
}

/// `flattenSubPath`: a subpath as straight segments (curves sampled). The closing segment of a closed path is left implicit.
pub fn flatten_sub_path(sp: &Value) -> Vec<Pt> {
    let pts = list(sp, "points");
    let mut out: Vec<Pt> = Vec::new();
    if pts.is_empty() {
        return out;
    }
    out.push(pt_of(&pts[0]));
    let seg = |out: &mut Vec<Pt>, from: &Value, to: &Value| match (ctrl(to, "c1"), ctrl(to, "c2")) {
        (Some(c1), Some(c2)) => {
            for i in 1..=CURVE_STEPS {
                out.push(cubic_at(pt_of(from), c1, c2, pt_of(to), i as f64 / CURVE_STEPS as f64));
            }
        }
        _ => out.push(pt_of(to)),
    };
    for i in 1..pts.len() {
        seg(&mut out, &pts[i - 1], &pts[i]);
    }
    if jv::has(sp, "closed") && ctrl(&pts[0], "c1").is_some() && ctrl(&pts[0], "c2").is_some() {
        seg(&mut out, &pts[pts.len() - 1], &pts[0]);
        out.pop(); // the last sample is the start point again
    }
    out
}

// ---------------------------------------------------------------- rectangles

/// `rectCentre`.
pub fn rect_centre(r: &ShapeBox) -> Pt {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// `inflateRect`.
pub fn inflate_rect(r: &ShapeBox, by: f64) -> ShapeBox {
    ShapeBox { x: r.x - by, y: r.y - by, w: r.w + by * 2.0, h: r.h + by * 2.0 }
}

/// `unionRects`: None for nothing.
pub fn union_rects(rects: &[ShapeBox]) -> Option<ShapeBox> {
    if rects.is_empty() {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for r in rects {
        x0 = fl_geom::js::min(x0, r.x);
        y0 = fl_geom::js::min(y0, r.y);
        x1 = fl_geom::js::max(x1, r.x + r.w);
        y1 = fl_geom::js::max(y1, r.y + r.h);
    }
    Some(ShapeBox { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

/// The box round some points, or None for none.
pub fn bounds_of_points(pts: &[Pt]) -> Option<ShapeBox> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &(x, y) in pts {
        if x < x0 {
            x0 = x;
        }
        if x > x1 {
            x1 = x;
        }
        if y < y0 {
            y0 = y;
        }
        if y > y1 {
            y1 = y;
        }
    }
    if x0 > x1 { None } else { Some(ShapeBox { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }) }
}

const ZERO: ShapeBox = ShapeBox { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };

/// A box moved by a key's offset (see `offset.rs`).
fn move_rect(r: ShapeBox, o: Option<&Value>) -> ShapeBox {
    match o.filter(|o| jv::truthy(Some(o))) {
        Some(o) => ShapeBox { x: r.x + f(o, "x"), y: r.y + f(o, "y"), ..r },
        None => r,
    }
}

// ---------------------------------------------------------------- symbol instances

/// `symbolBounds`: the box a symbol covers over its whole timeline, in symbol space (None when it's empty).
pub fn symbol_bounds(doc: &Value, kinds: &ShapeKinds, id: &str) -> Option<ShapeBox> {
    symbol_bounds_at(doc, kinds, id, 0)
}

fn symbol_bounds_at(doc: &Value, kinds: &ShapeKinds, id: &str, bounds_depth: u32) -> Option<ShapeBox> {
    let c = symbol_content(doc, id)?;
    if bounds_depth > 8 {
        return None;
    }
    let mut rects: Vec<ShapeBox> = Vec::new();
    for l in c.layers {
        for cel in list(l, "cels") {
            let Some(d) = fl_format::packed::drawing(doc, s(cel, "drawingId").unwrap_or("")).filter(|d| !d.is_null()) else { continue };
            let d = &*d;
            if s(d, "kind") == Some("vector") {
                let boxes: Vec<ShapeBox> = list(d, "shapes")
                    .iter()
                    .filter_map(|sh| if s(sh, "type") == Some("instance") { instance_bounds_in(doc, kinds, sh, bounds_depth + 1) } else { Some(shape_bounds(doc, kinds, sh)) })
                    .collect();
                if let Some(b) = union_rects(&boxes) {
                    rects.push(move_rect(b, cel.get("offset")));
                }
            } else if s(d, "kind") == Some("pixel") && s(l, "kind") == Some("pixel") && f(d, "width") > 0.0 && f(d, "height") > 0.0 {
                let ps = f(l, "pixelSize");
                let r = ShapeBox { x: jv::f_or(d, "x", 0.0) * ps, y: jv::f_or(d, "y", 0.0) * ps, w: f(d, "width") * ps, h: f(d, "height") * ps };
                rects.push(move_rect(r, cel.get("offset")));
            }
        }
    }
    union_rects(&rects)
}

fn instance_bounds_in(doc: &Value, kinds: &ShapeKinds, sh: &Value, depth: u32) -> Option<ShapeBox> {
    let sid = s(sh, "symbolId").unwrap_or("");
    let c = symbol_content(doc, sid);
    let r = symbol_bounds_at(doc, kinds, sid, depth);
    let (c, r) = (c?, r?);
    let m = transform_matrix(&sh["transform"], origin_of(c.def));
    bounds_of_points(&[apply(&m, r.x, r.y), apply(&m, r.x + r.w, r.y), apply(&m, r.x + r.w, r.y + r.h), apply(&m, r.x, r.y + r.h)])
}

/// `instanceBounds`: an instance's box on the stage (a small box at its position when its symbol is empty or missing).
pub fn instance_bounds(doc: &Value, kinds: &ShapeKinds, sh: &Value) -> ShapeBox {
    instance_bounds_in(doc, kinds, sh, 0).unwrap_or_else(|| {
        let t = &sh["transform"];
        ShapeBox { x: f(t, "x") - 4.0, y: f(t, "y") - 4.0, w: 8.0, h: 8.0 }
    })
}

fn transform_instance(doc: &Value, sh: &Value, m: &Matrix) -> Value {
    let origin = symbol_content(doc, s(sh, "symbolId").unwrap_or("")).map_or((0.0, 0.0), |c| origin_of(c.def));
    let next = multiply(m, &transform_matrix(&sh["transform"], origin));
    with(sh, "transform", decompose(&next, origin))
}

// ---------------------------------------------------------------- bounds

/// A stroke as the typed shape the outline code takes, or None when it cannot be read as one.
pub fn typed_stroke(sh: &Value) -> Option<StrokeShape> {
    serde_json::from_value(sh.clone()).ok()
}

fn rings(sh: &Value) -> Vec<Pt> {
    list(sh, "paths").iter().flat_map(flatten_sub_path).collect()
}

thread_local! {
    /// A brush stroke's box by what it was worked out from, for the boxes and handles of a big selection, which are asked for on every
    /// frame of a drag (working an outline out is most of the cost, and a stroke that did not change has the box it had).
    static STROKE_BOXES: std::cell::RefCell<std::collections::HashMap<u128, ShapeBox>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// A fingerprint of a stroke's own content, not its colour, opacity or id.
fn stroke_key(sh: &Value) -> u128 {
    fn mix(a: &mut u64, b: &mut u64, x: u64) {
        *a = (a.rotate_left(5) ^ x).wrapping_mul(0x517c_c1b7_2722_0a95);
        *b = (b.rotate_left(11) ^ x.wrapping_add(0x6a09_e667_f3bc_c908)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    fn walk(v: &Value, a: &mut u64, b: &mut u64, top: bool) {
        match v {
            Value::Null => mix(a, b, 1),
            Value::Bool(x) => mix(a, b, 2 + *x as u64),
            Value::Number(n) => mix(a, b, n.as_f64().map_or(4, f64::to_bits)),
            Value::String(x) => {
                mix(a, b, 5 ^ (x.len() as u64) << 8);
                for c in x.as_bytes().chunks(8) {
                    let mut w = [0u8; 8];
                    w[..c.len()].copy_from_slice(c);
                    mix(a, b, u64::from_le_bytes(w));
                }
            }
            Value::Array(xs) => {
                mix(a, b, 6 | (xs.len() as u64) << 8);
                xs.iter().for_each(|x| walk(x, a, b, false));
            }
            Value::Object(o) => {
                mix(a, b, 7);
                for (k, x) in o {
                    if top && matches!(k.as_str(), "id" | "color" | "opacity") {
                        continue;
                    }
                    walk(&Value::String(k.clone()), a, b, false);
                    walk(x, a, b, false);
                }
            }
        }
    }
    let (mut a, mut b) = (0x243f_6a88_85a3_08d3u64, 0x1319_8a2e_0370_7344u64);
    walk(sh, &mut a, &mut b, true);
    (a as u128) << 64 | (b ^ a.rotate_left(17)) as u128
}

/// `shapeBounds`: the box a shape covers, line width included.
pub fn shape_bounds(doc: &Value, kinds: &ShapeKinds, sh: &Value) -> ShapeBox {
    let ty = s(sh, "type");
    if ty == Some("instance") {
        return instance_bounds(doc, kinds, sh);
    }
    if ty != Some("stroke") && ty != Some("fill") && ty != Some("path") {
        return kinds.kind_of(sh).map_or(ZERO, |k| (k.bounds)(sh));
    }
    if ty == Some("stroke") {
        let key = stroke_key(sh);
        if let Some(b) = STROKE_BOXES.with(|c| c.borrow().get(&key).copied()) {
            return b;
        }
        let b = stroke_box(sh);
        STROKE_BOXES.with(|c| {
            let mut c = c.borrow_mut();
            if c.len() > 100_000 {
                c.clear();
            }
            c.insert(key, b);
        });
        return b;
    }
    let mut b = bounds_of_points(&rings(sh)).unwrap_or(ZERO);
    if ty == Some("path") {
        if let Some(st) = sh.get("stroke").filter(|st| jv::truthy(Some(st))) {
            b = inflate_rect(&b, f(st, "width") / 2.0);
        }
    }
    b
}

/// A stroke that was only slid by `(dx, dy)` has the box it had, slid too: say so, and its box is not worked out again from its outline.
/// (Landing a move of a big selection asks for every box once more, and an outline is most of the cost of a box.)
pub fn note_slid(from: &Value, to: &Value, dx: f64, dy: f64) {
    if s(from, "type") != Some("stroke") || s(to, "type") != Some("stroke") {
        return;
    }
    let (kf, kt) = (stroke_key(from), stroke_key(to));
    STROKE_BOXES.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(b) = c.get(&kf).copied() {
            if c.len() > 100_000 {
                c.clear();
            }
            c.insert(kt, ShapeBox { x: b.x + dx, y: b.y + dy, w: b.w, h: b.h });
        }
    });
}

fn stroke_box(sh: &Value) -> ShapeBox {
    let outline: Vec<Pt> = typed_stroke(sh).map(|t| fl_geom::outline::stroke_outline_whole(&t).iter().map(|p| (p[0], p[1])).collect()).unwrap_or_default();
    let own = if outline.is_empty() { None } else { bounds_of_points(&outline) };
    if let Some(b) = own {
        return b;
    }
    let pts: Vec<Pt> = list(sh, "points").iter().map(pt_of).collect();
    match bounds_of_points(&pts) {
        Some(b) => inflate_rect(&b, f(&sh["brush"], "size") / 2.0),
        None => ZERO,
    }
}

// ---------------------------------------------------------------- the axes a plain shape was turned along

/// The key a stroke, fill or path keeps its own axes under: `{rotation, skew}` in degrees, the same two numbers a transform keeps (the box
/// lies along the turn, then the slant). Absent means upright. It is only a hint for the box round the shape: the box is always worked out
/// from the shape's real points, so a stale hint costs a box at an odd angle, never a wrong box.
pub const AXES: &str = "axes";

thread_local! {
    static REMEMBER_AXES: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Switches the remembering of axes on or off for this thread. Always on in the app; the tests that replay answers recorded before `axes`
/// existed turn it off, so a turned shape stays upright there and the recorded presses still land where they did.
pub fn remember_axes(on: bool) {
    REMEMBER_AXES.with(|c| c.set(on));
}

/// The turn and slant a shape's axes describe, as a matrix with no size or place, or None when it has none (or unreadable ones).
pub fn axes_matrix(sh: &Value) -> Option<Matrix> {
    let a = sh.get(AXES)?;
    let (r, k) = (jv::f_or(a, "rotation", 0.0), jv::f_or(a, "skew", 0.0));
    if !r.is_finite() || !k.is_finite() || k.abs() >= 89.0 {
        return None;
    }
    let m = transform_matrix(&json_t(r, k), (0.0, 0.0));
    ((m[0] * m[3] - m[1] * m[2]).abs() > 1e-9).then_some(m)
}

fn json_t(rotation: f64, skew: f64) -> Value {
    obj(vec![("x", num(0.0)), ("y", num(0.0)), ("scaleX", num(1.0)), ("scaleY", num(1.0)), ("rotation", num(rotation)), ("skew", num(skew))])
}

/// The axes (rotation, skew in degrees) of a turn and slant matrix, with the way round of a pair of square axes tidied: a turn of a quarter
/// or a half is the same box, so square axes keep to within 45 degrees of upright. None when the axes are upright.
pub fn axes_of(m: &Matrix) -> Option<(f64, f64)> {
    let det = m[0] * m[3] - m[1] * m[2];
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let t = decompose(&[m[0], m[1], m[2], m[3], 0.0, 0.0], (0.0, 0.0));
    let (mut r, k) = (f(&t, "rotation"), f(&t, "skew"));
    if k.abs() < 1e-6 {
        r -= (r / 90.0).round() * 90.0;
    }
    let tidy = |v: f64| if v.abs() < 1e-6 { 0.0 } else { v };
    let (r, k) = (tidy(r), tidy(k));
    (r != 0.0 || k != 0.0).then_some((r, k))
}

/// Sets or clears the axes on a shape.
pub fn set_axes(sh: &mut Value, axes: Option<(f64, f64)>) {
    let Some(o) = sh.as_object_mut() else { return };
    match axes {
        Some((r, k)) => {
            o.insert(AXES.into(), obj(vec![("rotation", num(r)), ("skew", num(k))]));
        }
        None => {
            o.remove(AXES);
        }
    }
}

/// A shape with its axes forgotten (its points were edited, so it is no longer the shape that was turned).
pub fn without_axes(sh: &Value) -> Value {
    let mut out = sh.clone();
    set_axes(&mut out, None);
    out
}

/// What the axes become when the shape is taken through `m`: the old axes carried by the matrix's turn and slant and stretch. A shape that was
/// upright and is only slid or scaled the same both ways stays upright.
fn carry_axes(before: &Value, after: &mut Value, m: &Matrix) {
    if !REMEMBER_AXES.with(|c| c.get()) {
        return;
    }
    let old = before.get(AXES).is_some();
    if !old && m[1] == 0.0 && m[2] == 0.0 && m[0].is_finite() && m[0] == m[3] {
        return;
    }
    let l = axes_matrix(before).unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let next = multiply(&[m[0], m[1], m[2], m[3], 0.0, 0.0], &l);
    set_axes(after, axes_of(&next));
}

thread_local! {
    /// A turned stroke's box along its axes, by what it was worked out from (as `STROKE_BOXES` does for the upright one).
    static STROKE_TURNED_BOXES: std::cell::RefCell<std::collections::HashMap<u128, ShapeBox>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// A plain shape's box in the space of its axes (`inv` takes the page to it), with line width and brush size reaching round it.
fn box_along(sh: &Value, inv: &Matrix) -> Option<ShapeBox> {
    let map = |p: &Pt| apply(inv, p.0, p.1);
    match s(sh, "type") {
        Some("stroke") => {
            let key = stroke_key(sh);
            if let Some(b) = STROKE_TURNED_BOXES.with(|c| c.borrow().get(&key).copied()) {
                return Some(b);
            }
            let outline: Vec<Pt> = typed_stroke(sh).map(|t| fl_geom::outline::stroke_outline_whole(&t).iter().map(|p| (p[0], p[1])).collect()).unwrap_or_default();
            let b = if outline.is_empty() {
                let pts: Vec<Pt> = list(sh, "points").iter().map(pt_of).collect();
                inflate_rect(&bounds_of_points(&pts.iter().map(map).collect::<Vec<_>>())?, f(&sh["brush"], "size") / 2.0)
            } else {
                bounds_of_points(&outline.iter().map(map).collect::<Vec<_>>())?
            };
            STROKE_TURNED_BOXES.with(|c| {
                let mut c = c.borrow_mut();
                if c.len() > 100_000 {
                    c.clear();
                }
                c.insert(key, b);
            });
            Some(b)
        }
        Some("fill" | "path") => {
            let mut b = bounds_of_points(&rings(sh).iter().map(map).collect::<Vec<_>>())?;
            if s(sh, "type") == Some("path") {
                if let Some(st) = sh.get("stroke").filter(|st| jv::truthy(Some(st))) {
                    b = inflate_rect(&b, f(st, "width") / 2.0);
                }
            }
            Some(b)
        }
        _ => None,
    }
}

// ---------------------------------------------------------------- a box at the shape's own angle

/// A shape's own box and the matrix that puts it on the page, for the shapes that sit by a transform of their own (text, particles, symbol
/// instances) and for strokes, fills and paths that remember the axes they were turned along (`AXES`). The box round one of these can lie
/// at its angle. None for a plain upright one, and for an empty or unreadable one.
pub fn own_box(doc: &Value, kinds: &ShapeKinds, sh: &Value) -> Option<(ShapeBox, Matrix)> {
    if matches!(s(sh, "type"), Some("stroke" | "fill" | "path")) {
        let m = axes_matrix(sh)?;
        let b = box_along(sh, &crate::symbols::invert(&m))?;
        return [b.x, b.y, b.w, b.h].iter().all(|v| v.is_finite()).then_some((b, m));
    }
    let (b, m) = if s(sh, "type") == Some("instance") {
        let sid = s(sh, "symbolId").unwrap_or("");
        let c = symbol_content(doc, sid)?;
        let r = symbol_bounds_at(doc, kinds, sid, 0)?;
        (r, transform_matrix(&sh["transform"], origin_of(c.def)))
    } else {
        (kinds.kind_of(sh)?.own_box.as_ref()?)(sh)?
    };
    let ok = m.iter().chain([b.x, b.y, b.w, b.h].iter()).all(|v| v.is_finite()) && (m[0] * m[3] - m[1] * m[2]).abs() > 1e-12;
    ok.then_some((b, m))
}

/// The four corners (clockwise from the top left) of the thin box drawn round one shape: lying along its own turn when it has one,
/// otherwise the upright box.
pub fn shape_quad(doc: &Value, kinds: &ShapeKinds, sh: &Value) -> [Pt; 4] {
    match own_box(doc, kinds, sh) {
        Some((b, m)) => [apply(&m, b.x, b.y), apply(&m, b.x + b.w, b.y), apply(&m, b.x + b.w, b.y + b.h), apply(&m, b.x, b.y + b.h)],
        None => {
            let b = shape_bounds(doc, kinds, sh);
            [(b.x, b.y), (b.x + b.w, b.y), (b.x + b.w, b.y + b.h), (b.x, b.y + b.h)]
        }
    }
}

/// A unit-length column, or the zero one when there is no length.
fn unit(x: f64, y: f64) -> (f64, f64) {
    let l = x.hypot(y);
    if l < 1e-12 { (0.0, 0.0) } else { (x / l, y / l) }
}

/// The box a selection of shapes is drawn with when they are all turned the same way: `(box, base)` such that the box on the page is `base`
/// carrying `box`. One shape gives its own box and matrix exactly. Several give the box round all of them in the first one's turned and
/// slanted space, but only when every one is turned and slanted alike (their sizes and places may differ). None when they are not (then the
/// upright box is the right one), and None when they sit upright anyway, so the common case is left as it was.
pub fn common_turn(items: &[(ShapeBox, Matrix)]) -> Option<(ShapeBox, Matrix)> {
    let (b0, m0) = *items.first()?;
    let dir = |m: &Matrix| {
        let (a, b) = unit(m[0], m[1]);
        let (c, d) = unit(m[2], m[3]);
        [a, b, c, d]
    };
    let d0 = dir(&m0);
    // Upright (just stretched or flipped): the plain box is already tight.
    if d0[1].abs() < 1e-9 && d0[2].abs() < 1e-9 {
        return None;
    }
    if items.len() == 1 {
        return Some((b0, m0));
    }
    if !items.iter().all(|(_, m)| dir(m).iter().zip(d0.iter()).all(|(x, y)| (x - y).abs() < 1e-6)) {
        return None;
    }
    // The turn and slant of the first, without its size, at its place.
    let base: Matrix = [d0[0], d0[1], d0[2], d0[3], m0[4], m0[5]];
    let inv = crate::symbols::invert(&base);
    let pts: Vec<Pt> = items
        .iter()
        .flat_map(|(b, m)| {
            let to = multiply(&inv, m);
            [apply(&to, b.x, b.y), apply(&to, b.x + b.w, b.y), apply(&to, b.x + b.w, b.y + b.h), apply(&to, b.x, b.y + b.h)]
        })
        .collect();
    Some((bounds_of_points(&pts)?, base))
}

/// The box a selection is drawn with when its shapes all have a turned box of their own, as `common_turn`: None when any shape is a plain
/// stroke, fill or path, or the selection is empty.
pub fn turned_selection_box<'a>(doc: &Value, kinds: &ShapeKinds, shapes: impl IntoIterator<Item = &'a Value>) -> Option<(ShapeBox, Matrix)> {
    let mut items = Vec::new();
    for sh in shapes {
        items.push(own_box(doc, kinds, sh)?);
    }
    common_turn(&items)
}

/// `shapesBounds`.
pub fn shapes_bounds(doc: &Value, kinds: &ShapeKinds, shapes: &[Value]) -> Option<ShapeBox> {
    let boxes: Vec<ShapeBox> = shapes.iter().map(|sh| shape_bounds(doc, kinds, sh)).collect();
    union_rects(&boxes)
}

// ---------------------------------------------------------------- transforming

fn map_point(m: &Matrix, p: &Value) -> Value {
    let q = apply(m, f(p, "x"), f(p, "y"));
    let mut out = obj(vec![("x", num(q.0)), ("y", num(q.1))]);
    for k in ["c1", "c2"] {
        if let Some(c) = ctrl(p, k) {
            let r = apply(m, c.0, c.1);
            out = with(&out, k, jv::xy(r.0, r.1));
        }
    }
    out
}

fn map_paths(m: &Matrix, paths: &[Value]) -> Value {
    Value::Array(
        paths
            .iter()
            .map(|sp| {
                let mut o = serde_json::Map::new();
                if let Some(c) = sp.get("closed") {
                    o.insert("closed".into(), c.clone());
                }
                o.insert("points".into(), Value::Array(list(sp, "points").iter().map(|p| map_point(m, p)).collect()));
                Value::Object(o)
            })
            .collect(),
    )
}

/// `mapGradient`: the gradient with both ends moved by the matrix.
pub fn map_gradient(g: &Value, m: &Matrix) -> Value {
    let p = |k: &str| {
        let r = apply(m, f(&g[k], "x"), f(&g[k], "y"));
        jv::xy(r.0, r.1)
    };
    obj(vec![("kind", g.get("kind").cloned().unwrap_or(Value::Null)), ("stops", Value::Array(list(g, "stops").to_vec())), ("from", p("from")), ("to", p("to"))])
}

/// `transformShape`: a new shape moved about by the matrix (same id). Widths and brush sizes scale with it. The axes a plain shape remembers
/// are left as they were (see `transform_shape_turning` for the one that carries them): posing and repeats take their copies through here.
pub fn transform_shape(doc: &Value, kinds: &ShapeKinds, sh: &Value, m: &Matrix) -> Value {
    transform_shape_points(doc, kinds, sh, m)
}

/// `transform_shape` for a shape the person is turning, slanting, stretching or flipping: a stroke, fill or path also carries its own axes
/// (see `carry_axes`) so the box round it stays along the way it was turned.
pub fn transform_shape_turning(doc: &Value, kinds: &ShapeKinds, sh: &Value, m: &Matrix) -> Value {
    let mut out = transform_shape_points(doc, kinds, sh, m);
    if matches!(s(sh, "type"), Some("stroke" | "fill" | "path")) {
        carry_axes(sh, &mut out, m);
    }
    out
}

fn transform_shape_points(doc: &Value, kinds: &ShapeKinds, sh: &Value, m: &Matrix) -> Value {
    let ty = s(sh, "type");
    if ty == Some("instance") {
        return transform_instance(doc, sh, m);
    }
    if ty != Some("stroke") && ty != Some("fill") && ty != Some("path") {
        return match kinds.kind_of(sh) {
            Some(k) => (k.transform)(sh, m),
            None => sh.clone(),
        };
    }
    let k = matrix_scale(m);
    if ty == Some("stroke") {
        let points: Vec<Value> = list(sh, "points")
            .iter()
            .map(|p| {
                let q = apply(m, f(p, "x"), f(p, "y"));
                let mut o = obj(vec![("x", num(q.0)), ("y", num(q.1))]);
                if let Some(pp) = p.get("p") {
                    o = with(&o, "p", pp.clone());
                }
                o
            })
            .collect();
        // One copy of the shape, its points and brush put in place.
        let b = &sh["brush"];
        let mut out = sh.clone();
        if let Some(o) = out.as_object_mut() {
            let mut brush = b.clone();
            if let Some(bo) = brush.as_object_mut() {
                bo.insert("size".into(), num(f(b, "size") * k));
                bo.insert("taperStart".into(), num(f(b, "taperStart") * k));
                bo.insert("taperEnd".into(), num(f(b, "taperEnd") * k));
            }
            o.insert("points".into(), Value::Array(points));
            o.insert("brush".into(), brush);
        }
        return out;
    }
    let mg = |g: Option<&Value>| g.filter(|g| jv::truthy(Some(g))).map(|g| map_gradient(g, m));
    if ty == Some("fill") {
        let mut out = with(sh, "paths", map_paths(m, list(sh, "paths")));
        if let Some(g) = mg(sh.get("gradient")) {
            out = with(&out, "gradient", g);
        }
        return out;
    }
    let mut out = with(sh, "paths", map_paths(m, list(sh, "paths")));
    let stroke = match sh.get("stroke").filter(|st| jv::truthy(Some(st))) {
        Some(st) => with(st, "width", num(f(st, "width") * k)),
        None => Value::Null,
    };
    out = with(&out, "stroke", stroke);
    if let Some(g) = mg(sh.get("fillGradient")) {
        out = with(&out, "fillGradient", g);
    }
    if let Some(g) = mg(sh.get("strokeGradient")) {
        out = with(&out, "strokeGradient", g);
    }
    out
}

/// `transformShapes`.
pub fn transform_shapes(doc: &Value, kinds: &ShapeKinds, shapes: &[Value], m: &Matrix) -> Vec<Value> {
    shapes.iter().map(|sh| transform_shape(doc, kinds, sh, m)).collect()
}

/// `carryRepeat`: the shape with its repeat carried by `m` as well, for when the whole thing moves (a paste, a duplicate,
/// the page resized).
pub fn carry_repeat(sh: &Value, m: &Matrix) -> Value {
    let Some(r) = sh.get("repeat").filter(|r| jv::truthy(Some(r))) else { return sh.clone() };
    let typed: Option<fl_format::types::Repeat> = serde_json::from_value(r.clone()).ok();
    match typed {
        Some(t) => with(sh, "repeat", serde_json::to_value(fl_geom::repeat::transform_repeat(&t, m)).unwrap_or(Value::Null)),
        None => sh.clone(),
    }
}

//! A tile's collision shapes as plain functions: boxes and polygons in art pixels from the tile's top-left corner, the checks the
//! editor needs (is this a real shape, is a point inside) and where the shapes land in a map slot (`src/tiles/shapes.ts`,
//! `src/core/tileFormat.ts`, `src/tiles/collisionView.ts`).

use super::cells::{flag_matrix, js_round};
use crate::jv::{list, num, s};
use serde_json::{json, Map, Value};

pub type Pt = (f64, f64);

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Box { x: f64, y: f64, w: f64, h: f64 },
    Polygon(Vec<Pt>),
}

fn n(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

impl Shape {
    pub fn from_value(v: &Value) -> Option<Shape> {
        match s(v, "kind")? {
            "box" => Some(Shape::Box { x: n(v, "x"), y: n(v, "y"), w: n(v, "w"), h: n(v, "h") }),
            "polygon" => Some(Shape::Polygon(list(v, "points").iter().map(|p| (n(p, "x"), n(p, "y"))).collect())),
            _ => None,
        }
    }

    pub fn to_value(&self) -> Value {
        match self {
            Shape::Box { x, y, w, h } => json!({"kind": "box", "x": num(*x), "y": num(*y), "w": num(*w), "h": num(*h)}),
            Shape::Polygon(p) => json!({"kind": "polygon", "points": p.iter().map(|(x, y)| json!({"x": num(*x), "y": num(*y)})).collect::<Vec<_>>()}),
        }
    }
}

/// The shapes of a tile's collision value.
pub fn shapes_of(collision: Option<&Value>) -> Vec<Shape> {
    collision.map(|c| list(c, "shapes").iter().filter_map(Shape::from_value).collect()).unwrap_or_default()
}

fn clamp(n: f64, lo: f64, hi: f64) -> f64 {
    lo.max(hi.min(n))
}

/// A box covering all of a tile.
pub fn whole_tile_box(w: f64, h: f64) -> Shape {
    Shape::Box { x: 0.0, y: 0.0, w, h }
}

/// A box from two corners, in whatever order they came, at least one pixel each way and kept inside the tile.
pub fn box_from_corners(ax: f64, ay: f64, bx: f64, by: f64, tw: f64, th: f64) -> Shape {
    let x0 = clamp(js_round(ax.min(bx)), 0.0, tw - 1.0);
    let y0 = clamp(js_round(ay.min(by)), 0.0, th - 1.0);
    let x1 = clamp(js_round(ax.max(bx)), x0 + 1.0, tw);
    let y1 = clamp(js_round(ay.max(by)), y0 + 1.0, th);
    Shape::Box { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

/// The corners of a shape, clockwise from the top left.
pub fn shape_points(s: &Shape) -> Vec<Pt> {
    match s {
        Shape::Polygon(p) => p.clone(),
        Shape::Box { x, y, w, h } => vec![(*x, *y), (x + w, *y), (x + w, y + h), (*x, y + h)],
    }
}

/// Twice the signed area of a polygon (positive when the points go clockwise on screen).
pub fn area2(p: &[Pt]) -> f64 {
    let mut a = 0.0;
    for i in 0..p.len() {
        let q = p[(i + 1) % p.len()];
        a += p[i].0 * q.1 - q.0 * p[i].1;
    }
    a
}

/// A shape is real when a box has some size, or a polygon has three corners or more and encloses some area.
pub fn valid_shape(s: &Shape) -> bool {
    match s {
        Shape::Box { w, h, .. } => *w > 0.0 && *h > 0.0,
        Shape::Polygon(p) => p.len() >= 3 && area2(p).abs() > 0.0,
    }
}

/// The tile's collision with only the real shapes, or None when none are left.
pub fn clean_collision(shapes: &[Shape], one_way: bool) -> Option<Value> {
    let kept: Vec<Value> = shapes.iter().filter(|s| valid_shape(s)).map(Shape::to_value).collect();
    if kept.is_empty() {
        return None;
    }
    let mut m = Map::new();
    m.insert("shapes".into(), Value::Array(kept));
    if one_way {
        m.insert("oneWay".into(), Value::Bool(true));
    }
    Some(Value::Object(m))
}

/// Is the point inside the shape?
pub fn shape_has(s: &Shape, x: f64, y: f64) -> bool {
    match s {
        Shape::Box { x: bx, y: by, w, h } => x >= *bx && x <= bx + w && y >= *by && y <= by + h,
        Shape::Polygon(p) => {
            let mut inside = false;
            let mut j = p.len().wrapping_sub(1);
            for i in 0..p.len() {
                if (p[i].1 > y) != (p[j].1 > y) && x < ((p[j].0 - p[i].0) * (y - p[i].1)) / (p[j].1 - p[i].1) + p[i].0 {
                    inside = !inside;
                }
                j = i;
            }
            inside
        }
    }
}

/// Does a box cover the whole tile?
pub fn is_whole_tile(s: &Shape, tw: f64, th: f64) -> bool {
    matches!(s, Shape::Box { x, y, w, h } if *x == 0.0 && *y == 0.0 && *w == tw && *h == th)
}

/// The shapes pulled back inside a tile of this size; a shape squashed flat is dropped. Whole-tile boxes follow the size.
pub fn fit_shapes(shapes: &[Shape], from: (f64, f64), to: (f64, f64)) -> Vec<Shape> {
    let mut out = Vec::new();
    for s in shapes {
        let n = if is_whole_tile(s, from.0, from.1) {
            whole_tile_box(to.0, to.1)
        } else {
            match s {
                Shape::Box { x, y, w, h } => box_from_corners(*x, *y, x + w, y + h, to.0, to.1),
                Shape::Polygon(p) => Shape::Polygon(p.iter().map(|q| (clamp(q.0, 0.0, to.0), clamp(q.1, 0.0, to.1))).collect()),
            }
        };
        if valid_shape(&n) {
            out.push(n);
        }
    }
    out
}

/// A shape moved by (dx, dy), kept inside the tile.
pub fn move_shape(s: &Shape, dx: f64, dy: f64, tw: f64, th: f64) -> Shape {
    let pts = shape_points(s);
    let lo = (pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min), pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min));
    let hi = (pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max), pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max));
    let ox = clamp(dx, -lo.0, tw - hi.0);
    let oy = clamp(dy, -lo.1, th - hi.1);
    match s {
        Shape::Box { x, y, w, h } => Shape::Box { x: x + ox, y: y + oy, w: *w, h: *h },
        Shape::Polygon(p) => Shape::Polygon(p.iter().map(|q| (q.0 + ox, q.1 + oy)).collect()),
    }
}

/// A shape's corners as they land in a slot of a map: turned or mirrored as the cell says, scaled, moved to the slot.
#[allow(clippy::too_many_arguments)]
pub fn slot_points(shapes: &[Shape], flags: u32, tw: f64, th: f64, ox: f64, oy: f64, k: f64) -> Vec<Vec<Pt>> {
    let [a, b, cc, d] = flag_matrix(flags).map(f64::from);
    shapes
        .iter()
        .map(|s| {
            shape_points(s)
                .into_iter()
                .map(|p| {
                    let (u, v) = (p.0 - tw / 2.0, p.1 - th / 2.0);
                    (ox + (a * u + cc * v + tw / 2.0) * k, oy + (b * u + d * v + th / 2.0) * k)
                })
                .collect()
        })
        .collect()
}

/// The shapes mirrored inside a tile `tw` x `th`, across (left to right) or up and down. A polygon's points are reversed too, so it
/// keeps going round the same way.
pub fn flip_shapes(shapes: &[Shape], tw: f64, th: f64, across: bool) -> Vec<Shape> {
    let m = |(x, y): Pt| if across { (tw - x, y) } else { (x, th - y) };
    shapes
        .iter()
        .map(|s| match s {
            Shape::Box { x, y, w, h } => if across { Shape::Box { x: tw - x - w, y: *y, w: *w, h: *h } } else { Shape::Box { x: *x, y: th - y - h, w: *w, h: *h } },
            Shape::Polygon(p) => Shape::Polygon(p.iter().rev().map(|&q| m(q)).collect()),
        })
        .collect()
}

//! Shared by the merge, boolean, regions, line style, width edit and stroke to path golden tests.
#![allow(dead_code)]

use fl_format::types::{Shape, StrokeShape, SubPath};
use fl_geom::merge::{item, BBox, Geom, Item, Part};
use fl_geom::shape_util::Outline;
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::HashMap;

pub const TOL: f64 = 1e-9;

pub fn shape(j: &Value) -> Shape {
    serde_json::from_value(j.clone()).unwrap_or_else(|e| panic!("shape {j}: {e}"))
}
pub fn shapes(j: &Value) -> Vec<Shape> {
    j.as_array().unwrap().iter().map(shape).collect()
}
pub fn items(j: &Value) -> Vec<Item> {
    shapes(j).into_iter().map(item).collect()
}
pub fn paths(j: &Value) -> Vec<SubPath> {
    j.as_array().unwrap().iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect()
}
pub fn geom(j: &Value) -> Geom {
    serde_json::from_value(j.clone()).unwrap()
}
pub fn jgeom(g: &Geom) -> Value {
    serde_json::to_value(g).unwrap()
}
pub fn jshapes(l: &[Item]) -> Value {
    Value::Array(l.iter().map(|i| serde_json::to_value(&i.shape).unwrap()).collect())
}
pub fn jbox(b: Option<BBox>) -> Value {
    b.map_or(Value::Null, |b| json!({ "x0": b.x0, "y0": b.y0, "x1": b.x1, "y1": b.y1 }))
}
pub fn jpart(p: &Part) -> Value {
    let mut v = json!({ "color": p.color, "opacity": p.opacity, "geom": jgeom(&p.geom) });
    if let Some(g) = &p.gradient {
        v["gradient"] = serde_json::to_value(g).unwrap();
    }
    v
}
pub fn strs(j: &Value) -> Vec<String> {
    j.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
}

/// The outlines the case recorded, by shape id.
pub struct Outlines(HashMap<String, Outline>);

impl Outlines {
    pub fn of(j: &Value) -> Outlines {
        let mut m = HashMap::new();
        if let Some(o) = j.as_object() {
            for (k, v) in o {
                m.insert(k.clone(), v.as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()]).collect());
            }
        }
        Outlines(m)
    }
    pub fn get(&self, s: &StrokeShape) -> Outline {
        let want = self.0.get(&s.id).cloned().unwrap_or_else(|| panic!("no recorded outline for stroke {}", s.id));
        crate::common::check_real_outline(s, &want);
        want
    }
}

/// An id counter that can be restarted, the way the writers restart theirs.
pub struct Ids(pub Cell<u64>);
impl Ids {
    pub fn new() -> Ids {
        Ids(Cell::new(0))
    }
    pub fn reset(&self) {
        self.0.set(0);
    }
    pub fn next(&self, prefix: &str) -> String {
        self.0.set(self.0.get() + 1);
        format!("{prefix}{}", self.0.get())
    }
}

//! Mirror drawing on a vector layer (`src/tools/mirror.ts`): whatever you draw is copied across the mirror line, left and right, top and
//! bottom or both, as extra shapes added in the same undo step. The brush, the pencil, the shapes and the eraser copy; the lines sit in
//! the middle of the page unless they are moved. Pure geometry first, then what the tools call.

use fl_doc::doc::uid;
use fl_doc::jv::{list, s};
use fl_doc::shape_geom::transform_shape_turning as transform_shape;
use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::store::Store;
use fl_geom::repeat::axis_reflections;
use serde_json::Value;

/// How the page is mirrored: off, left and right, top and bottom, or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Off,
    /// Left and right: a line down the page.
    Across,
    /// Top and bottom: a line across the page.
    Down,
    Both,
}

impl Mode {
    /// The word today's settings use (`symmetry`).
    #[cfg(test)]
    pub fn key(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Across => "h",
            Mode::Down => "v",
            Mode::Both => "both",
        }
    }
    #[cfg(test)]
    pub fn of(key: &str) -> Mode {
        match key {
            "h" => Mode::Across,
            "v" => Mode::Down,
            "both" => Mode::Both,
            _ => Mode::Off,
        }
    }
    /// Off, then each way in turn (`cycleMirror`).
    pub fn next(self) -> Mode {
        match self {
            Mode::Off => Mode::Across,
            Mode::Across => Mode::Down,
            Mode::Down => Mode::Both,
            Mode::Both => Mode::Off,
        }
    }
    /// What it says when it is chosen.
    pub fn words(self) -> &'static str {
        match self {
            Mode::Off => "Mirror drawing off",
            Mode::Across => "Mirror drawing: left and right",
            Mode::Down => "Mirror drawing: top and bottom",
            Mode::Both => "Mirror drawing: both ways",
        }
    }
    fn h(self) -> bool {
        matches!(self, Mode::Across | Mode::Both)
    }
    fn v(self) -> bool {
        matches!(self, Mode::Down | Mode::Both)
    }
}

/// The person's choice: the way, and where the lines stand in page pixels (None is the middle).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct MirrorSettings {
    pub mode: Mode,
    pub axis_x: Option<f64>,
    pub axis_y: Option<f64>,
}

/// The mirror in force: a way and the two lines placed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VectorMirror {
    pub mode: Mode,
    pub ax: f64,
    pub ay: f64,
}

impl MirrorSettings {
    /// The mirror for a page of this size: a line with no place of its own sits in the middle (`vectorMirror`).
    pub fn on_page(&self, width: f64, height: f64) -> VectorMirror {
        VectorMirror { mode: self.mode, ax: self.axis_x.unwrap_or(width / 2.0), ay: self.axis_y.unwrap_or(height / 2.0) }
    }

    /// The mirror in force right now: on, and the layer in hand a vector layer. Otherwise None (`activeVectorMirror`).
    pub fn active(&self, store: &Store) -> Option<VectorMirror> {
        if self.mode == Mode::Off {
            return None;
        }
        let doc = store.doc();
        let layers = list(doc, "layers");
        let layer = fl_doc::doc::find_layer(doc, store.ui().active_layer_id.as_deref()).or_else(|| layers.last())?;
        (s(layer, "kind") == Some("vector")).then(|| {
            let n = |k: &str| doc.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            self.on_page(n("width"), n("height"))
        })
    }
}

impl VectorMirror {
    /// The point and where it lands across the mirror, the point itself first (`mirrorSpots`).
    pub fn spots(&self, x: f64, y: f64) -> Vec<(f64, f64)> {
        let mut out = vec![(x, y)];
        let (h, v) = (self.mode.h(), self.mode.v());
        if h {
            out.push((2.0 * self.ax - x, y));
        }
        if v {
            out.push((x, 2.0 * self.ay - y));
        }
        if h && v {
            out.push((2.0 * self.ax - x, 2.0 * self.ay - y));
        }
        out
    }

    /// The matrices the reflections are made with, in the order `reflect` lays them.
    pub fn matrices(&self) -> Vec<fl_geom::matrix::Matrix> {
        axis_reflections(self.mode.h(), self.mode.v(), self.ax, self.ay)
    }

    /// The shapes' reflections, each a shape of its own: a new id, and not grouped with the original (`mirrorShapes`). With `keep_id`
    /// they keep the id they had (the picture of a shape still being drawn).
    pub fn reflect(&self, doc: &Value, kinds: &ShapeKinds, shapes: &[Value], keep_id: bool) -> Vec<Value> {
        let mut out = Vec::new();
        for m in axis_reflections(self.mode.h(), self.mode.v(), self.ax, self.ay) {
            for sh in shapes {
                let mut c = transform_shape(doc, kinds, sh, &m);
                if let Some(o) = c.as_object_mut() {
                    if !keep_id {
                        o.insert("id".into(), Value::String(uid("sh")));
                    }
                    o.remove("origin");
                    o.remove("group");
                    o.remove("repeat");
                }
                out.push(c);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spots_are_the_point_then_its_reflections() {
        let m = MirrorSettings { mode: Mode::Both, axis_x: Some(100.0), axis_y: None }.on_page(400.0, 300.0);
        assert_eq!(m.spots(10.0, 20.0), vec![(10.0, 20.0), (190.0, 20.0), (10.0, 280.0), (190.0, 280.0)]);
        assert_eq!(MirrorSettings::default().on_page(400.0, 300.0).spots(1.0, 2.0), vec![(1.0, 2.0)]);
    }

    #[test]
    fn the_ways_go_round_in_order() {
        let mut m = Mode::Off;
        let mut seen = Vec::new();
        for _ in 0..4 {
            m = m.next();
            seen.push(m.key());
        }
        assert_eq!(seen, ["h", "v", "both", "off"]);
    }
}

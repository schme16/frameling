//! A freehand vector stroke in progress (`src/tools/vectorStroke.ts`): collects the points the pen sent, shows the line they make
//! (the shape it would be committed as), and commits one stroke as a single undo step. The brush and the pencil both use it.
//!
//! Left out for now: Hold to tidy, pulling the ends onto other lines, the grid and the page, and the paper tooth and matte effects
//! of dry and gouache tips (they need the dry media, a later wave).

use fl_doc::doc::uid;
use fl_doc::jv::{num, obj};
use fl_format::types::BrushSettings;
use fl_pen::dynamics::VectorDynamics;
use fl_pen::stream::ToolPointer;
use serde_json::{json, Value};

/// Points closer than this on screen add nothing the eye can see, and would only bloat the file.
pub const MIN_STEP_SCREEN: f64 = 0.35;

/// One point of a line: where, and the 0 to 1 pressure value that sets its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub p: f64,
}

pub struct VectorStroke {
    pub points: Vec<Point>,
    /// The share of full strength at each point, when opacity follows pressure.
    strengths: Vec<f64>,
    /// A pen drew this, so its widths are the pen's own and never worked out from the speed.
    from_pen: bool,
    brush: BrushSettings,
    color: String,
    dynamics: VectorDynamics,
}

/// A number the way the document keeps it: whole numbers as integers (what JSON written by JavaScript has).
pub fn norm(v: Value) -> Value {
    match v {
        Value::Number(n) => match n.as_f64() {
            Some(x) if n.is_f64() => num(x),
            _ => Value::Number(n),
        },
        Value::Array(a) => Value::Array(a.into_iter().map(norm).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, norm(v))).collect()),
        other => other,
    }
}

impl VectorStroke {
    /// `brush` is the brush with the dynamics' thinning already in it (what `vectorDynamics` hands back as `.brush`).
    pub fn new(brush: BrushSettings, color: &str, dynamics: VectorDynamics) -> VectorStroke {
        VectorStroke { points: Vec::new(), strengths: Vec::new(), from_pen: false, brush, color: color.to_string(), dynamics }
    }

    fn point(&mut self, e: &ToolPointer) -> Point {
        if e.pointer_type == fl_pen::buttons::PointerType::Pen {
            self.from_pen = true;
        }
        Point { x: e.x, y: e.y, p: self.dynamics.width(&e.reading()) }
    }

    /// The whole line's opacity: the average of the strength along it, or 1 when opacity doesn't follow pressure.
    fn opacity(&self) -> f64 {
        if self.strengths.is_empty() {
            return 1.0;
        }
        // The same left-to-right sum a JavaScript `reduce` does.
        self.strengths.iter().fold(0.0, |a, b| a + b) / self.strengths.len() as f64
    }

    pub fn add(&mut self, e: &ToolPointer, zoom: f64) {
        if let Some(last) = self.points.last() {
            if (e.x - last.x).hypot(e.y - last.y) * zoom < MIN_STEP_SCREEN {
                return;
            }
        }
        let p = self.point(e);
        self.points.push(p);
        if let Some(op) = self.dynamics.opacity(&e.reading()) {
            self.strengths.push(op);
        }
    }

    /// Shift+click: the stroke starts at the end of the last one, so a click lays a straight line from there.
    pub fn start_from_last(&mut self, e: &ToolPointer, from: Option<(f64, f64)>, zoom: f64) {
        if e.shift {
            if let Some((x, y)) = from {
                self.add(&ToolPointer { x, y, ..e.clone() }, zoom);
            }
        }
        self.add(e, zoom);
    }

    /// The line as it ends now: the pen lifting at `e` counts as a last point of its own.
    pub fn finish(&mut self, e: &ToolPointer, zoom: f64) {
        self.add(e, zoom);
        // The very last point always counts, so the stroke ends where the pen lifted.
        if let Some(last) = self.points.last() {
            if last.x != e.x || last.y != e.y {
                let p = self.point(e);
                self.points.push(p);
            }
        }
    }

    pub fn end(&self) -> Option<(f64, f64)> {
        self.points.last().map(|p| (p.x, p.y))
    }

    /// The stroke as it would be committed now (`buildStroke`), with `id` for it. None before the first point.
    pub fn shape(&self, id: String) -> Option<Value> {
        if self.points.is_empty() {
            return None;
        }
        let mut pts = self.points.clone();
        // A lone click becomes a dot: two identical points make the outline draw a round dab.
        if pts.len() == 1 {
            pts.push(pts[0]);
        }
        let points: Vec<Value> = pts.iter().map(|p| json!({"x": num(p.x), "y": num(p.y), "p": num(p.p)})).collect();
        let mut brush = norm(serde_json::to_value(&self.brush).expect("a brush is JSON"));
        // A stamp line gets a seed of its own, so its jitter is the same every time it is drawn.
        if let Some(tip) = self.brush.tip.as_ref() {
            if fl_geom::tip::uses_seed(&tip.kind) && tip.seed.is_none() {
                brush = norm(serde_json::to_value(fl_geom::tip::brush_for_line(&self.brush, 1.0 + (rand_seed() % (1 << 30)) as f64)).expect("a brush is JSON"));
            }
        }
        let mut o = vec![("id", Value::String(id)), ("type", "stroke".into()), ("points", Value::Array(points)), ("brush", brush)];
        if self.from_pen {
            o.push(("realPressure", json!(true)));
        }
        o.push(("color", Value::String(self.color.clone())));
        o.push(("opacity", num(self.opacity())));
        Some(obj(o))
    }

    /// The finished stroke, with its id (made now: the preview never takes one).
    pub fn commit_shape(&self) -> Option<Value> {
        self.shape_with_new_id()
    }

    fn shape_with_new_id(&self) -> Option<Value> {
        if self.points.is_empty() {
            return None;
        }
        self.shape(uid("sh"))
    }
}

/// Something that only has to look random (a stamp line's seed).
fn rand_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos() as u64 ^ (d.as_secs() << 7)).unwrap_or(1)
}

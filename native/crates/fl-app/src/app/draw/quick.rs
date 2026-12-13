//! Hold to tidy (`src/tools/quickshape.ts`): keep the pen still at the end of a brush or pencil line and it becomes a clean line,
//! circle, box or triangle. `fl_geom::quickshape` works out the shapes; this is the timing, the shape a stroke is swapped for, and
//! what a tidy says.
//!
//! It is made to be easy to say no to, because a stroke that was meant to stay wobbly must stay wobbly: it only tidies a stroke that fits a
//! shape tightly, it waits until the pen has stayed within a few pixels for a good half second, and the tidy is its own undo step after
//! the stroke, so Undo gives the line back.

use fl_doc::jv::{num, obj};
use fl_geom::quickshape::{drag_quick, quick_name, quick_path, recognise_shape, QPt, QuickShape};
use serde_json::{json, Value};

pub const HOLD_MS_DEFAULT: f64 = 600.0;
pub const HOLD_MS_MIN: f64 = 300.0;
pub const HOLD_MS_MAX: f64 = 1200.0;
/// How far the pen may wander, in screen pixels, and still count as still.
pub const HOLD_SLOP_SCREEN: f64 = 3.0;
/// The question's id (`TIDY_CHOICE`).
pub const TIDY_CHOICE: &str = "draw.holdToTidy";

/// Seconds on a clock that only goes forward, for the hold's waiting.
pub fn now() -> f64 {
    use std::sync::OnceLock;
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}

/// The hold time kept to its range (`holdMs`).
pub fn hold_ms(v: f64) -> f64 {
    if v.is_finite() { v.clamp(HOLD_MS_MIN, HOLD_MS_MAX) } else { HOLD_MS_DEFAULT }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldMode {
    /// Show the clean shape.
    Snap,
    /// Only notice there was one: nobody has said yes or no yet.
    Peek,
}

/// What a new stroke should watch in: snap when it is on, peek (to ask the first time) when nobody has said, none when it is off or
/// not possible here (a merge layer, mirror drawing, a pixel layer).
pub fn mode_for(possible: bool, remembered: Option<&str>) -> Option<HoldMode> {
    if !possible {
        return None;
    }
    match remembered {
        Some("on") => Some(HoldMode::Snap),
        None => Some(HoldMode::Peek),
        _ => None,
    }
}

/// Watches one stroke: snaps it when the pen holds still, and lets the pen reshape it until release.
#[derive(Clone, Debug)]
pub struct QuickHold {
    mode: HoldMode,
    zoom: f64,
    ms: f64,
    /// Where the pen stayed and since when (seconds); None before the first move and after the wait was over.
    still: Option<((f64, f64), f64)>,
    last: (f64, f64),
    /// The clean shape showing now, once the pen has held still.
    pub shape: Option<QuickShape>,
    /// What it first snapped to, and where the pen was then, so dragging changes it from there.
    base: Option<(QuickShape, QPt)>,
    /// A clear shape was seen while snapping was off: remembered so the first time can ask, after the stroke.
    pub peeked: Option<QuickShape>,
}

impl QuickHold {
    pub fn new(mode: HoldMode, zoom: f64, ms: f64) -> QuickHold {
        QuickHold { mode, zoom, ms: hold_ms(ms), still: None, last: (0.0, 0.0), shape: None, base: None, peeked: None }
    }

    /// Every pen move, including the ones too small to add a point. `now` is in seconds.
    pub fn moved(&mut self, x: f64, y: f64, shift: bool, now: f64) {
        if let Some((q, from)) = &self.base {
            if self.shape.is_some() {
                self.shape = Some(drag_quick(q, *from, QPt { x, y }, shift));
                return;
            }
        }
        self.last = (x, y);
        if let Some(((ax, ay), _)) = self.still {
            if (x - ax).hypot(y - ay) * self.zoom <= HOLD_SLOP_SCREEN {
                return;
            }
        }
        self.still = Some(((x, y), now));
    }

    /// Is the wait over (so `poll` has something to look at)?
    pub fn due(&self, now: f64) -> bool {
        self.still.is_some_and(|(_, since)| now - since >= self.ms / 1000.0) && self.shape.is_none()
    }

    /// Has the pen waited long enough? Looks at the stroke once, and says whether something changed (a clean shape is showing now).
    pub fn poll(&mut self, points: &[QPt], now: f64) -> bool {
        let Some((_, since)) = self.still else { return false };
        if now - since < self.ms / 1000.0 || self.shape.is_some() {
            return false;
        }
        self.still = None;
        let Some(q) = recognise_shape(points, self.zoom) else { return false };
        match self.mode {
            HoldMode::Peek => {
                self.peeked = Some(q);
                false
            }
            HoldMode::Snap => {
                self.base = Some((q.clone(), QPt { x: self.last.0, y: self.last.1 }));
                self.shape = Some(q);
                true
            }
        }
    }

    /// How long until the wait is over, in seconds, while it is being waited out.
    pub fn waiting(&self, now: f64) -> Option<f64> {
        match (self.still, &self.shape) {
            (Some((_, since)), None) => Some((since + self.ms / 1000.0 - now).max(0.0)),
            _ => None,
        }
    }

    /// True once the pen has held and the clean shape is showing.
    #[cfg(test)]
    pub fn snapped(&self) -> bool {
        self.shape.is_some()
    }
}

/// The width of the clean line: the brush's size, as thick as the stroke was on average (a pen presses harder and softer) (`tidyWidth`).
pub fn tidy_width(size: f64, thinning: f64, points: &[Value]) -> f64 {
    let mean = if points.is_empty() { 0.5 } else { points.iter().fold(0.0, |a, p| a + p.get("p").and_then(Value::as_f64).unwrap_or(0.0)) / points.len() as f64 };
    let w = size * (1.0 - thinning * (1.0 - 2.0 * mean));
    (size * 0.5).max((size * 1.5).min(w))
}

/// The stroke as an outlined shape of the clean form, keeping its id, lineage, group, colour and see-through (`strokeToShape`).
pub fn stroke_to_shape(s: &Value, q: &QuickShape) -> Value {
    let corners = matches!(q, QuickShape::Rect { .. } | QuickShape::Polygon { .. });
    let f = |v: &Value, k: &str, d: f64| v.get(k).and_then(Value::as_f64).unwrap_or(d);
    let brush = s.get("brush").cloned().unwrap_or(Value::Null);
    let points: Vec<Value> = s.get("points").and_then(Value::as_array).cloned().unwrap_or_default();
    let width = tidy_width(f(&brush, "size", 2.0), f(&brush, "thinning", 0.0), &points);
    let path = serde_json::to_value(quick_path(q)).unwrap_or(Value::Null);
    let mut o = vec![
        ("id", s.get("id").cloned().unwrap_or(Value::Null)),
        ("type", json!("path")),
        ("paths", Value::Array(vec![super::stroke::norm(path)])),
        ("fill", Value::Null),
        ("stroke", obj(vec![("color", s.get("color").cloned().unwrap_or(Value::Null)), ("width", num(width)), ("join", json!(if corners { "miter" } else { "round" })), ("cap", json!("round"))])),
        ("opacity", s.get("opacity").cloned().unwrap_or(json!(1))),
    ];
    for k in ["origin", "group", "ext"] {
        if let Some(v) = s.get(k).filter(|v| !v.is_null()) {
            o.push((k, v.clone()));
        }
    }
    obj(o)
}

/// The shape's name with a capital, for the little label by the pen.
pub fn label(q: &QuickShape) -> String {
    let n = quick_name(q);
    let mut c = n.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The points of a stroke Value, for the recogniser.
pub fn points_of(s: &Value) -> Vec<QPt> {
    s.get("points").and_then(Value::as_array).map(|a| a.iter().map(|p| QPt { x: p.get("x").and_then(Value::as_f64).unwrap_or(0.0), y: p.get("y").and_then(Value::as_f64).unwrap_or(0.0) }).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle(n: usize, r: f64) -> Vec<QPt> {
        (0..=n).map(|i| QPt { x: 200.0 + r * (i as f64 / n as f64 * std::f64::consts::TAU).cos(), y: 200.0 + r * (i as f64 / n as f64 * std::f64::consts::TAU).sin() }).collect()
    }

    #[test]
    fn it_waits_for_the_pen_to_stay_still_and_slow_drawing_never_trips_it() {
        let pts = circle(60, 80.0);
        let mut h = QuickHold::new(HoldMode::Snap, 1.0, 600.0);
        // Moving a few pixels each tenth of a second never holds still for 0.6 seconds.
        let mut t = 0.0;
        for p in &pts {
            h.moved(p.x, p.y, false, t);
            assert!(!h.poll(&pts, t));
            t += 0.1;
        }
        // Still for 0.6 seconds at the end: it snaps, once.
        let end = pts.last().unwrap();
        h.moved(end.x + 1.0, end.y, false, t);
        assert!(!h.poll(&pts, t + 0.5));
        assert!(h.poll(&pts, t + 0.61));
        assert!(h.snapped());
        assert!(!h.poll(&pts, t + 5.0), "it fires once");
    }

    #[test]
    fn when_it_is_not_asked_for_it_only_notices() {
        let pts = circle(60, 80.0);
        let mut h = QuickHold::new(HoldMode::Peek, 1.0, 600.0);
        h.moved(10.0, 10.0, false, 0.0);
        assert!(!h.poll(&pts, 1.0));
        assert!(h.peeked.is_some() && !h.snapped());
    }

    #[test]
    fn a_wobbly_line_is_left_alone() {
        let wobble: Vec<QPt> = (0..40).map(|i| QPt { x: i as f64 * 5.0, y: (i as f64 * 0.9).sin() * 30.0 }).collect();
        let mut h = QuickHold::new(HoldMode::Snap, 1.0, 600.0);
        h.moved(0.0, 0.0, false, 0.0);
        assert!(!h.poll(&wobble, 2.0) && !h.snapped() && h.peeked.is_none());
    }

    #[test]
    fn dragging_after_it_snaps_changes_the_shape_from_there() {
        let pts = circle(60, 80.0);
        let mut h = QuickHold::new(HoldMode::Snap, 1.0, 300.0);
        let end = *pts.last().unwrap();
        h.moved(end.x, end.y, false, 0.0);
        assert!(h.poll(&pts, 0.4));
        let first = h.shape.clone().unwrap();
        h.moved(end.x + 40.0, end.y, false, 0.5);
        assert_ne!(h.shape.clone().unwrap(), first);
    }

    #[test]
    fn the_choice_decides_what_a_stroke_watches_in() {
        assert_eq!(mode_for(true, Some("on")), Some(HoldMode::Snap));
        assert_eq!(mode_for(true, None), Some(HoldMode::Peek));
        assert_eq!(mode_for(true, Some("off")), None);
        assert_eq!(mode_for(false, Some("on")), None);
    }

    #[test]
    fn the_clean_line_keeps_the_strokes_identity_and_is_as_thick_as_it_was() {
        let stroke = json!({"id": "a", "type": "stroke", "points": [{"x": 0, "y": 0, "p": 0.5}, {"x": 1, "y": 1, "p": 0.5}], "brush": {"size": 6, "thinning": 0.5}, "color": "#112233", "opacity": 0.8, "group": "g"});
        let q = QuickShape::Rect { cx: 10.0, cy: 10.0, w: 20.0, h: 20.0, rot: 0.0 };
        let sh = stroke_to_shape(&stroke, &q);
        assert_eq!((sh["id"].as_str(), sh["type"].as_str(), sh["group"].as_str()), (Some("a"), Some("path"), Some("g")));
        assert_eq!(sh["stroke"]["width"].as_f64(), Some(6.0));
        assert_eq!(sh["stroke"]["join"], "miter");
        assert_eq!(sh["fill"], Value::Null);
        assert_eq!(label(&q), "A square");
    }
}

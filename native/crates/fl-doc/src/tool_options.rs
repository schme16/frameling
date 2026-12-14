//! What the Tool options panel does with its controls: the slider's maths, how far the size sliders reach, how a control becomes a change to
//! the brush, and the tool settings kept between launches. Ported from `src/canvas/controls.tsx`, `src/tools/brushRange.ts`,
//! `src/tools/options/BrushOptions.tsx` and `src/tools/settings.ts`. No UI: held to `native/goldens/panels/tool-options.json`.

use fl_format::types::BrushSettings;
use serde_json::{json, Map, Value};

// ---------------------------------------------------------------- the slider

const CURVE: f64 = 3.0;

/// `curvePos`: where a value sits along a curved slider, 0 to 1.
pub fn curve_pos(value: f64, min: f64, max: f64) -> f64 {
    if !(max > min) {
        return 0.0;
    }
    ((value - min) / (max - min)).clamp(0.0, 1.0).powf(1.0 / CURVE)
}

pub fn curve_value(pos: f64, min: f64, max: f64) -> f64 {
    min + (max - min) * pos.clamp(0.0, 1.0).powf(CURVE)
}

/// How far an arrow key moves a value: a step, or on a curved slider a twentieth of the value.
pub fn key_step(value: f64, step: f64, curve: bool) -> f64 {
    if curve { step.max(((value * 0.05) / step).round_js() * step) } else { step }
}

trait RoundJs {
    fn round_js(self) -> f64;
}
impl RoundJs for f64 {
    fn round_js(self) -> f64 {
        (self + 0.5).floor()
    }
}

/// `clampTo`: kept to the range and to six decimals.
pub fn clamp_to(v: f64, min: f64, max: f64) -> f64 {
    let six = ((v * 1e6) + 0.5).floor() / 1e6;
    six.clamp(min, max)
}

/// A drag with a modifier: where the slider lands for a pointer at `x`. Alt or Ctrl goes ten times slower from where the fine drag
/// started, Shift snaps to ten steps.
pub struct SliderDrag {
    pub x: f64,
    pub left: f64,
    pub width: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    /// Where the fine drag started (x, value).
    pub fine: Option<(f64, f64)>,
    pub coarse: bool,
    pub curve: bool,
}

pub fn slider_value_at(o: &SliderDrag) -> f64 {
    let span = o.max - o.min;
    let w = o.width.max(1.0);
    let raw = if o.curve {
        let pos = match o.fine {
            Some((fx, fv)) => curve_pos(fv, o.min, o.max) + ((o.x - fx) / w) * 0.1,
            None => (o.x - o.left) / w,
        };
        curve_value(pos, o.min, o.max)
    } else {
        match o.fine {
            Some((fx, fv)) => fv + ((o.x - fx) / w) * span * 0.1,
            None => o.min + ((o.x - o.left) / w) * span,
        }
    };
    let q = if o.coarse { o.step * 10.0 } else if o.fine.is_some() { o.step / 10.0 } else { o.step };
    let v = ((raw - o.min) / q).round_js() * q + o.min;
    clamp_to(v, o.min, o.max)
}

/// A plain click or drag on the slider (no modifier): the value under the pointer, in steps.
pub fn slider_plain(pos: f64, min: f64, max: f64, step: f64, curve: bool) -> f64 {
    let raw = if curve { curve_value(pos, min, max) } else { min + (max - min) * pos.clamp(0.0, 1.0) };
    clamp_to(((raw - min) / step).round_js() * step + min, min, max)
}

/// An arrow key on a slider: `dir` is 1 or -1. None when it would go past the top.
pub fn slider_key(value: f64, dir: i32, step: f64, min: f64, max: f64, curve: bool, shift: bool, fine: bool) -> Option<f64> {
    if dir > 0 && value >= max {
        return None;
    }
    let one = key_step(value, step, curve);
    let by = if shift { one * 10.0 } else if fine { step / 10.0 } else { one };
    Some(clamp_to(value + dir as f64 * by, min, max))
}

/// What is typed in a slider's number box, read the way the TypeScript reads it (see below). None when nothing is left that is a number. A value is kept to what the box accepts (more than the slider reaches).
pub fn slider_typed(text: &str, min: f64, max: f64, type_max: f64) -> Option<f64> {
    // The TypeScript's pattern is `[^0-9.+-eE]`, where `+-e` is a range (from `+` to `e`), so a good deal more is kept than the signs.
    let kept: String = text.chars().filter(|c| c.is_ascii_digit() || *c == '.' || ('+'..='e').contains(c) || *c == 'E').collect();
    // parseFloat reads the longest number at the front.
    let n = parse_float_prefix(&kept)?;
    Some(clamp_to(n, min, max.max(type_max)))
}

fn parse_float_prefix(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let ds = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - ds;
    if i < b.len() && b[i] == b'.' {
        let fs = i + 1;
        let mut j = fs;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        digits += j - fs;
        i = j;
    }
    if digits == 0 {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let es = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > es {
            i = j;
        }
    }
    s[..i].parse::<f64>().ok()
}

// ---------------------------------------------------------------- how far the size sliders reach

pub const MIN_BRUSH: f64 = 1.0;
pub const MIN_REACH: f64 = 8.0;
pub const OVERSHOOT_PERCENT: f64 = 110.0;
pub const TYPED_MAX: f64 = 100000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushRange {
    pub min: f64,
    pub max: f64,
    pub typed_max: f64,
}

/// `brushRange`: from 1 up to the longer side of the canvas plus a tenth.
pub fn brush_range(width: f64, height: f64, pixel_size: f64) -> BrushRange {
    let unit = if pixel_size >= 1.0 { pixel_size } else { 1.0 };
    let fin = |x: f64| if x.is_finite() { x } else { 0.0 };
    let longer = fin(width).max(fin(height));
    let side = 1f64.max((longer / unit).ceil());
    let max = TYPED_MAX.min(MIN_REACH.max((side * OVERSHOOT_PERCENT / 100.0).ceil()));
    BrushRange { min: MIN_BRUSH, max, typed_max: TYPED_MAX }
}

pub fn typed_size(n: f64, whole: bool) -> f64 {
    let v = TYPED_MAX.min(MIN_BRUSH.max(n));
    if whole { (v + 0.5).floor() } else { v }
}

// ---------------------------------------------------------------- the brush's controls

/// Smoothing as a whole percent (the brush's streamline).
pub fn smoothing_percent(b: &BrushSettings) -> f64 {
    (b.streamline * 100.0 + 0.5).floor()
}

/// The smoothing slider: both `streamline` and `smoothing` take the same number.
pub fn set_smoothing(b: &mut BrushSettings, percent: f64) {
    b.streamline = percent / 100.0;
    b.smoothing = percent / 100.0;
}

/// The "Pressure changes thickness" switch: on is 0.6, off is 0.
pub fn set_pressure_thickness(b: &mut BrushSettings, on: bool) {
    b.thinning = if on { 0.6 } else { 0.0 };
}

pub fn pressure_thickness_on(b: &BrushSettings) -> bool {
    b.thinning != 0.0
}

/// "How much": thinning as a percent.
pub fn set_pressure_amount(b: &mut BrushSettings, percent: f64) {
    b.thinning = percent / 100.0;
}

/// The words for a taper slider: pixels, or Off.
pub fn taper_words(v: f64) -> String {
    if v != 0.0 { format!("{v}px") } else { "Off".to_string() }
}

// ---------------------------------------------------------------- the tool settings kept between launches

/// The shape of the pencil's tip on a vector layer: the usual round point, a square one, or a flat chisel held at an angle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PencilTip {
    #[default]
    Round,
    Square,
    Chisel,
}

impl PencilTip {
    pub const ALL: [PencilTip; 3] = [PencilTip::Round, PencilTip::Square, PencilTip::Chisel];

    /// The word kept in the settings file. Anything unknown is the usual round tip.
    pub fn of(id: &str) -> PencilTip {
        match id {
            "square" => PencilTip::Square,
            "chisel" => PencilTip::Chisel,
            _ => PencilTip::Round,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            PencilTip::Round => "round",
            PencilTip::Square => "square",
            PencilTip::Chisel => "chisel",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PencilTip::Round => "Round",
            PencilTip::Square => "Square",
            PencilTip::Chisel => "Chisel",
        }
    }

    /// The next one round the ring (for a command that cycles).
    pub fn next(self) -> PencilTip {
        match self {
            PencilTip::Round => PencilTip::Square,
            PencilTip::Square => PencilTip::Chisel,
            PencilTip::Chisel => PencilTip::Round,
        }
    }
}

/// The settings that belong to a tool and not to the drawing (`ToolSettings`): what the drawing tools here read.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolSettings {
    /// Pencil: line width in document pixels.
    pub pencil_size: f64,
    /// Eraser: size in document pixels on vector layers.
    pub eraser_size: f64,
    /// Pencil on vector layers: false draws the hand-drawn outline, true a clean even line.
    pub pencil_clean: bool,
    /// Pencil on vector layers: the shape of its tip.
    pub pencil_tip: PencilTip,
    /// Rectangle, ellipse, line, polygon and star: outline thickness.
    pub shape_stroke: f64,
    /// Rectangle: how rounded the corners are.
    pub corner_radius: f64,
    /// Polygon: how many sides. Star: how many points, and how deep the dips are (inner size, 10 to 95 percent).
    pub polygon_sides: f64,
    pub star_points: f64,
    pub star_inner: f64,
    /// New lines and shapes: dashes, how wide the line is along its length, and arrow heads on open lines (words, as in `lineStyle.ts`).
    pub line_dash: String,
    pub line_width: String,
    pub arrow_start: String,
    pub arrow_end: String,
    /// Eyedropper: pick from the layer you are on only.
    pub pick_active_layer_only: bool,
    /// Hold to tidy: how long the pen stays still before the line is tidied, in milliseconds (300 to 1200).
    pub quick_hold_ms: f64,
    /// Rectangles and ellipses with perspective guides showing: which plane they lie on (`auto`, `flat`, `floor`, `wall`, `left` or `right`).
    pub perspective_plane: String,
    /// Record a move: how closely the keys follow the hand (0 loose, 1 a key on every frame), how the move is kept ("keys" or "path"), and
    /// whether a path turns to face along it.
    pub record_detail: f64,
    pub record_keep: String,
    pub record_face: bool,
}

impl Default for ToolSettings {
    fn default() -> Self {
        ToolSettings {
            pencil_size: 2.0,
            eraser_size: 16.0,
            pencil_clean: false,
            pencil_tip: PencilTip::Round,
            shape_stroke: 4.0,
            corner_radius: 0.0,
            polygon_sides: 6.0,
            star_points: 5.0,
            star_inner: 45.0,
            line_dash: "solid".into(),
            line_width: "even".into(),
            arrow_start: "none".into(),
            arrow_end: "none".into(),
            pick_active_layer_only: false,
            quick_hold_ms: 600.0,
            perspective_plane: "auto".into(),
            record_detail: 0.5,
            record_keep: "keys".into(),
            record_face: false,
        }
    }
}

impl ToolSettings {
    /// Saved settings made safe the way `settings.ts` reads them: a value of the wrong kind falls back to the default.
    pub fn from_json(v: &Value) -> ToolSettings {
        let d = ToolSettings::default();
        let num = |k: &str, d: f64| v.get(k).and_then(Value::as_f64).unwrap_or(d);
        let flag = |k: &str, d: bool| v.get(k).and_then(Value::as_bool).unwrap_or(d);
        let word = |k: &str, d: &str| v.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
        ToolSettings {
            pencil_size: num("pencilSize", d.pencil_size),
            eraser_size: num("eraserSize", d.eraser_size),
            pencil_clean: flag("pencilClean", d.pencil_clean),
            pencil_tip: PencilTip::of(&word("pencilTip", "round")),
            shape_stroke: num("shapeStroke", d.shape_stroke),
            corner_radius: num("cornerRadius", d.corner_radius),
            polygon_sides: num("polygonSides", d.polygon_sides),
            star_points: num("starPoints", d.star_points),
            star_inner: num("starInner", d.star_inner),
            line_dash: word("lineDash", &d.line_dash),
            line_width: word("lineWidth", &d.line_width),
            arrow_start: word("arrowStart", &d.arrow_start),
            arrow_end: word("arrowEnd", &d.arrow_end),
            pick_active_layer_only: flag("pickActiveLayerOnly", d.pick_active_layer_only),
            quick_hold_ms: num("quickHoldMs", d.quick_hold_ms),
            perspective_plane: Some(word("perspectivePlane", &d.perspective_plane)).filter(|w| matches!(w.as_str(), "auto" | "flat" | "floor" | "wall" | "left" | "right")).unwrap_or(d.perspective_plane),
            record_detail: num("recordDetail", d.record_detail),
            record_keep: word("recordKeep", &d.record_keep),
            record_face: flag("recordFace", d.record_face),
        }
    }

    /// Written with the Electron app's field names, so a file from one reads in the other. Fields this app does not own are kept as they were.
    pub fn to_json(&self, into: &Value) -> Value {
        let mut o: Map<String, Value> = into.as_object().cloned().unwrap_or_default();
        o.insert("pencilSize".into(), json!(self.pencil_size));
        o.insert("eraserSize".into(), json!(self.eraser_size));
        o.insert("pencilClean".into(), json!(self.pencil_clean));
        o.insert("pencilTip".into(), json!(self.pencil_tip.id()));
        o.insert("shapeStroke".into(), json!(self.shape_stroke));
        o.insert("cornerRadius".into(), json!(self.corner_radius));
        o.insert("polygonSides".into(), json!(self.polygon_sides));
        o.insert("starPoints".into(), json!(self.star_points));
        o.insert("starInner".into(), json!(self.star_inner));
        o.insert("lineDash".into(), json!(self.line_dash));
        o.insert("lineWidth".into(), json!(self.line_width));
        o.insert("arrowStart".into(), json!(self.arrow_start));
        o.insert("arrowEnd".into(), json!(self.arrow_end));
        o.insert("pickActiveLayerOnly".into(), json!(self.pick_active_layer_only));
        o.insert("quickHoldMs".into(), json!(self.quick_hold_ms));
        o.insert("perspectivePlane".into(), json!(self.perspective_plane));
        o.insert("recordDetail".into(), json!(self.record_detail));
        o.insert("recordKeep".into(), json!(self.record_keep));
        o.insert("recordFace".into(), json!(self.record_face));
        Value::Object(o)
    }
}

#[cfg(test)]
mod pencil_tip_tests {
    use super::*;

    #[test]
    fn the_pencil_tip_is_kept_and_an_old_file_reads_as_round() {
        let mut t = ToolSettings::default();
        assert_eq!(t.pencil_tip, PencilTip::Round);
        t.pencil_tip = PencilTip::Chisel;
        let saved = t.to_json(&json!({"somethingElse": 1}));
        assert_eq!(saved["pencilTip"], "chisel");
        assert_eq!(saved["somethingElse"], 1);
        assert_eq!(ToolSettings::from_json(&saved).pencil_tip, PencilTip::Chisel);
        assert_eq!(ToolSettings::from_json(&json!({"pencilSize": 3})).pencil_tip, PencilTip::Round, "a file from before the tip existed");
        assert_eq!(ToolSettings::from_json(&json!({"pencilTip": "wobbly"})).pencil_tip, PencilTip::Round, "a word it does not know");
    }

    #[test]
    fn every_tip_has_a_word_a_label_and_a_next() {
        for t in PencilTip::ALL {
            assert_eq!(PencilTip::of(t.id()), t);
            assert!(!t.label().is_empty() && !t.label().contains('\u{2014}'));
        }
        assert_eq!(PencilTip::Round.next().next().next(), PencilTip::Round);
    }
}

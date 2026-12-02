//! The clone stamp's maths (`src/retouch/maths.ts`, `picks.ts`): where it copies from, what it remembers between strokes, and what a
//! pixel becomes. Pure functions, so they are held to today's TypeScript (`goldens/pixelrest2`) without a window.

use crate::stroke::Pick;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

/// What the clone stamp remembers: the spot you chose to copy from, and the gap between where you paint and where it copies from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CloneAim {
    pub source: Option<Pt>,
    pub offset: Option<Pt>,
}

/// Choosing a new source forgets the old offset. Whole pixels, because a copy lands pixel for pixel.
pub fn choose_source(at: Pt) -> CloneAim {
    CloneAim { source: Some(Pt { x: at.x.floor(), y: at.y.floor() }), offset: None }
}

/// The offset a stroke starting at `start` copies with. Aligned: the one already worked out, so lifting the pen and starting again
/// carries on in step. Not aligned: always from the source. None when there is no source.
pub fn stroke_offset(aim: &CloneAim, start: Pt, aligned: bool) -> Option<Pt> {
    let source = aim.source?;
    if aligned {
        if let Some(o) = aim.offset {
            return Some(o);
        }
    }
    Some(Pt { x: source.x - start.x.floor(), y: source.y - start.y.floor() })
}

/// Where a pixel at `at` is copied from.
pub fn copied_from(at: Pt, offset: Pt) -> Pt {
    Pt { x: at.x.floor() + offset.x, y: at.y.floor() + offset.y }
}

/// Where to draw the ring that shows what the next stroke would copy: the source itself when the stroke will start there, else the hover
/// spot moved by the offset.
pub fn preview_spot(aim: &CloneAim, hover: Pt, aligned: bool) -> Option<Pt> {
    let o = stroke_offset(aim, hover, aligned)?;
    if aligned && aim.offset.is_some() { Some(Pt { x: hover.x + o.x, y: hover.y + o.y }) } else { aim.source }
}

/// Where the clone stamp copies from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloneSample {
    Layer,
    Visible,
}

impl CloneSample {
    pub fn of(s: &str) -> CloneSample {
        if s == "visible" { CloneSample::Visible } else { CloneSample::Layer }
    }
    pub fn id(self) -> &'static str {
        match self {
            CloneSample::Layer => "layer",
            CloneSample::Visible => "visible",
        }
    }
}

/// Clone: the pixel `offset` away, read from `read` (the layer as it was before the stroke, or a picture of everything visible).
pub fn clone_pick(read: Box<dyn Fn(i64, i64) -> [u8; 4]>, offset: Pt) -> Pick {
    let (ox, oy) = (offset.x as i64, offset.y as i64);
    Box::new(move |x, y, _was, out| {
        let p = read(x + ox, y + oy);
        for i in 0..4 {
            out[i] = p[i] as f64;
        }
    })
}

/// The clone stamp's own brush, kept apart from the pixel brush (a retouch wants a wide soft brush where the pencil wants one pixel).
#[derive(Clone, Debug, PartialEq)]
pub struct CloneSettings {
    pub size: f64,
    pub hardness: f64,
    pub spacing: f64,
    pub flow: f64,
    pub opacity: f64,
    pub sample: CloneSample,
}

impl Default for CloneSettings {
    fn default() -> Self {
        CloneSettings { size: 18.0, hardness: 0.5, spacing: 0.15, flow: 1.0, opacity: 1.0, sample: CloneSample::Layer }
    }
}

impl CloneSettings {
    /// Read from saved data; anything missing or odd takes the start.
    pub fn clean(raw: &Value) -> CloneSettings {
        let d = CloneSettings::default();
        let num = |k: &str, lo: f64, hi: f64, dflt: f64| raw.get(k).and_then(Value::as_f64).filter(|v| v.is_finite()).map_or(dflt, |v| v.clamp(lo, hi));
        CloneSettings {
            size: num("size", crate::spec::SIZE_RANGE.0, crate::spec::SIZE_SLIDER_MAX, d.size).round(),
            hardness: num("hardness", 0.0, 1.0, d.hardness),
            spacing: num("spacing", crate::spec::SPACING_RANGE.0, crate::spec::SPACING_RANGE.1, d.spacing),
            flow: num("flow", crate::spec::FLOW_RANGE.0, 1.0, d.flow),
            opacity: num("opacity", crate::spec::FLOW_RANGE.0, 1.0, d.opacity),
            sample: CloneSample::of(raw.get("sample").and_then(Value::as_str).unwrap_or("")),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"size": self.size, "hardness": self.hardness, "spacing": self.spacing, "flow": self.flow, "opacity": self.opacity, "sample": self.sample.id()})
    }

    /// The dab brush the stroke paints with: soft and smooth, no tip picture, no grain, nothing wet (a retouch has no colour of its own).
    pub fn brush(&self) -> crate::spec::DabBrush {
        crate::spec::DabBrush { size: self.size, hardness: self.hardness, spacing: self.spacing, flow: self.flow, opacity: self.opacity, aliased: false, ..Default::default() }
    }
}

// ---------------------------------------------------------------- blur and sharpen

/// How far a blur or a sharpen is pushed, 0.05 to 1 (`AMOUNT_RANGE`).
pub const AMOUNT_RANGE: (f64, f64) = (0.05, 1.0);

/// `blurRadius`: how many pixels out a blur reaches for an amount of 0.05 to 1: from 1 (a gentle smear) to 6.
pub fn blur_radius(amount: f64) -> i64 {
    (1.0 + amount * 5.0 + 0.5).floor().clamp(1.0, 6.0) as i64
}

/// `sharpenGain`: how hard a sharpen pushes each pixel away from its neighbours' average: up to 3 times the difference.
pub fn sharpen_gain(amount: f64) -> f64 {
    amount.clamp(0.0, 1.0) * 3.0
}

/// `sharpenRadius`: the reach a sharpen looks over: its neighbours within one pixel, or two for a strong one.
pub fn sharpen_radius(amount: f64) -> i64 {
    if amount > 0.7 { 2 } else { 1 }
}

fn byte(v: f64) -> u8 {
    if v < 0.0 {
        0
    } else if v > 255.0 {
        255
    } else {
        (v + 0.5).floor() as u8
    }
}

/// `blurAt`: the average of the square of pixels around (x, y) reaching `radius` out, with see-through counted properly: a clear pixel adds no
/// colour and brings the see-through down, so a blur at the edge of a shape softens the edge instead of dragging black into it. Pixels off the
/// edge of the picture are left out, so the picture's own edge does not fade.
pub fn blur_at(read: &dyn Fn(i64, i64) -> [u8; 4], width: i64, height: i64, x: i64, y: i64, radius: i64) -> [u8; 4] {
    let (mut r, mut g, mut b, mut a, mut n) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let (x0, x1) = ((x - radius).max(0), (x + radius).min(width - 1));
    let (y0, y1) = ((y - radius).max(0), (y + radius).min(height - 1));
    for yy in y0..=y1 {
        for xx in x0..=x1 {
            let px = read(xx, yy);
            let w = px[3] as f64;
            r += px[0] as f64 * w;
            g += px[1] as f64 * w;
            b += px[2] as f64 * w;
            a += w;
            n += 1.0;
        }
    }
    if n == 0.0 || a == 0.0 {
        return [0; 4];
    }
    [byte(r / a), byte(g / a), byte(b / a), byte(a / n)]
}

/// `sharpenOf`: what a sharpen makes of a pixel: its colour pushed away from the average round it (an unsharp mask). The see-through stays as
/// it was, and a clear pixel stays clear.
pub fn sharpen_of(was: &[u8; 4], blurred: &[u8; 4], gain: f64) -> [u8; 4] {
    if was[3] == 0 {
        return *was;
    }
    let c = |i: usize| byte(was[i] as f64 + gain * (was[i] as f64 - blurred[i] as f64));
    [c(0), c(1), c(2), was[3]]
}

/// Remembers one result per pixel for the length of a stroke, so a pixel dabbed again and again is worked out once (`StrokeMemo`).
pub struct StrokeMemo {
    width: i64,
    seen: std::collections::HashMap<i64, [u8; 4]>,
}

impl StrokeMemo {
    pub fn new(width: i64) -> StrokeMemo {
        StrokeMemo { width, seen: Default::default() }
    }

    pub fn get(&mut self, x: i64, y: i64, make: impl FnOnce() -> [u8; 4]) -> [u8; 4] {
        *self.seen.entry(y * self.width + x).or_insert_with(make)
    }
}

fn put(out: &mut [f64; 4], p: [u8; 4]) {
    for i in 0..4 {
        out[i] = p[i] as f64;
    }
}

/// Blur: the average of the pixels round it, as the picture was before the stroke.
pub fn blur_pick(read: Box<dyn Fn(i64, i64) -> [u8; 4]>, width: i64, height: i64, amount: f64) -> Pick {
    let mut memo = StrokeMemo::new(width);
    let r = blur_radius(amount);
    Box::new(move |x, y, _was, out| {
        let p = memo.get(x, y, || blur_at(&*read, width, height, x, y, r));
        put(out, p);
    })
}

/// Sharpen: the pixel pushed away from the average round it.
pub fn sharpen_pick(read: Box<dyn Fn(i64, i64) -> [u8; 4]>, width: i64, height: i64, amount: f64) -> Pick {
    let mut memo = StrokeMemo::new(width);
    let (r, gain) = (sharpen_radius(amount), sharpen_gain(amount));
    Box::new(move |x, y, was, out| {
        let p = memo.get(x, y, || sharpen_of(was, &blur_at(&*read, width, height, x, y, r), gain));
        put(out, p);
    })
}

/// Which of the three retouch brushes (`RetouchKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetouchKind {
    Clone,
    Blur,
    Sharpen,
}

impl RetouchKind {
    /// The tool's id.
    pub fn tool(self) -> &'static str {
        match self {
            RetouchKind::Clone => "clone-stamp",
            RetouchKind::Blur => "blur-brush",
            RetouchKind::Sharpen => "sharpen-brush",
        }
    }
    pub fn of_tool(id: &str) -> Option<RetouchKind> {
        [RetouchKind::Clone, RetouchKind::Blur, RetouchKind::Sharpen].into_iter().find(|k| k.tool() == id)
    }
    /// The undo step.
    pub fn undo(self) -> &'static str {
        match self {
            RetouchKind::Clone => "Clone",
            RetouchKind::Blur => "Blur",
            RetouchKind::Sharpen => "Sharpen",
        }
    }
}

/// A blur or sharpen brush's own settings: the dab brush and how strong (`Retouch`).
#[derive(Clone, Debug, PartialEq)]
pub struct AmountSettings {
    pub brush: CloneSettings,
    pub amount: f64,
}

impl Default for AmountSettings {
    fn default() -> Self {
        AmountSettings::start(RetouchKind::Blur)
    }
}

impl AmountSettings {
    /// How each one starts: soft, smooth and closely spaced; pen pressure sets the strength (the clone's start, plus a size and the amount).
    pub fn start(kind: RetouchKind) -> AmountSettings {
        let size = if kind == RetouchKind::Sharpen { 14.0 } else { 20.0 };
        AmountSettings { brush: CloneSettings { size, ..CloneSettings::default() }, amount: 0.5 }
    }

    /// Read from saved data; anything missing or odd takes the start.
    pub fn clean(kind: RetouchKind, raw: &Value) -> AmountSettings {
        let d = AmountSettings::start(kind);
        let mut brush = CloneSettings::clean(&raw.get("brush").cloned().unwrap_or(Value::Null));
        if raw.get("brush").and_then(|b| b.get("size")).and_then(Value::as_f64).is_none() {
            brush.size = d.brush.size;
        }
        let amount = raw.get("amount").and_then(Value::as_f64).filter(|v| v.is_finite()).map_or(d.amount, |v| v.clamp(AMOUNT_RANGE.0, AMOUNT_RANGE.1));
        AmountSettings { brush, amount: (amount * 100.0).round() / 100.0 }
    }

    pub fn to_json(&self) -> Value {
        json!({"brush": self.brush.to_json(), "amount": self.amount})
    }

    /// The dab brush the stroke paints with: the clone's soft smooth one, and pen pressure sets how strong each dab is.
    pub fn brush(&self) -> crate::spec::DabBrush {
        use crate::dynamics::{DynRoute, DynSource, DynTarget};
        let mut b = self.brush.brush();
        b.dynamics = vec![DynRoute { from: DynSource::Pressure, to: DynTarget::Flow, amount: 0.8, invert: false, curve: None, power: 1.0 }];
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f64, y: f64) -> Pt {
        Pt { x, y }
    }

    #[test]
    fn a_new_source_forgets_the_gap_and_lands_on_whole_pixels() {
        let a = choose_source(pt(10.7, 4.2));
        assert_eq!(a.source, Some(pt(10.0, 4.0)));
        assert_eq!(a.offset, None);
    }

    #[test]
    fn aligned_keeps_the_gap_and_start_again_goes_back_to_the_source() {
        let mut a = choose_source(pt(10.0, 10.0));
        assert_eq!(stroke_offset(&a, pt(30.5, 20.5), true), Some(pt(-20.0, -10.0)));
        a.offset = Some(pt(-20.0, -10.0));
        assert_eq!(stroke_offset(&a, pt(50.0, 50.0), true), Some(pt(-20.0, -10.0)));
        assert_eq!(stroke_offset(&a, pt(50.0, 50.0), false), Some(pt(-40.0, -40.0)));
        assert_eq!(stroke_offset(&CloneAim::default(), pt(1.0, 1.0), true), None);
    }

    #[test]
    fn the_ring_sits_on_the_source_until_there_is_a_gap_to_carry_on_with() {
        let mut a = choose_source(pt(10.0, 10.0));
        assert_eq!(preview_spot(&a, pt(30.0, 30.0), true), Some(pt(10.0, 10.0)));
        a.offset = Some(pt(-20.0, -20.0));
        assert_eq!(preview_spot(&a, pt(40.0, 40.0), true), Some(pt(20.0, 20.0)));
        assert_eq!(preview_spot(&a, pt(40.0, 40.0), false), Some(pt(10.0, 10.0)));
    }

    #[test]
    fn saved_settings_are_cleaned_and_come_back() {
        let s = CloneSettings::clean(&json!({"size": 9999, "hardness": -1, "sample": "visible", "flow": "x"}));
        assert_eq!((s.size, s.hardness, s.flow, s.sample), (300.0, 0.0, 1.0, CloneSample::Visible));
        assert_eq!(CloneSettings::clean(&s.to_json()), s);
    }
}

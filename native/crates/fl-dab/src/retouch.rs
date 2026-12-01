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
            size: num("size", crate::spec::SIZE_RANGE.0, crate::spec::SIZE_RANGE.1, d.size).round(),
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

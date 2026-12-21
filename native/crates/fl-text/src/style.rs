//! A text shape as the layout needs it, read from the document's JSON (the shape the store and the poser hold), with the same
//! defaults as the TypeScript (`lineHeightOf`, `letterSpacing ?? 0`, `onPath.side ?? 'outside'`).

use fl_doc::jv::{f_or, s};
use fl_doc::on_path::Curve;
use serde_json::Value;

use crate::shape::FontSpec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// `TextOnPath`: words along a curve.
#[derive(Debug, Clone, PartialEq)]
pub struct OnPath {
    pub curve: Curve,
    pub inside: bool,
    pub flip: bool,
    pub start: f64,
    pub offset: f64,
}

/// The parts of a text shape that decide where its letters go.
#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    pub text: String,
    pub font: String,
    pub size: f64,
    pub weight: f64,
    pub italic: bool,
    /// How wide a face of the family, in percent (100 is normal).
    pub stretch: f64,
    pub align: Align,
    /// Missing in the file = None (read as 1.2).
    pub line_height: Option<f64>,
    pub letter_spacing: f64,
    pub on_path: Option<OnPath>,
    /// Stretches with a look of their own.
    pub parts: Vec<crate::parts::Part>,
}

impl TextStyle {
    pub fn from_value(v: &Value) -> TextStyle {
        TextStyle {
            parts: crate::parts::of_shape(v),
            text: s(v, "text").unwrap_or("").to_string(),
            font: s(v, "font").unwrap_or("Nunito").to_string(),
            size: f_or(v, "size", 48.0),
            weight: f_or(v, "weight", 400.0),
            italic: v.get("italic").and_then(Value::as_bool).unwrap_or(false),
            stretch: f_or(v, "stretch", 100.0),
            align: match s(v, "align") {
                Some("center") => Align::Center,
                Some("right") => Align::Right,
                _ => Align::Left,
            },
            line_height: v.get("lineHeight").and_then(Value::as_f64),
            letter_spacing: f_or(v, "letterSpacing", 0.0),
            on_path: v.get("onPath").filter(|p| p.is_object()).and_then(|p| {
                let curve = p.get("curve").filter(|c| c.is_object())?;
                Some(OnPath {
                    curve: Curve::from_value(curve),
                    inside: s(p, "side") == Some("inside"),
                    flip: p.get("flip").and_then(Value::as_bool).unwrap_or(false),
                    start: f_or(p, "start", 0.0),
                    offset: f_or(p, "offset", 0.0),
                })
            }),
        }
    }

    pub fn spec(&self) -> FontSpec {
        FontSpec { font: self.font.clone(), size: self.size, weight: self.weight, italic: self.italic, stretch: self.stretch }
    }

    /// The font each letter style is set in: the text's own first, then one for each part. A glyph's `style` is its place in this list.
    pub fn specs(&self) -> Vec<FontSpec> {
        let base = self.spec();
        let part = |p: &crate::parts::Part| FontSpec { font: p.look.font.clone().unwrap_or_else(|| base.font.clone()), size: p.look.size.unwrap_or(base.size), weight: p.look.weight.unwrap_or(base.weight), italic: p.look.italic.unwrap_or(base.italic), stretch: p.look.stretch.unwrap_or(base.stretch) };
        std::iter::once(base.clone()).chain(self.parts.iter().map(part)).collect()
    }

    /// The colour each letter style is drawn in, in the order of `specs`: None is the text's own colour.
    pub fn colours(&self) -> Vec<Option<String>> {
        std::iter::once(None).chain(self.parts.iter().map(|p| p.look.color.clone())).collect()
    }

    /// The distance between baselines as a multiple of the size.
    pub fn line_times(&self) -> f64 {
        self.line_height.unwrap_or(1.2)
    }

    /// `lineHeightOf`: the distance between baselines.
    pub fn line_px(&self) -> f64 {
        self.size * self.line_height.unwrap_or(1.2)
    }
}

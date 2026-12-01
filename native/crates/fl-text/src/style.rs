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
    pub align: Align,
    /// Missing in the file = None (read as 1.2).
    pub line_height: Option<f64>,
    pub letter_spacing: f64,
    pub on_path: Option<OnPath>,
}

impl TextStyle {
    pub fn from_value(v: &Value) -> TextStyle {
        TextStyle {
            text: s(v, "text").unwrap_or("").to_string(),
            font: s(v, "font").unwrap_or("Nunito").to_string(),
            size: f_or(v, "size", 48.0),
            weight: f_or(v, "weight", 400.0),
            italic: v.get("italic").and_then(Value::as_bool).unwrap_or(false),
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
        FontSpec { font: self.font.clone(), size: self.size, weight: self.weight, italic: self.italic }
    }

    /// `lineHeightOf`: the distance between baselines.
    pub fn line_px(&self) -> f64 {
        self.size * self.line_height.unwrap_or(1.2)
    }
}

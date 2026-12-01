//! The panel's plain sums: which folders are round a layer, what a number reads as, and what a control's target is. No drawing.

use fl_doc::tl::blend::Target;
use serde_json::Value;

/// A layer or a folder, owned (a control remembers it until the drawing is done).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tgt {
    Layer(String),
    Folder(String),
    /// The shapes picked right now (their changes go through `shapes::run`, never through `as_target`).
    Shapes,
}

impl Tgt {
    pub fn as_target(&self) -> Target<'_> {
        match self {
            Tgt::Layer(id) => Target::Layer(id),
            Tgt::Folder(id) => Target::Folder(id),
            // Not a layer or a folder: the panel does a shapes change itself before it asks for this.
            Tgt::Shapes => Target::Layer(""),
        }
    }
}

/// The folders round a layer, the nearest first, as (id, name). Walks up through folders in folders, and stops at a loop.
pub fn around(folders: &Value, from: Option<&str>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut at = from.map(str::to_string);
    while let Some(id) = at {
        if out.iter().any(|o| o.0 == id) {
            break;
        }
        let Some(f) = folders.get(&id) else { break };
        out.push((id.clone(), f.get("name").and_then(Value::as_str).unwrap_or("Folder").to_string()));
        at = f.get("parent").and_then(Value::as_str).map(str::to_string);
    }
    out
}

/// A setting as the panel shows it: a number with its unit, to two places when the step is finer than 1 ("1.5px"), else whole ("20%").
pub fn shown_value(n: f64, step: f64, unit: &str) -> String {
    let body = if step < 1.0 {
        let t = format!("{:.2}", n);
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        format!("{}", n.round() as i64)
    };
    format!("{body}{unit}")
}

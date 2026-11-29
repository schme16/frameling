//! `src/text/onPathSettle.ts`: keeps words on a curve glued to the line they follow. After any change to a drawing,
//! text that names a source line gets its curve worked out again from that line, in the same undo step.

use fl_format::patch::{Patch, Seg};
use serde_json::Value;

use crate::draft::Draft;
use crate::on_path::{Curve, SAME_EPS, curve_in_text_space, curve_of_shape, same_curve, transform_matrix};
use crate::path;
use crate::store::SettleContext;

struct Job {
    drawing: String,
    /// Where the text is in the drawing's shapes.
    at: usize,
    curve: Value,
}

/// The drawings a change touched, each once, in the order the patches name them.
fn touched(patches: &[Patch]) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for p in patches {
        if let (Some(Seg::Key(a)), Some(Seg::Key(id))) = (p.path.first(), p.path.get(1)) {
            if a == "drawings" && !out.contains(&id.as_str()) {
                out.push(id);
            }
        }
    }
    out
}

/// `settlePathText`: the recipe that brings every followed curve up to date, or None when nothing has drifted.
pub fn settle_path_text(doc: &Value, ctx: &SettleContext) -> Option<Box<dyn FnOnce(&mut Draft)>> {
    let ids = touched(ctx.patches);
    let mut jobs: Vec<Job> = Vec::new();
    for id in ids {
        let Some(d) = doc.get("drawings").and_then(|d| d.get(id)) else { continue };
        if d.get("kind").and_then(Value::as_str) != Some("vector") {
            continue;
        }
        let shapes = d.get("shapes").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        for (at, s) in shapes.iter().enumerate() {
            if s.get("type").and_then(Value::as_str) != Some("text") {
                continue;
            }
            let Some(on) = s.get("onPath").filter(|o| o.is_object()) else { continue };
            let Some(source) = on.get("source").and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
            let src = shapes.iter().find(|x| x.get("id").and_then(Value::as_str) == Some(source));
            // A source that is gone, or has no line left, leaves the words on the curve they last had.
            let Some(stage) = src.and_then(curve_of_shape) else { continue };
            let next = curve_in_text_space(&stage, &transform_matrix(s.get("transform").unwrap_or(&Value::Null), (0.0, 0.0)));
            let was = on.get("curve").map(Curve::from_value).unwrap_or(Curve { closed: None, pts: Vec::new() });
            if !same_curve(&next, &was, SAME_EPS) {
                jobs.push(Job { drawing: id.to_string(), at, curve: next.to_value() });
            }
        }
    }
    if jobs.is_empty() {
        return None;
    }
    Some(Box::new(move |d: &mut Draft| {
        for j in jobs {
            if let Some(Value::Object(on)) = d.at(&path!["drawings", j.drawing.as_str(), "shapes", j.at, "onPath"]) {
                on.insert("curve".into(), j.curve);
            }
        }
    }))
}

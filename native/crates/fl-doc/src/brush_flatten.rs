//! "Turn brush lines into plain shapes" (`flattenBrushLines` in `src/brushes/own.ts`): the picked lines drawn with a chalk, stamp, nib, bristle or
//! drawing-along-the-line tip become the ordinary shapes they are drawn as, so they no longer follow the brush or its settings. The shapes
//! themselves are `fl_geom::tips::stroke_parts`, held to today's by the tip goldens.

use crate::jv::{list, s};
use fl_format::types::BrushSettings;
use serde_json::Value;
use std::collections::HashSet;

/// The shapes with each picked tipped line swapped for its parts, and how many lines were swapped. None when nothing was.
pub fn flatten_brush_lines(shapes: &[Value], picked: &HashSet<String>) -> Option<(Vec<Value>, usize)> {
    let outline_of = |st: &fl_format::types::StrokeShape, b: &BrushSettings| fl_geom::outline::compute_outline_with(st, b, false);
    let mut out: Vec<Value> = Vec::new();
    let mut count = 0;
    for sh in shapes {
        let tipped = s(sh, "type") == Some("stroke") && sh.get("brush").and_then(|b| b.get("tip")).is_some_and(|t| crate::jv::truthy(Some(t)));
        let parts = if tipped && picked.contains(s(sh, "id").unwrap_or("")) { crate::shape_geom::typed_stroke(sh).and_then(|t| fl_geom::tips::stroke_parts(&t, &outline_of)) } else { None };
        match parts {
            Some(p) => {
                out.extend(p.iter().map(|x| serde_json::to_value(x).unwrap_or(Value::Null)));
                count += 1;
            }
            None => out.push(sh.clone()),
        }
    }
    (count > 0).then_some((out, count))
}

/// The shapes of a vector drawing, for the callers that start from the drawing.
pub fn shapes_of(drawing: &Value) -> &[Value] {
    list(drawing, "shapes")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn stroke(id: &str, tip: Option<Value>) -> Value {
        let mut brush = json!({"size": 12, "thinning": 0, "smoothing": 0, "streamline": 0, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true});
        if let Some(t) = tip {
            brush["tip"] = t;
        }
        json!({"id": id, "type": "stroke", "points": [{"x": 10, "y": 10, "p": 0.5}, {"x": 60, "y": 20, "p": 0.5}, {"x": 110, "y": 12, "p": 0.5}], "color": "#000000", "opacity": 1, "brush": brush})
    }

    #[test]
    fn only_picked_tipped_lines_are_swapped_and_the_rest_stay_as_they_were() {
        let chalk = json!({"kind": "stamp", "shape": "dot", "spacing": 1, "jitter": 0, "scatter": 0, "angle": "fixed"});
        let shapes = vec![stroke("a", Some(chalk.clone())), stroke("b", Some(chalk)), stroke("c", None)];
        let picked: HashSet<String> = ["a".to_string(), "c".to_string()].into();
        let (out, count) = flatten_brush_lines(&shapes, &picked).expect("a is swapped");
        assert_eq!(count, 1);
        assert!(out.len() > 3, "the dots of line a stand in its place");
        assert!(out.iter().any(|x| x["id"] == "b" && x["brush"]["tip"].is_object()), "b was not picked");
        assert!(out.iter().any(|x| x["id"] == "c"), "c is a plain line");
        assert!(!out.iter().any(|x| x["id"] == "a"));
        assert_eq!(flatten_brush_lines(&shapes, &HashSet::new()), None);
        assert_eq!(flatten_brush_lines(&[stroke("c", None)], &["c".to_string()].into()), None);
    }
}

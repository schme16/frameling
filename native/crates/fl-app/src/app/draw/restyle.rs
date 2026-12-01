//! Choosing a dash, an arrow head or a width along the line puts it on the picked shapes too (`src/tools/lineStyle.ts`): one undo step, on
//! the outlines of the shapes that have one. The tool options panel sends the choice (`StyleReq`) after it sets the setting for the next
//! shapes; the drawing tools do it on their next frame, like any command.

use super::pending::Then;
use super::{Cx, Draw};
use fl_doc::jv::s;
use fl_format::types::{ArrowHead, PathStroke};
use fl_geom::line_style::{apply_patch, dash_patch, width_patch, DashKind, Edit, StylePatch, WidthKind};
use serde_json::Value;
use std::collections::HashSet;

/// What was chosen in the options.
#[derive(Clone, Debug, PartialEq)]
pub enum StyleReq {
    /// A dash word: solid, dashed, dotted, dashdot.
    Dash(String),
    /// A width word: even, swell, pinch, taper, taperStart, brush.
    Width(String),
    /// An arrow head word (or none) for the start or the end.
    Arrow { start: bool, head: String },
}

fn head_of(word: &str) -> Option<ArrowHead> {
    match word {
        "triangle" => Some(ArrowHead::Triangle),
        "open" => Some(ArrowHead::Open),
        "dot" => Some(ArrowHead::Dot),
        "bar" => Some(ArrowHead::Bar),
        _ => None,
    }
}

impl StyleReq {
    /// The undo step's name and the change, or None for a word nobody knows.
    fn plan(&self) -> Option<(String, StylePatch)> {
        match self {
            StyleReq::Dash(w) => {
                let k = DashKind::from_key(w)?;
                let label = if k == DashKind::Solid { "Make the line solid".to_string() } else { format!("Make the line {}", k.label().to_lowercase()) };
                Some((label, dash_patch(k)))
            }
            StyleReq::Width(w) => Some(("Change the width along the line".into(), width_patch(WidthKind::from_key(w)?))),
            StyleReq::Arrow { start, head } => {
                let edit = match head_of(head) {
                    Some(h) => Edit::Set(h),
                    None => Edit::Remove,
                };
                let label = if head == "none" { "Take off the arrow head" } else { "Add an arrow head" };
                let patch = if *start { StylePatch { arrow_start: edit, ..Default::default() } } else { StylePatch { arrow_end: edit, ..Default::default() } };
                Some((label.into(), patch))
            }
        }
    }
}

/// The picked shapes with the change on their outlines, how many changed and how many had no outline to change (`restyleShapes`).
pub fn restyle(shapes: &[Value], ids: &HashSet<String>, patch: &StylePatch) -> (Vec<Value>, usize, usize) {
    let (mut changed, mut skipped) = (0, 0);
    let out = shapes
        .iter()
        .map(|v| {
            if !ids.contains(s(v, "id").unwrap_or("")) {
                return v.clone();
            }
            let Some(st) = (s(v, "type") == Some("path")).then(|| v.get("stroke").filter(|x| fl_doc::jv::truthy(Some(x)))).flatten() else {
                skipped += 1;
                return v.clone();
            };
            let Ok(old) = serde_json::from_value::<PathStroke>(st.clone()) else {
                skipped += 1;
                return v.clone();
            };
            let next = apply_patch(&old, patch);
            if next == old {
                return v.clone();
            }
            changed += 1;
            let mut out = v.clone();
            out["stroke"] = serde_json::to_value(&next).unwrap_or(Value::Null);
            out
        })
        .collect();
    (out, changed, skipped)
}

impl Draw {
    /// Puts a choice on the picked shapes, in one undo step. Nothing picked does nothing; picked shapes with no outline say so.
    pub fn style_selected(&mut self, cx: &mut Cx, req: &StyleReq) {
        let picked = self.selected_now(cx.store);
        if picked.is_empty() {
            return;
        }
        let Some((label, patch)) = req.plan() else { return };
        let ids: HashSet<String> = picked.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        let (_, changed, skipped) = restyle(&super::active_shapes(cx.store), &ids, &patch);
        if changed == 0 {
            if skipped > 0 {
                self.says.push("Those have no outline to change. Pick a shape with an outline, or a line.".into());
            }
            return;
        }
        self.change_with(cx, &label, None, Then::Nothing, move |shapes| {
            let (next, ..) = restyle(shapes, &ids, &patch);
            *shapes = next;
        });
    }
}

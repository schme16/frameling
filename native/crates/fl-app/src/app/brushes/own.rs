//! Brushes you build from your own drawing (`src/brushes/own.ts`): one that goes along the line, and the edged one with a drawing for the sides,
//! the two ends and the two kinds of corner. Each takes the selection as its drawing, turned into one silhouette by `vector_stamp_from`
//! (held to today's TypeScript in `goldens/pixelrest3/stamps.json.gz`).

use super::Library;
use crate::app::ask::{Action, Kind, ToastOpts};
use crate::app::draw::shapes::with_env;
use fl_doc::choices::AskOpts;
use fl_doc::jv::{list, s};
use fl_geom::merge::item;
use fl_geom::stamp_from::vector_stamp_from;
use fl_geom::tip::default_tip;
use fl_geom::tip_ribbon::tile_of;
use serde_json::{json, Value};
use std::rc::Rc;

/// The parts of an edged brush you can fill from a selection, in the order the options list them: id, label and what it is.
pub const EDGED_SLOTS: [(&str, &str, &str); 5] = [
    ("sides", "Sides", "The middle part, repeated along the line."),
    ("start", "Start", "The drawing at the start of the line."),
    ("end", "End", "The drawing at the end of the line."),
    ("inner", "Inside corner", "At a corner where the line turns towards the top of the drawing."),
    ("outer", "Outside corner", "At a corner where the line turns away from the top of the drawing."),
];

/// The selection as a drawing to lay along a line, or why it can't be.
pub struct Made {
    pub rings: Vec<Vec<f64>>,
    pub height: f64,
    pub skipped: usize,
}

/// True when the drawing is wider than tall by a lot: a ribbon, which almost always wants to stretch.
pub fn looks_like_ribbon(rings: &[Vec<f64>]) -> bool {
    tile_of(Some(rings)).is_some_and(|t| (t.x1 - t.x0) / t.h >= 5.0)
}

/// The brush's size for a drawing this tall.
pub fn size_for(height: f64) -> f64 {
    fl_pen::js_round(height).clamp(4.0, 160.0)
}

impl Library {
    pub fn refuse_words(&self, m: &str) -> bool {
        self.refuse(m)
    }

    fn refuse(&self, m: &str) -> bool {
        self.asks.toast(m, ToastOpts { kind: Some(Kind::Warn), ..Default::default() });
        false
    }

    /// What is selected on the drawing in use, as shapes, when the layer in use is a drawing layer.
    fn selected_shapes(&self, none_selected: &'static str) -> Result<Vec<fl_geom::merge::Item>, &'static str> {
        let st = self.store.try_borrow().map_err(|_| "Try that again in a moment.")?;
        picked_shapes(&st, none_selected)
    }

    fn drawing_from_selection(&self) -> Result<Made, String> {
        let picked = self.selected_shapes("Select the shapes you want to use first (the Select tool, V), then make the brush.").map_err(String::from)?;
        let nothing = || "There is nothing in that selection to make a brush from. Text and symbols can't be used, and it needs some height and length.".to_string();
        let r = with_env(|env| vector_stamp_from(&picked, true, env)).ok_or_else(nothing)?;
        let tile = tile_of(Some(&r.rings)).ok_or_else(nothing)?;
        let height = tile.h * r.side;
        Ok(Made { rings: r.rings, height, skipped: r.skipped })
    }

    /// Puts a brush in hand and says so, with a way to take it back.
    fn say_made(self: &Rc<Self>, words: String, before: Value) {
        let me = self.clone();
        self.asks.toast(&words, ToastOpts { kind: Some(Kind::Success), action: Some(Action::new("Undo", move || me.set_ui_brush(&before))), ..Default::default() });
    }

    /// `brush.fromSelection` on a drawing layer: the picked shapes become a stamp brush, with an Undo. False when it could not be made.
    pub fn make_stamp(self: &Rc<Self>) -> bool {
        let before = self.ui_brush();
        let made = match self.store.try_borrow() {
            Ok(st) => stamp_brush_from(&st, &before),
            Err(_) => Err("Try that again in a moment.".to_string()),
        };
        match made {
            Ok((b, words)) => {
                self.set_ui_brush(&b);
                self.say_made(words, before);
                true
            }
            Err(why) => self.refuse(&why),
        }
    }

    /// `brush.makeAlong`: the selection as one drawing that stretches or repeats down every line you draw. False when it could not be made.
    pub fn make_along(self: &Rc<Self>) -> bool {
        let made = match self.drawing_from_selection() {
            Ok(m) => m,
            Err(why) => return self.refuse(&why),
        };
        let before = self.ui_brush();
        let me = self.clone();
        let matters = !looks_like_ribbon(&made.rings);
        let made = Rc::new(made);
        let apply = move |answer: &str| {
            let fit = if answer == "repeat" { "repeat" } else { "stretch" };
            let mut b = me.ui_brush();
            let mut tip = serde_json::to_value(default_tip(&<fl_format::types::TipKind as std::str::FromStr>::from_str("along").unwrap_or_else(|e| match e {}))).unwrap_or(Value::Null);
            tip["custom"] = json!(made.rings);
            tip["fit"] = json!(fit);
            b["size"] = json!(size_for(made.height));
            b["thinning"] = json!(0);
            b["tip"] = tip;
            me.set_ui_brush(&b);
            let left = if made.skipped > 0 { format!(" {} could not be used.", made.skipped) } else { String::new() };
            me.say_made(format!("Made a brush from your selection. Draw a line and your drawing goes {} it.{left}", if fit == "repeat" { "along" } else { "down" }), before.clone());
        };
        let _ = self.choices.with_choice("brush.alongFit", apply, &AskOpts { matters: Some(matters), ..Default::default() });
        true
    }

    /// The edged brush now in use, if there is one.
    fn current_edged(&self) -> Option<Value> {
        let b = self.ui_brush();
        (b["tip"]["kind"] == "edged").then(|| b["tip"].clone())
    }

    /// `brush.edged.*`: sets one part of the edged brush from the selection. The sides come first: they start the brush.
    pub fn set_edged_piece(self: &Rc<Self>, slot: &str) -> bool {
        let cur = self.current_edged();
        if slot != "sides" && cur.is_none() {
            return self.refuse("Start with the sides: select the middle part of your drawing and choose \"Edged brush: sides from the selection\".");
        }
        let made = match self.drawing_from_selection() {
            Ok(m) => m,
            Err(why) => return self.refuse(&why),
        };
        let before = self.ui_brush();
        let mut b = before.clone();
        if slot == "sides" {
            let mut tip = serde_json::to_value(default_tip(&<fl_format::types::TipKind as std::str::FromStr>::from_str("edged").unwrap_or_else(|e| match e {}))).unwrap_or(Value::Null);
            tip["custom"] = json!(made.rings);
            if let Some(keep) = cur.as_ref().and_then(|c| c.get("pieces")).filter(|p| !p.is_null()) {
                tip["pieces"] = keep.clone();
            }
            b["size"] = json!(size_for(made.height));
            b["thinning"] = json!(0);
            b["tip"] = tip;
        } else if let Some(t) = b.get_mut("tip").filter(|t| t["kind"] == "edged") {
            if !t["pieces"].is_object() {
                t["pieces"] = json!({});
            }
            t["pieces"][slot] = json!(made.rings);
        }
        self.set_ui_brush(&b);
        let label = EDGED_SLOTS.iter().find(|p| p.0 == slot).map_or("part", |p| p.1).to_lowercase();
        self.say_made(format!("Used your selection for the {label}. Draw a line to see it."), before);
        true
    }
}

/// The shapes picked on the drawing in use, or the plain words for why there are none. `none_selected` is what it says when nothing is picked.
pub fn picked_shapes(st: &fl_doc::store::Store, none_selected: &'static str) -> Result<Vec<fl_geom::merge::Item>, &'static str> {
    let doc = st.doc();
    let active = st.ui().active_layer_id.as_deref();
    let (li, _) = crate::app::draw::edit::active_layer(doc, active);
    let layer_kind = li.and_then(|i| list(doc, "layers").get(i)).and_then(|l| s(l, "kind"));
    if layer_kind != Some("vector") {
        return Err("Select a drawing on a drawing layer first (the Select tool, V).");
    }
    let ids: std::collections::HashSet<&str> = st.ui().selection.iter().map(String::as_str).collect();
    let drawing = crate::app::draw::edit::active_drawing(doc, active, st.ui().frame);
    let picked: Vec<fl_geom::merge::Item> = drawing
        .as_deref()
        .filter(|d| s(d, "kind") == Some("vector"))
        .map(|d| list(d, "shapes").iter().filter(|x| s(x, "id").is_some_and(|id| ids.contains(id))).filter_map(|x| serde_json::from_value(x.clone()).ok()).map(item).collect())
        .unwrap_or_default();
    if picked.is_empty() {
        return Err(none_selected);
    }
    Ok(picked)
}

/// `makeVectorBrush`: the brush the shapes picked on a drawing layer make, as the brush after and what to say. A stamp of that drawing as big as it was
/// (4 to 120), spaced out a little, with a touch of wobble and scatter; Err is the plain words for why not.
pub fn stamp_brush_from(st: &fl_doc::store::Store, before: &Value) -> Result<(Value, String), String> {
    let picked = picked_shapes(st, "Select the shapes you want to stamp first (the Select tool, V), then make the brush.").map_err(String::from)?;
    let r = with_env(|env| vector_stamp_from(&picked, false, env)).ok_or_else(|| "There is nothing in that selection to make a brush from. Text and symbols can't be stamps.".to_string())?;
    let mut tip = serde_json::to_value(default_tip(&<fl_format::types::TipKind as std::str::FromStr>::from_str("stamp").unwrap_or_else(|e| match e {}))).unwrap_or(Value::Null);
    tip["shape"] = json!("custom");
    tip["custom"] = json!(r.rings);
    tip["angle"] = json!("upright");
    tip["spacing"] = json!(1.25);
    tip["jitter"] = json!(0.15);
    tip["scatter"] = json!(0.1);
    let mut b = before.clone();
    b["size"] = json!(fl_pen::js_round(r.side).clamp(4.0, 120.0));
    b["thinning"] = json!(0);
    b["tip"] = tip;
    let left = if r.skipped > 0 { format!(" {} could not be used.", r.skipped) } else { String::new() };
    Ok((b, format!("Made a brush from your selection. Draw to stamp it along a line.{left}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_thin_drawing_is_a_ribbon_and_a_round_one_is_not() {
        let ribbon = vec![vec![-0.5, -0.05, 0.5, -0.05, 0.5, 0.05, -0.5, 0.05]];
        let blob = vec![vec![-0.5, -0.4, 0.5, -0.4, 0.5, 0.4, -0.5, 0.4]];
        assert!(looks_like_ribbon(&ribbon));
        assert!(!looks_like_ribbon(&blob));
        assert!(!looks_like_ribbon(&[]));
    }

    #[test]
    fn the_brush_is_as_big_as_the_drawing_but_never_tiny_or_huge() {
        assert_eq!((size_for(1.0), size_for(24.4), size_for(24.5), size_for(900.0)), (4.0, 24.0, 25.0, 160.0));
    }

    #[test]
    fn the_edged_brush_has_five_parts_and_the_sides_come_first() {
        let ids: Vec<&str> = EDGED_SLOTS.iter().map(|s| s.0).collect();
        assert_eq!(ids, ["sides", "start", "end", "inner", "outer"]);
    }

    fn near(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9,
            (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| near(p, q)),
            _ => a == b,
        }
    }

    /// A brush made from picked shapes is what today's makes (`goldens/pixelgaps/brush-from-shapes.json.gz`, from `makeBrushFromSelection`).
    #[test]
    fn a_brush_from_picked_shapes_is_what_todays_makes() {
        use std::io::Read;
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelgaps/brush-from-shapes.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).expect("the golden is there")).read_to_string(&mut text).unwrap();
        let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
        assert!(cases.len() >= 8);
        let mut made = 0;
        for (n, c) in cases.iter().enumerate() {
            let shapes = c["shapes"].as_array().unwrap();
            let doc = json!({"format": "frameling", "version": 5, "id": "d1", "name": "t", "width": 400, "height": 300, "fps": 12, "length": 1, "background": "#ffffff",
                "layers": [{"id": "v1", "name": "Shapes", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "dv"}]}],
                "drawings": {"dv": {"id": "dv", "kind": "vector", "shapes": shapes}}, "clips": [], "markers": [], "swatches": []});
            let mut st = fl_doc::store::Store::new(doc);
            let sel: Vec<String> = c["selection"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
            st.set_ui_with(|ui| {
                ui.selection = sel;
                ui.brush.size = 9.0;
                ui.brush.thinning = 0.6;
            });
            let before = serde_json::to_value(&st.ui().brush).unwrap();
            let got = stamp_brush_from(&st, &before);
            let want = &c["toast"];
            match got {
                Ok((b, words)) => {
                    made += 1;
                    assert!(c["ok"].as_bool().unwrap(), "case {n}: made when today's refuses");
                    assert_eq!(want["kind"], "success", "case {n}");
                    assert_eq!(&words, want["message"].as_str().unwrap(), "case {n}: words");
                    let w = &c["brush"];
                    assert_eq!(b["size"].as_f64(), w["size"].as_f64(), "case {n}: size");
                    assert_eq!(b["thinning"].as_f64(), w["thinning"].as_f64(), "case {n}: thinning");
                    for (k, v) in w["tip"].as_object().unwrap() {
                        assert!(near(&b["tip"][k], v), "case {n}: tip {k}: {} vs {v}", b["tip"][k]);
                    }
                }
                Err(words) => {
                    assert!(!c["ok"].as_bool().unwrap(), "case {n}: refused when today's makes one: {words}");
                    assert_eq!(want["kind"], "warn", "case {n}");
                    assert_eq!(&words, want["message"].as_str().unwrap(), "case {n}: words");
                }
            }
        }
        assert!(made >= 4);
    }
}

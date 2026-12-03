//! The symbol and in-between actions that need no screen (`src/symbols/ops.ts`): remove in-betweens, change their easing, change and
//! swap the picked symbols, open a symbol and back out of it, delete the unused ones. (Making a symbol from a layer's drawings is
//! `ops.rs` and `symbols_make.rs`.) Each is one undo step with today's label and
//! the friendly sentence for why it can't; what the person should see afterwards (the playhead, the picked symbol) is set on the
//! store's own view state, as `make_tween` does.

use serde_json::{json, Value};

use super::ops::Ops;
use super::symbols_make::{TweenKind, HINT_LOCKED};
use crate::doc::{cel_at, find_layer};
use crate::jv::{f, has, list, s, s_or_empty};
use crate::shape_kinds::ShapeKinds;
use crate::store::UiPatch;
use crate::symbols::{is_instance, symbol_content, symbol_frame};

pub const NO_TWEEN_HERE: &str = "There are no in-betweens here to remove.";
pub const PICK_A_TWEEN: &str = "Pick a frame with in-betweens first.";
pub const SELECT_A_SYMBOL: &str = "Select a symbol on the canvas first (or double-click it).";
pub const SYMBOL_MISSING: &str = "That symbol is missing, so there's nothing to edit.";
pub const LONGER_LINE: &str = "Draw a longer line for it to follow.";
pub const SELECT_A_LINE: &str = "Select a line you drew (with the Select tool), then use it as the path.";
pub const ALREADY_INSIDE: &str = "You're already inside that symbol.";

/// The key whose in-betweens cover the playhead on the active layer (it may not have any yet): the layer id, the cel id, whether it
/// is tweened, and whether the layer is locked.
pub struct TweenKey {
    pub layer_id: String,
    pub cel_id: String,
    pub start: f64,
    pub tweened: bool,
    pub locked: bool,
}

/// `currentKey`'s drawing: the vector drawing on the active layer at the playhead, and whether the layer is locked.
pub fn current_vector_key(store: &crate::store::Store) -> Option<(String, bool)> {
    let (doc, ui) = (store.doc(), store.ui());
    let l = find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| crate::doc::layers(doc).last())?;
    let ci = cel_at(l, ui.frame)?;
    let id = s_or_empty(&list(l, "cels")[ci], "drawingId");
    fl_format::packed::drawing(doc, id).filter(|d| s(d, "kind") == Some("vector")).map(|_| (id.to_string(), has(l, "locked")))
}

/// `selectedInstances`: the picked symbols on the active drawing, by id.
pub fn selected_instances(store: &crate::store::Store) -> Vec<String> {
    let Some((did, _)) = current_vector_key(store) else { return Vec::new() };
    let sel = &store.ui().selection;
    list(fl_format::packed::drawing(store.doc(), did.as_str()).as_deref().unwrap_or(&Value::Null), "shapes").iter().filter(|x| is_instance(x) && sel.iter().any(|i| Some(i.as_str()) == s(x, "id"))).map(|x| s_or_empty(x, "id").to_string()).collect()
}

impl<'a> Ops<'a> {
    /// `currentTweenKey`.
    pub fn current_tween_key(&self) -> Option<TweenKey> {
        let (doc, ui) = (self.store.doc(), self.store.ui());
        let l = find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| crate::doc::layers(doc).last())?;
        let ci = cel_at(l, ui.frame)?;
        let c = &list(l, "cels")[ci];
        Some(TweenKey { layer_id: s_or_empty(l, "id").to_string(), cel_id: s_or_empty(c, "id").to_string(), start: f(c, "start"), tweened: c.get("tween").is_some_and(|t| !t.is_null()), locked: has(l, "locked") })
    }

    /// `plainKeyHere`: the key at the playhead holds plain shapes (no symbols), where moving and morphing both make sense.
    pub fn plain_key_here(&self) -> bool {
        let (doc, ui) = (self.store.doc(), self.store.ui());
        let Some(l) = find_layer(doc, ui.active_layer_id.as_deref()).filter(|l| s(l, "kind") == Some("vector")) else { return false };
        let Some(ci) = cel_at(l, ui.frame) else { return false };
        let Some(d) = fl_format::packed::drawing(doc, s_or_empty(&list(l, "cels")[ci], "drawingId")) else { return false };
        let d = &*d;
        s(d, "kind") == Some("vector") && !list(d, "shapes").is_empty() && !list(d, "shapes").iter().any(is_instance)
    }

    /// `removeTween`.
    pub fn remove_tween(&mut self, layer_id: Option<&str>, frame: Option<f64>) -> Result<(), String> {
        let (li, ci) = {
            let (doc, ui) = (self.store.doc(), self.store.ui());
            let id = layer_id.map(str::to_string).or_else(|| ui.active_layer_id.clone());
            let layers = list(doc, "layers");
            let li = layers.iter().position(|l| Some(s_or_empty(l, "id")) == id.as_deref()).ok_or(NO_TWEEN_HERE)?;
            let ci = cel_at(&layers[li], frame.unwrap_or(ui.frame)).ok_or(NO_TWEEN_HERE)?;
            if !list(&layers[li], "cels")[ci].get("tween").is_some_and(|t| !t.is_null()) {
                return Err(NO_TWEEN_HERE.into());
            }
            if has(&layers[li], "locked") {
                return Err(HINT_LOCKED.into());
            }
            (li, ci)
        };
        self.plain("Remove in-betweens", None, move |d, _| {
            d.put_key(&crate::path!["layers", li, "cels", ci], "tween", None);
        });
        Ok(())
    }

    /// `updateTween`: changes the in-betweens on the key at the playhead, making them first if there are none (`morph_if_plain` is the
    /// remembered answer to "move it or morph it" for a plain drawing).
    pub fn update_tween(&mut self, kinds: &ShapeKinds, label: &str, coalesce: Option<&str>, morph_if_plain: bool, change: impl FnOnce(&mut Value)) -> Result<(), String> {
        let k = self.current_tween_key().ok_or(PICK_A_TWEEN)?;
        if k.locked {
            return Err(HINT_LOCKED.into());
        }
        if !k.tweened {
            let kind = if self.plain_key_here() && morph_if_plain { TweenKind::Shape } else { TweenKind::Classic };
            if let Err(why) = self.make_tween(kinds, Some(&k.layer_id), Some(k.start), kind) {
                if !why.is_empty() {
                    return Err(why);
                }
            }
            self.store.set_ui(UiPatch { frame: Some(k.start), ..Default::default() });
        }
        let Some(again) = self.current_tween_key().filter(|a| a.tweened) else { return Ok(()) };
        let (li, ci) = {
            let layers = list(self.store.doc(), "layers");
            let li = layers.iter().position(|l| s(l, "id") == Some(again.layer_id.as_str())).ok_or(PICK_A_TWEEN)?;
            let ci = list(&layers[li], "cels").iter().position(|c| s(c, "id") == Some(again.cel_id.as_str())).ok_or(PICK_A_TWEEN)?;
            (li, ci)
        };
        self.plain(label, coalesce.map(str::to_string), move |d, _| {
            if let Some(t) = d.at(&crate::path!["layers", li, "cels", ci, "tween"]) {
                change(t);
            }
        });
        Ok(())
    }

    /// The selected symbols on the active drawing, by id.
    pub fn selected_instances(&self) -> Vec<String> {
        selected_instances(self.store)
    }

    /// `updateInstances`: changes the selected symbols (or the one with `id`) on the active drawing, as one undo step.
    pub fn update_instances(&mut self, label: &str, coalesce: Option<String>, id: Option<&str>, mut change: impl FnMut(&mut Value)) -> Result<(), String> {
        let ids: Vec<String> = match id {
            Some(i) => vec![i.to_string()],
            None => self.selected_instances(),
        };
        let Some((did, locked)) = current_vector_key(self.store).filter(|_| !ids.is_empty()) else { return Err("Select a symbol on the canvas first.".into()) };
        if locked {
            return Err(HINT_LOCKED.into());
        }
        let at: Vec<usize> = list(fl_format::packed::drawing(self.store.doc(), did.as_str()).as_deref().unwrap_or(&Value::Null), "shapes").iter().enumerate().filter(|(_, x)| is_instance(x) && ids.iter().any(|i| Some(i.as_str()) == s(x, "id"))).map(|(i, _)| i).collect();
        self.plain(label, coalesce, |d, _| {
            for i in at {
                if let Some(sh) = d.at(&crate::path!["drawings", did.as_str(), "shapes", i]) {
                    change(sh);
                }
            }
        });
        Ok(())
    }

    /// `wouldNestInItself`: putting this symbol here would put a symbol inside itself (it is open, or holds one that is).
    pub fn would_nest_in_itself(&self, symbol_id: &str) -> bool {
        let doc = self.store.doc();
        let open: Vec<&str> = list(doc, "editing").iter().filter_map(|fr| s(fr, "symbolId")).collect();
        if open.is_empty() {
            return false;
        }
        if open.contains(&symbol_id) {
            return true;
        }
        let mut inside = Vec::new();
        crate::symbols::symbols_inside(doc, symbol_id, &mut inside);
        inside.iter().any(|i| open.contains(&i.as_str()))
    }

    /// `swapSymbol`: another symbol in the selected symbols' place, keeping where they are.
    pub fn swap_symbol(&mut self, to: &str) -> Result<(), String> {
        let Some(name) = self.store.doc()["symbols"].get(to).filter(|d| !d.is_null()).map(|d| s_or_empty(d, "name").to_string()) else { return Ok(()) };
        if self.would_nest_in_itself(to) {
            return Err("A symbol can't go inside itself.".into());
        }
        self.update_instances(&format!("Swap to \"{name}\""), None, None, |sh| sh["symbolId"] = Value::String(to.to_string()))
    }

    /// `resetTransform`: the selected symbols back to their plain size and angle (where they are stays).
    pub fn reset_transform(&mut self) -> Result<(), String> {
        self.update_instances("Reset size and angle", None, None, |sh| {
            let t = &sh["transform"];
            let (x, y) = (t.get("x").and_then(Value::as_f64).unwrap_or(0.0), t.get("y").and_then(Value::as_f64).unwrap_or(0.0));
            sh["transform"] = crate::symbols::identity_transform(x, y);
        })
    }

    /// `setEase`: the easing of the in-betweens here, for the whole span.
    pub fn set_ease(&mut self, kinds: &ShapeKinds, ease: Value, morph_if_plain: bool, coalesce: Option<&str>) -> Result<(), String> {
        let label = format!("Easing: {}", crate::ease::ease_label(&ease));
        self.update_tween(kinds, &label, coalesce, morph_if_plain, move |t| {
            if let Value::Object(o) = t {
                o.insert("ease".into(), ease);
                // A picked easing is for the whole span, not for what was left of an older curve.
                o.shift_remove("slice");
            }
        })
    }

    /// `setMotionPath`: makes the in-betweens at the playhead follow this line.
    pub fn set_motion_path(&mut self, kinds: &ShapeKinds, morph_if_plain: bool, points: Vec<Value>) -> Result<(), String> {
        if points.len() < 2 {
            return Err(LONGER_LINE.into());
        }
        self.update_tween(kinds, "Follow a path", None, morph_if_plain, move |t| {
            if let Value::Object(o) = t {
                let orient = o.get("path").and_then(|p| p.get("orient")).filter(|v| crate::jv::truthy(Some(v))).cloned().unwrap_or(Value::Bool(false));
                o.insert("path".into(), json!({"points": points, "orient": orient}));
                o.shift_remove("facing");
            }
        })
    }

    /// `clearMotionPath`: stop following the path.
    pub fn clear_motion_path(&mut self, kinds: &ShapeKinds, morph_if_plain: bool) -> Result<(), String> {
        self.update_tween(kinds, "Stop following the path", None, morph_if_plain, |t| {
            if let Value::Object(o) = t {
                o.shift_remove("path");
                o.shift_remove("facing");
            }
        })
    }

    /// `pathFromSelection`: uses the selected line on this drawing as the path (and takes the line out of the drawing).
    pub fn path_from_selection(&mut self, kinds: &ShapeKinds, morph_if_plain: bool) -> Result<(), String> {
        let found = current_vector_key(self.store).and_then(|(did, _)| {
            let sel = &self.store.ui().selection;
            let line = list(fl_format::packed::drawing(self.store.doc(), did.as_str()).as_deref().unwrap_or(&Value::Null), "shapes").iter().find(|x| sel.iter().any(|i| Some(i.as_str()) == s(x, "id")) && matches!(s(x, "type"), Some("stroke" | "path")))?.clone();
            Some((did, line))
        });
        let Some((did, line)) = found else { return Err(SELECT_A_LINE.into()) };
        let pts: Vec<Value> = if s(&line, "type") == Some("stroke") { simplify(list(&line, "points"), 1.0) } else { list(&line, "paths").first().map(|p| list(p, "points").to_vec()).unwrap_or_default() };
        // The line usually sits on the end key or a guide: take it out of the drawing it's in.
        let id = s_or_empty(&line, "id").to_string();
        self.plain("Use line as path", None, move |d, _| {
            if let Some(Value::Array(shapes)) = d.at(&crate::path!["drawings", &did, "shapes"]) {
                shapes.retain(|x| s(x, "id") != Some(id.as_str()));
            }
        });
        self.store.set_ui(UiPatch { selection: Some(Vec::new()), ..Default::default() });
        self.set_motion_path(kinds, morph_if_plain, pts)
    }

    /// `deleteUnused`: one symbol (only when nothing uses it) or, with no id, every unused one. Says how many went.
    pub fn delete_unused(&mut self, id: Option<&str>) -> usize {
        let mut n = 0;
        self.plain(if id.is_some() { "Delete symbol" } else { "Delete unused symbols" }, None, |d, _| n = crate::symbols::delete_unused_symbols(d.root(), id));
        n
    }

    /// `renameSymbol`: another name for a symbol (60 letters at the most; an empty name changes nothing).
    pub fn rename_symbol(&mut self, id: &str, name: &str) -> bool {
        let n: String = name.trim().chars().take(60).collect();
        if n.is_empty() || self.store.doc().get("symbols").and_then(|m| m.get(id)).is_none() {
            return false;
        }
        self.plain("Rename symbol", None, |d, _| {
            if let Some(Value::Object(sym)) = d.root().get_mut("symbols").and_then(|m| m.get_mut(id)) {
                sym.insert("name".into(), Value::String(n));
            }
        });
        true
    }

    /// `duplicateSymbolById`: a copy of a symbol that can be changed on its own (its layers and drawings are copies too). The new id.
    pub fn duplicate_symbol(&mut self, id: &str) -> Option<String> {
        let (layers, length, origin, name) = {
            let doc = self.store.doc();
            let c = symbol_content(doc, id)?;
            (c.layers.to_vec(), c.length, c.def.get("origin").cloned(), s_or_empty(c.def, "name").to_string())
        };
        let copy_id = crate::doc::uid("y");
        let mut made: Option<String> = None;
        self.plain("Duplicate symbol", None, |d, cx| {
            let root = d.root();
            let mut layers = layers;
            let mut map: std::collections::HashMap<String, String> = std::collections::HashMap::new();
            for l in layers.iter_mut() {
                l["id"] = Value::String(crate::doc::uid("l"));
                let Some(Value::Array(cels)) = l.get_mut("cels") else { continue };
                for cel in cels.iter_mut() {
                    cel["id"] = Value::String(crate::doc::uid("c"));
                    let did = s_or_empty(cel, "drawingId").to_string();
                    let nd = match map.get(&did) {
                        Some(nd) => nd.clone(),
                        None => {
                            let Some(src) = fl_format::packed::drawing(root, &did).map(|d| d.into_owned()) else { continue };
                            let nd = crate::doc::uid(if s(&src, "kind") == Some("pixel") { "p" } else { "v" });
                            let copy = crate::boards::copy_drawing_as(&src, &nd, &mut cx.copies);
                            if let Some(Value::Object(ds)) = root.get_mut("drawings") {
                                ds.insert(nd.clone(), copy);
                            }
                            map.insert(did, nd.clone());
                            nd
                        }
                    };
                    cel["drawingId"] = Value::String(nd);
                }
            }
            let new_name = crate::symbols::free_symbol_name(root, &format!("{name} copy"));
            let mut sym = serde_json::Map::new();
            sym.insert("id".into(), Value::String(copy_id.clone()));
            sym.insert("name".into(), Value::String(new_name));
            sym.insert("layers".into(), Value::Array(layers));
            sym.insert("length".into(), crate::jv::num(length));
            sym.insert("origin".into(), origin.unwrap_or(Value::Null));
            if let Some(Value::Object(m)) = root.get_mut("symbols") {
                m.insert(copy_id.clone(), Value::Object(sym));
            }
            made = Some(copy_id.clone());
        });
        made
    }

    /// `open`: opens a symbol for editing in place (`at` is where it sits: the instance and its matrix, or just the identity).
    /// Says what to tell the person if the drawing sits off the stage.
    fn open_symbol(&mut self, kinds: &ShapeKinds, symbol_id: &str, instance_id: Option<&str>, matrix: [f64; 6], local_frame: f64) -> Result<Option<String>, String> {
        let (ui_frame, ui_layer, name) = {
            let (doc, ui) = (self.store.doc(), self.store.ui());
            if list(doc, "editing").iter().any(|fr| s(fr, "symbolId") == Some(symbol_id)) {
                return Err(ALREADY_INSIDE.into());
            }
            if let Some(note) = crate::variations::shared_edit_note(doc, "symbols") {
                return Err(note.into());
            }
            (ui.frame, ui.active_layer_id.clone(), doc["symbols"].get(symbol_id).and_then(|d| s(d, "name")).unwrap_or("symbol").to_string())
        };
        let mut at = json!({"matrix": matrix, "frame": ui_frame, "activeLayerId": ui_layer});
        if let Some(i) = instance_id {
            at["instanceId"] = json!(i);
        }
        let mut ok = false;
        self.plain(&format!("Edit \"{name}\""), None, |d, _| ok = crate::symbols::enter_symbol(d.root(), symbol_id, &at));
        if !ok {
            return Ok(None);
        }
        let (frame, layer) = {
            let doc = self.store.doc();
            (local_frame.min(f(doc, "length") - 1.0), crate::doc::layers(doc).last().map(|l| s_or_empty(l, "id").to_string()))
        };
        self.store.set_ui(UiPatch { frame: Some(frame), active_layer_id: Some(layer), selection: Some(Vec::new()), playing: Some(false), ..Default::default() });
        // Inside a symbol you draw in its own space, which only shows where it overlaps the stage.
        let doc = self.store.doc();
        let off = crate::shape_geom::symbol_bounds(doc, kinds, symbol_id).is_some_and(|b| b.x + b.w < 0.0 || b.y + b.h < 0.0 || b.x > f(doc, "width") || b.y > f(doc, "height"));
        Ok(off.then(|| "This symbol's drawing sits off the stage, so it's out of sight while you draw inside it.".to_string()))
    }

    /// `editInstance`: opens the selected symbol (or the one with `id`) on the active drawing.
    pub fn edit_instance(&mut self, kinds: &ShapeKinds, id: Option<&str>) -> Result<Option<String>, String> {
        let (symbol_id, inst_id, matrix, local) = {
            let (doc, ui) = (self.store.doc(), self.store.ui());
            let layer = find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| crate::doc::layers(doc).last()).ok_or(SELECT_A_SYMBOL)?;
            let ci = cel_at(layer, ui.frame).ok_or(SELECT_A_SYMBOL)?;
            let cel = &list(layer, "cels")[ci];
            let dr = fl_format::packed::drawing(doc, s_or_empty(cel, "drawingId")).filter(|d| s(d, "kind") == Some("vector")).ok_or(SELECT_A_SYMBOL)?;
            let dr = &*dr;
            let instances: Vec<&Value> = list(dr, "shapes").iter().filter(|x| is_instance(x) && ui.selection.iter().any(|i| Some(i.as_str()) == s(x, "id"))).collect();
            let inst = match id {
                Some(i) => list(dr, "shapes").iter().find(|x| s(x, "id") == Some(i)).filter(|x| is_instance(x)),
                None => (instances.len() == 1).then(|| instances[0]),
            }
            .ok_or(SELECT_A_SYMBOL)?;
            let sym = s_or_empty(inst, "symbolId").to_string();
            let c = symbol_content(doc, &sym).ok_or(SYMBOL_MISSING)?;
            let origin = crate::symbols::origin_of(c.def);
            // Where it actually is on this frame, tweens included, so the surroundings line up.
            let now = crate::pose::instance_at(doc, layer, ui.frame, s_or_empty(inst, "id")).unwrap_or_else(|| inst.clone());
            let local = symbol_frame(inst, ui.frame - f(cel, "start"), c.length);
            (sym, s_or_empty(inst, "id").to_string(), crate::symbols::transform_matrix(&now["transform"], origin), local)
        };
        self.open_symbol(kinds, &symbol_id, Some(&inst_id), matrix, local)
    }

    /// `editSymbol`: opens a symbol by itself (from the Library).
    pub fn edit_symbol(&mut self, kinds: &ShapeKinds, id: &str) -> Result<Option<String>, String> {
        if !self.store.doc()["symbols"].get(id).is_some_and(|d| !d.is_null()) {
            return Err(SYMBOL_MISSING.into());
        }
        self.open_symbol(kinds, id, None, crate::symbols::IDENTITY_MAT, 0.0)
    }

    /// `leaveSymbol`: back out one level (or `levels`, or all the way with `f64::INFINITY`).
    pub fn leave_symbol(&mut self, levels: f64) {
        let mut i = 0.0;
        while i < levels {
            let outer = {
                let doc = self.store.doc();
                let editing = list(doc, "editing");
                if editing.is_empty() {
                    break;
                }
                if editing.len() > 1 { doc["symbols"].get(s_or_empty(&editing[editing.len() - 2], "symbolId")).and_then(|d| s(d, "name")).unwrap_or("symbol").to_string() } else { "scene".to_string() }
            };
            let mut back: Option<Value> = None;
            self.plain(&format!("Back to {outer}"), None, |d, _| back = crate::symbols::exit_symbol(d.root()));
            if let Some(b) = back {
                self.store.set_ui(UiPatch {
                    frame: Some(f(&b, "frame")),
                    active_layer_id: Some(s(&b, "activeLayerId").map(str::to_string)),
                    selection: Some(s(&b, "instanceId").map(|i| vec![i.to_string()]).unwrap_or_default()),
                    playing: Some(false),
                    ..Default::default()
                });
            }
            i += 1.0;
        }
    }
}

/// `simplify`: a hand-drawn line with fewer points (Ramer-Douglas-Peucker), so a motion path stays small and smooth. The points that stay
/// are the line's own (a brush point keeps its pressure).
pub fn simplify(points: &[Value], tol: f64) -> Vec<Value> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack: Vec<(usize, usize)> = vec![(0, points.len() - 1)];
    while let Some((i, j)) = stack.pop() {
        let (a, b) = ((f(&points[i], "x"), f(&points[i], "y")), (f(&points[j], "x"), f(&points[j], "y")));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        let len = if len == 0.0 { 1.0 } else { len };
        let (mut far, mut best) = (None, tol);
        for (k, p) in points.iter().enumerate().take(j).skip(i + 1) {
            let dist = (dy * f(p, "x") - dx * f(p, "y") + b.0 * a.1 - b.1 * a.0).abs() / len;
            if dist > best {
                best = dist;
                far = Some(k);
            }
        }
        if let Some(k) = far {
            keep[k] = true;
            stack.push((i, k));
            stack.push((k, j));
        }
    }
    points.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| p.clone()).collect()
}

// ---------------------------------------------------------------- shape hints

/// The most hints a morph can have (letters a to z).
pub const MAX_HINTS: usize = 26;
pub const HINTS_ON_A_MORPH: &str = "Shape hints go on a morph. Make one first (Animation > In-betweens and easing > Morph between shapes), then add hints on its first or last key.";
pub const NO_HINTS_HERE: &str = "There are no shape hints here to remove.";

/// Which end of a morph the playhead is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintEnd {
    From,
    To,
}

impl HintEnd {
    pub fn key(self) -> &'static str {
        match self {
            HintEnd::From => "from",
            HintEnd::To => "to",
        }
    }
}

/// `hintTarget`: the morph the hints go on: the layer, its key that starts the morph and the key it ends at (both as places in the layer's
/// keys), and which end the playhead is on.
#[derive(Clone, Debug, PartialEq)]
pub struct HintTarget {
    pub layer_id: String,
    pub cel_id: String,
    pub cel_start: f64,
    pub cel_drawing: String,
    pub next_start: f64,
    pub next_drawing: String,
    pub end: HintEnd,
    pub locked: bool,
    pub hints: Vec<Value>,
}

pub fn hint_target(store: &crate::store::Store) -> Option<HintTarget> {
    let (doc, ui) = (store.doc(), store.ui());
    let layer = find_layer(doc, ui.active_layer_id.as_deref()).filter(|l| s(l, "kind") == Some("vector"))?;
    let cels = list(layer, "cels");
    let ci = cel_at(layer, ui.frame)?;
    let cel = &cels[ci];
    let shape = |c: &Value| s(c.get("tween").unwrap_or(&Value::Null), "kind") == Some("shape");
    let make = |from: usize, next: usize, end: HintEnd| HintTarget {
        layer_id: s_or_empty(layer, "id").to_string(),
        cel_id: s_or_empty(&cels[from], "id").to_string(),
        cel_start: f(&cels[from], "start"),
        cel_drawing: s_or_empty(&cels[from], "drawingId").to_string(),
        next_start: f(&cels[next], "start"),
        next_drawing: s_or_empty(&cels[next], "drawingId").to_string(),
        end,
        locked: has(layer, "locked"),
        hints: list(cels[from].get("tween").unwrap_or(&Value::Null), "hints").to_vec(),
    };
    // On a morph's own key: its start shapes.
    let next = crate::symbols::next_key(layer, ci);
    if let (true, Some(n)) = (shape(cel) && ui.frame == f(cel, "start"), next) {
        return Some(make(ci, n, HintEnd::From));
    }
    // On the key a morph ends at: the end shapes.
    if ci > 0 && shape(&cels[ci - 1]) && ui.frame == f(cel, "start") && crate::symbols::next_key(layer, ci - 1) == Some(ci) {
        return Some(make(ci - 1, ci, HintEnd::To));
    }
    // Anywhere in the morph: the start shapes.
    if let (true, Some(n)) = (shape(cel), next) {
        return Some(make(ci, n, HintEnd::From));
    }
    None
}

fn update_hints(store: &mut crate::store::Store, label: &str, t: &HintTarget, coalesce: Option<&str>, change: impl FnOnce(&mut Vec<Value>)) -> Result<(), String> {
    if t.locked {
        return Err(HINT_LOCKED.into());
    }
    let (li, ci) = {
        let layers = list(store.doc(), "layers");
        let Some(li) = layers.iter().position(|l| s(l, "id") == Some(t.layer_id.as_str())) else { return Ok(()) };
        let Some(ci) = list(&layers[li], "cels").iter().position(|c| s(c, "id") == Some(t.cel_id.as_str())) else { return Ok(()) };
        (li, ci)
    };
    store.update(label, |d| {
        let Some(tw) = d.at(&crate::path!["layers", li, "cels", ci, "tween"]).filter(|t| t.is_object()) else { return };
        let mut hs: Vec<Value> = tw.get("hints").and_then(Value::as_array).cloned().unwrap_or_default();
        change(&mut hs);
        if let Some(o) = tw.as_object_mut() {
            if hs.is_empty() {
                o.shift_remove("hints");
            } else {
                o.insert("hints".into(), Value::Array(hs));
            }
        }
    }, crate::store::UpdateOpts { coalesce: coalesce.map(String::from), ..Default::default() });
    Ok(())
}

/// `addShapeHint`: a hint (a, b, c...) at a point, on both keys at once; its twin on the last key is dragged into place afterwards. Gives
/// the new hint's id.
pub fn add_shape_hint(store: &mut crate::store::Store, at: (f64, f64)) -> Result<String, String> {
    let t = hint_target(store).ok_or(HINTS_ON_A_MORPH)?;
    if t.hints.len() >= MAX_HINTS {
        return Err("That is the most hints a morph can have (26).".into());
    }
    let id = crate::doc::uid("h");
    let (x, y) = (crate::jv::num(at.0), crate::jv::num(at.1));
    let hint = json!({"id": id, "from": {"x": x, "y": y}, "to": {"x": x, "y": y}});
    update_hints(store, "Add a shape hint", &t, None, move |hs| hs.push(hint))?;
    Ok(id)
}

/// `moveShapeHint`: one end of a hint to a point (the drag is one undo step by `coalesce`).
pub fn move_shape_hint(store: &mut crate::store::Store, id: &str, end: HintEnd, at: (f64, f64), coalesce: Option<&str>) -> Result<(), String> {
    let Some(t) = hint_target(store) else { return Ok(()) };
    let (id, key) = (id.to_string(), end.key());
    update_hints(store, "Move a shape hint", &t, coalesce, move |hs| {
        if let Some(h) = hs.iter_mut().find(|x| s(x, "id") == Some(id.as_str())) {
            h[key] = json!({"x": crate::jv::num(at.0), "y": crate::jv::num(at.1)});
        }
    })
}

/// `removeShapeHint`.
pub fn remove_shape_hint(store: &mut crate::store::Store, id: &str) -> Result<(), String> {
    let Some(t) = hint_target(store) else { return Ok(()) };
    let id = id.to_string();
    update_hints(store, "Remove a shape hint", &t, None, move |hs| {
        if let Some(i) = hs.iter().position(|x| s(x, "id") == Some(id.as_str())) {
            hs.remove(i);
        }
    })
}

/// `clearShapeHints`.
pub fn clear_shape_hints(store: &mut crate::store::Store) -> Result<(), String> {
    let t = hint_target(store).filter(|t| !t.hints.is_empty()).ok_or(NO_HINTS_HERE)?;
    update_hints(store, "Remove all shape hints", &t, None, |hs| hs.clear())
}

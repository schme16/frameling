//! The Edit menu's placing commands, landed on the drawing (`src/select/align-ops.ts`, `numbers-ops.ts`, `src/repeat/ops.ts`): Align and
//! Space out, the Position and size boxes, and the Repeat set. Each is one undo step, made the way a drag is made (`land_matrix`), and says
//! in plain words when there is nothing to do. The pure maths is `fl_doc::edit_ops` and `app/edit/repeat_ops.rs`.

use super::clip::selected_shapes;
use super::pick::{picked_bounds, with_groups, PartMap};
use super::pending::Then;
use super::select::MatrixFor;
use super::{Cx, Draw};
use crate::app::edit::cmds::{EdgeWay, EditCmd, InstanceField, NumChange, RepeatEdit};
use crate::app::edit::offset_path::{done_words, offset_shapes_replace, problem_words, Corners};
use crate::app::edit::repeat_ops as ro;
use fl_doc::choices::{AskOpts, Gently};
use fl_doc::doc::uid;
use fl_doc::edit_ops::{self as eo, AlignTo, Axis, Boxed, Rect};
use fl_doc::jv::s;
use fl_doc::repeats::{can_repeat, repeat_copies};
use fl_doc::shape_geom::shape_bounds;
use fl_geom::matrix::translate;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

fn rect_of(b: fl_doc::shape_kinds::ShapeBox) -> Rect {
    Rect { x: b.x, y: b.y, w: b.w, h: b.h }
}

impl Draw {
    pub(super) fn run_edit(&mut self, c: EditCmd, cx: &mut Cx) {
        match c {
            EditCmd::Align { kind, wanted } => self.align(cx, kind, wanted),
            EditCmd::Spread { axis, gap } => self.spread(cx, axis, gap),
            EditCmd::Number(n) => self.number(cx, n),
            EditCmd::Instance { field, value } => self.instance(cx, field, value),
            EditCmd::ResetInstance => self.reset_instance(cx),
            EditCmd::MakeSymbol => self.make_symbol_here(cx),
            EditCmd::RepeatGrid => self.put_repeat(cx, "Repeat in rows and columns", "grid", Some(false)),
            EditCmd::RepeatRing { upright } => self.put_repeat(cx, "Repeat round a ring", "ring", upright),
            EditCmd::RepeatMirror => self.put_repeat(cx, "Repeat as a mirror image", "mirror", Some(false)),
            EditCmd::RepeatChange(e) => self.change_repeat(cx, e),
            EditCmd::RepeatOff => self.repeat_off(cx),
            EditCmd::RepeatExpand => self.repeat_expand(cx),
            EditCmd::Edge { way, px } => self.edge(cx, way, px),
            EditCmd::TidyStroke { id, shape } => {
                self.tidy_by_id(cx, &id, &shape);
            }
            EditCmd::TidySelected => {
                let n = self.tidy_selected(cx);
                self.says.push(match n {
                    0 => "That doesn\u{2019}t look clearly like a line, circle, box or triangle, so it stays as you drew it.".to_string(),
                    1 => "Tidied into a clean shape.".to_string(),
                    n => format!("Tidied {n} lines into clean shapes."),
                });
            }
            EditCmd::BrushFromSelection => self.make_pixel_brush(cx),
            EditCmd::BrushStampKeep(keep) => self.finish_pixel_brush(cx, keep),
            EditCmd::SavePixels(name) => self.save_pixel_selection(cx, &name),
            EditCmd::LoadPixels { id, how } => self.load_pixel_selection(cx, &id, how),
            EditCmd::Undo => {
                cx.store.undo();
            }
        }
    }

    /// The selected shapes with the box round each, in the page's pixels.
    fn boxed(&self, cx: &Cx, sel: &[Value]) -> Vec<Boxed> {
        sel.iter().map(|sh| Boxed { id: s(sh, "id").unwrap_or("").to_string(), bbox: rect_of(shape_bounds(cx.store.doc(), &self.kinds, sh)) }).collect()
    }

    /// One shift for each shape that has to move, landed as a single undo step.
    fn land_shifts(&mut self, cx: &mut Cx, label: &str, sel: &[Value], shifts: &[(String, eo::Shift)]) {
        let each: HashMap<String, fl_geom::matrix::Matrix> = shifts.iter().map(|(id, d)| (id.clone(), translate(d.dx, d.dy))).collect();
        self.land_matrix(cx, label, sel, MatrixFor::Each(each), &PartMap::new(), None, false);
    }

    fn align(&mut self, cx: &mut Cx, kind: eo::AlignKind, wanted: AlignTo) {
        let sel = self.selected_now(cx.store);
        if sel.is_empty() {
            return self.says.push("Pick a shape first, then line it up.".into());
        }
        let bs = self.boxed(cx, &sel);
        let to = eo::align_target(bs.len(), wanted);
        let page = Rect { x: 0.0, y: 0.0, w: num(cx.store.doc(), "width"), h: num(cx.store.doc(), "height") };
        let target = if to == AlignTo::Page { page } else { eo::union_box(&bs).unwrap_or(page) };
        let shifts = eo::align_shifts(&bs, kind, target);
        if shifts.is_empty() {
            return self.says.push(format!("Already lined up on the {}{}.", if to == AlignTo::Page { "page's " } else { "" }, kind.words()));
        }
        let label = format!("{}{}", kind.label(), if to == AlignTo::Page { " to page" } else { "" });
        self.land_shifts(cx, &label, &sel, &shifts);
    }

    fn spread(&mut self, cx: &mut Cx, axis: Axis, gap: Option<f64>) {
        let sel = self.selected_now(cx.store);
        if sel.is_empty() {
            return self.says.push("Pick three or more shapes first, then space them out.".into());
        }
        let bs = self.boxed(cx, &sel);
        if bs.len() < eo::MIN_SPREAD {
            return self.says.push(format!("Pick at least {} shapes to space them out (you have {}). With two, line them up instead.", eo::MIN_SPREAD, bs.len()));
        }
        let shifts = eo::spread_shifts(&bs, axis, gap);
        if shifts.is_empty() {
            let g = eo::gaps_of(&bs, axis);
            return self.says.push(if g.iter().all(|x| (x - g[0]).abs() < 1e-6) { "The gaps are already even.".into() } else { "Nothing to move.".to_string() });
        }
        self.land_shifts(cx, if axis == Axis::Across { "Space out across" } else { "Space out down" }, &sel, &shifts);
    }

    fn number(&mut self, cx: &mut Cx, n: NumChange) {
        let sel = self.selected_now(cx.store);
        let Some(b) = picked_bounds(cx.store.doc(), &self.kinds, &sel, &PartMap::new()) else { return };
        let b = rect_of(b);
        let m = match &n {
            NumChange::Move { x, y } => eo::move_box_to(b, *x, *y),
            NumChange::Size { w, h, keep } => eo::size_box_to(b, *w, *h, *keep),
            NumChange::Turn(d) => eo::turn_box_by(b, *d, None),
            NumChange::Slant(d) => eo::slant_box_by(b, *d, None, true),
        };
        let Some(m) = m else { return };
        let (label, key) = n.label_key();
        self.land_matrix(cx, label, &sel, MatrixFor::All(m), &PartMap::new(), Some(&format!("num-{key}")), false);
    }

    /// A lone symbol's own boxes: its scale and angle are kept, so they are what changes.
    fn instance(&mut self, cx: &mut Cx, field: InstanceField, value: f64) {
        let sel = self.selected_now(cx.store);
        let Some(id) = sel.first().filter(|_| sel.len() == 1).and_then(|v| s(v, "id")).map(String::from) else { return };
        let key = field.key();
        let co = format!("inst-{key}-{id}");
        self.change_with(cx, field.label(), Some(&co), Then::Nothing, move |shapes| {
            for sh in shapes.iter_mut().filter(|x| s(x, "id") == Some(id.as_str())) {
                if sh.get("transform").is_some() {
                    sh["transform"][key] = json!(value);
                }
            }
        });
    }

    /// Back to full size and straight, where it stands (`resetTransform`: one undo step, "Reset size and angle").
    fn reset_instance(&mut self, cx: &mut Cx) {
        let sel = self.selected_now(cx.store);
        let Some(id) = sel.first().filter(|_| sel.len() == 1).and_then(|v| s(v, "id")).map(String::from) else { return };
        self.change_with(cx, "Reset size and angle", None, Then::Nothing, move |shapes| {
            for sh in shapes.iter_mut().filter(|x| s(x, "id") == Some(id.as_str())) {
                if let Some(t) = sh.get("transform") {
                    let (x, y) = (t.get("x").and_then(Value::as_f64).unwrap_or(0.0), t.get("y").and_then(Value::as_f64).unwrap_or(0.0));
                    sh["transform"] = fl_doc::symbols::identity_transform(x, y);
                }
            }
        });
    }

    /// Turns the picked shapes (or the whole drawing) into a new symbol, with one instance where they were (`makeSymbolFromDrawing`, vector layers).
    fn make_symbol_here(&mut self, cx: &mut Cx) {
        let (shapes, picked) = {
            let (doc, ui) = (cx.store.doc(), cx.store.ui());
            let layer = fl_doc::doc::find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| fl_doc::doc::layers(doc).last());
            let drawing = layer.and_then(|l| fl_doc::doc::cel_at(l, ui.frame).map(|i| fl_doc::jv::list(l, "cels")[i].clone())).and_then(|c| doc["drawings"].get(s(&c, "drawingId").unwrap_or("")).cloned()).filter(|d| s(d, "kind") == Some("vector"));
            let all: Vec<Value> = drawing.as_ref().map(|d| fl_doc::jv::list(d, "shapes").to_vec()).unwrap_or_default();
            let chosen: Vec<Value> = all.iter().filter(|x| ui.selection.iter().any(|i| Some(i.as_str()) == s(x, "id"))).cloned().collect();
            (all.clone(), if chosen.is_empty() { all } else { chosen })
        };
        if shapes.is_empty() {
            self.says.push(fl_doc::tl::symbol_ops::NOTHING_DRAWN.into());
            return;
        }
        let origin = fl_doc::shape_geom::shapes_bounds(cx.store.doc(), &self.kinds, &picked).map_or((0.0, 0.0), |b| (b.x + b.w / 2.0, b.y + b.h / 2.0));
        let ids: Vec<String> = picked.iter().filter_map(|x| s(x, "id").map(String::from)).collect();
        let made: std::rc::Rc<std::cell::RefCell<Option<(String, String)>>> = Default::default();
        let out = made.clone();
        self.edit_with(cx, "Make a symbol", None, Then::Symbol(made), move |d, t| {
            // Held frames may have handed us a fresh copy, whose shapes have new ids: fall back to all of them.
            let here: Vec<String> = fl_doc::jv::list(&d.doc()["drawings"][t.drawing_id.as_str()], "shapes").iter().filter_map(|x| s(x, "id").map(String::from)).collect();
            let pick = if here.iter().any(|i| ids.contains(i)) { ids.clone() } else { here };
            if let Some(m) = fl_doc::tl::symbols_make::make_symbol(d, &t.drawing_id, &pick, origin, None) {
                let name = d.doc()["symbols"][m.symbol_id.as_str()]["name"].as_str().unwrap_or("symbol").to_string();
                *out.borrow_mut() = Some((name, m.instance_id));
            }
        });
    }

    // ---------------------------------------------------------------- repeat

    /// The picked shapes a repeat can go on, or why not.
    fn repeatable(&mut self, cx: &Cx) -> Option<Vec<Value>> {
        let picked: Vec<Value> = selected_shapes(cx.store).into_iter().filter(can_repeat).collect();
        if picked.is_empty() {
            self.says.push(ro::NOTHING_PICKED.into());
            return None;
        }
        if super::is_merge(cx.store) {
            self.says.push(ro::MERGED.into());
            return None;
        }
        Some(picked)
    }

    fn put_repeat(&mut self, cx: &mut Cx, label: &str, kind: &str, upright: Option<bool>) {
        let (li, problem) = super::edit::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        let _ = li;
        if let Some(h) = problem.and_then(|p| p.hint()) {
            return self.says.push(h.into());
        }
        let Some(picked) = self.repeatable(cx) else { return };
        // The ring asks once whether the copies turn with it; the answer comes back as the same command with it filled in.
        let Some(upright) = upright else {
            let (q, q2) = (self.cmds.clone(), self.cmds.clone());
            let opts = AskOpts { matters: None, gently: Some(Gently::Undo(Some(Rc::new(move || q2.borrow_mut().push(super::clip::ToolCmd::Edit(EditCmd::Undo)))))) };
            let _ = cx.choices.with_choice("repeat.ringTurn", move |v| q.borrow_mut().push(super::clip::ToolCmd::Edit(EditCmd::RepeatRing { upright: Some(v == "upright") })), &opts);
            return;
        };
        let Some(b) = picked_bounds(cx.store.doc(), &self.kinds, &picked, &PartMap::new()) else { return };
        let page = (num(cx.store.doc(), "width"), num(cx.store.doc(), "height"));
        let repeat = ro::starting_repeat(kind, b.w, b.h, page, upright);
        let picked_ids: Vec<String> = picked.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        let all = super::active_shapes(cx.store);
        let ids: HashSet<String> = with_groups(&all, &picked_ids).into_iter().filter(|id| picked_ids.contains(id)).collect();
        let one_group = picked.len() > 1 && picked.iter().all(|p| s(p, "group").is_some_and(|g| !g.is_empty() && Some(g) == s(&picked[0], "group")));
        let words = ro::made_words(kind, &repeat);
        let group = (ids.len() > 1 && !one_group).then(|| uid("g"));
        self.change_with(cx, label, None, Then::Nothing, move |shapes| {
            if let Some(g) = &group {
                *shapes = group_shapes(shapes, &ids, g);
            }
            for sh in shapes.iter_mut().filter(|x| ids.contains(s(x, "id").unwrap_or(""))) {
                sh["repeat"] = repeat.clone();
            }
        });
        self.says.push(words);
        self.requests.push("repeat".into());
    }

    fn change_repeat(&mut self, cx: &mut Cx, e: RepeatEdit) {
        let picked: Vec<Value> = selected_shapes(cx.store).into_iter().filter(|v| can_repeat(v) && v.get("repeat").is_some_and(|r| !r.is_null())).collect();
        if picked.is_empty() {
            return;
        }
        let ids: HashSet<String> = picked.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        let bbox = picked_bounds(cx.store.doc(), &self.kinds, &picked, &PartMap::new()).map(|b| (b.x, b.y, b.w, b.h));
        let page = (num(cx.store.doc(), "width"), num(cx.store.doc(), "height"));
        let upright = cx.choices.current_choice("repeat.ringTurn").as_deref() == Some("upright");
        let (label, key) = e.label_key();
        self.change_with(cx, label, key.as_deref(), Then::Nothing, move |shapes| {
            for sh in shapes.iter_mut().filter(|x| ids.contains(s(x, "id").unwrap_or(""))) {
                if let Some(r) = sh.get("repeat").filter(|r| !r.is_null()).cloned() {
                    sh["repeat"] = ro::apply_edit(&r, &e, bbox, page, upright);
                }
            }
        });
    }

    fn repeat_off(&mut self, cx: &mut Cx) {
        let ids: HashSet<String> = selected_shapes(cx.store).iter().filter(|v| can_repeat(v) && v.get("repeat").is_some_and(|r| !r.is_null())).filter_map(|v| s(v, "id").map(String::from)).collect();
        if ids.is_empty() {
            return;
        }
        self.change_with(cx, "Take the repeat off", None, Then::Nothing, move |shapes| {
            for sh in shapes.iter_mut().filter(|x| ids.contains(s(x, "id").unwrap_or(""))) {
                if let Some(o) = sh.as_object_mut() {
                    o.remove("repeat");
                }
            }
        });
    }

    // ---------------------------------------------------------------- grow, shrink and feather

    /// Grow, shrink or feather what is picked. On shapes, grow and shrink make them bigger or smaller all the way round (the same maths as
    /// Offset path, the shape itself changing) and feather softens their edges (the Soften effect).
    fn edge(&mut self, cx: &mut Cx, way: EdgeWay, px: f64) {
        let n = eo::js_round(px).clamp(1.0, crate::app::edit::state::MAX_REACH);
        if self.pixel_edge(cx, way, n) {
            return;
        }
        let picked = self.selected_now(cx.store);
        if picked.is_empty() {
            return self.says.push("Select some shapes first, then grow, shrink or feather them.".into());
        }
        let (_, problem) = super::edit::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(h) = problem.and_then(|p| p.hint()) {
            return self.says.push(h.into());
        }
        let ids: Vec<String> = picked.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        if way == EdgeWay::Feather {
            let r = n.min(60.0);
            let set: HashSet<String> = ids.iter().cloned().collect();
            self.change_with(cx, "Feather the shapes", None, Then::Nothing, move |shapes| {
                for sh in shapes.iter_mut().filter(|x| set.contains(s(x, "id").unwrap_or(""))) {
                    soften(sh, r);
                }
            });
            return self.says.push(format!("Softened the edges of the picked shapes by {} px.", fl_doc::edit_ops::plain_number(r)));
        }
        let d = if way == EdgeWay::Grow { n } else { -n };
        let all = super::active_shapes(cx.store);
        let with: HashSet<String> = with_groups(&all, &ids).into_iter().collect();
        match offset_shapes_replace(&all, &with, d, Corners::Round) {
            Err(p) => self.says.push(problem_words(&p, d).into()),
            Ok(o) => {
                let words = done_words(&o, d);
                let shapes = o.shapes;
                self.change_with(cx, if d > 0.0 { "Offset path: bigger" } else { "Offset path: smaller" }, None, Then::Select(ids), move |list| *list = shapes);
                self.says.push(words);
            }
        }
    }

    fn repeat_expand(&mut self, cx: &mut Cx) {
        let picked: Vec<Value> = selected_shapes(cx.store).into_iter().filter(|v| can_repeat(v) && v.get("repeat").is_some_and(|r| !r.is_null())).collect();
        if picked.is_empty() {
            return;
        }
        let ids: HashSet<String> = picked.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        let all = super::active_shapes(cx.store);
        let (doc, kinds) = (cx.store.doc(), &self.kinds);
        // Worked out here, on the drawing as it is, so the new ids are known for the selection.
        let mut out: Vec<Value> = Vec::new();
        let mut made = 0usize;
        let mut last: Vec<String> = Vec::new();
        for sh in &all {
            if !ids.contains(s(sh, "id").unwrap_or("")) {
                out.push(sh.clone());
                continue;
            }
            let mut rest = sh.clone();
            if let Some(o) = rest.as_object_mut() {
                o.remove("repeat");
            }
            let copies: Vec<Value> = repeat_copies(doc, kinds, sh, &all)
                .into_iter()
                .map(|mut c| {
                    c["id"] = json!(uid("sh"));
                    c
                })
                .collect();
            made += copies.len();
            last = copies.iter().filter_map(|c| s(c, "id").map(String::from)).collect();
            out.push(rest);
            out.extend(copies);
        }
        if made == 0 {
            return;
        }
        let mut select: Vec<String> = ids.iter().cloned().collect();
        select.sort();
        select.extend(last);
        self.change_with(cx, "Turn the repeat into shapes", None, Then::Select(select), move |shapes| *shapes = out);
        self.says.push(format!("Turned the repeat into {made} shape{} of their own.", if made == 1 { "" } else { "s" }));
    }
}

/// Makes a shape's edge soft by `radius` px: its Soften effect set to that (turned on), or a new one (`softenHolders`).
fn soften(sh: &mut Value, radius: f64) {
    let fx = sh.as_object_mut().map(|o| o.entry("effects").or_insert_with(|| json!([])));
    let Some(Value::Array(list)) = fx else { return };
    match list.iter_mut().find(|e| s(e, "kind") == Some("blur")) {
        Some(e) => {
            e["values"]["radius"] = json!(radius);
            if let Some(o) = e.as_object_mut() {
                o.remove("keys");
                o.insert("on".into(), json!(true));
            }
        }
        None => list.push(json!({"id": uid("fx"), "kind": "blur", "values": {"radius": radius}})),
    }
}

fn num(doc: &Value, key: &str) -> f64 {
    doc.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

/// Puts the shapes into one new group, keeping their order but moving them together above the topmost one (`groupShapes`).
pub fn group_shapes(shapes: &[Value], ids: &HashSet<String>, group: &str) -> Vec<Value> {
    let top = shapes.iter().rposition(|x| ids.contains(s(x, "id").unwrap_or("")));
    let picked: Vec<Value> = shapes
        .iter()
        .filter(|x| ids.contains(s(x, "id").unwrap_or("")))
        .map(|x| {
            let mut c = x.clone();
            c["group"] = json!(group);
            c
        })
        .collect();
    let mut out = Vec::new();
    for (i, x) in shapes.iter().enumerate() {
        if !ids.contains(s(x, "id").unwrap_or("")) {
            out.push(x.clone());
        }
        if Some(i) == top {
            out.extend(picked.iter().cloned());
        }
    }
    out
}

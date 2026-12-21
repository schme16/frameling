//! The Edit menu's placing commands, landed on the drawing (`src/select/align-ops.ts`, `numbers-ops.ts`, `src/repeat/ops.ts`): Align and
//! Space out, the Position and size boxes, and the Repeat set. Each is one undo step, made the way a drag is made (`land_matrix`), and says
//! in plain words when there is nothing to do. The pure maths is `fl_doc::edit_ops` and `app/edit/repeat_ops.rs`.

use super::clip::{selected_shapes, ToolCmd};
use super::pick::{picked_bounds, with_groups, PartMap};
use super::pending::Then;
use super::select::MatrixFor;
use super::{Cx, Draw};
use crate::app::edit::cmds::{EdgeWay, EditCmd, InstanceField, NumChange, RepeatEdit};
use crate::app::edit::offset_path::{done_words, offset_shapes_replace, problem_words, Corners};
use crate::app::edit::numbers::{Picked, Who};
use crate::app::edit::repeat_ops as ro;
use super::transform::maths::{corners, Frame};
use fl_doc::choices::{AskOpts, Gently};
use fl_doc::doc::uid;
use fl_doc::edit_ops::{self as eo, AlignTo, Axis, Boxed, Rect};
use fl_doc::jv::s;
use fl_doc::repeats::{can_repeat, repeat_copies};
use fl_doc::shape_geom::shape_bounds;
use fl_doc::store::{Store, UiPatch};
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
            EditCmd::On(who, c) => self.run_on(cx, *who, *c),
            EditCmd::Instance { field, value } => self.instance(cx, field, value),
            EditCmd::ResetInstance => self.reset_instance(cx),
            EditCmd::PlaceSymbol { id, at } => self.place_symbol(cx, &id, at),
            EditCmd::RepeatGrid => self.put_repeat(cx, "Repeat in rows and columns", "grid", Some(false)),
            EditCmd::RepeatRing { upright } => self.put_repeat(cx, "Repeat round a ring", "ring", upright),
            EditCmd::RepeatMirror => self.put_repeat(cx, "Repeat as a mirror image", "mirror", Some(false)),
            EditCmd::RepeatChange(e) => self.change_repeat(cx, e),
            EditCmd::RepeatOff => self.repeat_off(cx),
            EditCmd::RepeatExpand => self.repeat_expand(cx),
            EditCmd::Edge { way, px } => self.edge(cx, way, px),
            EditCmd::Offset { d, corners, replace } => self.offset_card_apply(cx, d, corners, replace),
            EditCmd::StrokeLine { smooth, ids, .. } => self.stroke_line_apply(cx, smooth, ids),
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
            EditCmd::Group => self.arrange_group(cx),
            EditCmd::Ungroup => self.arrange_ungroup(cx),
            EditCmd::BreakApart { keep } => self.arrange_break_apart(cx, keep),
            EditCmd::Combine { op, look } => self.arrange_combine(cx, &op, look.map(|t| if t { fl_geom::boolean::LookFrom::Top } else { fl_geom::boolean::LookFrom::Bottom })),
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

    /// What is picked and the box round it where it is on screen, for the number boxes. It follows a drag and an open transform.
    pub fn picked_box(&self, store: &Store) -> Picked {
        let round = |f: &Frame| {
            let q = corners(f);
            let (x0, x1) = q.iter().fold((f64::MAX, f64::MIN), |(a, z), p| (a.min(p.0), z.max(p.0)));
            let (y0, y1) = q.iter().fold((f64::MAX, f64::MIN), |(a, z), p| (a.min(p.1), z.max(p.1)));
            Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
        };
        let Some(now) = self.xf_shown_frame(store) else { return Picked::Nothing };
        if super::on_pixel_layer(store) {
            let size = fl_doc::doc::find_layer(store.doc(), store.ui().active_layer_id.as_deref()).map_or(1.0, |l| fl_doc::jv::f_or(l, "pixelSize", 1.0).max(1.0));
            let rect = match self.px.float_box() {
                Some((x, y, w, h)) if self.xf.session().is_none() => Rect { x: x as f64 * size, y: y as f64 * size, w: w as f64 * size, h: h as f64 * size },
                _ => round(&now),
            };
            return Picked::Pixels { rect, size };
        }
        let sel = self.selected_now(store);
        // Still, it is the box round the shapes themselves. On the move, the corners of the box on screen are as good and cost nothing.
        let still = self.xf_current_frame(store).is_some_and(|f| f == now) && !self.xf_dirty();
        let rect = if still {
            match picked_bounds(store.doc(), &self.kinds, &sel, &PartMap::new()) {
                Some(b) => rect_of(b),
                None => return Picked::Nothing,
            }
        } else {
            round(&now)
        };
        match sel.as_slice() {
            [one] if fl_doc::symbols::is_instance(one) => Picked::Symbol { rect, transform: one["transform"].clone() },
            _ => Picked::Shapes(rect),
        }
    }

    /// Exactly what is picked, and where.
    pub fn who_now(&self, store: &Store) -> Who {
        let ui = store.ui();
        Who { layer: ui.active_layer_id.clone(), frame: ui.frame, selection: ui.selection.clone(), mask: self.px.selection() }
    }

    /// Runs a change on what was picked when it was typed, and leaves what is picked now as it is.
    fn run_on(&mut self, cx: &mut Cx, who: Who, c: EditCmd) {
        let now = self.who_now(cx.store);
        if now == who {
            return self.run_edit(c, cx);
        }
        // The press that finished the box is still going on: after it.
        if self.busy() {
            return self.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::On(Box::new(who), Box::new(c))));
        }
        // Another frame, or a layer that has gone: there is nothing to put it on.
        if now.frame != who.frame || fl_doc::doc::find_layer(cx.store.doc(), who.layer.as_deref()).is_none() {
            return;
        }
        self.land_loose(cx);
        let patch = |w: &Who| UiPatch { active_layer_id: Some(w.layer.clone()), selection: Some(w.selection.clone()), ..Default::default() };
        cx.store.set_ui(patch(&who));
        self.px.sel = who.mask.clone();
        self.run_edit(c, cx);
        self.land_loose(cx);
        cx.store.set_ui(patch(&now));
        self.px.sel = now.mask;
        self.live_changed = true;
    }

    fn number(&mut self, cx: &mut Cx, n: NumChange) {
        // What is still open under the handles lands first, so the number goes from what is on screen.
        if self.xf_dirty() {
            self.xf_land(cx);
        }
        let picked = self.picked_box(cx.store);
        let Some(b) = picked.rect() else { return };
        let (label, key) = n.label_key();
        if let Picked::Pixels { size, .. } = picked {
            return self.pixel_number(cx, n, b, size);
        }
        let m = match &n {
            NumChange::Move { x, y } => eo::move_box_to(b, *x, *y),
            NumChange::Size { w, h, keep } => eo::size_box_to(b, *w, *h, *keep),
            NumChange::Turn(d) => eo::turn_box_by(b, *d, None),
            NumChange::Slant(d) => eo::slant_box_by(b, *d, None, true),
        };
        let Some(m) = m else { return };
        let sel = self.selected_now(cx.store);
        self.land_matrix(cx, label, &sel, MatrixFor::All(m), &PartMap::new(), Some(&format!("num-{key}")), false);
    }

    /// A number typed for picked pixels. They move and grow by whole pixels of the art, and never to nothing.
    fn pixel_number(&mut self, cx: &mut Cx, n: NumChange, b: Rect, size: f64) {
        let (label, key) = n.label_key();
        if let NumChange::Move { x, y } = n {
            // Lifted and shifted, like the arrow keys do it: words go along, and what hangs over the edge is kept until it is put down.
            let by = |to: Option<f64>, from: f64| to.filter(|v| v.is_finite()).map_or(0, |v| ((v - from) / size).round() as i64);
            let (dx, dy) = (by(x, b.x), by(y, b.y));
            if (dx, dy) != (0, 0) && !self.nudge_pixels(dx, dy, cx) {
                self.says.extend(self.xf_why_not(cx.store));
            }
            return;
        }
        if self.px.is_floating() {
            self.drop_floating(cx);
        }
        if let Some(why) = self.xf_why_not(cx.store) {
            return self.says.push(why);
        }
        // Part of it may have gone over the edge as it was put down.
        let Some(b) = self.picked_box(cx.store).rect() else { return };
        let whole = |v: f64| (v / size).round().max(1.0) * size;
        let m = match n {
            NumChange::Size { w, h, keep } => {
                let (w, h) = (w.filter(|v| v.is_finite()).map(whole), h.filter(|v| v.is_finite()).map(whole));
                let (w, h) = match (w, h) {
                    (Some(w), None) if keep => (w, whole(b.h * w / b.w)),
                    (None, Some(h)) if keep => (whole(b.w * h / b.h), h),
                    (w, h) => (w.unwrap_or(b.w), h.unwrap_or(b.h)),
                };
                eo::size_box_to(b, Some(w), Some(h), false)
            }
            NumChange::Turn(d) => eo::turn_box_by(b, d, None),
            NumChange::Slant(_) | NumChange::Move { .. } => None,
        };
        if let Some(m) = m {
            self.xf_number(cx, label, key, &m);
        }
    }

    /// A lone symbol's own boxes: its scale and angle are kept, so they are what changes.
    fn instance(&mut self, cx: &mut Cx, field: InstanceField, value: f64) {
        if self.xf_dirty() {
            self.xf_land(cx);
        }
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
    /// `placeInstance`: a new copy of a symbol on the picked layer, picked, with the Select tool in hand. A pixel layer holds pixels, so the
    /// copy goes on a new vector layer just above it.
    fn place_symbol(&mut self, cx: &mut Cx, symbol: &str, at: Option<(f64, f64)>) {
        let (name, origin, layer) = {
            let doc = cx.store.doc();
            let Some(c) = fl_doc::symbols::symbol_content(doc, symbol) else {
                self.says.push("That symbol is missing, so it can't be placed.".into());
                return;
            };
            if crate::app::library::rows::would_nest_in_itself(doc, symbol) {
                self.says.push("A symbol can't go inside itself.".into());
                return;
            }
            let layer = fl_doc::doc::find_layer(doc, cx.store.ui().active_layer_id.as_deref()).cloned();
            (s(c.def, "name").unwrap_or("symbol").to_string(), fl_doc::symbols::origin_of(c.def), layer)
        };
        let Some(layer) = layer else {
            self.says.push("Pick a layer first.".into());
            return;
        };
        let inst = fl_doc::symbols::new_instance(symbol, at.unwrap_or(origin));
        let iid = s(&inst, "id").unwrap_or("").to_string();
        match s(&layer, "kind") {
            Some("vector") => {
                self.change_with(cx, &format!("Place \"{name}\""), None, Then::Select(vec![iid]), move |shapes| shapes.push(inst));
                cx.store.set_ui(fl_doc::store::UiPatch { tool: Some("select".into()), ..Default::default() });
            }
            Some("pixel") => {
                if fl_doc::jv::has(&layer, "locked") {
                    self.says.push("That layer is locked. Unlock it first.".into());
                    return;
                }
                let frame = cx.store.ui().frame;
                let (new_id, layer_id) = (uid("l"), s(&layer, "id").unwrap_or("").to_string());
                let nm = name.clone();
                let ids = iid.clone();
                cx.store.update(&format!("Place \"{name}\""), |d| {
                    let li = fl_doc::jv::list(d.doc(), "layers").iter().position(|x| s(x, "id") == Some(layer_id.as_str()));
                    let Some(li) = li else { return };
                    let doc_len = fl_doc::jv::f(d.doc(), "length");
                    let under = fl_doc::doc::cel_at(&fl_doc::jv::list(d.doc(), "layers")[li], frame).map(|i| fl_doc::jv::list(d.doc(), "layers")[li]["cels"][i].clone());
                    let (start, len) = match &under {
                        Some(c) => (fl_doc::jv::f(c, "start"), fl_doc::jv::f(c, "length")),
                        None => (frame, (doc_len - frame).max(1.0)),
                    };
                    let did = uid("v");
                    d.set(&fl_doc::path!["drawings"], &did, json!({"id": did, "kind": "vector", "shapes": [inst]}));
                    let l = json!({"id": new_id, "name": nm, "kind": "vector", "visible": true, "locked": false, "opacity": 1,
                        "cels": [{"id": uid("c"), "start": start, "length": len, "drawingId": did}]});
                    if let Some(Value::Array(layers)) = d.at(&fl_doc::path!["layers"]) {
                        layers.insert(li + 1, l);
                    }
                }, fl_doc::store::UpdateOpts::default());
                cx.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some(new_id)), selection: Some(vec![ids]), tool: Some("select".into()), ..Default::default() });
                self.says.push(format!("Put \"{name}\" on a new layer above, since pixel layers hold pixels and symbols go on their own layer."));
            }
            _ => self.says.push("Symbols go on drawing layers. Pick a vector or pixel layer first.".into()),
        }
    }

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

    /// "Make the copy" on the Offset path card: the picked shapes offset by `d`, the original kept or replaced by the remembered answer
    /// (`shapes.offsetKeep`), one undo step, and the new shapes picked.
    fn offset_card_apply(&mut self, cx: &mut Cx, d: f64, corners: Corners, replace: Option<bool>) {
        let (_, problem) = super::edit::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(h) = problem.and_then(|p| p.hint()) {
            return self.says.push(h.into());
        }
        let picked = self.selected_now(cx.store);
        if picked.is_empty() {
            return self.says.push("Pick a shape on a vector layer first, then copy it a bit bigger or smaller.".into());
        }
        let ids: Vec<String> = picked.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        let all = super::active_shapes(cx.store);
        let with: HashSet<String> = with_groups(&all, &ids).into_iter().collect();
        // Does the original stay? Asked once (the usual is done and said, with a Change button), then remembered.
        let Some(replace) = replace else {
            let q = self.cmds.clone();
            let _ = cx.choices.with_choice("shapes.offsetKeep", move |v| q.borrow_mut().push(ToolCmd::Edit(EditCmd::Offset { d, corners, replace: Some(v == "replace") })), &AskOpts { matters: None, gently: Some(Gently::Yes) });
            return;
        };
        let keep = if replace { crate::app::edit::offset_path::Keep::Replace } else { crate::app::edit::offset_path::Keep::Copy };
        match crate::app::edit::offset_path::offset_shapes(&all, &with, d, corners, keep) {
            Err(p) => self.says.push(problem_words(&p, d).into()),
            Ok(o) => {
                let words = done_words(&o, d);
                let (shapes, select) = (o.shapes, o.ids);
                self.change_with(cx, if d > 0.0 { "Offset path: bigger" } else { "Offset path: smaller" }, None, Then::Select(select), move |list| *list = shapes);
                self.says.push(words);
            }
        }
    }

    /// "Turn into a line" on the card: the picked brush lines become shapes with a few smooth points, one undo step. The Edit points tool
    /// is put in hand, and the words say how many points a line has now.
    fn stroke_line_apply(&mut self, cx: &mut Cx, smooth: f64, ids: Vec<String>) {
        let (_, problem) = super::edit::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(h) = problem.and_then(|p| p.hint()) {
            return self.says.push(h.into());
        }
        let all = super::active_shapes(cx.store);
        let set: HashSet<String> = ids.iter().cloned().collect();
        let Some((shapes, _, after, changed)) = turned_strokes(&all, &set, smooth) else { return };
        if changed == 0 {
            return;
        }
        self.change_with(cx, "Turn into an editable line", None, Then::Nothing, move |list| *list = shapes);
        cx.store.set_ui(fl_doc::store::UiPatch { tool: Some("points".into()), ..Default::default() });
        let n = ids.len();
        self.says.push(format!("Now {} with {after} points. Drag them to reshape.", if n == 1 { "a line".to_string() } else { format!("{n} lines") }));
        self.offers.push(("Undo".into(), "edit.undo".into()));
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

/// The drawing's shapes with the brush lines among `ids` turned into shapes with a few smooth points (`turnStrokes`): the shapes, how many
/// points the lines had and have now, and how many were turned. None when the shapes can't be read.
pub fn turned_strokes(all: &[Value], ids: &HashSet<String>, smooth: f64) -> Option<(Vec<Value>, usize, usize, usize)> {
    use fl_geom::stroke_to_path::{point_count, turn_strokes, CurveFit};
    let mut cache = super::shapes::ItemCache::default();
    let read = super::shapes::Shapes::read(all, &cache)?;
    let sample = |o: &[[f64; 2]], step: f64| fl_geom::curve_fit::sample_midpoint_spline(o, step, 60.0);
    let fit = |p: &[[f64; 2]], tol: f64| fl_geom::curve_fit::fit_closed(p, tol);
    let cf = CurveFit { sample_midpoint_spline: &sample, fit_closed: &fit };
    let before: usize = read.items.iter().filter(|it| matches!(&it.shape, fl_format::types::Shape::Stroke(s) if ids.contains(&s.id))).map(|it| point_count(&it.shape)).sum();
    let (items, changed) = super::shapes::with_env(|env| turn_strokes(&read.items, ids, smooth, env, &cf));
    let after: usize = items.iter().filter(|it| ids.contains(fl_geom::shape_util::shape_id(&it.shape))).map(|it| point_count(&it.shape)).sum();
    let values = read.settle(&items, &mut cache);
    Some((values, before, after, changed))
}

//! Group, Ungroup, Break apart, and Join, Cut out, Keep the overlap and Punch a hole (`src/tools/merge-mode.ts` and `combine.ts`), the
//! commands under **Arrange**. Each is one undo step on the active vector drawing, with today's labels and words. The geometry is
//! `fl_geom::merge` and `fl_geom::boolean`; this picks the shapes, asks the one question each can ask, and says what happened.

use super::clip::selected_shapes;
use super::edit::active_layer;
use super::pending::Then;
use super::pick::with_groups;
use super::shapes::{with_env, Shapes};
use super::{active_shapes, is_merge, Cx, Draw};
use crate::app::edit::cmds::EditCmd;
use fl_doc::choices::{AskOpts, Gently};
use fl_doc::doc::uid;
use fl_doc::jv::s;
use fl_geom::boolean::{combine_shapes, looks_differ, CombineOp, CombineProblem, LookFrom};
use fl_geom::merge::{explode, merge_shapes, MergeOptions};
use serde_json::Value;
use std::collections::HashSet;
use std::rc::Rc;

use super::clip::ToolCmd;

/// The four ways to combine, with today's words (`COMBINE_WORDS`): the command id's last part, the label, what it did.
pub const COMBINE: [(&str, CombineOp, &str, &str); 4] = [
    ("join", CombineOp::Join, "Join", "Joined"),
    ("cut", CombineOp::Cut, "Cut out", "Cut out"),
    ("overlap", CombineOp::Overlap, "Keep the overlap", "Kept the overlap of"),
    ("punch", CombineOp::Punch, "Punch a hole", "Punched a hole through"),
];

fn op_of(key: &str) -> Option<(CombineOp, &'static str, &'static str)> {
    COMBINE.iter().find(|c| c.0 == key).map(|c| (c.1, c.2, c.3))
}

/// What to say when nothing could be done (`problemWords`).
pub fn problem_words(op: CombineOp, p: CombineProblem) -> &'static str {
    match p {
        CombineProblem::Few => "Pick two or more shapes first. Symbols, text and particles can\u{2019}t be combined.",
        CombineProblem::Apart if op == CombineOp::Cut => "The top shape doesn\u{2019}t touch the others, so there is nothing to cut out.",
        CombineProblem::Apart => "These shapes don\u{2019}t overlap, so there is nothing to keep.",
        CombineProblem::NothingLeft => "Nothing would be left, so the shapes stay as they were.",
    }
}

/// The toast after it worked (`doneWords`).
pub fn done_words(op: CombineOp, did: &str, used: usize, skipped: usize, look: LookFrom) -> String {
    let n = format!("{used} shape{}", if used == 1 { "" } else { "s" });
    let colours = if op == CombineOp::Cut {
        "Each one under it keeps its colours."
    } else if look == LookFrom::Top {
        "It wears the top shape\u{2019}s colours."
    } else {
        "It wears the bottom shape\u{2019}s colours."
    };
    let left = if skipped > 0 { format!(" {skipped} symbol{} or text left alone.", if skipped == 1 { "" } else { "s" }) } else { String::new() };
    format!("{did} {n}. {colours}{left}")
}

/// Does a shape wear an effect that is switched on (`hasShapeFx`, near enough: a switched-off or empty list does not count)?
fn wears_effects(v: &Value) -> bool {
    v.get("effects").and_then(Value::as_array).is_some_and(|l| l.iter().any(|e| e.get("on").and_then(Value::as_bool) != Some(false)))
}

/// `breakApart`: the picked shapes become plain painted areas and leave their group. `keep` leaves pieces that wore effects wearing them.
/// On a merge layer the areas merge with what is around them. Gives the new list and the ids to leave picked.
pub fn break_apart(before: &[Value], ids: &HashSet<String>, merge: bool, keep: bool) -> Option<(Vec<Value>, Vec<String>)> {
    let strip = |v: &Value| -> Value {
        let mut c = v.clone();
        if let Some(o) = c.as_object_mut() {
            o.remove("effects");
        }
        c
    };
    let wear = |from: &Value, pieces: Vec<Value>| -> Vec<Value> {
        let fx = from.get("effects").cloned().filter(|e| e.as_array().is_some_and(|l| !l.is_empty()));
        match (keep, fx) {
            (true, Some(fx)) => pieces
                .into_iter()
                .map(|mut p| {
                    p["effects"] = fx.clone();
                    p
                })
                .collect(),
            _ => pieces,
        }
    };
    let bare: Vec<Value> = before.iter().map(|v| if ids.contains(s(v, "id").unwrap_or("")) { strip(v) } else { v.clone() }).collect();
    let cache = Default::default();
    let have = Shapes::read(&bare, &cache)?;
    if !merge {
        let mut out: Vec<Value> = Vec::new();
        let mut made: Vec<String> = Vec::new();
        for (i, v) in before.iter().enumerate() {
            if !ids.contains(s(v, "id").unwrap_or("")) {
                out.push(v.clone());
                continue;
            }
            let pieces = with_env(|env| explode(&have.items[i], env));
            let vals = wear(v, have.values(&pieces));
            made.extend(vals.iter().filter_map(|p| s(p, "id").map(String::from)));
            out.extend(vals);
        }
        return Some((out, made));
    }
    // Merge layer: what is not picked stays; the picked ones (out of their groups) merge in, but pieces that keep an effect stand alone on top.
    let mut rest: Vec<Value> = Vec::new();
    let mut loose: Vec<Value> = Vec::new();
    let mut apart: Vec<Value> = Vec::new();
    for (i, v) in before.iter().enumerate() {
        if !ids.contains(s(v, "id").unwrap_or("")) {
            rest.push(v.clone());
            continue;
        }
        let mut c = bare[i].clone();
        if let Some(o) = c.as_object_mut() {
            o.remove("group");
        }
        if keep && wears_effects(v) {
            let one = Shapes::read(std::slice::from_ref(&c), &cache)?;
            let pieces = with_env(|env| explode(&one.items[0], env));
            apart.extend(wear(v, one.values(&pieces)));
        } else {
            loose.push(c);
        }
    }
    let rest_s = Shapes::read(&rest, &cache)?;
    let loose_s = Shapes::read(&loose, &cache)?;
    let r = with_env(|env| merge_shapes(&rest_s.items, &loose_s.items, &MergeOptions::default(), env));
    let mut vals: Vec<Value> = r.shapes.iter().map(|it| if let Some(k) = loose_s.items.iter().position(|x| Rc::ptr_eq(x, it)) { loose_s.values(std::slice::from_ref(&loose_s.items[k])).remove(0) } else { rest_s.values(std::slice::from_ref(it)).remove(0) }).collect();
    let mut ids_out: Vec<String> = r.added.clone();
    ids_out.extend(apart.iter().filter_map(|p| s(p, "id").map(String::from)));
    vals.extend(apart);
    Some((vals, ids_out))
}

impl Draw {
    /// The shapes a command works on, and the drawing they sit in as the command sees it: the cut-up drawing while part of a merged
    /// shape is picked (`cutBase`), else what the drawing holds.
    fn arrange_base(&self, cx: &Cx) -> (Vec<Value>, Vec<Value>) {
        let picked = self.selected_now(cx.store);
        let base = self.pending_cut(cx.store).map(|c| c.shapes.clone()).unwrap_or_else(|| active_shapes(cx.store));
        (picked, base)
    }

    /// Says why the layer can't be drawn on, if it can't.
    fn arrange_layer_ok(&mut self, cx: &Cx) -> bool {
        let (_, problem) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(h) = problem.and_then(|p| p.hint()) {
            self.says.push(h.into());
            return false;
        }
        true
    }

    /// Group: the picked shapes tied together, moved up together above the topmost one, still picked afterwards.
    pub(super) fn arrange_group(&mut self, cx: &mut Cx) {
        let (picked, base) = self.arrange_base(cx);
        let ids: HashSet<String> = picked.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        if ids.is_empty() || !self.arrange_layer_ok(cx) {
            return;
        }
        let group = uid("g");
        let next = super::edit_cmds::group_shapes(&base, &ids, &group);
        let keep: Vec<String> = ids.into_iter().collect();
        self.sel.cut = None;
        self.set_shapes(cx, "Group", next, Then::Select(order_like(&base, keep)));
    }

    /// Ungroup: the picked shapes leave their groups and stay as they are.
    pub(super) fn arrange_ungroup(&mut self, cx: &mut Cx) {
        let (picked, base) = self.arrange_base(cx);
        let ids: HashSet<String> = picked.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        if ids.is_empty() || !self.arrange_layer_ok(cx) {
            return;
        }
        let next: Vec<Value> = base
            .iter()
            .map(|v| {
                let mut c = v.clone();
                if ids.contains(s(v, "id").unwrap_or("")) && s(v, "group").is_some_and(|g| !g.is_empty()) {
                    if let Some(o) = c.as_object_mut() {
                        o.remove("group");
                    }
                }
                c
            })
            .collect();
        self.sel.cut = None;
        self.set_shapes(cx, "Ungroup", next, Then::Nothing);
    }

    /// Break apart. The first time a picked shape wears effects it asks (`effects.breakApart`) whether the pieces keep them.
    pub(super) fn arrange_break_apart(&mut self, cx: &mut Cx, keep: Option<bool>) {
        let (picked, base) = self.arrange_base(cx);
        let ids: HashSet<String> = picked.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        if ids.is_empty() || !self.arrange_layer_ok(cx) {
            return;
        }
        let Some(keep) = keep else {
            let q = self.cmds.clone();
            let q2 = self.cmds.clone();
            let matters = picked.iter().any(wears_effects);
            let opts = AskOpts { matters: Some(matters), gently: Some(Gently::Undo(Some(Rc::new(move || q2.borrow_mut().push(ToolCmd::Edit(EditCmd::Undo)))))) };
            let _ = cx.choices.with_choice("effects.breakApart", move |v| q.borrow_mut().push(ToolCmd::Edit(EditCmd::BreakApart { keep: Some(v == "keep") })), &opts);
            return;
        };
        let merge = is_merge(cx.store);
        let Some((next, made)) = break_apart(&base, &ids, merge, keep) else { return self.says.push("This tool doesn't work on this kind of layer.".into()) };
        self.sel.cut = None;
        self.set_shapes(cx, "Break apart", next, Then::Select(made));
    }

    /// Join, Cut out, Keep the overlap or Punch a hole. Asked once, gently, whose colours the new shape wears when they differ.
    pub(super) fn arrange_combine(&mut self, cx: &mut Cx, key: &str, look: Option<LookFrom>) {
        let Some((op, label, did)) = op_of(key) else { return };
        if !self.arrange_layer_ok(cx) {
            return;
        }
        let (picked, base) = self.arrange_base(cx);
        if picked.len() < 2 {
            return self.says.push(problem_words(op, CombineProblem::Few).into());
        }
        let picked_ids: Vec<String> = picked.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        let ids: HashSet<String> = with_groups(&base, &picked_ids).into_iter().collect();
        let cache = Default::default();
        let Some(have) = Shapes::read(&base, &cache) else { return self.says.push("This tool doesn't work on this kind of layer.".into()) };
        let Some(look) = look else {
            let matters = op != CombineOp::Cut && looks_differ(&have.items, &ids);
            let (q, q2) = (self.cmds.clone(), self.cmds.clone());
            let k = key.to_string();
            let opts = AskOpts { matters: Some(matters), gently: Some(Gently::Undo(Some(Rc::new(move || q2.borrow_mut().push(ToolCmd::Edit(EditCmd::Undo)))))) };
            let _ = cx.choices.with_choice("shapes.combineLook", move |v| q.borrow_mut().push(ToolCmd::Edit(EditCmd::Combine { op: k.clone(), look: Some(v == "top") })), &opts);
            return;
        };
        let r = with_env(|env| combine_shapes(&have.items, &ids, op, look, env));
        match r {
            Err(p) => self.says.push(problem_words(op, p).into()),
            Ok(done) => {
                let next = have.settle(&done.shapes, &mut self.items.borrow_mut());
                self.sel.cut = None;
                self.says.push(done_words(op, did, done.used, done.skipped, look));
                self.set_shapes(cx, &format!("{label} shapes"), next, Then::Select(done.ids));
            }
        }
    }
}

/// The ids in the order the shapes sit (the picked ones, back to front).
fn order_like(base: &[Value], ids: Vec<String>) -> Vec<String> {
    let set: HashSet<String> = ids.into_iter().collect();
    base.iter().filter_map(|v| s(v, "id")).filter(|i| set.contains(*i)).map(String::from).collect()
}

/// Picked shapes that are in a group (for the Ungroup command's greying).
pub fn any_grouped(store: &fl_doc::store::Store) -> bool {
    selected_shapes(store).iter().any(|v| s(v, "group").is_some_and(|g| !g.is_empty()))
}

/// The seven commands under Arrange that change the picked shapes: they only queue an `EditCmd`, which the drawing tools run next frame.
pub fn register(table: &mut crate::app::shell::commands::CommandTable, store: &Rc<std::cell::RefCell<fl_doc::store::Store>>, cmds: &Rc<std::cell::RefCell<Vec<ToolCmd>>>) {
    use crate::app::shell::commands::Handler;
    let picked = |st: &Rc<std::cell::RefCell<fl_doc::store::Store>>, f: fn(&fl_doc::store::Store) -> bool| {
        let st = st.clone();
        move || st.try_borrow().map(|s| f(&s)).unwrap_or(true)
    };
    let has = |s: &fl_doc::store::Store| !s.ui().selection.is_empty();
    let push = |cmds: &Rc<std::cell::RefCell<Vec<ToolCmd>>>, c: EditCmd| {
        let q = cmds.clone();
        Handler::new(move || q.borrow_mut().push(ToolCmd::Edit(c.clone())))
    };
    table.register("arrange.group", push(cmds, EditCmd::Group).enabled(picked(store, has)));
    table.register("arrange.ungroup", push(cmds, EditCmd::Ungroup).enabled(picked(store, |s| !s.ui().selection.is_empty() && any_grouped(s))));
    table.register("arrange.breakApart", push(cmds, EditCmd::BreakApart { keep: None }).enabled(picked(store, has)));
    for (key, ..) in COMBINE {
        table.register(&format!("shapes.{key}"), push(cmds, EditCmd::Combine { op: key.to_string(), look: None }).enabled(picked(store, |s| s.ui().selection.len() >= 2 && super::commands::merge_layer(s).is_some())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::draw::{Cx, Draw};
    use fl_doc::choices::Choices;
    use fl_doc::owners::Owners;
    use fl_doc::store::{Store, UiPatch};
    use fl_pen::settings::PenSettings;
    use serde_json::json;

    fn square(id: &str, x: f64, y: f64, colour: &str) -> Value {
        let p = |a: f64, b: f64| json!({"x": a, "y": b});
        json!({"id": id, "type": "fill", "color": colour, "opacity": 1, "paths": [{"closed": true, "points": [p(x, y), p(x + 40.0, y), p(x + 40.0, y + 40.0), p(x, y + 40.0)]}]})
    }

    struct Rig {
        store: Store,
        draw: Draw,
        choices: Choices,
        pen: PenSettings,
    }

    fn rig(shapes: Vec<Value>, picked: &[&str], merge: bool) -> Rig {
        let mut layer = json!({"id": "l1", "name": "Layer 1", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "d1"}]});
        if merge {
            layer["drawMode"] = json!("merge");
        }
        let doc = json!({"id": "doc", "width": 200, "height": 200, "fps": 12, "length": 1, "layers": [layer], "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": shapes}}});
        let mut store = Store::new(doc);
        store.set_ui(UiPatch { active_layer_id: Some(Some("l1".into())), selection: Some(picked.iter().map(|s| s.to_string()).collect()), ..Default::default() });
        let (_, defs) = crate::app::shell::data::load_catalogue();
        let choices = Choices::new(Owners::new(), None);
        for d in defs {
            choices.register_choice(d);
        }
        Rig { store, draw: Draw::new(), choices, pen: PenSettings::default() }
    }

    impl Rig {
        fn run(&mut self, c: EditCmd) {
            self.draw.cmds.borrow_mut().push(ToolCmd::Edit(c));
            for _ in 0..3 {
                let mut cx = Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom: 1.0, camera: false };
                self.draw.frame(&mut cx);
            }
        }
        fn shapes(&self) -> Vec<Value> {
            active_shapes(&self.store)
        }
    }

    #[test]
    fn group_ties_the_picked_shapes_above_the_topmost_and_ungroup_frees_them() {
        let mut r = rig(vec![square("a", 0.0, 0.0, "#f00"), square("b", 100.0, 0.0, "#0f0"), square("c", 50.0, 100.0, "#00f")], &["a", "c"], false);
        r.run(EditCmd::Group);
        let ids: Vec<String> = r.shapes().iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        assert_eq!(ids, ["b", "a", "c"]);
        let g = s(&r.shapes()[1], "group").map(String::from);
        assert!(g.is_some() && s(&r.shapes()[2], "group").map(String::from) == g && s(&r.shapes()[0], "group").is_none());
        assert_eq!(r.store.ui().selection.len(), 2);
        r.run(EditCmd::Ungroup);
        assert!(r.shapes().iter().all(|v| s(v, "group").is_none()));
        r.store.undo();
        assert!(s(&r.shapes()[1], "group").is_some());
    }

    #[test]
    fn break_apart_leaves_plain_fills_and_picks_them() {
        let mut grouped = square("a", 0.0, 0.0, "#f00");
        grouped["group"] = json!("g1");
        let mut r = rig(vec![grouped, square("b", 100.0, 0.0, "#0f0")], &["a"], false);
        r.run(EditCmd::BreakApart { keep: Some(false) });
        assert!(r.shapes().iter().all(|v| s(v, "group").is_none() && s(v, "type") == Some("fill")));
        assert_eq!(r.store.ui().selection, ["a"]);
    }

    #[test]
    fn join_makes_one_shape_in_the_bottom_ones_place_and_says_so() {
        let mut r = rig(vec![square("a", 0.0, 0.0, "#f00"), square("b", 20.0, 0.0, "#0f0")], &["a", "b"], false);
        r.run(EditCmd::Combine { op: "join".into(), look: Some(false) });
        assert_eq!(r.shapes().len(), 1);
        assert_eq!(s(&r.shapes()[0], "type"), Some("path"));
        assert!(r.draw.says.iter().any(|w| w.starts_with("Joined 2 shapes. It wears the bottom shape\u{2019}s colours.")), "{:?}", r.draw.says);
        r.store.undo();
        assert_eq!(r.shapes().len(), 2);
    }

    #[test]
    fn shapes_that_do_not_touch_say_why() {
        let mut r = rig(vec![square("a", 0.0, 0.0, "#f00"), square("b", 150.0, 150.0, "#0f0")], &["a", "b"], false);
        r.run(EditCmd::Combine { op: "overlap".into(), look: Some(false) });
        assert_eq!(r.shapes().len(), 2);
        assert!(r.draw.says.iter().any(|w| w == "These shapes don\u{2019}t overlap, so there is nothing to keep."), "{:?}", r.draw.says);
        let mut one = rig(vec![square("a", 0.0, 0.0, "#f00")], &["a"], false);
        one.run(EditCmd::Combine { op: "join".into(), look: None });
        assert!(one.draw.says.iter().any(|w| w.starts_with("Pick two or more shapes first.")));
    }

    #[test]
    fn cut_out_takes_the_top_shape_out_of_the_ones_under_it() {
        let mut r = rig(vec![square("a", 0.0, 0.0, "#f00"), square("b", 20.0, 20.0, "#0f0")], &["a", "b"], false);
        r.run(EditCmd::Combine { op: "cut".into(), look: None });
        assert_eq!(r.shapes().len(), 1);
        assert!(r.draw.says.iter().any(|w| w.starts_with("Cut out 2 shapes. Each one under it keeps its colours.")), "{:?}", r.draw.says);
    }
}

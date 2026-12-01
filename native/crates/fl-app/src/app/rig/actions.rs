//! What the rig's commands, buttons and panel do (`src/rig/commands.ts`, `RigPanel.tsx`, the buttons of `Options.tsx`): each one a
//! method here, so a key, the palette, a menu and a button all do exactly the same thing. The edits themselves are `fl_doc::rig_ops`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fl_doc::choices::Choices;
use fl_doc::doc::find_layer;
use fl_doc::jv::{has, list, s, s_or_empty};
use fl_doc::rig_ops::*;
use fl_doc::rig_tool::{PoseGrab, RigCx, RigTools};
use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::store::{Store, UiPatch};
use serde_json::Value;

use crate::app::ask::{Action, ToastOpts};
use crate::app::timeline::edit::Hub;

type Sto = Rc<RefCell<Store>>;

pub struct Acts {
    pub store: Sto,
    pub tools: Rc<RefCell<RigTools>>,
    pub choices: Choices,
    pub hub: Rc<Hub>,
    pub kinds: ShapeKinds,
    /// Asked for: the name box of the picked bone should take the keyboard (the options show it and clear this).
    pub focus_name: Cell<bool>,
}

/// The bones layer to work with, as the commands see it (`currentRig(s.doc, s.ui.activeLayerId)`).
pub fn rig_of(store: &Store) -> Option<&Value> {
    current_rig(store.doc(), store.ui().active_layer_id.as_deref())
}

pub fn has_bones(store: &Store) -> bool {
    rig_of(store).is_some_and(|r| !list(&r["rig"], "bones").is_empty())
}

/// The picked bone on the bones layer now, if there is one.
pub fn picked_bone<'a>(store: &'a Store, tools: &RigTools) -> Option<&'a Value> {
    let id = tools.ui.selected.as_deref()?;
    list(&rig_of(store)?["rig"], "bones").iter().find(|b| s(b, "id") == Some(id))
}

impl Acts {
    pub fn new(store: Sto, tools: Rc<RefCell<RigTools>>, choices: Choices, hub: Rc<Hub>, kinds: ShapeKinds) -> Rc<Acts> {
        Rc::new(Acts { store, tools, choices, hub, kinds, focus_name: Cell::new(false) })
    }

    fn glide(&self) -> bool {
        self.choices.current_choice("rig.newPose").as_deref() != Some("hold")
    }

    /// `say`: the reason a thing could not be done, or what it did with a way back.
    pub fn say(&self, why_not: Option<String>, ok: Option<String>) {
        if let Some(r) = why_not {
            self.hub.say(&r);
        } else if let Some(ok) = ok {
            let hub = self.hub.clone();
            self.hub.asks.toast(&ok, ToastOpts { action: Some(Action::new("Undo", move || hub.run_command("edit.undo"))), ..Default::default() });
        }
    }

    /// Runs `f` with the tools' view of the world. None when the store is busy (a command never runs while the screen is drawn).
    fn with_cx<R>(&self, f: impl FnOnce(&mut RigTools, &mut RigCx) -> R) -> Option<R> {
        let mut store = self.store.try_borrow_mut().ok()?;
        let mut tools = self.tools.try_borrow_mut().ok()?;
        let mut cx = RigCx { store: &mut store, kinds: &self.kinds, choices: &self.choices, zoom: 1.0, hints: Vec::new() };
        let r = f(&mut tools, &mut cx);
        let hints = std::mem::take(&mut cx.hints);
        drop(cx);
        drop(tools);
        drop(store);
        for h in hints {
            self.hub.say(&h);
        }
        Some(r)
    }

    fn set_tool(&self, id: &str) {
        if let Ok(mut s) = self.store.try_borrow_mut() {
            s.set_ui(UiPatch { tool: Some(id.to_string()), ..Default::default() });
        }
    }

    // ------------------------------------------------------------ commands

    /// `rig.addBones`: makes a layer for the bones (if there is none yet) and picks the Bone tool.
    pub fn add_bones(&self) {
        if let Ok(mut s) = self.store.try_borrow_mut() {
            ensure_rig(&mut s);
        }
        self.set_tool("bone");
    }

    /// `rig.autoAttach`.
    pub fn auto_attach(&self) {
        let n = self.store.try_borrow_mut().map(|mut s| auto_attach(&mut s, &self.kinds, None)).unwrap_or(0);
        if n > 0 {
            self.say(None, Some(format!("Attached {n} part{} to the nearest bones.", if n == 1 { "" } else { "s" })));
        } else {
            self.say(Some("Every layer with a drawing is already attached. Change one in the Rig panel.".into()), None);
        }
    }

    /// Whether `rig.bendLayer` has a layer to work on: the active one, if it isn't a bones layer or a tilemap.
    pub fn can_bend(store: &Store) -> bool {
        let l = find_layer(store.doc(), store.ui().active_layer_id.as_deref());
        has_bones(store) && l.is_some_and(|l| !fl_doc::rig::is_rig_layer(Some(l)) && s(l, "kind") != Some("tilemap"))
    }

    /// `rig.bendLayer`: the active layer bends smoothly with every bone near it.
    pub fn bend_layer(&self) {
        let Ok(mut st) = self.store.try_borrow_mut() else { return };
        let (Some(rig), Some(layer)) = (rig_of(&st).map(|r| s_or_empty(r, "id").to_string()), find_layer(st.doc(), st.ui().active_layer_id.as_deref()).map(|l| (s_or_empty(l, "id").to_string(), s_or_empty(l, "name").to_string()))) else { return };
        let cover = art_coverage(st.doc(), &layer.0, st.ui().frame);
        let r = bend_layer(&mut st, &self.kinds, &layer.0, &rig, cover.as_deref());
        drop(st);
        self.say(r.clone(), r.is_none().then(|| format!("{} now bends with the bones.", layer.1)));
    }

    /// `rig.bendLayer` for a named layer (the Rig panel's Bends with the bones).
    pub fn bend_named(&self, layer_id: &str, rig_id: &str) {
        let Ok(mut st) = self.store.try_borrow_mut() else { return };
        let cover = art_coverage(st.doc(), layer_id, st.ui().frame);
        let r = bend_layer(&mut st, &self.kinds, layer_id, rig_id, cover.as_deref());
        drop(st);
        if let Some(r) = r {
            self.hub.say(&r);
        }
    }

    pub fn paint_weights(&self) {
        self.set_tool("weights");
    }

    pub fn smooth_weights(&self) {
        let r = self.store.try_borrow_mut().ok().and_then(|mut s| smooth_active(&mut s));
        self.say(r, None);
    }

    pub fn normalise_weights(&self) {
        let r = self.store.try_borrow_mut().ok().and_then(|mut s| normalise_active(&mut s));
        let ok = r.is_none().then(|| "Every point now follows its bones by 100% in total.".to_string());
        self.say(r, ok);
    }

    pub fn detach_layer(&self) {
        let Ok(mut st) = self.store.try_borrow_mut() else { return };
        let Some((id, rig)) = find_layer(st.doc(), st.ui().active_layer_id.as_deref()).filter(|l| has(l, "bind")).map(|l| (s_or_empty(l, "id").to_string(), s_or_empty(&l["bind"], "rig").to_string())) else { return };
        attach_layer(&mut st, &id, &rig, None);
    }

    pub fn attach_to(&self, layer_id: &str, rig_id: &str, bone: Option<&str>) {
        if let Ok(mut st) = self.store.try_borrow_mut() {
            attach_layer(&mut st, layer_id, rig_id, bone);
        }
    }

    pub fn save_pose(&self) {
        let r = self.store.try_borrow_mut().ok().and_then(|mut s| save_pose(&mut s, None));
        let ok = r.is_none().then(|| "Saved the pose in the Rig panel.".to_string());
        self.say(r, ok);
    }

    pub fn mirror_pose(&self) {
        let g = self.glide();
        let r = self.store.try_borrow_mut().ok().and_then(|mut s| mirror_current_pose(&mut s, g));
        self.say(r, None);
    }

    pub fn swap_sides(&self) {
        let g = self.glide();
        let r = self.store.try_borrow_mut().ok().and_then(|mut s| swap_current_sides(&mut s, g));
        self.say(r, None);
    }

    pub fn reset_pose(&self) {
        let g = self.glide();
        let r = self.store.try_borrow_mut().ok().and_then(|mut s| reset_pose(&mut s, None, g));
        self.say(r, None);
    }

    pub fn apply_pose(&self, id: &str, mirrored: bool) {
        let g = self.glide();
        let r = self.store.try_borrow_mut().ok().and_then(|mut s| apply_saved_pose(&mut s, id, mirrored, g));
        self.say(r, None);
    }

    pub fn rename_pose(&self, id: &str, name: &str) {
        if let Ok(mut s) = self.store.try_borrow_mut() {
            rename_saved_pose(&mut s, id, name);
        }
    }

    pub fn delete_pose(&self, id: &str) {
        if let Ok(mut s) = self.store.try_borrow_mut() {
            delete_saved_pose(&mut s, id);
        }
    }

    pub fn toggle_pin(&self) {
        let Ok(mut st) = self.store.try_borrow_mut() else { return };
        let tools = self.tools.borrow();
        let Some(b) = picked_bone(&st, &tools).cloned() else { return };
        let rig = rig_of(&st).map(|r| s_or_empty(r, "id").to_string()).unwrap_or_default();
        set_pin(&mut st, &rig, s_or_empty(&b, "id"), !has(&b, "pin"));
    }

    pub fn set_pin_of(&self, bone: &str, pin: bool) {
        let Ok(mut st) = self.store.try_borrow_mut() else { return };
        let Some(rig) = rig_of(&st).map(|r| s_or_empty(r, "id").to_string()) else { return };
        set_pin(&mut st, &rig, bone, pin);
    }

    pub fn rename_bone_of(&self, bone: &str, name: &str) {
        let Ok(mut st) = self.store.try_borrow_mut() else { return };
        let Some(rig) = rig_of(&st).map(|r| s_or_empty(r, "id").to_string()) else { return };
        rename_bone(&mut st, &rig, bone, name);
    }

    pub fn pick(&self, bone: Option<&str>) {
        self.tools.borrow_mut().ui.selected = bone.map(str::to_string);
    }

    pub fn delete_bone(&self) {
        self.with_cx(|t, cx| t.delete_selected_bone(cx));
    }

    pub fn delete_branch(&self) {
        let Ok(mut st) = self.store.try_borrow_mut() else { return };
        let mut tools = self.tools.borrow_mut();
        let Some(b) = picked_bone(&st, &tools).cloned() else { return };
        let rig = rig_of(&st).map(|r| s_or_empty(r, "id").to_string()).unwrap_or_default();
        delete_bone(&mut st, &rig, s_or_empty(&b, "id"), true);
        tools.ui.selected = None;
    }

    pub fn add_child_bone(&self) {
        self.with_cx(|t, cx| t.add_next_bone(cx));
    }

    pub fn rename_picked(&self) {
        let tool = self.store.borrow().ui().tool.clone();
        if !["bone", "bone-edit", "bone-remove"].contains(&tool.as_str()) {
            self.set_tool("bone-edit");
        }
        self.focus_name.set(true);
    }

    pub fn pick_step(&self, parent: bool) {
        let Ok(st) = self.store.try_borrow() else { return };
        let mut tools = self.tools.borrow_mut();
        let Some(rig) = rig_of(&st) else { return };
        let Some(id) = tools.ui.selected.clone() else { return };
        if let Some(next) = fl_doc::rig_tools::step_bone(&rig["rig"], &id, parent) {
            tools.ui.selected = Some(next);
        }
    }

    pub fn set_grab(&self, g: PoseGrab) {
        self.tools.borrow_mut().ui.grab = g;
        if self.store.borrow().ui().tool != "pose" {
            self.set_tool("pose");
        }
    }

    pub fn toggle_look(&self) {
        use fl_doc::rig_tool::BoneLook;
        let mut t = self.tools.borrow_mut();
        t.ui.look = if t.ui.look == BoneLook::Capsule { BoneLook::Kite } else { BoneLook::Capsule };
    }

    // ------------------------------------------------------------ what the commands need to know

    pub fn selected_bone_exists(&self) -> bool {
        let (Ok(st), Ok(t)) = (self.store.try_borrow(), self.tools.try_borrow()) else { return true };
        picked_bone(&st, &t).is_some()
    }

    pub fn picked_has_parent(&self) -> bool {
        let (Ok(st), Ok(t)) = (self.store.try_borrow(), self.tools.try_borrow()) else { return true };
        picked_bone(&st, &t).is_some_and(|b| s(b, "parent").is_some())
    }

    pub fn picked_has_child(&self) -> bool {
        let (Ok(st), Ok(t)) = (self.store.try_borrow(), self.tools.try_borrow()) else { return true };
        let (Some(rig), Some(id)) = (rig_of(&st), t.ui.selected.as_deref()) else { return false };
        list(&rig["rig"], "bones").iter().any(|b| s(b, "parent") == Some(id))
    }

    /// Whether the Delete key should take a bone away: a bone tool is out with a bone picked.
    pub fn delete_is_bone(&self) -> bool {
        let (Ok(st), Ok(t)) = (self.store.try_borrow(), self.tools.try_borrow()) else { return false };
        ["bone", "bone-edit", "bone-remove", "pose"].contains(&st.ui().tool.as_str()) && picked_bone(&st, &t).is_some()
    }

    pub fn bone_count(&self) -> usize {
        self.store.try_borrow().ok().and_then(|s| rig_of(&s).map(|r| list(&r["rig"], "bones").len())).unwrap_or(0)
    }

    pub fn weight_target(&self) -> bool {
        self.store.try_borrow().map(|s| paint_target(s.doc(), s.ui().active_layer_id.as_deref()).is_some()).unwrap_or(true)
    }

    pub fn frame_bone_stretch(&self) -> Option<f64> {
        let st = self.store.try_borrow().ok()?;
        let t = self.tools.try_borrow().ok()?;
        let rig = rig_of(&st)?;
        let id = t.ui.selected.as_deref()?;
        if !list(&rig["rig"], "bones").iter().any(|b| s(b, "id") == Some(id)) {
            return None;
        }
        let pose = fl_doc::rig::rig_pose_at(st.doc(), rig, st.ui().frame);
        Some(fl_doc::rig::stretch_of(pose.get(id)))
    }

    /// The Squash and stretch slider: the picked bone's length on this frame.
    pub fn set_stretch_picked(&self, v: f64) {
        let g = self.glide();
        let Ok(mut st) = self.store.try_borrow_mut() else { return };
        let t = self.tools.borrow();
        let (Some(rig), Some(id)) = (rig_of(&st).cloned(), t.ui.selected.clone()) else { return };
        let pose = current_pose(&st, &rig);
        let next = fl_doc::rig_tools::set_stretch(&pose, &id, v);
        set_pose(&mut st, s_or_empty(&rig, "id"), &next, "Squash and stretch", Some(&format!("rig-stretch-{id}")), g);
    }
}

/// Which squares of a mesh have art in them (`artCoverage`): the layer's drawing drawn small once, then looked up. None when there is nothing to
/// draw, so every square counts.
pub fn art_coverage(doc: &Value, layer_id: &str, frame: f64) -> Option<Box<dyn Fn(f64, f64, f64, f64) -> bool>> {
    let layer = find_layer(doc, Some(layer_id))?;
    let (dw, dh) = (fl_doc::jv::f_or(doc, "width", 1.0), fl_doc::jv::f_or(doc, "height", 1.0));
    let k = 1f64.min(512.0 / dw.max(dh));
    let (w, h) = ((dw * k).ceil().max(1.0) as usize, (dh * k).ceil().max(1.0) as usize);
    // Only this layer, shown, on a see-through page, looked at straight on.
    let mut only = layer.clone();
    only["visible"] = Value::Bool(true);
    only["opacity"] = Value::from(1);
    let mut lone = doc.clone();
    lone["layers"] = Value::Array(vec![only]);
    lone["width"] = Value::from(dw);
    let opts = fl_render::scene::RenderOptions { background: false, include_hidden: true, camera: false, ..Default::default() };
    let img = fl_render::render_frame_cpu(&lone, frame, k, &opts).ok()?;
    let (iw, ih) = (img.width as usize, img.height as usize);
    let (w, h) = (w.min(iw).max(1), h.min(ih).max(1));
    let px = img.rgba;
    Some(Box::new(move |x, y, cw, ch| {
        let x0 = ((x * k).floor() as i64 - 1).max(0);
        let y0 = ((y * k).floor() as i64 - 1).max(0);
        let x1 = (((x + cw) * k).ceil() as i64 + 1).min(w as i64 - 1);
        let y1 = (((y + ch) * k).ceil() as i64 + 1).min(h as i64 - 1);
        (y0..=y1).any(|j| (x0..=x1).any(|i| px[(j as usize * iw + i as usize) * 4 + 3] > 8))
    }))
}

#[cfg(test)]
mod coverage_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_squares_with_art_in_them_count() {
        let doc = json!({"width": 200, "height": 100, "fps": 12, "length": 1, "background": "#ffffff",
            "layers": [{"id": "l", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "d"}]}],
            "drawings": {"d": {"id": "d", "kind": "vector", "shapes": [{"id": "s", "type": "path", "paths": [{"closed": true, "points": [{"x": 10, "y": 10}, {"x": 60, "y": 10}, {"x": 60, "y": 60}, {"x": 10, "y": 60}]}], "fill": "#ff0000", "stroke": null, "opacity": 1}]}}});
        let cover = art_coverage(&doc, "l", 0.0).expect("a drawing to look at");
        assert!(cover(20.0, 20.0, 14.0, 14.0), "a square inside the shape");
        assert!(!cover(150.0, 40.0, 14.0, 14.0), "a square far from it has none");
    }
}

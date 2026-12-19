//! Saved selections (`src/select/saved.ts`, `saved-commands.ts`, `SavedDialog.tsx`): a selection kept under a name, to bring back later, even
//! after you've picked something else or reopened the file. Shapes are kept by their ids on the layer they were on; each save, rename and
//! delete is an undo step on the document, since the list is saved in the file. A pixel selection is kept as runs of cover (`fl_pixel::saved`),
//! saved and brought back by the drawing tools, which hold the selection (`EditCmd::SavePixels`, `EditCmd::LoadPixels`).

use super::cmds::EditCmd;
use super::state::{Ask, EditState};
use crate::app::draw::clip::ToolCmd;
use crate::app::ask::ToastOpts;
use crate::app::draw::clip::selected_shapes;
use crate::app::files::ui;
use crate::app::prefs::widgets::{btn_size, button, cr, Btn, Cx};
use crate::app::shell::theme::font;
use crate::app::shell::Shell;
use egui::{pos2, vec2, Color32, Context, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::doc::uid;
use fl_doc::jv::{list, s};
use fl_doc::select::existing_selection;
use fl_doc::store::{Store, UiPatch, UpdateOpts};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// The most selections one document keeps, and the longest a name can be.
pub const MAX_SAVED: usize = 60;
pub const MAX_NAME: usize = 60;

pub fn clean_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_NAME).collect()
}

/// A name nobody has used yet: "Selection 3", or the wanted one with a number on it when that is taken.
pub fn free_name(taken: &[String], wanted: &str) -> String {
    let used: Vec<String> = taken.iter().map(|t| t.to_lowercase()).collect();
    let cleaned = clean_name(wanted);
    let base = if cleaned.is_empty() { "Selection".to_string() } else { cleaned };
    if !wanted.is_empty() && !used.contains(&base.to_lowercase()) {
        return base;
    }
    let mut n = if wanted.is_empty() { 1 } else { 2 };
    loop {
        let t = format!("{base} {n}");
        if !used.contains(&t.to_lowercase()) {
            return t;
        }
        n += 1;
    }
}

/// A short line saying what a saved selection holds, for the list.
pub fn describe(e: &Value) -> String {
    if s(e, "kind") == Some("shapes") {
        let n = list(e, "ids").len();
        return format!("{n} shape{}", if n == 1 { "" } else { "s" });
    }
    fl_pixel::saved::describe_pixels(e)
}

/// What the list holds now.
pub fn saved_list(doc: &Value) -> Vec<Value> {
    list(doc, "selections").to_vec()
}

/// Keeps the picked shapes under a name. The entry, or the plain words for why not.
pub fn save_selection(store: &mut Store, name: &str) -> Result<Value, String> {
    let all = saved_list(store.doc());
    if all.len() >= MAX_SAVED {
        return Err(format!("A document keeps up to {MAX_SAVED} saved selections. Delete one you don't need first."));
    }
    let ids: Vec<String> = selected_shapes(store).iter().filter_map(|v| s(v, "id").map(String::from)).collect();
    if ids.is_empty() {
        return Err("Select something first (pixels with the Select tool, or shapes on a vector layer), then save it.".into());
    }
    let taken: Vec<String> = all.iter().filter_map(|e| s(e, "name").map(String::from)).collect();
    let entry = json!({"id": uid("sel"), "name": free_name(&taken, name), "kind": "shapes", "layerId": store.ui().active_layer_id, "ids": ids});
    push_saved(store, entry.clone());
    Ok(entry)
}

/// Adds an entry to the document's list of saved selections, as one undo step.
pub fn push_saved(store: &mut Store, entry: Value) {
    store.update(
        "Save selection",
        move |d| {
            let has = d.get(&[]).and_then(|r| r.get("selections")).is_some_and(Value::is_array);
            if has {
                d.append(&fl_doc::path!["selections"], entry);
            } else {
                d.put_key(&[], "selections", Some(json!([entry])));
            }
        },
        UpdateOpts::default(),
    );
}

/// Is the layer you're on a pixel layer (so a selection is made of pixels)?
pub fn on_pixel_layer(store: &Store) -> bool {
    fl_doc::doc::find_layer(store.doc(), store.ui().active_layer_id.as_deref()).is_some_and(|l| s(l, "kind") == Some("pixel"))
}

/// How a saved selection joins the one there now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum How {
    Replace,
    Add,
    Subtract,
}

/// Brings a saved selection back. Plain words for what happened, or for why it could not.
pub fn load_selection(store: &mut Store, id: &str, how: How) -> Result<Option<String>, String> {
    let Some(saved) = saved_list(store.doc()).into_iter().find(|e| s(e, "id") == Some(id)) else { return Err("That selection is not in this document any more.".into()) };
    if s(&saved, "kind") != Some("shapes") {
        return Err("Pick a pixel layer first: this selection is made of pixels.".into());
    }
    let layer_id = s(&saved, "layerId").map(String::from);
    let layer = layer_id.as_deref().and_then(|l| fl_doc::doc::find_layer(store.doc(), Some(l)));
    if layer.is_none_or(|l| s(l, "kind") != Some("vector")) {
        return Err("The layer those shapes were on is gone.".into());
    }
    let ids: Vec<String> = list(&saved, "ids").iter().filter_map(|v| v.as_str().map(String::from)).collect();
    let keep = existing_selection(store.doc(), layer_id.as_deref(), store.ui().frame, &ids);
    if keep.is_empty() {
        return Err("Those shapes are not on this frame any more.".into());
    }
    let have: Vec<String> = if store.ui().active_layer_id == layer_id { store.ui().selection.clone() } else { Vec::new() };
    let next: Vec<String> = match how {
        How::Replace => keep.clone(),
        How::Add => {
            let mut v = have;
            for k in &keep {
                if !v.contains(k) {
                    v.push(k.clone());
                }
            }
            v
        }
        How::Subtract => have.into_iter().filter(|x| !keep.contains(x)).collect(),
    };
    store.set_ui(UiPatch { active_layer_id: Some(layer_id), selection: Some(next), ..Default::default() });
    Ok((keep.len() < ids.len()).then(|| format!("{} of the shapes are gone, so the rest came back.", ids.len() - keep.len())))
}

pub fn delete_selection(store: &mut Store, id: &str) {
    let rest: Vec<Value> = saved_list(store.doc()).into_iter().filter(|e| s(e, "id") != Some(id)).collect();
    store.update("Delete saved selection", move |d| void(d.put_key(&[], "selections", if rest.is_empty() { None } else { Some(Value::Array(rest)) })), UpdateOpts::default());
}

/// Gives a saved selection a new name, tidied (`renameSelection`). An empty name leaves it as it was.
pub fn rename_selection(store: &mut Store, id: &str, name: &str) {
    let nm = clean_name(name);
    if nm.is_empty() {
        return;
    }
    let mut all = saved_list(store.doc());
    let Some(e) = all.iter_mut().find(|e| s(e, "id") == Some(id)) else { return };
    if s(e, "name") == Some(nm.as_str()) {
        return;
    }
    e["name"] = Value::String(nm);
    store.update("Rename saved selection", move |d| void(d.put_key(&[], "selections", Some(Value::Array(all)))), UpdateOpts::default());
}

fn void(_: bool) {}

// ---------------------------------------------------------------- the window

pub struct SavedWindow {
    store: Rc<RefCell<Store>>,
    open: Option<Form>,
    /// The drawing tools' queue: pixel selections are saved and brought back there, where the selection lives.
    cmds: super::commands::Queue,
}

struct Form {
    name: String,
    /// Opened by Save the selection: the name box has the keyboard.
    naming: bool,
    focused: bool,
    /// The row being renamed: its id and the new name so far, and whether the box has had the keyboard yet.
    renaming: Option<(String, String, bool)>,
}

enum Do {
    Save,
    Load(String, How),
    Delete(String),
    Rename(String, String),
    StartRename(String, String),
    Close,
}

impl SavedWindow {
    pub fn new(store: Rc<RefCell<Store>>, cmds: super::commands::Queue) -> SavedWindow {
        SavedWindow { store, open: None, cmds }
    }

    /// `pixels_picked`: the drawing tools hold a pixel selection (or lifted pixels) now.
    pub fn show(&mut self, ctx: &Context, shell: &mut Shell, state: &EditState, pixels_picked: bool) {
        let asks: Vec<Ask> = std::mem::take(&mut *state.asks.borrow_mut());
        for a in asks {
            match a {
                Ask::Saved => self.open = Some(Form { name: String::new(), naming: false, focused: false, renaming: None }),
                Ask::SaveSelection => self.open = Some(Form { name: String::new(), naming: true, focused: false, renaming: None }),
                other => state.asks.borrow_mut().push(other),
            }
        }
        let Some(mut fm) = self.open.take() else { return };
        let (pal, look) = (shell.palette().clone(), shell.look());
        let rows = saved_list(self.store.borrow().doc());
        let mut act = None::<Do>;
        ui::raise(ctx, "saved-selections");
        if ui::backdrop(ctx, &pal, "saved-selections") {
            act = Some(Do::Close);
        } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            // Escape takes back a rename first, then closes.
            if fm.renaming.take().is_none() {
                act = Some(Do::Close);
            }
        }
        let on_pixels = { let st = self.store.borrow(); on_pixel_layer(&st) };
        let can_save = if on_pixels { pixels_picked } else { let st = self.store.borrow(); !selected_shapes(&st).is_empty() };
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        ui::window(ctx, &mut cx, "saved-selections", 520.0, true, |ui, cx| body(ui, cx, &mut fm, &rows, can_save, &mut act));
        let mut keep_open = true;
        match act {
            None => {}
            Some(Do::Close) => keep_open = false,
            Some(Do::Save) if on_pixels => {
                self.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::SavePixels(fm.name.clone())));
                fm.name.clear();
                fm.naming = false;
            }
            Some(Do::Save) => {
                let r = save_selection(&mut self.store.borrow_mut(), &fm.name);
                match r {
                    Ok(e) => {
                        shell.asks.toast(&format!("Saved the selection as \"{}\".", s(&e, "name").unwrap_or("")), ToastOpts { kind: Some(crate::app::ask::Kind::Success), ..Default::default() });
                        fm.name.clear();
                        fm.naming = false;
                    }
                    Err(m) => {
                        shell.asks.toast(&m, ToastOpts::default());
                    }
                }
            }
            Some(Do::Load(id, how)) if saved_list(self.store.borrow().doc()).iter().any(|e| s(e, "id") == Some(id.as_str()) && s(e, "kind") == Some("pixels")) => {
                self.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::LoadPixels { id, how }));
                keep_open = false;
            }
            Some(Do::Load(id, how)) => match load_selection(&mut self.store.borrow_mut(), &id, how) {
                Ok(note) => {
                    if let Some(n) = note {
                        shell.asks.toast(&n, ToastOpts::default());
                    }
                    keep_open = false;
                }
                Err(m) => {
                    shell.asks.toast(&m, ToastOpts::default());
                }
            },
            Some(Do::Delete(id)) => delete_selection(&mut self.store.borrow_mut(), &id),
            Some(Do::Rename(id, name)) => {
                rename_selection(&mut self.store.borrow_mut(), &id, &name);
                fm.renaming = None;
            }
            Some(Do::StartRename(id, name)) => fm.renaming = Some((id, name, false)),
        }
        if keep_open {
            self.open = Some(fm);
        }
    }
}

fn body(ui: &mut Ui, cx: &mut Cx, fm: &mut Form, rows: &[Value], can_save: bool, act: &mut Option<Do>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = 520.0 - 44.0;
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Saved selections", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 6.0);
        ui::words(ui, "Give what is selected a name, then bring it back whenever you like, even after you've picked something else or reopened the file.", 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 12.0);
        // Name and keep what is selected now.
        let (row, _) = ui.allocate_exact_size(vec2(inner, m.control_h + 2.0), Sense::hover());
        let save_b = Btn::new("Save");
        let sw = btn_size(ui, cx, &save_b).x;
        let box_r = Rect::from_min_size(row.min, vec2(inner - sw - 8.0, m.control_h + 2.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(box_r));
        let resp = ui::input(&mut child, cx, Id::unique("saved-name"), &mut fm.name, box_r.width(), if can_save { "Name this selection (or leave empty)" } else { "Select pixels or shapes to save them" });
        if fm.naming && !fm.focused {
            resp.request_focus();
            fm.focused = true;
        }
        let mut prim = save_b;
        prim.primary = true;
        let br = Rect::from_min_size(pos2(row.right() - sw, row.top()), vec2(sw, m.control_h));
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if (button(ui, cx, Id::unique("saved-save"), br, &prim, can_save) || (enter && can_save)) && act.is_none() {
            *act = Some(Do::Save);
        }
        ui::gap(ui, 14.0);
        if rows.is_empty() {
            ui::words(ui, "Nothing saved in this document yet.", 600, m.fs, pal.faint, look, inner);
            ui::gap(ui, 8.0);
        }
        for (i, e) in rows.iter().enumerate() {
            let id = s(e, "id").unwrap_or("").to_string();
            let h = 44.0;
            let (r, _) = ui.allocate_exact_size(vec2(inner, h), Sense::hover());
            ui.painter().rect_filled(r, cr(m.radius_small), pal.raised);
            ui.painter().rect_stroke(r, cr(m.radius_small), Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
            // Shape and pixel selections alike can be brought back, added or taken away, and renamed.
            let mut btns: Vec<(&str, Do)> = vec![("Bring back", Do::Load(id.clone(), How::Replace)), ("Add", Do::Load(id.clone(), How::Add)), ("Take away", Do::Load(id.clone(), How::Subtract))];
            btns.push(("Rename", Do::StartRename(id.clone(), s(e, "name").unwrap_or("Selection").to_string())));
            let mut x = r.right() - 10.0;
            let renaming_here = fm.renaming.as_ref().is_some_and(|(rid, _, _)| *rid == id);
            let del = Btn::new("Delete").small().quiet();
            let dw = btn_size(ui, cx, &del).x;
            x -= dw;
            if button(ui, cx, Id::unique(("saved-del", i)), Rect::from_min_size(pos2(x, r.center().y - 12.0), vec2(dw, 24.0)), &del, true) {
                *act = Some(Do::Delete(id.clone()));
            }
            for (label, what) in btns.into_iter().rev() {
                let b = Btn::new(label).small();
                let w = btn_size(ui, cx, &b).x;
                x -= w + 6.0;
                if button(ui, cx, Id::unique(("saved", i, label)), Rect::from_min_size(pos2(x, r.center().y - 12.0), vec2(w, 24.0)), &b, true) {
                    *act = Some(what);
                }
            }
            let name = s(e, "name").unwrap_or("Selection");
            if renaming_here {
                // The name turns into a box: Enter keeps it, Escape takes it back, and so does a click away (as today's blur keeps it).
                let box_r = Rect::from_min_size(pos2(r.left() + 8.0, r.top() + 7.0), vec2((x - r.left() - 20.0).max(80.0), m.control_h));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(box_r));
                if let Some((_, text, focused)) = fm.renaming.as_mut() {
                    let resp = ui::input(&mut child, cx, Id::unique("saved-rename"), text, box_r.width(), "New name");
                    if !*focused {
                        resp.request_focus();
                        *focused = true;
                    }
                    *text = text.chars().take(MAX_NAME).collect();
                    if resp.lost_focus() && act.is_none() {
                        if !ui.input(|i| i.key_pressed(Key::Escape)) && (ui.input(|i| i.key_pressed(Key::Enter)) || crate::app::controls::away_keeps()) {
                            *act = Some(Do::Rename(id.clone(), text.clone()));
                        } else {
                            fm.renaming = None;
                        }
                    }
                }
            } else {
                let g = ui.painter().layout_no_wrap(name.to_string(), font(look, 700, m.fs), pal.text);
                ui.painter().galley(pos2(r.left() + 12.0, r.top() + 7.0), g, Color32::PLACEHOLDER);
                let g = ui.painter().layout_no_wrap(describe(e), font(look, 400, m.fs_small), pal.muted);
                ui.painter().galley(pos2(r.left() + 12.0, r.top() + 24.0), g, Color32::PLACEHOLDER);
            }
            ui::gap(ui, 6.0);
        }
    });
    ui::line(ui, &pal, 520.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            if ui::io_btn(ui, cx, Id::unique("saved-done"), "Done", true, false) {
                *act = Some(Do::Close);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Value {
        json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 400, "height": 300, "fps": 12, "length": 24, "background": "#ffffff",
            "layers": [{"id": "L1", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 24, "drawingId": "d1"}]}],
            "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [
                {"id": "a", "type": "path", "paths": [{"closed": true, "points": [{"x": 0, "y": 0}, {"x": 10, "y": 0}, {"x": 10, "y": 10}]}], "fill": "#f00", "stroke": null, "opacity": 1},
                {"id": "b", "type": "path", "paths": [{"closed": true, "points": [{"x": 20, "y": 0}, {"x": 30, "y": 0}, {"x": 30, "y": 10}]}], "fill": "#0f0", "stroke": null, "opacity": 1}]}},
            "clips": [], "markers": [], "swatches": []})
    }

    fn store() -> Store {
        let mut s = Store::new(doc());
        s.set_ui(UiPatch { active_layer_id: Some(Some("L1".into())), selection: Some(vec!["a".into(), "b".into()]), ..Default::default() });
        s
    }

    #[test]
    fn names_stay_short_and_free() {
        assert_eq!(clean_name("  hair   and  sky "), "hair and sky");
        assert_eq!(free_name(&[], ""), "Selection 1");
        assert_eq!(free_name(&["Selection 1".into()], ""), "Selection 2");
        assert_eq!(free_name(&["Hair".into()], "hair"), "hair 2");
        assert_eq!(free_name(&["Hair".into()], "Sky"), "Sky");
    }

    #[test]
    fn a_selection_is_kept_and_comes_back() {
        let mut s = store();
        let e = save_selection(&mut s, "Both").unwrap();
        assert_eq!(e["ids"], json!(["a", "b"]));
        assert_eq!(s.undo_label().as_deref(), Some("Save selection"));
        s.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        let id = s_id(&e);
        load_selection(&mut s, &id, How::Replace).unwrap();
        assert_eq!(s.ui().selection, ["a", "b"]);
        s.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        load_selection(&mut s, &id, How::Subtract).unwrap();
        assert!(s.ui().selection.is_empty());
        s.undo();
        delete_selection(&mut s, &id);
        assert!(saved_list(s.doc()).is_empty());
    }

    fn s_id(e: &Value) -> String {
        e["id"].as_str().unwrap().to_string()
    }

    #[test]
    fn nothing_selected_says_so_and_a_missing_layer_says_so() {
        let mut s = store();
        s.set_ui(UiPatch { selection: Some(vec![]), ..Default::default() });
        assert!(save_selection(&mut s, "x").unwrap_err().starts_with("Select something first"));
        s.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        let e = save_selection(&mut s, "x").unwrap();
        s.update("Gone", |d| void(d.put_key(&[], "layers", Some(json!([])))), UpdateOpts::default());
        assert_eq!(load_selection(&mut s, &s_id(&e), How::Replace).unwrap_err(), "The layer those shapes were on is gone.");
    }

    #[test]
    fn a_rename_is_tidied_kept_and_undoable() {
        let mut s = store();
        s.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        let e = save_selection(&mut s, "x").unwrap();
        rename_selection(&mut s, &s_id(&e), "  the   head ");
        assert_eq!(saved_list(s.doc())[0]["name"], "the head");
        rename_selection(&mut s, &s_id(&e), "   ");
        assert_eq!(saved_list(s.doc())[0]["name"], "the head");
        s.undo();
        assert_eq!(saved_list(s.doc())[0]["name"], "x");
    }
}

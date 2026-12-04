//! Undo, Redo and the history jumps, driven the way a person does it: egui key events into the shell, which reads the keys, asks the
//! table and runs the handler. Nothing here calls a handler directly.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use egui::{pos2, Event, Key, Modifiers, RawInput, Rect};
use fl_doc::store::{Store, UiPatch, UpdateOpts};
use serde_json::json;

use super::{register, undo_words, UndoFirst, UndoHooks};
use crate::app::shell::prefs::Prefs;
use crate::app::shell::Shell;

fn doc() -> serde_json::Value {
    json!({
        "format": "frameling", "version": 5, "id": "d", "name": "Untitled", "width": 400, "height": 300, "fps": 12, "length": 24,
        "background": "#ffffff", "clips": [], "markers": [], "swatches": [],
        "layers": [{"id": "l1", "name": "Layer 1", "kind": "vector", "visible": true, "locked": false, "opacity": 1,
            "cels": [{"id": "c1", "start": 0, "length": 24, "drawingId": "d1"}]}],
        "drawings": {"d1": {"kind": "vector", "shapes": [{"id": "s1"}]}}
    })
}

struct Rig {
    ctx: egui::Context,
    shell: Shell,
    store: Rc<RefCell<Store>>,
    hooks: Rc<UndoHooks>,
}

fn rig(keys: &str) -> Rig {
    let ctx = egui::Context::default();
    let mut shell = Shell::with_prefs(&ctx, Prefs { keymap_set: keys.into(), ..Prefs::default() }, false);
    let store = Rc::new(RefCell::new(Store::new(doc())));
    let hooks = Rc::new(UndoHooks::default());
    register(&mut shell.commands, &store, &hooks);
    let mut r = Rig { ctx, shell, store, hooks };
    r.frame(vec![]);
    r
}

fn press(key: Key, m: Modifiers) -> Event {
    Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: m }
}

/// The app's Mod key: Cmd on a Mac, Ctrl elsewhere.
fn ctrl() -> Modifiers {
    if cfg!(target_os = "macos") { Modifiers { mac_cmd: true, command: true, ..Default::default() } } else { Modifiers { ctrl: true, command: true, ..Default::default() } }
}

impl Rig {
    /// One frame of the shell with these events. A key is let go in the same frame, so the next press is a fresh one.
    fn frame(&mut self, mut events: Vec<Event>) {
        let ups: Vec<Event> = events
            .iter()
            .filter_map(|e| match e {
                Event::Key { key, physical_key, pressed: true, modifiers, .. } => Some(Event::Key { key: *key, physical_key: *physical_key, pressed: false, repeat: false, modifiers: *modifiers }),
                _ => None,
            })
            .collect();
        events.extend(ups);
        let raw = RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1400.0, 900.0))), events, ..Default::default() };
        let shell = &mut self.shell;
        let mut out = self.ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            shell.begin(&ctx);
            shell.top_bar(ui);
            shell.overlays(&ctx);
        });
        out.textures_delta.clear();
    }

    /// A frame with exactly these events and nothing let go: a key held down gives repeats only while it stays down.
    fn frame_held(&mut self, events: Vec<Event>) {
        let raw = RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1400.0, 900.0))), events, ..Default::default() };
        let shell = &mut self.shell;
        let mut out = self.ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            shell.begin(&ctx);
            shell.top_bar(ui);
            shell.overlays(&ctx);
        });
        out.textures_delta.clear();
    }

    fn key(&mut self, key: Key, m: Modifiers) {
        self.frame(vec![press(key, m)]);
    }

    /// A stroke: one step called "Draw stroke" that adds a shape.
    fn draw(&self, id: &str) {
        let id = id.to_string();
        self.store.borrow_mut().update("Draw stroke", move |d| {
            d.append(&fl_doc::path!["drawings", "d1", "shapes"], json!({"id": id}));
        }, UpdateOpts::default());
    }

    fn shapes(&self) -> Vec<String> {
        let st = self.store.borrow();
        st.doc()["drawings"]["d1"]["shapes"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap().to_string()).collect()
    }

    fn label(&self, id: &str) -> String {
        let c = self.shell.registry.get_command(id).unwrap();
        self.shell.label_of(&c)
    }

    fn enabled(&self, id: &str) -> bool {
        let c = self.shell.registry.get_command(id).unwrap();
        self.shell.enabled(&c)
    }
}

#[test]
fn ctrl_z_takes_a_stroke_back_and_ctrl_shift_z_puts_it_back() {
    let mut r = rig("frameling");
    r.draw("s2");
    assert_eq!(r.shapes(), ["s1", "s2"]);
    r.key(Key::Z, ctrl());
    assert_eq!(r.shapes(), ["s1"], "Ctrl+Z took the stroke back");
    r.key(Key::Z, Modifiers { shift: true, ..ctrl() });
    assert_eq!(r.shapes(), ["s1", "s2"], "Ctrl+Shift+Z put it back");
    r.key(Key::Z, ctrl());
    r.key(Key::Y, ctrl());
    assert_eq!(r.shapes(), ["s1", "s2"], "Ctrl+Y is Redo too");
}

#[test]
fn undo_and_redo_have_their_keys_in_every_set() {
    for set in ["frameling", "flash", "pixel"] {
        let mut r = rig(set);
        r.draw("s2");
        r.key(Key::Z, ctrl());
        assert_eq!(r.shapes(), ["s1"], "{set}: Ctrl+Z");
        r.key(Key::Z, Modifiers { shift: true, ..ctrl() });
        assert_eq!(r.shapes(), ["s1", "s2"], "{set}: Ctrl+Shift+Z");
        r.key(Key::Z, ctrl());
        r.key(Key::Y, ctrl());
        assert_eq!(r.shapes(), ["s1", "s2"], "{set}: Ctrl+Y");
    }
}

#[test]
fn nothing_to_undo_leaves_the_key_alone_and_the_menu_says_why() {
    let mut r = rig("frameling");
    assert!(!r.enabled("edit.undo"));
    assert!(!r.enabled("edit.redo"));
    r.key(Key::Z, ctrl());
    assert_eq!(r.shapes(), ["s1"]);
    let c = r.shell.registry.get_command("edit.undo").unwrap();
    assert_eq!(r.shell.why_not(&c).as_deref(), Some("Nothing to undo yet. Make a change first."));
    let c = r.shell.registry.get_command("edit.redo").unwrap();
    assert_eq!(r.shell.why_not(&c).as_deref(), Some("Nothing to redo yet. Undo something first."));
}

#[test]
fn the_menu_and_the_palette_name_the_step() {
    let mut r = rig("frameling");
    assert_eq!(r.label("edit.undo"), "Undo");
    r.draw("s2");
    assert_eq!(r.label("edit.undo"), "Undo Draw stroke");
    assert_eq!(undo_words(&r.store.borrow()), "Undo Draw stroke");
    r.key(Key::Z, ctrl());
    assert_eq!(r.label("edit.redo"), "Redo Draw stroke");
    assert_eq!(r.label("edit.undo"), "Undo");
    // The Edit menu draws it.
    r.draw("s3");
    r.frame(vec![]);
    r.shell.open_menu("Edit");
    r.frame(vec![]);
    assert!(r.shell.menu_labels().iter().any(|l| l == "Undo Draw stroke"), "{:?}", r.shell.menu_labels());
}

#[test]
fn the_palette_runs_undo() {
    let mut r = rig("frameling");
    r.draw("s2");
    r.key(Key::K, ctrl());
    r.frame(vec![]);
    r.shell.set_palette_query("undo");
    r.frame(vec![]);
    assert!(r.shell.palette_labels().iter().any(|l| l == "Undo Draw stroke"), "{:?}", r.shell.palette_labels());
    r.key(Key::Enter, Modifiers::NONE);
    r.frame(vec![]);
    assert_eq!(r.shapes(), ["s1"]);
}

#[test]
fn the_menu_runs_undo() {
    let mut r = rig("frameling");
    r.draw("s2");
    r.shell.request("edit.undo");
    r.frame(vec![]);
    assert_eq!(r.shapes(), ["s1"]);
}

#[test]
fn undo_puts_the_view_back_and_keeps_the_selection_that_is_still_there() {
    let mut r = rig("frameling");
    r.draw("s2");
    {
        let mut st = r.store.borrow_mut();
        st.set_ui(UiPatch { selection: Some(vec!["s1".into(), "s2".into()]), zoom: Some(2.0), ..Default::default() });
    }
    // A step that carries the view it was made from, as a stroke that made its own layer does.
    r.draw("s3");
    r.store.borrow_mut().join_next(Some(UiPatch { zoom: Some(0.5), ..Default::default() }), Some(UiPatch { zoom: Some(4.0), ..Default::default() }));
    r.key(Key::Z, ctrl());
    assert_eq!(r.store.borrow().ui().zoom, 0.5, "the view the step remembered");
    r.key(Key::Z, ctrl());
    assert_eq!(r.shapes(), ["s1"]);
    assert_eq!(r.store.borrow().ui().selection, ["s1"], "s2 is gone, s1 is still selected");
    r.key(Key::Z, Modifiers { shift: true, ..ctrl() });
    assert_eq!(r.store.borrow().ui().selection, ["s1"]);
}

#[test]
fn go_back_ten_and_go_forward_ten_jump_in_one_go() {
    let mut r = rig("frameling");
    for i in 0..12 {
        r.draw(&format!("n{i}"));
    }
    assert_eq!(r.store.borrow().history_list().0.len(), 12);
    r.key(Key::Z, Modifiers { alt: true, ..ctrl() });
    assert_eq!(r.store.borrow().history_list().0.len(), 2, "ten steps back in one go");
    assert!(r.enabled("history.forward"));
    r.key(Key::Z, Modifiers { alt: true, shift: true, ..ctrl() });
    assert_eq!(r.store.borrow().history_list().0.len(), 12, "and ten forward");
    assert!(!r.enabled("history.forward"));
}

struct Points(Cell<u32>);
impl UndoFirst for Points {
    fn pending(&self) -> bool {
        self.0.get() > 0
    }
    fn take_back(&self) -> bool {
        self.0.set(self.0.get() - 1);
        true
    }
}

#[test]
fn a_half_made_shape_is_taken_back_before_the_drawing_and_holds_redo() {
    let mut r = rig("frameling");
    r.draw("s2");
    let pts = Rc::new(Points(Cell::new(2)));
    r.hooks.plug(pts.clone());
    assert!(!r.enabled("edit.redo"));
    r.key(Key::Z, ctrl());
    assert_eq!((pts.0.get(), r.shapes().len()), (1, 2), "the last point went, the stroke stayed");
    r.key(Key::Z, ctrl());
    r.key(Key::Z, ctrl());
    assert_eq!(pts.0.get(), 0);
    assert_eq!(r.shapes(), ["s1"], "once the points are gone Undo reaches the drawing");
    assert!(r.enabled("edit.redo"));
}

fn held(key: Key, repeat: bool) -> Event {
    Event::Key { key, physical_key: Some(key), pressed: true, repeat, modifiers: ctrl() }
}

fn let_go(key: Key) -> Event {
    Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: ctrl() }
}

#[test]
fn holding_undo_through_the_last_point_stops_there() {
    let mut r = rig("frameling");
    r.draw("s2");
    let pts = Rc::new(Points(Cell::new(1)));
    r.hooks.plug(pts.clone());
    r.frame_held(vec![held(Key::Z, false)]);
    assert_eq!(pts.0.get(), 0, "the last point went");
    // The tools have settled and the shape is empty: the repeats of the held key are dropped.
    r.hooks.after_frame();
    for _ in 0..3 {
        r.frame_held(vec![held(Key::Z, true)]);
    }
    assert_eq!(r.shapes().len(), 2, "the held key did not run on into the drawing");
    // Let go and press again: now it reaches the drawing.
    r.frame_held(vec![let_go(Key::Z)]);
    r.frame_held(vec![held(Key::Z, false)]);
    assert_eq!(r.shapes(), ["s1"]);
}

#[test]
fn a_held_undo_with_no_shape_in_hand_goes_on_through_the_drawing() {
    let mut r = rig("frameling");
    r.draw("s2");
    r.draw("s3");
    r.frame_held(vec![held(Key::Z, false)]);
    r.hooks.after_frame();
    r.frame_held(vec![held(Key::Z, true)]);
    assert_eq!(r.shapes().len(), 1, "both strokes went, one for each press and repeat");
}

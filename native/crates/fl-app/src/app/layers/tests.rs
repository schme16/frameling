//! The panels drawn with no window: frames run through egui with a scripted pointer, so a click on a button is checked for what it does to the
//! document (and to Undo), and each panel is checked to draw, to say how tall a section of Properties makes it, and to keep its frames short.

use super::*;
use crate::app::colours::{ColoursPanel, Recent};
use crate::app::tool_options::{ToolOptionsPanel, ToolState};
use egui::{pos2, Event, Modifiers, PointerButton, RawInput};
use fl_doc::choices::Choices;
use fl_doc::store::Store;
use std::cell::RefCell;
use serde_json::json;

fn doc() -> Value {
    json!({"format": "frameling", "version": 5, "id": "t", "name": "t", "width": 400, "height": 300, "fps": 12, "length": 12, "background": "#ffffff",
        "layers": [
            {"id": "a", "name": "Under", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": []},
            {"id": "b", "name": "Inside", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "folder": "f", "cels": []},
            {"id": "c", "name": "Top", "kind": "pixel", "pixelSize": 4, "visible": true, "locked": false, "opacity": 0.5, "cels": []}
        ],
        "folders": {"f": {"id": "f", "name": "Folder", "visible": true, "opacity": 1}},
        "drawings": {}, "clips": [], "markers": [], "swatches": [{"id": "s1", "name": "Ink", "color": "#1d1b26"}]})
}

fn hub() -> Rc<Hub> {
    Hub::new(fl_doc::choices::Choices::new(fl_doc::owners::Owners::new(), None), crate::app::ask::Queue::new(false))
}

struct Rig {
    ctx: egui::Context,
    shell: Shell,
    store: Rc<RefCell<Store>>,
    time: f64,
    pointer: egui::Pos2,
    mods: Modifiers,
}

use crate::app::shell::Shell;

const AREA: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(320.0, 600.0) };

impl Rig {
    fn new() -> Rig {
        let ctx = egui::Context::default();
        let shell = Shell::with_prefs(&ctx, crate::app::shell::prefs::Prefs::default(), false);
        Rig { ctx, shell, store: Rc::new(RefCell::new(Store::new(doc()))), time: 0.0, pointer: pos2(5.0, 5.0), mods: Modifiers::NONE }
    }

    fn frame(&mut self, panel: &mut dyn Panel, mut events: Vec<Event>) -> std::time::Duration {
        events.insert(0, Event::PointerMoved(self.pointer));
        events.insert(0, Event::ModifiersChanged(self.mods));
        self.time += 1.0 / 60.0;
        let raw = RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 700.0))), events, time: Some(self.time), ..Default::default() };
        let t = std::time::Instant::now();
        let (shell, store) = (&mut self.shell, &self.store);
        let mut out = self.ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            shell.begin(&ctx);
            let (pal, look) = (shell.palette().clone(), shell.look());
            let mut cx = PanelCx { store, shell, pal, look };
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(AREA).layout(egui::Layout::top_down(egui::Align::Min)));
            panel.ui(&mut child, &mut cx);
        });
        let shapes = std::mem::take(&mut out.shapes);
        let _ = self.ctx.tessellate(shapes, out.pixels_per_point);
        out.textures_delta.clear();
        t.elapsed()
    }

    fn settle(&mut self, panel: &mut dyn Panel) {
        for _ in 0..6 {
            self.frame(panel, vec![]);
        }
    }

    fn click(&mut self, panel: &mut dyn Panel, at: egui::Pos2) {
        self.press(panel, at, PointerButton::Primary, Modifiers::NONE);
    }

    fn press(&mut self, panel: &mut dyn Panel, at: egui::Pos2, button: PointerButton, mods: Modifiers) {
        self.pointer = at;
        self.mods = mods;
        self.frame(panel, vec![]);
        self.frame(panel, vec![Event::PointerButton { pos: at, button, pressed: true, modifiers: mods }]);
        self.frame(panel, vec![Event::PointerButton { pos: at, button, pressed: false, modifiers: mods }]);
        self.frame(panel, vec![]);
        self.mods = Modifiers::NONE;
    }
}

/// The centre of row `i` (0 is the top of the list) and the x of the button `n` places in from the right (0 is the dots).
fn button_at(i: usize, n: usize) -> egui::Pos2 {
    pos2(AREA.right() - 18.0 - 28.0 * n as f32, AREA.top() + TOOLS_H + i as f32 * ROW_H + ROW_H / 2.0)
}

#[test]
fn the_eye_hides_a_layer_as_one_undo_step_and_the_lock_locks_it() {
    let mut r = Rig::new();
    let mut p = LayersPanel::new(hub());
    r.settle(&mut p);
    // The list is Top, Folder, Inside, Under: the eye of the top layer is three places in from the right.
    r.click(&mut p, button_at(0, 3));
    let (done, _) = r.store.borrow().history_list();
    assert_eq!(done.last().map(|e| e.label.as_str()), Some("Hide layer"));
    assert_eq!(r.store.borrow().doc()["layers"][2]["visible"], json!(false));
    r.click(&mut p, button_at(0, 2));
    assert_eq!(r.store.borrow().doc()["layers"][2]["locked"], json!(true));
    r.store.borrow_mut().undo();
    assert_eq!(r.store.borrow().doc()["layers"][2]["locked"], json!(false));
}

#[test]
fn dragging_down_the_eyes_hides_every_row_passed_as_one_undo_step() {
    let mut r = Rig::new();
    let mut p = LayersPanel::new(hub());
    r.settle(&mut p);
    // Top, Folder, Inside, Under: press Top's eye, drag down past Under (the folder's eye sits elsewhere, but the row counts), let go.
    let a = button_at(0, 3);
    r.pointer = a;
    r.frame(&mut p, vec![]);
    r.frame(&mut p, vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
    for k in 1..=16 {
        r.pointer = pos2(a.x - 3.0, a.y + k as f32 * 9.0);
        r.frame(&mut p, vec![]);
    }
    let end = r.pointer;
    r.frame(&mut p, vec![Event::PointerButton { pos: end, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    r.frame(&mut p, vec![]);
    {
        let st = r.store.borrow();
        let d = st.doc();
        for i in 0..3 {
            assert_eq!(d["layers"][i]["visible"], json!(false), "layer {i}");
        }
        assert_eq!(d["folders"]["f"]["visible"], json!(false));
        let (done, _) = st.history_list();
        assert_eq!(done.last().map(|e| e.label.as_str()), Some("Hide layers"));
    }
    r.store.borrow_mut().undo();
    let st = r.store.borrow();
    for i in 0..3 {
        assert_eq!(st.doc()["layers"][i]["visible"], json!(true), "layer {i} after Undo");
    }
    assert_eq!(st.doc()["folders"]["f"]["visible"], json!(true));
}

#[test]
fn a_row_click_picks_the_layer_and_a_folder_twisty_shuts_the_folder() {
    let mut r = Rig::new();
    let mut p = LayersPanel::new(hub());
    r.settle(&mut p);
    r.click(&mut p, pos2(150.0, AREA.top() + TOOLS_H + 3.0 * ROW_H + ROW_H / 2.0));
    assert_eq!(r.store.borrow().ui().active_layer_id.as_deref(), Some("a"));
    let before = p.height;
    // The folder is the second row; its twisty is at the left. Shutting it takes a row out of the list, so the section is shorter.
    r.click(&mut p, pos2(14.0, AREA.top() + TOOLS_H + ROW_H + ROW_H / 2.0));
    r.settle(&mut p);
    assert!(p.height < before, "{} then {}", before, p.height);
}

#[test]
fn the_three_panels_draw_and_say_how_tall_a_section_is() {
    let mut r = Rig::new();
    let recent = Rc::new(RefCell::new(Recent::unsaved(vec!["#ff0000".into()])));
    let mut colours = ColoursPanel::new(recent, Rc::new(RefCell::new(("#1d1b26".into(), "#ffc94a".into()))), crate::app::colours::gradients::load(), Rc::new(std::cell::Cell::new(false)));
    let mut tool = ToolOptionsPanel::new(Rc::new(RefCell::new(ToolState::unsaved())), Choices::new(fl_doc::owners::Owners::new(), None));
    let mut layers = LayersPanel::new(hub());
    for p in [&mut colours as &mut dyn Panel, &mut tool, &mut layers] {
        r.settle(p);
        let h = p.section_height().expect("a section height");
        assert!((100.0..1500.0).contains(&h), "{}: {h}", p.id());
        // Every frame stays under the 20 ms the app holds itself to.
        for _ in 0..5 {
            let t = r.frame(p, vec![]);
            assert!(t < std::time::Duration::from_millis(20), "{} took {t:?}", p.id());
        }
    }
    // The brush, then the pencil and the eraser, each draw their own options.
    for t in ["pencil", "eraser", "brush", "gradient"] {
        r.store.borrow_mut().set_ui(fl_doc::store::UiPatch { tool: Some(t.into()), ..Default::default() });
        r.settle(&mut tool);
    }
}

#[test]
fn a_colour_picked_in_the_panel_is_the_colour_drawing_uses() {
    let mut r = Rig::new();
    let recent = Rc::new(RefCell::new(Recent::unsaved(vec![])));
    let mut colours = ColoursPanel::new(recent.clone(), Rc::new(RefCell::new(("#1d1b26".into(), "#ffc94a".into()))), crate::app::colours::gradients::load(), Rc::new(std::cell::Cell::new(false)));
    r.settle(&mut colours);
    // The swatch of ink sits at the left of the swatch row; a click on it makes it the outline colour and a recent one.
    r.store.borrow_mut().set_ui_with(|u| u.color = "#ff0000".into());
    let found = (200..560).rev().step_by(6).find_map(|y| {
        let at = pos2(12.0 + 13.0, y as f32);
        r.click(&mut colours, at);
        (r.store.borrow().ui().color == "#1d1b26").then_some(at)
    });
    assert!(found.is_some(), "no swatch was found by clicking up the panel");
    assert_eq!(recent.borrow().list(), ["#1d1b26"]);
}

#[test]
fn each_layers_command_registers_once() {
    use crate::app::shell::commands::CommandTable;
    use crate::app::timeline::TimelinePanel;
    let store = Rc::new(RefCell::new(Store::new(doc())));
    let choices = Choices::new(fl_doc::owners::Owners::new(), None);
    let hub = Hub::new(choices.clone(), crate::app::ask::Queue::new(false));
    let timeline = Rc::new(RefCell::new(TimelinePanel::new()));
    let mut table = CommandTable::with_builtins();
    timeline.borrow().register(&mut table);
    crate::app::timeline::edit::commands::register(&mut table, &store, &timeline, &hub);
    let draw = crate::app::draw::Draw::new();
    crate::app::draw::commands::register(&mut table, &store, &choices, &crate::app::ask::Queue::new(false), &draw.cmds, &draw.clip_has);
    crate::app::colours::register(&mut table, &store, Rc::new(RefCell::new(("#1d1b26".into(), "#ffc94a".into()))), &crate::app::colours::gradients::load(), &fl_doc::choices::Choices::new(fl_doc::owners::Owners::new(), None), &Rc::new(std::cell::Cell::new(false)));
    assert!(table.registered_twice().is_empty(), "registered more than once: {:?}", table.registered_twice());
    // The ones the Layers panel's buttons and menu lean on are all there.
    for id in ["layers.addVector", "layers.addPixel", "layers.delete", "layers.duplicate", "layers.up", "layers.down", "layers.toggleVisible", "layers.toggleLocked", "layers.addMask"] {
        assert!(table.has(id), "{id}");
    }
}

#[test]
fn add_buttons_keep_their_words_only_while_they_fit() {
    let words = [40.0, 30.0, 30.0];
    // 79 + 69 + 69 + 12 = 229
    assert!(super::add_buttons_fit(&words, 229.0));
    assert!(!super::add_buttons_fit(&words, 228.0));
}

#[test]
fn double_clicking_the_row_opens_the_layer_window_and_double_clicking_the_name_renames() {
    let h = hub();
    let mut r = Rig::new();
    let mut p = LayersPanel::new(h.clone());
    r.settle(&mut p);
    let y = AREA.top() + TOOLS_H + ROW_H / 2.0;
    // Off the name (the grip at the left): the window, for the top layer.
    r.click(&mut p, pos2(12.0, y));
    r.click(&mut p, pos2(12.0, y));
    assert_eq!(h.take_layer_windows(), vec!["c".to_string()]);
    assert!(p.editing.is_none());
    // On the name: the name box, and no window.
    r.time += 2.0;
    r.click(&mut p, pos2(60.0, y));
    r.click(&mut p, pos2(60.0, y));
    assert!(p.editing.is_some(), "the name box opens");
    assert!(h.take_layer_windows().is_empty());
}

#[test]
fn the_list_finds_the_row_of_the_layer_you_draw_on() {
    let d = doc();
    let r = rows::rows(&d, &HashSet::new());
    let ids: Vec<String> = r.iter().filter_map(|x| if let Row::Layer(l) = x { Some(l.id.clone()) } else { None }).collect();
    assert!(!ids.is_empty());
    for id in &ids {
        let i = row_of(&r, id).expect("a row");
        assert!(matches!(&r[i], Row::Layer(l) if &l.id == id));
    }
    assert_eq!(row_of(&r, "nope"), None);
}


/// The middle of the name in row `i`.
fn row_at(i: usize) -> egui::Pos2 {
    pos2(120.0, AREA.top() + TOOLS_H + i as f32 * ROW_H + ROW_H / 2.0)
}

#[test]
fn ctrl_and_shift_clicks_pick_several_and_a_plain_click_goes_back_to_one() {
    let mut r = Rig::new();
    let mut p = LayersPanel::new(hub());
    r.settle(&mut p);
    // Rows: Top (c), Folder, Inside (b), Under (a).
    r.click(&mut p, row_at(0));
    r.press(&mut p, row_at(3), PointerButton::Primary, Modifiers::COMMAND);
    r.settle(&mut p);
    {
        let st = r.store.borrow();
        assert_eq!(fl_doc::layer_picks::picked(st.doc(), st.ui()), vec!["a".to_string(), "c".to_string()]);
        assert_eq!(st.ui().active_layer_id.as_deref(), Some("a"));
    }
    r.press(&mut p, row_at(0), PointerButton::Primary, Modifiers::SHIFT);
    r.settle(&mut p);
    {
        let st = r.store.borrow();
        assert_eq!(fl_doc::layer_picks::picked(st.doc(), st.ui()).len(), 3, "the run from Under up to Top");
    }
    // The eye on a picked row hides them all, as one step.
    r.click(&mut p, button_at(3, 3));
    {
        let st = r.store.borrow();
        for i in 0..3 {
            assert_eq!(st.doc()["layers"][i]["visible"], json!(false), "layer {i}");
        }
        assert_eq!(st.history_list().0.last().map(|e| e.label.as_str()), Some("Hide 3 layers"));
    }
    r.click(&mut p, row_at(3));
    r.settle(&mut p);
    let st = r.store.borrow();
    assert_eq!(fl_doc::layer_picks::picked(st.doc(), st.ui()), vec!["a".to_string()]);
}

#[test]
fn a_right_click_or_the_dots_open_the_menu() {
    let mut r = Rig::new();
    let mut p = LayersPanel::new(hub());
    r.settle(&mut p);
    r.press(&mut p, row_at(0), PointerButton::Secondary, Modifiers::NONE);
    r.settle(&mut p);
    assert!(p.menu.is_some(), "a right-click on a row opens its menu");
    p.menu = None;
    r.click(&mut p, button_at(0, 0));
    r.settle(&mut p);
    assert!(p.menu.is_some(), "the dots open it too");
}

#[test]
fn a_quick_right_click_with_press_and_let_go_in_one_frame_keeps_the_menu_open() {
    let mut r = Rig::new();
    let mut p = LayersPanel::new(hub());
    r.settle(&mut p);
    let at = row_at(0);
    r.pointer = at;
    r.frame(&mut p, vec![]);
    r.frame(&mut p, vec![
        Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE },
        Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE },
    ]);
    r.settle(&mut p);
    assert!(p.menu.is_some());
}

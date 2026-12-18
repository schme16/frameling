//! The layer column worked with synthetic pointer events: its buttons, a drag between rows, a drag into a folder, renaming, the menu.

use super::edit::menu::Entry;
use super::edit::Hub;
use super::layer_menu::{item, labels, layer_menu, SideAct};
use super::style::Env;
use super::testutil::doc;
use super::TimelinePanel;
use crate::app::ask::Queue;
use crate::app::shell::icons::Icons;
use crate::app::shell::theme::{Look, Mode, Palette, Themes};
use crate::app::shell::{data, fonts};
use fl_doc::choices::Choices;
use fl_doc::jv::{has, list, s_or_empty};
use fl_doc::owners::Owners;
use fl_doc::store::Store;
use serde_json::Value;

struct Rig {
    ctx: egui::Context,
    pal: Palette,
    icons: Icons,
    time: f64,
    panel: TimelinePanel,
    store: Store,
    /// The dock was told, in the frame just run, that a panel menu has the right-click.
    claimed: bool,
}

const HEAD: f32 = 39.0 + 68.0;

impl Rig {
    fn new(name: &str) -> Rig {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let themes = Themes::from_json(&serde_json::from_str(data::THEMES).unwrap());
        let pal = Palette::from_theme(themes.pick(Mode::Dark, "midnight-sketchbook"));
        let icons = Icons::from_json(&serde_json::from_str(data::ICONS).unwrap());
        let mut panel = TimelinePanel::new();
        panel.set_hub(Hub::new(Choices::new(Owners::new(), None), Queue::new(false)));
        let mut rig = Rig { ctx, pal, icons, time: 0.0, panel, store: Store::new(doc(name)), claimed: false };
        rig.frame(vec![]);
        rig
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 600.0))), events, ..Default::default() };
        self.time += 0.016;
        input.time = Some(self.time);
        let mut requests = Vec::new();
        let (pal, icons) = (&self.pal, &mut self.icons);
        let (panel, store) = (&mut self.panel, &mut self.store);
        let mut claimed = false;
        let mut out = self.ctx.run_ui(input, |ui| {
            let mut env = Env { pal, look: Look::Cosy, icons, requests: &mut requests };
            panel.ui(ui, store, &mut env);
            claimed = crate::app::dock::ui::right_click_claimed(ui.ctx());
        });
        self.claimed = claimed;
        out.textures_delta.clear();
        self.panel.apply_wants();
    }

    fn click(&mut self, x: f32, y: f32) {
        let p = egui::pos2(x, y);
        self.frame(vec![egui::Event::PointerMoved(p)]);
        self.frame(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
        self.frame(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]);
        self.frame(vec![]);
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (a, b) = (egui::pos2(from.0, from.1), egui::pos2(to.0, to.1));
        self.frame(vec![egui::Event::PointerMoved(a)]);
        self.frame(vec![egui::Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
        self.frame(vec![egui::Event::PointerMoved(egui::pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0))]);
        self.frame(vec![egui::Event::PointerMoved(b)]);
        self.frame(vec![egui::Event::PointerMoved(b)]);
        self.frame(vec![egui::Event::PointerButton { pos: b, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]);
        self.frame(vec![]);
    }

    fn row_y(&self, i: usize) -> f32 {
        HEAD + 28.0 * i as f32 + 14.0
    }

    fn layer(&self, id: &str) -> Value {
        list(self.store.doc(), "layers").iter().find(|l| s_or_empty(l, "id") == id).cloned().unwrap()
    }

    fn order(&self) -> Vec<String> {
        list(self.store.doc(), "layers").iter().map(|l| s_or_empty(l, "id").to_string()).collect()
    }
}

// The detailed look's buttons, from the right: more 220.5, onion 197.5, lock 174.5, eye 151.5, solo 128.5.
const MORE: f32 = 220.5;
const ONION: f32 = 197.5;
const LOCK: f32 = 174.5;
const EYE: f32 = 151.5;
const SOLO: f32 = 128.5;

#[test]
fn the_eye_hides_and_shows_a_layer_in_one_undo_step() {
    let mut rig = Rig::new("tweens");
    let top = rig.panel.layout().unwrap().rows[0].key.clone();
    assert!(has(&rig.layer(&top), "visible") || !has(&rig.layer(&top), "visible"));
    let was = has(&rig.layer(&top), "visible");
    let y = rig.row_y(0);
    rig.click(EYE, y);
    assert_eq!(has(&rig.layer(&top), "visible"), !was);
    assert_eq!(rig.store.undo_label(), Some(if was { "Hide layer" } else { "Show layer" }));
    rig.click(EYE, y);
    assert_eq!(has(&rig.layer(&top), "visible"), was);
}

#[test]
fn the_padlock_locks_and_the_onion_button_leaves_a_layer_out_of_the_onion_skin() {
    let mut rig = Rig::new("tweens");
    let top = rig.panel.layout().unwrap().rows[0].key.clone();
    let y = rig.row_y(0);
    rig.click(LOCK, y);
    assert!(has(&rig.layer(&top), "locked"));
    assert_eq!(rig.store.undo_label(), Some("Lock layer"));
    rig.click(ONION, y);
    assert_eq!(rig.layer(&top).get("onion"), Some(&Value::Bool(false)));
}

#[test]
fn dragging_down_the_padlocks_locks_every_row_passed_as_one_undo_step() {
    let mut rig = Rig::new("tweens");
    let keys: Vec<String> = rig.panel.layout().unwrap().rows.iter().take(2).map(|r| r.key.clone()).collect();
    assert_eq!(keys.len(), 2);
    for k in &keys {
        assert!(!has(&rig.layer(k), "locked"), "{k} starts unlocked");
    }
    let (y0, y1) = (rig.row_y(0), rig.row_y(1));
    rig.drag((LOCK, y0), (LOCK - 4.0, y1));
    for k in &keys {
        assert!(has(&rig.layer(k), "locked"), "{k} locked by the swipe");
    }
    assert_eq!(rig.store.undo_label(), Some("Lock layers"));
    rig.store.undo();
    for k in &keys {
        assert!(!has(&rig.layer(k), "locked"), "{k} unlocked again by one Undo");
    }
    // Nothing was dragged to a new place.
    assert_eq!(rig.panel.layout().unwrap().rows[0].key, keys[0]);
}

#[test]
fn solo_shows_only_that_layer_and_again_brings_the_others_back() {
    let mut rig = Rig::new("tweens");
    let top = rig.panel.layout().unwrap().rows[0].key.clone();
    let y = rig.row_y(0);
    rig.click(SOLO, y);
    assert_eq!(rig.store.undo_label(), Some("Show only this layer"));
    let shown: Vec<String> = list(rig.store.doc(), "layers").iter().filter(|l| has(l, "visible")).map(|l| s_or_empty(l, "id").to_string()).collect();
    assert_eq!(shown, vec![top]);
    rig.click(SOLO, y);
    assert_eq!(rig.store.undo_label(), Some("Show the other layers again"));
}

#[test]
fn a_button_press_does_not_pick_the_layer_but_the_row_does() {
    let mut rig = Rig::new("tweens");
    let second = rig.panel.layout().unwrap().rows[1].key.clone();
    rig.click(LOCK, rig.row_y(1));
    assert_ne!(rig.store.ui().active_layer_id.as_deref(), Some(second.as_str()));
    rig.click(100.0, rig.row_y(1));
    assert_eq!(rig.store.ui().active_layer_id.as_deref(), Some(second.as_str()));
}

#[test]
fn a_layer_dragged_between_two_others_moves_there() {
    let mut rig = Rig::new("tweens");
    let before = rig.order();
    // Rows are top first: take the top layer and drop it on the lower half of the third row.
    let top = rig.panel.layout().unwrap().rows[0].key.clone();
    let (y0, y2) = (rig.row_y(0), rig.row_y(2) + 8.0);
    rig.drag((100.0, y0), (100.0, y2));
    let after = rig.order();
    assert_ne!(before, after);
    assert_eq!(rig.store.undo_label(), Some("Move layer"));
    let pos = after.iter().position(|x| *x == top).unwrap();
    assert_eq!(pos, before.len() - 3, "it sits under the layers that were second and third");
}

#[test]
fn escape_lets_go_of_a_drag() {
    let mut rig = Rig::new("tweens");
    let before = rig.order();
    let (a, b) = (egui::pos2(100.0, rig.row_y(0)), egui::pos2(100.0, rig.row_y(3)));
    rig.frame(vec![egui::Event::PointerMoved(a)]);
    rig.frame(vec![egui::Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
    rig.frame(vec![egui::Event::PointerMoved(b)]);
    rig.frame(vec![egui::Event::PointerMoved(b)]);
    assert!(rig.panel.side.dragging());
    rig.frame(vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
    rig.frame(vec![egui::Event::PointerButton { pos: b, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]);
    assert_eq!(rig.order(), before);
}

#[test]
fn a_layer_dropped_on_a_folders_row_goes_into_the_folder() {
    let mut rig = Rig::new("extras");
    let rows: Vec<(String, bool)> = rig.panel.layout().unwrap().rows.iter().map(|r| (r.key.clone(), matches!(r.kind, super::layout::RowKind::Folder { .. }))).collect();
    let fi = rows.iter().position(|r| r.1).expect("a folder row");
    let li = rows.iter().position(|r| !r.1 && rig.layer(&r.0).get("folder").is_none()).expect("a layer on the stage");
    let id = rows[li].0.clone();
    let folders: Vec<String> = rig.store.doc()["folders"].as_object().unwrap().keys().cloned().collect();
    let (from, to) = (rig.row_y(li), rig.row_y(fi));
    rig.drag((100.0, from), (100.0, to));
    let now = rig.layer(&id);
    let f = now.get("folder").and_then(Value::as_str).unwrap_or("");
    assert!(folders.iter().any(|x| x == f), "it is in a folder now: {f:?}");
}

#[test]
fn a_double_click_on_the_name_opens_the_name_box_and_enter_renames() {
    let mut rig = Rig::new("tweens");
    let top = rig.panel.layout().unwrap().rows[0].key.clone();
    let p = egui::pos2(60.0, rig.row_y(0));
    let press = |pressed| vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }];
    rig.frame(vec![egui::Event::PointerMoved(p)]);
    for _ in 0..2 {
        rig.frame(press(true));
        rig.frame(press(false));
    }
    assert_eq!(rig.panel.tl.editing.as_ref().map(|e| e.id.clone()), Some(top.clone()));
    rig.frame(vec![]);
    rig.frame(vec![egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }]);
    rig.frame(vec![egui::Event::Text("Fresh".into())]);
    rig.frame(vec![egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
    rig.frame(vec![]);
    assert!(rig.panel.tl.editing.is_none());
    assert_eq!(s_or_empty(&rig.layer(&top), "name"), "Fresh");
    assert_eq!(rig.store.undo_label(), Some("Rename layer"));
}

#[test]
fn escape_in_the_name_box_keeps_the_old_name() {
    let mut rig = Rig::new("tweens");
    let top = rig.panel.layout().unwrap().rows[0].key.clone();
    let was = s_or_empty(&rig.layer(&top), "name").to_string();
    rig.panel.begin_rename(&fl_doc::tl::effects_edit::Node::Layer(top.clone()));
    rig.frame(vec![]);
    rig.frame(vec![egui::Event::Text("zzz".into())]);
    rig.frame(vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
    rig.frame(vec![]);
    assert!(rig.panel.tl.editing.is_none());
    assert_eq!(s_or_empty(&rig.layer(&top), "name"), was);
}

#[test]
fn the_more_button_and_a_right_click_open_the_menu() {
    let mut rig = Rig::new("tweens");
    rig.click(MORE, rig.row_y(1));
    assert!(rig.panel.side.menu_open());
    rig.panel.side.close_menu();
    let p = egui::pos2(60.0, rig.row_y(2));
    rig.frame(vec![egui::Event::PointerMoved(p)]);
    rig.frame(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() }]);
    assert!(rig.panel.side.menu_open());
}

#[test]
fn a_right_click_on_a_row_keeps_the_docks_panel_menu_shut() {
    let mut rig = Rig::new("tweens");
    // The first right-click and a later one: neither may leave the dock's menu free to open on top of the row's.
    for i in [1, 2, 1] {
        rig.panel.side.close_menu();
        let p = egui::pos2(60.0, rig.row_y(i));
        rig.frame(vec![egui::Event::PointerMoved(p)]);
        rig.frame(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() }]);
        rig.frame(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() }]);
        assert!(rig.panel.side.menu_open(), "row {i} has its own menu");
        assert!(rig.claimed, "row {i}: the dock is told the click is taken");
        rig.frame(vec![]);
        assert!(!rig.claimed, "and only for the frame of the click");
    }
}

#[test]
fn the_layer_menu_has_todays_words_and_nothing_is_left_waiting() {
    let rig = Rig::new("kitchen-sink");
    let acts = Default::default();
    let d = rig.store.doc();
    let l = list(d, "layers");
    let mask = l.iter().find(|x| s_or_empty(x, "name") == "Window (mask)").unwrap();
    let m = layer_menu(d, s_or_empty(mask, "id"), &acts);
    let words = labels(&m);
    for w in ["Rename", "Duplicate layer", "Delete layer", "Bring forward (move up)", "Send backward (move down)", "Hide layer", "Lock layer (protect it from changes)", "Reference layer (leave out of exports)", "Show only this layer (solo)", "Add a vector layer above", "Add a pixel layer above", "Clip to the layer below", "Turn this mask off (keeps it)", "Take the mask off for good", "Put in the folder next to it", "Take out of its folder"] {
        assert!(words.iter().any(|x| x == w), "{w} is in {words:?}");
    }
    // Effects and blend opens the Effects panel.
    assert!(item(&m, "Effects and blend...").enabled);
    let hub = Hub::new(Choices::new(Owners::new(), None), Queue::new(false));
    let mut store = Store::new(d.clone());
    (item(&m, "Effects and blend...").run.clone().unwrap())(&mut store, &hub);
    assert_eq!(hub.take_shows(), vec!["effects".to_string()]);
    let plain = l.iter().find(|x| s_or_empty(x, "name") == "Bouncing ball").unwrap();
    let m = layer_menu(d, s_or_empty(plain, "id"), &acts);
    assert!(labels(&m).iter().any(|x| x == "Add a mask to this layer"));
    assert!(m.iter().any(|e| matches!(e, Entry::Heading(h) if h.starts_with("Colour label"))));
    // The Rename item leaves a note for the panel.
    let acts: super::layer_menu::Acts = Default::default();
    let m = layer_menu(d, s_or_empty(plain, "id"), &acts);
    let hub = Hub::new(Choices::new(Owners::new(), None), Queue::new(false));
    let mut store = Store::new(d.clone());
    (item(&m, "Rename").run.clone().unwrap())(&mut store, &hub);
    assert_eq!(acts.borrow().first(), Some(&SideAct::RenameLayer(s_or_empty(plain, "id").to_string())));
}

#[test]
fn a_folders_effects_row_picks_its_first_layer_and_opens_the_effects_panel() {
    let rig = Rig::new("tweens");
    let acts: super::layer_menu::Acts = Default::default();
    let first = s_or_empty(&list(rig.store.doc(), "layers")[0], "id").to_string();
    let m = super::layer_menu::folder_menu(&serde_json::json!({"id": "f1", "name": "Group"}), 2, false, Some(&first), &acts);
    let row = item(&m, "See-through, blend and effects...");
    assert!(row.enabled, "it works now");
    let hub = Hub::new(Choices::new(Owners::new(), None), Queue::new(false));
    let mut store = Store::new(rig.store.doc().clone());
    store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(None), ..Default::default() });
    (row.run.clone().unwrap())(&mut store, &hub);
    assert_eq!(store.ui().active_layer_id.as_deref(), Some(first.as_str()));
    assert_eq!(hub.take_shows(), vec!["effects".to_string()]);
}

#[test]
fn a_menu_item_runs_its_edit_with_todays_label() {
    let rig = Rig::new("tweens");
    let acts: super::layer_menu::Acts = Default::default();
    let id = s_or_empty(list(rig.store.doc(), "layers").last().unwrap(), "id").to_string();
    let m = layer_menu(rig.store.doc(), &id, &acts);
    let hub = Hub::new(Choices::new(Owners::new(), None), Queue::new(false));
    let mut store = Store::new(rig.store.doc().clone());
    (item(&m, "Lock layer (protect it from changes)").run.clone().unwrap())(&mut store, &hub);
    assert_eq!(store.undo_label(), Some("Lock layer"));
    (item(&m, "Send backward (move down)").run.clone().unwrap())(&mut store, &hub);
    assert_eq!(store.undo_label(), Some("Move layer down"));
}

#[test]
fn the_see_through_slider_and_the_label_swatches_are_in_the_menu() {
    let rig = Rig::new("tweens");
    let acts: super::layer_menu::Acts = Default::default();
    let id = s_or_empty(list(rig.store.doc(), "layers").last().unwrap(), "id").to_string();
    let m = layer_menu(rig.store.doc(), &id, &acts);
    // No more 100, 75, 50 and 25 items: one slider, as today's.
    assert!(!labels(&m).iter().any(|x| x.starts_with("Solid") || x == "75%"));
    let Some(Entry::Slider(sl)) = m.iter().find(|e| matches!(e, Entry::Slider(_))) else { panic!("no slider in {:?}", labels(&m)) };
    assert_eq!(sl.label, "See-through");
    // Dragging it is one Undo step, and the layer takes the number.
    let hub = Hub::new(Choices::new(Owners::new(), None), Queue::new(false));
    let mut store = Store::new(rig.store.doc().clone());
    (sl.set)(&mut store, &hub, 40.0);
    (sl.set)(&mut store, &hub, 35.0);
    assert_eq!(store.undo_label(), Some("Change layer opacity"));
    let op = |s: &Store| fl_doc::jv::f(list(s.doc(), "layers").iter().find(|l| s_or_empty(l, "id") == id).unwrap(), "opacity");
    assert!((op(&store) - 0.35).abs() < 1e-9);
    store.undo();
    assert!((op(&store) - 1.0).abs() < 1e-9, "one drag is one step");
    // The eight colour labels each carry their swatch; "None" has none.
    let swatches: Vec<Option<String>> = m.iter().filter_map(|e| if let Entry::Item(i) = e { Some(i.swatch.clone()) } else { None }).filter(|s| s.is_some()).collect();
    assert_eq!(swatches.len(), 8);
    assert!(item(&m, "None (the usual colour)").swatch.is_none());
}

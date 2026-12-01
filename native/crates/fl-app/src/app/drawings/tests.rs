//! The Drawings panel run through egui with no window: the pictures get made, a click goes to the frame, a double-click names a drawing
//! (one undo step), and the search box narrows the list.

use super::*;
use crate::app::dock::panel::PanelCx;
use crate::app::shell::Shell;
use egui::{Event, Modifiers, PointerButton, RawInput};
use fl_doc::store::Store;
use serde_json::json;

fn doc() -> Value {
    let shape = |id: &str, c: &str| json!({"id": id, "type": "fill", "paths": [{"points": [{"x": 4, "y": 4}, {"x": 40, "y": 4}, {"x": 40, "y": 30}, {"x": 4, "y": 30}], "closed": true}], "color": c, "opacity": 1});
    json!({"format": "frameling", "version": 5, "id": "t", "name": "t", "width": 64, "height": 48, "fps": 12, "length": 10, "background": "#ffffff",
        "layers": [
            {"id": "a", "name": "Body", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [
                {"id": "a1", "start": 0, "length": 4, "drawingId": "d1"}, {"id": "a2", "start": 4, "length": 6, "drawingId": "d2"}]},
            {"id": "b", "name": "Face", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [
                {"id": "b1", "start": 2, "length": 6, "drawingId": "d3", "name": "Eyes sad"}]}
        ],
        "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [shape("s1", "#cc3344")]}, "d2": {"id": "d2", "kind": "vector", "shapes": [shape("s2", "#3366cc")]}, "d3": {"id": "d3", "kind": "vector", "shapes": [shape("s3", "#33cc66")]}},
        "clips": [], "markers": [], "swatches": []})
}

const AREA: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(320.0, 520.0) };

struct Rig {
    ctx: egui::Context,
    shell: Shell,
    store: Rc<RefCell<Store>>,
    time: f64,
    pointer: egui::Pos2,
}

impl Rig {
    fn new() -> Rig {
        let ctx = egui::Context::default();
        let shell = Shell::with_prefs(&ctx, crate::app::shell::prefs::Prefs::default(), false);
        Rig { ctx, shell, store: Rc::new(RefCell::new(Store::new(doc()))), time: 0.0, pointer: pos2(5.0, 5.0) }
    }

    fn frame(&mut self, panel: &mut DrawingsPanel, mut events: Vec<Event>) {
        events.insert(0, Event::PointerMoved(self.pointer));
        self.time += 1.0 / 60.0;
        let raw = RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 700.0))), events, time: Some(self.time), ..Default::default() };
        let (shell, store) = (&mut self.shell, &self.store);
        let mut out = self.ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            shell.begin(&ctx);
            let (pal, look) = (shell.palette().clone(), shell.look());
            let mut cx = PanelCx { store, shell, pal, look };
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(AREA).layout(egui::Layout::top_down(egui::Align::Min)));
            panel.ui(&mut child, &mut cx);
        });
        out.textures_delta.clear();
    }

    fn settle(&mut self, panel: &mut DrawingsPanel) {
        for _ in 0..8 {
            self.frame(panel, vec![]);
        }
    }

    fn click(&mut self, panel: &mut DrawingsPanel, at: egui::Pos2, times: usize) {
        self.pointer = at;
        self.frame(panel, vec![]);
        for _ in 0..times {
            self.frame(panel, vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
            self.frame(panel, vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
        }
        self.frame(panel, vec![]);
    }
}

fn panel() -> DrawingsPanel {
    let hub = Hub::new(fl_doc::choices::Choices::new(fl_doc::owners::Owners::new(), None), crate::app::ask::Queue::new(false));
    DrawingsPanel::new(Rc::new(RefCell::new(TimelinePanel::new())), hub, Rc::new(Cell::new(false)))
}

/// The middle of the picture of tile `i` and of its name (three across at this width).
fn pic(i: usize) -> egui::Pos2 {
    pos2(8.0 + 48.0 + (i % 3) as f32 * 104.0, 68.0 + 48.0 + (i / 3) as f32 * 135.0)
}
fn name(i: usize) -> egui::Pos2 {
    pos2(pic(i).x, pic(i).y + 48.0 + 3.0 + 10.0)
}

#[test]
fn one_picture_for_each_new_drawing_made_when_it_shows() {
    let (mut r, mut p) = (Rig::new(), panel());
    r.settle(&mut p);
    // Starts at frames 0, 2 and 4: three pictures, held frames skipped.
    assert_eq!(p.thumbs_made(), 3);
    let tex = &p.thumbs[&2].tex;
    assert!(tex.size()[0] > 0 && tex.size()[1] > 0);
}

#[test]
fn a_click_goes_to_the_frame_and_to_the_layer_the_name_is_on() {
    let (mut r, mut p) = (Rig::new(), panel());
    r.settle(&mut p);
    r.click(&mut p, pic(1), 1);
    assert_eq!(r.store.borrow().ui().frame, 2.0);
    assert_eq!(r.store.borrow().ui().active_layer_id.as_deref(), Some("b"), "the name is on Face, so that is the layer you land on");
    r.click(&mut p, pic(2), 1);
    assert_eq!(r.store.borrow().ui().frame, 4.0);
}

#[test]
fn double_clicking_the_words_names_the_drawing_in_one_undo_step() {
    let (mut r, mut p) = (Rig::new(), panel());
    r.settle(&mut p);
    r.store.borrow_mut().set_ui(UiPatch { active_layer_id: Some(Some("a".into())), ..Default::default() });
    r.click(&mut p, name(0), 2);
    assert!(p.naming.is_some(), "a double-click opens the name box");
    r.frame(&mut p, vec![Event::Text("Idle".into())]);
    r.frame(&mut p, vec![Event::Key { key: egui::Key::Enter, physical_key: Some(egui::Key::Enter), pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    r.settle(&mut p);
    assert_eq!(r.store.borrow().doc()["layers"][0]["cels"][0]["name"], json!("Idle"));
    assert!(p.naming.is_none());
    let (done, _) = r.store.borrow().history_list();
    assert_eq!(done.len(), 1, "one undo step");
    r.store.borrow_mut().undo();
    assert!(r.store.borrow().doc()["layers"][0]["cels"][0].get("name").is_none());
}

#[test]
fn the_search_box_keeps_the_pictures_with_that_word_and_the_find_note_is_taken() {
    let (mut r, mut p) = (Rig::new(), panel());
    p.find.set(true);
    r.settle(&mut p);
    assert!(!p.find.get(), "the panel took the note");
    r.frame(&mut p, vec![Event::Text("sad".into())]);
    r.settle(&mut p);
    assert_eq!(p.query, "sad", "the cursor was in the box");
    let list = key_frames(r.store.borrow().doc(), None);
    assert_eq!(list.iter().filter(|k| key_matches(k, "sad")).count(), 1);
}

#[test]
fn a_changed_drawing_is_made_again_without_dropping_the_old_picture() {
    let (mut r, mut p) = (Rig::new(), panel());
    r.settle(&mut p);
    let before = p.thumbs[&0].made_at;
    r.store.borrow_mut().update("Edit", |d| {
        if let Some(v) = d.at(&fl_doc::path!["drawings", "d1", "shapes", 0usize, "color"]) {
            *v = json!("#000000");
        }
    }, Default::default());
    r.frame(&mut p, vec![]);
    assert!(p.thumbs.contains_key(&0), "the old picture is still there while it is remade");
    r.settle(&mut p);
    assert!(p.thumbs[&0].made_at > before);
}

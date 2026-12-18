//! The frames area worked with synthetic pointer events: dragging a drawing, its end, a key, the length handle, a marker and a clip.

use super::edit::Hub;
use super::style::Env;
use super::TimelinePanel;
use crate::app::ask::Queue;
use crate::app::shell::icons::Icons;
use crate::app::shell::theme::{Look, Mode, Palette, Themes};
use crate::app::shell::{data, fonts};
use egui::{pos2, Event, Modifiers, PointerButton};
use fl_doc::choices::Choices;
use fl_doc::jv::{f, list, s_or_empty};
use fl_doc::owners::Owners;
use fl_doc::store::Store;
use serde_json::{json, Value};

const LEFT: f32 = 236.0;
const CW: f32 = 22.0;
const RULER_Y: f32 = 39.0 + 16.0;
const MARKS_Y: f32 = 39.0 + 32.0 + 9.0;
const CLIPS_Y: f32 = 39.0 + 50.0 + 9.0;
const ROWS_TOP: f32 = 39.0 + 68.0;
const ROW_H: f32 = 28.0;

fn doc() -> Value {
    let cel = |id: &str, start: u32, len: u32, d: &str| json!({"id": id, "start": start, "length": len, "drawingId": d});
    json!({
        "format": "frameling", "version": 5, "id": "d", "name": "Grid", "width": 320, "height": 240, "fps": 12, "length": 24, "background": "#ffffff", "animated": true,
        "layers": [
            {"id": "A", "name": "Back", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [cel("a1", 0, 6, "da")]},
            {"id": "B", "name": "Front", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [cel("b1", 0, 3, "db1"), cel("b2", 3, 3, "db2")]}
        ],
        "drawings": {"da": {"id": "da", "kind": "vector", "shapes": []}, "db1": {"id": "db1", "kind": "vector", "shapes": []}, "db2": {"id": "db2", "kind": "vector", "shapes": []}},
        "clips": [], "markers": [{"id": "m1", "name": "hit", "frame": 10}], "swatches": []
    })
}

struct Rig {
    ctx: egui::Context,
    pal: Palette,
    icons: Icons,
    time: f64,
    panel: TimelinePanel,
    store: Store,
}

impl Rig {
    fn new() -> Rig {
        Rig::new_with(doc())
    }

    fn new_with(start: Value) -> Rig {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let themes = Themes::from_json(&serde_json::from_str(data::THEMES).unwrap());
        let pal = Palette::from_theme(themes.pick(Mode::Dark, "midnight-sketchbook"));
        let icons = Icons::from_json(&serde_json::from_str(data::ICONS).unwrap());
        let mut panel = TimelinePanel::new();
        let choices = Choices::new(Owners::new(), None);
        for d in data::load_catalogue().1 {
            choices.register_choice(d);
        }
        panel.set_hub(Hub::new(choices, Queue::new(false)));
        let mut store = Store::new(start);
        store.set_ui(fl_doc::store::UiPatch { dirty: Some(false), ..Default::default() });
        let mut rig = Rig { ctx, pal, icons, time: 0.0, panel, store };
        rig.frame(vec![]);
        rig
    }

    fn frame(&mut self, events: Vec<Event>) {
        let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 600.0))), events, ..Default::default() };
        self.time += 0.016;
        input.time = Some(self.time);
        let mut requests = Vec::new();
        let (pal, icons) = (&self.pal, &mut self.icons);
        let (panel, store) = (&mut self.panel, &mut self.store);
        let mut out = self.ctx.run_ui(input, |ui| {
            let mut env = Env { pal, look: Look::Cosy, icons, requests: &mut requests };
            panel.ui(ui, store, &mut env);
        });
        out.textures_delta.clear();
        self.panel.apply_wants();
        if let Some(h) = self.panel.hub.clone() {
            h.run_pending(&mut self.store);
        }
    }

    /// The pointer's shape after resting over a point for a frame or two.
    fn cursor_at(&mut self, p: egui::Pos2) -> egui::CursorIcon {
        self.frame(vec![Event::PointerMoved(p)]);
        let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 600.0))), ..Default::default() };
        self.time += 0.016;
        input.time = Some(self.time);
        let mut requests = Vec::new();
        let (pal, icons) = (&self.pal, &mut self.icons);
        let (panel, store) = (&mut self.panel, &mut self.store);
        let out = self.ctx.run_ui(input, |ui| {
            let mut env = Env { pal, look: Look::Cosy, icons, requests: &mut requests };
            panel.ui(ui, store, &mut env);
        });
        out.platform_output.cursor_icon
    }

    fn button(&mut self, p: egui::Pos2, pressed: bool, alt: bool) {
        let modifiers = Modifiers { alt, ..Default::default() };
        self.frame(vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers }]);
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32), alt: bool) {
        let (a, b) = (pos2(from.0, from.1), pos2(to.0, to.1));
        self.frame(vec![Event::PointerMoved(a)]);
        self.button(a, true, alt);
        self.frame(vec![Event::PointerMoved(pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0))]);
        self.frame(vec![Event::PointerMoved(b)]);
        self.frame(vec![Event::PointerMoved(b)]);
        self.button(b, false, alt);
        self.frame(vec![]);
    }

    fn cels(&self, layer: &str) -> Vec<(f64, f64)> {
        let l = list(self.store.doc(), "layers").iter().find(|l| s_or_empty(l, "id") == layer).unwrap().clone();
        list(&l, "cels").iter().map(|c| (f(c, "start"), f(c, "length"))).collect()
    }
}

fn fx(frame: f32) -> f32 {
    LEFT + frame * CW
}

fn row_y(i: usize) -> f32 {
    ROWS_TOP + ROW_H * i as f32 + ROW_H / 2.0
}

#[test]
fn dragging_a_drawing_moves_it_in_one_step() {
    let mut rig = Rig::new();
    // The front layer is the top row. Its second drawing (frames 4 to 6) goes two frames later: grab it in the middle.
    rig.drag((fx(4.5), row_y(0)), (fx(6.5), row_y(0)), false);
    assert_eq!(rig.cels("B"), vec![(0.0, 3.0), (5.0, 3.0)]);
    assert_eq!(rig.store.undo_label(), Some("Move drawing"));
}

#[test]
fn dragging_a_drawing_onto_another_layer_moves_it_there() {
    let mut rig = Rig::new();
    rig.drag((fx(4.5), row_y(0)), (fx(8.5), row_y(1)), false);
    assert_eq!(rig.cels("B"), vec![(0.0, 3.0)]);
    assert_eq!(rig.cels("A").len(), 2);
}

#[test]
fn dragging_the_end_of_a_drawing_holds_it_longer() {
    let mut rig = Rig::new();
    // The end strip of the second drawing sits at its right edge (frame 6).
    rig.drag((fx(6.0) - 3.0, row_y(0)), (fx(8.0) - 3.0, row_y(0)), false);
    assert_eq!(rig.cels("B"), vec![(0.0, 3.0), (3.0, 5.0)]);
    assert_eq!(rig.store.undo_label(), Some("Change how long a drawing is held"));
}

#[test]
fn dragging_a_key_retimes_it_and_picks_it_afterwards() {
    let mut rig = Rig::new();
    // The key cell is the first frame of a drawing; a click picks it, a drag moves it, one frame later.
    rig.drag((fx(3.5), row_y(0)), (fx(4.5), row_y(0)), false);
    assert_eq!(rig.cels("B"), vec![(0.0, 4.0), (4.0, 3.0)]);
    assert_eq!(rig.store.undo_label(), Some("Move a key"));
    assert_eq!(rig.panel.tl.keys.len(), 1);
}

#[test]
fn the_length_handle_changes_how_long_the_animation_is() {
    let mut rig = Rig::new();
    rig.drag((fx(24.0), RULER_Y), (fx(20.0), RULER_Y), false);
    assert_eq!(f(rig.store.doc(), "length"), 20.0);
    assert_eq!(rig.store.undo_label(), Some("Change animation length"));
}

#[test]
fn a_marker_can_be_dragged_to_another_frame() {
    let mut rig = Rig::new();
    rig.drag((fx(10.0) + 6.0, MARKS_Y), (fx(13.0) + 6.0, MARKS_Y), false);
    assert_eq!(f(&list(rig.store.doc(), "markers")[0], "frame"), 13.0);
    assert_eq!(rig.store.undo_label(), Some("Move marker"));
}

#[test]
fn dragging_across_the_clips_lane_makes_a_clip_and_opens_its_name() {
    let mut rig = Rig::new();
    rig.drag((fx(2.2), CLIPS_Y), (fx(8.2), CLIPS_Y), false);
    let clips = list(rig.store.doc(), "clips").to_vec();
    assert_eq!(clips.len(), 1);
    assert_eq!((f(&clips[0], "start"), f(&clips[0], "end")), (2.0, 8.0));
    assert!(rig.panel.tl.editing.is_some());
}

#[test]
fn a_plain_click_on_the_ruler_still_scrubs_and_does_not_edit() {
    let mut rig = Rig::new();
    rig.drag((fx(2.5), RULER_Y), (fx(7.5), RULER_Y), false);
    assert_eq!(rig.store.ui().frame, 7.0);
    assert!(!rig.store.can_undo());
}

#[test]
fn double_clicking_a_marker_opens_its_name_and_a_right_click_opens_a_menu() {
    let mut rig = Rig::new();
    let p = pos2(fx(10.0) + 6.0, MARKS_Y);
    rig.frame(vec![Event::PointerMoved(p)]);
    for _ in 0..2 {
        rig.button(p, true, false);
        rig.button(p, false, false);
    }
    assert!(rig.panel.tl.editing.as_ref().is_some_and(|e| e.id == "m1"));
    rig.panel.tl.editing = None;
    let q = pos2(fx(1.5), row_y(0));
    rig.frame(vec![Event::PointerMoved(q)]);
    rig.frame(vec![Event::PointerButton { pos: q, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::default() }]);
    rig.frame(vec![Event::PointerButton { pos: q, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::default() }]);
    assert!(rig.panel.ge_menu_open(), "a right click on a drawing opens its menu");
}

#[test]
fn the_pointer_takes_the_shape_todays_css_gives_each_part() {
    use egui::CursorIcon::*;
    let mut rig = Rig::new();
    // A drawing is an open hand, its end and the length handle are left-right arrows, the ruler is a pointer, the empty row the arrow.
    assert_eq!(rig.cursor_at(pos2(fx(1.5), row_y(1))), Grab);
    assert_eq!(rig.cursor_at(pos2(fx(6.0) - 3.0, row_y(1))), ResizeHorizontal);
    assert_eq!(rig.cursor_at(pos2(fx(24.0), RULER_Y)), ResizeHorizontal);
    assert_eq!(rig.cursor_at(pos2(fx(8.0), RULER_Y)), PointingHand);
    assert_eq!(rig.cursor_at(pos2(fx(14.0), row_y(1))), Default);
}

// ---------------------------------------------------------------- the offer of in-betweens

fn offer_doc() -> Value {
    let cel = |id: &str, start: u32, len: u32, d: &str| json!({"id": id, "start": start, "length": len, "drawingId": d});
    let line = |id: &str, x: f64| json!({"id": id, "type": "stroke", "points": [{"x": x, "y": 4, "p": 0.5}, {"x": x + 10.0, "y": 12, "p": 0.6}, {"x": x + 20.0, "y": 6, "p": 0.5}], "color": "#1d1b26", "opacity": 1,
        "brush": {"size": 4, "thinning": 0.4, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true}});
    json!({
        "format": "frameling", "version": 5, "id": "d", "name": "Offer", "width": 320, "height": 240, "fps": 12, "length": 24, "background": "#ffffff", "animated": true,
        "layers": [{"id": "B", "name": "Front", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [cel("b1", 0, 4, "d1"), cel("b2", 4, 4, "d2")]}],
        "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [line("s1", 10.0)]}, "d2": {"id": "d2", "kind": "vector", "shapes": [line("s2", 60.0)]}},
        "clips": [], "markers": [], "swatches": []
    })
}

impl Rig {
    fn with_doc(doc: Value) -> Rig {
        let mut rig = Rig::new_with(doc);
        rig.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("B".into())), ..Default::default() });
        rig.frame(vec![]);
        rig
    }

    fn click(&mut self, p: egui::Pos2) {
        self.frame(vec![Event::PointerMoved(p)]);
        self.button(p, true, false);
        self.button(p, false, false);
        self.frame(vec![]);
    }
}

#[test]
fn a_click_on_a_held_frame_between_two_keys_offers_in_betweens_there() {
    let mut rig = Rig::with_doc(offer_doc());
    assert!(rig.panel.ge.shown.is_none());
    rig.click(pos2(fx(2.5), row_y(0)));
    let shown = rig.panel.ge.shown.clone().expect("the offer is on screen");
    // It sits on the stretch just after the first key, in the middle of its row.
    assert!(shown.pill.left() > fx(1.0) && shown.pill.left() < fx(2.0), "{:?}", shown.pill);
    assert!(shown.morph.is_some(), "two plain drawings can morph too");
    let o = rig.panel.ge.offer.offer.clone().unwrap();
    assert_eq!((o.start, o.end, o.cel_id.as_str()), (0.0, 3.0, "b1"));
    // A click on the key itself offers nothing: that is where you draw.
    rig.click(pos2(fx(0.5), row_y(0)));
    assert!(rig.panel.ge.shown.is_none());
}

#[test]
fn pressing_move_makes_the_in_betweens_and_goes_to_where_you_move_the_symbol() {
    let mut rig = Rig::with_doc(offer_doc());
    rig.click(pos2(fx(2.5), row_y(0)));
    let b = rig.panel.ge.shown.clone().unwrap();
    rig.click(b.moves.center());
    assert!(rig.panel.ge.shown.is_none(), "it goes once it is used");
    assert_eq!(rig.store.undo_label(), Some("Make in-betweens"));
    let doc = rig.store.doc();
    assert_eq!(doc["symbols"].as_object().unwrap().len(), 2, "each drawing became a symbol");
    assert!(list(&list(doc, "layers")[0], "cels")[0].get("tween").is_some());
    assert_eq!(rig.store.ui().frame, 4.0, "on the end key");
    assert_eq!(rig.store.ui().selection.len(), 1, "with its symbol picked");
    // One Undo takes it all back.
    rig.store.undo();
    assert!(rig.store.doc().get("symbols").is_none_or(|s| s.as_object().is_some_and(|m| m.is_empty())));
}

#[test]
fn pressing_morph_keeps_the_shapes_and_melts_them() {
    let mut rig = Rig::with_doc(offer_doc());
    rig.click(pos2(fx(1.5), row_y(0)));
    let m = rig.panel.ge.shown.clone().unwrap().morph.unwrap();
    rig.click(m.center());
    let doc = rig.store.doc();
    assert!(doc.get("symbols").is_none_or(|s| s.as_object().is_some_and(|m| m.is_empty())), "a morph needs no symbol");
    assert_eq!(list(&list(doc, "layers")[0], "cels")[0]["tween"]["kind"], "shape");
}

#[test]
fn no_thanks_closes_it_and_it_does_not_ask_again_on_that_stretch() {
    let mut rig = Rig::with_doc(offer_doc());
    rig.click(pos2(fx(2.5), row_y(0)));
    let x = rig.panel.ge.shown.clone().unwrap().close.center();
    rig.click(x);
    assert!(rig.panel.ge.shown.is_none());
    rig.click(pos2(fx(3.5), row_y(0)));
    assert!(rig.panel.ge.shown.is_none(), "it was turned down");
    assert!(rig.store.doc().get("symbols").is_none(), "and nothing was made");
}

#[test]
fn a_drag_takes_the_offer_away_and_playing_does_too() {
    let mut rig = Rig::with_doc(offer_doc());
    rig.click(pos2(fx(2.5), row_y(0)));
    assert!(rig.panel.ge.shown.is_some());
    // Pressing the key itself (left of the pill) and dragging it somewhere.
    rig.drag((fx(0.5), row_y(0)), (fx(1.5), row_y(0)), false);
    assert!(rig.panel.ge.shown.is_none());
    rig.store.undo();
    rig.click(pos2(fx(1.5), row_y(0)));
    assert!(rig.panel.ge.shown.is_some());
    rig.store.set_ui(fl_doc::store::UiPatch { playing: Some(true), ..Default::default() });
    rig.frame(vec![]);
    assert!(rig.panel.ge.shown.is_none());
}

#[test]
fn shift_clicks_on_held_frames_pick_several_drawings_and_add_a_frame_goes_on_each() {
    let mut rig = Rig::new();
    let shift = Modifiers { shift: true, ..Default::default() };
    let click = |rig: &mut Rig, p: egui::Pos2, m: Modifiers| {
        rig.frame(vec![Event::ModifiersChanged(m), Event::PointerMoved(p)]);
        rig.frame(vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: true, modifiers: m }]);
        rig.frame(vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: false, modifiers: m }]);
        rig.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    };
    // A plain click on the front layer's second drawing, then Shift on a held frame of the back layer's drawing.
    click(&mut rig, pos2(fx(4.5), row_y(0)), Modifiers::NONE);
    click(&mut rig, pos2(fx(2.5), row_y(1)), shift);
    click(&mut rig, pos2(fx(4.5), row_y(0)), shift);
    click(&mut rig, pos2(fx(4.5), row_y(0)), shift);
    let picked: Vec<String> = rig.panel.tl.keys.iter().cloned().collect();
    assert_eq!(picked, vec!["c:A:a1".to_string(), "c:B:b2".to_string()], "Shift picks a drawing, and again lets it go");
    assert_eq!(rig.cels("B"), vec![(0.0, 3.0), (3.0, 3.0)], "clicks move nothing");
    let o = fl_doc::tl::ops::Ops::new(&mut rig.store, Default::default()).insert_frame_picked(&picked);
    assert!(o.ok);
    assert_eq!(rig.cels("A"), vec![(0.0, 7.0)]);
    assert_eq!(rig.cels("B"), vec![(0.0, 3.0), (3.0, 4.0)]);
}

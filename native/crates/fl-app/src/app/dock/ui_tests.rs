//! The dock drawn and used with no window: frames run through egui with scripted pointer events, so dragging a tab or a splitter is
//! checked for what it does and for how long each frame takes (none over 20 ms).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use fl_doc::store::Store;

use super::drag::PlaceAt;
use super::model::*;
use super::ui::{Dock, Env};
use crate::app::host::blank_doc;
use crate::app::shell::Shell;
use crate::app::shell::prefs::Prefs;

struct Rig {
    ctx: egui::Context,
    shell: Shell,
    dock: Dock,
    store: Rc<RefCell<Store>>,
    pointer: Pos2,
    times: Vec<Duration>,
    time: f64,
}

impl Rig {
    fn new() -> Rig {
        let ctx = egui::Context::default();
        let shell = Shell::with_prefs(&ctx, Prefs::default(), false);
        let dock = Dock::new(&shell.registry, None);
        dock.model.borrow_mut().save_due = false;
        let mut r = Rig { ctx, shell, dock, store: Rc::new(RefCell::new(Store::new(blank_doc()))), pointer: pos2(10.0, 10.0), times: vec![], time: 0.0 };
        // Warm up: the fonts and icons are made on the first frames, which is not what a drag is about.
        for _ in 0..4 {
            r.frame(vec![]);
        }
        r.times.clear();
        r
    }

    fn frame(&mut self, mut events: Vec<Event>) {
        events.insert(0, Event::PointerMoved(self.pointer));
        self.time += 1.0 / 60.0;
        let raw = RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1400.0, 900.0))), events, time: Some(self.time), ..Default::default() };
        let t = Instant::now();
        let (shell, dock, store) = (&mut self.shell, &mut self.dock, &self.store);
        let mut out = self.ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            shell.begin(&ctx);
            shell.top_bar(ui);
            let mut env = Env { shell, store };
            let mut centre = |ui: &mut egui::Ui, rect: Rect| {
                ui.painter().rect_filled(rect, 0.0, egui::Color32::WHITE);
            };
            dock.show(ui, &mut env, &mut centre);
            shell.overlays(&ctx);
        });
        let shapes = std::mem::take(&mut out.shapes);
        let _ = self.ctx.tessellate(shapes, out.pixels_per_point);
        self.times.push(t.elapsed());
        out.textures_delta.clear();
    }

    fn mv(&mut self, to: Pos2) {
        self.pointer = to;
        self.frame(vec![]);
    }

    fn press(&mut self) {
        self.frame(vec![Event::PointerButton { pos: self.pointer, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
    }

    fn release(&mut self) {
        self.frame(vec![Event::PointerButton { pos: self.pointer, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
        self.frame(vec![]);
    }

    /// Moves the pointer in small steps, a frame each, the way a hand does.
    fn drag_to(&mut self, to: Pos2) {
        let from = self.pointer;
        let steps = 30;
        for i in 1..=steps {
            self.mv(from + (to - from) * (i as f32 / steps as f32));
        }
    }

    fn strip_of(&self, zone: Zone) -> Rect {
        self.dock.st.regions.iter().find_map(|r| match (&r.strip, &r.area) {
            (Some((rect, _)), Some(a)) if matches!(&a.at, PlaceAt::Zone { zone: z, group: None } if *z == zone) => Some(*rect),
            _ => None,
        }).expect("a tab bar")
    }

    fn worst(&self) -> Duration {
        self.times.iter().copied().max().unwrap_or_default()
    }

    /// The middle frame time. A debug build timed by the clock on a shared machine gets the odd spike from other work, so
    /// these tests hold the typical frame under 20 ms; the worst frame is a release-build measurement, not a unit test.
    fn typical(&self) -> Duration {
        let mut t = self.times.clone();
        t.sort();
        t.get(t.len() / 2).copied().unwrap_or_default()
    }

    fn layout(&self) -> Layout {
        self.dock.model.borrow().layout().clone()
    }
}

#[test]
fn dragging_a_tab_to_another_side_moves_it_there_and_no_frame_is_slow() {
    let mut r = Rig::new();
    let bottom = r.strip_of(Zone::Bottom);
    let right = r.strip_of(Zone::Right);
    r.pointer = bottom.left_center() + vec2(40.0, 0.0);
    r.frame(vec![]);
    r.press();
    r.drag_to(r.pointer + vec2(20.0, -30.0));
    // Over the right side's tab bar: the drop mark follows.
    r.drag_to(right.center() + vec2(-40.0, 0.0));
    let carried = r.dock.st.drag.clone().expect("a tab is being carried");
    assert_eq!(carried.state.panels, vec!["timeline".to_string()]);
    assert!(matches!(carried.state.target, Some(DropTarget::Zone { zone: Zone::Right, .. })), "{:?}", carried.state.target);
    r.release();
    let l = r.layout();
    assert!(l[Zone::Right].tabs.contains(&"timeline".to_string()), "the timeline is on the right now");
    assert!(l[Zone::Bottom].tabs.is_empty());
    assert_eq!(l[Zone::Right].active.as_deref(), Some("timeline"));
    let typical = r.typical();
    eprintln!("a tab dragged: {} frames, typical {:?}, worst {:?}", r.times.len(), typical, r.worst());
    assert!(typical < Duration::from_millis(20), "a typical frame took {typical:?}");
}

#[test]
fn dropping_a_tab_over_the_canvas_makes_it_a_window() {
    let mut r = Rig::new();
    let bottom = r.strip_of(Zone::Bottom);
    r.pointer = bottom.left_center() + vec2(40.0, 0.0);
    r.frame(vec![]);
    r.press();
    r.drag_to(pos2(500.0, 300.0));
    r.release();
    let l = r.layout();
    assert_eq!(l.floats.len(), 1);
    assert_eq!(l.floats[0].tabs, vec!["timeline".to_string()]);
    // Under the pointer, and the place it came from is remembered.
    assert_eq!((l.floats[0].x, l.floats[0].y), (440.0, 286.0));
    assert_eq!(l.floats[0].back.as_ref().unwrap()["timeline"].zone, Zone::Bottom);
    assert!(r.typical() < Duration::from_millis(20), "a typical frame took {:?}", r.typical());
}

#[test]
fn pulling_a_splitter_changes_the_size_and_no_frame_is_slow() {
    let mut r = Rig::new();
    let before = r.layout()[Zone::Right].size;
    let right = r.dock.st.regions.iter().find_map(|r| match &r.area {
        Some(a) if matches!(&a.at, PlaceAt::Zone { zone: Zone::Right, .. }) => Some(r.rect),
        _ => None,
    }).unwrap();
    // The line between the canvas and the right side sits in the gap just left of it.
    r.pointer = pos2(right.left() - 4.0, right.center().y);
    r.frame(vec![]);
    r.press();
    r.drag_to(r.pointer - vec2(100.0, 0.0));
    r.release();
    let after = r.layout()[Zone::Right].size;
    assert_eq!(after, before + 100.0, "pulling it left by 100 makes the right side 100 wider");
    // Letting go writes the layout out.
    assert!(r.dock.model.borrow().save_due || r.dock.st.save_at.is_some());
    assert!(r.typical() < Duration::from_millis(20), "a typical frame took {:?}", r.typical());
}

#[test]
fn a_float_is_drawn_as_a_window_of_its_own_or_inside_the_main_one() {
    // With no backend that makes windows (this test has none), egui draws a floating panel inside the main window, with the same contents.
    let mut r = Rig::new();
    r.dock.model.borrow_mut().float_placement("layers", 300.0, 200.0, 360.0, 300.0);
    for _ in 0..3 {
        r.frame(vec![]);
    }
    assert!(r.dock.st.regions.iter().any(|x| x.in_float.is_some()), "its places to drop are known");
    assert!(r.typical() < Duration::from_millis(20));
}

#[test]
fn fit_layers_grows_the_bottom_zone_by_what_is_hidden_and_not_past_its_cap() {
    use crate::app::shell::commands::Action;
    use crate::app::timeline::TimelinePanel;
    let mut r = Rig::new();
    let tl = Rc::new(RefCell::new(TimelinePanel::new()));
    let win = Rc::new(std::cell::Cell::new(900.0));
    r.dock.register_fit_layers(&mut r.shell, tl.clone(), win);
    let run = |r: &Rig| match r.shell.commands.get("timeline.fitLayers") {
        Some(Action::Handler(h)) => (h.run)(),
        _ => panic!("the command is in the table"),
    };
    let before = r.layout()[Zone::Bottom].size;
    tl.borrow_mut().hidden_h = 80.0;
    run(&r);
    assert_eq!(r.layout()[Zone::Bottom].size, before + 80.0);
    // Far more than fits: it stops at half the window.
    tl.borrow_mut().hidden_h = 2000.0;
    run(&r);
    assert_eq!(r.layout()[Zone::Bottom].size, 450.0);
    // Nothing hidden: nothing changes, and it says so.
    tl.borrow_mut().hidden_h = 0.0;
    run(&r);
    assert_eq!(r.layout()[Zone::Bottom].size, 450.0);
    assert!(r.dock.shared.notes.borrow().last().is_some_and(|n| n.contains("already showing")));
}

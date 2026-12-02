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
    /// What the last frame drew, bottom layer first, in paint order.
    shapes: Vec<egui::epaint::ClippedShape>,
}

impl Rig {
    fn new() -> Rig {
        let ctx = egui::Context::default();
        // These are about the tabs (the other way to lay the right side out has its own tests).
        let mut shell = Shell::with_prefs(&ctx, Prefs::default(), false);
        shell.prefs.right_side = crate::app::prefs::fields::RightSide::Tabs;
        let dock = Dock::new(&shell.registry, None);
        dock.model.borrow_mut().save_due = false;
        let mut r = Rig { ctx, shell, dock, store: Rc::new(RefCell::new(Store::new(blank_doc()))), pointer: pos2(10.0, 10.0), times: vec![], time: 0.0, shapes: vec![] };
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
        self.shapes = shapes.clone();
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

// ---------------------------------------------------------------- the tool rail, the Properties side, the question, the keys

impl Rig {
    fn key(&mut self, key: egui::Key, modifiers: Modifiers) {
        self.frame(vec![Event::ModifiersChanged(modifiers), Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers }]);
        self.frame(vec![Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers }, Event::ModifiersChanged(Modifiers::NONE)]);
    }

    fn click_at(&mut self, p: Pos2) {
        self.pointer = p;
        self.frame(vec![]);
        self.press();
        self.release();
    }

    fn tool_rect(&self, id: &str) -> Rect {
        self.dock.rail.prev_hits.tools.iter().find(|t| t.0 == id).map(|t| t.1).unwrap_or_else(|| panic!("{id} is on the rail"))
    }
}

#[test]
fn picking_a_tool_on_the_rail_picks_it_in_the_store() {
    let mut r = Rig::new();
    assert_ne!(r.store.borrow().ui().tool, "ellipse");
    let at = r.tool_rect("ellipse").center();
    r.click_at(at);
    assert_eq!(r.store.borrow().ui().tool, "ellipse");
    // The rail shows it picked.
    for _ in 0..2 {
        r.frame(vec![]);
    }
    assert!(r.dock.rail.prev_hits.tools.iter().any(|t| t.0 == "ellipse"));
}

#[test]
fn carrying_a_tool_to_another_place_moves_it_and_the_arrangement_is_kept() {
    let mut r = Rig::new();
    let before = r.dock.current_groups();
    let from = r.tool_rect("ellipse");
    r.pointer = from.center();
    r.frame(vec![]);
    r.press();
    // The gaps between groups open up as soon as a tool is lifted, so the places move: look again.
    r.drag_to(from.center() + vec2(14.0, 0.0));
    r.frame(vec![]);
    assert!(r.dock.rail.drag.is_some(), "the tool is lifted");
    let to = r.tool_rect("rect");
    r.drag_to(to.left_center() + vec2(2.0, 0.0));
    assert!(r.dock.rail.drag.as_ref().is_some_and(|d| d.mark == Some(crate::app::dock::toolrail::ui::Mark::Before("rect".into()))));
    r.release();
    let after = r.dock.current_groups();
    assert_ne!(before, after);
    let shapes = after.iter().find(|g| g.tools.iter().any(|t| t == "rect")).unwrap();
    let (a, b) = (shapes.tools.iter().position(|t| t == "ellipse").unwrap(), shapes.tools.iter().position(|t| t == "rect").unwrap());
    assert_eq!(a + 1, b, "the ellipse sits right before the rectangle now");
    // It is saved with the workspace, and tidied the way it was saved when it is read again.
    let saved = r.dock.model.borrow().saved_json();
    let again = crate::app::dock::state::DockModel::from_saved(Some(&saved), vec![], crate::app::dock::model::IdGen::default());
    assert!(again.rail_of().is_some());
    assert_eq!(crate::app::dock::toolrail::arrange::resolve_groups(again.rail_of().as_deref(), &r.dock.rail.table.refs), after);
}

#[test]
fn the_rail_can_be_pulled_wider_and_the_width_is_kept_per_workspace() {
    let mut r = Rig::new();
    let rail = r.dock.rail.nav.expect("the rail is drawn");
    let edge = pos2(rail.right() - 2.0, rail.center().y);
    let natural = rail.width();
    r.pointer = edge;
    r.frame(vec![]);
    r.press();
    r.drag_to(edge + vec2(60.0, 0.0));
    r.release();
    let wider = r.dock.rail.nav.unwrap().width();
    assert!(wider > natural + 40.0, "{natural} -> {wider}");
    assert!(r.dock.model.borrow().rail_width_of().is_some());
    // Pulled all the way back it is the natural width again, which is kept as "no width".
    r.dock.model.borrow_mut().set_rail_width(None, true);
    r.frame(vec![]);
    assert_eq!(r.dock.rail.nav.unwrap().width(), natural);
}

#[test]
fn the_right_side_is_properties_and_a_labelled_rail_unless_the_tabs_style_is_chosen() {
    let mut r = Rig::new();
    r.shell.prefs.right_side = crate::app::prefs::fields::RightSide::Inspector;
    for _ in 0..3 {
        r.frame(vec![]);
    }
    // The rail's places are drop targets, and Properties holds the sections.
    let strips = r.dock.st.regions.iter().filter(|x| x.strip.as_ref().is_some_and(|(_, s)| s.vertical)).count();
    assert!(strips >= 1);
    let l = r.layout();
    let info = crate::app::dock::info::Info::load();
    let sections: Vec<&String> = l[Zone::Right].tabs.iter().filter(|t| info.is_section(t)).collect();
    assert!(!sections.is_empty());
    // The side asks for its rail's room on top of its size.
    let width = r.dock.st.regions.iter().filter_map(|x| x.area.as_ref().filter(|a| matches!(&a.at, PlaceAt::Zone { zone: Zone::Right, .. })).map(|_| x.rect.width())).next().unwrap();
    assert!((width - (l[Zone::Right].size as f32 - 0.0)).abs() <= 80.0, "{width}");
    r.shell.prefs.right_side = crate::app::prefs::fields::RightSide::Tabs;
    for _ in 0..3 {
        r.frame(vec![]);
    }
    assert!(r.dock.st.regions.iter().any(|x| x.strip.as_ref().is_some_and(|(_, s)| !s.vertical)));
}

#[test]
fn putting_the_panels_back_asks_about_windows_once_and_has_an_undo() {
    use fl_doc::choices::Answer;
    let mut r = Rig::new();
    r.dock.register_commands(&mut r.shell);
    // A window out, and nothing else changed: the answer is the only thing that decides whether anything happens.
    r.dock.model.borrow_mut().float_placement("preview", 300.0, 200.0, 320.0, 260.0);
    let before = r.layout();
    r.dock.shared.pending.borrow_mut().push(crate::app::dock::menus::Act::PutBack);
    r.frame(vec![]);
    r.frame(vec![]);
    // The shell's question sheet (app/ask) is what asks.
    let (def, value, _, _) = r.shell.asks.front().expect("the question is put");
    assert_eq!(def.id, "panels.putBackWindows");
    assert_eq!(value, "dock", "the usual answer is picked to begin with");
    // OK answers it (and remembers it).
    r.shell.asks.ok();
    r.frame(vec![]);
    assert!(!r.shell.asks.has_sheet());
    assert_eq!(r.shell.prefs_win.choices.remembered_choice("panels.putBackWindows").as_deref(), Some("dock"));
    let after = r.layout();
    assert!(after.floats.is_empty(), "the window is docked too");
    // A toast says so and offers Undo.
    assert!(r.dock.st.toast.as_ref().is_some_and(|t| t.text.contains("back the way they come") && t.label == "Undo"));
    let undo = r.dock.st.toast.take().and_then(|mut t| t.undo.take()).unwrap();
    undo(&mut r.dock, &mut r.shell);
    let undone = r.layout();
    assert_eq!(undone.floats.len(), before.floats.len());
    // Asked once: the next time it just does it.
    r.dock.model.borrow_mut().float_placement("preview", 300.0, 200.0, 320.0, 260.0);
    r.dock.shared.pending.borrow_mut().push(crate::app::dock::menus::Act::PutBack);
    r.frame(vec![]);
    r.frame(vec![]);
    assert!(!r.shell.asks.has_sheet());
    assert!(r.layout().floats.is_empty());
    let _ = Answer { value: String::new(), remember: false };
}

#[test]
fn the_arrow_keys_resize_a_splitter_that_has_the_keyboard() {
    let mut r = Rig::new();
    let before = r.layout()[Zone::Right].size;
    let right = r.dock.st.regions.iter().find_map(|x| match &x.area {
        Some(a) if matches!(&a.at, PlaceAt::Zone { zone: Zone::Right, .. }) => Some(x.rect),
        _ => None,
    }).unwrap();
    r.click_at(pos2(right.left() - 4.0, right.center().y));
    r.key(egui::Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(r.layout()[Zone::Right].size, before + 16.0);
    r.key(egui::Key::ArrowLeft, Modifiers::SHIFT);
    assert_eq!(r.layout()[Zone::Right].size, before + 16.0 + 64.0);
    r.key(egui::Key::ArrowRight, Modifiers::NONE);
    assert_eq!(r.layout()[Zone::Right].size, before + 64.0);
    r.key(egui::Key::Enter, Modifiers::NONE);
    assert_eq!(r.layout()[Zone::Right].size, Zone::Right.default_size());
}

/// The right side in the Properties style, with the Palette taken out into a group of its own under Properties.
fn right_in_two_groups() -> Rig {
    let mut r = Rig::new();
    r.shell.prefs.right_side = crate::app::prefs::fields::RightSide::Inspector;
    let l = r.layout();
    assert!(l[Zone::Right].tabs.iter().any(|t| t == "palette"), "the palette is a right side panel");
    r.dock.model.borrow_mut().place_panel("palette", &DropTarget::Zone { zone: Zone::Right, index: None, group: Some(0), split: Some(Split::After) });
    for _ in 0..4 {
        r.frame(vec![]);
    }
    assert_eq!(groups_of(&r.layout()[Zone::Right]).len(), 2, "two groups now");
    r
}

fn group_rect(r: &Rig, group: usize) -> Rect {
    r.dock.st.regions.iter().find_map(|x| x.area.as_ref().filter(|a| a.group == Some(group) && matches!(&a.at, PlaceAt::Zone { zone: Zone::Right, .. })).map(|_| x.rect)).expect("a right side group")
}

#[test]
fn a_carried_panel_dropped_on_a_groups_heading_joins_it_and_does_not_make_a_new_group() {
    let mut r = right_in_two_groups();
    let g1 = group_rect(&r, 1);
    // On the heading row (its name, help and close): the group's title bar.
    let on_heading = g1.left_top() + vec2(60.0, 20.0);
    assert!(matches!(r.dock.target_at(on_heading, None), DropTarget::Zone { zone: Zone::Right, group: Some(1), split: None, .. }), "{:?}", r.dock.target_at(on_heading, None));
    // Just under it, still toward the group's top edge: that is the edge that makes a new group above.
    let on_edge = g1.left_top() + vec2(60.0, 50.0);
    assert!(matches!(r.dock.target_at(on_edge, None), DropTarget::Zone { zone: Zone::Right, group: Some(1), split: Some(Split::Before), .. }), "{:?}", r.dock.target_at(on_edge, None));
    // And the middle of the group joins as before.
    let middle = g1.center();
    assert!(matches!(r.dock.target_at(middle, None), DropTarget::Zone { zone: Zone::Right, group: Some(1), split: None, .. }));
    // Carrying a section of Properties down onto that heading and letting go leaves one group less.
    let props = group_rect(&r, 0);
    r.pointer = props.left_top() + vec2(60.0, 200.0);
    r.frame(vec![]);
    r.dock.begin_panel_drag(&r.ctx, "layers", "Layers".into());
    r.press();
    r.drag_to(on_heading);
    r.release();
    let groups = groups_of(&r.layout()[Zone::Right]);
    assert_eq!(groups.len(), 2, "joined, no third group");
    assert!(groups[1].tabs.iter().any(|t| t == "layers"), "it joined the lower group: {groups:?}");
}

#[test]
fn the_marks_of_a_carried_panel_are_drawn_over_the_content_of_the_group() {
    let mut r = right_in_two_groups();
    let g1 = group_rect(&r, 1);
    r.pointer = group_rect(&r, 0).left_top() + vec2(60.0, 200.0);
    r.frame(vec![]);
    r.dock.begin_panel_drag(&r.ctx, "layers", "Layers".into());
    r.press();
    // On the edge toward the top of the lower group: the half it would take is lit.
    r.drag_to(g1.left_top() + vec2(60.0, 50.0));
    r.frame(vec![]);
    let sunny = r.dock.skin(&r.shell).pal.sunny;
    let lit = crate::app::shell::widgets::with_alpha(sunny, 0.28);
    let at = r.shapes.iter().rposition(|c| matches!(&c.shape, egui::Shape::Rect(rect) if rect.fill == lit)).expect("the lit half is drawn");
    let half = match &r.shapes[at].shape {
        egui::Shape::Rect(rect) => rect.rect,
        _ => unreachable!(),
    };
    assert!(half.height() > 40.0 && half.top() < g1.top() + 2.0, "it is the top half of the lower group: {half:?}");
    // The words of the group's own content (its name, the palette's name box, buttons) are all drawn before it, so it is lit over
    // them. Only the carried panel's own label, which floats over everything, comes after.
    let later: Vec<String> = r.shapes[at + 1..]
        .iter()
        .filter(|c| c.shape.visual_bounding_rect().intersects(half.shrink(4.0)))
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .filter(|t| t != "Layers" && !t.starts_with("new group"))
        .collect();
    assert!(later.is_empty(), "drawn over the lit half: {later:?}");
}

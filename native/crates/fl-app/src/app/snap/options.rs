//! The Snapping options window (`src/canvas/SnapOptions.tsx`): the master switch, a tick for each thing to snap to for vector and pixel
//! layers, "all layers", how close it reaches, what the pen, pencil and brush do, the artboard tick, and a way back to the usual choices.
//! Changes land straight away and are kept (`View > Snapping options`, `view.snapOptions`).

use super::commands::{current_context, reset};
use super::{SnapContext, SnapTarget, DRAW_DISTANCE, SNAP_DISTANCE, SNAP_TARGETS};
use crate::app::canvas::overlays::{Overlays, ViewOpts};
use crate::app::controls::{slider, SliderSpec, Skin};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{Context, Id, Key, Modifiers, Ui};
use fl_doc::store::Store;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct SnapOptions {
    pub open: Rc<Cell<bool>>,
    opts: Rc<Cell<ViewOpts>>,
    store: Rc<RefCell<Store>>,
}

/// The words for each tick: the plain label, the industry word second, and what it does.
fn words(t: SnapTarget) -> (&'static str, Option<&'static str>) {
    match t {
        SnapTarget::Page => ("Page edges", None),
        SnapTarget::Centre => ("Page middle", Some("centre")),
        SnapTarget::Guides => ("Guides", None),
        SnapTarget::Grid => ("Grid", None),
        SnapTarget::Points => ("Line ends and points", Some("endpoints, anchors")),
        SnapTarget::Shapes => ("Other shapes", Some("edges and points")),
        SnapTarget::Spacing => ("Equal gaps", Some("spacing")),
        SnapTarget::Perspective => ("Perspective lines", Some("vanishing points")),
        SnapTarget::Plugins => ("Plugin guides", Some("from plugins")),
        SnapTarget::Cells => ("Pixel cells", Some("pixel-perfect")),
        SnapTarget::Angles => ("Angle steps", Some("hold Shift")),
        SnapTarget::Artboards => ("Other artboards", Some("edges and middles")),
    }
}

impl SnapOptions {
    pub fn new(opts: Rc<Cell<ViewOpts>>, store: Rc<RefCell<Store>>) -> SnapOptions {
        SnapOptions { open: Rc::new(Cell::new(false)), opts, store }
    }

    pub fn show(&mut self, ctx: &Context, shell: &mut Shell) {
        if !self.open.get() {
            return;
        }
        let (pal, look) = (shell.palette().clone(), shell.look());
        ui::raise(ctx, "snap-options");
        if ui::backdrop(ctx, &pal, "snap-options") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.open.set(false);
            return;
        }
        let here = self.store.try_borrow().map(|s| current_context(&s)).unwrap_or(SnapContext::Vector);
        let mut o = self.opts.get();
        let before = o;
        let mut done = false;
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        ui::window(ctx, &mut cx, "snap-options", 480.0, true, |ui, cx| body(ui, cx, &mut o, here, &mut done));
        if o != before {
            Overlays::set(&self.opts, |v| *v = o);
        }
        if done {
            self.open.set(false);
        }
    }
}

/// The ticks for each thing to snap to, the distances and the note under them: what the window and the Preferences page both show
/// (everything but the master switch and the buttons).
pub fn choices(ui: &mut Ui, cx: &mut Cx, o: &mut ViewOpts, here: SnapContext, marks: &mut Vec<(&'static str, egui::Rect)>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let cells_on = o.snap_picks.pixel.cells;
    // Where each part is, for the Preferences page to light it when search takes you there.
    let span = |ui: &Ui, top: f32| egui::Rect::from_min_max(egui::pos2(ui.min_rect().left(), top), egui::pos2(ui.min_rect().right(), ui.cursor().top()));
    let at = ui.cursor().top();
    egui::Grid::new("snap-grid").num_columns(3).spacing([18.0, 6.0]).show(ui, |ui| {
        ui.label("");
        for (c, name) in [(SnapContext::Vector, "Vector layers"), (SnapContext::Pixel, "Pixel layers")] {
            ui::words(ui, name, if here == c { 800 } else { 600 }, m.fs_small, if here == c { pal.text } else { pal.muted }, look, 120.0);
        }
        ui.end_row();
        for t in SNAP_TARGETS.into_iter().filter(|t| t.applies_in(SnapContext::Vector) || t.applies_in(SnapContext::Pixel)) {
            let (label, term) = words(t);
            ui::words(ui, &match term { Some(w) => format!("{label}  ({w})"), None => label.to_string() }, 400, m.fs_small, pal.text, look, 230.0);
            for c in [SnapContext::Vector, SnapContext::Pixel] {
                if !t.applies_in(c) {
                    ui::words(ui, "-", 400, m.fs_small, pal.faint, look, 20.0);
                    continue;
                }
                // Pixel cells wins on a pixel layer, so the ticks it overrides wait until it is unticked.
                let blocked = c == SnapContext::Pixel && cells_on && matches!(t, SnapTarget::Page | SnapTarget::Centre | SnapTarget::Guides | SnapTarget::Grid);
                let picks = match c { SnapContext::Pixel => &mut o.snap_picks.pixel, _ => &mut o.snap_picks.vector };
                let mut v = picks.get(t);
                ui.add_enabled_ui(!blocked, |ui| {
                    if ui::tick(ui, cx, Id::unique(("snap-tick", t.id(), c as u8)), &mut v, "", 400, pal.text, m.fs_small) {
                        picks.set(t, v);
                    }
                })
                .response
                .on_disabled_hover_text("Untick Pixel cells to snap pixel layers to this");
            }
            ui.end_row();
        }
    });
    marks.push(("What to snap to", span(ui, at)));
    ui::gap(ui, 6.0);
    let at = ui.cursor().top();
    ui::tick(ui, cx, Id::unique("snap-all-layers"), &mut o.snap_all_layers, "All layers, not just this one", 400, pal.text, m.fs_small);
    marks.push(("All layers, not just this one", span(ui, at)));
    ui::gap(ui, 4.0);
    let at = ui.cursor().top();
    let spec = SliderSpec::new(SNAP_DISTANCE.0, SNAP_DISTANCE.1).step(1.0);
    if let Some(v) = slider(ui, Skin::new(&pal, look), "snap-distance", "Snap distance", o.snap_distance, &spec, &format!("{} px", o.snap_distance), true).value {
        o.snap_distance = v.round();
    }
    marks.push(("Snap distance", span(ui, at)));
    ui::gap(ui, 4.0);
    let at = ui.cursor().top();
    ui::tick(ui, cx, Id::unique("snap-draw"), &mut o.snap_draw, "Pen, pencil and brush snap their start and end", 400, pal.text, m.fs_small);
    marks.push(("Pen, pencil and brush snap their start and end", span(ui, at)));
    let at = ui.cursor().top();
    let spec = SliderSpec::new(DRAW_DISTANCE.0, DRAW_DISTANCE.1).step(1.0);
    if let Some(v) = slider(ui, Skin::new(&pal, look), "snap-draw-distance", "Pull for drawing tools", o.snap_draw_distance, &spec, &format!("{} px", o.snap_draw_distance), o.snap_draw).value {
        o.snap_draw_distance = v.round();
    }
    marks.push(("Pull for drawing tools", span(ui, at)));
    ui::gap(ui, 4.0);
    for t in SNAP_TARGETS.into_iter().filter(|t| t.applies_in(SnapContext::Artboard)) {
        let (label, term) = words(t);
        let mut v = o.snap_picks.artboard.get(t);
        if ui::tick(ui, cx, Id::unique(("snap-tick", t.id())), &mut v, &match term { Some(w) => format!("{label} ({w})"), None => label.to_string() }, 400, pal.text, m.fs_small) {
            o.snap_picks.artboard.set(t, v);
        }
    }
    ui::gap(ui, 6.0);
    ui::words(ui, "Angle steps work with Shift, so the switch and Ctrl don\u{2019}t stop them. Pen, pencil and brush only pull the start and end of a line, never the middle. Perspective lines and the grid only snap while they show.", 400, m.fs_small, pal.muted, look, ui.available_width());
}

fn body(ui: &mut Ui, cx: &mut Cx, o: &mut ViewOpts, here: SnapContext, done: &mut bool) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = 480.0 - 44.0;
    // On a small screen the choices scroll, and the foot (Done) stays where it can be pressed.
    let room = (ui.ctx().content_rect().height() - 48.0 - 64.0).max(160.0);
    egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
            ui.set_width(inner);
            ui::words(ui, "Snapping", 800, 17.0, pal.text, look, inner);
            ui::gap(ui, 4.0);
            let master = if o.snap { "Snapping is on. Hold Ctrl while dragging to skip it for a moment." } else { "Snapping is off." };
            ui::tick(ui, cx, Id::unique("snap-master"), &mut o.snap, master, 700, pal.text, m.fs);
            ui::gap(ui, 8.0);
            choices(ui, cx, o, here, &mut Vec::new());
            ui::gap(ui, 8.0);
        });
    });
    ui::line(ui, &pal, 480.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            if ui::btn(ui, cx, Id::unique("snap-done"), "Done", ui::Kind::Primary, true) {
                *done = true;
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("snap-reset"), "Reset to defaults", false, false) {
                reset(o);
            }
        });
    });
}

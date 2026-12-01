//! The Grid and perspective settings window (`src/canvas/GridSettings.tsx`): none, squares or isometric, how big one square is, the
//! isometric slope, the snapping switch, and the perspective guides (none, one point, two point) and whether they show. Changes land
//! straight away and are kept (`View > Grid and perspective settings`, `view.gridSettings`).

use super::overlays::{Grid, Overlays, ViewOpts};
use crate::app::controls::Skin;
use crate::app::edit::widgets::chip;
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{Context, Id, Key, Modifiers, Ui};
use fl_doc::edit_ops::{clean_dpi, is_unit, px_to, round_in, to_px, unit_places, DEFAULT_DPI};
use fl_doc::store::Store;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct GridSettings {
    pub open: Rc<Cell<bool>>,
    opts: Rc<Cell<ViewOpts>>,
    store: Rc<RefCell<Store>>,
}

impl GridSettings {
    pub fn new(opts: Rc<Cell<ViewOpts>>, store: Rc<RefCell<Store>>) -> GridSettings {
        GridSettings { open: Rc::new(Cell::new(false)), opts, store }
    }

    pub fn register(&self, shell: &mut Shell) {
        let open = self.open.clone();
        shell.commands.register("view.gridSettings", crate::app::shell::commands::Handler::new(move || open.set(true)));
    }

    pub fn show(&mut self, ctx: &Context, shell: &mut Shell) {
        if !self.open.get() {
            return;
        }
        let (pal, look) = (shell.palette().clone(), shell.look());
        ui::raise(ctx, "grid-settings");
        if ui::backdrop(ctx, &pal, "grid-settings") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.open.set(false);
            return;
        }
        let points = self.store.try_borrow().map(|s| s.doc().get("perspective").and_then(|p| p.get("points")).and_then(|p| p.as_array()).map_or(0, Vec::len)).unwrap_or(0);
        // The size is shown in the units chosen in Preferences, worked out with this drawing's dots per inch.
        let unit = if is_unit(&shell.prefs.units) { shell.prefs.units.clone() } else { "px".into() };
        let dpi = self.store.try_borrow().map(|s| clean_dpi(s.doc().get("dpi").and_then(|d| d.as_f64()))).unwrap_or(DEFAULT_DPI);
        let mut o = self.opts.get();
        let before = o;
        let (mut done, mut persp) = (false, None::<u8>);
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        ui::window(ctx, &mut cx, "grid-settings", 460.0, true, |u, cx| body(u, cx, &mut o, points, (&unit, dpi), &mut done, &mut persp));
        if o != before {
            Overlays::set(&self.opts, |v| *v = o);
        }
        if let Some(n) = persp {
            shell.request(match n {
                0 => "view.removePerspective",
                1 => "view.perspective1",
                _ => "view.perspective2",
            });
        }
        if done {
            self.open.set(false);
        }
    }
}

fn row(ui: &mut Ui, cx: &Cx, label: &str) {
    ui::words(ui, label, 700, cx.look.metrics().fs_small, cx.pal.muted, cx.look, 400.0);
    ui::gap(ui, 2.0);
}

fn body(ui: &mut Ui, cx: &mut Cx, o: &mut ViewOpts, points: usize, (unit, dpi): (&str, f64), done: &mut bool, persp: &mut Option<u8>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = 460.0 - 44.0;
    let sk = Skin::new(&pal, look);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Grid and perspective", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 8.0);
        row(ui, cx, "Grid");
        ui.horizontal(|ui| {
            for (g, label) in [(Grid::Off, "None"), (Grid::Square, "Squares"), (Grid::Iso, "Isometric")] {
                if chip(ui, sk, Id::unique(("grid-kind", label)), label, o.grid == g, true).clicked() {
                    o.grid = g;
                }
            }
        });
        ui::gap(ui, 8.0);
        row(ui, cx, if o.grid == Grid::Iso { "Size (the width of one diamond)" } else { "Size (the width of one square)" });
        // Shown in the chosen unit, and kept in pixels: the box only writes when the number in it was changed.
        let shown = round_in(px_to(o.grid_size, unit, dpi), unit);
        let mut typed = shown;
        ui.horizontal(|ui| {
            let places = unit_places(unit) as usize;
            let speed = if unit == "px" { 1.0 } else { 0.1 };
            ui.add(egui::DragValue::new(&mut typed).range(0.0..=1.0e6).speed(speed).max_decimals(places).suffix(format!(" {unit}")));
        });
        if typed != shown && typed > 0.0 {
            o.grid_size = to_px(typed, unit, dpi).clamp(1.0, 4096.0);
        }
        if o.grid == Grid::Iso {
            ui::gap(ui, 8.0);
            row(ui, cx, "Slope");
            ui.horizontal_wrapped(|ui| {
                if chip(ui, sk, Id::unique("grid-slope-21"), "2:1 (pixel art)", !o.iso_30, true).clicked() {
                    o.iso_30 = false;
                }
                if chip(ui, sk, Id::unique("grid-slope-30"), "30 degrees (true isometric)", o.iso_30, true).clicked() {
                    o.iso_30 = true;
                }
            });
        }
        ui::gap(ui, 8.0);
        ui::tick(ui, cx, Id::unique("grid-snap"), &mut o.snap, "Snap to the grid, guides and page (the same switch as View, Snap)", 400, pal.text, m.fs_small);
        ui::gap(ui, 8.0);
        ui::line(ui, &pal, inner);
        ui::gap(ui, 8.0);
        row(ui, cx, "Perspective");
        ui.horizontal(|ui| {
            for (n, label) in [(0usize, "None"), (1, "One point"), (2, "Two point")] {
                if chip(ui, sk, Id::unique(("grid-persp", label)), label, points == n, true).clicked() && points != n {
                    *persp = Some(n as u8);
                }
            }
        });
        if points > 0 {
            ui::gap(ui, 6.0);
            ui::tick(ui, cx, Id::unique("grid-show-persp"), &mut o.perspective, "Show the perspective guides", 400, pal.text, m.fs_small);
        }
        ui::gap(ui, 6.0);
        let help = if points > 0 {
            "Drag the round handles on the canvas to move the vanishing points. Two points keep the horizon level; hold Shift to tilt it. Lock guides (View menu) stops them moving."
        } else {
            "Perspective guides are lines that meet at a vanishing point, to help draw things that get smaller into the distance."
        };
        ui::words(ui, help, 400, m.fs_small, pal.faint, look, inner);
        ui::gap(ui, 6.0);
    });
    ui::line(ui, &pal, 460.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            if ui::btn(ui, cx, Id::unique("grid-done"), "Done", ui::Kind::Primary, true) {
                *done = true;
            }
        });
    });
}

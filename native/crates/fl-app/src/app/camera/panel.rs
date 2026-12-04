//! The Camera section of Properties (`src/camera/CameraPanel.tsx`). It reads the document through `ops::read`, draws, and makes its
//! edits through `ops` (and the camera's own commands for the buttons), so everything it does is the same as the tool, the menu and the
//! palette do.

use super::ops::{self, DepthRow, Field, Seen};
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::edit::panels::scrolled;
use crate::app::edit::symbol_panel::{self, Act, TweenSeen};
use crate::app::edit::widgets::{cell_height, chip, note, num_box, shown, two_cells, NumOut};
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::timeline::edit::Hub;
use egui::{pos2, vec2, Color32, Id, Rect, Sense, Ui};
use fl_doc::edit_ops as eo;
use fl_doc::store::Store;
use std::cell::RefCell;
use std::rc::Rc;

pub struct CameraPanel {
    store: Rc<RefCell<Store>>,
    hub: Rc<Hub>,
    shared: Rc<crate::app::canvas::commands::Shared>,
    height: f32,
}

impl CameraPanel {
    pub fn new(store: Rc<RefCell<Store>>, hub: Rc<Hub>, shared: Rc<crate::app::canvas::commands::Shared>) -> CameraPanel {
        CameraPanel { store, hub, shared, height: 260.0 }
    }
}

/// What the person did in the panel this frame.
enum Do {
    Field(Field, f64),
    Depth(String, f64),
    Tween(Act),
}

impl Panel for CameraPanel {
    fn id(&self) -> &str {
        "camera"
    }
    fn title(&self) -> &str {
        "Camera"
    }
    fn icon(&self) -> &str {
        "camera"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let (seen, tween) = match self.store.try_borrow() {
            Ok(st) => {
                let seen = ops::read(&st);
                let tween = seen.camera_picked.then(|| symbol_panel::tween_seen(&st)).flatten();
                (seen, tween)
            }
            Err(_) => return,
        };
        let settings = self.shared.settings.get();
        let unit = cx.shell.prefs.units.clone();
        let mut todo: Vec<Do> = Vec::new();
        let mut height = self.height;
        scrolled(ui, cx, "camera-scroll", &mut height, |ui, cx, sk| {
            body(ui, cx, sk, &seen, tween.as_ref(), (settings.through_camera, settings.camera_while_playing), &unit, &mut todo);
        });
        self.height = height;
        if todo.is_empty() {
            return;
        }
        let Ok(mut st) = self.store.try_borrow_mut() else { return };
        for d in todo {
            match d {
                Do::Field(f, v) => {
                    if let Some(say) = ops::set_field(&mut st, f, v) {
                        self.hub.warn(&say.text);
                    }
                }
                Do::Depth(id, v) => ops::set_depth(&mut st, &id, v),
                Do::Tween(a) => symbol_panel::apply_tween(&mut st, &self.hub, tween.as_ref(), a),
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn body(ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin, seen: &Seen, tween: Option<&TweenSeen>, through: (bool, bool), unit: &str, todo: &mut Vec<Do>) {
    if seen.in_symbol {
        note(ui, sk, "The camera belongs to the main scene. Go back out of the symbol to change it.");
        return;
    }
    let Some(cam) = &seen.camera else {
        note(ui, sk, "A camera frames your scene: pan across a wide background, zoom in for a close-up, or tilt for drama. Exports and playback show what it sees.");
        ui.add_space(8.0);
        if chip(ui, sk, Id::unique("cam-add"), "Add a camera", false, true).on_hover_text("Adds a camera layer on top of the others").clicked() {
            cx.shell.request("camera.add");
        }
        return;
    };
    if controls::inline::toggle(ui, sk, "cam-through", "Look through the camera", through.0, "See just what the camera sees (Shift+C). You can still draw.") {
        cx.shell.request("camera.lookThrough");
    }
    ui.add_space(4.0);
    if controls::inline::toggle(ui, sk, "cam-playing", "Look through it while playing", through.1, "") {
        cx.shell.request("camera.whilePlaying");
    }
    if !cam.visible {
        ui.add_space(6.0);
        note(ui, sk, "The camera layer is hidden, so the camera is off: exports show the whole stage.");
    }
    ui.add_space(controls::FIELD_GAP);
    controls::head(ui, sk, &format!("Where it looks on frame {}", fl_geom::js::num_to_string(seen.frame + 1.0)), None);
    ui.add_space(4.0);
    match &cam.view {
        Some(v) => {
            if !v.on_key {
                note(ui, sk, "Changing it here makes a new camera key on this frame. It glides there if the camera has in-betweens.");
                ui.add_space(4.0);
            }
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let len = |px: f64| shown(eo::px_to(px, unit, seen.dpi)).replace("-0", "0");
            let suffix = if unit == "px" { "" } else { unit };
            let step = if unit == "px" { 1.0 } else { 10f64.powi(-(eo::unit_places(unit) as i32)) };
            let px = |o: NumOut| match o {
                NumOut::Set(v) | NumOut::Step(v) => eo::to_px(v, unit, seen.dpi),
            };
            let plain = |o: NumOut| match o {
                NumOut::Set(v) | NumOut::Step(v) => v,
            };
            let (a, b) = two_cells(ui, sk);
            if let Some(o) = num_box(ui, sk, Id::unique("cam-x"), "X", &len(v.x), suffix, a, step, false) {
                todo.push(Do::Field(Field::X, px(o)));
            }
            if let Some(o) = num_box(ui, sk, Id::unique("cam-y"), "Y", &len(v.y), suffix, b, step, false) {
                todo.push(Do::Field(Field::Y, px(o)));
            }
            let (a, b) = two_cells(ui, sk);
            if let Some(o) = num_box(ui, sk, Id::unique("cam-zoom"), "Zoom", &shown(v.zoom * 100.0), "%", a, 5.0, false) {
                todo.push(Do::Field(Field::Zoom, plain(o)));
            }
            if let Some(o) = num_box(ui, sk, Id::unique("cam-turn"), "Turn", &shown(v.rotation), "\u{b0}", b, 1.0, false) {
                todo.push(Do::Field(Field::Turn, plain(o)));
            }
            ui.horizontal_wrapped(|ui| {
                if chip(ui, sk, Id::unique("cam-whole"), "Whole stage again", false, true).clicked() {
                    cx.shell.request("camera.reset");
                }
                if !seen.camera_picked && chip(ui, sk, Id::unique("cam-pick"), "Move it on the canvas", false, true).clicked() {
                    cx.shell.request("camera.pick");
                }
            });
        }
        None => note(ui, sk, "The camera has no key on this frame. Drag its bar in the timeline to cover it."),
    }
    if seen.camera_picked {
        if let Some(t) = tween {
            ui.add_space(controls::FIELD_GAP);
            let mut acts = Vec::new();
            symbol_panel::tween_section(ui, sk, t, false, &mut acts);
            todo.extend(acts.into_iter().map(Do::Tween));
        }
    }
    depths(ui, sk, &seen.depths, todo);
}

/// "Distance from the camera (parallax)": one number per layer.
fn depths(ui: &mut Ui, sk: Skin, rows: &[DepthRow], todo: &mut Vec<Do>) {
    if rows.is_empty() {
        return;
    }
    ui.add_space(controls::FIELD_GAP);
    controls::head(ui, sk, "Distance from the camera (parallax)", None);
    ui.add_space(4.0);
    note(ui, sk, "Far layers drift slowly when the camera pans, near ones rush past. 0 is on the stage, 1 is twice as far, 3 is four times as far. Below 0 is closer.");
    ui.add_space(6.0);
    let m = sk.look.metrics();
    for row in rows {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, cell_height(ui, sk)), Sense::hover());
        let cell_w = ((w - 8.0) / 2.0).floor();
        let name_r = Rect::from_min_size(r.min, vec2(w - cell_w - 8.0, r.height()));
        let box_r = Rect::from_min_size(pos2(r.right() - cell_w, r.top()), vec2(cell_w, r.height()));
        let g = crate::app::shell::widgets::layout_fit(ui.painter(), &row.name, font(sk.look, 600, m.fs), sk.pal.text, name_r.width(), false);
        ui.painter().galley(pos2(name_r.left(), name_r.bottom() - 14.0 - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        let tip = format!("Moves at {}% of the camera's speed", fl_geom::js::num_to_string((row.factor * 100.0).round()));
        ui.interact(name_r, Id::unique(("cam-depth-name", &row.id)), Sense::hover()).tip(&tip);
        if let Some(o) = num_box(ui, sk, Id::unique(("cam-depth", &row.id)), "Distance", &shown(row.depth), "", box_r, 0.25, false) {
            let (NumOut::Set(v) | NumOut::Step(v)) = o;
            todo.push(Do::Depth(row.id.clone(), v));
        }
        ui.add_space(6.0);
    }
}

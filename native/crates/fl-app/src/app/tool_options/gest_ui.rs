//! The options of the point tools and the view tools (`PointsOptions.tsx`, `WidthOptions.tsx`, `ViewOptions.tsx`): a few buttons and a
//! line of what to do. The buttons ask the tools in hand (`GAct`); the zoom buttons run the view's own commands.

use super::GAP;
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::PanelCx;
use crate::app::draw::gestures::GAct;
use egui::Ui;

impl super::ToolOptionsPanel {
    pub(super) fn points_options(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
        let point = self.state.borrow().gest_info.point;
        let (smooth, can_delete) = point.unwrap_or((false, false));
        let mut ask: Option<GAct> = None;
        if controls::button(ui, s, "points-corner", "Make corner", true, point.is_some() && smooth).clicked() {
            ask = Some(GAct::PointsSmooth);
        }
        ui.add_space(4.0);
        if controls::button(ui, s, "points-smooth", "Make smooth", true, point.is_some() && !smooth).clicked() {
            ask = Some(GAct::PointsSmooth);
        }
        ui.add_space(4.0);
        if controls::button(ui, s, "points-delete", "Delete point", true, can_delete).clicked() {
            ask = Some(GAct::PointsDelete);
        }
        ui.add_space(4.0);
        if controls::button(ui, s, "points-width", "Shape the width", true, true).clicked() {
            cx.shell.request("width.tool");
        }
        if let Some(a) = ask {
            self.state.borrow_mut().gest_acts.push(a);
        }
        ui.add_space(GAP);
        controls::tip(ui, s, "Click a shape to see its points. Drag a point to move it, or a handle to bend the curve (Alt bends one side). Click the line to add a point. Alt+click a point to switch corner and smooth.");
    }

    pub(super) fn width_options(&mut self, ui: &mut Ui, s: Skin) {
        let (stops, picked) = self.state.borrow().gest_info.stops.unwrap_or((0, false));
        let has = self.state.borrow().gest_info.stops.is_some();
        let mut ask: Option<GAct> = None;
        if controls::button(ui, s, "width-delete", "Delete point", true, picked).clicked() {
            ask = Some(GAct::WidthDelete);
        }
        ui.add_space(4.0);
        if controls::button(ui, s, "width-even", "Make even", true, has && stops > 0).clicked() {
            ask = Some(GAct::WidthEven);
        }
        if let Some(a) = ask {
            self.state.borrow_mut().gest_acts.push(a);
        }
        ui.add_space(GAP);
        controls::tip(ui, s, "Click a line, then drag its edge to make it fat or thin there. Shift+drag a point slides it along the line. Alt+click a point takes it away. For a quick start, pick a shape under Dashes, arrows and width.");
    }

    pub(super) fn zoom_options(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
        controls::tip(ui, s, "Click to zoom in. Alt+click to zoom out. Drag a box to zoom right to it.");
        ui.add_space(GAP);
        view_buttons(ui, cx, s);
    }

    pub(super) fn hand_options(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
        controls::tip(ui, s, "Drag to move the page around. You can also hold Space while using any tool, or use the middle mouse button.");
        ui.add_space(GAP);
        view_buttons(ui, cx, s);
    }

    /// The Gradient tool's options (`GradientToolOptions.tsx`). Today's repeat the fill and outline boxes, the kinds of paint and the
    /// gradient bar here; they are in the Colours section of Properties, so this says so under the tip.
    pub(super) fn gradient_options(&mut self, ui: &mut Ui, s: Skin) {
        controls::tip(ui, s, "Drag across a shape to set where its gradient starts and ends. Drag the square ends to adjust. Shift keeps 45 degree steps.");
        ui.add_space(GAP);
        controls::tip(ui, s, "The fill and outline boxes, what they are made of and the gradient's colours are in the Colours section.");
    }

    pub(super) fn camera_options(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
        controls::tip(ui, s, "Drag the camera's frame to pan, its corners to zoom and its knob to turn. Change it on another frame and it glides there.");
        ui.add_space(GAP);
        if controls::button(ui, s, "camera-reset", "Whole stage again", true, true).clicked() {
            cx.shell.request("camera.reset");
        }
        ui.add_space(4.0);
        if controls::button(ui, s, "camera-look", "Look through the camera", true, true).clicked() {
            cx.shell.request("camera.lookThrough");
        }
    }

    pub(super) fn builder_options(&mut self, ui: &mut Ui, s: Skin) {
        let join = self.state.borrow().gest_info.build_join;
        if let Some(i) = controls::choice(ui, s, "builder-mode", "Dragging across", &["Joins them", "Takes them away"], if join { 0 } else { 1 }, true) {
            self.state.borrow_mut().gest_acts.push(GAct::BuildJoin(i == 0));
        }
        ui.add_space(GAP);
        let now = self.choices.current_choice("shapes.buildLook").unwrap_or_else(|| "dragged".into());
        if let Some(i) = controls::choice(ui, s, "builder-look", "Joined shape wears", &["Where you began", "Bottom shape"], if now == "bottom" { 1 } else { 0 }, true) {
            self.choices.set_choice("shapes.buildLook", Some(if i == 1 { "bottom" } else { "dragged" }));
        }
        ui.add_space(GAP);
        controls::tip(ui, s, "Where shapes overlap, they make little bits. Drag across the ones you want as one shape. Alt-drag (or Shift-drag) does the other thing. Pick two or more shapes first to work on just those.");
    }

    /// Record a move: how closely the keys follow the hand, and whether the move is kept as keys or as one path (`RecordOptions.tsx`).
    pub(super) fn record_options(&mut self, ui: &mut Ui, s: Skin) {
        use crate::app::controls::{slider, SliderSpec};
        let (detail, path, face) = {
            let st = self.state.borrow();
            (st.settings.record_detail, st.settings.record_keep == "path", st.settings.record_face)
        };
        controls::tip(ui, s, "Press on the canvas and drag what is picked while the timeline plays. Let go, and your drag becomes keys.");
        ui.add_space(GAP);
        let out = slider(ui, s, "record-detail", "Detail", detail, &SliderSpec::new(0.0, 1.0).step(0.01), &format!("{}%", (detail * 100.0).round()), true);
        if let Some(v) = out.value {
            self.state.borrow_mut().set_settings(|t| t.record_detail = v);
        }
        controls::tip(ui, s, "Low gives a few smooth keys. High follows your hand closely, up to a key on every frame.");
        ui.add_space(GAP);
        if let Some(i) = controls::choice(ui, s, "record-keep", "Keep it as", &["Keys", "One path"], usize::from(path), true) {
            self.state.borrow_mut().set_settings(|t| t.record_keep = if i == 1 { "path".into() } else { "keys".into() });
        }
        if path {
            ui.add_space(GAP);
            if controls::toggle(ui, s, "record-face", "Face the way it goes", face, true) {
                self.state.borrow_mut().set_settings(|t| t.record_face = !face);
            }
        }
    }

    pub(super) fn notes_options(&mut self, ui: &mut Ui, s: Skin) {
        let now = self.choices.current_choice("notes.pin").unwrap_or_else(|| "frame".into());
        let list = ["frame", "page", "layer"];
        if let Some(i) = controls::choice(ui, s, "notes-pin", "New notes belong to", &["The frame", "The page", "The layer"], list.iter().position(|w| *w == now).unwrap_or(0), true) {
            self.choices.set_choice("notes.pin", Some(list[i]));
        }
        ui.add_space(GAP);
        controls::tip(ui, s, "Click the picture to leave a note, then type. A note on a frame only shows while you are on that frame; a note on the page shows all the time. You can move any note later from its card.");
    }
}

/// Zoom in, Zoom out, Fit to window, 100% and Centre, side by side and wrapping (`Buttons` in `ViewOptions.tsx`).
fn view_buttons(ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (id, label, command) in [("view-in", "Zoom in", "view.zoomIn"), ("view-out", "Zoom out", "view.zoomOut"), ("view-fit", "Fit to window", "view.fit"), ("view-100", "100%", "view.zoom100"), ("view-centre", "Centre", "view.center")] {
            if controls::button(ui, s, id, label, false, true).clicked() {
                cx.shell.request(command);
            }
        }
    });
}

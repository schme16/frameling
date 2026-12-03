//! The Tool options panel (`src/canvas/panels/ToolOptionsPanel.tsx`, `src/tools/options/BrushOptions.tsx`, `PencilOptions.tsx`,
//! `EraserOptions.tsx`, `src/tablet/PenOptions.tsx`): the options of the brush, the pencil and the eraser that exist natively, reading and
//! writing the fields today's do. The brush's own settings are the store's (`ui.brush`, as in the file's remembered brush); the pencil's
//! and eraser's sizes are `ToolSettings`; each tool's pressure switches and stabilizer are the pen settings; "Rub out" is the choice
//! `eraser.vectorWay`. The sums are `fl_doc::tool_options`, held to today's.
//!
//! Left for the brush feel work (phase 6): the brush library, the tip and its parts, the dab settings and the textures, the pixel layer
//! options, mirror drawing, Hold to tidy and the clean pencil line. They are shown greyed with a note, so nothing seems to be missing.

mod bar;
mod pixel;
pub mod line_cmds;
pub mod misc_cmds;
mod select_ui;
pub mod mirror_ui;
mod gest_ui;
mod xform_ui;
mod marks_ui;
mod media;
mod retouch;
mod preview;
mod shapes;
pub mod state;
mod text_ui;
pub use bar::BAR_H;

pub use state::{PenPatch, ToolState};

use crate::app::shell::tip::TipExt;
use crate::app::controls::{self, slider, SliderSpec, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, self_sized_scroll};
use egui::{pos2, vec2, Color32, Sense, Ui};
use fl_doc::choices::Choices;
use fl_doc::doc::find_layer;
use fl_doc::store::Store;
use fl_doc::tool_options as t;
use fl_pen::settings::StabMode;
use std::cell::RefCell;
use std::rc::Rc;

const PAD: f32 = 12.0;
const GAP: f32 = controls::FIELD_GAP;

pub struct ToolOptionsPanel {
    state: Rc<RefCell<ToolState>>,
    choices: Choices,
    height: f32,
    /// What the rig tools' options act on (set once the rig is plugged in).
    rig: Option<Rc<crate::app::rig::actions::Acts>>,
    /// The tile tools' options (`tiles/options.rs`), once the tile workspace is plugged in.
    tiles: Option<crate::app::tiles::options::TileOptions>,
    /// The pixel brush's picker and sample (`pixel.rs`).
    pixel_ui: pixel::PixelUi,
    /// What the View menu has on (the perspective guides showing), for the "On a plane" choice.
    view: Option<Rc<std::cell::Cell<crate::app::canvas::overlays::ViewOpts>>>,
    /// Set for the Text panel's copy, which has the tool options' text fields under its own words box and so leaves out the intro.
    in_text_panel: bool,
    /// The brush library: the picker and the tip under the brush preview.
    library: Option<Rc<crate::app::brushes::Library>>,
    /// The Marks tool's pen (`marks_ui.rs`).
    marks: Option<crate::app::marks::Shared>,
    /// The Artboard tool's fields and buttons (the Artboards panel's own, so they edit the same way).
    boards: Option<crate::app::boards::panel::ArtboardsPanel>,
    /// The brush and pencil previews, kept until the brush or the colour changes.
    previews: crate::app::brushes::samples::Cache,
}

impl ToolOptionsPanel {
    pub fn new(state: Rc<RefCell<ToolState>>, choices: Choices) -> ToolOptionsPanel {
        ToolOptionsPanel { state, choices, height: 420.0, rig: None, tiles: None, pixel_ui: Default::default(), view: None, in_text_panel: false, library: None, marks: None, boards: None, previews: Default::default() }
    }

    /// The text fields of the options for the Text panel in the dock (`app/draw/text_panel.rs`).
    pub fn for_text_panel(state: Rc<RefCell<ToolState>>, choices: Choices) -> ToolOptionsPanel {
        ToolOptionsPanel { in_text_panel: true, ..ToolOptionsPanel::new(state, choices) }
    }

    /// The picked text's fields: font, look, spacing, on a curve, animations and Convert to shapes.
    pub fn text_fields(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin) {
        self.text(ui, cx, sk);
    }

    /// Gives the panel what the View menu has on.
    pub fn with_view(mut self, view: Rc<std::cell::Cell<crate::app::canvas::overlays::ViewOpts>>) -> ToolOptionsPanel {
        self.view = Some(view);
        self
    }

    /// Gives the panel the Marks tool's pen.
    pub fn with_marks(mut self, marks: crate::app::marks::Shared) -> ToolOptionsPanel {
        self.marks = Some(marks);
        self
    }

    /// Gives the panel the brush library for the vector brush's picker and tip.
    pub fn with_library(mut self, lib: Rc<crate::app::brushes::Library>) -> ToolOptionsPanel {
        self.library = Some(lib);
        self
    }

    /// Gives the panel the rig's options for the bone, pose and weights tools.
    pub fn with_tiles(mut self, hub: crate::app::tiles::TileHub) -> ToolOptionsPanel {
        self.tiles = Some(crate::app::tiles::options::TileOptions::new(hub));
        self
    }

    /// Gives the panel the artboards, for the Artboard tool's options.
    pub fn with_boards(mut self, boards: Rc<crate::app::boards::Boards>) -> ToolOptionsPanel {
        self.boards = Some(crate::app::boards::panel::ArtboardsPanel::for_tool_options(boards));
        self
    }

    pub fn with_rig(mut self, acts: Rc<crate::app::rig::actions::Acts>) -> ToolOptionsPanel {
        self.rig = Some(acts);
        self
    }
}

impl Panel for ToolOptionsPanel {
    fn id(&self) -> &str {
        "tool-options"
    }
    fn title(&self) -> &str {
        "Tool options"
    }
    fn icon(&self) -> &str {
        "sliders"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn bar(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) -> bool {
        self.draw_bar(ui, cx)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let before = self.height;
        let mut used = 0.0;
        self_sized_scroll(ui, &pal, "tool-options-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let skin = Skin::new(&pal, cx.look);
                self.body(ui, cx, skin);
            });
            used = ui.min_rect().bottom() - top;
        });
        // Whole pixels, and only a real change: half a pixel of noise would ask for a frame for ever.
        let used = used.ceil();
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
    }
}

/// What a control wants to change in the document's brush.
type BrushEdit = Box<dyn FnOnce(&mut fl_format::types::BrushSettings)>;

/// Whether the grain of the stick in hand grows and shrinks with its width: chalk and charcoal on a pixel layer, or a brush whose tip is a dry
/// stick on a vector one. None when the tool in hand has no grain.
pub fn grain_follow_now(store: &Store, tools: &state::ToolState) -> Option<bool> {
    if store.ui().tool == "charcoal" {
        return Some(tools.dry.tool(tools.dry.medium).grain_follow);
    }
    if store.ui().tool != "brush" {
        return None;
    }
    store.ui().brush.tip.as_ref().filter(|t| t.dry.is_some()).map(|t| t.grain_at.is_some())
}

/// Turns that on or off (the tool bar's switch, and the palette's command). Turned on, the grain is as it is now at the width in hand and
/// grows from there; off keeps it one size.
pub fn toggle_grain_follow(store: &Rc<RefCell<Store>>, tools: &Rc<RefCell<state::ToolState>>) {
    let Some(on) = ({
        let (s, t) = (store.try_borrow(), tools.try_borrow());
        match (s, t) {
            (Ok(s), Ok(t)) => grain_follow_now(&s, &t),
            _ => None,
        }
    }) else {
        return;
    };
    if store.borrow().ui().tool == "charcoal" {
        if let Ok(mut t) = tools.try_borrow_mut() {
            let medium = t.dry.medium;
            t.set_dry(|d| {
                d.set_tool(medium, |o| {
                    o.grain_follow = !on;
                    if !on {
                        o.grain_at = Some(o.size);
                    }
                })
            });
        }
        return;
    }
    let size = store.borrow().ui().brush.size;
    apply_brush(
        store,
        Box::new(move |b| {
            if let Some(t) = b.tip.as_mut() {
                t.grain_at = if on { None } else { Some(size) };
            }
        }),
    );
}

impl ToolOptionsPanel {
    fn body(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
        let (tool, w, h, pixel, color, brush, pixel_size) = {
            let st = cx.store.borrow();
            let u = st.ui();
            let doc = st.doc();
            let layer = find_layer(doc, u.active_layer_id.as_deref()).or_else(|| doc.get("layers").and_then(|l| l.as_array()).and_then(|l| l.last()));
            let pixel = layer.and_then(|l| l.get("kind")).and_then(|k| k.as_str()) == Some("pixel");
            let ps = layer.and_then(|l| l.get("pixelSize")).and_then(|v| v.as_f64()).unwrap_or(1.0);
            (u.tool.clone(), doc.get("width").and_then(|v| v.as_f64()).unwrap_or(0.0), doc.get("height").and_then(|v| v.as_f64()).unwrap_or(0.0), pixel, u.color.clone(), u.brush.clone(), ps)
        };
        let label = cx.shell.registry.get_tool(&tool).map(|t| t.label.clone()).unwrap_or_else(|| tool.clone());
        {
            let p = ui.painter();
            let g = layout(p, &label, font(s.look, 800, 14.0), s.pal.text);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 2.0), Sense::hover());
            ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
        }
        ui.add_space(8.0);
        let mut edit: Option<BrushEdit> = None;
        // The pixel tools show their options on any layer, as today's do; the tool itself says "pick a pixel layer" when it is used.
        if pixel || matches!(tool.as_str(), "spray" | "shade" | "dither" | "jumble") {
            let stroke_on = cx.store.borrow().ui().stroke_on;
            let grid = ((w / pixel_size).ceil(), (h / pixel_size).ceil());
            if self.pixel_options(ui, cx, s, &tool, grid, stroke_on) {
                return;
            }
        }
        match tool.as_str() {
            "brush" if !pixel => self.brush(ui, cx, s, w, h, &brush, &color, &mut edit),
            "pencil" if !pixel => self.pencil(ui, cx, s, w, h, &color),
            "eraser" if !pixel => self.eraser(ui, cx, s, w, h),
            "brush" | "pencil" | "eraser" => {
                let _ = pixel_size;
                controls::tip(ui, s, "This layer is a pixel layer. The brush, the pencil and the eraser for pixels, with their sizes and shapes, come to the native app with the pixel work.");
            }
            "rect" | "ellipse" | "line" | "polygon" | "star" | "pen" if !pixel => self.shapes(ui, cx, s, w, h, &tool),
            "select" | "select-lasso" | "select-polygon" | "select-magnetic" if !pixel => self.select(ui, cx, s, &tool),
            id if media::handles(id) => self.media(ui, cx, s, id, pixel),
            "clone-stamp" => self.clone_stamp(ui, cx, s, pixel),
            "blur-brush" => self.soften_options(ui, s, fl_dab::retouch::RetouchKind::Blur, pixel),
            "sharpen-brush" => self.soften_options(ui, s, fl_dab::retouch::RetouchKind::Sharpen, pixel),
            "slice" => self.slice_options(ui, cx, s, pixel),
            "text" if !pixel => self.text(ui, cx, s),
            "text" => self.pixel_text(ui, s),
            id if crate::app::rig::handles_tool(id) && self.rig.is_some() => crate::app::rig::options::show(ui, cx, s, id, self.rig.as_ref().unwrap()),
            id if crate::app::tiles::options::handles(id) && self.tiles.is_some() => {
                let mut t = self.tiles.take().expect("checked");
                t.show(ui, cx, s, id);
                self.tiles = Some(t);
            }
            "repeat" => controls::tip(ui, s, "Drag a ring\u{2019}s centre, a mirror line or a grid\u{2019}s step on the page, and every copy follows."),
            "points" if !pixel => self.points_options(ui, cx, s),
            "width" if !pixel => self.width_options(ui, s),
            "shape-builder" if !pixel => self.builder_options(ui, s),
            "notes" => self.notes_options(ui, s),
            "transform" => self.transform_options(ui, cx, s),
            "record-move" => self.record_options(ui, s),
            "marks" => self.marks_options(ui, cx, s),
            "zoom" => self.zoom_options(ui, cx, s),
            "hand" => self.hand_options(ui, cx, s),
            "gradient" => self.gradient_options(ui, s),
            "artboard" => {
                if let Some(mut b) = self.boards.take() {
                    b.tool_options(ui, cx);
                    self.boards = Some(b);
                }
            }
            "camera" => self.camera_options(ui, cx, s),
            "motion-path" => controls::tip(ui, s, "Draw the line the in-betweens travel along. Lift the pen and they follow it. Pick \"Follow the selected line\" instead to use a line you already drew."),
            "fill" => self.bucket(ui, cx, s, pixel),
            "eyedropper" => self.eyedropper(ui, s),
            _ => controls::tip(ui, s, "This tool's options are not in the native app yet. The brush, the pencil, the eraser, the shapes, the paint bucket and the eyedropper are the ones here so far."),
        }
        if let Some(e) = edit {
            apply_brush(cx.store, e);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn brush(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, w: f64, h: f64, brush: &fl_format::types::BrushSettings, color: &str, edit: &mut Option<BrushEdit>) {
        let range = t::brush_range(w, h, 1.0);
        let sheet = self.library.as_ref().map_or(fl_dab::paper::PaperKind::Fine, |l| l.sheet_paper());
        if let Some(lib) = self.library.clone() {
            // The preview is the picker: click the stroke to choose a brush. A brush brings its own tip, so there is no second choice.
            let previews = &mut self.previews;
            let mut paint = |ui: &Ui, r: egui::Rect| preview::paint(ui, s, r, brush, color, previews, sheet);
            crate::app::brushes::picker::preview_button(&lib, ui, cx, s, &mut paint);
            crate::app::brushes::picker::kept_note(&lib, ui, s);
        } else {
            preview::show(ui, s, brush, color, &mut self.previews, sheet);
            ui.add_space(4.0);
            greyed_select(ui, s, "Plain brush", "Brush libraries come to the native app with the brush work.");
        }
        ui.add_space(GAP);
        let spec = SliderSpec::new(range.min, range.max).curved(range.typed_max);
        let out = slider(ui, s, "tool-brush-size", "Size", brush.size, &spec, &format!("{}px", fmt(brush.size)), true);
        if let Some(v) = out.value {
            let v = t::typed_size(v, false);
            *edit = Some(Box::new(move |b| b.size = v));
        }
        if let Some(lib) = self.library.clone() {
            crate::app::brushes::picker::actions(&lib, ui, s);
            ui.add_space(6.0);
            let picked = cx.store.try_borrow().map(|st| !st.ui().selection.is_empty()).unwrap_or(false);
            let clicked = controls::button(ui, s, "tip-from-selection", "Brush from selection", true, true).on_hover_text("Turn the shapes you picked into a stamp brush. Pick them first with the Select tool (V).").clicked();
            if clicked {
                cx.shell.request("brush.fromSelection");
            }
            if !picked {
                controls::tip(ui, s, "Pick some shapes first, then make a brush from them.");
            }
        }
        ui.add_space(GAP);
        let id = "tool-more-brush";
        let mut e2: Option<BrushEdit> = None;
        controls::fold(ui, s, id, "More brush options", "Merge shapes together, smoothing, pressure, pointy ends, the stabilizer and mirror drawing.", |ui| {
            let smooth = t::smoothing_percent(brush);
            let o = slider(ui, s, "tool-smoothing", "Smoothing", smooth, &SliderSpec::new(0.0, 100.0), &format!("{}%", fmt(smooth)), true);
            if let Some(v) = o.value {
                e2 = Some(Box::new(move |b| t::set_smoothing(b, v)));
            }
            ui.add_space(GAP);
            let on = t::pressure_thickness_on(brush);
            if controls::toggle(ui, s, "tool-thickness", "Pressure changes thickness", on, true) {
                e2 = Some(Box::new(move |b| t::set_pressure_thickness(b, !on)));
            }
            if on {
                ui.add_space(4.0);
                controls::tip(ui, s, "With a pen, pressing harder draws thicker. With a mouse, faster draws thinner.");
                ui.add_space(GAP);
                let amount = (brush.thinning * 100.0 + 0.5).floor();
                let o = slider(ui, s, "tool-amount", "How much", amount, &SliderSpec::new(5.0, 100.0), &format!("{}%", fmt(amount)), true);
                if let Some(v) = o.value {
                    e2 = Some(Box::new(move |b| t::set_pressure_amount(b, v)));
                }
            }
            ui.add_space(GAP);
            let o = slider(ui, s, "tool-taper-start", "Pointy start", brush.taper_start, &SliderSpec::new(0.0, 120.0), &t::taper_words(brush.taper_start), true);
            if let Some(v) = o.value {
                e2 = Some(Box::new(move |b| b.taper_start = v));
            }
            ui.add_space(GAP);
            let o = slider(ui, s, "tool-taper-end", "Pointy end", brush.taper_end, &SliderSpec::new(0.0, 120.0), &t::taper_words(brush.taper_end), true);
            if let Some(v) = o.value {
                e2 = Some(Box::new(move |b| b.taper_end = v));
            }
            ui.add_space(GAP);
            self.hold_options(ui, s);
            ui.add_space(GAP);
            self.pen_options(ui, cx, s, "brush", false, true, false);
            ui.add_space(GAP);
            self.mirror_options(ui, s, w, h);
            controls::tip(ui, s, "Tips come to the native app with the brush work.");
        });
        if e2.is_some() {
            *edit = e2;
        }
    }

    /// Hold to tidy: a switch, and how long to hold when it is on. Shared by the brush and the pencil (`HoldToTidyOptions`).
    fn hold_options(&mut self, ui: &mut Ui, s: Skin) {
        let on = self.choices.remembered_choice(crate::app::draw::quick::TIDY_CHOICE).as_deref() == Some("on");
        if controls::toggle(ui, s, "tool-hold-tidy", "Hold to tidy", on, true) {
            self.choices.set_choice(crate::app::draw::quick::TIDY_CHOICE, Some(if on { "off" } else { "on" }));
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Keep the pen still at the end of a line and it becomes a clean line, circle, box or triangle. Undo gives your line back.");
        if on {
            use crate::app::draw::quick::{hold_ms, HOLD_MS_MAX, HOLD_MS_MIN};
            ui.add_space(GAP);
            let ms = hold_ms(self.state.borrow().settings.quick_hold_ms);
            let o = slider(ui, s, "tool-hold-time", "Hold time", ms, &SliderSpec::new(HOLD_MS_MIN, HOLD_MS_MAX).step(50.0), &format!("{} s", format!("{:.2}", ms / 1000.0).trim_end_matches('0').trim_end_matches('.')), true);
            if let Some(v) = o.value {
                self.state.borrow_mut().set_settings(|t| t.quick_hold_ms = hold_ms(v));
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "How long the pen stays still before it tidies. Longer is safer for slow, careful drawing.");
        }
    }

    fn pencil(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, w: f64, h: f64, color: &str) {
        let (size, clean) = {
            let st = self.state.borrow();
            (st.settings.pencil_size, st.settings.pencil_clean)
        };
        let range = t::brush_range(w, h, 1.0);
        let pick = controls::choice(ui, s, "tool-pencil-line", "Line", &["Hand-drawn", "Clean line"], usize::from(clean), true);
        if let Some(i) = pick {
            self.state.borrow_mut().set_settings(|t| t.pencil_clean = i == 1);
        }
        ui.add_space(GAP);
        if !clean {
            let sheet = self.library.as_ref().map_or(fl_dab::paper::PaperKind::Fine, |l| l.sheet_paper());
            preview::show(ui, s, &crate::app::draw::pencil_brush(size), color, &mut self.previews, sheet);
            ui.add_space(GAP);
        }
        let spec = SliderSpec::new(range.min, range.max).curved(range.typed_max).step(0.5);
        let o = slider(ui, s, "tool-pencil-size", "Thickness", size, &spec, &format!("{}px", fmt(size)), true);
        if let Some(v) = o.value {
            let v = t::typed_size(v, false);
            self.state.borrow_mut().set_settings(|t| t.pencil_size = v);
        }
        ui.add_space(GAP);
        controls::tip(ui, s, "The pencil keeps an even, thin line. For lines that swell with pressure, use the brush.");
        ui.add_space(GAP);
        self.hold_options(ui, s);
        ui.add_space(GAP);
        self.pen_options(ui, cx, s, "pencil", true, true, false);
        ui.add_space(GAP);
        self.mirror_options(ui, s, w, h);
    }

    fn eraser(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, w: f64, h: f64) {
        let size = self.state.borrow().settings.eraser_size;
        let way = self.choices.current_choice("eraser.vectorWay").unwrap_or_else(|| "bit".into());
        let bit = way != "whole";
        let pick = controls::choice(ui, s, "tool-eraser-way", "Rub out", &["Just the bit", "Whole lines"], usize::from(!bit), true);
        if let Some(i) = pick {
            self.choices.set_choice("eraser.vectorWay", Some(if i == 0 { "bit" } else { "whole" }));
        }
        ui.add_space(GAP);
        let o = slider(ui, s, "tool-eraser-size", if bit { "Size" } else { "Reach" }, size, &SliderSpec::new(2.0, 120.0), &format!("{}px", fmt(size)), true);
        if let Some(v) = o.value {
            self.state.borrow_mut().set_settings(|t| t.eraser_size = v);
        }
        ui.add_space(GAP);
        controls::tip(
            ui,
            s,
            if bit {
                "Rubs out just the part under the circle. Drag across a line to cut it in two, or along its end to nibble it away. Symbols and text are left alone."
            } else {
                "This erases whole lines. Anything the circle touches disappears, so one swipe removes a stroke or a shape. Undo brings it back."
            },
        );
        ui.add_space(GAP);
        self.pen_options(ui, cx, s, "eraser", true, false, false);
        ui.add_space(GAP);
        self.mirror_options(ui, s, w, h);
    }

    /// The pen section of a drawing tool's options: the stabilizer for everyone, the pressure and tilt switches once a pen has been used.
    #[allow(clippy::too_many_arguments)]
    fn pen_options(&mut self, ui: &mut Ui, _cx: &mut PanelCx<'_>, s: Skin, tool: &str, size: bool, opacity: bool, flow: bool) {
        let (tp, seen) = {
            let st = self.state.borrow();
            (st.pen.tool(tool).copied(), st.pen.seen)
        };
        let Some(tp) = tp else { return };
        let o = slider(ui, s, ("tool-stabilizer", tool), "Stabilizer", tp.stabilizer, &SliderSpec::new(0.0, 100.0), &if tp.stabilizer > 0.0 { format!("{}%", fmt(tp.stabilizer)) } else { "Off".to_string() }, true);
        if let Some(v) = o.value {
            self.state.borrow_mut().set_pen(tool, PenPatch { stabilizer: Some(v), ..Default::default() });
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Steadies a shaky hand. More makes smoother lines that lag a little behind your pen.");
        if tp.stabilizer > 0.0 {
            ui.add_space(GAP);
            let pick = controls::choice(ui, s, ("tool-stab-style", tool), "Stabilizer style", &["Pull string", "Average"], usize::from(tp.stab_mode == StabMode::Average), true);
            if let Some(i) = pick {
                self.state.borrow_mut().set_pen(tool, PenPatch { stab_mode: Some(if i == 0 { StabMode::String } else { StabMode::Average }), ..Default::default() });
            }
        }
        if !seen {
            return;
        }
        let sw = |ui: &mut Ui, id: &str, label: &str, on: bool, hint: &str, patch: &dyn Fn(bool) -> PenPatch| {
            ui.add_space(GAP);
            if controls::toggle(ui, s, (id, tool), label, on, true) {
                self.state.borrow_mut().set_pen(tool, patch(!on));
            }
            if on {
                ui.add_space(4.0);
                controls::tip(ui, s, hint);
            }
        };
        if size {
            sw(ui, "pen-size", "Pressure changes size", tp.size, "Press harder for a bigger mark. Set how pressure feels in Preferences, Pen and tablet.", &|v| PenPatch { size: Some(v), ..Default::default() });
        }
        if opacity {
            sw(ui, "pen-strength", "Pressure changes strength", tp.opacity, "A light touch makes a fainter line. It applies to the whole line.", &|v| PenPatch { opacity: Some(v), ..Default::default() });
        }
        if flow {
            sw(ui, "pen-flow", "Pressure changes how much", tp.flow, "Press harder to spray more.", &|v| PenPatch { flow: Some(v), ..Default::default() });
        }
        sw(ui, "pen-tilt", "Leaning changes size", tp.tilt, "Lean the pen over for a bigger mark, like shading with the side of a pencil.", &|v| PenPatch { tilt: Some(v), ..Default::default() });
    }
}

/// A box that looks like a drop-down but is greyed, with a reason on hover.
fn greyed_select(ui: &mut Ui, s: Skin, words: &str, why: &str) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, crate::app::shell::widgets::select_height(s.look)), Sense::hover());
    let resp = ui.interact(r, egui::Id::unique("greyed-select"), Sense::hover());
    let p = ui.painter();
    let rad = egui::CornerRadius::same(s.look.metrics().radius_small.round() as u8);
    p.rect_filled(r, rad, crate::app::shell::widgets::with_alpha(s.pal.panel_2, 0.5));
    p.rect_stroke(r, rad, egui::Stroke::new(1.0, crate::app::shell::widgets::with_alpha(s.pal.line, 0.5)), egui::StrokeKind::Inside);
    let g = layout(p, words, font(s.look, 400, s.look.metrics().fs), crate::app::shell::widgets::with_alpha(s.pal.text, 0.5));
    p.galley(pos2(r.left() + 14.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    resp.tip(why);
}

fn fmt(v: f64) -> String {
    if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") }
}

/// A change to the brush the store holds (no undo step: the brush is a setting, not part of the drawing).
fn apply_brush(store: &Rc<RefCell<Store>>, e: BrushEdit) {
    store.borrow_mut().set_ui_with(|u| e(&mut u.brush));
}

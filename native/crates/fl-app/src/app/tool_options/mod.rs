//! The Tool options panel (`src/canvas/panels/ToolOptionsPanel.tsx`, `src/tools/options/BrushOptions.tsx`, `PencilOptions.tsx`,
//! `EraserOptions.tsx`, `src/tablet/PenOptions.tsx`): the options of the brush, the pencil and the eraser that exist natively, reading and
//! writing the fields today's do. The brush's own settings are the store's (`ui.brush`, as in the file's remembered brush); the pencil's
//! and eraser's sizes are `ToolSettings`; each tool's pressure switches and stabilizer are the pen settings; "Rub out" is the choice
//! `eraser.vectorWay`. The sums are `fl_doc::tool_options`, held to today's.
//!
//! Left for the brush feel work (phase 6): the brush library, the tip and its parts, the dab settings and the textures, the pixel layer
//! options, mirror drawing, Hold to tidy and the clean pencil line. They are shown greyed with a note, so nothing seems to be missing.

mod bar;
mod bar_fit;
mod bar_hide;
mod bar_more;
mod bar_plan;
mod pixel;
mod pen_response;
mod pen_ui;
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
pub mod size_link;
pub mod state;
mod text_ui;
pub use bar::BAR_H;

pub use state::{PenPatch, ToolState};

use crate::app::controls::{self, slider, SliderSpec, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, self_sized_scroll};
use egui::{vec2, Color32, Sense, Ui};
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
    /// How many page pixels wide an art pixel of the layer in hand is: pixel tool sizes count page pixels, so their caps (so many art
    /// pixels) are this many times bigger.
    ps: f64,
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
    /// True while the bar's More dropdown draws the tool's list (no tool name on top; the options the bar shows are left out).
    in_more: bool,
    /// How wide each of the bar's options really draws, so the bar fits as many as there is room for (`bar_fit.rs`).
    measured: bar_fit::Measured,
    /// The brush library: the picker and the tip under the brush preview.
    library: Option<Rc<crate::app::brushes::Library>>,
    /// The Marks tool's pen (`marks_ui.rs`).
    marks: Option<crate::app::marks::Shared>,
    /// The Artboard tool's fields and buttons (the Artboards panel's own, so they edit the same way).
    boards: Option<crate::app::boards::panel::ArtboardsPanel>,
    /// The brush and pencil previews, kept until the brush or the colour changes.
    previews: crate::app::brushes::samples::Cache,
    /// What is picked and where a typed number goes, for the X, Y, width and height boxes of the Select and Transform tools.
    numbers: Option<(Rc<crate::app::edit::state::EditState>, crate::app::edit::commands::Queue)>,
}

impl ToolOptionsPanel {
    pub fn new(state: Rc<RefCell<ToolState>>, choices: Choices) -> ToolOptionsPanel {
        ToolOptionsPanel { state, ps: 1.0, choices, height: 420.0, rig: None, tiles: None, pixel_ui: Default::default(), view: None, in_text_panel: false, in_more: false, measured: Default::default(), library: None, marks: None, boards: None, previews: Default::default(), numbers: None }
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

    /// Gives the bar the box round what is picked.
    pub fn with_numbers(mut self, state: Rc<crate::app::edit::state::EditState>, cmds: crate::app::edit::commands::Queue) -> ToolOptionsPanel {
        self.numbers = Some((state, cmds));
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
    /// In a wide, short dock (along the bottom) a tool's options run down one column and carry on in the next when they reach the bottom,
    /// rather than running off it. The brush lays itself out across the room its own way.
    fn body(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
        let (tool, pixel) = {
            let st = cx.store.borrow();
            let u = st.ui();
            let doc = st.doc();
            let layer = find_layer(doc, u.active_layer_id.as_deref()).or_else(|| doc.get("layers").and_then(|l| l.as_array()).and_then(|l| l.last()));
            (u.tool.clone(), layer.and_then(|l| l.get("kind")).and_then(|k| k.as_str()) == Some("pixel"))
        };
        if self.in_more || (tool == "brush" && !pixel) {
            return self.body_in(ui, cx, s);
        }
        crate::app::dock::flow::wrapped(ui, ("tool-options", tool.as_str()), |ui| self.body_in(ui, cx, s));
    }

    fn body_in(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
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
        // The bar's More dropdown is under the tool's name already.
        let in_more = self.in_more;
        if !in_more {
            let p = ui.painter();
            let g = layout(p, &label, font(s.look, 800, 14.0), s.pal.text);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 2.0), Sense::hover());
            ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
            ui.add_space(8.0);
        }
        let mut edit: Option<BrushEdit> = None;
        // The pixel tools show their options on any layer, as today's do; the tool itself says "pick a pixel layer" when it is used.
        if pixel || matches!(tool.as_str(), "spray" | "shade" | "dither" | "jumble") {
            let stroke_on = fl_doc::colour::colour_b(cx.store.borrow().ui()).is_some();
            let grid = ((w / pixel_size).ceil(), (h / pixel_size).ceil());
            self.ps = pixel_size.max(1.0);
            if self.pixel_options(ui, cx, s, &tool, grid, stroke_on) {
                return;
            }
        }
        match tool.as_str() {
            "brush" if !pixel => self.brush(ui, cx, s, w, h, &brush, &color, &mut edit),
            "pencil" if !pixel => self.pencil(ui, cx, s, w, h, &color),
            "eraser" if !pixel => self.eraser(ui, cx, s, w, h),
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
            "fill" => self.bucket(ui, cx, s),
            "eyedropper" => self.eyedropper(ui, s),
            _ => controls::tip(ui, s, "This tool has no options."),
        }
        if let Some(e) = edit {
            apply_brush(cx.store, e);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn brush(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, w: f64, h: f64, brush: &fl_format::types::BrushSettings, color: &str, edit: &mut Option<BrushEdit>) {
        let range = t::brush_range(w, h, 1.0);
        let sheet = self.library.as_ref().map_or(fl_dab::paper::PaperKind::Fine, |l| l.sheet_paper());
        // The brush and its picture at the left and what to do with it at the right when the room is wide (a bottom dock); one under the
        // other when it is not.
        let mut two = crate::app::dock::flow::Two::new(ui, 420.0, 280.0, 300.0, 460.0);
        {
        let ui = two.left(ui);
        if controls::is_hidden(&"brush-picker") {
            // The bar already holds the picker.
        } else if let Some(lib) = self.library.clone() {
            // The preview is the picker: click the stroke to choose a brush. A brush brings its own tip, so there is no second choice.
            let previews = &mut self.previews;
            let mut paint = |ui: &Ui, r: egui::Rect| preview::paint(ui, s, r, brush, color, previews, sheet);
            crate::app::brushes::picker::preview_button(&lib, ui, cx, s, &mut paint);
            crate::app::brushes::picker::kept_note(&lib, ui, s);
        } else {
            preview::show(ui, s, brush, color, &mut self.previews, sheet);
        }
        }
        let split = two.is_split();
        {
        let ui = two.right(ui);
        if !split {
            ui.add_space(GAP);
        }
        let spec = SliderSpec::new(range.min, range.max).curved(range.typed_max);
        let out = slider(ui, s, "tool-brush-size", "Size", brush.size, &spec, &format!("{}px", fmt(brush.size)), true);
        if let Some(v) = out.value {
            let v = t::typed_size(v, false);
            *edit = Some(Box::new(move |b| b.size = v));
        }
        // A chalk, charcoal or pencil brush: the stick is its own choice, whichever tip it started from.
        if let (Some(lib), true) = (self.library.clone(), fl_geom::tip::is_dry(brush)) {
            ui.add_space(GAP);
            let now = brush.tip.as_ref().and_then(|t| t.dry.as_ref()).map(|d| d.as_str().to_string());
            let labels: Vec<&str> = fl_media::dry::MEDIA.iter().map(|m| m.label).collect();
            let at = fl_media::dry::MEDIA.iter().position(|m| Some(m.name) == now.as_deref()).unwrap_or(0);
            if let Some(i) = controls::choice_rows(ui, s, "tip-stick", "Stick", &labels, at, true, 2) {
                lib.set_stick(fl_media::dry::MEDIA[i].name);
            }
            ui.add_space(4.0);
            controls::tip(ui, s, fl_media::dry::MEDIA[at].hint);
            let p = lib.parts();
            if p.stick && lib.state(crate::app::brushes::Side::Vector).0.is_some() {
                ui.add_space(4.0);
                if controls::button(ui, s, "tip-stick-reset", "Put the stick back as the brush comes", false, true).clicked() {
                    lib.reset("stick");
                }
            }
            ui.add_space(GAP);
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
        }
        two.finish(ui);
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
        });
        if e2.is_some() {
            *edit = e2;
        }
        if fl_geom::tip::is_dry(brush) {
            ui.add_space(GAP);
            if let Some(e) = self.vector_paper(ui, cx, s, brush, sheet) {
                *edit = Some(e);
            }
        }
    }

    /// The Paper box for a chalk or charcoal brush on a drawing layer: the sheet's paper, and the brush keeping a paper of its own (`tip.paper`).
    /// A pick on a brush that keeps its own is asked once, then remembered (`paper.pinned`).
    fn vector_paper(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, brush: &fl_format::types::BrushSettings, sheet: fl_dab::paper::PaperKind) -> Option<BrushEdit> {
        use fl_dab::paper::PaperKind as P;
        let to_dab = |p: &fl_format::types::PaperKind| P::parse(Some(&serde_json::json!(p.as_str())));
        let own = brush.tip.as_ref().and_then(|t| t.paper.as_ref()).and_then(to_dab);
        let changed = self.library.as_ref().and_then(|l| (l.state(crate::app::brushes::Side::Vector).0.is_some() && own.is_some()).then(|| l.parts().paper));
        let act = self.paper_group(ui, s, sheet, own, true, changed)?;
        let set_own = |paper: Option<P>| -> BrushEdit {
            Box::new(move |b: &mut fl_format::types::BrushSettings| {
                if let Some(t) = b.tip.as_mut() {
                    t.paper = paper.and_then(|p| <fl_format::types::PaperKind as std::str::FromStr>::from_str(p.name()).ok());
                }
            })
        };
        match act {
            media::PaperAct::Keep => Some(set_own(Some(sheet))),
            media::PaperAct::Release => Some(set_own(None)),
            media::PaperAct::Reset => {
                if let Some(l) = &self.library {
                    l.reset("paper");
                }
                None
            }
            media::PaperAct::Pick(p) => {
                use fl_media::sheet::{pick_needs_answer, pick_paper, PaperState, Where};
                let now = PaperState { sheet, own };
                let apply = {
                    let (state, store) = (self.state.clone(), cx.store.clone());
                    move |at: Where| {
                        let next = pick_paper(now, p, at);
                        if next.sheet != now.sheet {
                            state.borrow_mut().set_dry(|d| d.paper = next.sheet);
                        }
                        if next.own != now.own {
                            if let Ok(mut st) = store.try_borrow_mut() {
                                st.set_ui_with(|u| set_own(next.own)(&mut u.brush));
                            }
                        }
                    }
                };
                if pick_needs_answer(now, p) {
                    let opts = fl_doc::choices::AskOpts { matters: Some(true), gently: None };
                    let _ = self.choices.with_choice("paper.pinned", move |v| apply(if v == "sheet" { Where::Sheet } else { Where::Brush }), &opts);
                } else {
                    apply(Where::Sheet);
                }
                None
            }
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
        let (size, clean, tip) = {
            let st = self.state.borrow();
            (st.settings.pencil_size, st.settings.pencil_clean, st.settings.pencil_tip)
        };
        let range = t::brush_range(w, h, 1.0);
        let pick = controls::choice(ui, s, "tool-pencil-line", "Line", &["Hand-drawn", "Clean line"], usize::from(clean), true);
        if let Some(i) = pick {
            self.state.borrow_mut().set_settings(|t| t.pencil_clean = i == 1);
        }
        ui.add_space(GAP);
        if !clean {
            let sheet = self.library.as_ref().map_or(fl_dab::paper::PaperKind::Fine, |l| l.sheet_paper());
            preview::show(ui, s, &crate::app::draw::pencil_brush_tipped(size, tip), color, &mut self.previews, sheet);
            ui.add_space(GAP);
        }
        let spec = SliderSpec::new(range.min, range.max).curved(range.typed_max).step(0.5);
        let o = slider(ui, s, "tool-pencil-size", "Size", size, &spec, &format!("{}px", fmt(size)), true);
        if let Some(v) = o.value {
            let v = t::typed_size(v, false);
            self.state.borrow_mut().set_settings(|t| t.pencil_size = v);
        }
        ui.add_space(GAP);
        let labels: Vec<&str> = t::PencilTip::ALL.iter().map(|k| k.label()).collect();
        let at = t::PencilTip::ALL.iter().position(|k| *k == tip).unwrap_or(0);
        if let Some(i) = controls::choice(ui, s, "tool-pencil-tip", "Tip", &labels, at, true) {
            self.state.borrow_mut().set_settings(|x| x.pencil_tip = t::PencilTip::ALL[i]);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "The shape of the pencil's point. Round is the usual line, Square leaves square ends and corners, and Chisel is a flat edge held at an angle: thick one way, thin the other. Chisel always draws by hand, so it ignores Clean line.");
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

fn fmt(v: f64) -> String {
    if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") }
}

/// A change to the brush the store holds (no undo step: the brush is a setting, not part of the drawing).
fn apply_brush(store: &Rc<RefCell<Store>>, e: BrushEdit) {
    store.borrow_mut().set_ui_with(|u| e(&mut u.brush));
}

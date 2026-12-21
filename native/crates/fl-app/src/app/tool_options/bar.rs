//! The tool bar along the top of the canvas: the tool's options in one row, right where you draw, in the order you reach for them.
//! They are the Tool options panel's own settings (the same fields, the same setters, the same controls drawn on one line), not a second
//! copy of them. A change in one shows in the other. The bar holds as many options as really fit, going by how wide each one draws
//! (`bar_fit.rs`); the ones that do not fit wait in a More dropdown at the bar's end, followed by the tool's other options the bar never
//! lists, with nothing repeated from the bar (`bar_hide.rs`). The bar never clips and never wraps to a second row.
//! `bar_plan.rs` says which options each tool has up top; this file draws the bar and the vector drawing tools' items, and `bar_more.rs`
//! the rest.

use super::{apply_brush, fmt, preview, BrushEdit, PenPatch, ToolOptionsPanel};
use crate::app::controls::inline::{self, ROW_H};
use crate::app::controls::{self, Skin, SliderSpec};
use crate::app::dock::panel::PanelCx;
use crate::app::draw::bucket::Gap;
use crate::app::draw::commands::{merge_layer, set_draw_mode};
use crate::app::draw::select::SCOPE_CHOICE;
use crate::app::controls::font_picker::{self, font_entries, font_picker, Entry};
use crate::app::draw::text::defaults;
use crate::app::draw::text_ops as ops;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::layout;
use egui::{pos2, vec2, Color32, Rect, Sense, Stroke, Ui};
use fl_doc::jv::{f_or, s as jstr};
use fl_doc::tool_options as t;

/// How tall the bar is: a control and a little air above and below.
pub const BAR_H: f32 = ROW_H + 14.0;
pub(super) const GAP: f32 = 20.0;
pub(super) const TRACK: f32 = 120.0;
pub(super) const NUMBER: f32 = 46.0;

/// What the More dropdown needs from the bar's frame.
struct MoreCx<'a> {
    tool: &'a str,
    w: f64,
    h: f64,
    grid: (f64, f64),
    brush: &'a fl_format::types::BrushSettings,
    color: &'a str,
    /// The tool's whole list for the bar, and which of it is left over for the dropdown.
    items: &'a [Item],
    waiting: std::ops::Range<usize>,
    /// The tool has options the bar never lists.
    extra: bool,
}

/// What can sit in the bar. The list for a tool is in order of how much it matters, so a narrow window moves the last ones into More first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    BrushPicker,
    BrushSize,
    Stabilizer(&'static str),
    PencilLine,
    PencilSize,
    /// The shape of the pencil's tip on a vector layer (round, square or chisel).
    PencilTip,
    EraserWay,
    EraserSize,
    ShapeStroke,
    Corners,
    Sides,
    Points,
    Dip,
    Merge,
    Picks,
    Cling,
    SelHandles,
    SelAutoLayer,
    /// X, Y, width and height of what is picked, to type in.
    SelNumbers,
    FillGap,
    FillTop,
    FillAll,
    PickLayer,
    TextFont,
    TextSize,
    TextWeight,
    TextAlign,
    /// What the tool paints with (colour A), first on the bar of every tool that paints.
    ColourA,
    /// A new shape's inside (colour A, or none) and its outline (colour B, or none).
    ShapeInside,
    ShapeOutline,
    /// The Text tool on a pixel layer: its font, how many times bigger, bold, the gaps between letters and lines, and how lines line up.
    PxTextFont,
    PxTextSize,
    PxTextBold,
    PxTextSpacing,
    PxTextLineGap,
    PxTextAlign,
    /// Chalk and charcoal: whether the paper's grain grows and shrinks with the width of the stick.
    GrainGrows,
    /// The paint bucket on a pixel layer: how alike a colour has to be (tolerance), only touching pixels (contiguous), a smooth edge (anti-alias).
    FillAlike,
    FillTouching,
    FillSmooth,
    /// Drawing tools on a drawing layer: how much the line is smoothed, and holding the pen still to tidy it.
    Smoothing,
    HoldTidy,
    /// Mirror drawing: off, left and right, top and bottom, both. Where the lines stand is in More.
    Mirror,
    /// The pixel tools' own settings (`bar_more.rs`).
    PxSize,
    PxPerfect,
    /// The shape of the pixel pencil's tip (round or square).
    PxTip,
    PxEraserSize,
    PxSpraySize,
    PxDitherSize,
    PxShadeWay,
    PxBrushSize,
    PxSpacing,
    PxEdges,
    PxHardness,
    PxFlow,
    PxOpacity,
    PxFilled,
    PxThick,
    PxOutline,
    PxSelectOp,
    PxMatch,
    PxTouching,
    /// The soft paint tools, chalk and charcoal, the clone stamp, blur and sharpen.
    SoftSize,
    SoftHardness,
    SoftFlow,
    SoftBuilds,
    DryMedium,
    DrySize,
    DryPress,
    DryEdge,
    CloneSample,
    CloneAlign,
    CloneSize,
    CloneHardness,
    CloneFlow,
    CloneSource,
    RetouchSize,
    RetouchHardness,
    RetouchAmount,
    SliceShow,
    /// Record a move, notes, marks, the shape builder and the point tools.
    RecordDetail,
    RecordKeep,
    RecordFace,
    NotesPin,
    MarksShape,
    MarksThickness,
    MarksPin,
    MarksShow,
    BuilderMode,
    BuilderLook,
    PointsSmooth,
    PointsDelete,
    WidthDelete,
    WidthEven,
    /// The rig tools.
    BoneTool,
    RigGrab,
    RigRemoveHow,
    RigStretch,
    RigBrushMode,
    RigBrushSize,
    RigBrushStrength,
    /// The tile tools.
    TileAuto,
    /// A button that runs a command.
    Cmd(Button),
}

pub use super::bar_more::Button;

/// What the bar holds for a tool on this kind of layer, in order of use. A narrow window moves the tail into More.
pub fn plan(tool: &str, pixel: bool) -> &'static [Item] {
    super::bar_plan::plan(tool, pixel)
}

/// Whether the tool has options the bar does not list (so More shows even in a wide window). False when the bar is all there is.
pub fn has_extra(tool: &str, pixel: bool, has_options: bool) -> bool {
    has_options && !matches!(tool, "eyedropper" | "notes" | "zoom" | "hand" | "camera" | "fill") && !(pixel && matches!(tool, "polygon" | "star" | "pen"))
}

/// The tools that only paint pixels. On a vector layer their stroke goes on its pixel half (`fl_doc::tl::anywhere`), made if it is missing.
const PAINTS_PIXELS: [&str; 8] = ["soft-brush", "airbrush", "highlighter", "charcoal", "shade", "dither", "spray", "pixel-brush"];

/// The line the bar shows after the options when there is room: how the tool is used. Empty when there is nothing to say.
pub fn hint(tool: &str, pixel: bool) -> &'static str {
    let needs_pixels = "This tool works on a pixel layer. Pick one in the timeline.";
    match tool {
        t if !pixel && PAINTS_PIXELS.contains(&t) => "Draw, and your stroke goes on a pixel layer beside this one.",
        "soft-eraser" | "smudge" | "clone-stamp" | "blur-brush" | "sharpen-brush" | "slice" if !pixel => needs_pixels,
        "polygon" | "star" | "pen" if pixel => "Drawn in pixels with Colour A. Hold Shift to keep it even.",
        "select" | "select-lasso" | "select-polygon" => "Click a shape, or drag round several. Hold Shift to add more.",
        "select-magnetic" => "Trace roughly round a shape and the line clings to its edge.",
        "zoom" => "Click to zoom in, Alt and click to zoom out, drag a box to zoom to it.",
        "hand" => "Drag to move the page. Holding Space does the same with any tool.",
        "gradient" => "Drag across a shape to set where its gradient starts and ends.",
        "camera" => "Drag the frame to pan, its corners to zoom and its knob to turn.",
        "notes" => "Click the picture to leave a note, then type.",
        "motion-path" => "Draw the line the in-betweens travel along.",
        "transform" => "Drag the handles to resize or turn what is picked.",
        "text" if pixel => "Click the picture and type. Esc when you're done.",
        "points" => "Click a shape to see its points. Drag a point or a handle to bend it.",
        "shape-builder" => "Drag across the bits you want as one shape.",
        "artboard" => "Drag on the page to draw an artboard.",
        _ => "",
    }
}

/// A guess at how much room an item wants. Only used for one that could not be measured: the bar goes by the width each item really draws.
pub(super) fn need(item: Item) -> f32 {
    use Item::*;
    match item {
        BrushPicker => 270.0,
        FillGap => 330.0,
        TextAlign | PencilLine | EraserWay | Picks => 230.0,
        PencilTip => 140.0,
        PxTip => 110.0,
        FillTop | FillAll | PickLayer | Merge => 190.0,
        TextFont => 190.0,
        ColourA => 100.0,
        ShapeInside | ShapeOutline => 120.0,
        PxTextFont | PxTextAlign => 230.0,
        PxTextBold => 110.0,
        TextWeight => 170.0,
        GrainGrows => 150.0,
        FillAlike => 250.0,
        FillTouching | FillSmooth => 150.0,
        SelHandles | SelAutoLayer => 190.0,
        SelNumbers => 360.0,
        HoldTidy | PxPerfect | PxThick | PxFilled | SoftBuilds | MarksShow | RecordFace | TileAuto => 160.0,
        PxSelectOp | PxShadeWay => 215.0,
        Mirror | PxEdges | CloneSample | CloneAlign | RecordKeep | NotesPin | BuilderMode | BuilderLook | MarksPin | RigRemoveHow | RigGrab | RigBrushMode | BoneTool => 270.0,
        DryMedium => 230.0,
        MarksShape => 330.0,
        SliceShow => 230.0,
        CloneSource | PointsSmooth | PointsDelete | WidthDelete | WidthEven => 130.0,
        PxTouching => 190.0,
        Item::Cmd(c) => 26.0 + 7.4 * c.label.len() as f32,
        _ => 225.0,
    }
}

impl ToolOptionsPanel {
    /// Draws the bar's contents into `ui` (the strip the dock gives it). True when it drew; the text panel's copy has no bar.
    ///
    /// The tool's name, then its options in order of use, then the line about how it is used if there is room. What does not fit moves
    /// into the More button at the bar's end, which opens the options that did not fit, then the tool's other options (`bar_fit.rs` decides what fits).
    pub fn draw_bar(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) -> bool {
        if self.in_text_panel {
            return false;
        }
        let (tool, w, h, pixel, color, brush, grid) = {
            let st = cx.store.borrow();
            let u = st.ui();
            let doc = st.doc();
            let layer = fl_doc::doc::find_layer(doc, u.active_layer_id.as_deref()).or_else(|| doc.get("layers").and_then(|l| l.as_array()).and_then(|l| l.last()));
            let pixel = layer.and_then(|l| l.get("kind")).and_then(|k| k.as_str()) == Some("pixel");
            let ps = layer.and_then(|l| l.get("pixelSize")).and_then(|v| v.as_f64()).unwrap_or(1.0);
            let (w, h) = (doc.get("width").and_then(|v| v.as_f64()).unwrap_or(0.0), doc.get("height").and_then(|v| v.as_f64()).unwrap_or(0.0));
            (u.tool.clone(), w, h, pixel, u.color.clone(), u.brush.clone(), ((w / ps).ceil(), (h / ps).ceil()))
        };
        self.ps = (w / grid.0.max(1.0)).max(1.0);
        let pal = cx.pal.clone();
        let sk = Skin::new(&pal, cx.look);
        let tool_info = cx.shell.registry.get_tool(&tool);
        let label = tool_info.as_ref().map(|t| t.label.clone()).unwrap_or_else(|| tool.clone());
        let has_options = tool_info.as_ref().is_some_and(|t| t.has_options);
        // The name, then a line down, then the controls.
        let g = layout(ui.painter(), &label, font(sk.look, 800, 14.0), sk.pal.text);
        let name_w = g.size().x.max(60.0);
        let (r, _) = ui.allocate_exact_size(vec2(name_w, ROW_H), Sense::hover());
        ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        ui.add_space(GAP * 0.6);
        let (line, _) = ui.allocate_exact_size(vec2(1.0, 20.0), Sense::hover());
        ui.painter().line_segment([line.center_top(), line.center_bottom()], Stroke::new(1.0, sk.pal.line_soft));
        ui.add_space(GAP * 0.6);
        // What fits. More sits at the right end of the strip, so the options get what is left of the row without it. Each item's width is
        // what it really draws: learnt from the frame it was drawn in, or from a hidden trial for one that has not been in the bar yet.
        let strip = ui.max_rect();
        let items = plan(&tool, pixel);
        let more_w = inline::more_width(ui, sk);
        let extra = has_extra(&tool, pixel, has_options);
        self.measured.begin(&tool, pixel, items.len(), ui.ctx().pixels_per_point() * sk.look.metrics().fs);
        for i in self.measured.to_try() {
            let width = self.try_item(ui, cx, sk, items[i], i, &tool, w, h, grid, &brush, &color);
            self.measured.set(i, width);
        }
        let guess: Vec<f32> = items.iter().map(|i| need(*i)).collect();
        let widths = self.measured.widths(&guess);
        let fit = super::bar_fit::fit(&widths, GAP, ui.available_width(), more_w + 6.0, extra);
        let mut drawn = 0;
        let mut edit: Option<BrushEdit> = None;
        for (i, &item) in items[..fit.shown].iter().enumerate() {
            let x = ui.cursor().left();
            if self.bar_item(ui, cx, sk, item, &tool, w, h, grid, &brush, &color, &mut edit) {
                self.measured.set(i, ui.cursor().left() - x);
                drawn += 1;
                ui.add_space(GAP);
            } else {
                self.measured.set(i, 0.0);
            }
        }
        self.measured.shown(fit.shown);
        // The hint, when nothing is waiting and there is room for a few words.
        let reserved = if fit.more { more_w + 14.0 } else { 0.0 };
        let room = ui.available_width() - reserved;
        let words = hint(&tool, pixel);
        if !words.is_empty() && !(fit.more && fit.shown < items.len()) && (drawn == 0 || room >= 180.0) && room >= 60.0 {
            let mut job = egui::text::LayoutJob::single_section(words.to_string(), egui::TextFormat::simple(font(sk.look, 400, sk.look.metrics().fs), sk.pal.muted));
            job.wrap = egui::text::TextWrapping { max_width: room, max_rows: 1, break_anywhere: false, overflow_character: Some('\u{2026}') };
            let g = ui.painter().layout_job(job);
            let (r, _) = ui.allocate_exact_size(vec2(g.size().x.min(room), ROW_H), Sense::hover());
            ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        }
        if fit.more {
            let rect = Rect::from_min_max(pos2(strip.right() - more_w, strip.top()), strip.right_bottom());
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::right_to_left(egui::Align::Center)));
            let open = egui::Popup::is_id_open(ui.ctx(), egui::Id::new("bar-more-pop"));
            let resp = inline::more_button(&mut child, sk, open);
            let ctx = MoreCx { tool: &tool, w, h, grid, brush: &brush, color: &color, items, waiting: super::bar_fit::waiting(items.len(), fit), extra };
            self.bar_more_popup(&resp, cx, sk, &ctx);
        }
        if let Some(e) = edit {
            apply_brush(cx.store, e);
        }
        true
    }

    /// How wide an item draws, found by drawing it out of sight (nothing is shown, and it cannot be clicked). 0 when it has nothing to show.
    #[allow(clippy::too_many_arguments)]
    fn try_item(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, item: Item, at: usize, tool: &str, w: f64, h: f64, grid: (f64, f64), brush: &fl_format::types::BrushSettings, color: &str) -> f32 {
        let rect = Rect::from_min_size(ui.max_rect().min, vec2(1600.0, ROW_H));
        let builder = egui::UiBuilder::new().id_salt(("bar-trial", at)).max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)).invisible();
        let mut child = ui.new_child(builder);
        let mut sink: Option<BrushEdit> = None;
        if self.bar_item(&mut child, cx, s, item, tool, w, h, grid, brush, color, &mut sink) {
            child.min_rect().width()
        } else {
            0.0
        }
    }

    /// The dropdown under More: the options the bar had no room for, one to a row, then the tool's other options. Nothing the bar shows.
    fn bar_more_popup(&mut self, resp: &egui::Response, cx: &mut PanelCx<'_>, sk: Skin, m: &MoreCx) {
        let max_h = (resp.ctx.content_rect().height() - 160.0).clamp(200.0, 640.0);
        let id = egui::Id::new("bar-more-pop");
        // A font list opened from here hangs outside this dropdown, so a click in it is not a click away.
        let close = if font_picker::is_open(&resp.ctx) { egui::PopupCloseBehavior::IgnoreClicks } else { egui::PopupCloseBehavior::CloseOnClickOutside };
        let popup = egui::Popup::from_toggle_button_response(resp).id(id).close_behavior(close).align(egui::RectAlign::BOTTOM_END).width(360.0);
        let hide = super::bar_hide::hidden_for(m.items);
        popup.show(|ui| {
            ui.set_width(360.0);
            egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin::same(super::PAD as i8)).show(ui, |ui| {
                    let mut edit: Option<BrushEdit> = None;
                    let mut shown = 0;
                    for i in m.waiting.clone() {
                        let item = m.items[i];
                        // One that has nothing to show just now would only leave an empty row.
                        if self.measured.get(i) == Some(0.0) {
                            continue;
                        }
                        let drawn = ui.horizontal(|ui| self.bar_item(ui, cx, sk, item, m.tool, m.w, m.h, m.grid, m.brush, m.color, &mut edit)).inner;
                        if drawn {
                            shown += 1;
                            ui.add_space(8.0);
                        }
                    }
                    if m.extra {
                        if shown > 0 {
                            ui.separator();
                            ui.add_space(4.0);
                        }
                        self.in_more = true;
                        controls::hiding(&hide, || self.body(ui, cx, sk));
                        self.in_more = false;
                    } else if shown == 0 {
                        controls::tip(ui, sk, "Nothing else to set for this tool right now.");
                    }
                    if let Some(e) = edit {
                        apply_brush(cx.store, e);
                    }
                });
            });
        });
    }

    /// One item. False when there was nothing to show for it just now (the layer has no shapes to merge, say).
    #[allow(clippy::too_many_arguments)]
    fn bar_item(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, item: Item, tool: &str, w: f64, h: f64, grid: (f64, f64), brush: &fl_format::types::BrushSettings, color: &str, edit: &mut Option<BrushEdit>) -> bool {
        let range = t::brush_range(w, h, 1.0);
        let settings = self.state.borrow().settings.clone();
        let slider = |ui: &mut Ui, id: &str, label: &str, value: f64, spec: &SliderSpec, shown: String, tip: &str| inline::slider(ui, s, id, label, value, spec, &shown, TRACK, NUMBER, tip).value;
        match item {
            Item::BrushPicker => {
                let Some(lib) = self.library.clone() else { return false };
                let sheet = lib.sheet_paper();
                let (r, _) = ui.allocate_exact_size(vec2(250.0, ROW_H), Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                // On a pixel layer the picker holds the pixel brushes, and shows the one in hand as a pixel stroke.
                if lib.side() == crate::app::brushes::Side::Pixel {
                    let ink = preview::ink_of(color, s.pal.panel_2, s.pal.text);
                    let lb = lib.clone();
                    let mut paint = |ui: &Ui, r: Rect| crate::app::brushes::picker::pixel_paint(&lb, ui, ink, r);
                    crate::app::brushes::picker::bar_button(&lib, &mut child, cx, s, &mut paint);
                } else {
                    let previews = &mut self.previews;
                    let mut paint = |ui: &Ui, r: Rect| preview::paint(ui, s, r, brush, color, previews, sheet);
                    crate::app::brushes::picker::bar_button(&lib, &mut child, cx, s, &mut paint);
                }
            }
            Item::BrushSize => {
                let spec = SliderSpec::new(range.min, range.max).curved(range.typed_max);
                if let Some(v) = slider(ui, "bar-brush-size", "Size", brush.size, &spec, format!("{}px", fmt(brush.size)), "How wide the brush draws. Click the number to type one.") {
                    let v = t::typed_size(v, false);
                    *edit = Some(Box::new(move |b| b.size = v));
                }
            }
            Item::Stabilizer(which) => {
                let Some(tp) = self.state.borrow().pen.tool(which).copied() else { return false };
                let shown = if tp.stabilizer > 0.0 { format!("{}%", fmt(tp.stabilizer)) } else { "Off".to_string() };
                if let Some(v) = slider(ui, &format!("bar-stabilizer-{which}"), "Steady", tp.stabilizer, &SliderSpec::new(0.0, 100.0), shown, "The stabilizer: steadies a shaky hand. More makes smoother lines that lag a little behind your pen.") {
                    self.state.borrow_mut().set_pen(which, PenPatch { stabilizer: Some(v), ..Default::default() });
                }
            }
            Item::PencilLine => {
                if let Some(i) = inline::choice(ui, s, "bar-pencil-line", "Line", &["Hand-drawn", "Clean line"], usize::from(settings.pencil_clean), "Hand-drawn keeps your wobble. Clean line tidies it.") {
                    self.state.borrow_mut().set_settings(|t| t.pencil_clean = i == 1);
                }
            }
            Item::PencilSize => {
                let spec = SliderSpec::new(range.min, range.max).curved(range.typed_max).step(0.5);
                if let Some(v) = slider(ui, "bar-pencil-size", "Size", settings.pencil_size, &spec, format!("{}px", fmt(settings.pencil_size)), "How thick the pencil line is.") {
                    let v = t::typed_size(v, false);
                    self.state.borrow_mut().set_settings(|t| t.pencil_size = v);
                }
            }
            Item::PencilTip => {
                use crate::app::controls::inline::TipGlyph;
                use fl_doc::tool_options::PencilTip;
                let at = PencilTip::ALL.iter().position(|t| *t == settings.pencil_tip).unwrap_or(0);
                let words = ["Round: the usual line", "Square: square ends and corners", "Chisel: a flat edge at an angle, thick one way and thin the other"];
                if let Some(i) = inline::glyph_choice(ui, s, "bar-pencil-tip", "Tip", &[TipGlyph::Round, TipGlyph::Square, TipGlyph::Chisel], &words, at, "The shape of the pencil's point.") {
                    self.state.borrow_mut().set_settings(|t| t.pencil_tip = PencilTip::ALL[i]);
                }
            }
            Item::EraserWay => {
                let bit = self.choices.current_choice("eraser.vectorWay").unwrap_or_else(|| "bit".into()) != "whole";
                if let Some(i) = inline::choice(ui, s, "bar-eraser-way", "Rub out", &["Just the bit", "Whole lines"], usize::from(!bit), "Just the bit rubs out only what is under the circle. Whole lines takes away every line it touches.") {
                    self.choices.set_choice("eraser.vectorWay", Some(if i == 0 { "bit" } else { "whole" }));
                }
            }
            Item::EraserSize => {
                let bit = self.choices.current_choice("eraser.vectorWay").unwrap_or_else(|| "bit".into()) != "whole";
                if let Some(v) = slider(ui, "bar-eraser-size", if bit { "Size" } else { "Reach" }, settings.eraser_size, &SliderSpec::new(2.0, 120.0), format!("{}px", fmt(settings.eraser_size)), "How big the eraser is.") {
                    self.state.borrow_mut().set_settings(|t| t.eraser_size = v);
                }
            }
            Item::ShapeStroke => {
                let stroke_on = fl_doc::colour::colour_b(cx.store.borrow().ui()).is_some();
                if !(tool == "line" || tool == "pen" || stroke_on) {
                    return false;
                }
                let spec = SliderSpec::new(range.min, range.max).curved(range.typed_max).step(0.5);
                let tip = if tool == "line" { "How thick the line is." } else { "How thick the outline is. Its colour is the Outline colour, just before." };
                if let Some(v) = slider(ui, "bar-shape-stroke", "Thickness", settings.shape_stroke, &spec, format!("{}px", fmt(settings.shape_stroke)), tip) {
                    let v = t::typed_size(v, false);
                    self.state.borrow_mut().set_settings(|t| t.shape_stroke = v);
                }
            }
            Item::Corners => {
                let r = settings.corner_radius;
                if let Some(v) = slider(ui, "bar-corners", "Corners", r, &SliderSpec::new(0.0, 200.0).step(1.0), if r > 0.0 { format!("{}px", fmt(r)) } else { "Square".to_string() }, "How round the corners of a rectangle are.") {
                    self.state.borrow_mut().set_settings(|t| t.corner_radius = v.round());
                }
            }
            Item::Sides => {
                if let Some(v) = slider(ui, "bar-sides", "Sides", settings.polygon_sides, &SliderSpec::new(3.0, 24.0).step(1.0), fmt(settings.polygon_sides), "How many sides the polygon has.") {
                    self.state.borrow_mut().set_settings(|t| t.polygon_sides = v.round());
                }
            }
            Item::Points => {
                if let Some(v) = slider(ui, "bar-points", "Points", settings.star_points, &SliderSpec::new(3.0, 24.0).step(1.0), fmt(settings.star_points), "How many points the star has.") {
                    self.state.borrow_mut().set_settings(|t| t.star_points = v.round());
                }
            }
            Item::Dip => {
                let dip = 100.0 - settings.star_inner;
                if let Some(v) = slider(ui, "bar-dip", "Dip", dip, &SliderSpec::new(5.0, 90.0).step(1.0), format!("{}%", fmt(dip)), "How far in the dips between the points go.") {
                    self.state.borrow_mut().set_settings(|t| t.star_inner = 100.0 - v.round());
                }
            }
            Item::FillAlike => {
                let o = self.state.borrow().fill;
                let shown = if o.tolerance == 0.0 { "Exact".to_string() } else { format!("{}%", fmt(o.tolerance)) };
                if let Some(v) = slider(ui, "bar-fill-alike", "How alike", o.tolerance, &SliderSpec::new(0.0, 100.0), shown, "How alike a colour has to be to get filled too (tolerance). Exact fills only the very same colour.") {
                    self.state.borrow_mut().set_fill(|f| f.tolerance = v.round());
                }
            }
            Item::FillTouching => {
                let o = self.state.borrow().fill;
                let touching = !o.all_of_colour;
                if inline::toggle(ui, s, "bar-fill-touching", "Only touching", touching, if touching { "On: only pixels joined to the one you click are filled (contiguous)." } else { "Off: every pixel of that colour is filled, even where it is not joined up." }) {
                    self.state.borrow_mut().set_fill(|f| f.all_of_colour = touching);
                }
            }
            Item::FillSmooth => {
                let o = self.state.borrow().fill;
                if inline::toggle(ui, s, "bar-fill-smooth", "Smooth edge", o.smooth, if o.smooth { "On: the pixels round the edge of the fill are half painted, so the edge is softer (anti-alias)." } else { "Off: the edge of the fill is crisp, the pixel art way." }) {
                    self.state.borrow_mut().set_fill(|f| f.smooth = !o.smooth);
                }
            }
            Item::GrainGrows => {
                let tip_on = "Grain grows with the brush: a wider stick has a bigger grain. Off keeps the grain one size.";
                if tool == "charcoal" {
                    let (medium, o) = {
                        let st = self.state.borrow();
                        (st.dry.medium, st.dry.tool(st.dry.medium))
                    };
                    let on = o.grain_follow;
                    if inline::toggle(ui, s, "bar-grain-grows", "Grain grows", on, tip_on) {
                        self.state.borrow_mut().set_dry(|d| {
                            d.set_tool(medium, |o| {
                                o.grain_follow = !on;
                                // Turned on, the grain is as it is now at the width in hand, and grows from there.
                                if !on {
                                    o.grain_at = Some(o.size);
                                }
                            })
                        });
                    }
                    return true;
                }
                let Some(on) = brush.tip.as_ref().filter(|t| t.dry.is_some()).map(|t| t.grain_at.is_some()) else { return false };
                if inline::toggle(ui, s, "bar-grain-grows", "Grain grows", on, tip_on) {
                    let size = brush.size;
                    *edit = Some(Box::new(move |b| {
                        if let Some(t) = b.tip.as_mut() {
                            t.grain_at = if on { None } else { Some(size) };
                        }
                    }));
                }
            }
            Item::Merge => {
                let Some((id, _, merge)) = merge_layer(&cx.store.borrow()) else { return false };
                if inline::toggle(ui, s, "bar-merge-shapes", "Merge shapes", merge, if merge { "On: shapes join their own colour and cut other colours, like paint. Ctrl+G keeps a shape apart." } else { "Off: each shape stays on its own, so you can move it later." }) {
                    set_draw_mode(&mut cx.store.borrow_mut(), &id, !merge);
                }
            }
            Item::Picks => {
                if crate::app::draw::is_merge(&cx.store.borrow()) {
                    return false;
                }
                let now = self.choices.current_choice(SCOPE_CHOICE).unwrap_or_default();
                if let Some(i) = inline::choice(ui, s, "bar-select-picks", "Picks", &["Just the bit", "Whole shapes"], usize::from(now == "whole"), "Just the bit picks only the points and edges inside your drag. Whole shapes picks any shape your drag touches. Hold Ctrl for the other one.") {
                    self.choices.set_choice(SCOPE_CHOICE, Some(if i == 0 { "parts" } else { "whole" }));
                }
            }
            Item::Cling => {
                let v = self.state.borrow().cling;
                let words = if v <= 3.0 { "Light" } else if v <= 7.0 { "Medium" } else { "Strong" };
                if let Some(n) = slider(ui, "bar-cling", "Cling", v, &SliderSpec::new(1.0, 10.0).step(1.0), words.to_string(), "How strongly the magnetic lasso clings to an edge.") {
                    self.state.borrow_mut().set_cling(n);
                }
            }
            Item::FillGap => {
                const GAPS: [(Gap, &str); 4] = [(Gap::None, "None"), (Gap::Small, "Small"), (Gap::Medium, "Medium"), (Gap::Large, "Large")];
                let o = self.state.borrow().fill;
                let names: Vec<&str> = GAPS.iter().map(|g| g.1).collect();
                let now = GAPS.iter().position(|g| g.0 == o.gap).unwrap_or(1);
                if let Some(i) = inline::choice(ui, s, "bar-fill-gap", "Close gaps", &names, now, "Fill shapes whose lines do not quite meet. Larger closes wider gaps, but tiny shapes may merge with their neighbours.") {
                    self.state.borrow_mut().set_fill(|f| f.gap = GAPS[i].0);
                }
            }
            Item::FillTop => {
                let o = self.state.borrow().fill;
                if inline::toggle(ui, s, "bar-fill-top", "Fill on top", o.on_top, "Put the colour above your lines instead of behind them.") {
                    self.state.borrow_mut().set_fill(|f| f.on_top = !o.on_top);
                }
            }
            Item::FillAll => {
                let o = self.state.borrow().fill;
                if inline::toggle(ui, s, "bar-fill-all", "All layers", o.all_layers, "Fill areas closed in by lines on any visible layer. Handy for keeping colour under your line art.") {
                    self.state.borrow_mut().set_fill(|f| f.all_layers = !o.all_layers);
                }
            }
            Item::PickLayer => {
                let only = settings.pick_active_layer_only;
                if inline::toggle(ui, s, "bar-pick-layer", "Only the layer I'm on", only, "Off picks whatever you see on the page. Hold Alt to read just the layer you are on for one click.") {
                    self.state.borrow_mut().set_settings(|t| t.pick_active_layer_only = !only);
                }
            }
            Item::TextFont | Item::TextSize | Item::TextWeight | Item::TextAlign => return self.bar_text(ui, cx, s, item),
            Item::ColourA | Item::ShapeInside | Item::ShapeOutline => return bar_colour(ui, cx, s, item, tool),
            other => return self.bar_more_item(ui, cx, s, other, tool, w, h, grid, brush),
        }
        true
    }

    /// The Text tool's items: they change the picked text and what the next new text starts with, as the panel's do.
    fn bar_text(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, item: Item) -> bool {
        use super::text_ui::{aligns, align_index, apply, font_now, size_words, weight_index, weights};
        let picked = ops::selected_texts(&cx.store.borrow());
        let one = picked.first().cloned();
        let d = defaults();
        let (now, mixed) = one.as_ref().map(crate::app::draw::text_look::shown).unwrap_or_default();
        match item {
            Item::TextFont => {
                let font_name = now.font.clone().unwrap_or_else(|| d.font.clone());
                let (r, _) = ui.allocate_exact_size(vec2(190.0, ROW_H), Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
                let f = font_picker::font_picker_live(&mut child, s, "bar-text-font", 190.0, &font_now(&font_name, mixed.font), || font_entries(&font_name));
                apply::font(cx, one.as_ref(), f);
            }
            Item::TextSize => {
                let size = now.size.unwrap_or(d.size);
                let o = inline::slider(ui, s, "bar-text-size", "Size", size, &SliderSpec::new(6.0, 400.0).curved(400.0).step(1.0), &size_words(size, mixed.size), TRACK, NUMBER, "How big the letters are. Highlight a few to change just those.");
                if let Some(v) = o.value {
                    apply::size(cx, one.as_ref(), v);
                }
            }
            Item::TextWeight => {
                let weight = now.weight.unwrap_or(d.weight);
                let labels: Vec<&str> = weights().iter().map(|w| w.1).collect();
                let now = weight_index(weight);
                let (r, _) = ui.allocate_exact_size(vec2(150.0, ROW_H), Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
                let mut pick = None;
                egui::ComboBox::from_id_salt("bar-text-weight").width(130.0).selected_text(labels[now]).show_ui(&mut child, |ui| {
                    for (i, l) in labels.iter().enumerate() {
                        if ui.selectable_label(i == now, *l).clicked() {
                            pick = Some(i);
                        }
                    }
                });
                if let Some(i) = pick {
                    apply::weight(cx, one.as_ref(), weights()[i].0);
                }
            }
            _ => {
                let align = one.as_ref().and_then(|t| jstr(t, "align")).unwrap_or(&d.align).to_string();
                let labels: Vec<&str> = aligns().iter().map(|a| a.1).collect();
                if let Some(i) = inline::choice(ui, s, "bar-text-align", "Line up", &labels, align_index(&align), "Which side the lines of words line up to.") {
                    apply::align(cx, aligns()[i].0.to_string());
                }
            }
        }
        true
    }
}

/// The colour items: a word, the colour (click for the picker, with your colours in it), and for a shape's inside and outline a way to
/// have none. Colour A is what the tool paints with; a shape is filled with A and outlined with B.
fn bar_colour(ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, item: Item, tool: &str) -> bool {
    use crate::app::shell::theme::font;
    use crate::app::shell::tip::TipExt;
    let (a, b) = {
        let st = cx.store.borrow();
        (fl_doc::colour::colour_a(st.ui()), fl_doc::colour::colour_b(st.ui()))
    };
    let colour_a_now = cx.store.borrow().ui().color.clone();
    let (label, now, can_be_none, tip) = match item {
        Item::ColourA => ("Colour", Some(colour_a_now.clone()), false, if tool == "text" { "The colour of the words (colour A)." } else { "What it paints with (colour A). Click for the picker." }),
        Item::ShapeInside => ("Inside", a, true, "The colour the shape is filled with (colour A), or none."),
        _ => ("Outline", b, true, "The colour of the shape's outline (colour B), or none."),
    };
    {
        let g = ui.painter().layout_no_wrap(label.to_string(), font(s.look, 600, s.look.metrics().fs), s.pal.text);
        let (lr, _) = ui.allocate_exact_size(vec2(g.size().x, ROW_H), Sense::hover());
        ui.painter().galley(egui::pos2(lr.left(), lr.center().y - g.size().y / 2.0), g, egui::Color32::PLACEHOLDER);
        ui.interact(lr, egui::Id::unique(("bar-colour-tip", label)), Sense::hover()).tip(tip);
        let set = |cx: &mut PanelCx<'_>, v: Option<String>| {
            let mut st = cx.store.borrow_mut();
            st.set_ui_with(|u| match (item, v) {
                (Item::ShapeOutline, v) => u.fill_color = v,
                (_, Some(v)) => {
                    u.color = v;
                    u.stroke_on = true;
                }
                (_, None) => u.stroke_on = false,
            });
        };
        match now {
            Some(hex) => {
                let field = crate::app::controls::ColourField { id: egui::Id::unique(("bar-colour", label)), label, value: &hex, alpha: true, why: "", size: 22.0, ring: false, square: false, edge: 1.0, quick: true };
                let out = crate::app::controls::colour_field(ui, s, &field);
                if let Some(v) = out.changed {
                    set(cx, Some(v));
                }
                if can_be_none {
                    let (r, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let p = ui.painter();
                    let col = if resp.hovered() { s.pal.text } else { s.pal.muted };
                    let c = r.center();
                    p.line_segment([c + vec2(-4.0, -4.0), c + vec2(4.0, 4.0)], egui::Stroke::new(1.5, col));
                    p.line_segment([c + vec2(4.0, -4.0), c + vec2(-4.0, 4.0)], egui::Stroke::new(1.5, col));
                    resp.clone().tip(if item == Item::ShapeInside { "No inside: just the outline" } else { "No outline" });
                    if resp.clicked() {
                        set(cx, None);
                    }
                }
            }
            None => {
                // None: an empty circle with a line through it. A click gives it a colour again.
                let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let p = ui.painter();
                p.circle_stroke(r.center(), 10.0, egui::Stroke::new(1.0, if resp.hovered() { s.pal.text } else { s.pal.line }));
                p.line_segment([r.left_bottom() + vec2(5.0, -5.0), r.right_top() + vec2(-5.0, 5.0)], egui::Stroke::new(1.5, s.pal.danger));
                resp.clone().tip(if item == Item::ShapeInside { "No inside. Click to fill it with colour A." } else { "No outline. Click to give it one." });
                if resp.clicked() {
                    let back = if item == Item::ShapeInside { colour_a_now.clone() } else { "#000000".to_string() };
                    set(cx, Some(back));
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_people_use_most_have_their_own_items() {
        assert_eq!(plan("brush", false)[..3], [Item::ColourA, Item::BrushPicker, Item::BrushSize]);
        assert!(plan("eraser", false).contains(&Item::EraserWay));
        assert!(plan("fill", false).contains(&Item::FillGap));
        assert!(plan("select", false).contains(&Item::Picks));
        assert!(plan("rect", false).contains(&Item::Corners));
        assert!(plan("star", false).contains(&Item::Points));
        assert!(plan("text", false).contains(&Item::TextSize));
    }

    /// The tools that paint start their bar with what they paint with, and a shape with its inside, outline and how thick.
    #[test]
    fn painting_tools_put_their_colours_first() {
        for (tool, pixel) in [("brush", false), ("pencil", false), ("fill", false), ("text", false), ("line", false), ("brush", true), ("pencil", true), ("fill", true), ("text", true), ("spray", true), ("charcoal", true), ("line", true)] {
            assert_eq!(plan(tool, pixel).first(), Some(&Item::ColourA), "{tool} pixel={pixel}");
        }
        for (tool, pixel) in [("rect", false), ("ellipse", false), ("polygon", false), ("star", false), ("pen", false), ("rect", true), ("ellipse", true)] {
            assert_eq!(&plan(tool, pixel)[..2], &[Item::ShapeInside, Item::ShapeOutline], "{tool} pixel={pixel}");
        }
        assert!(!plan("eraser", false).contains(&Item::ColourA), "an eraser paints nothing");
    }

    /// Pixel text kept everything under More: its font, size, bold and spacing now sit on the bar, as the vector Text tool's do.
    #[test]
    fn pixel_text_spreads_its_options_across_the_bar() {
        let p = plan("text", true);
        for i in [Item::PxTextFont, Item::PxTextSize, Item::PxTextBold, Item::PxTextAlign, Item::PxTextSpacing, Item::PxTextLineGap] {
            assert!(p.contains(&i), "{i:?}");
        }
    }

    #[test]
    fn a_pixel_layer_has_its_own_options_in_the_bar_and_the_bar_never_points_to_the_panel() {
        assert!(plan("brush", true).contains(&Item::PxBrushSize));
        assert!(plan("pencil", true).contains(&Item::PxPerfect));
        assert!(plan("pixel-select-wand", true).contains(&Item::PxMatch));
        assert!(plan("zoom", false).contains(&super::super::bar_plan::BUTTONS[0]));
        assert!(hint("zoom", false).contains("zoom"));
        for tool in ["brush", "pencil", "eraser", "fill", "text", "rect", "select", "something-new"] {
            for pixel in [false, true] {
                assert!(!hint(tool, pixel).to_lowercase().contains("panel"), "{tool}");
            }
        }
    }

    #[test]
    fn the_words_are_plain_and_have_no_em_dashes() {
        for tool in ["select", "select-magnetic", "zoom", "hand", "gradient", "camera", "notes", "motion-path", "transform", "points", "shape-builder", "text", "other"] {
            for pixel in [false, true] {
                assert!(!hint(tool, pixel).contains('\u{2014}'), "{tool}");
            }
        }
    }

    #[test]
    fn the_most_wanted_item_comes_first_so_a_narrow_bar_drops_the_last() {
        // Merge comes just before Mirror on every shape tool; the stabilizer comes before the extras on a brush.
        for tool in ["rect", "ellipse", "line", "pen", "polygon", "star"] {
            let p = plan(tool, false);
            assert_eq!(p[p.len() - 2], Item::Merge, "{tool}");
            assert_eq!(p.last(), Some(&Item::Mirror), "{tool}");
        }
        for tool in ["brush", "pencil", "eraser"] {
            assert!(plan(tool, false).iter().any(|i| matches!(i, Item::Stabilizer(_))), "{tool}");
        }
    }
}

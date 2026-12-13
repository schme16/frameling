//! The tool bar along the top of the canvas: the few settings people change most for the tool in hand, in one row, right where they draw.
//! It is the Tool options panel's own settings (the same fields, the same setters, the same controls drawn on one line), not a second
//! copy of them. A change in one shows in the other. Everything else stays in the panel. A tool with nothing worth putting here shows
//! its name and a line about how to use it.

use super::{apply_brush, fmt, preview, BrushEdit, PenPatch, ToolOptionsPanel};
use crate::app::controls::inline::{self, ROW_H};
use crate::app::controls::{Skin, SliderSpec};
use crate::app::dock::panel::PanelCx;
use crate::app::draw::bucket::Gap;
use crate::app::draw::commands::{merge_layer, set_draw_mode};
use crate::app::draw::select::SCOPE_CHOICE;
use crate::app::draw::text::defaults;
use crate::app::draw::text_ops as ops;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, layout_fit};
use egui::{pos2, vec2, Color32, Rect, Sense, Stroke, Ui};
use fl_doc::jv::{f_or, s as jstr};
use fl_doc::tool_options as t;

/// How tall the bar is: a control and a little air above and below.
pub const BAR_H: f32 = ROW_H + 14.0;
const GAP: f32 = 20.0;
const TRACK: f32 = 120.0;
const NUMBER: f32 = 46.0;

/// What can sit in the bar. The list for a tool is in order of how much it matters, so a narrow window drops the last first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    BrushPicker,
    BrushSize,
    Stabilizer(&'static str),
    PencilLine,
    PencilSize,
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
    FillGap,
    FillTop,
    FillAll,
    PickLayer,
    TextFont,
    TextSize,
    TextWeight,
    TextAlign,
    /// Chalk and charcoal: whether the paper's grain grows and shrinks with the width of the stick.
    GrainGrows,
    /// The paint bucket on a pixel layer: how alike a colour has to be (tolerance), only touching pixels (contiguous), a smooth edge (anti-alias).
    FillAlike,
    FillTouching,
    FillSmooth,
}

/// What the bar holds for a tool on this kind of layer. Empty: the bar says what the tool is for instead.
pub fn plan(tool: &str, pixel: bool) -> &'static [Item] {
    use Item::*;
    if pixel {
        return match tool {
            "charcoal" => &[GrainGrows],
            "fill" => &[FillAlike, FillTouching, FillSmooth],
            _ => &[],
        };
    }
    match tool {
        "brush" => &[BrushPicker, BrushSize, GrainGrows, Stabilizer("brush")],
        "pencil" => &[PencilLine, PencilSize, Stabilizer("pencil")],
        "eraser" => &[EraserWay, EraserSize, Stabilizer("eraser")],
        "rect" => &[ShapeStroke, Corners, Merge],
        "ellipse" => &[ShapeStroke, Merge],
        "line" => &[ShapeStroke, Merge],
        "pen" => &[ShapeStroke, Merge],
        "polygon" => &[Sides, ShapeStroke, Merge],
        "star" => &[Points, Dip, ShapeStroke, Merge],
        "select" | "select-lasso" | "select-polygon" => &[Picks],
        "select-magnetic" => &[Picks, Cling],
        "fill" => &[FillGap, FillTop, FillAll],
        "eyedropper" => &[PickLayer],
        "text" => &[TextFont, TextSize, TextWeight, TextAlign],
        _ => &[],
    }
}

/// The line the bar shows when a tool has nothing in it (or nothing to show right now).
pub fn hint(tool: &str, pixel: bool) -> &'static str {
    if pixel && matches!(tool, "brush" | "pencil" | "eraser" | "fill" | "text" | "rect" | "ellipse" | "line" | "polygon" | "star" | "pen" | "select" | "select-lasso" | "select-polygon" | "select-magnetic") {
        return "This is a pixel layer. Its options are in the Tool options panel.";
    }
    match tool {
        "select" | "select-lasso" | "select-polygon" => "Click a shape, or drag round several. Hold Shift to add more.",
        "select-magnetic" => "Trace roughly round a shape and the line clings to its edge.",
        "zoom" => "Click to zoom in, Alt and click to zoom out, drag a box to zoom to it.",
        "hand" => "Drag to move the page. Holding Space does the same with any tool.",
        "gradient" => "Drag across a shape to set where its gradient starts and ends.",
        "camera" => "Drag the frame to pan, its corners to zoom and its knob to turn.",
        "notes" => "Click the picture to leave a note, then type.",
        "motion-path" => "Draw the line the in-betweens travel along.",
        "transform" => "Drag the handles to resize or turn what is picked.",
        _ => "More about this tool is in the Tool options panel.",
    }
}

/// Roughly how much room an item wants, so a narrow bar leaves out what would be cut in half.
fn need(item: Item) -> f32 {
    match item {
        Item::BrushPicker => 270.0,
        Item::FillGap => 330.0,
        Item::TextAlign | Item::PencilLine | Item::EraserWay | Item::Picks => 230.0,
        Item::FillTop | Item::FillAll | Item::PickLayer | Item::Merge => 190.0,
        Item::TextFont => 190.0,
        Item::TextWeight => 170.0,
        Item::GrainGrows => 150.0,
        Item::FillAlike => 250.0,
        Item::FillTouching | Item::FillSmooth => 150.0,
        _ => 235.0,
    }
}

impl ToolOptionsPanel {
    /// Draws the bar's contents into `ui` (the strip the dock gives it). True when it drew; the text panel's copy has no bar.
    pub fn draw_bar(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) -> bool {
        if self.in_text_panel {
            return false;
        }
        let (tool, w, h, pixel, color, brush) = {
            let st = cx.store.borrow();
            let u = st.ui();
            let doc = st.doc();
            let layer = fl_doc::doc::find_layer(doc, u.active_layer_id.as_deref()).or_else(|| doc.get("layers").and_then(|l| l.as_array()).and_then(|l| l.last()));
            let pixel = layer.and_then(|l| l.get("kind")).and_then(|k| k.as_str()) == Some("pixel");
            (u.tool.clone(), doc.get("width").and_then(|v| v.as_f64()).unwrap_or(0.0), doc.get("height").and_then(|v| v.as_f64()).unwrap_or(0.0), pixel, u.color.clone(), u.brush.clone())
        };
        let pal = cx.pal.clone();
        let sk = Skin::new(&pal, cx.look);
        let label = cx.shell.registry.get_tool(&tool).map(|t| t.label.clone()).unwrap_or_else(|| tool.clone());
        // The name, then a line down, then the controls.
        let g = layout(ui.painter(), &label, font(sk.look, 800, 14.0), sk.pal.text);
        let name_w = g.size().x.max(60.0);
        let (r, _) = ui.allocate_exact_size(vec2(name_w, ROW_H), Sense::hover());
        ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        ui.add_space(GAP * 0.6);
        let (line, _) = ui.allocate_exact_size(vec2(1.0, 20.0), Sense::hover());
        ui.painter().line_segment([line.center_top(), line.center_bottom()], Stroke::new(1.0, sk.pal.line_soft));
        ui.add_space(GAP * 0.6);
        let mut drawn = 0;
        let mut edit: Option<BrushEdit> = None;
        for &item in plan(&tool, pixel) {
            if ui.available_width() < need(item) {
                break;
            }
            if self.bar_item(ui, cx, sk, item, &tool, w, h, &brush, &color, &mut edit) {
                drawn += 1;
                ui.add_space(GAP);
            }
        }
        if drawn == 0 {
            let room = ui.available_width().max(40.0);
            let g = layout_fit(ui.painter(), hint(&tool, pixel), font(sk.look, 400, sk.look.metrics().fs), sk.pal.muted, room, false);
            let (r, _) = ui.allocate_exact_size(vec2(g.size().x, ROW_H), Sense::hover());
            ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        }
        if let Some(e) = edit {
            apply_brush(cx.store, e);
        }
        true
    }

    /// One item. False when there was nothing to show for it just now (the layer has no shapes to merge, say).
    #[allow(clippy::too_many_arguments)]
    fn bar_item(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, item: Item, tool: &str, w: f64, h: f64, brush: &fl_format::types::BrushSettings, color: &str, edit: &mut Option<BrushEdit>) -> bool {
        let range = t::brush_range(w, h, 1.0);
        let settings = self.state.borrow().settings.clone();
        let slider = |ui: &mut Ui, id: &str, label: &str, value: f64, spec: &SliderSpec, shown: String, tip: &str| inline::slider(ui, s, id, label, value, spec, &shown, TRACK, NUMBER, tip).value;
        match item {
            Item::BrushPicker => {
                let Some(lib) = self.library.clone() else { return false };
                let sheet = lib.sheet_paper();
                let (r, _) = ui.allocate_exact_size(vec2(250.0, ROW_H), Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                let previews = &mut self.previews;
                let mut paint = |ui: &Ui, r: Rect| preview::paint(ui, s, r, brush, color, previews, sheet);
                crate::app::brushes::picker::bar_button(&lib, &mut child, cx, s, &mut paint);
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
                if let Some(v) = slider(ui, "bar-pencil-size", "Thickness", settings.pencil_size, &spec, format!("{}px", fmt(settings.pencil_size)), "How thick the pencil line is.") {
                    let v = t::typed_size(v, false);
                    self.state.borrow_mut().set_settings(|t| t.pencil_size = v);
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
                let label = if tool == "line" || tool == "pen" { "Thickness" } else { "Outline" };
                if let Some(v) = slider(ui, "bar-shape-stroke", label, settings.shape_stroke, &spec, format!("{}px", fmt(settings.shape_stroke)), "How thick the line is. The outline takes colour B, in the Colours panel.") {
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
        }
        true
    }

    /// The Text tool's items: they change the picked text and what the next new text starts with, as the panel's do.
    fn bar_text(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, item: Item) -> bool {
        use super::text_ui::{aligns, align_index, apply, weight_index, weights};
        let picked = ops::selected_texts(&cx.store.borrow());
        let one = picked.first().cloned();
        let d = defaults();
        match item {
            Item::TextFont => {
                let font_name = one.as_ref().and_then(|t| jstr(t, "font")).unwrap_or(&d.font).to_string();
                let (shipped, system) = fl_text::fonts::replacement_fonts(std::slice::from_ref(&font_name));
                let (r, _) = ui.allocate_exact_size(vec2(190.0, ROW_H), Sense::hover());
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
                let mut pick: Option<String> = None;
                egui::ComboBox::from_id_salt("bar-text-font").width(170.0).selected_text(font_name.clone()).show_ui(&mut child, |ui| {
                    for f in shipped.iter().chain(system.iter()) {
                        if ui.selectable_label(f.eq_ignore_ascii_case(&font_name), f).clicked() {
                            pick = Some(f.clone());
                        }
                    }
                });
                if let Some(f) = pick {
                    apply::font(cx, f);
                }
            }
            Item::TextSize => {
                let size = one.as_ref().map(|t| f_or(t, "size", d.size)).unwrap_or(d.size);
                let o = inline::slider(ui, s, "bar-text-size", "Size", size, &SliderSpec::new(6.0, 400.0).curved(400.0).step(1.0), &format!("{}px", fmt(size)), TRACK, NUMBER, "How big the letters are.");
                if let Some(v) = o.value {
                    apply::size(cx, one.as_ref().and_then(|t| jstr(t, "id")).map(str::to_string), v);
                }
            }
            Item::TextWeight => {
                let weight = one.as_ref().map(|t| f_or(t, "weight", d.weight)).unwrap_or(d.weight);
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
                    apply::weight(cx, weights()[i].0);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_people_use_most_have_their_own_items() {
        assert_eq!(plan("brush", false)[..2], [Item::BrushPicker, Item::BrushSize]);
        assert!(plan("eraser", false).contains(&Item::EraserWay));
        assert!(plan("fill", false).contains(&Item::FillGap));
        assert!(plan("select", false).contains(&Item::Picks));
        assert!(plan("rect", false).contains(&Item::Corners));
        assert!(plan("star", false).contains(&Item::Points));
        assert!(plan("text", false).contains(&Item::TextSize));
    }

    #[test]
    fn a_pixel_layer_and_a_tool_with_nothing_in_the_bar_say_what_they_are_for_instead() {
        assert!(plan("brush", true).is_empty());
        assert!(plan("zoom", false).is_empty());
        assert!(hint("brush", true).contains("pixel layer"));
        assert!(hint("zoom", false).contains("zoom"));
        assert!(!hint("something-new", false).is_empty());
    }

    #[test]
    fn the_words_are_plain_and_have_no_em_dashes() {
        for tool in ["select", "select-magnetic", "zoom", "hand", "gradient", "camera", "notes", "motion-path", "transform", "other"] {
            assert!(!hint(tool, false).contains('\u{2014}'), "{tool}");
        }
    }

    #[test]
    fn the_most_wanted_item_comes_first_so_a_narrow_bar_drops_the_last() {
        // Merge is last on every shape tool, and a stabilizer last on every brush.
        for tool in ["rect", "ellipse", "line", "pen", "polygon", "star"] {
            assert_eq!(plan(tool, false).last(), Some(&Item::Merge), "{tool}");
        }
        for tool in ["brush", "pencil", "eraser"] {
            assert!(matches!(plan(tool, false).last(), Some(Item::Stabilizer(_))), "{tool}");
        }
    }
}

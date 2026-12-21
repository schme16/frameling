//! The rest of the tool bar's items: the pixel tools, the soft and dry paints, the retouch brushes, the rig, tiles, marks, notes and the
//! buttons that run a command. Each one is the panel's own setting (the same field, the same setter) drawn on the bar's line, so a change
//! here shows in the panel and the other way round. `bar.rs` holds the list of what can sit in the bar and how it is laid out.

use super::bar::{Item, NUMBER, TRACK};
use super::{fmt, ToolOptionsPanel};
use crate::app::controls::inline::{self, ROW_H};
use crate::app::controls::{Skin, SliderSpec};
use crate::app::dock::panel::PanelCx;
use crate::app::draw::gestures::GAct;
use crate::app::draw::clip::ToolCmd;
use crate::app::edit::cmds::EditCmd;
use crate::app::edit::numbers::{aimed, hold, to_show, Scale, Side};
use crate::app::edit::widgets::num_field;
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::layout;
use egui::{pos2, vec2, Color32, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::tool_options as t;
use serde_json::{json, Value};

/// A button in the bar that runs a command. It greys itself when the command cannot run now, and its tip says why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: &'static str,
    pub command: &'static str,
    pub tip: &'static str,
}

pub const fn cmd(label: &'static str, command: &'static str, tip: &'static str) -> Item {
    Item::Cmd(Button { label, command, tip })
}

fn pct(v: f64) -> String {
    format!("{}%", fmt(v))
}

fn px_words(v: f64) -> String {
    format!("{} pixel{}", fmt(v), if v == 1.0 { "" } else { "s" })
}

fn slider(ui: &mut Ui, s: Skin, id: &str, label: &str, value: f64, spec: &SliderSpec, shown: String, tip: &str) -> Option<f64> {
    inline::slider(ui, s, id, label, value, spec, &shown, TRACK, NUMBER, tip).value
}

/// A drop-down list in the bar's row, for choices too long to sit side by side. Says which was picked.
fn pick_list(ui: &mut Ui, id: &str, width: f32, labels: &[&str], now: usize) -> Option<usize> {
    let (r, _) = ui.allocate_exact_size(vec2(width + 20.0, ROW_H), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let mut pick = None;
    egui::ComboBox::from_id_salt(id).width(width).selected_text(labels.get(now).copied().unwrap_or("")).show_ui(&mut child, |ui| {
        for (i, l) in labels.iter().enumerate() {
            if ui.selectable_label(i == now, *l).clicked() {
                pick = Some(i);
            }
        }
    });
    pick
}

impl ToolOptionsPanel {
    /// One of the items that is not the vector drawing tools' or Text's. False when there was nothing to show for it just now.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn bar_more_item(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, item: Item, tool: &str, _w: f64, _h: f64, grid: (f64, f64), brush: &fl_format::types::BrushSettings) -> bool {
        use Item::*;
        match item {
            Cmd(c) => {
                let Some(command) = cx.shell.registry.get_command(c.command) else { return false };
                let on = cx.shell.enabled(&command);
                let why = if on { None } else { cx.shell.why_not(&command) };
                if inline::button(ui, s, ("bar-cmd", c.command), c.label, on, why.as_deref().unwrap_or(c.tip)) {
                    cx.shell.request(c.command);
                }
            }
            Smoothing => {
                let smooth = t::smoothing_percent(brush);
                if let Some(v) = slider(ui, s, "bar-smoothing", "Smoothing", smooth, &SliderSpec::new(0.0, 100.0), pct(smooth), "How much the line is smoothed out. More makes calmer curves.") {
                    super::apply_brush(cx.store, Box::new(move |b| t::set_smoothing(b, v)));
                }
            }
            SelNumbers => {
                let Some((state, cmds)) = self.numbers.clone() else { return false };
                let picked = to_show(ui, &state);
                let dpi = fl_doc::edit_ops::clean_dpi(cx.store.borrow().doc().get("dpi").and_then(Value::as_f64));
                let scale = Scale::new(&picked, &cx.shell.prefs.units, dpi);
                let wide = if scale.suffix().is_empty() { 54.0 } else { 76.0 };
                let rect = picked.rect();
                for (i, f) in Side::ALL.into_iter().enumerate() {
                    if i > 0 {
                        ui.add_space(if i == 3 { 2.0 } else { 10.0 });
                    }
                    // Between width and height: whether one takes the other along.
                    if i == 3 {
                        let on = state.keep.get();
                        let (r, resp) = ui.allocate_exact_size(vec2(24.0, ROW_H), Sense::click());
                        crate::app::shell::pointer::hand(&resp);
                        if resp.hovered() {
                            ui.painter().rect_filled(egui::Rect::from_center_size(r.center(), vec2(24.0, 24.0)), s.look.metrics().radius_small, s.pal.hover_bg);
                        }
                        cx.shell.icons_mut().paint_at(ui, if on { "link" } else { "unlink" }, r.center(), 15.0, if on { s.pal.text } else { s.pal.muted });
                        let words = if on { "Keeps the proportions: width and height change together. Click to change one at a time." } else { "Width and height change one at a time. Click to keep the proportions." };
                        if resp.tip_full("Keep proportions", Some(words), &[]).clicked() {
                            state.keep.set(!on);
                        }
                        ui.add_space(2.0);
                    }
                    let g = layout(ui.painter(), f.letter(), font(s.look, 700, s.look.metrics().fs_small), s.pal.muted);
                    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 5.0 + wide, ROW_H), Sense::hover());
                    ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
                    let boxr = Rect::from_min_max(pos2(r.left() + g.size().x + 5.0, r.center().y - 14.0), pos2(r.right(), r.center().y + 14.0));
                    match rect {
                        Some(b) => {
                            resp.tip_full(f.label(), Some(f.tip()), &[]);
                            let id = egui::Id::unique(("bar-num", f.label()));
                            hold(ui, id, &state);
                            if let Some(o) = num_field(ui, s, id, &scale.short(f.of(&b)), scale.suffix(), boxr, scale.step(), false) {
                                cmds.borrow_mut().push(ToolCmd::Edit(aimed(&state, o, EditCmd::Number(f.change(scale.px(o), state.keep.get())))));
                            }
                        }
                        // Nothing to say yet: the boxes stay put, so the bar doesn't jump about, and say what would fill them.
                        None => {
                            ui.painter().rect_stroke(boxr, s.look.metrics().radius_small, Stroke::new(1.0, s.pal.line_soft), StrokeKind::Inside);
                            resp.tip_full(f.label(), Some("Select something first, and you can type this."), &[]);
                        }
                    }
                }
            }
            SelHandles => {
                let on = crate::app::draw::sel_xf::is_on(self.choices.current_choice(crate::app::draw::sel_xf::HANDLES_CHOICE).as_deref());
                if inline::toggle(ui, s, "bar-select-handles", "Transform handles", on, "Show the Transform handles round what you picked: drag a corner to stretch, a side to squash (Ctrl slants), the round knob to turn. Enter keeps the change, Escape puts it back.") {
                    self.choices.set_choice(crate::app::draw::sel_xf::HANDLES_CHOICE, Some(if on { "off" } else { "on" }));
                }
            }
            SelAutoLayer => {
                let on = crate::app::draw::sel_xf::is_on(self.choices.current_choice(crate::app::draw::sel_xf::AUTO_LAYER_CHOICE).as_deref());
                if inline::toggle(ui, s, "bar-select-auto-layer", "Any layer", on, "On: a click picks whatever you can see under the pointer, on any layer, and the layer list follows. Off: it only picks from the layer you are on.") {
                    self.choices.set_choice(crate::app::draw::sel_xf::AUTO_LAYER_CHOICE, Some(if on { "off" } else { "on" }));
                }
            }
            HoldTidy => {
                let on = self.choices.remembered_choice(crate::app::draw::quick::TIDY_CHOICE).as_deref() == Some("on");
                if inline::toggle(ui, s, "bar-hold-tidy", "Hold to tidy", on, "Keep the pen still at the end of a line and it becomes a clean line, circle, box or triangle. Undo gives your line back.") {
                    self.choices.set_choice(crate::app::draw::quick::TIDY_CHOICE, Some(if on { "off" } else { "on" }));
                }
            }
            Mirror => {
                use crate::app::draw::mirror::Mode;
                let now = self.state.borrow().mirror.mode;
                let ways = [Mode::Off, Mode::Across, Mode::Down, Mode::Both];
                let at = ways.iter().position(|m| *m == now).unwrap_or(0);
                if let Some(i) = inline::choice(ui, s, "bar-mirror", "Mirror", &["Off", "Left-right", "Up-down", "Both"], at, "Draws the other side as you draw. Where the mirror lines stand is under More.") {
                    self.state.borrow_mut().set_mirror(|m| m.mode = ways[i]);
                }
            }
            // ------------------------------------------------------------ pixel layers
            PxSize => {
                let size = self.state.borrow().pixel.brush_size;
                let (gw, gh) = (grid.0 * self.ps, grid.1 * self.ps);
                let spec = SliderSpec::new(1.0, t::brush_range(gw, gh, 1.0).max).curved(t::brush_range(gw, gh, 1.0).typed_max).step(1.0);
                if let Some(v) = slider(ui, s, "bar-px-size", "Size", size, &spec, px_words(size), "How many pixels wide the tool is. Click the number to type one.") {
                    let v = t::typed_size(v, true).round().max(1.0);
                    self.state.borrow_mut().set_pixel(|p| p.brush_size = v);
                }
            }
            PxPerfect => {
                let perfect = self.state.borrow().pixel.perfect;
                if inline::toggle(ui, s, "bar-px-perfect", "Pixel perfect", perfect, "Tidies the corners of hand-drawn lines so they stay one pixel thick (no doubled L-shaped corners).") {
                    self.state.borrow_mut().set_pixel(|p| p.perfect = !perfect);
                }
            }
            PxTip => {
                use crate::app::controls::inline::TipGlyph;
                use fl_pixel::px::BrushShape;
                let at = usize::from(self.state.borrow().pixel.brush_shape == BrushShape::Round);
                let words = ["Square: a full block of pixels", "Round: a bigger size loses its corners"];
                if let Some(i) = inline::glyph_choice(ui, s, "bar-px-tip", "Tip", &[TipGlyph::Square, TipGlyph::Round], &words, at, "The shape of the pencil's point.") {
                    self.state.borrow_mut().set_pixel(|p| p.brush_shape = if i == 1 { BrushShape::Round } else { BrushShape::Square });
                }
            }
            PxTextFont | PxTextSize | PxTextBold | PxTextSpacing | PxTextLineGap | PxTextAlign => {
                use crate::app::controls::font_picker::font_picker_live;
                use crate::app::draw::pixel_text::{font_choices, set_style};
                use crate::app::draw::text_look::{set_pixel_look, shown_style};
                use super::text_ui::{pixel_font, pixel_font_now, MIXED};
                use fl_text::parts::Look;
                use fl_text::pixel::{PixelAlign, MAX_LINE_GAP, SLIDER_SCALE, MAX_SIZE, MAX_SPACING, MIN_LINE_GAP, MIN_SCALE, MIN_SIZE};
                let (t, mixed) = shown_style();
                match item {
                    PxTextFont => {
                        let (r, _) = ui.allocate_exact_size(vec2(220.0, ROW_H), Sense::hover());
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
                        pixel_font(font_picker_live(&mut child, s, "bar-pxt-font", 220.0, &pixel_font_now(&t, mixed), || font_choices(&t.font)));
                    }
                    PxTextSize if !t.font.is_builtin() => {
                        let shown = if mixed.size { MIXED.to_string() } else { format!("{} px", t.size) };
                        if let Some(v) = slider(ui, s, "bar-pxt-px", "Size", t.size as f64, &SliderSpec::new(MIN_SIZE as f64, MAX_SIZE as f64).step(1.0), shown, "How tall the font is, in pixels (its font size). A pixel font looks its crispest at the size it was drawn for.") {
                            set_pixel_look(Look { size: Some(v.round()), ..Default::default() });
                        }
                    }
                    PxTextSize => {
                        let shown = if mixed.size { MIXED.to_string() } else if t.scale == 1 { "Normal".to_string() } else { format!("{} times", t.scale) };
                        if let Some(v) = slider(ui, s, "bar-pxt-size", "Size", t.scale as f64, &SliderSpec::new(MIN_SCALE as f64, (t.scale.max(SLIDER_SCALE)) as f64).step(1.0), shown, "How many times bigger the letters are drawn, every pixel made a bigger square.") {
                            set_pixel_look(Look { scale: Some(v.round()), ..Default::default() });
                        }
                    }
                    PxTextBold => {
                        if inline::toggle(ui, s, "bar-pxt-bold", "Bold", t.bold, "Thicker letters.") {
                            set_pixel_look(Look { bold: Some(!t.bold), ..Default::default() });
                        }
                    }
                    PxTextSpacing => {
                        let shown = format!("{} px", t.spacing);
                        if let Some(v) = slider(ui, s, "bar-pxt-spacing", "Letters", t.spacing as f64, &SliderSpec::new(0.0, MAX_SPACING as f64).step(1.0), shown, "Extra pixels between the letters (letter spacing).") {
                            set_style(|s| s.spacing = v.round() as i64);
                        }
                    }
                    PxTextLineGap => {
                        let shown = format!("{:+}", t.line_gap);
                        if let Some(v) = slider(ui, s, "bar-pxt-linegap", "Lines", t.line_gap as f64, &SliderSpec::new(MIN_LINE_GAP as f64, MAX_LINE_GAP as f64).step(1.0), shown, "Rows of pixels added between lines, or taken away (line spacing).") {
                            set_style(|s| s.line_gap = v.round() as i64);
                        }
                    }
                    _ => {
                        let at = match t.align {
                            PixelAlign::Left => 0,
                            PixelAlign::Center => 1,
                            PixelAlign::Right => 2,
                        };
                        if let Some(i) = inline::choice(ui, s, "bar-pxt-align", "Line up", &["Left", "Middle", "Right"], at, "Which side the lines of words line up to.") {
                            set_style(|s| s.align = [PixelAlign::Left, PixelAlign::Center, PixelAlign::Right][i]);
                        }
                    }
                }
            }
            PxEraserSize => {
                let size = self.state.borrow().pixel.eraser_size;
                if let Some(v) = slider(ui, s, "bar-px-eraser", "Size", size, &SliderSpec::new(1.0, 24.0 * self.ps), px_words(size), "How many pixels wide the eraser is.") {
                    self.state.borrow_mut().set_pixel(|p| p.eraser_size = v.round());
                }
            }
            PxSpraySize => {
                let size = self.state.borrow().pixel.spray_size;
                if let Some(v) = slider(ui, s, "bar-px-spray", "Size", size, &SliderSpec::new(2.0, 32.0 * self.ps), format!("{} across", fmt(size)), "How many pixels across the spray is.") {
                    self.state.borrow_mut().set_pixel(|p| p.spray_size = v.round());
                }
            }
            PxDitherSize => {
                let size = self.state.borrow().pixel.dither_size;
                if let Some(v) = slider(ui, s, "bar-px-dither", "Size", size, &SliderSpec::new(1.0, 32.0 * self.ps), px_words(size), "How many pixels wide the dither brush is. The pattern is under More.") {
                    self.state.borrow_mut().set_pixel(|p| p.dither_size = v.round());
                }
            }
            PxShadeWay => {
                let lighter = self.state.borrow().pixel.shade_lighter;
                if let Some(i) = inline::choice(ui, s, "bar-px-shade", "Each pass", &["Lighter", "Darker"], usize::from(!lighter), "Shading moves each pixel one step along its colour ramp. Go over it again to go further.") {
                    self.state.borrow_mut().set_pixel(|p| p.shade_lighter = i == 0);
                }
            }
            PxBrushSize => {
                let plain = tool == "brush";
                let max = if plain { t::brush_range(grid.0 * self.ps, grid.1 * self.ps, 1.0).max.min(300.0 * self.ps) } else { 120.0 * self.ps };
                let size = self.state.borrow().brush.get("size").and_then(Value::as_f64).unwrap_or(6.0);
                if let Some(v) = slider(ui, s, "bar-px-brush-size", "Size", size, &SliderSpec::new(1.0, max).curved(300.0), format!("{}px", fmt(size)), "How wide the brush is, in pixels.") {
                    self.state.borrow_mut().set_brush_fields(&[("size", json!(v.round()))]);
                }
            }
            PxSpacing => {
                use fl_dab::spec::SPACING_RANGE;
                let sp = (self.state.borrow().brush.get("spacing").and_then(Value::as_f64).unwrap_or(0.25) * 100.0).round();
                let hi = (SPACING_RANGE.1 * 100.0).round();
                if let Some(v) = slider(ui, s, "bar-px-spacing", "Spacing", sp, &SliderSpec::new((SPACING_RANGE.0 * 100.0).round(), hi).curved(hi), pct(sp), "Low is a smooth line, 100% puts dabs side by side, more leaves gaps.") {
                    self.state.borrow_mut().set_brush_fields(&[("spacing", json!(v.round() / 100.0))]);
                }
            }
            PxEdges => {
                let sharp = self.state.borrow().brush.get("aliased").and_then(Value::as_bool).unwrap_or(false);
                if let Some(i) = inline::choice(ui, s, "bar-px-edges", "Edges", &["Sharp pixels", "Smooth"], usize::from(!sharp), "Sharp pixels are all or nothing, the way pixel art is drawn. Smooth fades the edge with see-through pixels.") {
                    self.state.borrow_mut().set_brush_fields(&[("aliased", json!(i == 0))]);
                }
            }
            PxHardness => {
                let b = self.state.borrow().brush.clone();
                if b.get("tip").and_then(Value::as_str) == Some("picture") {
                    return false;
                }
                let hard = (b.get("hardness").and_then(Value::as_f64).unwrap_or(1.0) * 100.0).round();
                let shown = if hard == 0.0 { "Soft".to_string() } else if hard == 100.0 { "Hard".to_string() } else { pct(hard) };
                if let Some(v) = slider(ui, s, "bar-px-hardness", "Hardness", hard, &SliderSpec::new(0.0, 100.0), shown, "How much of the brush is solid before it fades.") {
                    self.state.borrow_mut().set_brush_fields(&[("hardness", json!(v.round() / 100.0))]);
                }
            }
            PxFlow | PxOpacity => {
                use fl_dab::spec::FLOW_RANGE;
                let (key, label, tip) = if item == PxFlow { ("flow", "Flow", "How much paint one dab lays down. Low flow is see-through and builds up as dabs overlap.") } else { ("opacity", "Opacity", "The most paint any pixel can get in one stroke.") };
                let v0 = (self.state.borrow().brush.get(key).and_then(Value::as_f64).unwrap_or(1.0) * 100.0).round();
                if let Some(v) = slider(ui, s, &format!("bar-px-{key}"), label, v0, &SliderSpec::new((FLOW_RANGE.0 * 100.0).round(), 100.0), pct(v0), tip) {
                    self.state.borrow_mut().set_brush_fields(&[(key, json!(v.round() / 100.0))]);
                }
            }
            PxFilled => {
                let (wells, filled) = {
                    let st = self.state.borrow();
                    (st.pixel.paint_wells, st.pixel.shape_filled)
                };
                if !wells || tool == "line" {
                    return false;
                }
                if inline::toggle(ui, s, "bar-px-filled", "Filled", filled, "Fills the inside of the shape with Paint too. Off draws just the outline.") {
                    self.state.borrow_mut().set_pixel(|p| p.shape_filled = !filled);
                }
            }
            PxThick => {
                let (wells, thick) = {
                    let st = self.state.borrow();
                    (st.pixel.paint_wells, st.pixel.thick_outlines)
                };
                if !(tool == "line" || cx.store.borrow().ui().stroke_on || wells) {
                    return false;
                }
                if inline::toggle(ui, s, "bar-px-thick", "Thicker outline", thick, "Gives the outline more than one pixel. Also in Preferences.") {
                    self.state.borrow_mut().set_pixel(|p| p.thick_outlines = !thick);
                }
            }
            PxOutline => {
                let (wells, thick, width) = {
                    let st = self.state.borrow();
                    (st.pixel.paint_wells, st.pixel.thick_outlines, st.pixel.outline_width)
                };
                if !thick || !(tool == "line" || cx.store.borrow().ui().stroke_on || wells) {
                    return false;
                }
                if let Some(v) = slider(ui, s, "bar-px-outline", "Thickness", width, &SliderSpec::new(1.0, 16.0), px_words(width), "How many pixels thick the outline is.") {
                    self.state.borrow_mut().set_pixel(|p| p.outline_width = v.round());
                }
            }
            PxSelectOp => {
                use fl_pixel::mask::SelectOp;
                let o = self.state.borrow().select;
                let ops = [SelectOp::Replace, SelectOp::Add, SelectOp::Subtract];
                let now = ops.iter().position(|v| *v == o.op).unwrap_or(0);
                if let Some(i) = inline::choice(ui, s, "bar-px-select-op", "Mode", &["New", "Add", "Remove"], now, "New replaces the old pick. Add is the same as holding Shift, Remove the same as holding Alt.") {
                    self.state.borrow_mut().set_select(|x| x.op = ops[i]);
                }
            }
            PxMatch => {
                let o = self.state.borrow().select;
                let shown = if o.tolerance == 0.0 { "Exact".to_string() } else { pct(o.tolerance) };
                if let Some(v) = slider(ui, s, "bar-px-match", "How alike", o.tolerance, &SliderSpec::new(0.0, 100.0), shown, "How alike a colour has to be to get picked too. Exact picks only the very same colour.") {
                    self.state.borrow_mut().set_select(|x| x.tolerance = v.round());
                }
            }
            PxTouching => {
                let o = self.state.borrow().select;
                if inline::toggle(ui, s, "bar-px-touching", "Only touching", o.contiguous, "On: just the patch you clicked. Off: that colour everywhere on the drawing.") {
                    self.state.borrow_mut().set_select(|x| x.contiguous = !o.contiguous);
                }
            }
            // ------------------------------------------------------------ soft paint, chalk, retouch
            SoftSize | SoftHardness | SoftFlow | SoftBuilds => {
                let Some(k) = fl_media::soft::SoftKind::of(tool) else { return false };
                let o = self.state.borrow().soft.tool(k);
                match item {
                    SoftSize => {
                        if let Some(v) = slider(ui, s, &format!("bar-soft-size-{}", k.id()), "Size", o.size, &SliderSpec::new(fl_media::settings::SOFT_SIZE.0, fl_media::settings::SOFT_SIZE.1).curved(fl_media::settings::SOFT_SIZE.1), px_words(o.size), "How many pixels across the brush is.") {
                            self.state.borrow_mut().set_soft(|t| t.set_tool(k, |o| o.size = v.round()));
                        }
                    }
                    SoftHardness => {
                        if k == fl_media::soft::SoftKind::Smudge {
                            return false;
                        }
                        let p = (o.hardness * 100.0).round();
                        if let Some(v) = slider(ui, s, &format!("bar-soft-hardness-{}", k.id()), "Hardness", p, &SliderSpec::new(0.0, 100.0), super::media::hardness_words(p as u32, false), "How much of the brush is solid before it starts to fade. Low is soft and airy, high is firm with a thin fade.") {
                            self.state.borrow_mut().set_soft(|t| t.set_tool(k, |o| o.hardness = v / 100.0));
                        }
                    }
                    SoftFlow => {
                        let (label, hint) = super::media::flow_words(k);
                        let p = (o.flow * 100.0).round();
                        if let Some(v) = slider(ui, s, &format!("bar-soft-flow-{}", k.id()), label, p, &SliderSpec::new((fl_media::settings::FLOW_RANGE.0 * 100.0).round(), 100.0), pct(p), hint) {
                            self.state.borrow_mut().set_soft(|t| t.set_tool(k, |o| o.flow = v / 100.0));
                        }
                    }
                    _ => {
                        if k != fl_media::soft::SoftKind::Airbrush {
                            return false;
                        }
                        let hold = self.state.borrow().soft.hold_builds;
                        if inline::toggle(ui, s, "bar-soft-builds", "Builds up", hold, "Keep the pen or mouse down in one place and the colour gets denser, like a real airbrush.") {
                            self.state.borrow_mut().set_soft(|t| t.hold_builds = !hold);
                        }
                    }
                }
            }
            DryMedium | DrySize | DryPress | DryEdge => {
                use fl_media::dry::MEDIA;
                let medium = self.state.borrow().dry.medium;
                let o = self.state.borrow().dry.tool(medium);
                match item {
                    DryMedium => {
                        let labels: Vec<&str> = MEDIA.iter().map(|m| m.label).collect();
                        let at = MEDIA.iter().position(|m| m.id == medium).unwrap_or(0);
                        if let Some(i) = pick_list(ui, "bar-dry-medium", 150.0, &labels, at) {
                            let id = MEDIA[i].id;
                            self.state.borrow_mut().set_dry(|d| d.medium = id);
                        }
                    }
                    DrySize => {
                        let spec = SliderSpec::new(fl_media::settings::DRY_SIZE.0, fl_media::settings::DRY_SIZE.1).curved(fl_media::settings::DRY_SIZE.1);
                        if let Some(v) = slider(ui, s, "bar-dry-size", "Size", o.size, &spec, px_words(o.size), "How many pixels across the stick is.") {
                            self.state.borrow_mut().set_dry(|d| d.set_tool(medium, |o| o.size = v.round()));
                        }
                    }
                    DryPress => {
                        let p = (o.press * 100.0).round();
                        if let Some(v) = slider(ui, s, "bar-dry-press", "Pressure", p, &SliderSpec::new((fl_media::settings::PRESS_RANGE.0 * 100.0).round(), 100.0), pct(p), "Light pressure only catches the high points of the paper. Hard pressure fills the dips in too.") {
                            self.state.borrow_mut().set_dry(|d| d.set_tool(medium, |o| o.press = v / 100.0));
                        }
                    }
                    _ => {
                        let p = (o.hardness * 100.0).round();
                        if let Some(v) = slider(ui, s, "bar-dry-edge", "Edge", p, &SliderSpec::new(0.0, 100.0), super::media::hardness_words(p as u32, true), "How much of the stick is solid before it fades. Low is dusty and wide, high is firm.") {
                            self.state.borrow_mut().set_dry(|d| d.set_tool(medium, |o| o.hardness = v / 100.0));
                        }
                    }
                }
            }
            CloneSample => {
                use fl_dab::retouch::CloneSample as Sample;
                let at = usize::from(self.state.borrow().clone_stamp.sample == Sample::Visible);
                if let Some(i) = inline::choice(ui, s, "bar-clone-sample", "Copy from", &["This layer", "Everything"], at, "This layer copies only what is on the layer you paint on. Everything copies the picture as it looks, every layer together.") {
                    self.state.borrow_mut().set_clone(|c| c.sample = if i == 1 { Sample::Visible } else { Sample::Layer });
                }
            }
            CloneAlign => {
                let restart = self.choices.current_choice(crate::app::draw::dab::retouch::ALIGN_CHOICE).as_deref() == Some("restart");
                if let Some(i) = inline::choice(ui, s, "bar-clone-align", "Next stroke", &["Carries on", "Starts again"], usize::from(restart), "Carries on keeps the same gap from your hand, so the next stroke continues in step. Starts again copies the spot you chose every time.") {
                    self.choices.set_choice(crate::app::draw::dab::retouch::ALIGN_CHOICE, Some(if i == 1 { "restart" } else { "aligned" }));
                }
            }
            CloneSize | CloneHardness | CloneFlow => {
                use fl_dab::spec::{FLOW_RANGE, SIZE_RANGE, SIZE_SLIDER_MAX};
                let c = self.state.borrow().clone_stamp.clone();
                match item {
                    CloneSize => {
                        if let Some(v) = slider(ui, s, "bar-clone-size", "Size", c.size, &SliderSpec::new(SIZE_RANGE.0, 120.0).curved(SIZE_SLIDER_MAX), px_words(c.size), "How many pixels across the stamp is.") {
                            self.state.borrow_mut().set_clone(|c| c.size = v.round());
                        }
                    }
                    CloneHardness => {
                        let p = (c.hardness * 100.0).round();
                        if let Some(v) = slider(ui, s, "bar-clone-hardness", "Hardness", p, &SliderSpec::new(0.0, 100.0), pct(p), "How firm the edge of the stamp is.") {
                            self.state.borrow_mut().set_clone(|c| c.hardness = v / 100.0);
                        }
                    }
                    _ => {
                        let p = (c.flow * 100.0).round();
                        if let Some(v) = slider(ui, s, "bar-clone-flow", "Flow", p, &SliderSpec::new((FLOW_RANGE.0 * 100.0).round(), 100.0), pct(p), "Painting copies the picture from the source onto this layer. Low flow is lighter.") {
                            self.state.borrow_mut().set_clone(|c| c.flow = v / 100.0);
                        }
                    }
                }
            }
            CloneSource => {
                if self.state.borrow().clone_source.is_none() {
                    return false;
                }
                if inline::button(ui, s, "bar-clone-forget", "New source", true, "Choose a new spot to copy from. Alt-click the picture does the same.") {
                    self.state.borrow_mut().clone_forget = true;
                }
            }
            RetouchSize | RetouchHardness | RetouchAmount => {
                use fl_dab::retouch::{RetouchKind, AMOUNT_RANGE};
                use fl_dab::spec::{SIZE_RANGE, SIZE_SLIDER_MAX};
                let kind = if tool == "blur-brush" { RetouchKind::Blur } else { RetouchKind::Sharpen };
                let c = {
                    let st = self.state.borrow();
                    if kind == RetouchKind::Blur { st.blur.clone() } else { st.sharpen.clone() }
                };
                let id = |n: &str| format!("bar-{}-{n}", kind.tool());
                match item {
                    RetouchSize => {
                        if let Some(v) = slider(ui, s, &id("size"), "Size", c.brush.size, &SliderSpec::new(SIZE_RANGE.0, 120.0).curved(SIZE_SLIDER_MAX), px_words(c.brush.size), "How many pixels across the brush is.") {
                            self.state.borrow_mut().set_amount(kind, |c| c.brush.size = v.round());
                        }
                    }
                    RetouchHardness => {
                        let p = (c.brush.hardness * 100.0).round();
                        if let Some(v) = slider(ui, s, &id("hardness"), "Hardness", p, &SliderSpec::new(0.0, 100.0), pct(p), "How firm the edge of the brush is.") {
                            self.state.borrow_mut().set_amount(kind, |c| c.brush.hardness = v / 100.0);
                        }
                    }
                    _ => {
                        let a = (c.amount * 100.0).round();
                        let tip = if kind == RetouchKind::Blur { "How far each pixel is spread into its neighbours. Go over a spot again to soften it more." } else { "How hard edges are pushed apart. Too much makes harsh halos, so go over a spot again instead." };
                        if let Some(v) = slider(ui, s, &id("amount"), "Amount", a, &SliderSpec::new((AMOUNT_RANGE.0 * 100.0).round(), 100.0), pct(a), tip) {
                            self.state.borrow_mut().set_amount(kind, |c| c.amount = v / 100.0);
                        }
                    }
                }
            }
            SliceShow => {
                let show = self.state.borrow().pixel.show_slices;
                if inline::toggle(ui, s, "bar-slice-show", "Show slices", show, "Draw the slices over the picture.") {
                    self.state.borrow_mut().set_pixel(|p| p.show_slices = !show);
                }
            }
            // ------------------------------------------------------------ record, notes, marks, builder, points
            RecordDetail => {
                let detail = self.state.borrow().settings.record_detail;
                if let Some(v) = slider(ui, s, "bar-record-detail", "Detail", detail, &SliderSpec::new(0.0, 1.0).step(0.01), format!("{}%", (detail * 100.0).round()), "Low gives a few smooth keys. High follows your hand closely, up to a key on every frame.") {
                    self.state.borrow_mut().set_settings(|t| t.record_detail = v);
                }
            }
            RecordKeep => {
                let path = self.state.borrow().settings.record_keep == "path";
                if let Some(i) = inline::choice(ui, s, "bar-record-keep", "Keep it as", &["Keys", "One path"], usize::from(path), "Keys puts a key where you moved. One path keeps the whole move as a single line to follow.") {
                    self.state.borrow_mut().set_settings(|t| t.record_keep = if i == 1 { "path".into() } else { "keys".into() });
                }
            }
            RecordFace => {
                let (path, face) = {
                    let st = self.state.borrow();
                    (st.settings.record_keep == "path", st.settings.record_face)
                };
                if !path {
                    return false;
                }
                if inline::toggle(ui, s, "bar-record-face", "Face the way it goes", face, "Turns the shape to point along the path.") {
                    self.state.borrow_mut().set_settings(|t| t.record_face = !face);
                }
            }
            NotesPin => {
                let now = self.choices.current_choice("notes.pin").unwrap_or_else(|| "frame".into());
                let list = ["frame", "page", "layer"];
                if let Some(i) = inline::choice(ui, s, "bar-notes-pin", "New notes belong to", &["The frame", "The page", "The layer"], list.iter().position(|w| *w == now).unwrap_or(0), "Where a new note is pinned: to this frame only, to the whole page, or to the layer.") {
                    self.choices.set_choice("notes.pin", Some(list[i]));
                }
            }
            MarksShape | MarksThickness | MarksPin | MarksShow => {
                use super::marks_ui::{PINS, SHAPES};
                let Some(pen) = self.marks.clone() else { return false };
                let (shape, mw, show) = {
                    let p = pen.borrow();
                    (p.shape.clone(), p.w, p.show)
                };
                match item {
                    MarksShape => {
                        let names: Vec<&str> = SHAPES.iter().map(|x| x.1).collect();
                        if let Some(i) = inline::choice(ui, s, "bar-marks-shape", "Draw", &names, SHAPES.iter().position(|x| x.0 == shape).unwrap_or(0), "What a drag makes. Hold Shift for a straight arrow or a true circle.") {
                            crate::app::marks::change(&pen, |m| m.shape = SHAPES[i].0.to_string());
                        }
                    }
                    MarksThickness => {
                        if let Some(v) = slider(ui, s, "bar-marks-thickness", "Thickness", mw, &SliderSpec::new(fl_doc::marks::MIN_W, fl_doc::marks::MAX_W).step(1.0), format!("{} px", mw as i64), "How thick the mark is. The pen colour is in More.") {
                            crate::app::marks::change(&pen, |m| m.w = v.round());
                        }
                    }
                    MarksPin => {
                        let pin = self.choices.current_choice(crate::app::marks::PIN_CHOICE).unwrap_or_else(|| "frame".into());
                        let pins: Vec<&str> = PINS.iter().map(|x| x.1).collect();
                        if let Some(i) = inline::choice(ui, s, "bar-marks-pin", "Belongs to", &pins, PINS.iter().position(|x| x.0 == pin).unwrap_or(0), "Where a new mark is pinned: to this frame, the page or the layer.") {
                            self.choices.set_choice(crate::app::marks::PIN_CHOICE, Some(PINS[i].0));
                        }
                    }
                    _ => {
                        if inline::toggle(ui, s, "bar-marks-show", "Show marks", show, "Shows or hides every mark on the page.") {
                            crate::app::marks::change(&pen, |m| m.show = !show);
                        }
                    }
                }
            }
            BuilderMode => {
                let join = self.state.borrow().gest_info.build_join;
                if let Some(i) = inline::choice(ui, s, "bar-builder-mode", "Dragging across", &["Joins them", "Takes them away"], if join { 0 } else { 1 }, "Drag across the bits you want as one shape, or the bits you want to take away.") {
                    self.state.borrow_mut().gest_acts.push(GAct::BuildJoin(i == 0));
                }
            }
            BuilderLook => {
                let now = self.choices.current_choice("shapes.buildLook").unwrap_or_else(|| "dragged".into());
                if let Some(i) = inline::choice(ui, s, "bar-builder-look", "Joined shape wears", &["Where you began", "Bottom shape"], usize::from(now == "bottom"), "Which colour and line the joined shape takes.") {
                    self.choices.set_choice("shapes.buildLook", Some(if i == 1 { "bottom" } else { "dragged" }));
                }
            }
            PointsSmooth => {
                let point = self.state.borrow().gest_info.point;
                let (smooth, _) = point.unwrap_or((false, false));
                if inline::button(ui, s, "bar-points-smooth", if smooth { "Make corner" } else { "Make smooth" }, point.is_some(), "Click a point first. Smooth points curve through, corner points turn sharply.") {
                    self.state.borrow_mut().gest_acts.push(GAct::PointsSmooth);
                }
            }
            PointsDelete => {
                let can = self.state.borrow().gest_info.point.map(|p| p.1).unwrap_or(false);
                if inline::button(ui, s, "bar-points-delete", "Delete point", can, "Takes the picked point away. Delete does the same.") {
                    self.state.borrow_mut().gest_acts.push(GAct::PointsDelete);
                }
            }
            WidthDelete => {
                let picked = self.state.borrow().gest_info.stops.map(|x| x.1).unwrap_or(false);
                if inline::button(ui, s, "bar-width-delete", "Delete point", picked, "Takes the picked width point away.") {
                    self.state.borrow_mut().gest_acts.push(GAct::WidthDelete);
                }
            }
            WidthEven => {
                let stops = self.state.borrow().gest_info.stops;
                if inline::button(ui, s, "bar-width-even", "Make even", stops.is_some_and(|x| x.0 > 0), "Takes the fat and thin out of the line, so it is one width again.") {
                    self.state.borrow_mut().gest_acts.push(GAct::WidthEven);
                }
            }
            // ------------------------------------------------------------ rig
            BoneTool => {
                let on = ["bone", "bone-edit", "bone-remove"].iter().position(|t| *t == tool).unwrap_or(0);
                if let Some(i) = inline::choice(ui, s, "bar-bone-tool", "Bone tool", &["Add", "Edit", "Remove"], on, "Add draws new bones, Edit moves them and renames them, Remove takes them away.") {
                    let t = ["bone", "bone-edit", "bone-remove"][i];
                    cx.store.borrow_mut().set_ui(fl_doc::store::UiPatch { tool: Some(t.to_string()), ..Default::default() });
                }
            }
            RigGrab | RigRemoveHow | RigStretch | RigBrushMode | RigBrushSize | RigBrushStrength => {
                let Some(acts) = self.rig.clone() else { return false };
                return self.bar_rig(ui, cx, s, item, &acts);
            }
            // ------------------------------------------------------------ tiles
            TileAuto => {
                use crate::app::draw::tile::AUTO_EDGES;
                let has = fl_doc::tiles::terrain::has_terrain_tiles(cx.store.borrow().doc().get("tileset"));
                if !has {
                    return false;
                }
                let auto = cx.shell.prefs_win.choices.current_choice(AUTO_EDGES).as_deref() == Some("on");
                if inline::toggle(ui, s, "bar-tile-auto", "Auto edges", auto, "Picks the edge and corner tiles for you as you paint.") {
                    cx.shell.request("tiles.autoEdges");
                }
            }
            _ => return false,
        }
        true
    }

    /// The rig tools' items.
    fn bar_rig(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, item: Item, acts: &std::rc::Rc<crate::app::rig::actions::Acts>) -> bool {
        use fl_doc::rig_tool::PoseGrab;
        use fl_doc::rig_weights::BrushMode;
        match item {
            Item::RigGrab => {
                let on = match acts.tools.borrow().ui.grab {
                    PoseGrab::Turn => 0,
                    PoseGrab::Stretch => 1,
                    PoseGrab::Pin => 2,
                };
                if let Some(i) = inline::choice(ui, s, "bar-rig-grab", "Dragging a bone", &["Turns", "Stretches", "Pins"], on, "Turn and pull moves the bone and the chain. Stretch makes it longer or shorter. Pin plants it so it stays put.") {
                    acts.tools.borrow_mut().ui.grab = [PoseGrab::Turn, PoseGrab::Stretch, PoseGrab::Pin][i];
                }
            }
            Item::RigRemoveHow => {
                let on = usize::from(acts.choices.current_choice("rig.removeBone").as_deref() == Some("branch"));
                if let Some(i) = inline::choice(ui, s, "bar-rig-remove", "Bones hanging from it", &["Keep them", "Remove too"], on, "What happens to the bones that hang from the one you remove.") {
                    acts.choices.set_choice("rig.removeBone", Some(if i == 1 { "branch" } else { "keep" }));
                }
            }
            Item::RigStretch => {
                let Some(cur) = acts.frame_bone_stretch() else { return false };
                let pct = (cur * 100.0).round();
                if let Some(v) = slider(ui, s, "bar-rig-stretch", "Stretch", pct, &SliderSpec::new(fl_doc::rig::STRETCH_MIN * 100.0, fl_doc::rig::STRETCH_MAX * 100.0).step(1.0), format!("{pct}%"), "How long the picked bone is on this frame. 100% is as drawn. Bones hanging from it stretch along.") {
                    acts.set_stretch_picked(v / 100.0);
                }
            }
            _ => {
                let has_target = {
                    let st = cx.store.borrow();
                    fl_doc::rig_ops::paint_target(st.doc(), st.ui().active_layer_id.as_deref()).is_some()
                };
                if !has_target {
                    return false;
                }
                let b = acts.tools.borrow().weights.brush;
                match item {
                    Item::RigBrushMode => {
                        let on = match b.mode {
                            BrushMode::More => 0,
                            BrushMode::Less => 1,
                            BrushMode::Smooth => 2,
                        };
                        if let Some(i) = inline::choice(ui, s, "bar-rig-brush", "Brush", &["More", "Less", "Smooth"], on, "More makes the part follow the bone, Less takes that away, Smooth blends it.") {
                            acts.tools.borrow_mut().set_brush(Some([BrushMode::More, BrushMode::Less, BrushMode::Smooth][i]), None, None);
                        }
                    }
                    Item::RigBrushSize => {
                        if let Some(v) = slider(ui, s, "bar-rig-size", "Size", b.size.round(), &SliderSpec::new(2.0, 200.0).step(1.0), format!("{} px", b.size.round()), "How wide the brush is.") {
                            acts.tools.borrow_mut().set_brush(None, Some(v), None);
                        }
                    }
                    _ => {
                        let p = (b.strength * 100.0).round();
                        if let Some(v) = slider(ui, s, "bar-rig-strength", "Strength", p, &SliderSpec::new(2.0, 100.0).step(1.0), format!("{p}%"), "How much each stroke changes.") {
                            acts.tools.borrow_mut().set_brush(None, None, Some(v / 100.0));
                        }
                    }
                }
            }
        }
        true
    }
}

//! The options of the shape tools (`src/tools/options/ShapeOptions.tsx`, `PolyStarOptions.tsx`, `LineStyleOptions.tsx`), the paint bucket
//! (`src/tools/fill-options.ts`) and the eyedropper (`EyedropperOptions.tsx`), reading and writing the fields today's do: the tool settings
//! (`shapeStroke`, `cornerRadius`, `polygonSides`, `starPoints`, `starInner`, `lineDash`, `lineWidth`, `arrowStart`, `arrowEnd`,
//! `pickActiveLayerOnly`) and the bucket's options. The fill and outline boxes and the kinds of paint are in the Colours panel here, where
//! today's repeat them in each tool's options. Dashes, arrows and width also restyle the picked shapes (today's
//! `styleSelected`, `draw/restyle.rs`). Left for later: the plane a shape lies on (perspective guides) and mirror drawing.

use super::{fmt, GAP};
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::PanelCx;
use crate::app::draw::bucket::Gap;
use crate::app::draw::commands::{merge_layer, set_draw_mode};
use crate::app::draw::restyle::StyleReq;
use egui::Ui;
use fl_doc::tool_options as t;

const DASHES: [(&str, &str); 4] = [("solid", "Solid"), ("dashed", "Dashed"), ("dotted", "Dotted"), ("dashdot", "Dash dot")];
const HEADS: [(&str, &str); 5] = [("none", "None"), ("triangle", "Triangle"), ("open", "Open"), ("dot", "Dot"), ("bar", "Bar")];
const WIDTHS: [(&str, &str); 6] = [
    ("even", "Even"),
    ("swell", "Fat in the middle"),
    ("pinch", "Thin in the middle"),
    ("taper", "Tapers to a point"),
    ("taperStart", "Starts at a point"),
    ("brush", "Pointed at both ends"),
];
const GAPS: [(Gap, &str, &str); 4] = [
    (Gap::None, "None", "Only fill areas whose lines really meet"),
    (Gap::Small, "Small", "Close gaps about as wide as a pencil line"),
    (Gap::Medium, "Medium", "Close gaps a few lines wide"),
    (Gap::Large, "Large", "Close big gaps. Tiny shapes may merge with their neighbours"),
];

fn at(list: &[(&str, &str)], word: &str) -> usize {
    list.iter().position(|(w, _)| *w == word).unwrap_or(0)
}

fn labels<'a>(list: &[(&'a str, &'a str)]) -> Vec<&'a str> {
    list.iter().map(|(_, l)| *l).collect()
}

impl super::ToolOptionsPanel {
    /// "Merge shapes together" at the top of every vector drawing tool's options: the layer's drawing mode, one undo step (`setLayerDrawMode`).
    fn merge_switch(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
        let Some((id, _, merge)) = merge_layer(&cx.store.borrow()) else { return };
        if controls::toggle(ui, s, "tool-merge-shapes", "Merge shapes together", merge, true) {
            set_draw_mode(&mut cx.store.borrow_mut(), &id, !merge);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, if merge { "On: shapes join their own colour and cut other colours, like paint (merge drawing). Ctrl+G keeps a shape apart." } else { "Off: each shape stays on its own, so you can move it later (object drawing)." });
        ui.add_space(GAP);
    }

    /// Rectangle, ellipse, line, polygon and star.
    pub(super) fn shapes(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, w: f64, h: f64, tool: &str) {
        let (stroke_on, _) = {
            let st = cx.store.borrow();
            (st.ui().stroke_on, ())
        };
        let is_line = tool == "line" || tool == "pen";
        let (settings, range) = (self.state.borrow().settings.clone(), t::brush_range(w, h, 1.0));
        self.merge_switch(ui, cx, s);
        match tool {
            "polygon" => {
                let o = slider(ui, s, "tool-sides", "Sides", settings.polygon_sides, &SliderSpec::new(3.0, 24.0).step(1.0), &fmt(settings.polygon_sides), true);
                if let Some(v) = o.value {
                    self.state.borrow_mut().set_settings(|t| t.polygon_sides = v.round());
                }
                ui.add_space(GAP);
            }
            "star" => {
                let o = slider(ui, s, "tool-points", "Points", settings.star_points, &SliderSpec::new(3.0, 24.0).step(1.0), &fmt(settings.star_points), true);
                if let Some(v) = o.value {
                    self.state.borrow_mut().set_settings(|t| t.star_points = v.round());
                }
                ui.add_space(GAP);
                let dip = 100.0 - settings.star_inner;
                let o = slider(ui, s, "tool-dip", "Dip depth", dip, &SliderSpec::new(5.0, 90.0).step(1.0), &format!("{}%", fmt(dip)), true);
                if let Some(v) = o.value {
                    self.state.borrow_mut().set_settings(|t| t.star_inner = 100.0 - v.round());
                }
                ui.add_space(4.0);
                controls::tip(ui, s, "How far in the dips between the points go (the inner radius).");
                ui.add_space(GAP);
            }
            _ => {}
        }
        if tool == "line" || stroke_on {
            let spec = SliderSpec::new(range.min, range.max).curved(range.typed_max).step(0.5);
            let o = slider(ui, s, "tool-shape-stroke", if tool == "line" { "Thickness" } else if tool == "pen" { "Line thickness" } else { "Outline thickness" }, settings.shape_stroke, &spec, &format!("{}px", fmt(settings.shape_stroke)), true);
            if let Some(v) = o.value {
                let v = t::typed_size(v, false);
                self.state.borrow_mut().set_settings(|t| t.shape_stroke = v);
            }
            ui.add_space(GAP);
            self.line_style(ui, s, is_line);
        }
        if tool == "rect" {
            let r = settings.corner_radius;
            let o = slider(ui, s, "tool-corner", "Rounded corners", r, &SliderSpec::new(0.0, 200.0).step(1.0), &if r > 0.0 { format!("{}px", fmt(r)) } else { "Square".to_string() }, true);
            if let Some(v) = o.value {
                self.state.borrow_mut().set_settings(|t| t.corner_radius = v.round());
            }
            ui.add_space(GAP);
        }
        if !is_line {
            self.plane_options(ui, cx, s);
        }
        self.mirror_options(ui, s, w, h);
        controls::tip(ui, s, "The fill and outline colours are in the Colours panel.");
        ui.add_space(4.0);
        controls::tip(
            ui,
            s,
            &if tool == "pen" {
                "Click for a corner, drag for a curve. Click the first point to close the shape, or press Enter to finish a line. Backspace takes back a point.".to_string()
            } else if is_line {
                "Hold Shift for straight and 45 degree lines. Hold Alt to draw from the middle.".to_string()
            } else {
                format!("Hold Shift to keep it {}. Hold Alt to draw from the middle.", match tool { "ellipse" => "a circle", "polygon" => "even (all sides the same)", "star" => "even (equal arms)", _ => "square" })
            },
        );
    }

    /// "On a plane": where a rectangle or ellipse lies when the perspective guides are showing (`PlaneOption`). Shared with pixel shapes.
    pub(super) fn plane_options(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
        let points = crate::app::canvas::overlays::perspective_points(cx.store.borrow().doc()).len();
        let showing = self.view.as_ref().is_none_or(|v| v.get().perspective);
        if points == 0 || !showing {
            return;
        }
        let mut list: Vec<(&str, &str)> = vec![("auto", "Auto"), ("flat", "Flat"), ("floor", "Floor")];
        if points > 1 {
            list.push(("left", "Left wall"));
            list.push(("right", "Right wall"));
        } else {
            list.push(("wall", "Wall"));
        }
        let now = self.state.borrow().settings.perspective_plane.clone();
        let at = list.iter().position(|(w, _)| *w == now).unwrap_or(0);
        if let Some(i) = controls::choice(ui, s, "tool-plane", "On a plane", &labels(&list), at, true) {
            let word = list[i].0.to_string();
            self.state.borrow_mut().set_settings(|t| t.perspective_plane = word);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "With the perspective guides showing, boxes and circles lie on the plane they are drawn on. Auto picks the one that fits where you drag. Flat ignores the guides.");
        ui.add_space(GAP);
    }

    /// Dashes, arrow heads and a width that changes along the line, for the next shapes (`LineStyleOptions`).
    fn line_style(&mut self, ui: &mut Ui, s: Skin, arrows: bool) {
        let st = self.state.borrow().settings.clone();
        let mut req: Option<StyleReq> = None;
        controls::fold(ui, s, "tool-line-style", "Dashes, arrows and width", "Dashed and dotted lines, arrow heads, tapered lines", |ui| {
            if let Some(i) = controls::choice(ui, s, "tool-dash", "Line", &labels(&DASHES), at(&DASHES, &st.line_dash), true) {
                let w = DASHES[i].0.to_string();
                req = Some(StyleReq::Dash(w));
            }
            if arrows {
                ui.add_space(GAP);
                if let Some(i) = controls::choice(ui, s, "tool-arrow-end", "Arrow at the end", &labels(&HEADS), at(&HEADS, &st.arrow_end), true) {
                    let w = HEADS[i].0.to_string();
                    req = Some(StyleReq::Arrow { start: false, head: w });
                }
                ui.add_space(GAP);
                if let Some(i) = controls::choice(ui, s, "tool-arrow-start", "Arrow at the start", &labels(&HEADS), at(&HEADS, &st.arrow_start), true) {
                    let w = HEADS[i].0.to_string();
                    req = Some(StyleReq::Arrow { start: true, head: w });
                }
            }
            ui.add_space(GAP);
            if let Some(i) = controls::choice_rows(ui, s, "tool-width", "Width along the line", &labels(&WIDTHS), at(&WIDTHS, &st.line_width), true, 2) {
                let w = WIDTHS[i].0.to_string();
                req = Some(StyleReq::Width(w));
            }
        });
        // Kept for the next shapes, and the picked shapes get it too, as today's does.
        if let Some(r) = req {
            self.state.borrow_mut().choose_style(r);
        }
        ui.add_space(GAP);
    }

    /// The paint bucket: how big a gap in the lines still counts as closed, and where the paint goes.
    pub(super) fn bucket(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, pixel: bool) {
        if pixel {
            controls::tip(ui, s, "This layer is a pixel layer. The bucket for pixels, with its colour match, comes to the native app with the pixel work.");
            return;
        }
        let o = self.state.borrow().fill;
        self.merge_switch(ui, cx, s);
        let names: Vec<&str> = GAPS.iter().map(|g| g.1).collect();
        let now = GAPS.iter().position(|g| g.0 == o.gap).unwrap_or(1);
        if let Some(i) = controls::choice(ui, s, "tool-fill-gap", "Close gaps", &names, now, true) {
            self.state.borrow_mut().set_fill(|f| f.gap = GAPS[i].0);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, &format!("Lets you fill shapes whose lines do not quite meet. {}.", GAPS[now].2));
        ui.add_space(GAP);
        if controls::toggle(ui, s, "tool-fill-top", "Fill on top", o.on_top, true) {
            self.state.borrow_mut().set_fill(|f| f.on_top = !o.on_top);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Put the colour above your lines instead of behind them.");
        ui.add_space(GAP);
        if controls::toggle(ui, s, "tool-fill-all", "Use lines from all layers", o.all_layers, true) {
            self.state.borrow_mut().set_fill(|f| f.all_layers = !o.all_layers);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Fill areas closed in by lines on any visible layer. Handy for keeping colour on its own layer under your line art.");
    }

    /// The eyedropper: one switch.
    pub(super) fn eyedropper(&mut self, ui: &mut Ui, s: Skin) {
        let only = self.state.borrow().settings.pick_active_layer_only;
        if controls::toggle(ui, s, "tool-pick-layer", "Only the layer I'm on", only, true) {
            self.state.borrow_mut().set_settings(|t| t.pick_active_layer_only = !only);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Off picks whatever you see on the page. Hold Alt to read just the layer you are on for one click.");
        ui.add_space(GAP);
        controls::tip(ui, s, "Click to pick up a colour. Drag to keep looking.");
    }
}

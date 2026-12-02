//! The options of the pixel tools (`src/pixel/ToolOptions.tsx`, `src/dab/Options.tsx`): the pencil, the eraser, shading, the dither brush and
//! the spray, shapes and the bucket on a pixel layer, mirror drawing, and the pixel brush with its picker of starter brushes. The words are
//! today's. The values are `ToolState::pixel` (and `brush`, the brush in hand), which the window copies into the tools once a frame.

use super::{fmt, greyed_select, ToolOptionsPanel, GAP};
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::PanelCx;
use crate::app::draw::dab::starters;
use crate::app::shell::menu_ui::{self, Node};
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{layout, select_height, with_alpha};
use egui::{pos2, vec2, Color32, CornerRadius, Sense, Stroke, StrokeKind, Ui};
use fl_dab::spec::{FLOW_RANGE, ROUND_RANGE, SCATTER_RANGE, SPACING_RANGE};
use fl_doc::tool_options as t;
use fl_pixel::dither::DitherPattern;
use fl_pixel::ink::Symmetry;
use serde_json::{json, Value};

/// What the picker keeps between frames: where the button is and how its menu is open.
#[derive(Default)]
pub struct PixelUi {
    picker: Option<(egui::Rect, menu_ui::State)>,
    sample: Option<(u64, egui::TextureHandle)>,
}

fn pct(v: f64) -> String {
    format!("{}%", fmt(v))
}

fn px_words(v: f64) -> String {
    format!("{} pixel{}", fmt(v), if v == 1.0 { "" } else { "s" })
}

impl ToolOptionsPanel {
    /// The options for a pixel tool on a pixel layer. False when the tool is not one of them (the caller shows what it has).
    pub(super) fn pixel_options(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, tool: &str, grid: (f64, f64), stroke_on: bool) -> bool {
        match tool {
            "pencil" => self.pixel_pencil(ui, cx, s, grid),
            "eraser" => {
                let size = self.state.borrow().pixel.eraser_size;
                let o = slider(ui, s, "px-eraser-size", "Size", size, &SliderSpec::new(1.0, 24.0), &px_words(size), true);
                if let Some(v) = o.value {
                    self.state.borrow_mut().set_pixel(|p| p.eraser_size = v.round());
                }
                ui.add_space(4.0);
                controls::tip(ui, s, "Rubs out pixels as you drag.");
                ui.add_space(GAP);
                self.pixel_even_anchor(ui, s, size);
                self.pixel_mirror(ui, s, grid);
                ui.add_space(GAP);
                self.pen_options(ui, cx, s, "eraser", true, false, false);
            }
            "shade" => {
                let lighter = self.state.borrow().pixel.shade_lighter;
                if let Some(i) = controls::choice(ui, s, "px-shade-way", "Each pass makes it", &["Lighter", "Darker"], usize::from(!lighter), true) {
                    self.state.borrow_mut().set_pixel(|p| p.shade_lighter = i == 0);
                }
                ui.add_space(GAP);
                self.pixel_size_and_perfect(ui, s, grid);
                self.pixel_mirror(ui, s, grid);
                ui.add_space(GAP);
                self.pen_options(ui, cx, s, "shade", true, false, false);
                ui.add_space(GAP);
                controls::tip(ui, s, "Shading moves each pixel one step along its colour ramp in the Palette panel. Go over it again to go further. Pixels that aren't palette colours are left alone.");
            }
            "dither" => self.pixel_dither(ui, cx, s, grid),
            "spray" => {
                let size = self.state.borrow().pixel.spray_size;
                let o = slider(ui, s, "px-spray-size", "Size", size, &SliderSpec::new(2.0, 32.0), &format!("{} pixels across", fmt(size)), true);
                if let Some(v) = o.value {
                    self.state.borrow_mut().set_pixel(|p| p.spray_size = v.round());
                }
                ui.add_space(GAP);
                self.pixel_mirror(ui, s, grid);
                ui.add_space(4.0);
                controls::tip(ui, s, "A sprinkle of the Paint colour. Drag slowly to build it up, or quickly to keep it light.");
                ui.add_space(GAP);
                self.pen_options(ui, cx, s, "spray", true, false, true);
            }
            "jumble" => {
                let (size, strength, empty) = {
                    let o = &self.state.borrow().pixel;
                    (o.jumble_size, o.jumble_strength, o.jumble_empty)
                };
                let o = slider(ui, s, "px-jumble-size", "Size", size, &SliderSpec::new(2.0, fl_pixel::jumble::MAX_SIZE), &format!("{} pixels across", fmt(size)), true);
                if let Some(v) = o.value {
                    self.state.borrow_mut().set_pixel(|p| p.jumble_size = v.round());
                }
                ui.add_space(GAP);
                let o = slider(ui, s, "px-jumble-strength", "Strength", strength, &SliderSpec::new(1.0, 100.0), &format!("{}% of the pixels move", fmt(strength)), true);
                if let Some(v) = o.value {
                    self.state.borrow_mut().set_pixel(|p| p.jumble_strength = v.round());
                }
                ui.add_space(GAP);
                if controls::toggle(ui, s, "px-jumble-empty", "Mix in empty pixels", empty, true) {
                    self.state.borrow_mut().set_pixel(|p| p.jumble_empty = !empty);
                }
                ui.add_space(4.0);
                controls::tip(ui, s, "Drag over pixels and they swap places inside the brush. Nothing is added or lost. Go slowly to mix a little, or back and forth to scramble.");
            }
            "gradient" => self.pixel_gradient(ui, cx, s),
            "rect" | "ellipse" | "line" => self.pixel_shapes(ui, cx, s, tool, grid, stroke_on),
            "fill" => self.pixel_bucket(ui, s),
            "brush" | "pixel-brush" => self.pixel_brush(ui, cx, s, tool == "brush", grid),
            "pixel-select" | "pixel-select-lasso" | "pixel-select-polygon" | "pixel-select-magnetic" | "pixel-select-wand" => self.pixel_select(ui, cx, s, tool),
            _ => return false,
        }
        true
    }

    /// The Gradient tool on a pixel layer (`src/pixel/GradientOptions.tsx`): a strip showing what Paint to Back makes, how it steps, which colours
    /// it uses, its shape, and whether it covers empty pixels.
    fn pixel_gradient(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
        use fl_pixel::gradient::{GradientColours, GradientShape};
        let (dither, colours, shape) = {
            let st = self.state.borrow();
            (st.pixel.gradient_dither, GradientColours::of(&st.pixel.gradient_colours), GradientShape::of(&st.pixel.gradient_shape))
        };
        let (paint, back, palette) = {
            let st = cx.store.borrow();
            (fl_doc::colour::parse_hex(&st.ui().color), st.ui().fill_color.as_deref().and_then(fl_doc::colour::parse_hex), crate::app::draw::pixel::edit::doc_palette(st.doc()).colors)
        };
        controls::head(ui, s, "Preview", None);
        ui.add_space(4.0);
        if let (Some(from), Some(to)) = (paint, back) {
            gradient_strip(ui, from, to, palette.clone(), colours, dither);
        } else {
            ui.add_space(8.0);
        }
        ui.add_space(GAP);
        if let (Some(from), Some(to), true) = (paint, back, colours != GradientColours::Blend) {
            use fl_pixel::gradient::{GradientLine, GradientSpec};
            let spec = GradientSpec { shape: GradientShape::Linear, line: GradientLine { x0: 0.0, y0: 0.0, x1: 1.0, y1: 0.0 }, from, to, colours, dither, palette: palette.clone(), painted_only: false, keep_under: false };
            let steps = spec.ramp().colors;
            controls::head(ui, s, &format!("Steps it uses ({})", steps.len()), None);
            ui.add_space(4.0);
            step_swatches(ui, s, &steps);
            ui.add_space(GAP);
        }
        let names: Vec<&str> = GradientColours::ALL.iter().map(|g| g.2).collect();
        if let Some(i) = controls::choice(ui, s, "px-grad-colours", "Colours", &names, GradientColours::ALL.iter().position(|g| g.0 == colours).unwrap_or(0), true) {
            self.state.borrow_mut().set_pixel(|p| p.gradient_colours = GradientColours::ALL[i].1.to_string());
        }
        ui.add_space(4.0);
        controls::tip(ui, s, GradientColours::ALL.iter().find(|g| g.0 == colours).map_or("", |g| g.3));
        if colours == GradientColours::Palette {
            ui.add_space(4.0);
            controls::tip(ui, s, "It starts at Paint and ends at Back, and for each stretch in between uses the palette colour nearest the smooth mix of the two. Change Paint or Back to steer it, or add colours to the Palette for more steps.");
        }
        ui.add_space(GAP);
        if colours != GradientColours::Blend {
            let names: Vec<&str> = fl_pixel::dither::GradientDither::ALL.iter().map(|g| g.2).collect();
            let at = fl_pixel::dither::GradientDither::ALL.iter().position(|g| g.0 == dither).unwrap_or(0);
            if let Some(i) = controls::choice_rows(ui, s, "px-grad-dither", "Dither", &names, at, true, 3) {
                self.state.borrow_mut().set_pixel(|p| p.gradient_dither = fl_pixel::dither::GradientDither::ALL[i].0);
            }
            ui.add_space(4.0);
            controls::tip(ui, s, fl_pixel::dither::GradientDither::ALL[at].3);
            ui.add_space(GAP);
        }
        let names: Vec<&str> = GradientShape::ALL.iter().map(|g| g.2).collect();
        if let Some(i) = controls::choice(ui, s, "px-grad-shape", "Shape", &names, GradientShape::ALL.iter().position(|g| g.0 == shape).unwrap_or(0), true) {
            self.state.borrow_mut().set_pixel(|p| p.gradient_shape = GradientShape::ALL[i].1.to_string());
        }
        ui.add_space(GAP);
        let painted = self.choices.current_choice("pixelGradient.where").as_deref() == Some("painted");
        if let Some(i) = controls::choice(ui, s, "px-grad-where", "Covers", &["Everywhere", "Painted pixels only"], usize::from(painted), true) {
            self.choices.set_choice("pixelGradient.where", Some(if i == 1 { "painted" } else { "all" }));
        }
        ui.add_space(4.0);
        controls::tip(ui, s, if painted { "Only the pixels that already have paint change colour. Empty ones stay empty." } else { "The whole selection, or the whole canvas when nothing is selected." });
        ui.add_space(GAP);
        let keep = self.state.borrow().pixel.gradient_keep_under;
        if let Some(i) = controls::choice(ui, s, "px-grad-keep", "Where it's see-through", &["Keep", "Replace"], usize::from(!keep), true) {
            self.state.borrow_mut().set_pixel(|p| p.gradient_keep_under = i == 0);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, if keep { "A see-through colour in the gradient leaves the pixel under it alone, so dithering with a clear step doesn't rub your drawing out." } else { "A see-through colour in the gradient clears the pixel under it." });
        ui.add_space(GAP);
        controls::tip(ui, s, "Drag across the picture. The colours run from Paint to Back, stepping through your palette. Select first to keep it to one spot. Shift keeps 45 degree steps.");
    }

    /// For an even sized brush only: which of its four middle pixels sits under the pointer. Odd sizes have a middle, so nothing to pick.
    fn pixel_even_anchor(&mut self, ui: &mut Ui, s: Skin, size: f64) {
        if (size.round() as i64) < 2 || (size.round() as i64) % 2 != 0 {
            return;
        }
        let lower = self.state.borrow().pixel.even_anchor == fl_pixel::px::EvenAnchor::LowerRight;
        if let Some(i) = controls::choice(ui, s, "px-even-anchor", "Pointer sits at the brush's", &["Lower right", "Upper left"], usize::from(!lower), true) {
            self.state.borrow_mut().set_pixel(|p| p.even_anchor = if i == 0 { fl_pixel::px::EvenAnchor::LowerRight } else { fl_pixel::px::EvenAnchor::UpperLeft });
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "An even brush has no middle pixel, so one of its four middle ones goes under the pointer. Lower right is how Aseprite and Piskel do it.");
        ui.add_space(GAP);
    }

    fn pixel_size_and_perfect(&mut self, ui: &mut Ui, s: Skin, grid: (f64, f64)) {
        let (size, perfect) = {
            let st = self.state.borrow();
            (st.pixel.brush_size, st.pixel.perfect)
        };
        let range = t::brush_range(grid.0, grid.1, 1.0);
        let spec = SliderSpec::new(1.0, range.max).curved(range.typed_max).step(1.0);
        let o = slider(ui, s, "px-size", "Size", size, &spec, &px_words(size), true);
        if let Some(v) = o.value {
            let v = t::typed_size(v, true).round().max(1.0);
            self.state.borrow_mut().set_pixel(|p| p.brush_size = v);
        }
        ui.add_space(GAP);
        if controls::toggle(ui, s, "px-perfect", "Pixel perfect", perfect, true) {
            self.state.borrow_mut().set_pixel(|p| p.perfect = !perfect);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Tidies the corners of hand-drawn lines so they stay one pixel thick (no doubled L-shaped corners).");
        ui.add_space(GAP);
        self.pixel_even_anchor(ui, s, size);
    }

    fn pixel_pencil(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, grid: (f64, f64)) {
        self.pixel_size_and_perfect(ui, s, grid);
        self.pixel_mirror(ui, s, grid);
        ui.add_space(GAP);
        self.pen_options(ui, cx, s, "pencil", true, false, false);
        ui.add_space(GAP);
        let pointer = self.state.borrow().pixel.pencil_cursor;
        if controls::toggle(ui, s, "px-pencil-pointer", "Pencil pointer", pointer, true) {
            self.state.borrow_mut().set_pixel(|p| p.pencil_cursor = !pointer);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Shows a little pencil, its tip on the pixel you are about to paint, for the pencil, shading, dither, line, rectangle and ellipse tools. Off gives the crosshair.");
        ui.add_space(GAP);
        controls::tip(ui, s, "Size 1 is the plain pencil, and bigger sizes are the same pencil with a thicker tip. Hold Shift and click to draw a straight line from where you last stopped.");
    }

    fn pixel_dither(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, grid: (f64, f64)) {
        let (pattern, size) = {
            let st = self.state.borrow();
            (st.pixel.dither_pattern, st.pixel.dither_size)
        };
        controls::head(ui, s, "Pattern", None);
        ui.add_space(4.0);
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (p, _, label) in DitherPattern::ALL {
                let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                let on = p == pattern;
                let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
                let painter = ui.painter();
                painter.rect_filled(r, rad, if on { with_alpha(s.pal.accent, 0.25) } else { s.pal.panel_2 });
                painter.rect_stroke(r, rad, Stroke::new(if on { 2.0 } else { 1.0 }, if on { s.pal.accent } else { s.pal.line }), StrokeKind::Inside);
                for y in 0..4 {
                    for x in 0..4 {
                        let cell = egui::Rect::from_min_size(pos2(r.left() + 5.0 + x as f32 * 6.0, r.top() + 5.0 + y as f32 * 6.0), vec2(6.0, 6.0));
                        let col = if fl_pixel::dither::dither_on(p, x, y) { s.pal.text } else { with_alpha(s.pal.text, 0.12) };
                        painter.rect_filled(cell, 0.0, col);
                    }
                }
                let clicked = resp.clicked();
                resp.tip(label);
                if clicked {
                    picked = Some(p);
                }
            }
        });
        if let Some(p) = picked {
            self.state.borrow_mut().set_pixel(|o| o.dither_pattern = p);
        }
        ui.add_space(GAP);
        let o = slider(ui, s, "px-dither-size", "Size", size, &SliderSpec::new(1.0, 32.0), &px_words(size), true);
        if let Some(v) = o.value {
            self.state.borrow_mut().set_pixel(|p| p.dither_size = v.round());
        }
        ui.add_space(GAP);
        self.pixel_mirror(ui, s, grid);
        ui.add_space(GAP);
        self.pen_options(ui, cx, s, "dither", true, false, false);
        ui.add_space(GAP);
        controls::tip(ui, s, "The dark squares above take the stroke colour, the light ones the fill colour. Set the fill to none to leave those pixels as they are.");
    }

    fn pixel_shapes(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, tool: &str, grid: (f64, f64), stroke_on: bool) {
        let (wells, filled, thick, width) = {
            let st = self.state.borrow();
            (st.pixel.paint_wells, st.pixel.shape_filled, st.pixel.thick_outlines, st.pixel.outline_width)
        };
        if wells && tool != "line" && controls::toggle(ui, s, "px-filled", "Filled", filled, true) {
            self.state.borrow_mut().set_pixel(|p| p.shape_filled = !filled);
        }
        if wells && tool != "line" {
            ui.add_space(4.0);
            controls::tip(ui, s, "Fills the inside of the shape with Paint too. Off draws just the outline.");
            ui.add_space(GAP);
        }
        if tool == "line" || stroke_on || wells {
            if controls::toggle(ui, s, "px-thick", "Thicker outline", thick, true) {
                self.state.borrow_mut().set_pixel(|p| p.thick_outlines = !thick);
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "Gives the outline more than one pixel. Also in Preferences.");
            ui.add_space(GAP);
            if thick {
                let o = slider(ui, s, "px-outline", "Outline thickness", width, &SliderSpec::new(1.0, 16.0), &px_words(width), true);
                if let Some(v) = o.value {
                    self.state.borrow_mut().set_pixel(|p| p.outline_width = v.round());
                }
                ui.add_space(GAP);
            }
        }
        if tool != "line" {
            self.plane_options(ui, cx, s);
        }
        self.pixel_mirror(ui, s, grid);
        ui.add_space(GAP);
        controls::tip(
            ui,
            s,
            if wells {
                "Shapes are drawn in Paint, as an outline, or filled when Filled is on."
            } else {
                "On a pixel layer, shapes have a one pixel outline unless you turn on Thicker outline: the stroke colour round the edge and the fill colour inside (set either to none to leave it out). Hold Shift for a square, a circle or a clean line."
            },
        );
    }

    fn pixel_bucket(&mut self, ui: &mut Ui, s: Skin) {
        let o = self.state.borrow().fill;
        let spec = SliderSpec::new(0.0, 100.0);
        let shown = if o.tolerance == 0.0 { "Exact colour".to_string() } else { format!("Close colours ({}%)", fmt(o.tolerance)) };
        let out = slider(ui, s, "px-fill-match", "Colour match", o.tolerance, &spec, &shown, true);
        if let Some(v) = out.value {
            self.state.borrow_mut().set_fill(|f| f.tolerance = v.round());
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "How alike a colour has to be to get filled too. Exact fills only the very same colour.");
        ui.add_space(GAP);
        if controls::toggle(ui, s, "px-fill-all", "Fill all of this colour", o.all_of_colour, true) {
            self.state.borrow_mut().set_fill(|f| f.all_of_colour = !o.all_of_colour);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Recolour every pixel with the colour you click, even where it is not joined up.");
        ui.add_space(GAP);
        controls::tip(ui, s, "Click to pour the fill colour in. Mirror drawing makes the same fill on the other side too.");
    }

    /// Mirror drawing: off, left and right, top and bottom or both ways, and where the mirror lines sit (in art pixels).
    fn pixel_mirror(&mut self, ui: &mut Ui, s: Skin, grid: (f64, f64)) {
        use crate::app::draw::mirror::Mode;
        // The way is the one setting every layer shares (the vector layers' mirror); where the lines stand is in art pixels here.
        let (mode, ax, ay) = {
            let st = self.state.borrow();
            (match st.mirror.mode {
                Mode::Off => Symmetry::Off,
                Mode::Across => Symmetry::H,
                Mode::Down => Symmetry::V,
                Mode::Both => Symmetry::Both,
            }, st.pixel.axis_x, st.pixel.axis_y)
        };
        let names = ["Off", "Left-right", "Up-down", "Both"];
        let now = [Symmetry::Off, Symmetry::H, Symmetry::V, Symmetry::Both].iter().position(|m| *m == mode).unwrap_or(0);
        if let Some(i) = controls::choice(ui, s, "px-mirror", "Mirror drawing", &names, now, true) {
            self.state.borrow_mut().set_mirror(|m| m.mode = [Mode::Off, Mode::Across, Mode::Down, Mode::Both][i]);
        }
        if mode == Symmetry::Off || grid.0 <= 0.0 {
            return;
        }
        let half = |v: f64| if v.fract() == 0.0 { fmt(v) } else { format!("{}\u{bd}", v.floor()) };
        if matches!(mode, Symmetry::H | Symmetry::Both) {
            ui.add_space(GAP);
            let v = ax.unwrap_or(grid.0 / 2.0);
            let shown = if ax.is_none() { format!("Middle ({})", half(v)) } else { half(v) };
            let o = slider(ui, s, "px-mirror-x", "Mirror line across", v, &SliderSpec::new(0.5, grid.0 - 0.5).step(0.5), &shown, true);
            if let Some(v) = o.value {
                self.state.borrow_mut().set_pixel(|p| p.axis_x = Some(v));
            }
        }
        if matches!(mode, Symmetry::V | Symmetry::Both) {
            ui.add_space(GAP);
            let v = ay.unwrap_or(grid.1 / 2.0);
            let shown = if ay.is_none() { format!("Middle ({})", half(v)) } else { half(v) };
            let o = slider(ui, s, "px-mirror-y", "Mirror line down", v, &SliderSpec::new(0.5, grid.1 - 0.5).step(0.5), &shown, true);
            if let Some(v) = o.value {
                self.state.borrow_mut().set_pixel(|p| p.axis_y = Some(v));
            }
        }
        if ax.is_some() || ay.is_some() {
            ui.add_space(GAP);
            if controls::button(ui, s, "px-mirror-reset", "Back to the middle", true, true).clicked() {
                self.state.borrow_mut().set_pixel(|p| {
                    p.axis_x = None;
                    p.axis_y = None;
                });
            }
        }
    }

    /// Select on a pixel layer: what a new pick does, the wand's settings, and what to do with what is selected (`PixelSelectOptions`).
    fn pixel_select(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, tool: &str) {
        use fl_pixel::mask::SelectOp;
        let (o, count) = {
            let st = self.state.borrow();
            (st.select, st.sel_count)
        };
        let ops = [SelectOp::Replace, SelectOp::Add, SelectOp::Subtract];
        let now = ops.iter().position(|v| *v == o.op).unwrap_or(0);
        if let Some(i) = controls::choice(ui, s, "px-select-op", "Selection mode", &["New", "Add", "Remove"], now, true) {
            self.state.borrow_mut().set_select(|x| x.op = ops[i]);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, ["A new pick replaces the old one.", "A new pick adds to what is already selected (same as holding Shift).", "A new pick takes pixels out of the selection (same as holding Alt)."][now]);
        if tool == "pixel-select-wand" {
            ui.add_space(GAP);
            let shown = if o.tolerance == 0.0 { "Exact colour".to_string() } else { format!("Close colours ({}%)", fmt(o.tolerance)) };
            let out = slider(ui, s, "px-select-match", "Colour match", o.tolerance, &SliderSpec::new(0.0, 100.0), &shown, true);
            if let Some(v) = out.value {
                self.state.borrow_mut().set_select(|x| x.tolerance = v.round());
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "How alike a colour has to be to get picked too. Exact picks only the very same colour.");
            ui.add_space(GAP);
            if controls::toggle(ui, s, "px-select-touching", "Only touching pixels", o.contiguous, true) {
                self.state.borrow_mut().set_select(|x| x.contiguous = !o.contiguous);
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "On: just the patch you clicked. Off: that colour everywhere on the drawing.");
        }
        if tool == "pixel-select-magnetic" {
            ui.add_space(GAP);
            self.cling_slider(ui, s);
        }
        ui.add_space(GAP);
        let how = match tool {
            "pixel-select-magnetic" => "Trace roughly round something and the outline clings to its edge. Click to place a point yourself, Backspace takes one back, Enter closes it.",
            "pixel-select-wand" => "Click a colour to pick it.",
            "pixel-select-polygon" => "Click each corner, then the first one again (or press Enter) to close it.",
            "pixel-select-lasso" => "Draw round what you want.",
            _ => "Drag a box round what you want.",
        };
        let said = if count > 0 { format!("{count} pixel{} selected. Drag inside to move them (Alt+drag for a copy); arrow keys nudge.", if count == 1 { "" } else { "s" }) } else { how.to_string() };
        controls::tip(ui, s, &format!("{said} Shift adds, Alt takes away. Painting stays inside the selection."));
        ui.add_space(GAP);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (id, label, needs) in [("select.all", "Select all", false), ("select.invert", "Invert", true), ("select.none", "Deselect", true), ("pixel.flipH", "Flip left-right", true), ("pixel.flipV", "Flip up-down", true)] {
                if controls::button(ui, s, ("px-select-act", id), label, false, !needs || count > 0).clicked() {
                    cx.shell.request(id);
                }
            }
        });
    }

    // ---------------------------------------------------------------- the pixel brush

    fn pixel_brush(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, plain: bool, grid: (f64, f64)) {
        let (brush, colour) = {
            let st = self.state.borrow();
            (st.brush.clone(), cx.store.borrow().ui().color.clone())
        };
        self.pixel_brush_picker(ui, cx, s, &brush, &colour);
        ui.add_space(GAP);
        if let Some(lib) = self.library.clone() {
            crate::app::brushes::parts_ui::show(&lib, ui, cx, s, &brush);
            ui.add_space(GAP);
        }
        let num = |k: &str, d: f64| brush.get(k).and_then(Value::as_f64).unwrap_or(d);
        let flag = |k: &str| brush.get(k).and_then(Value::as_bool).unwrap_or(false);
        let set = |me: &mut Self, k: &str, v: Value| me.state.borrow_mut().set_brush_fields(&[(k, v)]);
        let picture = brush.get("tip").and_then(Value::as_str) == Some("picture");
        // Size: a plain hard brush may be as wide as the canvas; the Pixel brush's stays as it was.
        let max = if plain { t::brush_range(grid.0, grid.1, 1.0).max.min(300.0) } else { 120.0 };
        let size = num("size", 6.0);
        let o = slider(ui, s, "px-brush-size", "Size", size, &SliderSpec::new(1.0, max).curved(300.0), &format!("{}px", fmt(size)), true);
        if let Some(v) = o.value {
            set(self, "size", json!(v.round()));
        }
        ui.add_space(GAP);
        let spacing = (num("spacing", 0.25) * 100.0).round();
        let words = |v: f64| {
            if v < 50.0 {
                format!("{}%: a smooth line", fmt(v))
            } else if v < 100.0 {
                format!("{}%: a beaded line", fmt(v))
            } else if v == 100.0 {
                "100%: side by side".to_string()
            } else {
                format!("{}%: dots with gaps", fmt(v))
            }
        };
        let o = slider(ui, s, "px-brush-spacing", "Spacing", spacing, &SliderSpec::new((SPACING_RANGE.0 * 100.0).round(), (SPACING_RANGE.1 * 100.0).round()).curved((SPACING_RANGE.1 * 100.0).round()), &words(spacing), true);
        if let Some(v) = o.value {
            set(self, "spacing", json!(v.round() / 100.0));
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "How far apart the dabs go, as a share of the size. Low is a smooth line, 100% puts them side by side, and more leaves gaps, like a dotted line.");
        ui.add_space(GAP);
        let sharp = flag("aliased");
        if let Some(i) = controls::choice(ui, s, "px-brush-edges", "Edges", &["Sharp pixels", "Smooth"], usize::from(!sharp), true) {
            set(self, "aliased", json!(i == 0));
        }
        ui.add_space(4.0);
        controls::tip(ui, s, if sharp { "No anti-aliasing: every pixel is all or nothing, the way pixel art is drawn." } else { "Anti-aliasing: the edge fades with see-through pixels, like a painting program." });
        if !picture {
            ui.add_space(GAP);
            let hard = (num("hardness", 1.0) * 100.0).round();
            let shown = if hard == 0.0 { "Soft all through".to_string() } else if hard == 100.0 { "Hard edge".to_string() } else { pct(hard) };
            let o = slider(ui, s, "px-brush-hardness", "Hardness", hard, &SliderSpec::new(0.0, 100.0), &shown, true);
            if let Some(v) = o.value {
                set(self, "hardness", json!(v.round() / 100.0));
            }
        }
        if !sharp {
            let locked = self.layer_is_locked(cx);
            let perfect = self.state.borrow().pixel.perfect;
            if locked {
                ui.add_space(4.0);
                controls::tip(ui, s, "This layer keeps to its palette, so the smooth edge is a pattern of dots instead of see-through pixels. Every pixel stays one of your palette colours.");
            } else if perfect && !plain {
                // Pixel perfect only touches the plain Brush.
            }
        }
        ui.add_space(GAP);
        let picked = self.state.borrow().sel_count > 0;
        if controls::button(ui, s, "px-brush-from-selection", "Brush from selection", true, picked).clicked() {
            cx.shell.request("brush.fromSelection");
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Turn the pixels you have selected into a brush: a small picture you stamp by clicking, or lay side by side by dragging.");
        ui.add_space(GAP);
        controls::fold(ui, s, "px-more-brush", "Shape, scatter and flow", "Angle, flat tips, turning with the line, scatter, size jitter, flow and opacity.", |ui| {
            let angle = num("angle", 0.0);
            let o = slider(ui, s, "px-angle", "Angle", angle, &SliderSpec::new(0.0, 359.0), &format!("{}\u{b0}", fmt(angle)), true);
            if let Some(v) = o.value {
                set(self, "angle", json!(v.round()));
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "Turns the tip. A square at 45\u{b0} is a diamond.");
            ui.add_space(GAP);
            let round = (num("roundness", 1.0) * 100.0).round();
            let o = slider(ui, s, "px-roundness", "Roundness", round, &SliderSpec::new((ROUND_RANGE.0 * 100.0).round(), 100.0), &pct(round), true);
            if let Some(v) = o.value {
                set(self, "roundness", json!(v.round() / 100.0));
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "How flat the tip is. 100% is a full circle or square; low is a thin chisel.");
            ui.add_space(GAP);
            let follow = flag("follow");
            if controls::toggle(ui, s, "px-turn", "Turn with the line", follow, true) {
                set(self, "follow", json!(!follow));
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "The tip points along the way you draw, on top of its own angle, like a pen nib kept flat to the page.");
            ui.add_space(GAP);
            let scatter = (num("scatter", 0.0) * 100.0).round();
            let shown = if scatter == 0.0 { "None: on the line".to_string() } else { format!("{}% of the size", fmt(scatter)) };
            let o = slider(ui, s, "px-scatter", "Scatter", scatter, &SliderSpec::new(SCATTER_RANGE.0 * 100.0, SCATTER_RANGE.1 * 100.0), &shown, true);
            if let Some(v) = o.value {
                set(self, "scatter", json!(v.round() / 100.0));
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "How far each dab may land away from the line.");
            ui.add_space(GAP);
            let sj = (num("sizeJitter", 0.0) * 100.0).round();
            let shown = if sj == 0.0 { "None: all one size".to_string() } else { format!("down to {}%", fmt(100.0 - sj)) };
            let o = slider(ui, s, "px-size-jitter", "Size jitter", sj, &SliderSpec::new(0.0, 100.0), &shown, true);
            if let Some(v) = o.value {
                set(self, "sizeJitter", json!(v.round() / 100.0));
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "Each dab may be smaller than the size, by up to this much.");
            ui.add_space(GAP);
            let aj = (num("angleJitter", 0.0) * 100.0).round();
            let shown = if aj == 0.0 { "None".to_string() } else { pct(aj) };
            let o = slider(ui, s, "px-angle-jitter", "Angle jitter", aj, &SliderSpec::new(0.0, 100.0), &shown, true);
            if let Some(v) = o.value {
                set(self, "angleJitter", json!(v.round() / 100.0));
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "Each dab may turn a little, up to half a turn at 100%.");
            ui.add_space(GAP);
            let flow = (num("flow", 1.0) * 100.0).round();
            let o = slider(ui, s, "px-flow", "Flow", flow, &SliderSpec::new((FLOW_RANGE.0 * 100.0).round(), 100.0), &pct(flow), true);
            if let Some(v) = o.value {
                set(self, "flow", json!(v.round() / 100.0));
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "How much paint one dab lays down. Low flow is see-through and builds up as dabs overlap.");
            ui.add_space(GAP);
            let op = (num("opacity", 1.0) * 100.0).round();
            let o = slider(ui, s, "px-opacity", "Opacity", op, &SliderSpec::new((FLOW_RANGE.0 * 100.0).round(), 100.0), &pct(op), true);
            if let Some(v) = o.value {
                set(self, "opacity", json!(v.round() / 100.0));
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "The most paint any pixel can get in one stroke, however many dabs cross it. Flow is how fast it builds, opacity is where it stops.");
        });
        ui.add_space(GAP);
        self.pixel_mirror(ui, s, grid);
        ui.add_space(GAP);
        controls::tip(ui, s, "Dabs go along the line you draw. Tight spacing makes a solid line; wide spacing makes dots or stamps.");
        ui.add_space(GAP);
        greyed_select(ui, s, "Pen feel, grain and parts", "The pen's own curves, the paper grain, wet colour, blend modes and tapers come to the native app with the rest of the brush feel work.");
        ui.add_space(GAP);
        self.pen_options(ui, cx, s, if plain { "brush" } else { "pixel-brush" }, true, false, true);
    }

    fn layer_is_locked(&self, cx: &PanelCx<'_>) -> bool {
        let st = cx.store.borrow();
        let doc = st.doc();
        let layer = fl_doc::doc::find_layer(doc, st.ui().active_layer_id.as_deref()).or_else(|| doc.get("layers").and_then(|l| l.as_array()).and_then(|l| l.last()));
        layer.is_some_and(|l| fl_doc::jv::has(l, "paletteLock"))
    }

    /// The sample line under the brush: a short S drawn with the brush itself, shown as the pixels it makes.
    fn brush_sample(&mut self, ui: &Ui, s: Skin, r: egui::Rect, brush: &Value, colour: &str) {
        let ink = fl_doc::colour::parse_hex(&fl_doc::colour::solid_of(colour)).map(|c| Color32::from_rgb(c[0], c[1], c[2])).filter(|c| crate::app::shell::contrast::contrast(*c, s.pal.panel_2) >= 3.0).unwrap_or(s.pal.text);
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            brush.to_string().hash(&mut h);
            (ink.r(), ink.g(), ink.b()).hash(&mut h);
            h.finish()
        };
        if self.pixel_ui.sample.as_ref().is_none_or(|(k, _)| *k != key) {
            let img = sample_image(brush, [ink.r(), ink.g(), ink.b(), 255]);
            let tex = ui.ctx().load_texture("pixel-brush-sample", img, egui::TextureOptions::NEAREST);
            self.pixel_ui.sample = Some((key, tex));
        }
        if let Some((_, tex)) = &self.pixel_ui.sample {
            // Whole screen pixels to an art pixel, as big as fits.
            let (iw, ih) = (tex.size()[0] as f32, tex.size()[1] as f32);
            let k = ((r.width() - 8.0) / iw).min((r.height() - 4.0) / ih).floor().max(1.0);
            let size = vec2(iw * k, ih * k);
            let at = egui::Rect::from_center_size(r.center(), size);
            ui.painter().with_clip_rect(r.shrink(1.0)).image(tex.id(), at, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    /// The one brush picker the vector Brush has, with what this kind of layer cannot draw of the brush and what you can do to it. Without the
    /// library (the text panel's own options) the old list of pixel starters stands in.
    pub(super) fn pixel_brush_picker(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, brush: &Value, colour: &str) {
        let Some(lib) = self.library.clone() else {
            self.brush_sample_box(ui, s, brush, colour);
            ui.add_space(4.0);
            self.brush_picker(ui, cx, s, brush);
            return;
        };
        // The sample is the picker: click the stroke to choose a brush.
        let mut paint = |ui: &Ui, r: egui::Rect| self.brush_sample(ui, s, r, brush, colour);
        crate::app::brushes::picker::preview_button(&lib, ui, cx, s, &mut paint);
        crate::app::brushes::picker::kept_note(&lib, ui, s);
        crate::app::brushes::picker::actions(&lib, ui, s);
    }

    /// The sample on its own, in a box, when there is no library to pick from.
    fn brush_sample_box(&mut self, ui: &mut Ui, s: Skin, brush: &Value, colour: &str) {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, 64.0), Sense::hover());
        let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
        ui.painter().rect_filled(r, rad, s.pal.panel_2);
        ui.painter().rect_stroke(r, rad, Stroke::new(1.0, s.pal.line_soft), StrokeKind::Inside);
        self.brush_sample(ui, s, r, brush, colour);
    }

    /// The button that says which starter brush is in hand, and the list of them by group.
    fn brush_picker(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, brush: &Value) {
        let all = starters::all();
        let (tool, soft, dry) = {
            let (st, ts) = (cx.store.borrow(), self.state.borrow());
            (st.ui().tool.clone(), ts.soft.clone(), ts.dry.clone())
        };
        let media = all.matching_media(&tool, &soft, &dry).map(|st| st.id.clone());
        let in_hand = |b: &starters::Starter| match &media {
            Some(id) => *id == b.id,
            None => all.matching(brush).is_some_and(|m| m.id == b.id),
        };
        // The brushes of your own (brought in from other programs' files), by group, after the starters.
        let mine: Vec<(String, Vec<crate::app::brush_import::library::Saved>)> = {
            let l = crate::app::brush_import::library::lib();
            l.groups().into_iter().map(|g| (g.clone(), l.in_group(&g).cloned().collect())).collect()
        };
        let mine_in_hand = |b: &crate::app::brush_import::library::Saved| media.is_none() && all.matching(brush).is_none() && crate::app::brush_import::library::same_brush(brush, &b.dab);
        let current = media
            .as_ref()
            .and_then(|id| all.list.iter().find(|b| b.id == *id))
            .or_else(|| all.matching(brush))
            .map(|st| st.name.clone())
            .or_else(|| mine.iter().flat_map(|(_, l)| l).find(|b| mine_in_hand(b)).map(|b| b.name.clone()))
            .unwrap_or_else(|| "Your brush".to_string());
        let w = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(vec2(w, select_height(s.look)), Sense::click());
        crate::app::shell::pointer::hand(&resp);
        let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
        let open = self.pixel_ui.picker.is_some();
        let p = ui.painter();
        p.rect_filled(r, rad, s.pal.panel_2);
        p.rect_stroke(r, rad, Stroke::new(1.0, if open || resp.hovered() { s.pal.accent } else { s.pal.line }), StrokeKind::Inside);
        let g = layout(p, &current, font(s.look, 400, s.look.metrics().fs), s.pal.text);
        p.galley(pos2(r.left() + 14.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        let c = pos2(r.right() - 14.0, r.center().y);
        p.add(egui::Shape::convex_polygon(vec![pos2(c.x - 4.0, c.y - 2.0), pos2(c.x + 4.0, c.y - 2.0), pos2(c.x, c.y + 3.0)], s.pal.muted, Stroke::NONE));
        let clicked = resp.clicked();
        resp.tip("Pick one of the ready-made pixel brushes. Change any slider below and it becomes your own.");
        if clicked {
            self.pixel_ui.picker = if open { None } else { Some((r, menu_ui::State { open: Some(0), ..Default::default() })) };
        }
        let Some((anchor, mut st)) = self.pixel_ui.picker.take() else { return };
        let mut rows: Vec<Node> = Vec::new();
        for g in &all.groups {
            let inner: Vec<Node> = all.in_group(g).map(|b| Node::Command { id: b.id.clone(), label: b.name.clone(), caps: vec![], enabled: true, checked: in_hand(b), why: None }).collect();
            if !inner.is_empty() {
                rows.push(Node::Submenu { label: g.clone(), rows: inner });
            }
        }
        for (g, list) in &mine {
            let inner: Vec<Node> = list.iter().map(|b| Node::Command { id: format!("mine:{}", b.id), label: b.name.clone(), caps: vec![], enabled: true, checked: mine_in_hand(b), why: None }).collect();
            // A group named like a starter group joins it.
            match rows.iter_mut().find_map(|r| match r {
                Node::Submenu { label, rows } if label == g => Some(rows),
                _ => None,
            }) {
                Some(existing) => existing.extend(inner),
                None => rows.push(Node::Submenu { label: g.clone(), rows: inner }),
            }
        }
        let look = cx.look;
        let res = menu_ui::dropdown(ui.ctx(), &mut st, anchor, &rows, &cx.pal, look, cx.shell.icons_mut(), &[anchor]);
        if let Some(id) = res.run {
            if let Some(mine_id) = id.strip_prefix("mine:") {
                let dab = crate::app::brush_import::library::lib().find(mine_id).map(|b| crate::app::brush_import::library::as_brush_in_hand(&b.dab));
                if let Some(dab) = dab {
                    self.state.borrow_mut().set_brush(dab);
                }
                return;
            }
            if let Some(b) = all.list.iter().find(|b| b.id == id) {
                let tool = self.state.borrow_mut().use_starter(b);
                if let Some(tool) = tool {
                    cx.store.borrow_mut().set_ui(fl_doc::store::UiPatch { tool: Some(tool.to_string()), ..Default::default() });
                }
            }
            return;
        }
        if st.open.is_some() {
            self.pixel_ui.picker = Some((anchor, st));
        }
    }
}

/// A short S stroke drawn with the brush on a small grid, as straight RGBA for the sample under the brush.
pub fn sample_image(brush: &Value, colour: [u8; 4]) -> egui::ColorImage {
    use fl_dab::spec::DabBrush;
    use fl_dab::stroke::{BufferSurface, DabParams, DabStroke};
    const W: usize = 96;
    const H: usize = 24;
    let b = DabBrush::clean(brush);
    let mut p = DabParams::new(b.clone(), colour, crate::app::draw::dab::edge_for(b.aliased));
    p.back = None;
    let mut stroke = DabStroke::new(BufferSurface::new(vec![0; W * H * 4], W, H), p);
    let mut meter = fl_dab::sense::SpeedMeter::new();
    let size = b.size.clamp(1.0, 18.0);
    let n = 40;
    for i in 0..=n {
        let k = i as f64 / n as f64;
        let (x, y) = (8.0 + k * (W as f64 - 16.0), H as f64 / 2.0 + (k * std::f64::consts::TAU).sin() * (H as f64 * 0.28));
        let pressure = 0.25 + 0.6 * (k * std::f64::consts::PI).sin();
        let fields = fl_dab::sense::PenFields { has_pressure: true, pressure, tilt_x: None, tilt_y: None, twist: None };
        let sense = fl_dab::sense::sense_of(&fields, meter.push(x, y, i as f64 * 8.0));
        stroke.move_to(fl_dab::path::Pt { x, y }, size, b.flow, &sense);
    }
    stroke.finish();
    let px = stroke.into_surface().pixels;
    let rgba: Vec<egui::Color32> = px.chunks_exact(4).map(|c| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])).collect();
    egui::ColorImage { size: [W, H], source_size: vec2(W as f32, H as f32), pixels: rgba }
}

/// The colours a gradient steps through, first to last, as a row of swatches that wraps.
fn step_swatches(ui: &mut Ui, s: Skin, steps: &[[u8; 4]]) {
    const K: f32 = 20.0;
    const GAPS: f32 = 3.0;
    let per = (((ui.available_width() + GAPS) / (K + GAPS)).floor() as usize).max(1);
    let rows = steps.len().div_ceil(per).max(1);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * (K + GAPS) - GAPS), Sense::hover());
    for (i, c) in steps.iter().enumerate() {
        let cell = egui::Rect::from_min_size(pos2(r.left() + (i % per) as f32 * (K + GAPS), r.top() + (i / per) as f32 * (K + GAPS)), vec2(K, K));
        ui.painter().rect_filled(cell, 3.0, Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]));
        ui.painter().rect_stroke(cell, 3.0, Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
    }
}

/// A small picture of what the gradient makes from Paint to Back, as the tool would paint it: 48 pixels by 8, each drawn 4 wide.
fn gradient_strip(ui: &mut Ui, from: [u8; 4], to: [u8; 4], palette: Vec<String>, colours: fl_pixel::gradient::GradientColours, dither: fl_pixel::dither::GradientDither) {
    use fl_pixel::gradient::{GradientLine, GradientShape, GradientSpec};
    const W: usize = 48;
    const H: usize = 8;
    const K: f32 = 4.0;
    let spec = GradientSpec { shape: GradientShape::Linear, line: GradientLine { x0: 0.0, y0: 0.0, x1: W as f64, y1: 0.0 }, from, to, colours, dither, palette, painted_only: false, keep_under: false };
    let ramp = spec.ramp();
    let (r, _) = ui.allocate_exact_size(vec2(W as f32 * K, H as f32 * K), Sense::hover());
    for y in 0..H {
        for x in 0..W {
            if let Some(c) = spec.colour(&ramp, x as i64, y as i64, [0; 4]) {
                let cell = egui::Rect::from_min_size(pos2(r.left() + x as f32 * K, r.top() + y as f32 * K), vec2(K, K));
                ui.painter().rect_filled(cell, 0.0, Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]));
            }
        }
    }
}

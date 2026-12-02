//! The picture tip editor (`src/brushes/TipEditor.tsx`, `tipEdit.ts`, `src/dab/pictureTip.ts`): draw a brush tip on a little grid (up to 32 by 32),
//! or start from a picture file or the pixels you have selected, and see the real brush (one dab and a stroke) as you go. Nothing leaves the window
//! until you press the button, and Escape throws the changes away. The grid and what it makes are `fl_import::brushes::tip_grid`, held to today's
//! TypeScript (`goldens/pixelrest3/tip-grid.json.gz`).
//!
//! A picture file with nothing see-through in it is asked about once (`brush.imageTipReading`: are the dark parts the brush, or the light parts), and
//! one with several colours is asked once more (`brush.pixelStampColours`: keep them, or paint in your colour). Both answers are remembered.

use super::Library;
use crate::app::ask::{Kind, ToastOpts};
use crate::app::controls::{self, SliderSpec, Skin};
use crate::app::edit::rotate_card::RotateSource;
use crate::app::edit::widgets::chip;
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{pos2, vec2, Color32, ColorImage, Context, CornerRadius, Id, Key, Modifiers, PointerButton, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions};
use fl_dab::stamp::{parse_colour, PixelStamp};
use fl_doc::choices::AskOpts;
use fl_import::brushes::tip_grid::*;
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

const HISTORY: usize = 60;
const WIDTH: f32 = 700.0;

/// What a command (or a picture file) asked the editor to open on.
pub enum Wants {
    /// The brush's own picture tip, or a blank 16 by 16 grid when it has none.
    Edit,
    /// A grid to start from (a picture file, or the selection), and whether it should paint in its own colours. An editor that is open takes it as
    /// a change, so Undo goes back.
    Grid(TipGrid, bool),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Draw,
    Erase,
    Fill,
}

struct Drag {
    grid: TipGrid,
    x: i64,
    y: i64,
    erase: bool,
    before: TipGrid,
}

struct Form {
    grid: TipGrid,
    past: Vec<TipGrid>,
    future: Vec<TipGrid>,
    tool: Tool,
    colour: bool,
    strength: f64,
    hex: String,
    drag: Option<Drag>,
    /// What the pictures on the right were made for, and the pictures: the one dab and a stroke.
    preview: Option<(u64, TextureHandle, TextureHandle)>,
    wants_source: bool,
}

impl Form {
    fn new(grid: TipGrid, colour: bool, hex: String) -> Form {
        Form { grid, past: Vec::new(), future: Vec::new(), tool: Tool::Draw, colour, strength: 100.0, hex, drag: None, preview: None, wants_source: false }
    }

    fn commit(&mut self, g: TipGrid) {
        let was = std::mem::replace(&mut self.grid, g);
        self.past.push(was);
        if self.past.len() > HISTORY {
            self.past.remove(0);
        }
        self.future.clear();
    }

    fn undo(&mut self) {
        if let Some(p) = self.past.pop() {
            let now = std::mem::replace(&mut self.grid, p);
            self.future.insert(0, now);
        }
    }

    fn redo(&mut self) {
        if !self.future.is_empty() {
            let f = self.future.remove(0);
            let now = std::mem::replace(&mut self.grid, f);
            self.past.push(now);
        }
    }

    fn paint_cell(&self) -> Cell {
        let a = js_round_u8(self.strength / 100.0 * 255.0);
        if self.colour {
            let c = parse_colour(&self.hex);
            [c[0], c[1], c[2], a]
        } else {
            [0, 0, 0, a]
        }
    }

    fn ink(&self, erase: bool) -> Cell {
        if erase || self.tool == Tool::Erase { [0; 4] } else { self.paint_cell() }
    }

    fn start(&mut self, x: i64, y: i64, erase: bool) {
        let mut g = self.grid.clone();
        if self.tool == Tool::Fill && !erase {
            if fill_from(&mut g, x, y, self.paint_cell()) > 0 {
                self.commit(g);
            }
            return;
        }
        set_cell(&mut g, x, y, self.ink(erase));
        self.drag = Some(Drag { grid: g.clone(), x, y, erase, before: self.grid.clone() });
        self.grid = g;
    }

    fn move_to(&mut self, x: i64, y: i64) {
        let ink = match &self.drag {
            Some(d) if d.x != x || d.y != y => self.ink(d.erase),
            _ => return,
        };
        if let Some(d) = self.drag.as_mut() {
            let mut g = d.grid.clone();
            paint_line(&mut g, d.x as f64, d.y as f64, x as f64, y as f64, ink);
            d.grid = g.clone();
            d.x = x;
            d.y = y;
            self.grid = g;
        }
    }

    fn end(&mut self) {
        if let Some(d) = self.drag.take() {
            // The grid has been painted on as the pointer moved; what it was before the stroke is what undo goes back to.
            self.past.push(d.before);
            if self.past.len() > HISTORY {
                self.past.remove(0);
            }
            self.future.clear();
        }
    }
}

fn js_round_u8(v: f64) -> u8 {
    fl_dab::js_round(v).clamp(0.0, 255.0) as u8
}

/// The window, and what it needs from the library.
pub struct TipEditor {
    lib: Rc<Library>,
    open: Option<Form>,
}

impl TipEditor {
    pub fn new(lib: Rc<Library>) -> TipEditor {
        TipEditor { lib, open: None }
    }

    pub fn wants_source(&self) -> bool {
        self.open.as_ref().is_some_and(|f| f.wants_source)
    }

    /// The picture on this frame and the pixel selection, for "Start from the selection".
    pub fn give_source(&mut self, src: Option<RotateSource>) {
        let Some(f) = self.open.as_mut() else { return };
        f.wants_source = false;
        let warn = |m: &str| {
            self.lib.asks.toast(m, ToastOpts { kind: Some(Kind::Warn), ..Default::default() });
        };
        let Some((src, mask)) = src.and_then(|s| s.mask.clone().map(|m| (s, m))) else {
            warn("Select some pixels first (the Select tool), then use them as the start.");
            return;
        };
        let first = fl_pixel::stamp_from::pixel_stamp_from(&src.base, src.width, &mask, false);
        let count = match first {
            Ok((_, n)) => n,
            Err(fl_pixel::stamp_from::NoStamp::Big) => return warn("That selection is too big for a brush. Brushes can be up to 32 by 32 pixels."),
            Err(fl_pixel::stamp_from::NoStamp::Empty) => return warn("Nothing is drawn in that selection, so there is no brush to make. Select some pixels with colour in them."),
        };
        // More than one colour in it: ask once whether it keeps them, then remember.
        let lib = self.lib.clone();
        let (base, width) = (src.base.clone(), src.width);
        let _ = self.lib.choices.with_choice(
            "brush.pixelStampColours",
            move |v| {
                if let Ok((st, _)) = fl_pixel::stamp_from::pixel_stamp_from(&base, width, &mask, v == "own") {
                    lib.tip_wants.borrow_mut().push(Wants::Grid(grid_from_stamp(&st), st.keep));
                }
            },
            &AskOpts { matters: Some(count > 1), ..Default::default() },
        );
    }

    /// Draws the window when it is open, taking what the commands asked for first.
    pub fn show(&mut self, ctx: &Context, shell: &mut Shell) {
        let asked: Vec<Wants> = std::mem::take(&mut *self.lib.tip_wants.borrow_mut());
        for w in asked {
            match w {
                Wants::Edit => {
                    let picture = self.lib.tools.try_borrow().ok().and_then(|t| fl_dab::stamp::read_pixel_stamp(t.brush.get("picture")));
                    let (grid, colour) = match picture.filter(|p| p.w <= fl_dab::stamp::MAX_STAMP && p.h <= fl_dab::stamp::MAX_STAMP) {
                        Some(p) => (grid_from_stamp(&p), p.keep),
                        None => (new_grid(16.0, 16.0), false),
                    };
                    self.open = Some(Form::new(grid, colour, self.start_hex()));
                }
                Wants::Grid(grid, colour) => match self.open.as_mut() {
                    Some(f) => {
                        f.commit(grid);
                        f.colour = colour;
                    }
                    None => self.open = Some(Form::new(grid, colour, self.start_hex())),
                },
            }
        }
        let Some(mut fm) = self.open.take() else { return };
        let (pal, look) = (shell.palette().clone(), shell.look());
        ui::raise(ctx, "tip-editor");
        let mut go: Option<bool> = None;
        if ui::backdrop(ctx, &pal, "tip-editor") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            go = Some(false);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)) || ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Y)) {
            fm.redo();
        } else if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
            fm.undo();
        }
        self.refresh(ctx, &mut fm);
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        ui::window(ctx, &mut cx, "tip-editor", WIDTH, true, |ui, cx| body(ui, cx, &mut fm, &mut go, &self.lib));
        match go {
            Some(true) => {
                if let Some(made) = stamp_from_grid(&fm.grid, fm.colour).filter(|_| !is_empty(&fm.grid)) {
                    self.lib.apply_edited_tip(&made.stamp, made.size);
                }
            }
            Some(false) => {}
            None => self.open = Some(fm),
        }
    }

    fn start_hex(&self) -> String {
        let c = self.lib.store.try_borrow().map(|s| s.ui().color.clone()).unwrap_or_default();
        if c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|h| h.is_ascii_hexdigit()) { c.to_lowercase() } else { "#1d1b26".to_string() }
    }

    /// Makes the pictures on the right again when the grid or the way it paints changed.
    fn refresh(&self, ctx: &Context, f: &mut Form) {
        let mut h = DefaultHasher::new();
        (&f.grid.rgba, f.grid.w, f.grid.h, f.colour).hash(&mut h);
        let key = h.finish();
        if f.preview.as_ref().is_some_and(|p| p.0 == key) {
            return;
        }
        f.preview = stamp_from_grid(&f.grid, f.colour).filter(|_| !is_empty(&f.grid)).map(|made| {
            let ink = fl_doc::colour::parse_hex(&self.lib.store.try_borrow().map(|s| s.ui().color.clone()).unwrap_or_default()).map_or([30, 30, 40], |c| [c[0], c[1], c[2]]);
            let tip = dab_picture(&made.stamp, ink, 32);
            let brush = self.lib.preview_brush(&made.stamp, made.size);
            let stroke = super::samples::dab_stroke(&brush, 200, 64, ink);
            (key, ctx.load_texture("tip-editor-dab", tip, TextureOptions::NEAREST), ctx.load_texture("tip-editor-stroke", stroke, TextureOptions::NEAREST))
        });
    }
}

/// The picture tip itself, in the colour it would be laid in, on a square of `side` pixels (the one dab).
fn dab_picture(st: &PixelStamp, ink: [u8; 3], side: usize) -> ColorImage {
    let mut img = ColorImage::filled([side, side], Color32::TRANSPARENT);
    let cols: Vec<[u8; 4]> = st.colours.iter().map(|c| parse_colour(c)).collect();
    let (ox, oy) = ((side.saturating_sub(st.w)) / 2, (side.saturating_sub(st.h)) / 2);
    for y in 0..st.h.min(side) {
        for x in 0..st.w.min(side) {
            let k = st.cells[y * st.w + x] as usize;
            if k == 0 {
                continue;
            }
            let c = cols[k - 1];
            let (rgb, a) = if st.keep { ([c[0], c[1], c[2]], c[3]) } else { (ink, if st.soft { c[3] } else { 255 }) };
            img.pixels[(oy + y) * side + ox + x] = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], a);
        }
    }
    img
}

impl Library {
    /// The brush in hand with just the picture changed, so what you see is what you will draw with: a plain brush of your own, spaced side by side.
    pub fn preview_brush(&self, stamp: &PixelStamp, size: f64) -> Value {
        let mut b = self.tools.try_borrow().map(|t| t.brush.clone()).unwrap_or(Value::Null);
        if !b.is_object() {
            b = json!({});
        }
        b["tip"] = json!("picture");
        b["picture"] = fl_import::brushes::stamp_json(stamp);
        b["size"] = json!(size);
        b["spacing"] = json!(1);
        b["scatter"] = json!(0);
        b["dynamics"] = json!([]);
        b["grain"] = Value::Null;
        b["dual"] = Value::Null;
        b["wet"] = json!(0);
        b["blend"] = json!("normal");
        b
    }

    /// Makes the edited tip the brush's tip. A first picture also sets the size that puts it down pixel for pixel, with the dabs side by side.
    pub fn apply_edited_tip(&self, stamp: &PixelStamp, size: f64) {
        let had = self.has_picture_tip();
        let mut f: Vec<(&str, Value)> = vec![("tip", json!("picture")), ("picture", fl_import::brushes::stamp_json(stamp))];
        if !had {
            f.push(("size", json!(size)));
            f.push(("spacing", json!(1)));
        }
        if let Ok(mut t) = self.tools.try_borrow_mut() {
            t.set_brush_fields(&f);
        }
    }

    /// `pixelbrush.picture.edit`: the editor, on the brush's picture tip or a blank grid.
    pub fn edit_picture_tip(&self) {
        self.tip_wants.borrow_mut().push(Wants::Edit);
    }

    /// A picture as a tip grid. Asks (once) what to make of a solid picture, and (once) about colours when there are several. Hands the grid to the
    /// editor, or says there was nothing to paint with.
    pub fn tip_grid_from_image(self: &Rc<Self>, img: super::pictures::Image) {
        let has_clear = img.rgba.chunks_exact(4).any(|p| p[3] < 255);
        let lib = self.clone();
        let img = Rc::new(img);
        let finish = move |how: &str| {
            let how = Reading::of(how);
            let grid = grid_from_picture(img.width, img.height, &img.rgba, how, has_clear);
            if is_empty(&grid) {
                lib.asks.toast("There is nothing in that picture to paint with: it is all clear, or all one flat shade.", ToastOpts { kind: Some(Kind::Warn), ..Default::default() });
                return;
            }
            if how == Reading::Colours || has_clear {
                let several = colour_count(&grid) > 1;
                let (lib2, grid2) = (lib.clone(), grid);
                let _ = lib.choices.with_choice("brush.pixelStampColours", move |v| lib2.tip_wants.borrow_mut().push(Wants::Grid(grid2.clone(), v == "own" && several)), &AskOpts { matters: Some(several), ..Default::default() });
            } else {
                lib.tip_wants.borrow_mut().push(Wants::Grid(grid, false));
            }
        };
        if has_clear {
            finish("colours");
        } else {
            let _ = self.choices.with_choice("brush.imageTipReading", move |v| finish(v), &AskOpts::default());
        }
    }
}

/// The grid drawn big, with a checkerboard under it where it is empty. Returns where the pointer is over it, in cells.
fn grid_canvas(ui: &mut egui::Ui, sk: Skin, f: &mut Form) {
    let k = ((352 / f.grid.w.max(f.grid.h)).max(6)) as f32;
    let (rect, resp) = ui.allocate_exact_size(vec2(f.grid.w as f32 * k, f.grid.h as f32 * k), Sense::click_and_drag());
    let p = ui.painter().clone();
    let ink = sk.pal.text;
    for y in 0..f.grid.h {
        for x in 0..f.grid.w {
            let r = Rect::from_min_size(rect.min + vec2(x as f32 * k, y as f32 * k), vec2(k, k));
            p.rect_filled(r, 0.0, if (x + y) % 2 == 1 { Color32::from_rgba_unmultiplied(128, 128, 128, 41) } else { Color32::from_rgba_unmultiplied(128, 128, 128, 20) });
            let c = cell_at(&f.grid, x as i64, y as i64);
            if c[3] == 0 {
                continue;
            }
            let col = if f.colour { Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]) } else { ink.gamma_multiply(c[3] as f32 / 255.0) };
            p.rect_filled(r, 0.0, col);
        }
    }
    p.rect_stroke(rect, CornerRadius::same(2), Stroke::new(1.0, sk.pal.line), StrokeKind::Outside);
    let cell = |pos: egui::Pos2| -> (i64, i64) { (((pos.x - rect.left()) / k).floor() as i64, ((pos.y - rect.top()) / k).floor() as i64) };
    let pos = ui.input(|i| i.pointer.latest_pos());
    let (down_p, down_s, press_p, press_s) = ui.input(|i| (i.pointer.button_down(PointerButton::Primary), i.pointer.button_down(PointerButton::Secondary), i.pointer.button_pressed(PointerButton::Primary), i.pointer.button_pressed(PointerButton::Secondary)));
    if f.drag.is_none() && resp.hovered() && (press_p || press_s) {
        if let Some(pos) = pos {
            let (x, y) = cell(pos);
            f.start(x, y, press_s);
        }
    } else if f.drag.is_some() {
        if !(down_p || down_s) {
            f.end();
        } else if let Some(pos) = pos {
            let (x, y) = cell(pos);
            f.move_to(x, y);
        }
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    resp.on_hover_text(format!("The brush picture, {} by {} cells. Click or drag to paint. Right-click to rub one out.", f.grid.w, f.grid.h));
}

fn body(ui: &mut egui::Ui, cx: &mut Cx, f: &mut Form, go: &mut Option<bool>, lib: &Rc<Library>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let sk = Skin::new(&pal, look);
    let inner = WIDTH - 44.0;
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 4 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Draw a picture tip", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 4.0);
        ui::words(ui, "Paint the shape of your brush on the little grid. The brush stamps it along every line you draw.", 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 10.0);
    });
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 0, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            grid_canvas(ui, sk, f);
            ui.vertical(|ui| {
                ui.set_width(inner - 380.0);
                // The brush, as it will draw.
                match &f.preview {
                    Some((_, dab, stroke)) => {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                            ui.painter().rect_filled(r, crate::app::shell::theme::control_radius(), pal.raised);
                            ui.painter().image(dab.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                            let (r, _) = ui.allocate_exact_size(vec2(stroke.size_vec2().x.min(inner - 440.0), 64.0), Sense::hover());
                            ui.painter().rect_filled(r, crate::app::shell::theme::control_radius(), pal.raised);
                            ui.painter().image(stroke.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        });
                    }
                    None => controls::tip(ui, sk, "Draw something to see the brush."),
                }
                ui.add_space(10.0);
                let tools = [(Tool::Draw, "Draw"), (Tool::Erase, "Rub out"), (Tool::Fill, "Fill")];
                controls::head(ui, sk, "Tool", None);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (i, (t, label)) in tools.iter().enumerate() {
                        let tip = match t {
                            Tool::Draw => "Click or drag to paint cells. Right-click to rub one out.",
                            Tool::Erase => "Click or drag to clear cells.",
                            Tool::Fill => "Fill the patch of matching cells you click.",
                        };
                        if chip(ui, sk, Id::unique(("tip-tool", i)), label, f.tool == *t, true).on_hover_text(tip).clicked() {
                            f.tool = *t;
                        }
                    }
                });
                ui.add_space(8.0);
                controls::head(ui, sk, "Paints", None);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if chip(ui, sk, Id::unique("tip-paints-shape"), "In my colour", !f.colour, true).on_hover_text("Only the shape counts. The brush paints it in the colour you have picked, so it works like any other brush.").clicked() {
                        f.colour = false;
                    }
                    if chip(ui, sk, Id::unique("tip-paints-own"), "Its own colours", f.colour, true).on_hover_text("The brush stamps the picture as drawn here. It needs two or more colours to look different from the other choice.").clicked() {
                        f.colour = true;
                    }
                });
                ui.add_space(8.0);
                if f.colour {
                    controls::head(ui, sk, "Colour to draw with", None);
                    ui.add_space(4.0);
                    let mut text = f.hex.clone();
                    let bad = parse_hex6(&text).is_none();
                    if controls::text_box(ui, sk, Id::unique("tip-hex"), &mut text, 110.0, true, bad, true).changed() {
                        f.hex = text.clone();
                    }
                    ui.add_space(8.0);
                }
                let o = controls::slider(ui, sk, "tip-strength", "Paint strength", f.strength, &SliderSpec::new(5.0, 100.0).step(1.0), &if f.strength == 100.0 { "Full".to_string() } else { format!("{}%", f.strength) }, true);
                if let Some(v) = o.value {
                    f.strength = v.round();
                }
                ui.add_space(6.0);
                let (w, h) = (f.grid.w as f64, f.grid.h as f64);
                let o = controls::slider(ui, sk, "tip-width", "Width", w, &SliderSpec::new(1.0, MAX_GRID as f64).step(1.0), &format!("{} cells", f.grid.w), true);
                if let Some(v) = o.value {
                    let g = resize_grid(&f.grid, v.round(), h);
                    f.commit(g);
                }
                ui.add_space(6.0);
                let o = controls::slider(ui, sk, "tip-height", "Height", h, &SliderSpec::new(1.0, MAX_GRID as f64).step(1.0), &format!("{} cells", f.grid.h), true);
                if let Some(v) = o.value {
                    let g = resize_grid(&f.grid, w, v.round());
                    f.commit(g);
                }
                if f.colour && colour_count(&f.grid) <= 1 {
                    ui.add_space(6.0);
                    controls::tip(ui, sk, "One colour only, so it paints in your colour. Add a second to keep them.");
                }
            });
        });
        ui.add_space(12.0);
        // Change the whole picture.
        let c = f.paint_cell();
        let acts: [(&str, &str); 10] = [
            ("Flip across", "Flip left to right"),
            ("Flip down", "Flip top to bottom"),
            ("Turn", "Turn a quarter clockwise"),
            ("Left", "Move everything one cell left"),
            ("Right", "Move everything one cell right"),
            ("Up", "Move everything one cell up"),
            ("Down", "Move everything one cell down"),
            ("Swap paint and gaps", "Swap paint and empty, so the shape becomes the gap"),
            ("Crisp edges", "Make every shade full or empty, for crisp edges"),
            ("Clear", "Empty the whole grid"),
        ];
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (i, (label, tip)) in acts.iter().enumerate() {
                if controls::button(ui, sk, ("tip-act", i), label, false, true).on_hover_text(*tip).clicked() {
                    let g = match i {
                        0 => flip_across(&f.grid),
                        1 => flip_down(&f.grid),
                        2 => turn_right(&f.grid),
                        3 => shift(&f.grid, -1, 0),
                        4 => shift(&f.grid, 1, 0),
                        5 => shift(&f.grid, 0, -1),
                        6 => shift(&f.grid, 0, 1),
                        7 => invert_shape(&f.grid, c),
                        8 => harden(&f.grid, 128),
                        _ => new_grid(f.grid.w as f64, f.grid.h as f64),
                    };
                    f.commit(g);
                }
            }
            if controls::button(ui, sk, "tip-undo", "Undo", false, !f.past.is_empty()).on_hover_text("Undo the last change (Ctrl+Z)").clicked() {
                f.undo();
            }
            if controls::button(ui, sk, "tip-redo", "Redo", false, !f.future.is_empty()).on_hover_text("Put back what you undid (Ctrl+Shift+Z)").clicked() {
                f.redo();
            }
        });
        ui.add_space(6.0);
        // Start from something else.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if controls::button(ui, sk, "tip-from-file", "Start from a picture file...", false, true).on_hover_text("Use a picture file (PNG, GIF, JPEG, WebP or BMP) as the start. It is shrunk to fit.").clicked() {
                lib.start_from_picture_file();
            }
            if controls::button(ui, sk, "tip-from-selection", "Start from the selection", false, true).on_hover_text("Use the pixels you have selected on the layer (up to 32 by 32)").clicked() {
                f.wants_source = true;
            }
        });
        ui.add_space(8.0);
    });
    ui::line(ui, &pal, WIDTH);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        let made = stamp_from_grid(&f.grid, f.colour).filter(|_| !is_empty(&f.grid));
        let size_words = made.as_ref().map_or("Nothing drawn yet".to_string(), |m| format!("{} by {} pixels", m.stamp.w, m.stamp.h));
        ui::right_aligned(ui, inner, 36.0, |ui| {
            if ui::io_btn(ui, cx, Id::unique("tip-use"), "Use this tip", true, false) && made.is_some() {
                *go = Some(true);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("tip-cancel"), "Cancel", false, false) {
                *go = Some(false);
            }
            ui.add_space(12.0);
            ui.label(egui::RichText::new(size_words).color(pal.muted));
        });
    });
}

/// `#rrggbb` as three bytes, or none when it is not one.
fn parse_hex6(t: &str) -> Option<[u8; 3]> {
    let b = t.as_bytes();
    (b.len() == 7 && b[0] == b'#' && b[1..].iter().all(u8::is_ascii_hexdigit)).then(|| {
        let c = parse_colour(t);
        [c[0], c[1], c[2]]
    })
}

impl Library {
    /// "Start from a picture file..." inside the editor: asks for a picture and hands its grid back to the open editor.
    pub fn start_from_picture_file(self: &Rc<Self>) {
        if let Some(img) = self.ask_image_pub() {
            self.tip_grid_from_image(img);
        }
    }

    /// `pixelbrush.picture.file`: a picture file becomes a grid in the editor, so it can be tidied before it is the tip.
    pub fn picture_tip_from_file(self: &Rc<Self>) -> bool {
        match self.ask_image_pub() {
            Some(img) => {
                self.tip_grid_from_image(img);
                true
            }
            None => false,
        }
    }
}

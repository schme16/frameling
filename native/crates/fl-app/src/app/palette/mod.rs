//! The Palette panel (`src/pixel/PalettePanel.tsx`, `PaintWells.tsx`): the document's pixel art palette laid out in ramps. Click a colour to paint
//! with it; drag to reorder; right-click for more. Also the palette lock for the active pixel layer, the starter palettes and palette files
//! (`.gpl`, `.hex`, `.pal`). The maths is `fl_pixel::palette`, held to today's; what it does to the document is `ops.rs`, one undo step each.
//!
//! Adobe `.ase` swatch files load, and a picture's best colours can become the palette (a PNG, until the picture import brings the other kinds).
//! A palette colour is changed in a colour picker window (the square, the hue and opacity strips, and a hex box).

#![allow(deprecated)]

pub mod commands;
pub mod ops;
pub mod recent;

use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::draw::pixel::block_shared;
use crate::app::draw::edit::active_drawing_plain;
use crate::app::shell::menu_ui::{self, Node};
use crate::app::shell::pointer::PointerExt;
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{layout, select_height, themed_scroll, with_alpha};
use crate::app::colours::gradients::{Ctx, Well};
use crate::app::colours::Recent;
use egui::{pos2, vec2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::choices::{AskOpts, Choices};
use fl_doc::colour::parse_hex;
use fl_doc::jv::{list, s};
use fl_doc::store::Store;
use fl_pixel::palette::{colour_use, insert_colour, make_ramp, move_colour, ramps, remove_colour, starter_palettes, toggle_ramp_start, Palette, MAX_PALETTE};
use fl_pixel::palette_io::{palette_from_pixels, parse_palette_file, Format};
use fl_pixel::quantise::{clamp_colours, DEFAULT_COLOURS, MAX_COLOURS, MIN_COLOURS};
use std::cell::RefCell;
use std::rc::Rc;

const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
const CHIP: f32 = 26.0;
const CHIP_GAP: f32 = 4.0;
const RAMP_GAP: f32 = 20.0;
/// In a wide room: the buttons' column, and the most the colours take beside it.
const SIDE_W: f32 = 300.0;
const LEFT_MAX: f32 = 560.0;

enum Act {
    /// The box in front (colour A, or colour B when it is in front) takes this colour.
    Pick(String),
    UseAsStroke(String),
    UseAsFill(String),
    SetColour(usize, String),
    Move(usize, usize),
    Remove(usize),
    ToggleRamp(usize),
    AddColour(String),
    AddRamp(String),
    Starter(usize),
    /// One of the recent palettes takes over.
    UseRecent(Palette),
    Load,
    Save(Format),
    FromDrawing,
    /// "From a picture...": pick a picture file, then say how many colours to take.
    FromPicture,
    /// The picture's window said go: take at most this many colours.
    TakePicture(usize),
    ToggleLock,
    Reduce,
    Rename(String),
    Swap,
    Well(&'static str),
}

/// A picture chosen for "From a picture...": straight RGBA, how many solid colours it has, and how many to take.
pub struct Picture {
    name: String,
    pixels: Vec<u8>,
    distinct: usize,
    max: usize,
}

impl Picture {
    pub fn new(name: String, pixels: Vec<u8>, distinct: usize, max: usize) -> Picture {
        Picture { name, pixels, distinct, max }
    }
}

/// What the palette commands (`commands.rs`) hand to the panel, which owns the picture window: asked in the next frame it draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Req {
    Load,
    FromPicture,
    /// Open the recent palettes list.
    Recent,
}

pub type Reqs = Rc<RefCell<Vec<Req>>>;

/// What the "in use" dots were counted from: the document, the picture and the palette.
#[derive(PartialEq)]
struct UsedKey {
    version: u64,
    loads: u64,
    blob: Option<String>,
    rgb: Vec<u8>,
}

pub struct PalettePanel {
    /// The dots' counts and what they were counted from. Counting every pixel is the slowest thing a big pixel layer has, and the
    /// panel is drawn many times a second, so the counts are kept until the document, the picture or the palette changes.
    used_cache: Option<(UsedKey, Vec<u32>)>,
    reqs: Reqs,
    choices: Choices,
    recent: Rc<RefCell<Recent>>,
    name: String,
    name_for: String,
    /// The name's box is open (opened from the pencil beside the title) and wants the keyboard.
    renaming: bool,
    focus_name: bool,
    /// The right-click menu on a colour: which colour, where, and how it is open.
    menu: Option<(usize, egui::Rect, menu_ui::State)>,
    /// The starter palettes' and the Save as menus.
    pick: Option<(&'static str, egui::Rect, menu_ui::State)>,
    /// A colour being changed: which one, and the text in the hex box.
    edit: Option<(usize, String)>,
    /// The picker in the window that changes a colour.
    picker: Option<fl_doc::colour::Picker>,
    /// A picture waiting to become the palette: its pixels, its name, and the most colours to take.
    picture: Option<Picture>,
    drag: Option<usize>,
    /// How tall the body was last time, so a section of Properties is as tall as the palette needs: no cut-off colours, no empty gap.
    height: f32,
    /// The Pixel workspace is showing: colours A and B sit at the top of the Palette.
    wells: Rc<std::cell::Cell<bool>>,
    /// The colour boxes' gradients, so a colour picked here reaches the picked vector shapes the way the Colours panel's does.
    grad: crate::app::colours::gradients::Handle,
    /// The recent palettes list is open, under the button that opens it (where it was last drawn).
    recent_open: bool,
    recent_at: Option<Rect>,
}

impl PalettePanel {
    /// How many pixels of the drawing use each palette colour, counted again only when something it depends on changed.
    fn used_colours(&mut self, st: &Store, d: &serde_json::Value, rgb: Vec<u8>) -> Vec<u32> {
        let key = UsedKey { version: st.doc_version, loads: st.loads, blob: d.get("pixels").and_then(|p| p.get("$blob")).and_then(|b| b.as_str()).map(String::from), rgb };
        if let Some((k, used)) = &self.used_cache {
            if *k == key {
                return used.clone();
            }
        }
        let used = colour_use(&block_shared(d, &st.blobs), &key.rgb);
        self.used_cache = Some((key, used.clone()));
        used
    }

    /// Shares the queue the palette commands use for what needs the panel's window.
    pub fn with_reqs(mut self, reqs: Reqs) -> PalettePanel {
        self.reqs = reqs;
        self
    }

    pub fn new(choices: Choices, recent: Rc<RefCell<Recent>>, wells: Rc<std::cell::Cell<bool>>, grad: crate::app::colours::gradients::Handle) -> PalettePanel {
        PalettePanel { grad, used_cache: None, reqs: Default::default(), wells, choices, recent, name: String::new(), name_for: String::new(), renaming: false, focus_name: false, menu: None, pick: None, edit: None, picker: None, picture: None, drag: None, height: 260.0, recent_open: false, recent_at: None }
    }
}

fn same(a: &str, b: &str) -> bool {
    a.len() >= 7 && b.len() >= 7 && a[..7].eq_ignore_ascii_case(&b[..7])
}

/// A letter colour that reads on a box of this colour (None is the empty checker).
fn letter_colour(rgba: Option<[u8; 4]>, s: Skin) -> Color32 {
    let Some(c) = rgba else { return s.pal.text };
    let al = c[3] as f32 / 255.0;
    let back = s.pal.panel;
    let mix = |ch: u8, b: u8| ch as f32 * al + b as f32 * (1.0 - al);
    let lum = 0.299 * mix(c[0], back.r()) + 0.587 * mix(c[1], back.g()) + 0.114 * mix(c[2], back.b());
    if lum > 150.0 { Color32::from_black_alpha(200) } else { Color32::from_white_alpha(230) }
}

fn paint_chip(ui: &mut Ui, s: Skin, r: Rect, colour: &str, on: bool, over: bool) {
    let rad = CornerRadius::same(4);
    let rgba = parse_hex(colour).unwrap_or([0, 0, 0, 255]);
    controls::paint_chip(ui.painter(), r, rad, rgba, s.pal);
    ui.painter().rect_stroke(r, rad, Stroke::new(1.0, with_alpha(s.pal.text, 0.18)), StrokeKind::Inside);
    if on {
        ui.painter().rect_stroke(r.expand(3.0), CornerRadius::same(6), Stroke::new(2.0, s.pal.chosen_bg), StrokeKind::Outside);
    }
    if over {
        ui.painter().line_segment([pos2(r.left() - 3.0, r.top()), pos2(r.left() - 3.0, r.bottom())], Stroke::new(3.0, s.pal.chosen_bg));
    }
}

impl Panel for PalettePanel {
    fn id(&self) -> &str {
        "palette"
    }
    fn title(&self) -> &str {
        "Palette"
    }
    fn icon(&self) -> &str {
        "palette"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let mut acts: Vec<Act> = Vec::new();
        let out = themed_scroll(ui, &pal, "palette-scroll", |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let skin = Skin::new(&pal, cx.look);
                self.body(ui, cx, skin, &mut acts);
            });
        });
        // Whole pixels, and only a real change: half a pixel of noise would ask for a frame for ever.
        let used = out.content_size.y.ceil();
        if used > 0.0 && (used - self.height).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
        let store = cx.store.clone();
        for r in std::mem::take(&mut *self.reqs.borrow_mut()) {
            acts.push(match r {
                Req::Load => Act::Load,
                Req::FromPicture => Act::FromPicture,
                Req::Recent => {
                    self.recent_open = true;
                    continue;
                }
            });
        }
        for a in acts {
            self.apply(a, &store, cx);
        }
    }
}

impl PalettePanel {
    fn body(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, acts: &mut Vec<Act>) {
        let (palette, stroke, fill, front, wells, layer, used, has_drawing, active_well) = {
            let st = cx.store.borrow();
            let ui_ = st.ui();
            let doc = st.doc();
            let palette = ops::doc_palette(doc);
            let layer = fl_doc::doc::find_layer(doc, ui_.active_layer_id.as_deref()).or_else(|| list(doc, "layers").last()).filter(|l| s_kind(l) == Some("pixel")).cloned();
            let drawing = layer.as_ref().and_then(|_| active_drawing_plain(doc, ui_.active_layer_id.as_deref(), ui_.frame)).filter(|d| s_kind(d) == Some("pixel"));
            let used = drawing.map(|d| self.used_colours(&st, d, palette.rgb())).unwrap_or_default();
            let front = if ui_.active_well == "fill" { ui_.fill_color.clone().unwrap_or_default() } else { ui_.color.clone() };
            (palette, ui_.color.clone(), ui_.fill_color.clone(), front, self.wells.get(), layer, used, drawing.is_some(), ui_.active_well.clone())
        };
        if self.name_for != palette.name {
            self.name = palette.name.clone();
            self.name_for = palette.name.clone();
        }
        // In a wide room the colours are on the left and the buttons beside them; in a narrow one the buttons come under.
        let mut two = crate::app::dock::flow::Two::new(ui, LEFT_MAX, 300.0, SIDE_W, SIDE_W);
        {
            let ui = two.left(ui);
            if wells {
                self.wells(ui, s, &stroke, fill.as_deref(), &active_well, acts);
                ui.add_space(GAP);
            }
            // The name, set as a title with a small pencil beside it (the box only opens from the pencil), and how many colours.
            ui.horizontal(|ui| {
                let w = ui.available_width() - 40.0;
                if self.renaming {
                    let r = controls::text_box(ui, s, Id::new("palette-name"), &mut self.name, w, false, false, true);
                    if self.focus_name {
                        r.request_focus();
                        self.focus_name = false;
                    }
                    let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    if cancel {
                        self.name = palette.name.clone();
                        self.renaming = false;
                    } else if r.lost_focus() {
                        let n = self.name.trim().to_string();
                        if !n.is_empty() && n != palette.name {
                            acts.push(Act::Rename(n));
                        } else {
                            self.name = palette.name.clone();
                        }
                        self.renaming = false;
                    }
                } else {
                    let g = crate::app::shell::widgets::layout_fit(ui.painter(), &palette.name, font(s.look, 800, s.look.metrics().fs + 2.0), s.pal.text, (w - 32.0).max(40.0), false);
                    let (rt, _) = ui.allocate_exact_size(vec2(g.size().x, 30.0), Sense::hover());
                    ui.painter().galley(pos2(rt.left(), rt.center().y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
                    let (re, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                    let resp = resp.hand();
                    if resp.hovered() {
                        ui.painter().rect_filled(re, CornerRadius::same(s.look.metrics().radius_small.round() as u8), s.pal.hover_bg);
                    }
                    cx.shell.icons_mut().paint_at(ui, "pencil", re.center(), 14.0, s.pal.muted);
                    if resp.tip("Rename this palette").clicked() {
                        self.renaming = true;
                        self.focus_name = true;
                    }
                    // The count sits at the right edge, whatever the title took.
                    ui.add_space((w - g.size().x - 26.0 - ui.spacing().item_spacing.x * 2.0).max(0.0));
                }
                let g = layout(ui.painter(), &palette.colors.len().to_string(), font(s.look, 700, s.look.metrics().fs_small), s.pal.muted);
                let (rc, resp) = ui.allocate_exact_size(vec2(36.0, 24.0), Sense::hover());
                ui.painter().galley(pos2(rc.right() - g.size().x, rc.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                resp.tip("Colours in this palette");
            });
            ui.add_space(GAP);
            // The colours, a ramp to a row.
            let mut over: Option<usize> = None;
            let mut released = ui.input(|i| i.pointer.any_released());
            // Ramps side by side when the room has space for more than one, so a wide dock is not four skinny rows.
            let all = ramps(&palette);
            let w_all = ui.available_width();
            let longest = all.iter().map(|(a, b)| b - a).max().unwrap_or(1).max(1);
            let ramp_w = longest as f32 * (CHIP + CHIP_GAP) - CHIP_GAP;
            let cols = crate::app::dock::flow::cols_for(w_all, ramp_w, ramp_w, RAMP_GAP, all.len()).n;
            let cw = if cols > 1 { ramp_w } else { w_all };
            let per = (((cw + CHIP_GAP) / (CHIP + CHIP_GAP)).floor() as usize).max(1);
            for chunk in all.chunks(cols) {
                let heads: Vec<Option<std::sync::Arc<egui::Galley>>> = chunk.iter().map(|(rs, _)| palette.ramp_names.get(rs).map(|n| layout(ui.painter(), n, font(s.look, 700, s.look.metrics().fs_small), s.pal.muted))).collect();
                let head_h = |h: &Option<std::sync::Arc<egui::Galley>>| h.as_ref().map_or(0.0, |g| g.size().y + 2.0);
                let tall = chunk.iter().zip(&heads).map(|((rs, re), h)| head_h(h) + (re - rs).div_ceil(per) as f32 * (CHIP + CHIP_GAP) - CHIP_GAP).fold(0.0, f32::max);
                let (row, _) = ui.allocate_exact_size(vec2(w_all, tall), Sense::hover());
                for (ci, ((rs, re), head)) in chunk.iter().zip(heads).enumerate() {
                    let (rs, re) = (*rs, *re);
                    let origin = row.min + vec2(ci as f32 * (cw + RAMP_GAP), 0.0);
                    let top = origin + vec2(0.0, head_h(&head));
                    if let Some(g) = head {
                        ui.painter().galley(origin, g, Color32::PLACEHOLDER);
                    }
                    let n = re - rs;
                    for k in 0..n {
                        let i = rs + k;
                        let c = &palette.colors[i];
                        let r = Rect::from_min_size(top + vec2((k % per) as f32 * (CHIP + CHIP_GAP), (k / per) as f32 * (CHIP + CHIP_GAP)), vec2(CHIP, CHIP));
                        let resp = ui.interact(r, Id::new(("palette-chip", i)), Sense::click_and_drag()).hand();
                        let on = same(c, &front);
                        let dragging_over = self.drag.is_some_and(|d| d != i) && resp.hovered();
                        if dragging_over {
                            over = Some(i);
                        }
                        let rr = if resp.hovered() && self.drag.is_none() { Rect::from_center_size(r.center(), r.size() * 1.12) } else { r };
                        paint_chip(ui, s, rr, c, on, dragging_over);
                        if used.get(i).copied().unwrap_or(0) > 0 {
                            let lum = parse_hex(c).map(|v| 0.299 * v[0] as f64 + 0.587 * v[1] as f64 + 0.114 * v[2] as f64).unwrap_or(0.0);
                            ui.painter().circle_filled(pos2(rr.right() - 5.0, rr.bottom() - 5.0), 2.5, if lum > 140.0 { Color32::from_black_alpha(190) } else { Color32::from_white_alpha(220) });
                        }
                        if resp.drag_started() {
                            self.drag = Some(i);
                        }
                        // Carried to the page, it opens the colour wheel to be pinned on a place.
                        crate::app::wheel::edit::source(&resp, || crate::app::wheel::edit::Payload::Colour(c.clone()));
                        if resp.clicked() {
                            acts.push(Act::Pick(c.clone()));
                        }
                        if resp.double_clicked() {
                            self.edit = Some((i, c.clone()));
                        }
                        if resp.secondary_clicked() {
                            self.menu = Some((i, Rect::from_min_size(resp.interact_pointer_pos().unwrap_or(r.center()), vec2(1.0, 1.0)), menu_ui::State { open: Some(0), ..Default::default() }));
                        }
                        let nm = palette.names.as_ref().and_then(|n| n.get(i)).filter(|n| !n.is_empty());
                        resp.tip(&format!("{}{}. Click to paint with it, double-click to change it, right-click for more.", nm.map(|n| format!("{n}, ")).unwrap_or_default(), c));
                    }
                }
                ui.add_space(6.0);
            }
            if released {
                if let (Some(from), Some(to)) = (self.drag.take(), over) {
                    acts.push(Act::Move(from, to));
                }
                released = false;
            }
            let _ = released;
        }
        {
            let ui = two.right(ui);
            // Which colour a locked layer paints with.
            let locked = layer.as_ref().is_some_and(|l| fl_doc::jv::has(l, "paletteLock"));
            if locked {
                if let Some(ix) = super::draw::pixel::commands::palette_index_of(&palette, &front) {
                    let exact = same(&palette.colors[ix], &front);
                    controls::tip(ui, s, &if exact { format!("Painting with colour {} (index {ix})", ix + 1) } else { format!("Snaps to colour {} (index {ix})", ix + 1) });
                    ui.add_space(GAP);
                }
            }
            // Add colours.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                let has = palette.colors.iter().any(|c| same(c, &front));
                if controls::button_padded(ui, s, "palette-add", "+ Add colour", false, !has && palette.colors.len() < MAX_PALETTE, 30.0).on_hover_text(if has { "The current colour is already in the palette" } else { "Add the current colour to the end of the palette" }).clicked() {
                    acts.push(Act::AddColour(front.clone()));
                }
                if controls::button_padded(ui, s, "palette-ramp", "+ Add ramp", false, palette.colors.len() <= 251, 30.0).on_hover_text("Add five shades of the current colour, dark to light, as a new ramp").clicked() {
                    acts.push(Act::AddRamp(front.clone()));
                }
            });
            ui.add_space(GAP);
            // Starter palettes, files and where to take colours from.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                let any_recent = !recent::others(&recent::list(), &palette).is_empty();
                let r = controls::button_padded(ui, s, "palette-recent", "Recent...", false, any_recent, 30.0).on_hover_text(if any_recent { "Swap back to a palette you used lately" } else { "Palettes you switch to land here, so you can swap back in a click" });
                self.recent_at = Some(r.rect);
                if r.clicked() {
                    self.recent_open = !self.recent_open;
                }
                let r = menu_button(ui, s, "palette-starters", "Starter palettes...", "Ready-made palettes to start from");
                if r.clicked() {
                    self.pick = Some(("starters", r.rect, menu_ui::State { open: Some(0), ..Default::default() }));
                }
                if controls::button_padded(ui, s, "palette-load", "Load...", false, true, 30.0).on_hover_text("Load a palette: .gpl, .hex, .pal, Adobe swatches (.ase) or a picture").clicked() {
                    acts.push(Act::Load);
                }
                let r = menu_button(ui, s, "palette-save", "Save as...", "Save this palette as a file");
                if r.clicked() {
                    self.pick = Some(("save", r.rect, menu_ui::State { open: Some(0), ..Default::default() }));
                }
                if controls::button_padded(ui, s, "palette-from-drawing", "From drawing", false, has_drawing, 30.0).on_hover_text("Make a palette from the colours in the drawing on this frame").clicked() {
                    acts.push(Act::FromDrawing);
                }
                if controls::button_padded(ui, s, "palette-from-picture", "From a picture...", false, true, 30.0).on_hover_text("Take the colours of a picture and make a palette from them").clicked() {
                    acts.push(Act::FromPicture);
                }
            });
            ui.add_space(GAP);
            // The palette lock.
            if layer.is_some() {
                if controls::toggle(ui, s, "palette-lock", "Lock this layer to the palette", locked, true) {
                    acts.push(Act::ToggleLock);
                }
                ui.add_space(4.0);
                ui.add_space(GAP);
                if controls::button(ui, s, "palette-reduce", "Reduce this frame to the palette", true, has_drawing).on_hover_text("Change every pixel on this frame to its nearest palette colour").clicked() {
                    acts.push(Act::Reduce);
                }
            } else {
                controls::tip(ui, s, "Pick a pixel layer to use the lock and shading.");
            }
            self.menus(ui, cx, &palette, acts);
            self.recent_list(ui, s, &palette, acts);
            self.hex_box(ui, cx, s, &palette, acts);
            self.picture_window(ui, s, acts);
        }
        two.finish(ui);
    }

    /// Colours A and B: the two boxes at the top of the Palette in the Pixel workspace. A is in front, B is behind.
    fn wells(&mut self, ui: &mut Ui, s: Skin, paint: &str, back: Option<&str>, active: &str, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            let (area, _) = ui.allocate_exact_size(vec2(72.0, 64.0), Sense::hover());
            let back_r = Rect::from_min_size(area.min + vec2(24.0, 18.0), vec2(40.0, 40.0));
            let paint_r = Rect::from_min_size(area.min + vec2(2.0, 2.0), vec2(40.0, 40.0));
            for (r, colour, which, name) in [(back_r, back, "fill", "B"), (paint_r, Some(paint), "stroke", "A")] {
                let resp = ui.interact(r, Id::new(("well", which)), Sense::click()).hand();
                let rad = CornerRadius::same(6);
                match colour.filter(|c| !c.is_empty()).and_then(parse_hex) {
                    Some(c) => controls::paint_chip(ui.painter(), r, rad, c, s.pal),
                    None => {
                        controls::paint_checker(ui.painter(), r, rad, s.pal);
                        ui.painter().line_segment([r.left_bottom(), r.right_top()], Stroke::new(2.0, s.pal.danger));
                    }
                }
                let on = active == which;
                ui.painter().rect_stroke(r, rad, Stroke::new(if on { 2.0 } else { 1.0 }, if on { s.pal.chosen_bg } else { s.pal.line }), StrokeKind::Inside);
                if resp.clicked() {
                    acts.push(Act::Well(which));
                }
                let words = colour.filter(|c| !c.is_empty()).unwrap_or("none");
                ui.painter().text(if which == "stroke" { r.left_top() + vec2(5.0, 3.0) } else { r.right_bottom() - vec2(5.0, 3.0) }, if which == "stroke" { egui::Align2::LEFT_TOP } else { egui::Align2::RIGHT_BOTTOM }, name, font(s.look, 800, 12.0), letter_colour(colour.filter(|c| !c.is_empty()).and_then(parse_hex), s));
                resp.tip(&format!("Colour {name}: {words}. Click to pick another in the Colours panel."));
            }
            ui.add_space(8.0);
            ui.vertical(|ui| {
                if controls::button(ui, s, "palette-swap", "Swap (X)", false, back.is_some_and(|b| !b.is_empty())).on_hover_text("Swap colours A and B (X)").clicked() {
                    acts.push(Act::Swap);
                }
            });
        });
    }

    fn menus(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, palette: &Palette, acts: &mut Vec<Act>) {
        let look = cx.look;
        if let Some((i, anchor, mut st)) = self.menu.take() {
            let Some(c) = palette.colors.get(i).cloned() else { return };
            let front = {
                let b = cx.store.borrow();
                if b.ui().active_well == "fill" { b.ui().fill_color.clone().unwrap_or_default() } else { b.ui().color.clone() }
            };
            let starts = palette.ramps.contains(&i);
            let cmd = |id: &str, label: String, enabled: bool| Node::Command { id: id.into(), label, caps: vec![], enabled, checked: false, why: None };
            let rows = vec![
                Node::Heading(c.clone()),
                cmd("stroke", "Use for colour A".into(), true),
                cmd("fill", "Use for colour B".into(), true),
                cmd("edit", "Change colour...".into(), true),
                cmd("current", format!("Set to the current colour ({front})"), !same(&front, &c) && !front.is_empty()),
                if i > 0 { cmd("ramp", if starts { "Join the ramp before".into() } else { "Start a new ramp here".into() }, true) } else { Node::Separator },
                cmd("remove", "Remove from palette".into(), palette.colors.len() > 1),
            ];
            let res = menu_ui::dropdown(ui.ctx(), &mut st, anchor, &rows, &cx.pal, look, cx.shell.icons_mut(), &[anchor]);
            match res.run.as_deref() {
                Some("stroke") => acts.push(Act::UseAsStroke(c)),
                Some("fill") => acts.push(Act::UseAsFill(c)),
                Some("edit") => self.edit = Some((i, c)),
                Some("current") => acts.push(Act::SetColour(i, front)),
                Some("ramp") => acts.push(Act::ToggleRamp(i)),
                Some("remove") => acts.push(Act::Remove(i)),
                _ => {
                    if st.open.is_some() {
                        self.menu = Some((i, anchor, st));
                    }
                }
            }
        }
        if let Some((which, anchor, mut st)) = self.pick.take() {
            let rows: Vec<Node> = if which == "starters" {
                starter_palettes().iter().enumerate().map(|(i, p)| Node::Command { id: i.to_string(), label: format!("{} ({})", p.palette.name, p.palette.colors.len()), caps: vec![], enabled: true, checked: false, why: Some(p.blurb.clone()) }).collect()
            } else {
                [("gpl", "GIMP palette (.gpl)"), ("hex", "Hex list (.hex)"), ("pal", "JASC palette (.pal)")].iter().map(|(id, l)| Node::Command { id: id.to_string(), label: l.to_string(), caps: vec![], enabled: true, checked: false, why: None }).collect()
            };
            let res = menu_ui::dropdown(ui.ctx(), &mut st, anchor, &rows, &cx.pal, look, cx.shell.icons_mut(), &[anchor]);
            match res.run.as_deref() {
                Some(id) if which == "starters" => acts.push(Act::Starter(id.parse().unwrap_or(0))),
                Some("gpl") => acts.push(Act::Save(Format::Gpl)),
                Some("hex") => acts.push(Act::Save(Format::Hex)),
                Some("pal") => acts.push(Act::Save(Format::Pal)),
                _ => {
                    if st.open.is_some() {
                        self.pick = Some((which, anchor, st));
                    }
                }
            }
        }
    }

    /// A small box to type a colour into (the colour picker window for one palette colour is not here yet).
    /// The window that changes one palette colour: the square, the hue and opacity strips, and a hex box.
    fn hex_box(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, palette: &Palette, acts: &mut Vec<Act>) {
        use crate::app::colours::picker_paint as paint;
        use fl_doc::colour as c;
        let Some((i, mut text)) = self.edit.take() else { return };
        let mut done = false;
        let mut keep = true;
        let picker = self.picker.get_or_insert_with(|| c::Picker::new(&text));
        let mut typed = false;
        egui::Window::new(format!("Palette colour {}", i + 1)).id(Id::new("palette-hex")).collapsible(false).resizable(false).show(ui.ctx(), |ui| {
            ui.set_width(240.0);
            let w = ui.available_width();
            let byte = c::alpha_byte(&text);
            let id = Id::new("palette-picker");
            let mut sent: Option<String> = None;
            let (sq, _) = ui.allocate_exact_size(vec2(w, 128.0), Sense::hover());
            let resp = ui.interact(sq, id.with("sv"), Sense::click_and_drag());
            if resp.dragged() || resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    sent = Some(picker.drag_square(((p.x - sq.left()) / sq.width()).clamp(0.0, 1.0) as f64, ((p.y - sq.top()) / sq.height()).clamp(0.0, 1.0) as f64, byte, true));
                }
            }
            paint::square(ui, s, sq, picker.hsv);
            ui.add_space(10.0);
            let (hr, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
            let resp = ui.interact(hr.expand2(vec2(0.0, 3.0)), id.with("hue"), Sense::click_and_drag());
            if resp.dragged() || resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    sent = Some(picker.drag_hue(((p.x - hr.left()) / hr.width()).clamp(0.0, 1.0) as f64, byte, true));
                }
            }
            paint::hue_strip(ui, s, hr, picker.hsv);
            ui.add_space(10.0);
            let (or, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
            let resp = ui.interact(or.expand2(vec2(0.0, 3.0)), id.with("opacity"), Sense::click_and_drag());
            if resp.dragged() || resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    sent = Some(picker.drag_opacity(((p.x - or.left()) / or.width()).clamp(0.0, 1.0) as f64));
                }
            }
            paint::opacity_strip(ui, s, or, &text);
            ui.add_space(8.0);
            controls::tip(ui, s, &format!("Opacity {}%. A palette colour with less than 100% paints see-through, by exactly that much.", c::alpha_percent(&text)));
            ui.add_space(6.0);
            if let Some(v) = sent {
                text = v;
            }
            let bad = parse_hex(&text).is_none();
            let before = text.clone();
            let r = controls::text_box(ui, s, Id::new("palette-hex-text"), &mut text, 160.0, true, bad, true);
            if r.changed() || text != before {
                typed = true;
            }
            let ok = parse_hex(&text).is_some();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if controls::button(ui, s, "palette-hex-ok", "Change", false, ok).clicked() || (ok && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    done = true;
                }
                if controls::button(ui, s, "palette-hex-cancel", "Cancel", false, true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    keep = false;
                }
            });
        });
        // Typing in the hex box moves the picker to that colour.
        if typed && parse_hex(&text).is_some() {
            picker.follow(&text);
        }
        let _ = (cx, palette);
        if done {
            self.picker = None;
            acts.push(Act::SetColour(i, text.to_lowercase()));
        } else if keep {
            self.edit = Some((i, text));
        } else {
            self.picker = None;
        }
    }

    /// The window that asks how many colours to take from the picture: the most there can be, with what it would make.
    /// The recent palettes, each a name and a strip of its colours; a click swaps to it.
    fn recent_list(&mut self, ui: &mut Ui, s: Skin, palette: &Palette, acts: &mut Vec<Act>) {
        if !self.recent_open {
            return;
        }
        let list = recent::others(&recent::list(), palette);
        let Some(at) = self.recent_at else { return };
        if list.is_empty() {
            self.recent_open = false;
            return;
        }
        let (w, row_h) = (280.0, 46.0);
        let h = 12.0 + list.len() as f32 * row_h;
        let spot = crate::app::shell::place::place_at(at.left_bottom() + vec2(0.0, 4.0), vec2(w, h), ui.ctx().content_rect(), crate::app::shell::place::EDGE).rect;
        let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
        let mut chosen = None;
        let area = egui::Area::new(Id::new("palette-recent-list")).order(egui::Order::Foreground).fixed_pos(spot.min).show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(spot.size(), Sense::hover());
            let p = ui.painter();
            p.rect_filled(r, rad, s.pal.raised);
            p.rect_stroke(r, rad, Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
            for (i, pal) in list.iter().enumerate() {
                let row = Rect::from_min_size(pos2(r.left() + 6.0, r.top() + 6.0 + i as f32 * row_h), vec2(w - 12.0, row_h));
                let resp = ui.interact(row, Id::new(("palette-recent", i)), Sense::click()).hand();
                if resp.hovered() {
                    p.rect_filled(row, rad, s.pal.hover_bg);
                }
                let name = if pal.name.is_empty() { "Unnamed palette" } else { pal.name.as_str() };
                let n = pal.colors.len();
                p.text(pos2(row.left() + 8.0, row.top() + 6.0), egui::Align2::LEFT_TOP, format!("{name}  ({n} colour{})", if n == 1 { "" } else { "s" }), font(s.look, 600, s.look.metrics().fs), s.pal.text);
                // The colours in a strip, squeezed to fit.
                let strip = Rect::from_min_size(pos2(row.left() + 8.0, row.top() + 26.0), vec2(row.width() - 16.0, 12.0));
                let shown = n.min(64).max(1);
                let cw = strip.width() / shown as f32;
                for (k, col) in pal.colors.iter().take(shown).enumerate() {
                    let rgba = parse_hex(col).unwrap_or([0, 0, 0, 255]);
                    p.rect_filled(Rect::from_min_size(pos2(strip.left() + k as f32 * cw, strip.top()), vec2(cw.ceil(), 12.0)), 0.0, Color32::from_rgb(rgba[0], rgba[1], rgba[2]));
                }
                p.rect_stroke(strip, 0.0, Stroke::new(1.0, s.pal.line), StrokeKind::Outside);
                if resp.clicked() {
                    chosen = Some(pal.clone());
                }
            }
        });
        if let Some(p) = chosen {
            acts.push(Act::UseRecent(p));
            self.recent_open = false;
            return;
        }
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let away = ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|q| !area.response.rect.contains(q) && !at.contains(q));
        if esc || away {
            self.recent_open = false;
        }
    }

    fn picture_window(&mut self, ui: &mut Ui, s: Skin, acts: &mut Vec<Act>) {
        let Some(mut pic) = self.picture.take() else { return };
        let (mut go, mut keep) = (false, true);
        egui::Window::new("Colours of a picture").id(Id::new("palette-picture")).collapsible(false).resizable(false).pivot(egui::Align2::CENTER_CENTER).default_pos(ui.ctx().content_rect().center()).show(ui.ctx(), |ui| {
            ui.set_width(260.0);
            controls::tip(ui, s, &format!("{} has {} different colour{}. Pick the most colours to take. With fewer, the closest ones are blended into one.", pic.name, pic.distinct, if pic.distinct == 1 { "" } else { "s" }));
            ui.add_space(8.0);
            let o = controls::slider(ui, s, "palette-picture-max", "Most colours", pic.max as f64, &controls::SliderSpec::new(MIN_COLOURS as f64, MAX_COLOURS as f64).step(1.0), &format!("{}", pic.max), true);
            if let Some(v) = o.value {
                pic.max = clamp_colours(v, DEFAULT_COLOURS);
            }
            ui.add_space(8.0);
            // What it would make, as a strip of chips.
            if let Ok(p) = palette_from_pixels(&pic.pixels, &pic.name, pic.max) {
                let n = p.colors.len();
                let per = 14usize;
                for row in p.colors.chunks(per).take(6) {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
                    let cw = r.width() / per as f32;
                    for (k, col) in row.iter().enumerate() {
                        let rgba = parse_hex(col).unwrap_or([0, 0, 0, 255]);
                        ui.painter().rect_filled(Rect::from_min_size(pos2(r.left() + k as f32 * cw, r.top()), vec2(cw, 14.0)), 0.0, Color32::from_rgb(rgba[0], rgba[1], rgba[2]));
                    }
                }
                ui.add_space(4.0);
                controls::tip(ui, s, &format!("That makes a palette of {n} colour{}.", if n == 1 { "" } else { "s" }));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if controls::button(ui, s, "palette-picture-ok", "Make palette", false, true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    go = true;
                }
                if controls::button(ui, s, "palette-picture-cancel", "Cancel", false, true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    keep = false;
                }
            });
        });
        if go {
            let max = pic.max;
            self.picture = Some(pic);
            acts.push(Act::TakePicture(max));
        } else if keep {
            self.picture = Some(pic);
        }
    }

    /// A colour picked here goes into one box and, in the Vector workspaces, onto the picked shapes too, as one undo step.
    fn set_box(&self, store: &mut Store, w: Well, c: &str) {
        let mut ctx = Ctx { store, choices: &self.choices, wells: &self.grad, pixel_wells: self.wells.get() };
        ctx.set_colour_in(w, c);
        self.grad.borrow_mut().end_gesture();
    }

    fn apply(&mut self, a: Act, store: &Rc<RefCell<Store>>, cx: &mut PanelCx<'_>) {
        let say = |cx: &mut PanelCx<'_>, m: &str| cx.shell.say(m.to_string());
        let mut b = store.borrow_mut();
        let p = ops::doc_palette(b.doc());
        match a {
            Act::Pick(c) => {
                let fill = b.ui().active_well == "fill" && !self.wells.get();
                let w = if fill { Well::Fill } else { Well::Stroke };
                self.set_box(&mut b, w, &c);
                self.recent.borrow_mut().note(&c);
            }
            Act::UseAsStroke(c) => {
                self.set_box(&mut b, Well::Stroke, &c);
                self.recent.borrow_mut().note(&c);
            }
            Act::UseAsFill(c) => {
                self.set_box(&mut b, Well::Fill, &c);
                self.recent.borrow_mut().note(&c);
            }
            Act::Well(w) => b.set_ui_with(|ui| ui.active_well = w.to_string()),
            Act::Swap => {
                let mut ctx = Ctx { store: &mut b, choices: &self.choices, wells: &self.grad, pixel_wells: self.wells.get() };
                ctx.swap_boxes();
            }
            Act::SetColour(i, c) => {
                let Some(old) = p.colors.get(i).cloned() else { return };
                if old.eq_ignore_ascii_case(&c) {
                    return;
                }
                let (a, bb) = (parse_hex(&old), parse_hex(&c));
                let only_opacity = solid_same(&old, &c);
                let uses = a.is_some_and(|a| ops::doc_uses(&b, [a[0], a[1], a[2]]));
                if only_opacity || !uses || bb.is_none() {
                    ops::apply_colour_change(&mut b, i, &c, false);
                    return;
                }
                drop(b);
                let (st2, ch) = (store.clone(), self.choices.clone());
                let _ = ch.with_choice(
                    "palette.recolour",
                    move |v| {
                        if let Ok(mut b) = st2.try_borrow_mut() {
                            ops::apply_colour_change(&mut b, i, &c, v == "recolour");
                        }
                    },
                    &AskOpts::default(),
                );
            }
            Act::Move(from, to) => {
                let q = move_colour(&p, from, to as i64);
                ops::set_doc_palette(&mut b, &q, "Move palette colour", None);
            }
            Act::Remove(i) => {
                let q = remove_colour(&p, i);
                ops::set_doc_palette(&mut b, &q, "Remove palette colour", None);
            }
            Act::ToggleRamp(i) => {
                let q = toggle_ramp_start(&p, i);
                ops::set_doc_palette(&mut b, &q, "Change ramps", None);
            }
            Act::AddColour(c) => {
                let q = insert_colour(&p, &c, p.colors.len() as i64 - 1);
                ops::set_doc_palette(&mut b, &q, "Add palette colour", None);
            }
            Act::AddRamp(c) => {
                let start = p.colors.len();
                let mut q = p.clone();
                q.colors.extend(make_ramp(&c, 5));
                if start > 0 {
                    q.ramps.push(start);
                }
                ops::set_doc_palette(&mut b, &q, "Add ramp", None);
            }
            Act::Starter(i) => {
                if let Some(sp) = starter_palettes().get(i) {
                    ops::switch_palette(&mut b, &sp.palette, "Use starter palette");
                }
            }
            Act::UseRecent(q) => ops::switch_palette(&mut b, &q, "Use a recent palette"),
            Act::Rename(n) => {
                let q = Palette { name: n, ..p };
                ops::set_doc_palette(&mut b, &q, "Rename palette", None);
            }
            Act::ToggleLock => {
                let Some(id) = fl_doc::doc::find_layer(b.doc(), b.ui().active_layer_id.as_deref()).or_else(|| list(b.doc(), "layers").last()).and_then(|l| s(l, "id")).map(String::from) else { return };
                if let Some(m) = ops::toggle_lock(&mut b, &id) {
                    drop(b);
                    say(cx, m);
                }
            }
            Act::Reduce => {
                let r = ops::reduce_frame(&mut b);
                drop(b);
                if let Err(m) = r {
                    say(cx, m);
                }
            }
            Act::FromDrawing => {
                let r = ops::palette_from_drawing(&b);
                match r {
                    Ok(q) => {
                        let n = q.colors.len();
                        ops::switch_palette(&mut b, &q, "Palette from drawing");
                        drop(b);
                        say(cx, &format!("Made a palette of {n} colour{} from this drawing.", if n == 1 { "" } else { "s" }));
                    }
                    Err(m) => {
                        drop(b);
                        say(cx, &m);
                    }
                }
            }
            Act::FromPicture => {
                drop(b);
                let Some(path) = crate::app::files::picker::Picker::new().add_filter("Pictures", &["png", "apng", "gif", "webp", "jpg", "jpeg", "bmp"]).set_title("Take the colours of a picture").pick_file() else { return };
                match ops::picture_to_ask(&path) {
                    Ok(pic) => self.picture = Some(pic),
                    Err(m) => say(cx, &m),
                }
            }
            Act::TakePicture(max) => {
                let Some(pic) = self.picture.take() else { return };
                match palette_from_pixels(&pic.pixels, &pic.name, max) {
                    Ok(q) => {
                        let n = q.colors.len();
                        ops::switch_palette(&mut b, &q, "Palette from picture");
                        drop(b);
                        say(cx, &format!("Made a palette of {n} colour{} from {}.", if n == 1 { "" } else { "s" }, pic.name));
                    }
                    Err(m) => {
                        drop(b);
                        say(cx, &m);
                    }
                }
            }
            Act::Load => {
                drop(b);
                let Some(path) = crate::app::files::picker::Picker::new().add_filter("Palettes and pictures", &["gpl", "hex", "pal", "txt", "ase", "png", "apng", "gif", "webp", "jpg", "jpeg", "bmp"]).set_title("Load palette").pick_file() else { return };
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let lower = name.to_lowercase();
                if fl_import::picture::picture_ext(&lower) {
                    match ops::picture_to_ask(&path) {
                        Ok(pic) => self.picture = Some(pic),
                        Err(m) => say(cx, &m),
                    }
                    return;
                }
                let read = if lower.ends_with(".ase") {
                    std::fs::read(&path).map_err(|_| "That file couldn't be read as a palette.".to_string()).and_then(|bytes| ops::swatches_to_palette(&bytes, &name))
                } else {
                    std::fs::read_to_string(&path).map_err(|_| "That file couldn't be read as a palette.".to_string()).and_then(|t| parse_palette_file(&name, &t).map(|q| (q, String::new())))
                };
                match read {
                    Ok((q, extra)) => {
                        let n = q.colors.len();
                        let label = q.name.clone();
                        ops::switch_palette(&mut store.borrow_mut(), &q, "Load palette");
                        say(cx, &format!("Loaded \"{label}\": {n} colour{}{extra}.", if n == 1 { "" } else { "s" }));
                    }
                    Err(m) => say(cx, &m),
                }
            }
            Act::Save(f) => {
                drop(b);
                say(cx, &ops::save_palette(&p, f));
            }
        }
    }
}

fn solid_same(a: &str, b: &str) -> bool {
    fl_doc::colour::solid_of(a).eq_ignore_ascii_case(&fl_doc::colour::solid_of(b))
}

fn s_kind(v: &serde_json::Value) -> Option<&str> {
    s(v, "kind")
}

/// A box that looks like a drop-down button (the text, then a chevron).
fn menu_button(ui: &mut Ui, s: Skin, id: &str, text: &str, tip: &str) -> egui::Response {
    let g = layout(ui.painter(), text, font(s.look, 400, s.look.metrics().fs), s.pal.text);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 40.0, select_height(s.look)), Sense::click());
    let resp = resp.hand();
    let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
    let hot = resp.hovered();
    let p = ui.painter();
    p.rect_filled(r, rad, s.pal.panel_2);
    p.rect_stroke(r, rad, Stroke::new(1.0, if hot { s.pal.accent } else { s.pal.line }), StrokeKind::Inside);
    p.galley(pos2(r.left() + 12.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    let c = pos2(r.right() - 14.0, r.center().y);
    p.add(egui::Shape::convex_polygon(vec![pos2(c.x - 4.0, c.y - 2.0), pos2(c.x + 4.0, c.y - 2.0), pos2(c.x, c.y + 3.0)], s.pal.muted, Stroke::NONE));
    let _ = id;
    let clicked_rect = resp.rect;
    let resp2 = resp.clone();
    resp2.tip(tip);
    let _ = clicked_rect;
    resp
}

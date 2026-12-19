//! The New drawing screen (`Welcome.tsx`): the start screen with its cards (Doodle, Square, Pixel art, Custom), the form for your
//! own size, Pick up where you left off, the recovery card and the examples. The same sheet is the Welcome screen on a start and
//! after Close drawing. With Quill turned off it reads as today's does.

use super::ctl::Found;
use super::new_doc::{self, CustomSpec, PRESETS, Preset, clean_dpi};
use fl_doc::edit_ops;
use super::pixel_chooser::{self, SizeState};
use super::favourites::{self, Favourite};
use super::yours::{self, Yours};
use super::pictures::{Pictures, decode_png};
use super::quill::Qx;
use crate::app::mascot::scripts;
use super::recent::RecentFile;
use super::templates::{self, Kind as TKind, Template};
use super::ui::{self, BlendOver, Kind};
use super::words::{Clock, when_saved};
use crate::app::prefs::widgets::{Cx, cr};
use crate::app::shell::theme::{Look, Palette, font};
use crate::app::shell::widgets::shadow_shape;
use egui::epaint::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, Context, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, pos2, vec2};
use fl_format::load::Blobs;
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SheetMode {
    Welcome,
    New,
}

enum Card {
    Preset(usize),
    Pixel,
    Fav(usize),
    Custom,
}

/// What a favourite's little tools did.
enum FavAct {
    Rename(usize),
    Move(usize, i32),
    Remove(usize),
}

/// What the person did on the sheet.
pub enum SheetOut {
    Open,
    Close,
    /// Start this drawing (asks about unsaved work first).
    Make { doc: Value, blobs: Blobs, label: String },
    OpenFile(String),
    OpenDialog,
    Restore,
    NotNow,
    /// The Don't show this again box was ticked or cleared.
    ShowWelcome(bool),
    /// The Pixel art card: Quill's chooser opens in place of the sheet.
    PixelChooser,
    /// The Pixel font card: its name and size are asked in place of the sheet.
    FontChooser,
    /// A short note for a toast (a favourite kept, the list full).
    Say { msg: String, warn: bool },
    /// A favourite was taken off: a toast with Undo puts it back at this place.
    Removed { fav: Favourite, at: usize },
    /// Taking one of Yours away: ask in a window first.
    AskRemove { name: String, path: std::path::PathBuf },
}

pub struct Sheet {
    pub mode: SheetMode,
    pub custom_open: bool,
    pub spec: CustomSpec,
    name: String,
    w_text: String,
    h_text: String,
    /// Dots per inch, as typed (the Custom form shows it when the size is in mm, cm, in or pt).
    dpi_text: String,
    /// The person's units (the Units preference): sizes on the cards and in the Custom form follow them. Set by the caller each frame.
    pub units: String,
    /// The font maker is switched on (Preferences, Features), so its card shows.
    pub fonts: bool,
    /// The unit and dots per inch the width and height boxes are showing right now.
    text_unit: String,
    text_dpi: f64,
    fps_text: String,
    ps_text: String,
    recent: Vec<RecentFile>,
    pics: Pictures,
    pics_made: bool,
    logo: Option<TextureHandle>,
    scroll_to_examples: bool,
    pub clock: Clock,
    /// Whether the "Don't show this again" box is ticked (it is the opposite of the Show welcome preference).
    pub dont_show: bool,
    thumbs: Option<Thumbs>,
    px_size: SizeState,
    favs: Vec<Favourite>,
    favs_ver: u64,
    /// The name box for a new favourite, while it is open.
    naming: Option<String>,
    /// The favourite being renamed on its card: its id and the text so far.
    renaming: Option<(String, String)>,
    naming_focused: bool,
    /// The Yours tab is showing.
    tab_yours: bool,
    yours: Option<YoursList>,
}

/// The examples' little pictures, drawn on a worker.
struct Thumbs {
    rx: std::sync::mpsc::Receiver<(usize, egui::ColorImage)>,
    textures: Vec<Option<TextureHandle>>,
}

fn last_path() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("newdrawing.json"))
}

/// What the Custom form used last time, without the name (`customStart`).
fn last_spec() -> CustomSpec {
    let raw: Value = last_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    CustomSpec::starting(raw.get("last").unwrap_or(&Value::Null))
}

fn remember_spec(spec: &CustomSpec) {
    if let Some(p) = last_path() {
        // The favourites live in the same file, so only `last` is changed.
        let mut all: Value = std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).filter(Value::is_object).unwrap_or_else(|| serde_json::json!({}));
        all["last"] = spec.rememberable().to_json(false);
        let _ = super::disk::write_text(&p, &all.to_string());
    }
}

fn num_text(v: f64) -> String {
    if v > 0.0 { format!("{}", v.round() as i64) } else { String::new() }
}

impl Sheet {
    pub fn new(mode: SheetMode, custom: bool, recent: &[RecentFile]) -> Sheet {
        let spec = last_spec();
        Sheet::build(mode, custom, spec, recent, false)
    }

    /// The sheet scrolled to the examples (Help > Examples).
    pub fn examples(recent: &[RecentFile]) -> Sheet {
        Sheet::build(SheetMode::New, false, last_spec(), recent, true)
    }

    fn build(mode: SheetMode, custom: bool, spec: CustomSpec, recent: &[RecentFile], to_examples: bool) -> Sheet {
        let mut s = Sheet { mode, custom_open: custom, name: spec.name.clone(), w_text: String::new(), h_text: String::new(), dpi_text: String::new(), units: "px".into(), fonts: true, text_unit: "px".into(), text_dpi: 96.0, fps_text: String::new(), ps_text: String::new(), spec, recent: recent.to_vec(), pics: Pictures::empty(), pics_made: false, logo: None, scroll_to_examples: to_examples, clock: Clock::from_env(), dont_show: false, thumbs: None, px_size: SizeState::new(), favs: Vec::new(), favs_ver: u64::MAX, naming: None, renaming: None, naming_focused: false, tab_yours: false, yours: None };
        s.sync_text();
        s
    }

    /// The unit the width and height boxes use: pixel art is always in grid squares, and a drawing follows the Units preference.
    fn unit_now(&self) -> String {
        if self.spec.pixel || !edit_ops::is_unit(&self.units) { "px".into() } else { self.units.clone() }
    }

    fn sync_text(&mut self) {
        self.text_unit = self.unit_now();
        self.text_dpi = clean_dpi(self.spec.dpi);
        if self.text_unit == "px" {
            self.w_text = num_text(self.spec.width);
            self.h_text = num_text(self.spec.height);
        } else {
            let show = |px: f64| if px > 0.0 { edit_ops::show_number(edit_ops::px_to(px, &self.text_unit, self.text_dpi), &self.text_unit) } else { String::new() };
            self.w_text = show(self.spec.width);
            self.h_text = show(self.spec.height);
        }
        self.dpi_text = format!("{}", self.text_dpi);
        self.fps_text = num_text(self.spec.fps);
        self.ps_text = num_text(self.spec.pixel_size);
    }

    fn read_text(&mut self) {
        let n = |s: &str| s.trim().parse::<f64>().unwrap_or(0.0);
        self.spec.name = self.name.clone();
        let px = |s: &str| if self.text_unit == "px" { n(s) } else { edit_ops::to_px(n(s), &self.text_unit, self.text_dpi) };
        self.spec.width = px(&self.w_text);
        self.spec.height = px(&self.h_text);
        self.spec.fps = n(&self.fps_text);
        self.spec.pixel_size = n(&self.ps_text);
    }

}

// ---------------------------------------------------------------- measuring and drawing text

fn job(text: &str, f: egui::FontId, color: Color32, width: f32, line_h: Option<f32>) -> LayoutJob {
    let mut j = LayoutJob::simple_format(text.to_string(), TextFormat { font_id: f, color, line_height: line_h, ..Default::default() });
    j.wrap = TextWrapping::wrap_at_width(width);
    j
}

/// Words cut after `rows` lines with an ellipsis, as the cards' `line-clamp` does.
fn galley_clamped(p: &egui::Painter, text: &str, f: egui::FontId, color: Color32, width: f32, line_h: Option<f32>, rows: usize) -> Arc<egui::Galley> {
    let mut j = job(text, f, color, width, line_h);
    j.wrap.max_rows = rows;
    j.wrap.overflow_character = Some('\u{2026}');
    p.layout_job(j)
}

fn galley(p: &egui::Painter, text: &str, f: egui::FontId, color: Color32, width: f32, line_h: Option<f32>) -> Arc<egui::Galley> {
    p.layout_job(job(text, f, color, width, line_h))
}

fn heading(ui: &mut Ui, cx: &Cx, text: &str, width: f32) {
    // `h3`: 11px, letter-spaced capitals, faint.
    let g = ui.painter().layout_job(LayoutJob::simple_format(text.to_uppercase(), TextFormat { font_id: font(cx.look, 800, 11.0), color: cx.pal.faint, extra_letter_spacing: 0.9, ..Default::default() }));
    let (r, _) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
}

/// Cards in a grid like `repeat(auto-fill, minmax(min, 1fr))`: how many columns and how wide each.
fn columns(avail: f32, min: f32, gap: f32) -> (usize, f32) {
    let n = (((avail + gap) / (min + gap)).floor() as usize).max(1);
    (n, (avail - gap * (n as f32 - 1.0)) / n as f32)
}

/// Where each card goes, given the height each needs: `(rects relative to the grid's corner, total height)`.
fn lay_out(heights: &[f32], cols: usize, w: f32, gap: f32) -> (Vec<Rect>, f32) {
    let mut out = Vec::new();
    let mut y = 0.0;
    for row in heights.chunks(cols) {
        let h = row.iter().cloned().fold(0.0, f32::max);
        for (i, _) in row.iter().enumerate() {
            out.push(Rect::from_min_size(pos2(i as f32 * (w + gap), y), vec2(w, h)));
        }
        y += h + gap;
    }
    (out, (y - gap).max(0.0))
}

// ---------------------------------------------------------------- the preset card

struct CardArt<'a> {
    icon: &'a str,
    aspect: f32,
    pixel: bool,
}

fn art_box(ui: &mut Ui, cx: &mut Cx, r: Rect, art: &CardArt) {
    let pal = cx.pal;
    let m = cx.look.metrics();
    let (tint, ink) = if art.pixel { (pal.grape, pal.grape) } else { (pal.sunny, pal.sunny_deep) };
    let p = ui.painter().clone();
    p.rect_filled(r, cr(m.radius), ui::dim(tint, 0.14).blend_over(pal.panel_2));
    if art.pixel {
        // The little checkerboard, 12px squares.
        let cell = 12.0;
        let c = ui::dim(tint, 0.12);
        let clip = p.with_clip_rect(r);
        let (nx, ny) = ((r.width() / cell).ceil() as i32, (r.height() / cell).ceil() as i32);
        for y in 0..ny {
            for x in 0..nx {
                if (x + y) % 2 == 0 {
                    clip.rect_filled(Rect::from_min_size(pos2(r.left() + x as f32 * cell, r.top() + y as f32 * cell), vec2(cell, cell)), 0.0, c);
                }
            }
        }
    }
    // The page's shape, as an outline at 70% of the box's height.
    let h = r.height() * 0.7;
    let w = (h * art.aspect).min(r.width() * 0.7);
    let h = if w < h * art.aspect { w / art.aspect } else { h };
    p.rect_stroke(Rect::from_center_size(r.center(), vec2(w, h)), cr(4.0), Stroke::new(2.0, ui::dim(ink, 0.3)), StrokeKind::Inside);
    cx.icons.paint_at(ui, art.icon, r.center(), 22.0, ink);
}

struct PresetCard {
    title: String,
    size: String,
    blurb: String,
    art_icon: &'static str,
    aspect: f32,
    pixel: bool,
    chosen: bool,
}

fn preset_height(ui: &Ui, look: Look, c: &PresetCard, w: f32) -> f32 {
    let p = ui.painter();
    let title = p.layout_no_wrap(c.title.clone(), font(look, 800, 13.0), Color32::WHITE);
    let size = p.layout_no_wrap(c.size.clone(), font(look, 700, 12.0), Color32::WHITE);
    let blurb = galley(p, &c.blurb, font(look, 400, 12.0), Color32::WHITE, w - 24.0, Some(16.2));
    12.0 + 64.0 + 6.0 + 4.0 + title.size().y + 4.0 + size.size().y + 4.0 + blurb.size().y + 12.0
}

fn preset_card(ui: &mut Ui, cx: &mut Cx, id: Id, r: Rect, c: &PresetCard, ring: bool) -> bool {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let resp = ui.interact(r, id, Sense::click());
    let hot = resp.hovered();
    let r = if hot { r.translate(vec2(0.0, -3.0)) } else { r };
    let radius = m.radius + 2.0;
    if hot {
        ui.painter().add(shadow_shape(r, radius, &pal.shadow_small));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (fill, edge, fg, soft) = if c.chosen { (pal.chosen_bg, Color32::TRANSPARENT, pal.chosen_fg, 0.8) } else { (pal.raised, if hot { pal.sunny } else { pal.line }, pal.text, 1.0) };
    ui.painter().rect_filled(r, cr(radius), fill);
    ui.painter().rect_stroke(r, cr(radius), Stroke::new(1.0, edge), StrokeKind::Inside);
    // The card the keyboard starts on (`initialFocus`): a gold line round it.
    if ring {
        ui.painter().rect_stroke(r.expand(2.0), cr(radius + 2.0), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
    }
    let art = Rect::from_min_size(pos2(r.left() + 12.0, r.top() + 12.0), vec2(r.width() - 24.0, 64.0));
    art_box(ui, cx, art, &CardArt { icon: c.art_icon, aspect: c.aspect, pixel: c.pixel });
    let mut y = art.bottom() + 6.0 + 4.0;
    let p = ui.painter().clone();
    let t = p.layout_no_wrap(c.title.clone(), font(look, 800, 13.0), fg);
    p.galley(pos2(art.left(), y), t.clone(), Color32::PLACEHOLDER);
    y += t.size().y + 4.0;
    let muted = if c.chosen { ui::dim(fg, soft) } else { pal.muted };
    let s = p.layout_no_wrap(c.size.clone(), font(look, 700, 12.0), muted);
    p.galley(pos2(art.left(), y), s.clone(), Color32::PLACEHOLDER);
    y += s.size().y + 4.0;
    let b = galley(&p, &c.blurb, font(look, 400, 12.0), muted, r.width() - 24.0, Some(16.2));
    p.galley(pos2(art.left(), y), b, Color32::PLACEHOLDER);
    resp.clicked()
}

fn preset_to_card(p: &Preset, units: &str) -> PresetCard {
    let size = p.grid.map_or_else(
        || if units == "px" || !edit_ops::is_unit(units) { format!("{} x {}", p.width, p.height) } else { edit_ops::format_size(p.width, p.height, units, 96.0) },
        |g| format!("{} x {} pixels", g.0, g.1),
    );
    PresetCard { title: p.title.to_string(), size, blurb: p.blurb.to_string(), art_icon: p.icon, aspect: (p.width / p.height) as f32, pixel: p.pixel_size.is_some(), chosen: false }
}

// ---------------------------------------------------------------- the example card

/// What an example card shows: a built-in example or one of yours.
struct ExCard<'a> {
    name: &'a str,
    blurb: &'a str,
    tags: &'a [String],
    kind: TKind,
    aspect: f32,
}

fn ex_of(t: &Template) -> ExCard<'_> {
    ExCard { name: &t.name, blurb: &t.blurb, tags: &t.tags, kind: t.kind, aspect: t.aspect as f32 }
}

fn example_height(ui: &Ui, look: Look, t: &ExCard, w: f32) -> f32 {
    let p = ui.painter();
    let name = p.layout_no_wrap(t.name.to_string(), font(look, 800, 13.0), Color32::WHITE);
    let blurb = galley_clamped(p, t.blurb, font(look, 400, 12.0), Color32::WHITE, w - 20.0, Some(16.2), 3);
    // At most three lines of blurb.
    let blurb_h = blurb.size().y.min(16.2 * 3.0);
    let tags = if t.tags.is_empty() { 0.0 } else { 2.0 + 4.0 + 18.0 };
    10.0 + 104.0 + 4.0 + 4.0 + name.size().y + 4.0 + blurb_h + tags + 10.0
}

fn example_card(ui: &mut Ui, cx: &mut Cx, id: Id, r: Rect, t: &ExCard, tex: Option<&TextureHandle>) -> bool {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let resp = ui.interact(r, id, Sense::click());
    let hot = resp.hovered();
    let r = if hot { r.translate(vec2(0.0, -3.0)) } else { r };
    let radius = m.radius + 2.0;
    if hot {
        ui.painter().add(shadow_shape(r, radius, &pal.shadow_small));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let p = ui.painter().clone();
    p.rect_filled(r, cr(radius), pal.raised);
    p.rect_stroke(r, cr(radius), Stroke::new(1.0, if hot { pal.sunny } else { pal.line }), StrokeKind::Inside);
    let art = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 10.0), vec2(r.width() - 20.0, 104.0));
    p.rect_filled(art, cr(m.radius), pal.panel_2);
    // The picture, whole, above the badge's band.
    let room = Rect::from_min_max(art.min + vec2(6.0, 6.0), art.max - vec2(6.0, 28.0));
    let aspect = t.aspect;
    let fit = {
        let (mut w, mut h) = (room.width(), room.width() / aspect);
        if h > room.height() {
            h = room.height();
            w = h * aspect;
        }
        Rect::from_center_size(room.center(), vec2(w, h))
    };
    match tex {
        Some(tex) => {
            p.add(shadow_shape(fit, 4.0, &pal.shadow_small));
            p.rect_filled(fit, 4.0, Color32::WHITE);
            p.image(tex.id(), fit, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.rect_filled(fit, 4.0, ui::dim(pal.text, 0.05).blend_over(pal.panel_2));
            p.rect_stroke(fit, 4.0, Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
        }
    }
    // The badge at the corner: Vector or Pixel.
    let (label, tint, icon) = if t.kind == TKind::Pixel { ("Pixel", pal.grape, "pixel") } else { ("Vector", pal.sky, "vector") };
    let bg = p.layout_no_wrap(label.to_string(), font(look, 700, 11.0), pal.text);
    let br = Rect::from_min_size(pos2(art.left() + 6.0, art.bottom() - 6.0 - 20.0), vec2(8.0 + 12.0 + 4.0 + bg.size().x + 8.0, 20.0));
    p.add(shadow_shape(br, 10.0, &pal.shadow_small));
    p.rect_filled(br, cr(if look == Look::Cosy { 10.0 } else { m.radius_small }), ui::dim(tint, 0.22).blend_over(pal.panel));
    cx.icons.paint_at(ui, icon, pos2(br.left() + 8.0 + 6.0, br.center().y), 12.0, pal.text);
    p.galley(pos2(br.left() + 8.0 + 16.0, br.center().y - bg.size().y / 2.0), bg, Color32::PLACEHOLDER);
    let mut y = art.bottom() + 4.0 + 4.0;
    let name = p.layout_no_wrap(t.name.to_string(), font(look, 800, 13.0), pal.text);
    p.galley(pos2(art.left(), y), name.clone(), Color32::PLACEHOLDER);
    y += name.size().y + 4.0;
    let blurb = galley_clamped(&p, t.blurb, font(look, 400, 12.0), pal.muted, r.width() - 20.0, Some(16.2), 3);
    p.with_clip_rect(Rect::from_min_size(pos2(art.left(), y), vec2(r.width() - 20.0, 16.2 * 3.0))).galley(pos2(art.left(), y), blurb.clone(), Color32::PLACEHOLDER);
    y += blurb.size().y.min(16.2 * 3.0) + 2.0 + 4.0;
    if !t.tags.is_empty() {
        let (shown, more) = templates::chips(t.tags);
        let mut x = art.left();
        for tag in shown.iter().map(|s| s.to_string()).chain((!more.is_empty()).then(|| format!("+{}", more.len()))) {
            let g = p.layout_no_wrap(tag, font(look, 400, 10.5), pal.muted);
            let c = Rect::from_min_size(pos2(x, y), vec2(g.size().x + 12.0, 16.0));
            p.rect_filled(c, cr(if look == Look::Cosy { 8.0 } else { m.radius_small }), pal.panel_2);
            p.rect_stroke(c, cr(if look == Look::Cosy { 8.0 } else { m.radius_small }), Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
            p.galley(pos2(c.left() + 6.0, c.center().y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
            x += c.width() + 4.0;
        }
    }
    resp.clicked()
}

// ---------------------------------------------------------------- the sheet

/// Draws the sheet and says what was done. `found` is work left by the last run. `show_welcome` is the preference.
pub fn show(ctx: &Context, cx: &mut Cx, s: &mut Sheet, found: Option<&Found>, tz: &jiff::tz::TimeZone, now: f64, qx: Qx) -> SheetOut {
    let mut out = SheetOut::Open;
    if !s.pics_made {
        s.pics_made = true;
        s.pics = Pictures::start(ctx, s.recent.iter().map(|r| std::path::PathBuf::from(&r.path)).collect());
    }
    s.pics.poll(ctx);
    if s.logo.is_none() {
        s.logo = decode_png(include_bytes!("../../../assets/logo.png")).map(|img| ctx.load_texture("files-logo", img, TextureOptions::LINEAR));
    }
    if s.thumbs.is_none() {
        s.thumbs = Some(start_thumbs(ctx));
    }
    if let Some(t) = &mut s.thumbs {
        while let Ok((i, img)) = t.rx.try_recv() {
            t.textures[i] = Some(ctx.load_texture(format!("example-{i}"), img, TextureOptions::LINEAR));
        }
    }
    if ui::backdrop(ctx, cx.pal, "sheet") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out = SheetOut::Close;
    }
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let screen = ctx.content_rect();
    let width = (screen.width() - 48.0).min(860.0);
    let max_h = screen.height() - 48.0;
    let inner_w = width - 48.0;
    ui::window(ctx, cx, "sheet", width, true, |ui, cx| {
        if std::env::var_os("FL_DEBUG_SHEET").is_some() { eprintln!("sheet: max_h {max_h}, available {:?}", ui.available_rect_before_wrap()); }
        let area = egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_width(width);
            // ---- the head: Quill (96, with a negative margin so he takes 84 x 72) or the logo (64), then the words
            let (icon_w, row_h) = if qx.here { (84.0, 72.0) } else { (64.0, 64.0) };
            let head = ui.allocate_exact_size(vec2(width, 22.0 + row_h + 8.0), Sense::hover()).0;
            // The dazed Quill after a crash is on screen: there is only one of him, so the head shows the logo and the layout stays.
            if qx.here && !crate::app::release::offer::is_up(ctx) {
                qx.q.paint(ui.painter(), pos2(head.left() + 16.0, head.top() + 10.0), &scripts::held_then_idle("wave", 2480.0), 96.0);
            } else if let Some(t) = &s.logo {
                ui.painter().image(t.id(), Rect::from_min_size(pos2(head.left() + 24.0, head.top() + 22.0), vec2(64.0, 64.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            let plain = if s.mode == SheetMode::Welcome { "What would you like to make?" } else { "Start something new" };
            let title = qx.say(if s.mode == SheetMode::Welcome { "welcome.hello" } else { "welcome.new" }, plain);
            let tg = ui.painter().layout_no_wrap(title, font(look, 800, 24.0), pal.text);
            let lead = ui.painter().layout_no_wrap("Pick any card. You can always change your mind later.".to_string(), font(look, 400, m.fs), pal.muted);
            let th = tg.size().y + 4.0 + lead.size().y;
            let ty = head.top() + 22.0 + (row_h - th) / 2.0;
            let tx = head.left() + 24.0 + icon_w + 16.0;
            ui.painter().galley(pos2(tx, ty), tg.clone(), Color32::PLACEHOLDER);
            ui.painter().galley(pos2(tx, ty + tg.size().y + 4.0), lead, Color32::PLACEHOLDER);
            let x = Rect::from_center_size(pos2(head.right() - 12.0 - 15.0, head.top() + 12.0 + 15.0), vec2(30.0, 30.0));
            let xr = ui.interact(x, Id::unique("files-sheet-x"), Sense::click());
            if xr.hovered() {
                ui.painter().rect_filled(x, cr(m.radius_small), pal.hover_bg);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            cx.icons.paint_at(ui, "close", x.center(), 16.0, pal.muted);
            if xr.clicked() {
                out = SheetOut::Close;
            }

            let pad = |ui: &mut Ui, top: f32, add: &mut dyn FnMut(&mut Ui)| {
                ui.allocate_ui_with_layout(vec2(width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui::gap(ui, top);
                    egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 0, bottom: 0 }).show(ui, |ui| {
                        ui.set_width(inner_w);
                        add(ui);
                    });
                });
            };

            // ---- work found after the app closed the hard way
            if let Some(f) = found {
                pad(ui, 6.0, &mut |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(inner_w, 52.0), Sense::hover());
                    let p = ui.painter().clone();
                    p.rect_filled(r, cr(m.radius), ui::dim(pal.sunny, 0.12).blend_over(pal.raised));
                    p.rect_stroke(r, cr(m.radius), Stroke::new(1.0, ui::dim(pal.sunny, 0.55).blend_over(pal.line)), StrokeKind::Inside);
                    cx.icons.paint_at(ui, "undo", pos2(r.left() + 14.0 + 11.0, r.center().y), 22.0, pal.sunny);
                    let tx = r.left() + 14.0 + 22.0 + 12.0;
                    let a = p.layout_no_wrap(format!("Your unsaved work from {}", when_saved(f.saved_at, now, tz, s.clock)), font(look, 800, m.fs), pal.text);
                    let words = match f.more {
                        0 => format!("{} was still open when Frameling closed. We kept a copy.", f.name),
                        1 => format!("{} and 1 more drawing were still open when Frameling closed. We kept a copy of each.", f.name),
                        n => format!("{} and {n} more drawings were still open when Frameling closed. We kept a copy of each.", f.name),
                    };
                    let b = p.layout_no_wrap(words, font(look, 400, 13.0), pal.muted);
                    let y0 = r.center().y - (a.size().y + b.size().y) / 2.0;
                    p.galley(pos2(tx, y0), a.clone(), Color32::PLACEHOLDER);
                    p.galley(pos2(tx, y0 + a.size().y), b, Color32::PLACEHOLDER);
                    let (rb, nb) = (crate::app::prefs::widgets::Btn::new("Restore"), crate::app::prefs::widgets::Btn::new("Not now"));
                    let (rs, ns) = (crate::app::prefs::widgets::btn_size(ui, cx, &rb), crate::app::prefs::widgets::btn_size(ui, cx, &nb));
                    let nr = Rect::from_min_size(pos2(r.right() - 14.0 - ns.x, r.center().y - ns.y / 2.0), ns);
                    let rr = Rect::from_min_size(pos2(nr.left() - 12.0 - rs.x, r.center().y - rs.y / 2.0), rs);
                    let mut prim = rb.clone();
                    prim.primary = true;
                    if crate::app::prefs::widgets::button(ui, cx, Id::unique("files-sheet-restore"), rr, &prim, true) {
                        out = SheetOut::Restore;
                    }
                    if crate::app::prefs::widgets::button(ui, cx, Id::unique("files-sheet-notnow"), nr, &nb, true) {
                        out = SheetOut::NotNow;
                    }
                });
                ui::gap(ui, 4.0);
            }

            // ---- pick up where you left off
            if !s.recent.is_empty() {
                pad(ui, 6.0, &mut |ui| {
                    ui::gap(ui, 8.0);
                    heading(ui, cx, "Pick up where you left off", inner_w);
                    ui::gap(ui, 6.0);
                    let mut x = 0.0;
                    let origin = ui.cursor().min;
                    let mut row_h = 0.0;
                    let mut y = 0.0;
                    for (i, f) in s.recent.iter().enumerate() {
                        let g = ui.painter().layout_no_wrap(f.name.clone(), font(look, 600, m.fs), pal.text);
                        let w = (6.0 + 44.0 + 8.0 + g.size().x + 14.0).min(240.0);
                        if x + w > inner_w && x > 0.0 {
                            x = 0.0;
                            y += 48.0 + 8.0;
                        }
                        let r = Rect::from_min_size(origin + vec2(x, y), vec2(w, 48.0));
                        let resp = ui.interact(r, Id::unique(("files-sheet-recent", i)), Sense::click());
                        let hot = resp.hovered();
                        let rr = if hot { r.translate(vec2(0.0, -2.0)) } else { r };
                        let rad = if look == Look::Cosy { 24.0 } else { m.radius_small };
                        ui.painter().rect_filled(rr, cr(rad), pal.raised);
                        ui.painter().rect_stroke(rr, cr(rad), Stroke::new(1.0, if hot { pal.sunny } else { pal.line }), StrokeKind::Inside);
                        let pic = Rect::from_min_size(pos2(rr.left() + 6.0, rr.center().y - 16.5), vec2(44.0, 33.0));
                        mini_picture(ui, cx, pic, s.pics.textures.get(i).and_then(|t| t.as_ref()));
                        let clip = ui.painter().with_clip_rect(Rect::from_min_max(pos2(pic.right() + 8.0, rr.top()), pos2(rr.right() - 14.0, rr.bottom())));
                        clip.galley(pos2(pic.right() + 8.0, rr.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                        if hot {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            out = SheetOut::OpenFile(f.path.clone());
                        }
                        x += w + 8.0;
                        row_h = 48.0;
                    }
                    ui.allocate_space(vec2(inner_w, y + row_h));
                });
                ui::gap(ui, 10.0);
            }

            // ---- the cards: Doodle and Square, Pixel art (when Quill is here, he asks which way), your favourites, Custom
            pad(ui, 14.0, &mut |ui| {
                if s.favs_ver != favourites::version() {
                    s.favs = favourites::load();
                    s.favs_ver = favourites::version();
                }
                let (n, w) = columns(inner_w, 148.0, 12.0);
                let mut cards: Vec<(PresetCard, Card)> = PRESETS.iter().enumerate().filter(|(_, p)| p.pixel_size.is_none()).map(|(i, p)| (preset_to_card(p, &s.units), Card::Preset(i))).collect();
                if qx.here {
                    cards.push((PresetCard { title: "Pixel art".into(), size: "Chunky little pixels".into(), blurb: "One picture, an animation, frames on boards or sprites on a sheet. Quill asks which.".into(), art_icon: "pixel", aspect: 1.0, pixel: true, chosen: false }, Card::Pixel));
                }
                for (i, f) in s.favs.iter().enumerate() {
                    cards.push((PresetCard { title: f.name.clone(), size: favourites::size_words_in(f, &s.units), blurb: favourites::kind_words(f), art_icon: "heart", aspect: (f.spec.width / f.spec.height.max(1.0)) as f32, pixel: f.spec.pixel, chosen: false }, Card::Fav(i)));
                }
                cards.push((PresetCard { title: "Custom".into(), size: "Your own size".into(), blurb: "Choose the size, pixel art or not, and whether it moves.".into(), art_icon: "settings", aspect: 1.0, pixel: false, chosen: s.custom_open }, Card::Custom));
                let heights: Vec<f32> = cards.iter().map(|(c, _)| preset_height(ui, look, c, w)).collect();
                let (rects, total) = lay_out(&heights, n, w, 12.0);
                let (area, _) = ui.allocate_exact_size(vec2(inner_w, total), Sense::hover());
                let mut fav_act: Option<FavAct> = None;
                for (i, (c, kind)) in cards.iter().enumerate() {
                    let r = rects[i].translate(area.min.to_vec2());
                    if preset_card(ui, cx, Id::unique(("files-sheet-card", i)), r, c, i == 0) {
                        match kind {
                            Card::Preset(pi) => out = SheetOut::Make { doc: new_doc::doc_from_preset(&PRESETS[*pi]), blobs: Blobs::new(), label: PRESETS[*pi].title.to_lowercase() },
                            Card::Pixel => out = SheetOut::PixelChooser,
                            Card::Fav(fi) => out = SheetOut::Make { doc: new_doc::doc_from_custom(&favourites::spec_of(&s.favs[*fi])), blobs: Blobs::new(), label: s.favs[*fi].name.to_lowercase() },
                            Card::Custom => s.custom_open = !s.custom_open,
                        }
                    }
                    if let Card::Fav(fi) = kind {
                        fav_act = fav_act.or(fav_tools(ui, cx, r, *fi, s));
                    }
                }
                if let Some(a) = fav_act {
                    apply_fav(s, a, &mut out);
                }
            });
            ui::gap(ui, 14.0);

            // ---- pixel art starters (with Quill off, the four ways sit on the sheet)
            if !qx.here {
                pad(ui, 0.0, &mut |ui| {
                    let g = ui.painter().layout_no_wrap("Pixel art".to_string(), font(look, 800, 14.0), pal.text);
                    let (hr, _) = ui.allocate_exact_size(vec2(inner_w, g.size().y), Sense::hover());
                    ui.painter().galley(hr.min, g, Color32::PLACEHOLDER);
                    ui::gap(ui, 4.0);
                    match pixel_chooser::way_cards(ui, cx, inner_w, None) {
                        pixel_chooser::WayClick::Pick(w) | pixel_chooser::WayClick::Start(w) => {
                            if let Some(pixel_chooser::PixelOut::Start { doc, blobs, label }) = pixel_chooser::start_sprite(w, &s.px_size) {
                                out = SheetOut::Make { doc, blobs, label };
                            }
                        }
                        pixel_chooser::WayClick::Nothing => {}
                    }
                    ui::gap(ui, 12.0);
                    pixel_chooser::size_row(ui, cx, "How big?", &mut s.px_size, inner_w);
                });
                ui::gap(ui, 14.0);
            }

            // ---- your own size
            if s.custom_open {
                pad(ui, 0.0, &mut |ui| {
                    custom_form(ui, cx, s, inner_w, &mut out);
                });
                ui::gap(ui, 8.0);
            }

            // ---- the examples
            if s.scroll_to_examples {
                s.scroll_to_examples = false;
                ui.scroll_to_rect(Rect::from_min_size(ui.cursor().min, vec2(1.0, 1.0)), Some(egui::Align::TOP));
            }
            let all = templates::all();
            if !all.is_empty() {
                pad(ui, 4.0, &mut |ui| {
                    ui::gap(ui, 8.0);
                    heading(ui, cx, "Start from an example", inner_w);
                    ui::gap(ui, 8.0);
                    tabs(ui, cx, s);
                    ui::gap(ui, 8.0);
                    if s.tab_yours {
                        yours_tab(ui, cx, s, inner_w, &mut out);
                        return;
                    }
                    let (n, w) = columns(inner_w, 140.0, 12.0);
                    let list: Vec<(usize, &Template)> = all.iter().enumerate().filter(|(_, t)| !t.blank && (s.fonts || t.id != templates::FONT)).collect();
                    let heights: Vec<f32> = list.iter().map(|(_, t)| example_height(ui, look, &ex_of(t), w)).collect();
                    let (rects, total) = lay_out(&heights, n, w, 12.0);
                    let (area, _) = ui.allocate_exact_size(vec2(inner_w, total), Sense::hover());
                    for (k, (i, t)) in list.iter().enumerate() {
                        let r = rects[k].translate(area.min.to_vec2());
                        let tex = s.thumbs.as_ref().and_then(|th| th.textures.get(*i)).and_then(|t| t.as_ref());
                        // Where a quest can point at it (the Bouncing ball card).
                        if t.name.to_lowercase().contains("bouncing ball") {
                            crate::app::quests::targets::note(ui.ctx(), "example:bouncing-ball", r);
                        }
                        if example_card(ui, cx, Id::unique(("files-sheet-example", i)), r, &ex_of(t), tex) {
                            out = if t.id == templates::FONT {
                                SheetOut::FontChooser
                            } else {
                                let (doc, blobs) = t.make();
                                SheetOut::Make { doc, blobs, label: t.name.to_lowercase() }
                            };
                        }
                    }
                    // Blank starters in a compact row of sizes.
                    ui::gap(ui, 12.0);
                    let blanks: Vec<&Template> = all.iter().filter(|t| t.blank).collect();
                    if !blanks.is_empty() {
                        blank_row(ui, cx, &blanks, inner_w, &mut out);
                    }
                });
                ui::gap(ui, 8.0);
            }

            // ---- the foot
            pad(ui, 16.0, &mut |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    if ui::btn_icon(ui, cx, Id::unique("files-sheet-open"), "open", "Open a drawing", Kind::Plain) {
                        out = SheetOut::OpenDialog;
                    }
                    let rest = ui.available_width();
                    ui::right_aligned(ui, rest, m.control_h, |ui| {
                        let skip = if s.mode == SheetMode::Welcome { "Skip for now" } else { "Cancel" };
                        if ui::btn(ui, cx, Id::unique("files-sheet-skip"), skip, Kind::Quiet, true) {
                            out = SheetOut::Close;
                        }
                        if s.mode == SheetMode::Welcome && ui::tick(ui, cx, Id::unique("files-sheet-dont"), &mut s.dont_show, "Don't show this again", 600, pal.text, m.fs) {
                            out = SheetOut::ShowWelcome(!s.dont_show);
                        }
                    });
                });
            });
            ui::gap(ui, 20.0);
        });
        let _ = area;
    });
    out
}

/// A favourite's little tools, shown on a hover at the card's top right (`.ui-fav-tools`): rename, earlier, later, remove. Also the
/// name box while it is being renamed. Renaming is done here; the rest is returned.
fn fav_tools(ui: &mut Ui, cx: &mut Cx, r: Rect, fi: usize, s: &mut Sheet) -> Option<FavAct> {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let id = s.favs[fi].id.clone();
    let mut act = None;
    let renaming_here = s.renaming.as_ref().is_some_and(|(rid, _)| *rid == id);
    if renaming_here {
        let box_r = Rect::from_min_size(pos2(r.left() + 12.0, r.bottom() - 52.0 - m.control_h), vec2(r.width() - 24.0, m.control_h));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(box_r));
        let rid = Id::unique(("files-fav-rename", fi));
        let text = &mut s.renaming.as_mut().unwrap().1;
        let resp = ui::input(&mut child, cx, rid, text, box_r.width(), "");
        crate::app::controls::focus_when_opened(&child, &resp);
        let (enter, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        // Enter keeps the name, Escape puts it back, and moving away does what "Clicking away from a box" says.
        if esc || (!enter && resp.lost_focus() && !crate::app::controls::away_keeps()) {
            s.renaming = None;
        } else if enter || resp.lost_focus() {
            let text = s.renaming.take().unwrap().1;
            favourites::save(&favourites::rename(&s.favs, &id, &text));
        }
        return None;
    }
    if !ui.rect_contains_pointer(r) {
        return None;
    }
    let ch = m.control_h;
    let w = 4.0 * ch + 3.0 * 2.0 + 4.0;
    let tools = Rect::from_min_size(pos2(r.right() - 18.0 - w, r.top() + 18.0), vec2(w, ch + 4.0));
    let p = ui.painter().clone();
    p.add(shadow_shape(tools, m.radius_small, &pal.shadow_small));
    p.rect_filled(tools, cr(m.radius_small), pal.raised);
    let last = fi + 1 == s.favs.len();
    let items: [(&str, &str, bool); 4] = [("pencil", "Rename", true), ("chevron-left", "Move earlier", fi > 0), ("chevron-right", "Move later", !last), ("trash", "Remove from your favourites", true)];
    for (k, (icon, _tip, on)) in items.iter().enumerate() {
        let b = Rect::from_min_size(pos2(tools.left() + 2.0 + k as f32 * (ch + 2.0), tools.top() + 2.0), vec2(ch, ch));
        let resp = ui.interact(b, Id::unique(("files-fav-tool", fi, k)), if *on { Sense::click() } else { Sense::hover() });
        if resp.hovered() && *on {
            p.rect_filled(b, cr(m.radius_small), pal.hover_bg);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let col = if !*on { ui::dim(pal.muted, 0.45) } else if resp.hovered() { pal.text } else { pal.muted };
        cx.icons.paint_at(ui, icon, b.center(), 14.0, col);
        if resp.clicked() {
            act = Some(match k {
                0 => FavAct::Rename(fi),
                1 => FavAct::Move(fi, -1),
                2 => FavAct::Move(fi, 1),
                _ => FavAct::Remove(fi),
            });
        }
    }
    act
}

fn apply_fav(s: &mut Sheet, a: FavAct, out: &mut SheetOut) {
    match a {
        FavAct::Rename(i) => s.renaming = Some((s.favs[i].id.clone(), s.favs[i].name.clone())),
        FavAct::Move(i, by) => favourites::save(&favourites::move_by(&s.favs, &s.favs[i].id, by)),
        FavAct::Remove(i) => {
            let fav = s.favs[i].clone();
            favourites::save(&favourites::remove(&s.favs, &fav.id));
            *out = SheetOut::Removed { fav, at: i };
        }
    }
}

// ---------------------------------------------------------------- Built-in and Yours

/// Your templates as the worker brings them in.
pub struct YoursList {
    loading: Option<yours::Loading>,
    cards: Vec<(Yours, Option<TextureHandle>)>,
    seen: u64,
}

/// The two tabs (`.ui-segmented.tpl-tabs`): a pill with the chosen one filled.
fn tabs(ui: &mut Ui, cx: &mut Cx, s: &mut Sheet) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let items = ["Built-in", "Yours"];
    let gs: Vec<_> = items.iter().map(|t| ui.painter().layout_no_wrap(t.to_string(), font(look, 600, m.fs), pal.text)).collect();
    let w = 3.0 + gs.iter().map(|g| g.size().x + 24.0).sum::<f32>() + 2.0 + 3.0 + 2.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, 26.0 + 6.0 + 2.0), Sense::hover());
    let pill = if look == Look::Cosy { 999.0 } else { m.radius_small };
    ui.painter().rect_filled(r, cr(pill), pal.bg);
    ui.painter().rect_stroke(r, cr(pill), Stroke::new(1.0, pal.line), StrokeKind::Inside);
    let mut x = r.left() + 1.0 + 3.0;
    for (i, g) in gs.into_iter().enumerate() {
        let sr = Rect::from_min_size(pos2(x, r.top() + 1.0 + 3.0), vec2(g.size().x + 24.0, 26.0));
        let on = (i == 1) == s.tab_yours;
        let resp = ui.interact(sr, Id::unique(("files-sheet-tab", i)), Sense::click());
        let seg = if look == Look::Cosy { 999.0 } else { (m.radius_small - 1.0).max(0.0) };
        if on {
            ui.painter().rect_filled(sr, cr(seg), pal.chosen_bg);
        }
        let col = if on { pal.chosen_fg } else if resp.hovered() { pal.text } else { pal.muted };
        let g = ui.painter().layout_no_wrap(items[i].to_string(), font(look, 600, m.fs), col);
        ui.painter().galley(pos2(sr.left() + 12.0, sr.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            s.tab_yours = i == 1;
        }
        x += sr.width() + 2.0;
    }
}

/// The Yours tab: your templates as cards, then the Import card.
fn yours_tab(ui: &mut Ui, cx: &mut Cx, s: &mut Sheet, inner_w: f32, out: &mut SheetOut) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let ctx = ui.ctx().clone();
    if s.yours.as_ref().is_none_or(|y| y.seen != yours::version()) {
        s.yours = Some(YoursList { loading: Some(yours::start(&ctx, draw_thumb)), cards: Vec::new(), seen: yours::version() });
    }
    let list = s.yours.as_mut().unwrap();
    if let Some(l) = &list.loading {
        let mut done = false;
        while let Ok(item) = l.rx.try_recv() {
            match item {
                Some((card, img)) => list.cards.push((card, img.map(|i| ctx.load_texture(format!("yours-{}", list.cards.len()), i, TextureOptions::LINEAR)))),
                None => done = true,
            }
        }
        if done {
            list.loading = None;
        }
    }
    let loading = list.loading.is_some();
    let cards: Vec<(Yours, Option<TextureHandle>)> = list.cards.clone();
    let (n, w) = columns(inner_w, 140.0, 12.0);
    // Your cards, then the Import card at the end.
    let mut heights: Vec<f32> = cards.iter().map(|(c, _)| example_height(ui, look, &ExCard { name: &c.name, blurb: &c.blurb, tags: &[], kind: c.kind, aspect: c.aspect as f32 }, w)).collect();
    let import_blurb = if cards.is_empty() { "Templates you save show up here. Open any drawing, then choose File > Save as template." } else { "Add a template someone shared with you." };
    let import_h = 10.0 + 96.0 + 8.0 + 20.0 + 4.0 + ui::measure(ui, import_blurb, 400, m.fs_small, look, w - 20.0).size().y + 10.0;
    heights.push(import_h);
    let (rects, total) = lay_out(&heights, n, w, 12.0);
    let (area, _) = ui.allocate_exact_size(vec2(inner_w, total.max(40.0)), Sense::hover());
    for (i, (c, tex)) in cards.iter().enumerate() {
        let r = rects[i].translate(area.min.to_vec2());
        if example_card(ui, cx, Id::unique(("files-sheet-yours", i)), r, &ExCard { name: &c.name, blurb: &c.blurb, tags: &[], kind: c.kind, aspect: c.aspect as f32 }, tex.as_ref()) {
            match yours::make(&c.path) {
                Ok((doc, blobs)) => *out = SheetOut::Make { doc, blobs, label: c.name.to_lowercase() },
                Err(msg) => *out = SheetOut::Say { msg, warn: true },
            }
        }
        // Share and remove, shown over the card's corner on a hover.
        if ui.rect_contains_pointer(r) {
            let ch = m.control_h;
            let k = if c.own { 2.0 } else { 1.0 };
            let tools = Rect::from_min_size(pos2(r.right() - 6.0 - (k * ch + (k - 1.0) * 2.0 + 4.0), r.top() + 6.0), vec2(k * ch + (k - 1.0) * 2.0 + 4.0, ch + 4.0));
            let p = ui.painter().clone();
            p.add(shadow_shape(tools, m.radius_small, &pal.shadow_small));
            p.rect_filled(tools, cr(m.radius_small), pal.raised);
            for (j, icon) in ["export", "trash"].iter().take(k as usize).enumerate() {
                let b = Rect::from_min_size(pos2(tools.left() + 2.0 + j as f32 * (ch + 2.0), tools.top() + 2.0), vec2(ch, ch));
                let resp = ui.interact(b, Id::unique(("files-yours-tool", i, j)), Sense::click());
                if resp.hovered() {
                    p.rect_filled(b, cr(m.radius_small), pal.hover_bg);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                cx.icons.paint_at(ui, icon, b.center(), 14.0, if resp.hovered() { pal.text } else { pal.muted });
                if resp.clicked() {
                    if j == 0 {
                        *out = share_template(c);
                    } else {
                        // Asked in a window first, as today's does.
                        *out = SheetOut::AskRemove { name: c.name.clone(), path: c.path.clone() };
                    }
                }
            }
        }
    }
    // The Import card: dashed, with a plus.
    let r = rects[cards.len()].translate(area.min.to_vec2());
    let resp = ui.interact(r, Id::unique("files-yours-import"), Sense::click());
    let rad = cr(m.radius + 2.0);
    let path = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    for sh in egui::Shape::dashed_line(&path, Stroke::new(1.0, if resp.hovered() { pal.sunny } else { pal.line }), 4.0, 3.0) {
        ui.painter().add(sh);
    }
    let _ = rad;
    let art = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 10.0), vec2(r.width() - 20.0, 96.0));
    ui.painter().rect_filled(art, cr(m.radius_small), pal.panel_2);
    cx.icons.paint_at(ui, "plus", art.center(), 22.0, pal.muted);
    let g = ui.painter().layout_no_wrap("Import template...".to_string(), font(look, 800, 13.0), pal.text);
    ui.painter().galley(pos2(art.left(), art.bottom() + 8.0), g.clone(), Color32::PLACEHOLDER);
    let b = galley_clamped(ui.painter(), import_blurb, font(look, 400, 12.0), pal.muted, r.width() - 20.0, Some(16.2), 3);
    ui.painter().galley(pos2(art.left(), art.bottom() + 8.0 + g.size().y + 4.0), b, Color32::PLACEHOLDER);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        *out = import_template();
    }
    if loading {
        ui.ctx().request_repaint();
    }
}

/// Where a dialog starts: a folder the person knows.
fn start_dir() -> std::path::PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from).unwrap_or_default();
    let d = home.join("Documents");
    if d.is_dir() { d } else { home }
}

/// Import template: pick a file and add it to yours.
fn import_template() -> SheetOut {
    // Tests answer the picker through this folder, as the Save dialog does.
    let picked = match std::env::var_os("FRAMELING_AUTOMATION_DIR") {
        Some(d) => std::fs::read_to_string(std::path::Path::new(&d).join("import-template.txt")).ok().map(|s| std::path::PathBuf::from(s.trim())),
        None => crate::app::files::picker::Picker::new().set_title("Import a template").set_directory(start_dir()).add_filter("Frameling templates", &["frameling"]).pick_file(),
    };
    let Some(path) = picked else { return SheetOut::Open };
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    match std::fs::read(&path).map_err(|_| "That template couldn't be read.".to_string()).and_then(|b| yours::import(&b, &stem)) {
        Ok(name) => SheetOut::Say { msg: format!("\"{name}\" is in Your templates."), warn: false },
        Err(msg) => SheetOut::Say { msg, warn: true },
    }
}

/// Share: save a copy of the template file somewhere.
fn share_template(c: &Yours) -> SheetOut {
    let name: String = c.name.chars().map(|ch| if ch.is_alphanumeric() || ch == ' ' || ch == '-' { ch } else { '-' }).collect();
    let picked = match std::env::var_os("FRAMELING_AUTOMATION_DIR") {
        Some(d) => Some(std::path::Path::new(&d).join(format!("{name}.frameling"))),
        None => crate::app::files::picker::Picker::new().set_title("Save the template to share").set_directory(start_dir()).set_file_name(format!("{name}.frameling")).add_filter("Frameling templates", &["frameling"]).save_file(),
    };
    let Some(target) = picked else { return SheetOut::Open };
    match std::fs::copy(&c.path, &target) {
        Ok(_) => SheetOut::Say { msg: format!("Saved {}. Anyone can add it with Import template.", target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), warn: false },
        Err(e) => SheetOut::Say { msg: format!("That didn't save: {e}"), warn: true },
    }
}

/// A small picture in a box 44 wide, or the folder icon in the same box.
fn mini_picture(ui: &mut Ui, cx: &mut Cx, r: Rect, tex: Option<&TextureHandle>) {
    let m = cx.look.metrics();
    let p = ui.painter().clone();
    p.rect_filled(r, cr(m.radius_small), cx.pal.panel_2);
    p.rect_stroke(r, cr(m.radius_small), Stroke::new(1.0, cx.pal.line_soft), StrokeKind::Inside);
    match tex {
        Some(t) => {
            let inner = r.shrink(1.0);
            let ts = t.size_vec2();
            let k = (inner.width() / ts.x).min(inner.height() / ts.y);
            p.image(t.id(), Rect::from_center_size(inner.center(), ts * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => cx.icons.paint_at(ui, "open", r.center(), 13.0, cx.pal.muted),
    }
}

/// A field: its name above, small and bold and muted.
fn field_label(ui: &mut Ui, cx: &Cx, r: Rect, text: &str) -> f32 {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(cx.look, 600, cx.look.metrics().fs_small), cx.pal.muted);
    let h = g.size().y;
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
    h + 4.0
}

/// The form for your own size, in a dashed box.
fn custom_form(ui: &mut Ui, cx: &mut Cx, s: &mut Sheet, outer_w: f32, out: &mut SheetOut) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    // The Units preference changed (or Pixel art was ticked): the boxes show the same size in the new unit.
    if s.text_unit != s.unit_now() {
        s.read_text();
        s.sync_text();
    }
    let unit = s.text_unit.clone();
    let inner_w = outer_w - 28.0;
    let (cols, col_w) = columns(inner_w, 150.0, 12.0);
    let label_h = ui.painter().layout_no_wrap("Name".into(), font(look, 600, m.fs_small), Color32::WHITE).size().y + 4.0;
    let field_h = label_h + m.control_h + 2.0;
    // Work out the rows first, so the dashed box can be drawn behind them.
    #[derive(Clone, Copy, PartialEq)]
    enum Item {
        Name,
        Width,
        Height,
        Ticks,
        Dpi,
        Fps,
        PixelSize,
        Naming,
        End,
    }
    let mut items = vec![Item::Name, Item::Width, Item::Height, Item::Ticks];
    if s.spec.animate == Some(true) {
        items.push(Item::Fps);
    }
    if !s.spec.pixel && unit != "px" {
        items.push(Item::Dpi);
    }
    if s.spec.pixel {
        items.push(Item::PixelSize);
    }
    if s.naming.is_some() {
        items.push(Item::Naming);
    }
    items.push(Item::End);
    let wide = |i: Item| matches!(i, Item::Name | Item::Ticks | Item::Naming | Item::End);
    let height_of = |i: Item| match i {
        Item::Ticks => 22.0,
        Item::End => m.control_h + 2.0,
        _ => field_h,
    };
    // Rows: wide items alone, the rest side by side.
    let mut rows: Vec<Vec<Item>> = Vec::new();
    for it in &items {
        match rows.last_mut() {
            Some(r) if !wide(*it) && !wide(r[0]) && r.len() < cols => r.push(*it),
            _ => rows.push(vec![*it]),
        }
    }
    let total: f32 = rows.iter().map(|r| r.iter().map(|i| height_of(*i)).fold(0.0, f32::max)).sum::<f32>() + 12.0 * (rows.len() as f32 - 1.0) + 28.0;
    let (box_r, _) = ui.allocate_exact_size(vec2(outer_w, total), Sense::hover());
    let p = ui.painter().clone();
    let path = [box_r.left_top(), box_r.right_top(), box_r.right_bottom(), box_r.left_bottom(), box_r.left_top()];
    for sh in egui::Shape::dashed_line(&path, Stroke::new(1.0, pal.line), 4.0, 3.0) {
        p.add(sh);
    }
    let mut y = box_r.top() + 14.0;
    let x0 = box_r.left() + 14.0;
    let units_label = |a: &str, b: &str, pixel: bool| {
        if pixel {
            a.to_string()
        } else if unit == "px" {
            b.to_string()
        } else {
            format!("{b} ({unit})")
        }
    };
    for row in &rows {
        let rh = row.iter().map(|i| height_of(*i)).fold(0.0, f32::max);
        for (c, it) in row.iter().enumerate() {
            let w = if wide(*it) { inner_w } else { col_w };
            let x = x0 + if wide(*it) { 0.0 } else { c as f32 * (col_w + 12.0) };
            let r = Rect::from_min_size(pos2(x, y + rh - height_of(*it)), vec2(w, height_of(*it)));
            let id = |n: &str| Id::unique(("files-custom", n));
            let ix = |ui: &mut Ui, cx: &Cx, name: &str, text: &mut String, hint: &str| {
                let top = field_label(ui, cx, r, name);
                let box_r = Rect::from_min_size(pos2(r.left(), r.top() + top), vec2(w, m.control_h + 2.0));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(box_r));
                ui::input(&mut child, cx, id(name), text, w, hint)
            };
            match it {
                Item::Name => {
                    ix(ui, cx, "Name", &mut s.name, "Untitled");
                }
                Item::Width => {
                    let l = units_label("Grid width", "Width", s.spec.pixel);
                    ix(ui, cx, &l, &mut s.w_text, "");
                }
                Item::Height => {
                    let l = units_label("Grid height", "Height", s.spec.pixel);
                    ix(ui, cx, &l, &mut s.h_text, "");
                }
                Item::Fps => {
                    ix(ui, cx, "Frames a second", &mut s.fps_text, "");
                }
                Item::PixelSize => {
                    ix(ui, cx, "Size of one pixel", &mut s.ps_text, "");
                }
                Item::Dpi => {
                    let before = s.dpi_text.clone();
                    ix(ui, cx, "DPI", &mut s.dpi_text, "");
                    if s.dpi_text != before {
                        // The size you typed stays the same on paper, so the pixels change with the DPI.
                        s.read_text();
                        let new = s.dpi_text.trim().parse::<f64>().ok().filter(|d| d.is_finite());
                        let k = clean_dpi(new) / clean_dpi(s.spec.dpi);
                        s.spec.dpi = new.map(|d| clean_dpi(Some(d))).filter(|d| *d != 96.0);
                        s.spec.width *= k;
                        s.spec.height *= k;
                        let typed = s.dpi_text.clone();
                        s.sync_text();
                        s.dpi_text = typed;
                    }
                }
                Item::Ticks => {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                    child.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 28.0;
                        let mut px = s.spec.pixel;
                        if ui::tick(ui, cx, id("pixel"), &mut px, "Pixel art", 600, pal.text, m.fs) {
                            s.read_text();
                            s.spec = s.spec.set_pixel_mode(px);
                            s.sync_text();
                        }
                        let mut an = s.spec.animate == Some(true);
                        if ui::tick(ui, cx, id("animate"), &mut an, "Add animation", 600, pal.text, m.fs) {
                            s.spec.animate = Some(an);
                        }
                    });
                }
                Item::Naming => {
                    // `.ui-fav-save`: the name box, then Save and Cancel, level with the box's bottom.
                    let (save_b, cancel_b) = (crate::app::prefs::widgets::Btn::new("Save"), crate::app::prefs::widgets::Btn::new("Cancel"));
                    let (ss, cs) = (crate::app::prefs::widgets::btn_size(ui, cx, &save_b), crate::app::prefs::widgets::btn_size(ui, cx, &cancel_b));
                    let input_w = w - ss.x - cs.x - 16.0;
                    let top = field_label(ui, cx, r, "Name this favourite");
                    let box_r = Rect::from_min_size(pos2(r.left(), r.top() + top), vec2(input_w, m.control_h + 2.0));
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(box_r));
                    let mut name = s.naming.clone().unwrap_or_default();
                    let resp = ui::input(&mut child, cx, id("fav-name"), &mut name, input_w, "");
                    s.naming = Some(name.chars().take(favourites::MAX_NAME).collect());
                    if !s.naming_focused {
                        resp.request_focus();
                        s.naming_focused = true;
                    }
                    let (enter, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
                    let mut keep = enter && resp.has_focus();
                    let by = r.bottom() - ss.y;
                    let sr = Rect::from_min_size(pos2(r.left() + input_w + 8.0, by), ss);
                    let cr_ = Rect::from_min_size(pos2(sr.right() + 8.0, by), cs);
                    let mut prim = save_b;
                    prim.primary = true;
                    keep |= crate::app::prefs::widgets::button(ui, cx, id("fav-keep"), sr, &prim, true);
                    if crate::app::prefs::widgets::button(ui, cx, id("fav-cancel"), cr_, &cancel_b, true) || (esc && resp.has_focus()) {
                        s.naming = None;
                        s.naming_focused = false;
                    }
                    if keep {
                        s.read_text();
                        let name = s.naming.take().unwrap_or_default();
                        s.naming_focused = false;
                        *out = match favourites::add(&s.favs, &name, &s.spec.rememberable(), favourites::new_id()) {
                            Some((list, f)) => {
                                favourites::save(&list);
                                SheetOut::Say { msg: format!("Saved {}. It sits beside Doodle and Square.", f.name), warn: false }
                            }
                            None => SheetOut::Say { msg: format!("You have {} favourites already. Remove one to make room.", favourites::MAX_FAVOURITES), warn: true },
                        };
                    }
                }
                Item::End => {
                    s.read_text();
                    let (w_px, h_px) = s.spec.size();
                    let dims_words = if !s.spec.pixel && unit != "px" {
                        format!("Makes a {w_px} x {h_px} drawing ({}).", edit_ops::format_size(w_px as f64, h_px as f64, &unit, clean_dpi(s.spec.dpi)))
                    } else {
                        format!("Makes a {w_px} x {h_px} drawing.")
                    };
                    ui.painter().text(pos2(r.left(), r.center().y), egui::Align2::LEFT_CENTER, dims_words.clone(), font(look, 400, m.fs), pal.muted);
                    let sum_w = ui.painter().layout_no_wrap(dims_words.clone(), font(look, 400, m.fs), pal.muted).size().x;
                    let fav_b = crate::app::prefs::widgets::Btn::new("Save as favourite").icon("heart");
                    let start_b = crate::app::prefs::widgets::Btn::new("Start");
                    let (fs, sz) = (crate::app::prefs::widgets::btn_size(ui, cx, &fav_b), crate::app::prefs::widgets::btn_size(ui, cx, &start_b));
                    // Three things, spread with the space between them (`justify-content: space-between`).
                    let free = (r.width() - sum_w - fs.x - sz.x).max(0.0);
                    let fr = Rect::from_min_size(pos2(r.left() + sum_w + free / 2.0, r.center().y - fs.y / 2.0), fs);
                    let br = Rect::from_min_size(pos2(r.right() - sz.x, r.center().y - sz.y / 2.0), sz);
                    let full = s.favs.len() >= favourites::MAX_FAVOURITES;
                    if crate::app::prefs::widgets::button(ui, cx, id("fav"), fr, &fav_b, !full) {
                        s.read_text();
                        s.naming = Some(favourites::suggested_name(&s.spec.rememberable()));
                        s.naming_focused = false;
                    }
                    let mut prim = start_b;
                    prim.primary = true;
                    let enter = ui.input(|i| i.key_pressed(Key::Enter)) && ui.memory(|mm| mm.focused().is_some()) && s.naming.is_none();
                    if crate::app::prefs::widgets::button(ui, cx, id("start"), br, &prim, true) || enter {
                        remember_spec(&s.spec);
                        *out = SheetOut::Make { doc: new_doc::doc_from_custom(&s.spec), blobs: Blobs::new(), label: "drawing".into() };
                    }
                }
            }
        }
        y += rh + 12.0;
    }
}

/// The blank starters, in a row of sizes.
fn blank_row(ui: &mut Ui, cx: &mut Cx, blanks: &[&Template], inner_w: f32, out: &mut SheetOut) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let label = ui.painter().layout_no_wrap("Or start blank, with layers ready:".into(), font(look, 400, m.fs_small), pal.muted);
    let (r0, _) = ui.allocate_exact_size(vec2(inner_w, 46.0), Sense::hover());
    let mut x = r0.left();
    let mut y = r0.top();
    ui.painter().galley(pos2(x, y + 23.0 - label.size().y / 2.0), label.clone(), Color32::PLACEHOLDER);
    x += label.size().x + 4.0 + 8.0;
    for (i, t) in blanks.iter().enumerate() {
        let name = ui.painter().layout_no_wrap(t.name.clone(), font(look, 800, m.fs_small), pal.text);
        let size_text = format!("{}{}", t.size, if t.fps > 0.0 { format!(", {} fps", t.fps) } else { String::new() });
        let size = ui.painter().layout_no_wrap(size_text, font(look, 700, 11.0), pal.muted);
        let w = 6.0 + 38.0 + 10.0 + name.size().x.max(size.size().x) + 12.0;
        if x + w > r0.right() && x > r0.left() {
            x = r0.left();
            y += 46.0;
            ui.allocate_space(vec2(0.0, 46.0));
        }
        let r = Rect::from_min_size(pos2(x, y), vec2(w, 46.0));
        let resp = ui.interact(r, Id::unique(("files-sheet-blank", i)), Sense::click());
        let hot = resp.hovered();
        let rr = if hot { r.translate(vec2(0.0, -2.0)) } else { r };
        let rad = m.radius + 2.0;
        let p = ui.painter().clone();
        p.rect_filled(rr, cr(rad), pal.raised);
        p.rect_stroke(rr, cr(rad), Stroke::new(1.0, if hot { pal.sunny } else { pal.line }), StrokeKind::Inside);
        let bx = Rect::from_min_size(pos2(rr.left() + 6.0, rr.center().y - 19.0), vec2(38.0, 38.0));
        p.rect_filled(bx, cr(m.radius), pal.panel_2);
        let (aw, ah) = if t.aspect >= 1.0 { (30.0, (30.0 / t.aspect as f32).max(8.0)) } else { ((30.0 * t.aspect as f32).max(8.0), 30.0) };
        let shape = Rect::from_center_size(bx.center(), vec2(aw, ah));
        let tint = if t.kind == TKind::Pixel { ui::dim(pal.grape, 0.8) } else { ui::dim(pal.sunny_deep, 0.7) };
        p.rect_filled(shape, 3.0, pal.raised);
        p.rect_stroke(shape, 3.0, Stroke::new(2.0, tint), StrokeKind::Inside);
        let tx = bx.right() + 10.0;
        let th = name.size().y + size.size().y;
        p.galley(pos2(tx, rr.center().y - th / 2.0), name.clone(), Color32::PLACEHOLDER);
        p.galley(pos2(tx, rr.center().y - th / 2.0 + name.size().y), size, Color32::PLACEHOLDER);
        if hot {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            let (doc, blobs) = t.make();
            *out = SheetOut::Make { doc, blobs, label: t.name.to_lowercase() };
        }
        x += w + 8.0;
    }
}

/// A template's picture: the frame, fitted to 280 on its longest side.
pub fn draw_thumb(doc: &Value, blobs: &Blobs, frame: f64) -> Option<egui::ColorImage> {
    let (dw, dh) = (doc["width"].as_f64().unwrap_or(1.0), doc["height"].as_f64().unwrap_or(1.0));
    let scale = 280.0 / 1f64.max(dw).max(dh);
    let frame = frame.min((doc["length"].as_f64().unwrap_or(1.0) - 1.0).max(0.0));
    let img = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let scene = fl_render::build_scene_blobs(doc, blobs, frame, &fl_render::RenderOptions::default(), &fl_render::View::export(dw, dh, scale));
        fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: false }).ok()
    }))
    .ok()
    .flatten()?;
    Some(egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba))
}

/// Draws each example's first picture on a worker, one at a time.
fn start_thumbs(ctx: &Context) -> Thumbs {
    let (tx, rx) = std::sync::mpsc::channel();
    let wake = ctx.clone();
    std::thread::Builder::new()
        .name("example pictures".into())
        .spawn(move || {
            for (i, t) in templates::all().iter().enumerate() {
                if t.blank {
                    continue;
                }
                let (doc, blobs) = t.picture();
                if let Some(ci) = draw_thumb(&doc, &blobs, t.thumbnail) {
                    if tx.send((i, ci)).is_err() {
                        return;
                    }
                    wake.request_repaint();
                }
            }
        })
        .ok();
    Thumbs { rx, textures: vec![None; templates::all().len()] }
}

#[allow(dead_code)]
fn unused(_: &Palette, _: Pos2) {}

#[cfg(test)]
mod units_tests {
    use super::*;

    fn sheet(units: &str) -> Sheet {
        let mut s = Sheet::new(SheetMode::New, true, &[]);
        s.spec = CustomSpec::default();
        s.units = units.into();
        s.sync_text();
        s
    }

    #[test]
    fn the_boxes_show_the_size_in_the_persons_units_and_read_it_back_in_pixels() {
        let mut s = sheet("mm");
        assert_eq!(s.text_unit, "mm");
        assert_eq!((s.w_text.as_str(), s.h_text.as_str()), ("211.7", "158.8"));
        s.w_text = "100".into();
        s.read_text();
        assert_eq!(s.spec.width, edit_ops::to_px(100.0, "mm", 96.0));
    }

    #[test]
    fn changing_the_units_keeps_the_same_size() {
        let mut s = sheet("px");
        assert_eq!(s.w_text, "800");
        s.units = "in".into();
        s.read_text();
        s.sync_text();
        assert_eq!(s.text_unit, "in");
        assert_eq!(s.w_text, "8.33");
        s.units = "px".into();
        s.read_text();
        s.sync_text();
        assert_eq!(s.spec.width.round(), 800.0);
    }

    #[test]
    fn pixel_art_stays_in_grid_squares() {
        let mut s = sheet("cm");
        s.spec = s.spec.set_pixel_mode(true);
        assert_eq!(s.unit_now(), "px");
    }

    #[test]
    fn a_card_says_its_size_in_the_units() {
        assert_eq!(preset_to_card(&PRESETS[0], "px").size, format!("{} x {}", PRESETS[0].width, PRESETS[0].height));
        assert!(preset_to_card(&PRESETS[0], "mm").size.ends_with(" mm"));
    }
}

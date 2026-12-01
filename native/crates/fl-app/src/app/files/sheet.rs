//! The New drawing screen (`Welcome.tsx`): the start screen with its cards (Doodle, Square, Pixel art, Custom), the form for your
//! own size, Pick up where you left off, the recovery card and the examples. The same sheet is the Welcome screen on a start and
//! after Close drawing. Without Quill (he is not in the native app yet) it reads as today's does with him turned off.

use super::ctl::Found;
use super::new_doc::{self, CustomSpec, PRESETS, Preset};
use super::pixel_chooser::{self, SizeState};
use super::pictures::{Pictures, decode_png};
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
}

pub struct Sheet {
    pub mode: SheetMode,
    pub custom_open: bool,
    pub spec: CustomSpec,
    name: String,
    w_text: String,
    h_text: String,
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
        let _ = super::disk::write_text(&p, &serde_json::json!({"last": spec.rememberable().to_json(false)}).to_string());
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
        let mut s = Sheet { mode, custom_open: custom, name: spec.name.clone(), w_text: String::new(), h_text: String::new(), fps_text: String::new(), ps_text: String::new(), spec, recent: recent.to_vec(), pics: Pictures::empty(), pics_made: false, logo: None, scroll_to_examples: to_examples, clock: Clock::from_env(), dont_show: false, thumbs: None, px_size: SizeState::new() };
        s.sync_text();
        s
    }

    fn sync_text(&mut self) {
        self.w_text = num_text(self.spec.width);
        self.h_text = num_text(self.spec.height);
        self.fps_text = num_text(self.spec.fps);
        self.ps_text = num_text(self.spec.pixel_size);
    }

    fn read_text(&mut self) {
        let n = |s: &str| s.trim().parse::<f64>().unwrap_or(0.0);
        self.spec.name = self.name.clone();
        self.spec.width = n(&self.w_text);
        self.spec.height = n(&self.h_text);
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

fn preset_to_card(p: &Preset) -> PresetCard {
    PresetCard { title: p.title.to_string(), size: p.grid.map_or(format!("{} x {}", p.width, p.height), |g| format!("{} x {} pixels", g.0, g.1)), blurb: p.blurb.to_string(), art_icon: p.icon, aspect: (p.width / p.height) as f32, pixel: p.pixel_size.is_some(), chosen: false }
}

// ---------------------------------------------------------------- the example card

fn example_height(ui: &Ui, look: Look, t: &Template, w: f32) -> f32 {
    let p = ui.painter();
    let name = p.layout_no_wrap(t.name.clone(), font(look, 800, 13.0), Color32::WHITE);
    let blurb = galley(p, &t.blurb, font(look, 400, 12.0), Color32::WHITE, w - 20.0, Some(16.2));
    // At most three lines of blurb.
    let blurb_h = blurb.size().y.min(16.2 * 3.0);
    let tags = if t.tags.is_empty() { 0.0 } else { 2.0 + 4.0 + 18.0 };
    10.0 + 104.0 + 4.0 + 4.0 + name.size().y + 4.0 + blurb_h + tags + 10.0
}

fn example_card(ui: &mut Ui, cx: &mut Cx, id: Id, r: Rect, t: &Template, tex: Option<&TextureHandle>) -> bool {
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
    let aspect = t.aspect as f32;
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
    let name = p.layout_no_wrap(t.name.clone(), font(look, 800, 13.0), pal.text);
    p.galley(pos2(art.left(), y), name.clone(), Color32::PLACEHOLDER);
    y += name.size().y + 4.0;
    let blurb = galley(&p, &t.blurb, font(look, 400, 12.0), pal.muted, r.width() - 20.0, Some(16.2));
    p.with_clip_rect(Rect::from_min_size(pos2(art.left(), y), vec2(r.width() - 20.0, 16.2 * 3.0))).galley(pos2(art.left(), y), blurb.clone(), Color32::PLACEHOLDER);
    y += blurb.size().y.min(16.2 * 3.0) + 2.0 + 4.0;
    if !t.tags.is_empty() {
        let (shown, more) = templates::chips(&t.tags);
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
pub fn show(ctx: &Context, cx: &mut Cx, s: &mut Sheet, found: Option<&Found>, tz: &jiff::tz::TimeZone, now: f64) -> SheetOut {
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
            // ---- the head
            let head = ui.allocate_exact_size(vec2(width, 22.0 + 64.0 + 8.0), Sense::hover()).0;
            if let Some(t) = &s.logo {
                ui.painter().image(t.id(), Rect::from_min_size(pos2(head.left() + 24.0, head.top() + 22.0), vec2(64.0, 64.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            let title = if s.mode == SheetMode::Welcome { "What would you like to make?" } else { "Start something new" };
            let tg = ui.painter().layout_no_wrap(title.to_string(), font(look, 800, 24.0), pal.text);
            let lead = ui.painter().layout_no_wrap("Pick any card. You can always change your mind later.".to_string(), font(look, 400, m.fs), pal.muted);
            let th = tg.size().y + 4.0 + lead.size().y;
            let ty = head.top() + 22.0 + (64.0 - th) / 2.0;
            ui.painter().galley(pos2(head.left() + 24.0 + 64.0 + 16.0, ty), tg.clone(), Color32::PLACEHOLDER);
            ui.painter().galley(pos2(head.left() + 24.0 + 64.0 + 16.0, ty + tg.size().y + 4.0), lead, Color32::PLACEHOLDER);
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
                    let b = p.layout_no_wrap(format!("{} was still open when Frameling closed. We kept a copy.", f.name), font(look, 400, 13.0), pal.muted);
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

            // ---- the cards
            pad(ui, 14.0, &mut |ui| {
                let (n, w) = columns(inner_w, 148.0, 12.0);
                let mut cards: Vec<(PresetCard, Option<usize>)> = PRESETS.iter().enumerate().filter(|(_, p)| p.pixel_size.is_none()).map(|(i, p)| (preset_to_card(p), Some(i))).collect();
                cards.push((PresetCard { title: "Custom".into(), size: "Your own size".into(), blurb: "Choose the size, pixel art or not, and whether it moves.".into(), art_icon: "settings", aspect: 1.0, pixel: false, chosen: s.custom_open }, None));
                let heights: Vec<f32> = cards.iter().map(|(c, _)| preset_height(ui, look, c, w)).collect();
                let (rects, total) = lay_out(&heights, n, w, 12.0);
                let (area, _) = ui.allocate_exact_size(vec2(inner_w, total), Sense::hover());
                let last = cards.len() - 1;
                for (i, (c, preset)) in cards.iter().enumerate() {
                    let r = rects[i].translate(area.min.to_vec2());
                    if preset_card(ui, cx, Id::unique(("files-sheet-card", i)), r, c, i == 0) {
                        match (preset, i) {
                            (Some(pi), _) => out = SheetOut::Make { doc: new_doc::doc_from_preset(&PRESETS[*pi]), blobs: Blobs::new(), label: PRESETS[*pi].title.to_lowercase() },
                            (None, i) if i == last => s.custom_open = !s.custom_open,
                            _ => {}
                        }
                    }
                }
            });
            ui::gap(ui, 14.0);

            // ---- pixel art starters (with Quill off, the four ways sit on the sheet)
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
                    let (n, w) = columns(inner_w, 140.0, 12.0);
                    let list: Vec<(usize, &Template)> = all.iter().enumerate().filter(|(_, t)| !t.blank).collect();
                    let heights: Vec<f32> = list.iter().map(|(_, t)| example_height(ui, look, t, w)).collect();
                    let (rects, total) = lay_out(&heights, n, w, 12.0);
                    let (area, _) = ui.allocate_exact_size(vec2(inner_w, total), Sense::hover());
                    for (k, (i, t)) in list.iter().enumerate() {
                        let r = rects[k].translate(area.min.to_vec2());
                        let tex = s.thumbs.as_ref().and_then(|th| th.textures.get(*i)).and_then(|t| t.as_ref());
                        if example_card(ui, cx, Id::unique(("files-sheet-example", i)), r, t, tex) {
                            let (doc, blobs) = t.make();
                            out = SheetOut::Make { doc, blobs, label: t.name.to_lowercase() };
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
        Fps,
        PixelSize,
        End,
    }
    let mut items = vec![Item::Name, Item::Width, Item::Height, Item::Ticks];
    if s.spec.animate == Some(true) {
        items.push(Item::Fps);
    }
    if s.spec.pixel {
        items.push(Item::PixelSize);
    }
    items.push(Item::End);
    let wide = |i: Item| matches!(i, Item::Name | Item::Ticks | Item::End);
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
    let units_label = |a: &str, b: &str, pixel: bool| if pixel { a.to_string() } else { b.to_string() };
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
                Item::End => {
                    s.read_text();
                    let (w_px, h_px) = s.spec.size();
                    ui.painter().text(pos2(r.left(), r.center().y), egui::Align2::LEFT_CENTER, format!("Makes a {w_px} x {h_px} drawing."), font(look, 400, m.fs), pal.muted);
                    let b = crate::app::prefs::widgets::Btn::new("Start");
                    let sz = crate::app::prefs::widgets::btn_size(ui, cx, &b);
                    let br = Rect::from_min_size(pos2(r.right() - sz.x, r.center().y - sz.y / 2.0), sz);
                    let mut prim = b;
                    prim.primary = true;
                    let enter = ui.input(|i| i.key_pressed(Key::Enter)) && ui.memory(|mm| mm.focused().is_some());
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
                let (doc, blobs) = t.make();
                let scale = 280.0 / 1f64.max(doc["width"].as_f64().unwrap_or(1.0)).max(doc["height"].as_f64().unwrap_or(1.0));
                let (dw, dh) = (doc["width"].as_f64().unwrap_or(1.0), doc["height"].as_f64().unwrap_or(1.0));
                let frame = t.thumbnail.min((doc["length"].as_f64().unwrap_or(1.0) - 1.0).max(0.0));
                let img = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let scene = fl_render::build_scene_blobs(&doc, &blobs, frame, &fl_render::RenderOptions::default(), &fl_render::View::export(dw, dh, scale));
                    fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: false }).ok()
                }))
                .ok()
                .flatten();
                if let Some(img) = img {
                    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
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

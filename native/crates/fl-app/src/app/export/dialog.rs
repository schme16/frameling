//! The Export window (`ExportDialog.tsx`, `options/`, `export.css`): the formats as cards on the left, what this format asks on the
//! right, and a foot with what will come out, Cancel and Export. State and one function that draws it and says what the person did.

use crate::app::files::snapshot::Snapshot;
use crate::app::files::ui::{self, Kind};
use crate::app::prefs::widgets::{cr, Cx};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::with_alpha;
use egui::epaint::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, Context, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use fl_doc::jv::{f_or, list, s};
use fl_export::gif::GIF_MAX_FPS;
use fl_export::plan::{art_scale, clip_loop_words, drawn_frames, has_pixel_layers, in_out_range, scale_choices, sheet_real_size, with_real_size, Plan};
use fl_export::settings::{format_info, split_formats, Content, ExportSettings, FormatInfo, JsonStyle, Layout, RangeKind, ENGINES};
use serde_json::Value;
use std::rc::Rc;
use std::sync::Arc;

/// The window and what it is holding: the copy of the drawing it plans against, and the choices so far.
pub struct Dialog {
    /// The drawing, taken out of the copy so the window can hold it cheaply while it draws.
    pub doc: Rc<Value>,
    /// The rest of the copy (the pixels, the playhead); its own `doc` is empty while the window has it.
    pub snap: Snapshot,
    pub st: ExportSettings,
    /// "More formats" open.
    pub more: bool,
    /// Something that went wrong the last time, in plain words.
    pub error: Option<String>,
    columns: String,
    padding: String,
    extrude: String,
    features: std::cell::OnceCell<fl_export::carries::DocFeatures>,
    /// The named ways out this drawing keeps (what the window shows; the store gets the same change through `way_cmd`).
    pub ways: Vec<Value>,
    /// A way being named (the box is open) and what has been typed.
    pub naming: bool,
    pub way_name: String,
    /// What the person asked for with the ways, for the owner of the window to put into the drawing.
    pub way_cmd: Option<WayCmd>,
    /// The name box (`items.rs`), what it and the layers were last worked out for, and whether "Transparent background" was ticked before
    /// Layers was picked.
    pub name: super::items::NameBox,
    /// The name is the file's, and stream-safe mode is keeping file names off the screen.
    pub hide_name: bool,
    pub item_cache: super::items::Cache,
    pub before_layers: Option<bool>,
    /// How the shots of several artboards fit one film (`artboards.rs`).
    pub atlas: super::artboards::Atlas,
    /// What the artboard plan and the joined film were last worked out for.
    pub ab_cache: super::artboards::Cache,
}

/// A change to the drawing's saved ways.
#[derive(Debug, Clone, PartialEq)]
pub enum WayCmd {
    /// Keep the current choices under this name.
    Save(String),
    Forget(String),
}

impl Dialog {
    pub fn new(mut snap: Snapshot, st: ExportSettings, error: Option<String>) -> Dialog {
        let more = !format_info(&st.format).popular.is_some();
        let doc = Rc::new(std::mem::take(&mut snap.doc));
        let ways = fl_export::ways::ways_of(doc.get("exports"));
        Dialog { doc, columns: st.sheet.columns.to_string(), padding: st.sheet.padding.to_string(), extrude: st.sheet.extrude.to_string(), ways, snap, st, more, error, features: Default::default(), naming: false, way_name: String::new(), way_cmd: None, name: Default::default(), hide_name: false, item_cache: Default::default(), before_layers: None, atlas: Default::default(), ab_cache: Default::default() }
    }

    /// What this drawing uses that some formats can't carry (worked out once).
    pub fn features(&self) -> &fl_export::carries::DocFeatures {
        self.features.get_or_init(|| fl_export::carries::doc_features(&self.doc))
    }

    /// The settings as they go out: a sprite sheet for an engine, made of pixel art, is at real size whatever the buttons last said.
    pub fn settings(&self) -> ExportSettings {
        let mut st = with_real_size(&self.doc, &self.st);
        // The files look for their picture next to them. A path kept by an older version isn't shown here, so it isn't used either.
        st.sheet.godot_path.clear();
        st
    }

    /// The copy whole again, to hand to the worker.
    pub fn into_snapshot(self) -> Snapshot {
        let mut snap = self.snap;
        snap.doc = Rc::try_unwrap(self.doc).unwrap_or_else(|rc| (*rc).clone());
        snap
    }

    pub fn frame(&self) -> usize {
        self.snap.frame.max(0.0) as usize
    }

    pub fn plan(&self) -> Plan {
        let st = self.settings();
        // "All in order, as one" is planned on the joined film itself, so its size and frames are what comes out.
        let mut p = super::items::base_plan(self);
        // A video needs FFmpeg, and says so here, before anyone waits for a drawing.
        if p.problem.is_none() && matches!(st.format.as_str(), "mp4" | "webm") {
            p.problem = fl_export::video::support(&st.format, st.webm_codec.as_deref().unwrap_or("av1"), false).err();
        }
        if p.problem.is_none() && st.format == "prores" {
            p.problem = fl_export::video::prores_support().err();
        }
        // Several artboards: what is wrong with any of them is what the window says.
        if let Some(why) = super::artboards::plan_of(self).and_then(|a| a.problem.clone()) {
            p.problem = Some(why);
        }
        p
    }
}

/// What the person did.
#[derive(Debug, PartialEq, Eq)]
pub enum Out {
    Open,
    Close,
    Export,
    /// The help icon beside the title was pressed.
    Help,
}

const W: f32 = 860.0;
const PAD: f32 = 20.0;
/// The space between one section of the right column and the next.
const SECTION_GAP: f32 = 18.0;

pub(in crate::app) fn heading(ui: &mut Ui, cx: &Cx, text: &str, width: f32) {
    ui::words(ui, text, 800, cx.look.metrics().fs, cx.pal.text, cx.look, width);
    ui::gap(ui, 8.0);
}

/// The small heading inside a section (`.ex-sub`): "For a game engine", "Something else".
pub(super) fn sub_heading(ui: &mut Ui, cx: &Cx, text: &str, width: f32) {
    ui::words(ui, text, 800, cx.look.metrics().fs_small, cx.pal.muted, cx.look, width);
    ui::gap(ui, 6.0);
}

/// Words that do something, as a link (`.ex-link`): the accent colour, underlined. True when pressed.
pub(super) fn link(ui: &mut Ui, cx: &Cx, _id: Id, text: &str, enabled: bool) -> bool {
    let m = cx.look.metrics();
    let colour = if enabled { cx.pal.accent } else { cx.pal.faint };
    let g = ui.painter().layout_no_wrap(text.to_string(), font(cx.look, 600, m.fs_small), colour);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x, g.size().y + 4.0), if enabled { Sense::click() } else { Sense::hover() });
    let at = pos2(r.left(), r.top() + 2.0);
    ui.painter().galley(at, g.clone(), Color32::PLACEHOLDER);
    let y = at.y + g.size().y - 1.0;
    ui.painter().line_segment([pos2(at.x, y), pos2(at.x + g.size().x, y)], Stroke::new(1.0, colour));
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

pub(in crate::app) fn note(ui: &mut Ui, cx: &Cx, text: &str, width: f32) {
    ui::words(ui, text, 400, cx.look.metrics().fs_small, cx.pal.muted, cx.look, width);
    ui::gap(ui, 4.0);
}

/// A note with a link at its end (`.ex-link`). True when the link was pressed.
pub(super) fn note_link(ui: &mut Ui, cx: &Cx, id: Id, text: &str, link: &str, width: f32) -> bool {
    let m = cx.look.metrics();
    let mut job = LayoutJob::default();
    job.wrap = TextWrapping::wrap_at_width(width);
    job.append(text, 0.0, TextFormat { font_id: font(cx.look, 400, m.fs_small), color: cx.pal.muted, ..Default::default() });
    job.append(" ", 0.0, TextFormat { font_id: font(cx.look, 400, m.fs_small), color: cx.pal.muted, ..Default::default() });
    let link_at = job.sections.len();
    job.append(link, 0.0, TextFormat { font_id: font(cx.look, 600, m.fs_small), color: cx.pal.tip_link, underline: Stroke::new(1.0, cx.pal.tip_link), ..Default::default() });
    let g = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g.clone(), Color32::PLACEHOLDER);
    // The link is the last words: its box is the end of the last row.
    let _ = link_at;
    let lw = ui.painter().layout_no_wrap(link.to_string(), font(cx.look, 600, m.fs_small), cx.pal.text).size().x;
    let last = g.rows.last().map(|row| row.rect()).unwrap_or(egui::Rect::NOTHING);
    let box_r = Rect::from_min_max(pos2(r.min.x + last.max.x - lw, r.min.y + last.min.y), pos2(r.min.x + last.max.x, r.min.y + last.max.y));
    let resp = ui.interact(box_r, id, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui::gap(ui, 4.0);
    resp.clicked()
}

/// One of the pills of a row (`.ex-seg button`).
pub struct Pill {
    pub label: String,
    pub enabled: bool,
    /// Said on hover when it can't be pressed.
    pub why: String,
}

impl Pill {
    pub fn on(label: &str) -> Pill {
        Pill { label: label.into(), enabled: true, why: String::new() }
    }
    pub fn when(label: &str, enabled: bool) -> Pill {
        Pill { label: label.into(), enabled, why: String::new() }
    }
}

/// A row of pills that wraps, one chosen. Says which was pressed.
pub fn pills(ui: &mut Ui, cx: &Cx, id: &str, width: f32, items: &[Pill], on: Option<usize>) -> Option<usize> {
    let m = cx.look.metrics();
    let pal = cx.pal;
    let h = 28.0;
    let galleys: Vec<_> = items.iter().map(|p| ui.painter().layout_no_wrap(p.label.clone(), font(cx.look, 700, m.fs), pal.text)).collect();
    // Where each goes: along the row, down when the next would not fit.
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut at = Vec::new();
    for g in &galleys {
        let w = g.size().x + 24.0 + 2.0;
        if x > 0.0 && x + w > width {
            x = 0.0;
            y += h + 4.0;
        }
        at.push((x, y, w));
        x += w + 4.0;
    }
    let total = vec2(width, y + h);
    let (area, _) = ui.allocate_exact_size(total, Sense::hover());
    let mut pressed = None;
    for (i, (p, g)) in items.iter().zip(&galleys).enumerate() {
        let (px, py, w) = at[i];
        let r = Rect::from_min_size(area.min + vec2(px, py), vec2(w, h));
        let resp = ui.interact(r, Id::unique(("export-pill", id, i)), if p.enabled { Sense::click() } else { Sense::hover() });
        let chosen = on == Some(i);
        let hot = resp.hovered() && p.enabled && !chosen;
        let fade = if p.enabled { 1.0 } else { 0.5 };
        let (bg, fg, border) = if chosen { (pal.chosen_bg, pal.chosen_fg, Color32::TRANSPARENT) } else { (if hot { pal.hover_bg } else { pal.panel_2 }, pal.text, pal.line) };
        ui.painter().rect_filled(r, cr(cx.pill(h)), with_alpha(bg, fade));
        ui.painter().rect_stroke(r, cr(cx.pill(h)), Stroke::new(1.0, with_alpha(border, fade)), StrokeKind::Inside);
        let galley = ui.painter().layout_no_wrap(p.label.clone(), font(cx.look, 700, m.fs), with_alpha(fg, fade));
        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - galley.size().y / 2.0), galley, Color32::PLACEHOLDER);
        if resp.has_focus() && p.enabled {
            ui.painter().rect_stroke(r.expand(2.0), cr(cx.pill(h) + 2.0), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
        }
        if p.enabled && resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if !p.enabled && !p.why.is_empty() {
            resp.clone().on_hover_text(&p.why);
        }
        if resp.clicked() {
            pressed = Some(i);
        }
    }
    ui::gap(ui, 6.0);
    pressed
}

/// A tick box with its words (`Check`), faint with a reason under it when it can't be used.
pub(in crate::app) fn check(ui: &mut Ui, cx: &Cx, id: &str, on: bool, label: &str, enabled: bool, why: &str, width: f32) -> Option<bool> {
    let mut v = on && enabled;
    let colour = if enabled { cx.pal.text } else { with_alpha(cx.pal.text, 0.6) };
    let pressed = ui::tick(ui, cx, Id::unique(("export-check", id)), &mut v, label, 400, colour, cx.look.metrics().fs);
    if !enabled && !why.is_empty() {
        ui::words(ui, why, 400, cx.look.metrics().fs_small, cx.pal.muted, cx.look, width - 24.0);
    }
    ui::gap(ui, 4.0);
    (pressed && enabled).then_some(v)
}

pub(super) fn seg(ui: &mut Ui, cx: &mut Cx, id: &str, width: f32, options: &[(&str, &str)], value: &str) -> Option<String> {
    // Short rows of choices share the pill look of the dialog.
    let items: Vec<Pill> = options.iter().map(|o| Pill::on(o.1)).collect();
    let on = options.iter().position(|o| o.0 == value);
    pills(ui, cx, id, width, &items, on).map(|i| options[i].0.to_string())
}

/// The drop-down for which clip.
pub(super) fn clip_select(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, width: f32) {
    let clips: Vec<(String, String)> = list(&d.doc, "clips")
        .iter()
        .map(|c| {
            let (a, b) = (f_or(c, "start", 0.0), f_or(c, "end", 0.0));
            (s(c, "id").unwrap_or("").to_string(), format!("{} (frames {} to {})", s(c, "name").unwrap_or(""), a.min(b) + 1.0, a.max(b) + 1.0))
        })
        .collect();
    if clips.is_empty() {
        return;
    }
    let labels: Vec<&str> = clips.iter().map(|c| c.1.as_str()).collect();
    let selected = clips.iter().position(|c| Some(c.0.as_str()) == d.st.clip_id.as_deref()).unwrap_or(0);
    let w = width.min(crate::app::shell::widgets::select_width(ui.painter(), cx.look, &labels, width));
    let (r, _) = ui.allocate_exact_size(vec2(w, crate::app::shell::widgets::select_height(cx.look)), Sense::hover());
    let sel = crate::app::shell::widgets::Select { id: Id::unique("export-clip"), labels: &labels, selected, enabled: true };
    if let Some(i) = crate::app::shell::widgets::select(ui, cx.look, cx.pal, &sel, r) {
        d.st.clip_id = Some(clips[i].0.clone());
    }
    ui::gap(ui, 6.0);
}

pub(super) fn number_field(ui: &mut Ui, cx: &Cx, id: &str, label: &str, small: &str, text: &mut String, max: u32, width: f32) -> Option<u32> {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui::words(ui, label, 700, cx.look.metrics().fs, cx.pal.text, cx.look, width);
        ui::gap(ui, 4.0);
        let before = text.clone();
        let r = ui::input(ui, cx, Id::unique(("export-number", id)), text, width, "");
        if r.changed() {
            text.retain(|c| c.is_ascii_digit());
            text.truncate(3);
        }
        let value = text.parse::<u32>().unwrap_or(0).min(max);
        if r.lost_focus() {
            *text = value.to_string();
        }
        ui::words(ui, small, 400, cx.look.metrics().fs_small, cx.pal.muted, cx.look, width);
        (*text != before).then_some(value)
    })
    .inner
}

// ---------------------------------------------------------------- the cards

fn card_galleys(ui: &Ui, cx: &Cx, f: &FormatInfo, chosen: bool, w: f32, fade: f32) -> (Arc<egui::Galley>, Arc<egui::Galley>, f32) {
    let m = cx.look.metrics();
    let ink = if chosen { cx.pal.chosen_fg } else { cx.pal.text };
    let (fg, fg2) = (with_alpha(ink, fade), with_alpha(ink, fade));
    let text_w = w - 24.0 - 24.0 - 8.0;
    let mut job = LayoutJob::default();
    job.wrap = TextWrapping::wrap_at_width(text_w);
    job.append(f.title, 0.0, TextFormat { font_id: font(cx.look, 800, 14.0), color: fg, ..Default::default() });
    job.append(" ", 0.0, TextFormat { font_id: font(cx.look, 800, 14.0), color: fg, ..Default::default() });
    job.append(f.tag, 0.0, TextFormat { font_id: font(cx.look, 600, m.fs_small), color: with_alpha(fg, 0.7), ..Default::default() });
    let title = ui.painter().layout_job(job);
    let good_text = if f.live { f.good_for } else { f.later };
    let mut job2 = LayoutJob::default();
    job2.wrap = TextWrapping::wrap_at_width(text_w);
    job2.append(good_text, 0.0, TextFormat { font_id: font(cx.look, 400, m.fs_small), color: with_alpha(fg2, 0.85), line_height: Some(m.fs_small * 1.35), ..Default::default() });
    let good = ui.painter().layout_job(job2);
    let h = 10.0 + title.size().y + 4.0 + good.size().y + 10.0;
    (title, good, h)
}

/// The cards of the formats, two across. Says which was pressed.
fn cards(ui: &mut Ui, cx: &mut Cx, d: &Dialog, list_of: &[&'static FormatInfo], width: f32) -> Option<&'static str> {
    let card_w = ((width - 8.0) / 2.0).floor();
    let mut pressed = None;
    for row in list_of.chunks(2) {
        let parts: Vec<_> = row.iter().map(|f| card_galleys(ui, cx, f, d.st.format == f.id, card_w, if f.live { 1.0 } else { 0.55 })).collect();
        let h = parts.iter().map(|p| p.2).fold(0.0, f32::max);
        let (area, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        for (i, f) in row.iter().enumerate() {
            let r = Rect::from_min_size(area.min + vec2(i as f32 * (card_w + 8.0), 0.0), vec2(card_w, h));
            let chosen = d.st.format == f.id;
            let resp = ui.interact(r, Id::unique(("export-format", f.id)), if f.live { Sense::click() } else { Sense::hover() });
            let hot = resp.hovered() && f.live;
            let fade = if f.live { 1.0 } else { 0.55 };
            let (bg, border) = if chosen { (cx.pal.chosen_bg, Color32::TRANSPARENT) } else { (if hot { cx.pal.hover_bg } else { cx.pal.panel_2 }, cx.pal.line) };
            let lift = if hot { -1.0 } else { 0.0 };
            let r = r.translate(vec2(0.0, lift));
            // Where a quest can point at it (the GIF card, the PNG picture card, the sprite sheet card).
            crate::app::quests::targets::note(ui.ctx(), &format!("format:{}", f.id), r);
            let radius = cr(cx.look.metrics().radius);
            ui.painter().rect_filled(r, radius, with_alpha(bg, fade));
            ui.painter().rect_stroke(r, radius, Stroke::new(1.0, with_alpha(border, fade)), StrokeKind::Inside);
            let ink = if chosen { cx.pal.chosen_fg } else { cx.pal.text };
            cx.icons.paint_at(ui, f.icon, pos2(r.left() + 12.0 + 11.0, r.top() + 10.0 + 11.0), 22.0, with_alpha(ink, fade));
            let (t, g, _) = &parts[i];
            let tx = r.left() + 12.0 + 24.0 + 8.0;
            ui.painter().galley(pos2(tx, r.top() + 10.0), t.clone(), Color32::PLACEHOLDER);
            ui.painter().galley(pos2(tx, r.top() + 10.0 + t.size().y + 4.0), g.clone(), Color32::PLACEHOLDER);
            if resp.has_focus() && f.live {
                ui.painter().rect_stroke(r.expand(2.0), cr(cx.look.metrics().radius + 2.0), Stroke::new(2.0, cx.pal.focus), StrokeKind::Outside);
            }
            if hot {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                pressed = Some(f.id);
            }
        }
        ui::gap(ui, 8.0);
    }
    pressed
}

// ---------------------------------------------------------------- what each format asks

fn id_is_ai_one(st: &fl_export::settings::ExportSettings) -> bool {
    st.format == "ai" && fl_export::settings::ai_frames_of(st) == "one"
}

/// Every layer as one picture of a single file: there are no frames to choose between, and no animation on a sheet.
fn layers_in_one(d: &Dialog) -> bool {
    super::items::kind(d) == fl_export::settings::Items::Layers && super::items::mode(d) == fl_export::artboard_export::Mode::Joined
}

/// Artboards packed onto one sheet.
pub(super) fn packed_artboards(d: &Dialog) -> bool {
    super::items::kind(d) == fl_export::settings::Items::Artboards && super::items::mode(d) == fl_export::artboard_export::Mode::Atlas
}

fn which_frames(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    let doc = d.doc.clone();
    let info = format_info(&d.st.format);
    let still = !fl_export::plan::doc_length(&doc).gt(&1) && !doc.get("animated").and_then(|v| v.as_bool()).unwrap_or(false);
    if !info.animated || (id_is_ai_one(&d.st)) {
        let f = d.plan().range.start;
        note(ui, cx, &super::items::single_frame_note(d, f), w);
        return;
    }
    if layers_in_one(d) {
        note(ui, cx, &super::items::single_frame_note(d, d.frame()), w);
        return;
    }
    if packed_artboards(d) {
        note(ui, cx, "Every frame of each ticked artboard goes on the sheet.", w);
        return;
    }
    if still {
        note(ui, cx, "This drawing is a picture, so it comes out as one frame. Add animation to give it frames to export.", w);
        return;
    }
    heading(ui, cx, "Which frames", w);
    let clips = list(&doc, "clips");
    let io = in_out_range(&doc);
    let mut items = vec![("all", Pill::on("Whole animation")), ("clip", Pill::when("A clip", !clips.is_empty()))];
    if io.is_some() {
        items.push(("inOut", Pill::on("Play range")));
    }
    items.push(("frame", Pill::on("This frame")));
    let value = match d.st.range {
        RangeKind::All => "all",
        RangeKind::Clip => "clip",
        RangeKind::InOut => "inOut",
        RangeKind::Frame => "frame",
    };
    let on = items.iter().position(|i| i.0 == value);
    let pills_only: Vec<Pill> = items.iter().map(|i| Pill { label: i.1.label.clone(), enabled: i.1.enabled, why: String::new() }).collect();
    if let Some(i) = pills(ui, cx, "range", w, &pills_only, on) {
        match items[i].0 {
            "all" => d.st.range = RangeKind::All,
            "clip" => {
                d.st.range = RangeKind::Clip;
                if d.st.clip_id.is_none() {
                    d.st.clip_id = clips.first().and_then(|c| s(c, "id")).map(str::to_string);
                }
            }
            "inOut" => d.st.range = RangeKind::InOut,
            _ => d.st.range = RangeKind::Frame,
        }
    }
    if d.st.range == RangeKind::All {
        if let Some(n) = drawn_frames(&doc) {
            let len = fl_export::plan::doc_length(&doc);
            note(ui, cx, &format!("Nothing is drawn after frame {n}, so frames {} to {len} would come out empty.", n + 1), w);
        }
    }
    if let (RangeKind::InOut, Some(io)) = (d.st.range, io) {
        note(ui, cx, &format!("Frames {} to {}: the play range you set on the timeline.", io.start + 1, io.end + 1), w);
    }
    if d.st.range == RangeKind::Clip && !clips.is_empty() {
        clip_select(ui, cx, d, w);
    }
}

fn size_options(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    let doc = d.doc.clone();
    heading(ui, cx, "Size", w);
    let art = art_scale(&doc);
    if let Some(a) = sheet_real_size(&doc, &d.st) {
        let (aw, ah) = ((f_or(&doc, "width", 0.0) * a).round(), (f_or(&doc, "height", 0.0) * a).round());
        note(ui, cx, &format!("Real size: one art pixel is one pixel ({aw} × {ah} each frame). The game scales it up, which keeps the files small and the edges sharp."), w);
        return;
    }
    let scales = scale_choices(&doc);
    let mut items: Vec<(f64, String)> = Vec::new();
    if let Some(a) = art.filter(|a| !scales.contains(a)) {
        items.push((a, "Art size".into()));
    }
    for n in &scales {
        items.push((*n, format!("{}×", fl_geom::js::num_to_string(*n))));
    }
    let pill_items: Vec<Pill> = items.iter().map(|i| Pill::on(&i.1)).collect();
    let on = items.iter().position(|i| i.0 == d.st.scale);
    if let Some(i) = pills(ui, cx, "size", w, &pill_items, on) {
        d.st.scale = items[i].0;
    }
    let art_px = art.map(|a| format!("{} × {}", (f_or(&doc, "width", 0.0) * a).round(), (f_or(&doc, "height", 0.0) * a).round())).unwrap_or_default();
    let words = if Some(d.st.scale) == art { format!("Real size: one art pixel is one pixel ({art_px}).") } else if has_pixel_layers(&doc) { "Whole numbers keep every pixel sharp and square.".into() } else { "Bigger is sharper but makes a bigger file.".into() };
    note(ui, cx, &words, w);
}

pub(super) fn playback(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, plan: &Plan, w: f32, gif: bool) {
    heading(ui, cx, "Playback", w);
    if let Some(v) = check(ui, cx, "loop", plan.r#loop, "Loop forever", true, "", w) {
        d.st.r#loop = v;
        d.st.loop_touched = true;
    }
    if let Some((name, plays)) = clip_loop_words(&d.doc, &d.settings()) {
        if plan.loop_from_clip {
            note(ui, cx, &format!("Set by the clip \u{201c}{name}\u{201d}, which {plays}. Tick or untick to choose another way."), w);
        } else if note_link(ui, cx, Id::unique("export-follow"), &format!("The clip \u{201c}{name}\u{201d} {plays}."), "Follow the clip", w) {
            d.st.loop_touched = false;
        }
    }
    if gif {
        if let Some(v) = check(ui, cx, "dither", d.st.dither, "Smooth colours (dither), for gradients and soft shading", true, "", w) {
            d.st.dither = v;
        }
        if f_or(&d.doc, "fps", 12.0) > GIF_MAX_FPS {
            note(ui, cx, &format!("GIFs can't go faster than {} frames per second, so this one will play a little slower.", GIF_MAX_FPS as u32), w);
        }
        note(ui, cx, "GIFs use up to 256 colours, chosen from your whole animation.", w);
    }
}

/// One tile of the engine picker (`.ex-engine`): a small picture over the name, the chosen one in gold.
fn engine_tile(ui: &mut Ui, cx: &mut Cx, r: Rect, id: &str, title: &str, chosen: bool, enabled: bool) -> bool {
    let (pal, m) = (cx.pal, cx.look.metrics());
    let resp = ui.interact(r, Id::unique(("export-engine", id)), if enabled { Sense::click() } else { Sense::hover() });
    let hot = resp.hovered() && enabled && !chosen;
    let fade = if enabled { 1.0 } else { 0.5 };
    let rr = if hot { r.translate(vec2(0.0, -1.0)) } else { r };
    let (bg, border, ink) = if chosen { (pal.chosen_bg, Color32::TRANSPARENT, pal.chosen_fg) } else { (if hot { pal.hover_bg } else { pal.panel_2 }, pal.line, pal.text) };
    ui.painter().rect_filled(rr, cr(m.radius), with_alpha(bg, fade));
    ui.painter().rect_stroke(rr, cr(m.radius), Stroke::new(1.0, with_alpha(border, fade)), StrokeKind::Inside);
    let mut job = LayoutJob::simple_format(title.to_string(), TextFormat { font_id: font(cx.look, 700, m.fs_small), color: with_alpha(ink, fade), ..Default::default() });
    job.wrap = TextWrapping::wrap_at_width(rr.width() - 8.0);
    job.halign = egui::Align::Center;
    let g = ui.painter().layout_job(job);
    let total = 20.0 + 4.0 + g.size().y;
    let top = rr.center().y - total / 2.0;
    let icon = if id == "none" { "image".to_string() } else { format!("engine-{id}") };
    cx.icons.paint_at(ui, &icon, pos2(rr.center().x, top + 10.0), 20.0, with_alpha(ink, fade));
    ui.painter().galley(pos2(rr.center().x, top + 24.0), g, Color32::PLACEHOLDER);
    if resp.has_focus() && enabled {
        ui.painter().rect_stroke(rr.expand(2.0), cr(m.radius + 2.0), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
    }
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

/// Where it's going, as tiles in two groups (`EnginePicker.tsx`): "For a game engine" four across, "Something else" three across.
fn engine_tiles(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32, engine: &str) -> Option<&'static str> {
    let m = cx.look.metrics();
    let mut pressed = None;
    let groups: [(&str, &[&str]); 2] = [("For a game engine", &["godot", "unity", "phaser", "pixi"]), ("Something else", &["css", "json", "none"])];
    for (gi, (name, ids)) in groups.iter().enumerate() {
        if gi > 0 {
            ui::gap(ui, 6.0);
        }
        sub_heading(ui, cx, name, w);
        let gap = 6.0;
        let tw = ((w - gap * (ids.len() as f32 - 1.0)) / ids.len() as f32).floor();
        let rows: Vec<&(&str, &str, &str, bool, bool)> = ids.iter().filter_map(|id| ENGINES.iter().find(|e| e.0 == *id)).collect();
        let th = rows.iter().map(|e| ui.painter().layout(e.1.to_string(), font(cx.look, 700, m.fs_small), cx.pal.text, tw - 8.0).size().y).fold(0.0, f32::max);
        let h = (8.0 + 20.0 + 4.0 + th + 8.0).max(58.0);
        let (area, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        for (i, e) in rows.iter().enumerate() {
            let r = Rect::from_min_size(area.min + vec2(i as f32 * (tw + gap), 0.0), vec2(tw, h));
            if engine_tile(ui, cx, r, e.0, e.1, e.0 == engine, e.4) {
                pressed = Some(e.0);
            }
        }
        ui::gap(ui, 6.0);
    }
    let _ = d;
    pressed
}

/// The help topic with the steps for an engine (`EngineInfo.help`).
fn engine_help(id: &str) -> &'static str {
    match id {
        "godot" => "export-godot",
        "unity" => "export-unity",
        "phaser" => "export-phaser",
        "pixi" => "export-pixi",
        "css" => "export-css-sprites",
        _ => "export-sprite-sheets",
    }
}

fn sheet_where(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    let engine = d.st.sheet.engine_id().to_string();
    heading(ui, cx, "Where it's going", w);
    if let Some(id) = engine_tiles(ui, cx, d, w, &engine) {
        d.st.sheet.engine = Some(id.to_string());
        if id == "json" {
            d.st.sheet.json = true;
        }
        if id == "godot" {
            d.st.sheet.godot_scene = true;
        }
    }
    if let Some(e) = ENGINES.iter().find(|e| e.0 == engine) {
        let link_text = if e.3 { format!("How to use it in {}", e.1) } else { "How to use it".to_string() };
        if note_link(ui, cx, Id::unique("export-engine-help"), &format!("{}.", e.2), &link_text, w) {
            crate::app::help::ask(ui.ctx(), engine_help(&engine), None);
        }
    }
    if engine == "godot" && !layers_in_one(d) && d.st.sheet.content != Content::Separate {
        ui::gap(ui, 4.0);
        if let Some(v) = check(ui, cx, "godot-scene", d.st.sheet.godot_scene, "Also make a ready-to-play scene", true, "", w) {
            d.st.sheet.godot_scene = v;
        }
    }
    if !layers_in_one(d) {
        super::third::sheet_flow_notes(ui, cx, d, w);
    }
    // Packed artboards always list their frames by name.
    if engine == "json" && !packed_artboards(d) {
        let v = if d.st.sheet.json_style == JsonStyle::Hash { "hash" } else { "array" };
        if let Some(n) = seg(ui, cx, "json-style", w, &[("array", "Frames as a list"), ("hash", "Frames by name")], v) {
            d.st.sheet.json_style = if n == "hash" { JsonStyle::Hash } else { JsonStyle::Array };
        }
    }
}

fn pot_check(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    if let Some(v) = check(ui, cx, "pot", d.st.sheet.pot, "Make the sheet a power-of-two size (64, 128, 256...)", true, "", w) {
        d.st.sheet.pot = v;
    }
}

fn sheet_layout(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    // Layers on one sheet are always sprites of their own, so that isn't asked.
    let layers = layers_in_one(d);
    let separate = layers || d.st.sheet.content == Content::Separate;
    let boards = packed_artboards(d);
    // The JSON for packed artboards has a layout of its own, so there's only the one thing to choose.
    if boards && d.st.sheet.engine_id() == "json" {
        heading(ui, cx, "Sheet", w);
        note(ui, cx, "Empty space is trimmed and everything is packed tight, so the picture is as small as it can be.", w);
        pot_check(ui, cx, d, w);
        return;
    }
    if !layers {
        heading(ui, cx, "What's on it", w);
        if let Some(n) = seg(ui, cx, "content", w, &[("animation", "An animation"), ("separate", "Separate sprites")], if separate { "separate" } else { "animation" }) {
            d.st.sheet.content = if n == "separate" { Content::Separate } else { Content::Animation };
        }
        if boards && separate {
            note(ui, cx, "Each artboard is a sprite, named after it. One with several frames gives you a sprite for each.", w);
        } else if separate {
            if let Some(n) = seg(ui, cx, "separate-files", w, &[("one", "All on one sheet"), ("each", "One PNG each")], if d.st.sheet.separate_files { "each" } else { "one" }) {
                d.st.sheet.separate_files = n == "each";
            }
            note(ui, cx, "Each frame is one sprite. Put a marker on a frame to name it, or it is named after its clip.", w);
        }
        ui::gap(ui, 12.0);
    }
    if !layers && !boards && separate && d.st.sheet.separate_files {
        return;
    }
    heading(ui, cx, "Sheet", w);
    let packed = d.st.sheet.layout == Layout::Packed;
    if let Some(n) = seg(ui, cx, "layout", w, &[("grid", "Tidy grid"), ("packed", "Packed tight")], if packed { "packed" } else { "grid" }) {
        d.st.sheet.layout = if n == "packed" { Layout::Packed } else { Layout::Grid };
    }
    let cols = if packed { 2 } else { 3 };
    let fw = ((w - 10.0 * (cols as f32 - 1.0)) / cols as f32).floor();
    let cols_changed = ui
        .horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let mut out = (None, None, None);
            if !packed {
                let small = if d.st.sheet.columns == 0 { "Auto" } else { " " };
                out.0 = number_field(ui, cx, "columns", "Columns", small, &mut d.columns, 64, fw);
            }
            out.1 = number_field(ui, cx, "padding", "Padding", "space between", &mut d.padding, 32, fw);
            out.2 = number_field(ui, cx, "extrude", "Edge bleed", "extrude, pixels", &mut d.extrude, 8, fw);
            out
        })
        .inner;
    if let Some(v) = cols_changed.0 {
        d.st.sheet.columns = v;
    }
    if let Some(v) = cols_changed.1 {
        d.st.sheet.padding = v;
    }
    if let Some(v) = cols_changed.2 {
        d.st.sheet.extrude = v;
    }
    ui::gap(ui, 6.0);
    pot_check(ui, cx, d, w);
    if !separate {
        if let Some(v) = check(ui, cx, "dedupe", d.st.sheet.dedupe, "Store repeated frames once", true, "", w) {
            d.st.sheet.dedupe = v;
        }
    }
}

/// "Trim to what's visible": the one place the empty edges are left out, for every format that writes pictures.
fn trim_option(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    heading(ui, cx, "Empty edges", w);
    if let Some(v) = check(ui, cx, "trim", d.st.trims(), "Trim to what's visible", true, "", w) {
        d.st.set_trim(v);
    }
    let words = match d.st.format.as_str() {
        "sheet" => "Each sprite is cut down to what's drawn, and the files say where it sat, so it still lines up in your game.",
        "gif" | "apng" | "webp" | "mp4" | "webm" | "prores" => "Every frame is cut to one box that fits them all, so nothing jumps. The picture can come out smaller than the drawing.",
        _ => "Each picture is cut down to the smallest box around what's drawn. It can come out smaller than the drawing.",
    };
    note(ui, cx, words, w);
}

fn options(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    let plan = d.plan();
    let id = d.st.format.clone();
    let info = format_info(&id);
    // The order the window has: your ways out, the name, what to export, where it's going (a sprite sheet), which frames, the size, the
    // background, what carries over, then what the format itself asks (playback, or what is on the sheet and how it is laid out).
    // Every section is the same gap from the next (`.ex-options { gap: 18px }`).
    super::third::ways_block(ui, cx, d, w);
    ui::gap(ui, SECTION_GAP);
    super::items::name_row(ui, cx, d, w);
    ui::gap(ui, SECTION_GAP);
    super::items::section(ui, cx, d, w);
    ui::gap(ui, SECTION_GAP);
    if id == "sheet" {
        sheet_where(ui, cx, d, w);
        ui::gap(ui, SECTION_GAP);
    }
    if super::third::before(ui, cx, d, w) {
        ui::gap(ui, SECTION_GAP);
    }
    which_frames(ui, cx, d, w);
    ui::gap(ui, SECTION_GAP);
    if !(super::more::size_section(ui, cx, d, &plan, w) || super::third::size_section(ui, cx, d, &plan, w)) {
        size_options(ui, cx, d, w);
    }
    ui::gap(ui, SECTION_GAP);
    heading(ui, cx, "Background", w);
    let (alpha_ok, alpha_why) = super::more::alpha_support(d, info);
    if let Some(v) = check(ui, cx, "transparent", d.st.transparent, "Transparent background", alpha_ok, alpha_why, w) {
        d.st.transparent = v;
    }
    ui::gap(ui, SECTION_GAP);
    if fl_export::settings::can_trim(&id) {
        trim_option(ui, cx, d, w);
        ui::gap(ui, SECTION_GAP);
    }
    // A PDF or Illustrator file says what it keeps in a box of its own, so what carries over is then only the warnings.
    let own = super::third::layered_note(ui, cx, d, w);
    let warnings = if own { fl_export::carries::carry_lines(&d.doc, d.features(), &id) } else { Vec::new() };
    if !own || !warnings.is_empty() {
        heading(ui, cx, "What carries over", w);
    }
    if own {
        super::third::warn_lines(ui, cx, &warnings, w);
    }
    let summary = match id.as_str() {
        "gif" => "Everything looks exactly as it does on the canvas: each frame is a finished picture. GIF has only 256 colours and hard see-through edges.",
        "jpeg" => "Everything looks exactly as it does on the canvas: each frame is a finished picture. JPEG has no see-through, and it changes colours very slightly to keep the file small.",
        "webp" => "Everything looks exactly as it does on the canvas: each frame is a finished picture. Frames that repeat are stored once.",
        "icons" | "favicon" => "The frame you are looking at, drawn fresh at each size so small icons stay sharp.",
        "contact" => "Every frame as a small picture on one page, numbered, with the name of the drawing on top.",
        "svg" => "This frame as vector shapes, with blend modes, masks and clipping kept, inside symbols too. Text stays as text you can edit. Some effects and a few other things are left out of the new Frameling's SVG for now, and it says so after.",
        _ => "Everything looks exactly as it does on the canvas: each frame is a finished picture.",
    };
    if own {
        // Said above.
    } else if super::third::carries_from_table(&id) {
        super::third::carry_block(ui, cx, d, w);
    } else {
        note(ui, cx, summary, w);
        if id != "sheet" {
            super::third::warn_lines(ui, cx, &fl_export::carries::carry_lines(&d.doc, d.features(), &id), w);
        }
    }
    match id.as_str() {
        "gif" | "apng" => {
            ui::gap(ui, SECTION_GAP);
            playback(ui, cx, d, &plan, w, id == "gif");
        }
        "sheet" => {
            ui::gap(ui, SECTION_GAP);
            sheet_layout(ui, cx, d, w);
        }
        _ => {
            super::more::after(ui, cx, d, &plan, w);
            super::third::after(ui, cx, d, &plan, w);
        }
    }
}

// ---------------------------------------------------------------- the window

/// `themed_scroll` that is only as tall as what is in it (up to the room it has), so a short list of options doesn't leave a hollow window.
fn shrinking_scroll<R>(ui: &mut Ui, pal: &crate::app::shell::theme::Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        let s = ui.style_mut();
        s.spacing.scroll = egui::style::ScrollStyle { bar_width: 8.0, bar_inner_margin: 2.0, bar_outer_margin: 0.0, handle_min_length: 28.0, ..egui::style::ScrollStyle::solid() };
        s.visuals.extreme_bg_color = Color32::TRANSPARENT;
        s.visuals.widgets.inactive.bg_fill = pal.line;
        s.visuals.widgets.hovered.bg_fill = pal.faint;
        s.visuals.widgets.active.bg_fill = pal.faint;
        for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active] {
            w.corner_radius = egui::CornerRadius::same(4);
        }
        egui::ScrollArea::vertical().id_salt("export-body").auto_shrink([false, true]).show(ui, add).inner
    })
    .inner
}

/// Draws the Export window and says what the person did.
pub fn show(ctx: &Context, cx: &mut Cx, d: &mut Dialog, can_export: bool) -> Out {
    let mut out = Out::Open;
    ui::raise(ctx, "export");
    if backdrop(ctx, cx) || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out = Out::Close;
    }
    let width = (ctx.content_rect().width() - 48.0).clamp(420.0, W);
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let plan = d.plan();
    let summary = if let Some(p) = &plan.problem { p.clone() } else if let Some(t) = super::more::summary(d, &plan) { t } else { format!("{} frame{}, {} × {} px", plan.count, if plan.count == 1 { "" } else { "s" }, plan.width, plan.height) };
    let problem = plan.problem.is_some();
    ui::window(ctx, cx, "export", width, false, |ui, cx| {
        let inner = width - 2.0 * PAD;
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 16, bottom: 4 }).show(ui, |ui| {
            ui.set_width(inner);
            ui.horizontal(|ui| {
                let r = ui::words(ui, "Export", 800, 18.0, pal.text, look, inner - 34.0);
                // The dialog's help icon, beside its title like every panel's.
                let rect = Rect::from_center_size(pos2(r.right() + 8.0 + 13.0, r.center().y), vec2(26.0, 26.0));
                let resp = ui.interact(rect, Id::unique("export-help"), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, cr(m.radius_small), pal.hover_bg);
                }
                cx.icons.paint_at(ui, "help", rect.center(), 14.0, if resp.hovered() { pal.text } else { pal.muted });
                if resp.on_hover_text("About these options").clicked() {
                    out = Out::Help;
                }
            });
        });
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 8, bottom: 16 }).show(ui, |ui| {
            ui.set_width(inner);
            // Tall enough for what is in it, never so tall that the foot is off the screen: the body scrolls.
            ui.set_max_height((ctx.content_rect().height() - 230.0).clamp(160.0, 900.0));
            shrinking_scroll(ui, &pal, |ui| {
                ui.set_width(inner);
                let two = width >= 760.0;
                let (lw, rw) = if two { let l = ((inner - 24.0) * 1.15 / 2.15).floor(); (l, inner - 24.0 - l) } else { (inner, inner) };
                let mut pick: Option<&'static str> = None;
                let left = |ui: &mut Ui, cx: &mut Cx, d: &Dialog, pick: &mut Option<&'static str>| {
                    heading(ui, cx, "Format", lw);
                    let (popular, more) = split_formats();
                    let more_chosen = more.iter().any(|f| f.id == d.st.format);
                    let mut list_of: Vec<&'static FormatInfo> = popular;
                    if d.more || more_chosen {
                        list_of.extend(more);
                    }
                    if let Some(id) = cards(ui, cx, d, &list_of, lw) {
                        *pick = Some(id);
                    }
                };
                if two {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.allocate_ui_with_layout(vec2(lw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(lw);
                            left(ui, cx, d, &mut pick);
                        });
                        ui.add_space(24.0);
                        ui.allocate_ui_with_layout(vec2(rw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(rw);
                            options(ui, cx, d, rw);
                        });
                    });
                } else {
                    left(ui, cx, d, &mut pick);
                    ui::gap(ui, 12.0);
                    options(ui, cx, d, rw);
                }
                if let Some(id) = pick {
                    let was = d.st.format.clone();
                    d.st.format = id.to_string();
                    // A sprite sheet starts see-through, as today's does.
                    if id == "sheet" && was != "sheet" {
                        d.st.transparent = true;
                    }
                    super::more::picked(d, id);
                    d.error = None;
                }
            });
        });
        if let Some(e) = d.error.clone() {
            egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 0, bottom: 8 }).show(ui, |ui| {
                ui.set_width(inner);
                let r = ui::words(ui, &format!("   {e}"), 400, m.fs, pal.danger, look, inner - 8.0);
                cx.icons.paint_at(ui, "warning", pos2(r.left() + 8.0, r.top() + 9.0), 16.0, pal.danger);
            });
        }
        ui::line(ui, &pal, width);
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.set_width(inner);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (_, more) = split_formats();
                let more_chosen = more.iter().any(|f| f.id == d.st.format);
                if !more_chosen {
                    let label = if d.more { "Fewer formats".to_string() } else { format!("More formats ({})", more.len()) };
                    let mut b = crate::app::prefs::widgets::Btn::new(&label).quiet();
                    b.icon = Some(if d.more { "chevron-up" } else { "chevron-down" });
                    let size = crate::app::prefs::widgets::btn_size(ui, cx, &b);
                    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                    if crate::app::prefs::widgets::button(ui, cx, Id::unique("export-more"), r, &b, true) {
                        d.more = !d.more;
                    }
                }
                let buttons_w = 280.0;
                let room = (inner - buttons_w - ui.min_rect().width().min(200.0)).max(120.0);
                let color = if problem { pal.danger } else { pal.muted };
                let g = ui.painter().layout(summary.clone(), font(look, 400, m.fs), color, room);
                let (r, _) = ui.allocate_exact_size(vec2(room, g.size().y.max(m.control_h)), Sense::hover());
                ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                ui::right_aligned(ui, ui.available_width(), m.control_h, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    // Right to left: Export first.
                    let mut b = crate::app::prefs::widgets::Btn::new("Export");
                    b.primary = true;
                    b.icon = Some("export");
                    let size = crate::app::prefs::widgets::btn_size(ui, cx, &b);
                    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                    if crate::app::prefs::widgets::button(ui, cx, Id::unique("export-go"), r, &b, !problem && can_export) {
                        out = Out::Export;
                    }
                    if ui::btn(ui, cx, Id::unique("export-cancel"), "Cancel", Kind::Plain, true) {
                        out = Out::Close;
                    }
                });
            });
        });
    });
    out
}

fn backdrop(ctx: &Context, cx: &Cx) -> bool {
    ui::backdrop_with(ctx, ui::dim(cx.pal.bg, 0.7), "export")
}

// ---------------------------------------------------------------- while it runs

/// The window that shows how far an export has got, with Cancel.
pub fn progress(ctx: &Context, cx: &mut Cx, title: &str, done: usize, total: usize, label: &str, summary: &str, quill: Option<&crate::app::files::quill::Quill>) -> bool {
    let mut cancel = false;
    ui::raise(ctx, "export-run");
    let _ = ui::backdrop_press(ctx, cx.pal, "export-run");
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        cancel = true;
    }
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    ui::window(ctx, cx, "export-run", 460.0, false, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 16, bottom: 4 }).show(ui, |ui| {
            ui.set_width(420.0);
            ui::words(ui, title, 800, 18.0, pal.text, look, 420.0);
        });
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 16, bottom: 8 }).show(ui, |ui| {
            ui.set_width(420.0);
            if let Some(q) = quill {
                // Quill thinking, in the middle above the bar.
                let side = q.drawn(96.0);
                let (r, _) = ui.allocate_exact_size(vec2(420.0, side), Sense::hover());
                q.paint(ui.painter(), egui::pos2(r.center().x - side / 2.0, r.top()), &crate::app::mascot::scripts::one("think"), 96.0);
                ui::gap(ui, 10.0);
            }
            let pct = if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
            let (bar, _) = ui.allocate_exact_size(vec2(420.0, 12.0), Sense::hover());
            ui.painter().rect_filled(bar, cr(6.0), pal.panel_2);
            let mut fill = bar;
            fill.set_width((bar.width() * pct).max(if pct > 0.0 { 12.0 } else { 0.0 }));
            ui.painter().rect_filled(fill, cr(6.0), pal.chosen_bg);
            ui.painter().rect_stroke(bar, cr(6.0), Stroke::new(1.0, pal.line), StrokeKind::Inside);
            ui::gap(ui, 10.0);
            ui::words(ui, label, 400, m.fs, pal.text, look, 420.0);
            ui::gap(ui, 4.0);
            ui::words(ui, summary, 400, m.fs, pal.muted, look, 420.0);
        });
        ui::line(ui, &pal, 460.0);
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.set_width(420.0);
            ui::right_aligned(ui, 420.0, m.control_h, |ui| {
                if ui::io_btn(ui, cx, Id::unique("export-run-cancel"), "Cancel", false, true) {
                    cancel = true;
                }
            });
        });
    });
    cancel
}

#[cfg(test)]
mod engine_tests {
    use super::*;

    #[test]
    fn every_place_a_sheet_can_go_has_a_help_topic_and_a_picture() {
        for e in ENGINES {
            assert!(!engine_help(e.0).is_empty());
        }
        assert_eq!(engine_help("godot"), "export-godot");
        assert_eq!(engine_help("css"), "export-css-sprites");
        assert_eq!(engine_help("json"), "export-sprite-sheets");
    }

    #[test]
    fn the_tiles_come_in_two_groups_that_cover_every_engine() {
        let groups: [&[&str]; 2] = [&["godot", "unity", "phaser", "pixi"], &["css", "json", "none"]];
        for e in ENGINES {
            assert!(groups.iter().any(|g| g.contains(&e.0)), "{} has no tile", e.0);
        }
    }
}

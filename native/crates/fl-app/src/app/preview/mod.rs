//! The Preview panel (`src/pixel/PreviewPanel.tsx`, `preview.ts`): the animation playing at the real size of its pixels while you draw. One art
//! pixel is one screen pixel at 1x; 2x and 3x are exact; Fit is the biggest whole number that fits the box. It plays at the document's speed over
//! every frame or just the clip the playhead is in, in the clip's own direction, and a click on the picture plays or pauses it.
//!
//! Sprites built from several boards play too (`fl-doc/src/boards/preview.rs`): frames on boards play in order as one animation with a strip of
//! numbered buttons under it, and sprites on a sheet play one at a time, picked from the strip. Quill can stand beside the sprite at the same
//! scale, so you feel how big it is.
//!
//! Left for later: following the timeline while that plays.

use crate::app::canvas::playback::{clip_direction, clip_plays, directed_position, index_of_position, Direction};
use crate::app::controls::{self, Skin};
use crate::app::files::quill::Quill;
use crate::app::mascot::{stage, timing::Beat};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::prefs::{config_dir, write_atomic};
use egui::{pos2, vec2, Color32, CursorIcon, Rect, Sense, TextureHandle, TextureOptions, Ui};
use fl_doc::boards::preview::{board_slots, boards_box, pick_sprite, pinned_board, preview_kind, quill_fits, slot_at, slots_length, strip_label, PreviewKind, PreviewPin, QUILL_ART_HEIGHT};
use fl_doc::boards::{active_id, artboard_doc};
use fl_doc::jv::{f, f_or, list};
use fl_doc::store::Store;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zoom {
    One,
    Two,
    Three,
    Fit,
}

impl Zoom {
    pub const ALL: [Zoom; 4] = [Zoom::One, Zoom::Two, Zoom::Three, Zoom::Fit];
    pub fn word(self) -> &'static str {
        match self {
            Zoom::One => "1x",
            Zoom::Two => "2x",
            Zoom::Three => "3x",
            Zoom::Fit => "fit",
        }
    }
    fn of(v: &Value) -> Zoom {
        Zoom::ALL.into_iter().find(|z| v.as_str() == Some(z.word()) || v.as_f64().is_some_and(|n| (n == 1.0 && *z == Zoom::One) || (n == 2.0 && *z == Zoom::Two) || (n == 3.0 && *z == Zoom::Three))).unwrap_or(Zoom::Fit)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    All,
    Clip,
}

/// What the panel remembers (`frameling.preview`): playing, how big, which frames, looping. Fit by default: big enough to judge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewSettings {
    pub playing: bool,
    pub zoom: Zoom,
    pub range: Range,
    pub looping: bool,
    /// A tiny Quill stands next to the sprite at the same scale, to feel the size (only while Quill is on).
    pub quill_for_scale: bool,
}

impl Default for PreviewSettings {
    fn default() -> Self {
        PreviewSettings { playing: true, zoom: Zoom::Fit, range: Range::All, looping: true, quill_for_scale: true }
    }
}

impl PreviewSettings {
    pub fn clean(v: &Value) -> PreviewSettings {
        let d = PreviewSettings::default();
        PreviewSettings {
            playing: v.get("playing").and_then(Value::as_bool).unwrap_or(d.playing),
            zoom: v.get("zoom").map_or(d.zoom, Zoom::of),
            range: if v.get("range").and_then(Value::as_str) == Some("clip") { Range::Clip } else { Range::All },
            looping: v.get("loop").and_then(Value::as_bool).unwrap_or(d.looping),
            quill_for_scale: v.get("quillForScale").and_then(Value::as_bool).unwrap_or(d.quill_for_scale),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"playing": self.playing, "zoom": self.zoom.word(), "range": if self.range == Range::Clip { "clip" } else { "all" }, "loop": self.looping, "quillForScale": self.quill_for_scale})
    }

    /// The next size round the four (1x, 2x, 3x, fit).
    pub fn next_zoom(&self) -> Zoom {
        let at = Zoom::ALL.iter().position(|z| *z == self.zoom).unwrap_or(0);
        Zoom::ALL[(at + 1) % Zoom::ALL.len()]
    }
}

/// The settings, kept between launches.
pub struct Shared {
    settings: PreviewSettings,
    file: Option<PathBuf>,
    /// Frames the panel has played (for the quest step that asks you to watch it).
    pub played: u64,
}

impl Shared {
    pub fn load() -> Rc<RefCell<Shared>> {
        let file = config_dir().map(|d| d.join("preview.json"));
        let raw = file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
        Rc::new(RefCell::new(Shared { settings: PreviewSettings::clean(&raw), file, played: 0 }))
    }

    pub fn get(&self) -> PreviewSettings {
        self.settings
    }

    pub fn set(&mut self, f: impl FnOnce(&mut PreviewSettings)) {
        let was = self.settings;
        f(&mut self.settings);
        if self.settings != was {
            if let Some(p) = &self.file {
                write_atomic(p, self.settings.to_json().to_string().as_bytes());
            }
        }
    }
}

/// The frames the preview loops over, first and last inclusive, and the clip it is playing, if it is one.
#[derive(Clone, Debug, PartialEq)]
pub struct Frames {
    pub start: f64,
    pub end: f64,
    pub clip: Option<String>,
    pub direction: Direction,
    pub plays: f64,
}

pub fn preview_frames(doc: &Value, range: Range, frame: f64) -> Frames {
    let last = (f(doc, "length") - 1.0).max(0.0);
    if range == Range::Clip {
        if let Some(c) = list(doc, "clips").iter().find(|c| frame >= f(c, "start") && frame <= f(c, "end")) {
            return Frames { start: f(c, "start").clamp(0.0, last), end: f(c, "end").clamp(0.0, last), clip: Some(fl_doc::jv::s_or_empty(c, "name").to_string()), direction: clip_direction(c), plays: clip_plays(c) };
        }
    }
    Frames { start: 0.0, end: last, clip: None, direction: Direction::Forward, plays: f64::INFINITY }
}

/// Where the preview is after `idx` steps through the range: the frame, and whether the last pass is done. A clip's own direction and repeat
/// count win; the Loop switch decides for the rest.
pub fn preview_position(idx: f64, r: &Frames, looping: bool) -> (f64, bool) {
    let len = r.end - r.start + 1.0;
    let plays = if r.clip.is_some() { r.plays } else if looping { f64::INFINITY } else { 1.0 };
    let (pos, done) = directed_position(idx, len, r.direction, plays);
    (r.start + pos, done)
}

/// How many frames to move on after `elapsed` ms at `fps`, and the time left over (so playback keeps its speed).
pub fn frames_due(elapsed: f64, fps: f64) -> (u32, f64) {
    let per = 1000.0 / fps.max(1.0);
    let due = (elapsed / per).floor();
    let cap = fps.round().max(1.0);
    if due > cap { (cap as u32, 0.0) } else { (due as u32, elapsed - due * per) }
}

/// Screen pixels per art pixel: 1x, 2x and 3x are exact; Fit is the biggest whole number that fits (never below 1 for pixel art), or a fraction
/// for a drawing too big for the box even at 1x.
pub fn preview_scale(zoom: Zoom, w: f64, h: f64, box_w: f64, box_h: f64) -> f64 {
    match zoom {
        Zoom::One => 1.0,
        Zoom::Two => 2.0,
        Zoom::Three => 3.0,
        Zoom::Fit => {
            if w <= 0.0 || h <= 0.0 || box_w <= 0.0 || box_h <= 0.0 {
                return 1.0;
            }
            let fit = (box_w / w).min(box_h / h);
            if fit >= 1.0 { fit.floor().max(1.0) } else { fit }
        }
    }
}

pub struct PreviewPanel {
    store: Rc<RefCell<Store>>,
    shared: Rc<RefCell<Shared>>,
    boards: Rc<crate::app::boards::Boards>,
    /// Steps taken through the range, and the time since the last one.
    idx: f64,
    carry: f64,
    last_time: Option<f64>,
    /// Each picture, by the board it is of and the frame on that board, kept until the document or the size changes.
    frames: HashMap<(String, u64), TextureHandle>,
    version: (u64, u64),
    /// Each board as a document of its own, for the boards that are played or picked.
    board_docs: HashMap<String, Rc<Value>>,
    board_docs_for: u64,
    /// The sprite picked on a sheet.
    pin: PreviewPin,
    quill: Quill,
}

impl PreviewPanel {
    pub fn new(store: Rc<RefCell<Store>>, shared: Rc<RefCell<Shared>>, boards: Rc<crate::app::boards::Boards>) -> PreviewPanel {
        PreviewPanel { store, shared, boards, idx: 0.0, carry: 0.0, last_time: None, frames: HashMap::new(), version: (u64::MAX, 0), board_docs: HashMap::new(), board_docs_for: u64::MAX, pin: PreviewPin::default(), quill: Quill::new() }
    }

    /// One board as a document of its own, made once for each change of the document.
    fn board_doc(&mut self, id: &str) -> Rc<Value> {
        let ver = self.store.borrow().doc_version;
        if self.board_docs_for != ver {
            self.board_docs.clear();
            self.board_docs_for = ver;
        }
        if let Some(d) = self.board_docs.get(id) {
            return d.clone();
        }
        let d = Rc::new(artboard_doc(self.store.borrow().doc(), id));
        self.board_docs.insert(id.to_string(), d.clone());
        d
    }

    /// A frame of the document (or of one of its boards) as a picture at `k` render pixels per document pixel, kept until the document or the size
    /// changes.
    fn picture(&mut self, ctx: &egui::Context, board: Option<&str>, frame: f64, k: f64) -> Option<(TextureHandle, [usize; 2])> {
        let own = board.map(|id| self.board_doc(id));
        let st = self.store.borrow();
        let ver = (st.doc_version, (k * 1000.0) as u64);
        if self.version != ver {
            self.frames.clear();
            self.version = ver;
        }
        let key = (board.unwrap_or("").to_string(), frame as u64);
        if let Some(t) = self.frames.get(&key) {
            return Some((t.clone(), t.size()));
        }
        let doc: &Value = own.as_deref().unwrap_or_else(|| st.doc());
        let (dw, dh) = (f_or(doc, "width", 1.0), f_or(doc, "height", 1.0));
        let opts = fl_render::RenderOptions { camera: false, ..Default::default() };
        let scene = fl_render::build_scene_blobs(doc, &st.blobs, frame, &opts, &fl_render::View::export(dw, dh, k));
        let img = fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: false }).ok()?;
        let color = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
        let tex = ctx.load_texture(format!("preview-{}-{}", key.0, key.1), color, TextureOptions::NEAREST);
        let size = tex.size();
        self.frames.insert(key, tex.clone());
        Some((tex, size))
    }
}

impl Panel for PreviewPanel {
    fn id(&self) -> &str {
        "preview"
    }
    fn title(&self) -> &str {
        "Preview"
    }
    fn icon(&self) -> &str {
        "film"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let sk = Skin::new(&cx.pal, cx.look);
        let settings = self.shared.borrow().get();
        // What it plays: one drawing, the boards one after another, or one sprite of a sheet.
        let (kind, slots, open_id, play_id, frame_now) = {
            let st = self.store.borrow();
            let d = st.doc();
            let kind = preview_kind(d);
            let slots = if kind == PreviewKind::Boards { board_slots(d) } else { Vec::new() };
            let open_id = active_id(d);
            let pinned = if kind == PreviewKind::Sprites { pinned_board(d, &self.pin) } else { None };
            (kind, slots, open_id.clone(), pinned.filter(|p| *p != open_id), st.ui().frame)
        };
        let total = slots_length(&slots);
        let sdoc: Option<Rc<Value>> = play_id.as_deref().map(|id| self.board_doc(id));
        let (doc_len, fps, has_clips, art_w, art_h, unit, range, at_frame) = {
            let st = self.store.borrow();
            let d: &Value = sdoc.as_deref().unwrap_or_else(|| st.doc());
            let root = st.doc();
            let unit = fl_export::plan::art_scale(d);
            let base = unit.unwrap_or(1.0);
            let open_slot = slots.iter().find(|b| b.id == open_id);
            let at_frame = if kind == PreviewKind::Boards { open_slot.map_or(0.0, |b| b.start) + frame_now.min(open_slot.map_or(1.0, |b| b.length) - 1.0) } else if play_id.is_some() { 0.0 } else { frame_now };
            let range = if kind == PreviewKind::Boards { Frames { start: 0.0, end: (total - 1.0).max(0.0), clip: None, direction: Direction::Forward, plays: f64::INFINITY } } else { preview_frames(d, settings.range, at_frame) };
            let (bw, bh) = if kind == PreviewKind::Boards { boards_box(root) } else { (f_or(d, "width", 1.0), f_or(d, "height", 1.0)) };
            let fps = if kind == PreviewKind::Boards { f_or(root, "fps", 12.0) } else { f_or(d, "fps", 12.0) };
            let len = if kind == PreviewKind::Boards { total } else { f(d, "length").max(1.0) };
            (len, fps, !list(d, "clips").is_empty(), (bw * base).round().max(1.0), (bh * base).round().max(1.0), base, range, at_frame)
        };
        // Moves on by the frames the time since the last one is worth, at the document's speed.
        let now = ui.input(|i| i.time) * 1000.0;
        if settings.playing {
            if let Some(t) = self.last_time {
                self.carry += (now - t).max(0.0);
                let (steps, rest) = frames_due(self.carry, fps);
                self.carry = rest;
                self.idx += steps as f64;
                self.shared.borrow_mut().played += steps as u64;
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis((1000.0 / fps.max(1.0)) as u64));
        } else {
            // Paused, it shows the frame the playhead is on.
            self.idx = index_of_position(at_frame - range.start, range.end - range.start + 1.0, range.direction);
            self.carry = 0.0;
        }
        self.last_time = Some(now);
        let (shown, done) = preview_position(self.idx, &range, settings.looping);
        if done && settings.playing {
            self.shared.borrow_mut().set(|s| s.playing = false);
        }
        // Which board and which frame of it is on show.
        let (board, local, board_i) = if kind == PreviewKind::Boards {
            let (i, local) = slot_at(&slots, shown);
            (Some(slots[i].id.clone()), local, Some(i))
        } else {
            (play_id.clone(), shown.clamp(0.0, (doc_len - 1.0).max(0.0)), None)
        };
        // In a wide, short dock the picture sits at the left and its controls at the right; in a side dock they stack.
        let wide_w = ui.available_width();
        let stage_want = ((ui.max_rect().height() - 16.0).clamp(60.0, 360.0) * (art_w / art_h.max(1.0)) as f32 + 16.0).max(wide_w * 0.3);
        let mut two = crate::app::dock::flow::Two::new(ui, stage_want, 240.0, 280.0, 640.0);
        let wide = two.is_split();
        let full_h = ui.max_rect().height();
        {
            let ui = two.left(ui);
        // The stage: the picture, centred, at the size asked for. A click plays or pauses.
        let box_w = ui.available_width() as f64 - 16.0;
        let box_h = if wide { (full_h as f64 - 16.0).clamp(60.0, 360.0) } else { 200.0 };
        let scale = preview_scale(settings.zoom, art_w, art_h, box_w, box_h);
        let ppp = ui.ctx().pixels_per_point();
        let stage_h = (art_h * scale / ppp as f64).max(box_h.min(art_h * scale)).max(60.0) as f32 + 16.0;
        let (stage_rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), stage_h), Sense::click());
        // Quill stands beside the sprite when he is on, holds this spot, and fits.
        let quill_on = cx.shell.prefs.show_quill && settings.quill_for_scale;
        let show_quill = quill_on && {
            stage::want(ui.ctx(), "ambient", "preview");
            stage::holds(ui.ctx(), "ambient", "preview") && quill_fits(scale, art_w, art_h, stage_rect.width() as f64, stage_rect.height() as f64)
        };
        let p = ui.painter().clone();
        p.rect_filled(stage_rect, egui::CornerRadius::same(sk.look.metrics().radius_small.round() as u8), cx.pal.panel_2);
        if let Some((tex, size)) = self.picture(ui.ctx(), board.as_deref(), local, unit * scale) {
            let (w, h) = (size[0] as f32 / ppp, size[1] as f32 / ppp);
            let quill_w = if show_quill { (QUILL_ART_HEIGHT * scale) as f32 / ppp + 12.0 } else { 0.0 };
            let at = Rect::from_center_size(stage_rect.center() - vec2(quill_w / 2.0, 0.0), vec2(w, h));
            p.rect_filled(at.expand(1.0), 0.0, Color32::from_black_alpha(40));
            p.image(tex.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            if show_quill {
                self.quill.ensure(ui.ctx());
                let side = (QUILL_ART_HEIGHT * scale) as f32 / ppp;
                let spot = pos2(at.right() + 12.0, at.bottom() - side);
                let r = self.quill.paint(&p, spot, &[Beat::new("idle")], (QUILL_ART_HEIGHT * scale) as f32 / ppp);
                let words = self.quill.line("pixel.scale.hover", &[]);
                ui.interact(r, egui::Id::unique("preview-quill-hover"), Sense::hover()).on_hover_text(words);
            }
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            self.shared.borrow_mut().set(|s| s.playing = !s.playing);
        }
        ui.add_space(6.0);
        // Which board is playing: frames on boards jump there (or open it, when paused); sprites on a sheet pick the one to play.
        if kind != PreviewKind::Plain {
            let strip: Vec<(String, String, String)> = {
                let st = self.store.borrow();
                fl_doc::boards::artboards_of(st.doc()).iter().enumerate().map(|(i, a)| (fl_doc::jv::s_or_empty(a, "id").to_string(), fl_doc::jv::s_or_empty(a, "name").to_string(), strip_label(kind, fl_doc::jv::s_or_empty(a, "name"), i))).collect()
            };
            if strip.len() > 1 {
                let on = if kind == PreviewKind::Boards { board_i.unwrap_or(0) } else { strip.iter().position(|b| Some(b.0.as_str()) == play_id.as_deref().or(Some(open_id.as_str()))).unwrap_or(0) };
                let labels: Vec<&str> = strip.iter().map(|b| b.2.as_str()).collect();
                let title = if kind == PreviewKind::Boards { "Boards" } else { "Sprite" };
                if let Some(i) = controls::choice_rows(ui, sk, "preview-boards", title, &labels, on, true, 6) {
                    let id = strip[i].0.clone();
                    if kind == PreviewKind::Sprites {
                        self.idx = 0.0;
                        let pin = pick_sprite(self.store.borrow().doc(), &self.pin, &open_id, &id);
                        self.pin = pin;
                    } else if settings.playing {
                        self.idx = slots.iter().find(|b| b.id == id).map_or(0.0, |b| b.start);
                        self.carry = 0.0;
                    } else {
                        self.boards.go(&id);
                    }
                }
                ui.add_space(6.0);
            }
        }
        }
        {
            let ui = two.right(ui);
        // A wide room puts play and size in one column and the rest in the next, so a short dock shows all of it.
        let mut inner = crate::app::dock::flow::Two::new(ui, 300.0, 240.0, 240.0, 340.0);
        {
            let ui = inner.left(ui);
        // The bar: play, how big, loop.
        ui.horizontal_wrapped(|ui| {
            if controls::button(ui, sk, "preview-play", if settings.playing { "Pause" } else { "Play" }, false, true).clicked() {
                self.shared.borrow_mut().set(|s| s.playing = !s.playing);
            }
            let l = if settings.looping { "Looping" } else { "Play once" };
            if controls::button(ui, sk, "preview-loop", l, false, true).clicked() {
                self.shared.borrow_mut().set(|s| s.looping = !s.looping);
            }
            if cx.shell.prefs.show_quill && controls::button(ui, sk, "preview-quill", if settings.quill_for_scale { "Quill for scale: on" } else { "Quill for scale: off" }, false, true).on_hover_text("A tiny Quill stands next to your sprite at the same scale, so you can feel how big it is").clicked() {
                self.shared.borrow_mut().set(|s| s.quill_for_scale = !s.quill_for_scale);
            }
        });
        ui.add_space(6.0);
        let labels: Vec<&str> = Zoom::ALL.iter().map(|z| z.word()).collect();
        if let Some(i) = controls::choice(ui, sk, "preview-zoom", "Size", &labels, Zoom::ALL.iter().position(|z| *z == settings.zoom).unwrap_or(3), true) {
            self.shared.borrow_mut().set(|s| s.zoom = Zoom::ALL[i]);
        }
        ui.add_space(6.0);
        }
        {
            let ui = inner.right(ui);
        if kind != PreviewKind::Boards {
            if let Some(i) = controls::choice(ui, sk, "preview-range", "What it plays", &["All frames", "This clip"], usize::from(settings.range == Range::Clip), true) {
                if i == 1 && !has_clips {
                    cx.shell.say("This drawing has no clips yet. Add one on the timeline to play just that part.".to_string());
                } else {
                    self.shared.borrow_mut().set(|s| s.range = if i == 1 { Range::Clip } else { Range::All });
                }
            }
            ui.add_space(6.0);
        }
        let name = range.clip.as_deref().map(|n| format!("{n}, ")).unwrap_or_default();
        let board_name = match (kind, board_i) {
            (PreviewKind::Boards, Some(i)) if slots.iter().any(|b| b.length != 1.0) => format!("{}, ", slots[i].name),
            (PreviewKind::Sprites, _) => {
                let st = self.store.borrow();
                let id = play_id.as_deref().unwrap_or(&open_id);
                fl_doc::boards::artboards_of(st.doc()).iter().find(|a| fl_doc::jv::s_or_empty(a, "id") == id).map(|a| format!("{}, ", fl_doc::jv::s_or_empty(a, "name"))).unwrap_or_default()
            }
            _ => String::new(),
        };
        let unit_word = if unit != 1.0 { "art pixels" } else { "pixels" };
        controls::tip(ui, sk, &format!("{board_name}{name}frame {} of {}, {} fps, {} x {} {unit_word}", shown as i64 + 1, doc_len as i64, fps, art_w.round() as i64, art_h.round() as i64));
        }
        inner.finish(ui);
        }
        two.finish(ui);
    }
}

/// `pixel.previewPlay` and `pixel.previewSize`: each brings the panel up so you see what it did.
pub fn register(table: &mut CommandTable, shared: &Rc<RefCell<Shared>>, show: Rc<dyn Fn(&str)>) {
    let (s, s2, sh) = (shared.clone(), shared.clone(), show.clone());
    table.register(
        "pixel.previewPlay",
        Handler::new(move || {
            sh("preview");
            s.borrow_mut().set(|p| p.playing = !p.playing);
        })
        .checked(move || s2.borrow().get().playing),
    );
    let (s, sh) = (shared.clone(), show);
    table.register(
        "pixel.previewSize",
        Handler::new(move || {
            sh("preview");
            let next = s.borrow().get().next_zoom();
            s.borrow_mut().set(|p| p.zoom = next);
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sizes_go_round_and_fit_is_a_whole_number_that_fits() {
        let mut s = PreviewSettings { zoom: Zoom::One, ..Default::default() };
        let mut seen = vec![];
        for _ in 0..4 {
            s.zoom = s.next_zoom();
            seen.push(s.zoom);
        }
        assert_eq!(seen, [Zoom::Two, Zoom::Three, Zoom::Fit, Zoom::One]);
        assert_eq!(preview_scale(Zoom::Two, 32.0, 32.0, 10.0, 10.0), 2.0);
        assert_eq!(preview_scale(Zoom::Fit, 32.0, 32.0, 200.0, 180.0), 5.0);
        assert_eq!(preview_scale(Zoom::Fit, 600.0, 300.0, 300.0, 200.0), 0.5);
        assert_eq!(preview_scale(Zoom::Fit, 0.0, 300.0, 300.0, 200.0), 1.0);
    }

    #[test]
    fn playback_keeps_the_documents_speed_and_never_races_to_catch_up() {
        assert_eq!(frames_due(250.0, 12.0), (3, 250.0 - 3.0 * 1000.0 / 12.0));
        assert_eq!(frames_due(40.0, 12.0).0, 0);
        assert_eq!(frames_due(60_000.0, 12.0), (12, 0.0));
    }

    #[test]
    fn it_loops_over_all_frames_or_stops_after_one_pass() {
        let doc = json!({"length": 4, "clips": []});
        let r = preview_frames(&doc, Range::All, 2.0);
        assert_eq!((r.start, r.end), (0.0, 3.0));
        assert_eq!(preview_position(5.0, &r, true), (1.0, false));
        assert_eq!(preview_position(5.0, &r, false), (3.0, true));
    }

    #[test]
    fn a_clip_plays_in_its_own_place_and_a_frame_outside_every_clip_plays_everything() {
        let doc = json!({"length": 10, "clips": [{"id": "c", "name": "run", "start": 4, "end": 6}]});
        let r = preview_frames(&doc, Range::Clip, 5.0);
        assert_eq!((r.start, r.end, r.clip.as_deref()), (4.0, 6.0, Some("run")));
        assert_eq!(preview_position(0.0, &r, true), (4.0, false));
        assert_eq!(preview_frames(&doc, Range::Clip, 8.0).clip, None);
    }

    #[test]
    fn settings_come_back_as_they_were_saved() {
        let s = PreviewSettings { playing: false, zoom: Zoom::Three, range: Range::Clip, looping: false, quill_for_scale: false };
        assert_eq!(PreviewSettings::clean(&s.to_json()), s);
        assert_eq!(PreviewSettings::clean(&json!({"zoom": 2})).zoom, Zoom::Two);
        assert_eq!(PreviewSettings::clean(&Value::Null), PreviewSettings::default());
    }
}

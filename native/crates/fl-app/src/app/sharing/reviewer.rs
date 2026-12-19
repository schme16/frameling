//! The reviewer's own window (`src/main/reviewGuest.ts`, the review window of `src/popout/`): the sharer's drawing as they send it, the
//! sharer's pointer, a pointer of your own that they see, and notes. You cannot change their drawing, and nothing you do here can: the
//! only things this window sends are the closed list in `fl_share::review::wire`.

use super::ink_view::InkView;
use super::marks::{self, Kind as MarkKind};
use super::Sharing;
use crate::app::ask::Kind as AskKind;
use crate::app::files::ui as fui;
use crate::app::prefs::widgets::{Cx, cr};
use crate::app::shell::Shell;
use egui::{Color32, Context, Id, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};
use fl_format::blobs::Blobs;
use fl_share::live::{GuestEvent, GuestHandle};
use fl_share::review::drift::structure_sig;
use fl_share::review::for_reviewer::patches_from_value;
use fl_share::review::wire::{ByeWhy, FromReviewer, ReviewItem, read_from_reviewer};
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
enum Stage {
    Looking,
    Checking,
    Knocking,
    In,
    Trying,
    Ended(ByeWhy),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Look,
    Note,
    Mark(MarkKind),
}

pub struct Reviewer {
    pub serial: u64,
    guest: GuestHandle,
    name: String,
    stage: Stage,
    failure: Option<String>,
    seat: usize,
    doc: Option<(Value, Blobs)>,
    seq: u32,
    version: u64,
    frame: f64,
    follow: bool,
    host_pointer: Option<(f64, f64)>,
    /// What this reviewer has written, for the pins and for Save my comments.
    items: Vec<ReviewItem>,
    tool: Tool,
    draft: Option<(f64, f64, String)>,
    tex: Option<(TextureHandle, (u64, i64, u32, u32))>,
    pointer_n: u64,
    pointer_sent: Option<(std::time::Instant, bool)>,
    shown_in: bool,
    last_image: Option<(usize, usize, Vec<u8>)>,
    /// The sharer's stroke in progress, and its picture over the page.
    ink: InkView,
    ink_tex: Option<(TextureHandle, u64, u32, u32)>,
    /// The pen for marks, and the drag that is making one (page points).
    pen: usize,
    drag: Option<Vec<(f64, f64)>>,
}

impl Reviewer {
    pub fn new(serial: u64, guest: GuestHandle, name: &str) -> Reviewer {
        Reviewer {
            serial,
            guest,
            name: name.to_string(),
            stage: Stage::Looking,
            failure: None,
            seat: 0,
            doc: None,
            seq: 0,
            version: 0,
            frame: 0.0,
            follow: true,
            host_pointer: None,
            items: Vec::new(),
            tool: Tool::Look,
            draft: None,
            tex: None,
            pointer_n: 0,
            pointer_sent: None,
            shown_in: false,
            last_image: None,
            ink: InkView::default(),
            ink_tex: None,
            pen: 0,
            drag: None,
        }
    }

    pub fn is_in(&self) -> bool {
        matches!(self.stage, Stage::In | Stage::Trying | Stage::Ended(_)) && self.shown_in
    }

    pub fn has_picture(&self) -> bool {
        self.doc.is_some()
    }

    pub fn leave(&self) {
        self.guest.stop();
    }

    /// What the Join window says while it waits: plain words, or `!` and the problem.
    pub fn status_words(&self) -> Option<String> {
        if let Some(f) = &self.failure {
            return Some(format!("!{f}"));
        }
        match self.stage {
            Stage::Looking => Some("Looking for them...".into()),
            Stage::Checking => Some("Found them. Checking the code...".into()),
            Stage::Knocking => Some("The code is right. Waiting for them to let you in...".into()),
            _ => None,
        }
    }

    pub fn on_event(&mut self, e: GuestEvent, toasts: &mut Vec<(String, AskKind)>) {
        match e {
            GuestEvent::Starting | GuestEvent::Looking => {}
            GuestEvent::Checking => self.stage = Stage::Checking,
            GuestEvent::Wrong { left, .. } => {
                self.stage = Stage::Looking;
                self.failure = None;
                toasts.push((format!("That code did not match. Trying again ({left} left)."), AskKind::Warn));
            }
            GuestEvent::Refused => self.failure = Some("That code did not work. Check the words with them, or ask for a new one.".into()),
            GuestEvent::NoOne => self.failure = Some("Nobody answered. Check they have started the review, and that you typed the code right.".into()),
            GuestEvent::Offline => self.failure = Some("Could not reach the network. Check your connection and try again.".into()),
            GuestEvent::Knocking => self.stage = Stage::Knocking,
            GuestEvent::Admitted { seat, .. } => {
                self.seat = seat;
                self.stage = Stage::In;
            }
            GuestEvent::Doc { bytes, seq } => match fl_format::load::load_file(&bytes) {
                Ok(l) => {
                    // A whole drawing is what the stroke in progress lands in: nothing is left to put back.
                    self.ink = InkView::default();
                    self.doc = Some((l.doc, l.blobs));
                    self.seq = seq;
                    self.version += 1;
                }
                Err(_) => self.guest.hello(),
            },
            GuestEvent::Patch { seq, patches } => {
                let Some((doc, _)) = &mut self.doc else { return };
                // The patch lands what was being drawn: the drawing is put back as it was first, and the patch is made on that.
                self.ink.clear(doc);
                let ok = seq == self.seq.wrapping_add(1) && patches_from_value(&patches).is_some_and(|p| fl_format::patch::apply_patches(doc, &p).is_ok());
                if ok {
                    self.seq = seq;
                    self.version += 1;
                } else {
                    // Out of step: the whole drawing again.
                    self.guest.hello();
                }
            }
            GuestEvent::Ink(m) => {
                if let Some((doc, _)) = &mut self.doc {
                    self.ink.on_ink(doc, &m);
                }
            }
            GuestEvent::InkPixels(b) => {
                if let Some((doc, blobs)) = &mut self.doc {
                    self.ink.on_pixels(doc, blobs, &b);
                }
            }
            GuestEvent::Look(l) => {
                if self.follow {
                    if let Some(f) = l.get("frame").and_then(Value::as_f64) {
                        self.frame = f;
                    }
                }
            }
            GuestEvent::Pointer { x, y, off, .. } => self.host_pointer = (!off).then_some((x, y)),
            GuestEvent::Trying => {
                if matches!(self.stage, Stage::In) {
                    self.stage = Stage::Trying;
                }
            }
            GuestEvent::Back => {}
            GuestEvent::Bye(why) => {
                self.stage = Stage::Ended(why);
                if why == ByeWhy::Refused {
                    self.failure = Some("They said not now. You can ask again with the same code.".into());
                } else if why == ByeWhy::Full {
                    self.failure = Some("All four places in that review are taken.".into());
                }
            }
            GuestEvent::Stopped => {}
        }
        if matches!(self.stage, Stage::In) {
            // The window opens once, when the first drawing has come.
            if self.doc.is_some() {
                self.shown_in = true;
            }
        }
    }

    fn ended(&self) -> bool {
        matches!(self.stage, Stage::Ended(_))
    }

    fn length(&self) -> f64 {
        self.doc.as_ref().and_then(|(d, _)| d.get("length")?.as_f64()).unwrap_or(1.0).max(1.0)
    }

    fn size(&self) -> (f64, f64) {
        self.doc.as_ref().map(|(d, _)| (d.get("width").and_then(Value::as_f64).unwrap_or(1.0).max(1.0), d.get("height").and_then(Value::as_f64).unwrap_or(1.0).max(1.0))).unwrap_or((1.0, 1.0))
    }

    /// The frame as a picture at `w` x `h` pixels.
    fn render(&self, w: u32, h: u32) -> Option<egui::ColorImage> {
        let (doc, blobs) = self.doc.as_ref()?;
        self.render_doc(doc, blobs, self.frame, w, h)
    }

    fn render_doc(&self, doc: &Value, blobs: &Blobs, frame: f64, w: u32, h: u32) -> Option<egui::ColorImage> {
        let (dw, dh) = self.size();
        let scale = (w as f64 / dw).min(h as f64 / dh);
        let view = fl_render::View::export(dw, dh, scale);
        let scene = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fl_render::build_scene_blobs(doc, blobs, frame, &fl_render::RenderOptions::default(), &view))).ok()?;
        let img = fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: false }).ok()?;
        Some(egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba))
    }

    /// The sharer's line in progress, on a transparent picture of its own to go over the page's.
    fn render_ink(&self, shapes: &[Value], w: u32, h: u32) -> Option<egui::ColorImage> {
        let (doc, blobs) = self.doc.as_ref()?;
        let live = crate::app::draw::live::shapes_doc(doc, shapes.to_vec());
        self.render_doc(&live, blobs, 0.0, w, h)
    }

    /// The picture on screen right now, as a PNG.
    pub fn save_picture(&mut self, toasts: &mut Vec<(String, AskKind)>) {
        let Some((w, h, rgba)) = &self.last_image else {
            toasts.push(("There is no live review window open to save from. Join one first.".into(), AskKind::Info));
            return;
        };
        let (dw, dh) = self.size();
        let scale = 1.0f64;
        let view = fl_render::View::export(dw, dh, scale);
        let _ = (view, w, h, rgba);
        // The picture saved is the drawing's own size, made the way an export would make it.
        let Some((doc, blobs)) = &self.doc else { return };
        let scene = fl_render::build_scene_blobs(doc, blobs, self.frame, &fl_render::RenderOptions::default(), &fl_render::View::export(dw, dh, 1.0));
        let Ok(img) = fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: false }) else { return };
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, img.width, img.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            if enc.write_header().and_then(|mut w| w.write_image_data(&img.rgba)).is_err() {
                return;
            }
        }
        let target = if let Some(dir) = std::env::var_os("FRAMELING_AUTOMATION_DIR") {
            Some(std::path::PathBuf::from(dir).join("review-picture.png"))
        } else {
            crate::app::files::picker::Picker::new().set_title("Save this picture").set_file_name("review-picture.png").add_filter("PNG picture", &["png"]).save_file()
        };
        if let Some(p) = target {
            match std::fs::write(&p, out) {
                Ok(()) => toasts.push(("Saved the picture.".into(), AskKind::Success)),
                Err(e) => toasts.push((crate::app::files::saver::friendly(&e, "saving the picture"), AskKind::Warn)),
            }
        }
    }

    /// An arrow, circle or sketch of this reviewer's: kept for their own picture and sent to the sharer.
    fn write_mark(&mut self, kind: MarkKind, pts: &[f64]) {
        let Some((doc, _)) = &self.doc else { return };
        let id = fl_share::review::wire::new_item_id("m", now(), fastrand());
        let mark = marks::make_mark(&id, kind, pts, marks::COLOURS[self.pen].0, self.length() > 1.0, self.frame.round() as i64);
        let m = json!({"t": "mark", "mark": mark, "sig": structure_sig(doc)});
        if let Some(FromReviewer::Item(item)) = read_from_reviewer(&m, now() as f64) {
            self.items.push(item);
            self.guest.item(m);
        }
    }

    fn write_note(&mut self, x: f64, y: f64, text: &str) {
        let Some((doc, _)) = &self.doc else { return };
        let id = fl_share::review::wire::new_item_id("n", now(), fastrand());
        let m = json!({"t": "note", "id": id, "x": x, "y": y, "text": text, "frame": self.frame.round() as i64, "sig": structure_sig(doc)});
        if let Some(FromReviewer::Item(item)) = read_from_reviewer(&m, now() as f64) {
            self.items.push(item);
            self.guest.item(m);
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn fastrand() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new().build_hasher().finish() as u32
}

/// The reviewer's window, if there is one to show.
pub fn show(sh: &mut Sharing, ctx: &Context, shell: &mut Shell) {
    let Some(r) = &mut sh.reviewer else { return };
    if !r.is_in() {
        return;
    }
    let (pal, look) = (shell.palette().clone(), shell.look());
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    let vid = ViewportId::from_hash_of("frameling-review-window");
    let b = ViewportBuilder::default().with_title(format!("Live review: {}", r.name)).with_inner_size([960.0, 720.0]).with_min_inner_size([520.0, 400.0]).with_app_id("frameling");
    let mut leave = false;
    let mut save_comments = false;
    let mut save_picture = false;
    ctx.show_viewport_immediate(vid, b, |ui, _class| {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) {
            leave = true;
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(pal.bg)).show(ui, |ui| {
            let m = look.metrics();
            // The strip across the top: where you are, the two tools, the frame, and the ways out.
            egui::Frame::new().fill(pal.panel).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let status = match &r.stage {
                        Stage::Trying => "Trying again...".to_string(),
                        Stage::Ended(_) => "This review has ended".to_string(),
                        _ => "Live review".to_string(),
                    };
                    fui::words(ui, &status, 800, 15.0, if r.ended() { pal.danger } else { pal.text }, look, 220.0);
                    let live = !r.ended();
                    if live {
                        if fui::io_btn(ui, &mut cx, Id::unique("rv-look"), "Look", r.tool == Tool::Look, false) {
                            r.tool = Tool::Look;
                        }
                        if fui::io_btn(ui, &mut cx, Id::unique("rv-note"), "Leave a note", r.tool == Tool::Note, false) {
                            r.tool = Tool::Note;
                        }
                        for kind in [MarkKind::Arrow, MarkKind::Circle, MarkKind::Sketch] {
                            if fui::io_btn(ui, &mut cx, Id::unique(("rv-mark", kind.name())), kind.label(), r.tool == Tool::Mark(kind), false) {
                                r.tool = Tool::Mark(kind);
                                r.draft = None;
                            }
                        }
                        if let Tool::Mark(_) = r.tool {
                            // The pen: a swatch for each colour.
                            for (i, (hex, name)) in marks::COLOURS.iter().enumerate() {
                                let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                                let c = super::ui::parse_hex(hex);
                                ui.painter().circle_filled(rect.center(), 7.0, c);
                                ui.painter().circle_stroke(rect.center(), 7.0, Stroke::new(1.0, pal.line));
                                if r.pen == i {
                                    ui.painter().circle_stroke(rect.center(), 10.0, Stroke::new(2.0, pal.focus));
                                }
                                if resp.on_hover_text(*name).clicked() {
                                    r.pen = i;
                                }
                            }
                        }
                    }
                    let len = r.length();
                    if fui::io_btn(ui, &mut cx, Id::unique("rv-prev"), "<", false, false) {
                        r.frame = (r.frame - 1.0).max(0.0);
                        r.follow = false;
                    }
                    fui::words(ui, &format!("Frame {} of {}", r.frame as i64 + 1, len as i64), 600, m.fs, pal.text, look, 120.0);
                    if fui::io_btn(ui, &mut cx, Id::unique("rv-next"), ">", false, false) {
                        r.frame = (r.frame + 1.0).min(len - 1.0);
                        r.follow = false;
                    }
                    if !r.follow && live && fui::io_btn(ui, &mut cx, Id::unique("rv-follow"), "Follow them", false, false) {
                        r.follow = true;
                    }
                    if fui::io_btn(ui, &mut cx, Id::unique("rv-picture"), "Save picture", false, false) {
                        save_picture = true;
                    }
                    if fui::io_btn(ui, &mut cx, Id::unique("rv-comments"), "Save my comments", false, false) {
                        save_comments = true;
                    }
                    if live && fui::io_btn(ui, &mut cx, Id::unique("rv-done"), "I'm finished", false, false) {
                        r.guest.done();
                        leave = true;
                    }
                });
            });
            if let Stage::Ended(why) = &r.stage {
                let words = match why {
                    ByeWhy::Ended => "They stopped the review. Nothing more will arrive, and nothing more can be sent. You can still save the picture and your comments.",
                    ByeWhy::Removed => "They sent you away from this review. Nothing more can be sent. You can still save the picture and your comments.",
                    _ => "This review has ended.",
                };
                egui::Frame::new().fill(pal.peach_soft).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    fui::words(ui, words, 600, m.fs, pal.text, look, ui.available_width() - 24.0);
                });
            }
            // A stroke that ended and never landed is let go; one that changed the drawing under it has the picture made again.
            if let Some((doc, _)) = &mut r.doc {
                r.ink.expire(doc);
            }
            if r.ink.take_doc_changed() {
                r.version += 1;
            }
            if let Some(wait) = r.ink.waiting() {
                ctx.request_repaint_after(wait);
            }
            let avail = ui.available_rect_before_wrap().shrink(12.0);
            let (dw, dh) = r.size();
            let fit = (avail.width() as f64 / dw).min(avail.height() as f64 / dh).max(0.01);
            let size = vec2((dw * fit) as f32, (dh * fit) as f32);
            let page = Rect::from_center_size(avail.center(), size);
            ui.painter().rect_filled(page.expand(1.0), cr(2.0), pal.line);
            // The picture, made again only when something it shows changed.
            let ppp = ctx.pixels_per_point();
            let (pw, ph) = ((size.x * ppp).round().max(1.0) as u32, (size.y * ppp).round().max(1.0) as u32);
            let key = (r.version, r.frame as i64, pw, ph);
            if r.tex.as_ref().map(|(_, k)| *k) != Some(key) {
                if let Some(img) = r.render(pw, ph) {
                    r.last_image = Some((img.size[0], img.size[1], img.pixels.iter().flat_map(|c| c.to_array()).collect()));
                    match &mut r.tex {
                        Some((t, k)) => {
                            t.set(img, TextureOptions::LINEAR);
                            *k = key;
                        }
                        None => r.tex = Some((ctx.load_texture("review-picture", img, TextureOptions::LINEAR), key)),
                    }
                }
            }
            if let Some((t, _)) = &r.tex {
                ui.painter().image(t.id(), page, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), if r.ended() { Color32::from_gray(200) } else { Color32::WHITE });
            }
            let to_win = |x: f64, y: f64| -> Pos2 { page.min + vec2((x * fit) as f32, (y * fit) as f32) };
            let over = ui.painter().with_clip_rect(page);
            // The sharer's stroke while it is being drawn: a line (or a move's shapes) on a picture of its own, and a pixel brush's tiles.
            if (r.frame - r.ink.frame).abs() < 0.5 {
                if let Some(shapes) = r.ink.overlay().map(<[Value]>::to_vec) {
                    let ikey = (r.ink.version, pw, ph);
                    if r.ink_tex.as_ref().map(|(_, v, w, h)| (*v, *w, *h)) != Some(ikey) {
                        if let Some(img) = r.render_ink(&shapes, pw, ph) {
                            match &mut r.ink_tex {
                                Some((t, v, w, h)) => {
                                    t.set(img, TextureOptions::LINEAR);
                                    (*v, *w, *h) = ikey;
                                }
                                None => r.ink_tex = Some((ctx.load_texture("review-ink", img, TextureOptions::LINEAR), ikey.0, ikey.1, ikey.2)),
                            }
                        }
                    }
                    if let Some((t, ..)) = &r.ink_tex {
                        let at = page.translate(vec2((r.ink.shift.0 * fit) as f32, (r.ink.shift.1 * fit) as f32));
                        over.image(t.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                }
                if let Some(pix) = &mut r.ink.pix {
                    for (ti, t) in pix.tiles.iter_mut() {
                        let full = egui::ColorImage::from_rgba_premultiplied([crate::app::draw::dab::session::TILE; 2], &t.px);
                        match (&mut t.tex, t.dirty.take()) {
                            (None, _) => t.tex = Some(ctx.load_texture(format!("review-ink-tile-{ti}"), full, TextureOptions::NEAREST)),
                            (Some(h), Some([x0, y0, x1, y1])) => {
                                let (w, hh) = (x1 - x0 + 1, y1 - y0 + 1);
                                let mut part = Vec::with_capacity(w * hh * 4);
                                for y in y0..=y1 {
                                    let at = (y * crate::app::draw::dab::session::TILE + x0) * 4;
                                    part.extend_from_slice(&t.px[at..at + w * 4]);
                                }
                                h.set_partial([x0, y0], egui::ColorImage::from_rgba_premultiplied([w, hh], &part), TextureOptions::NEAREST);
                            }
                            _ => {}
                        }
                    }
                    let pix = &*pix;
                    for (ti, t) in &pix.tiles {
                        let Some(tex) = &t.tex else { continue };
                        let (gx, gy, vw, vh) = pix.tile_box(*ti);
                        if vw == 0 || vh == 0 {
                            continue;
                        }
                        let tile = crate::app::draw::dab::session::TILE as f32;
                        let (a, b) = (to_win(gx as f64 * pix.ps, gy as f64 * pix.ps), to_win((gx + vw) as f64 * pix.ps, (gy + vh) as f64 * pix.ps));
                        over.image(tex.id(), Rect::from_min_max(a, b), Rect::from_min_max(pos2(0.0, 0.0), pos2(vw as f32 / tile, vh as f32 / tile)), Color32::WHITE);
                    }
                }
            }
            let to_doc = |p: Pos2| -> (f64, f64) { (((p.x - page.min.x) as f64 / fit).clamp(0.0, dw), ((p.y - page.min.y) as f64 / fit).clamp(0.0, dh)) };
            // Their pointer, and your own notes as pins.
            if let Some((x, y)) = r.host_pointer {
                let at = to_win(x, y);
                ui.painter().circle_filled(at, 7.0, pal.sunny);
                ui.painter().circle_stroke(at, 7.0, Stroke::new(2.0, Color32::WHITE));
            }
            let mut n = 0;
            let cur = r.frame.round() as i64;
            for it in &r.items {
                let ReviewItem::Note(note) = it else { continue };
                n += 1;
                if note.frame.is_some_and(|f| f != cur) {
                    continue;
                }
                let at = to_win(note.x, note.y);
                let c = Color32::from_rgb(0x2f, 0x7d, 0xff);
                ui.painter().circle_filled(at, 10.0, c);
                ui.painter().circle_stroke(at, 10.0, Stroke::new(2.0, Color32::WHITE));
                let g = ui.painter().layout_no_wrap(n.to_string(), egui::FontId::proportional(11.0), Color32::WHITE);
                ui.painter().galley(at - g.size() / 2.0, g, Color32::WHITE);
                let hit = Rect::from_center_size(at, vec2(20.0, 20.0));
                if ctx.pointer_latest_pos().is_some_and(|p| hit.contains(p)) {
                    let tip = ui.painter().layout(note.text.clone(), egui::FontId::proportional(13.0), pal.tip_fg, 240.0);
                    let b = Rect::from_min_size(at + vec2(12.0, 10.0), tip.size() + vec2(14.0, 10.0));
                    ui.painter().rect_filled(b, cr(6.0), pal.tip_bg);
                    ui.painter().galley(b.min + vec2(7.0, 5.0), tip, pal.tip_fg);
                }
            }
            // Your marks, and the one being drawn.
            for it in &r.items {
                let ReviewItem::Mark(m) = it else { continue };
                let pinned = m.mark.get("pin").and_then(Value::as_str) == Some("frame");
                if pinned && m.mark.get("frame").and_then(Value::as_i64) != Some(cur) {
                    continue;
                }
                marks::paint(&over, &m.mark, &to_win, fit as f32, false);
            }
            if let (Tool::Mark(kind), Some(path)) = (r.tool, &r.drag) {
                let pts = marks::drag_points(kind, path, 0.0);
                marks::paint(&over, &marks::make_mark("draft", kind, &pts, marks::COLOURS[r.pen].0, false, 0), &to_win, fit as f32, true);
            }
            // Your pointer, as they see it; a click with the note tool starts a note.
            let resp = ui.interact(page, Id::unique("review-page"), Sense::click_and_drag());
            if !r.ended() {
                let pos = resp.hover_pos();
                let recent = r.pointer_sent.is_some_and(|(t, _)| t.elapsed().as_millis() < 40);
                match (pos, r.pointer_sent) {
                    (Some(p), _) if !recent => {
                        let (x, y) = to_doc(p);
                        r.pointer_n += 1;
                        r.guest.point(r.pointer_n, x, y, false);
                        r.pointer_sent = Some((std::time::Instant::now(), true));
                    }
                    (None, Some((_, true))) => {
                        r.pointer_n += 1;
                        r.guest.point(r.pointer_n, 0.0, 0.0, true);
                        r.pointer_sent = Some((std::time::Instant::now(), false));
                    }
                    _ => {}
                }
                if r.tool == Tool::Note && resp.clicked() {
                    if let Some(p) = resp.interact_pointer_pos() {
                        let (x, y) = to_doc(p);
                        r.draft = Some((x, y, String::new()));
                    }
                }
                if matches!(r.tool, Tool::Note | Tool::Mark(_)) && resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                }
                if let Tool::Mark(kind) = r.tool {
                    let here = resp.interact_pointer_pos().map(to_doc);
                    if resp.drag_started() {
                        r.drag = here.map(|p| vec![p]);
                    } else if resp.dragged() {
                        if let (Some(path), Some(p)) = (&mut r.drag, here) {
                            match kind {
                                MarkKind::Sketch => {
                                    if path.last().is_none_or(|l| (l.0 - p.0).hypot(l.1 - p.1) * fit >= 1.5) && path.len() < 4 * marks::MAX_POINTS {
                                        path.push(p);
                                    }
                                }
                                _ => {
                                    path.truncate(1);
                                    path.push(p);
                                }
                            }
                        }
                    }
                    if resp.drag_stopped() {
                        if let Some(path) = r.drag.take() {
                            let pts = marks::drag_points(kind, &path, 1.2 / fit);
                            if marks::worth_keeping(kind, &pts, 6.0 / fit) {
                                r.write_mark(kind, &pts);
                            }
                        }
                    }
                    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                        r.drag = None;
                    }
                }
            }
            if let Some((x, y, text)) = r.draft.clone() {
                let at = to_win(x, y);
                let mut text = text;
                let mut send = false;
                let mut cancel = false;
                egui::Area::new(Id::unique("review-draft")).order(egui::Order::Foreground).fixed_pos(at + vec2(14.0, 0.0)).show(&ctx, |ui| {
                    egui::Frame::new().fill(pal.panel).stroke(Stroke::new(1.0, pal.line)).corner_radius(cr(m.radius)).shadow(pal.shadow_small.egui()).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                        ui.set_width(240.0);
                        let resp = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(3).hint_text("Say what you see...").desired_width(240.0));
                        crate::app::controls::focus_when_opened(ui, &resp);
                        if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift) {
                            send = true;
                        }
                        ui.horizontal(|ui| {
                            if fui::io_btn(ui, &mut cx, Id::unique("rv-note-add"), "Add note", true, false) {
                                send = true;
                            }
                            if fui::io_btn(ui, &mut cx, Id::unique("rv-note-cancel"), "Cancel", false, false) {
                                cancel = true;
                            }
                        });
                    });
                });
                if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    r.draft = None;
                } else if send {
                    let t = text.trim().to_string();
                    r.draft = None;
                    if !t.is_empty() {
                        r.write_note(x, y, &t);
                    }
                } else {
                    r.draft = Some((x, y, text));
                }
            }
        });
        if leave {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    });
    if save_picture {
        r.save_picture(&mut sh.toasts);
    }
    if save_comments {
        let (name, items) = (r.name.clone(), r.items.clone());
        sh.write_comments_file(&name, &items);
    }
    if leave {
        if let Some(r) = sh.reviewer.take() {
            r.leave();
        }
    }
}

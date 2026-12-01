//! The windows of an import: "Open a video to trace over" (`VideoDialog.tsx`), the picture and sprite sheet window (`ImportDialog.tsx`,
//! simpler here: a picture, how it is cut, how it comes in) and "What came in" (`report.tsx`). They use the same pieces as the Export window.

use crate::app::files::ui;
use crate::app::prefs::widgets::{Cx, cr};
use crate::app::shell::Shell;
use crate::app::shell::theme::font;
use egui::{Color32, Context, Id, Key, Modifiers, Sense, TextureHandle, TextureOptions, pos2, vec2};
use fl_import::picture::Picture;
use fl_import::sprite::*;
use fl_import::video::{self, VideoAs, VideoFacts, VideoRequest};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

const PAD: f32 = 20.0;

/// What came in and what didn't.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// What was brought in: "Opened "logo.psd": 14 layers."
    pub headline: String,
    /// What could not come across, in sentences.
    pub left: Vec<String>,
    /// Good to know, not a loss.
    pub info: Vec<String>,
}

fn text(ui: &mut egui::Ui, cx: &Cx, s: &str, weight: u16, muted: bool, width: f32) {
    let c = if muted { cx.pal.muted } else { cx.pal.text };
    ui::words(ui, s, weight, cx.look.metrics().fs, c, cx.look, width);
}

fn title(ui: &mut egui::Ui, cx: &Cx, s: &str, inner: f32) {
    egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 16, bottom: 4 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, s, 800, 18.0, cx.pal.text, cx.look, inner);
    });
}

fn bullets(ui: &mut egui::Ui, cx: &Cx, items: &[String], width: f32) {
    for l in items {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui::words(ui, "•", 400, cx.look.metrics().fs, cx.pal.muted, cx.look, 10.0);
            ui::words(ui, l, 400, cx.look.metrics().fs, cx.pal.text, cx.look, width - 20.0);
        });
        ui::gap(ui, 4.0);
    }
}

/// A small window that says what is being read.
pub fn busy(ctx: &Context, shell: &mut Shell, msg: &str) {
    let (pal, look) = (shell.palette().clone(), shell.look());
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    ui::raise(ctx, "import-busy");
    ui::backdrop(ctx, cx.pal, "import-busy");
    ui::window(ctx, &mut cx, "import-busy", 360.0, false, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
            ui.set_width(320.0);
            text(ui, cx, msg, 400, false, 320.0);
        });
    });
}

/// "What came in": true while it stays open.
pub fn report_window(ctx: &Context, shell: &mut Shell, r: &Report) -> bool {
    let mut open = true;
    let (pal, look) = (shell.palette().clone(), shell.look());
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    ui::raise(ctx, "import-report");
    if ui::backdrop(ctx, cx.pal, "import-report") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        open = false;
    }
    let inner = 520.0 - 2.0 * PAD;
    ui::window(ctx, &mut cx, "import-report", 520.0, false, |ui, cx| {
        title(ui, cx, "What came in", inner);
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 8, bottom: 8 }).show(ui, |ui| {
            ui.set_width(inner);
            egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(inner);
                text(ui, cx, &r.headline, 400, false, inner);
                ui::gap(ui, 8.0);
                if !r.left.is_empty() {
                    text(ui, cx, "Not brought in:", 700, true, inner);
                    ui::gap(ui, 4.0);
                    bullets(ui, cx, &r.left, inner);
                }
                if !r.info.is_empty() {
                    ui::gap(ui, 4.0);
                    text(ui, cx, "Good to know:", 700, true, inner);
                    ui::gap(ui, 4.0);
                    bullets(ui, cx, &r.info, inner);
                }
                ui::gap(ui, 4.0);
                text(ui, cx, "Everything else came across as it was. Undo takes it all back in one step.", 400, true, inner);
            });
        });
        ui::line(ui, cx.pal, 520.0);
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.set_width(inner);
            ui::right_aligned(ui, inner, cx.look.metrics().control_h, |ui| {
                if ui::io_btn(ui, cx, Id::unique("import-report-ok"), "Got it", true, true) {
                    open = false;
                }
            });
        });
    });
    open
}

/// A pill that is on when `on`: how a choice among a few is shown.
fn choice(ui: &mut egui::Ui, cx: &mut Cx, key: &str, label: &str, on: bool) -> bool {
    ui::io_btn(ui, cx, Id::unique(("import-choice", key, label)), label, on, false)
}

fn number(ui: &mut egui::Ui, cx: &Cx, key: &str, value: &mut String, width: f32) {
    ui::input(ui, cx, Id::unique(("import-number", key)), value, width, "");
}

fn parse(s: &str, d: f64) -> f64 {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(d)
}

fn texture(ctx: &Context, name: &str, w: usize, h: usize, rgba: &[u8]) -> TextureHandle {
    ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([w.max(1), h.max(1)], rgba), TextureOptions::LINEAR)
}

fn picture_box(ui: &mut egui::Ui, cx: &Cx, tex: Option<&TextureHandle>, w: f32, h: f32, nearest: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    ui.painter().rect_filled(r, cr(6.0), cx.pal.panel_2);
    if let Some(t) = tex {
        let sz = t.size_vec2();
        let k = (w / sz.x).min(h / sz.y);
        let k = if nearest && k > 1.0 { k.floor().max(1.0) } else { k };
        let img = egui::Rect::from_center_size(r.center(), sz * k);
        let _ = nearest;
        ui.painter().image(t.id(), img, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

// ---------------------------------------------------------------- the video window

pub enum VideoOut {
    Open,
    Close,
    Go(VideoRequest),
}

pub struct VideoWin {
    pub path: PathBuf,
    pub facts: VideoFacts,
    doc_fps: f64,
    into: bool,
    start: String,
    end: String,
    rate: String,
    side: f64,
    touched_side: bool,
    kind: VideoAs,
    at: f64,
    shown_at: f64,
    tex: Option<TextureHandle>,
    pending: Option<Receiver<Option<(usize, usize, Vec<u8>)>>>,
    asked_at: Option<(f64, std::time::Instant)>,
    ctx: Context,
}

const SIDES: [f64; 7] = [160.0, 240.0, 320.0, 480.0, 720.0, 1280.0, 1920.0];
const PIXEL_SIDE: f64 = 320.0;

impl VideoWin {
    pub fn new(ctx: &Context, path: PathBuf, facts: VideoFacts, doc_fps: f64, into: bool) -> VideoWin {
        let own = facts.width.max(facts.height) as f64;
        VideoWin {
            start: "0".into(),
            end: fl_format::load::js::num_str((facts.duration * 100.0).round() / 100.0),
            rate: fl_format::load::js::num_str(doc_fps.round().clamp(1.0, 24.0)),
            side: PIXEL_SIDE.min(own),
            touched_side: false,
            kind: VideoAs::Pixel,
            at: 0.0,
            shown_at: -1.0,
            tex: None,
            pending: None,
            asked_at: None,
            doc_fps,
            into,
            path,
            facts,
            ctx: ctx.clone(),
        }
    }

    fn request(&self) -> VideoRequest {
        video::tidy_request(&VideoRequest { start: parse(&self.start, 0.0), end: parse(&self.end, self.facts.duration), rate: parse(&self.rate, 12.0), side: self.side, kind: self.kind }, self.facts.duration)
    }

    /// The picture at the scrub position, asked for a moment after it stops moving.
    fn preview(&mut self) {
        if let Some(rx) = &self.pending {
            if let Ok(got) = rx.try_recv() {
                self.pending = None;
                if let Some((w, h, px)) = got {
                    self.tex = Some(texture(&self.ctx, "video-preview", w, h, &px));
                }
                self.ctx.request_repaint();
            }
        }
        if self.pending.is_none() && (self.at - self.shown_at).abs() > 1e-6 {
            let due = match self.asked_at {
                Some((t, when)) if (t - self.at).abs() < 1e-6 => when.elapsed().as_millis() > 120,
                _ => {
                    self.asked_at = Some((self.at, std::time::Instant::now()));
                    self.ctx.request_repaint_after(std::time::Duration::from_millis(130));
                    false
                }
            };
            if due {
                let w = 400usize.min(self.facts.width);
                let h = ((w * self.facts.height) as f64 / self.facts.width as f64).round().max(1.0) as usize;
                let (path, t, ctx) = (self.path.clone(), self.at.min((self.facts.duration - 0.01).max(0.0)), self.ctx.clone());
                let (tx2, rx) = channel();
                std::thread::spawn(move || {
                    let _ = tx2.send(video::ffmpeg::frame_at(&path, t, w, h).map(|px| (w, h, px)));
                    ctx.request_repaint();
                });
                self.pending = Some(rx);
                self.shown_at = self.at;
            }
        }
    }
}

pub fn video_window(ctx: &Context, shell: &mut Shell, w: &mut VideoWin) -> VideoOut {
    let mut out = VideoOut::Open;
    w.preview();
    let (pal, look) = (shell.palette().clone(), shell.look());
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    ui::raise(ctx, "import-video");
    if ui::backdrop(ctx, cx.pal, "import-video") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out = VideoOut::Close;
    }
    let width = (ctx.content_rect().width() - 48.0).clamp(420.0, 860.0);
    let inner = width - 2.0 * PAD;
    let req = w.request();
    let info = video::found_summary(&w.facts, &req);
    let count = video::frame_count(req.start, req.end, req.rate);
    let size = video::frame_size(w.facts.width, w.facts.height, req.side);
    let bytes = video::estimate_bytes(count, size.0, size.1, w.kind);
    let problem = if req.end > req.start { "" } else { "Pick a stretch that has some video in it." };
    let own = w.facts.width.max(w.facts.height) as f64;
    let mut side_choices: Vec<f64> = SIDES.iter().copied().filter(|x| *x < own).collect();
    side_choices.push(own);
    side_choices.push(w.side);
    side_choices.sort_by(|a, b| a.partial_cmp(b).unwrap());
    side_choices.dedup();
    ui::window(ctx, &mut cx, "import-video", width, false, |ui, cx| {
        title(ui, cx, "Open a video to trace over", inner);
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 8, bottom: 8 }).show(ui, |ui| {
            ui.set_width(inner);
            let two = width >= 700.0;
            let (lw, rw) = if two { (400.0, inner - 400.0 - 24.0) } else { (inner, inner) };
            let body = |ui: &mut egui::Ui, cx: &mut Cx, w: &mut VideoWin| {
                // The picture and its scrub bar.
                let picture = |ui: &mut egui::Ui, cx: &mut Cx, w: &mut VideoWin| {
                    ui.set_width(lw);
                    let h = (lw * w.facts.height as f32 / w.facts.width.max(1) as f32).min(300.0);
                    picture_box(ui, cx, w.tex.as_ref(), lw, h, false);
                    ui::gap(ui, 8.0);
                    ui.spacing_mut().slider_width = lw - 90.0;
                    ui.horizontal(|ui| {
                        ui.add(egui::Slider::new(&mut w.at, 0.0..=w.facts.duration.max(0.01)).show_value(false));
                        text(ui, cx, &video::seconds_text(w.at), 400, true, 80.0);
                    });
                    ui::gap(ui, 8.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui::io_btn(ui, cx, Id::unique("video-start"), "Start here", false, false) {
                            w.start = fl_format::load::js::num_str((w.at * 100.0).round() / 100.0);
                        }
                        if ui::io_btn(ui, cx, Id::unique("video-end"), "End here", false, false) {
                            w.end = fl_format::load::js::num_str((w.at * 100.0).round() / 100.0);
                        }
                    });
                };
                let controls = |ui: &mut egui::Ui, cx: &mut Cx, w: &mut VideoWin| {
                    ui.set_width(rw);
                    text(ui, cx, &w.facts.name.clone(), 700, false, rw);
                    ui::gap(ui, 6.0);
                    text(ui, cx, &info.found, 400, false, rw);
                    if !info.left.is_empty() {
                        ui::gap(ui, 6.0);
                        text(ui, cx, "Left out:", 700, true, rw);
                        let left: Vec<String> = info.left.iter().map(|l| strip_help(l)).collect();
                        bullets(ui, cx, &left, rw);
                    }
                    if !info.notes.is_empty() {
                        ui::gap(ui, 4.0);
                        bullets(ui, cx, &info.notes, rw);
                    }
                    ui::gap(ui, 8.0);
                    text(ui, cx, "Which part", 700, true, rw);
                    ui::gap(ui, 4.0);
                    ui.horizontal(|ui| {
                        text(ui, cx, "From (seconds)", 400, true, 100.0);
                        number(ui, cx, "from", &mut w.start, 70.0);
                        ui::gap(ui, 0.0);
                        text(ui, cx, "To", 400, true, 24.0);
                        number(ui, cx, "to", &mut w.end, 70.0);
                    });
                    ui::gap(ui, 8.0);
                    text(ui, cx, "How many pictures", 700, true, rw);
                    ui::gap(ui, 4.0);
                    ui.horizontal(|ui| {
                        text(ui, cx, "Pictures a second", 400, true, 120.0);
                        number(ui, cx, "rate", &mut w.rate, 60.0);
                        let same = (parse(&w.rate, 0.0) - w.doc_fps).abs() < 1e-9;
                        text(ui, cx, &if same { format!("Matches your {}.", fl_format::load::js::num_str(w.doc_fps)) } else { format!("Your animation plays at {}.", fl_format::load::js::num_str(w.doc_fps)) }, 400, true, 200.0);
                    });
                    ui::gap(ui, 4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        text(ui, cx, "Size (longest side)", 400, true, 130.0);
                        for s in &side_choices {
                            let label = if *s == own { format!("Own size, {s} px") } else { format!("{s} px") };
                            if choice(ui, cx, "side", &label, (*s - w.side).abs() < 0.5) {
                                w.side = *s;
                                w.touched_side = true;
                            }
                        }
                    });
                    ui::gap(ui, 8.0);
                    text(ui, cx, "They come in as", 700, true, rw);
                    ui::gap(ui, 4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for (k, label) in [(VideoAs::Reference, "A reference layer"), (VideoAs::Pixel, "Pixel frames")] {
                            if choice(ui, cx, "as", label, w.kind == k) && w.kind != k {
                                w.kind = k;
                                if !w.touched_side {
                                    w.side = if k == VideoAs::Pixel { PIXEL_SIDE } else { video::DEFAULT_SIDE }.min(own);
                                }
                            }
                        }
                    });
                    ui::gap(ui, 4.0);
                    let hint = if w.kind == VideoAs::Reference { "Smooth pictures behind your drawing. Never exported. They are kept in the file; this version cannot show them on the page yet.".to_string() } else if w.into { "Frames on a new pixel layer you can paint on.".to_string() } else { "Frames of a new pixel drawing you can paint on.".to_string() };
                    text(ui, cx, &hint, 400, true, rw);
                };
                if two {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 24.0;
                        ui.vertical(|ui| picture(ui, cx, w));
                        ui.vertical(|ui| controls(ui, cx, w));
                    });
                } else {
                    picture(ui, cx, w);
                    ui::gap(ui, 10.0);
                    controls(ui, cx, w);
                }
            };
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 220.0).clamp(200.0, 700.0)).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(inner);
                body(ui, cx, w);
            });
        });
        ui::line(ui, cx.pal, width);
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.set_width(inner);
            ui.horizontal(|ui| {
                let summary = if problem.is_empty() { format!("{}, about {}.", fl_import::common::plural_n(count, "picture"), video::mb(bytes)) } else { problem.to_string() };
                let room = (inner - 260.0).max(120.0);
                ui::words(ui, &summary, 400, cx.look.metrics().fs, if problem.is_empty() { cx.pal.muted } else { cx.pal.danger }, cx.look, room);
                ui::right_aligned(ui, ui.available_width(), cx.look.metrics().control_h, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if problem.is_empty() {
                        if ui::io_btn(ui, cx, Id::unique("video-go"), "Bring them in", true, true) {
                            out = VideoOut::Go(req);
                        }
                    } else {
                        ui::words(ui, "", 400, 1.0, cx.pal.muted, cx.look, 1.0);
                    }
                    if ui::io_btn(ui, cx, Id::unique("video-cancel"), "Cancel", false, false) {
                        out = VideoOut::Close;
                    }
                });
            });
        });
    });
    out
}

/// `[Sound](help:sound)` as the plain words.
fn strip_help(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match (after.find("]("), after.find(')')) {
            (Some(a), Some(b)) if a < b => {
                out.push_str(&after[..a]);
                rest = &after[b + 1..];
            }
            _ => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// "Reading picture 3 of 24..." with Stop. True when Stop was pressed.
pub fn reading(ctx: &Context, shell: &mut Shell, w: &mut VideoWin, done: usize, total: usize) -> bool {
    let mut stop = false;
    let (pal, look) = (shell.palette().clone(), shell.look());
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    ui::raise(ctx, "import-video-run");
    ui::backdrop(ctx, cx.pal, "import-video-run");
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        stop = true;
    }
    let _ = &w;
    ui::window(ctx, &mut cx, "import-video-run", 440.0, false, |ui, cx| {
        let inner = 440.0 - 2.0 * PAD;
        title(ui, cx, "Open a video to trace over", inner);
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 12, bottom: 8 }).show(ui, |ui| {
            ui.set_width(inner);
            let pct = if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
            let (bar, _) = ui.allocate_exact_size(vec2(inner, 12.0), Sense::hover());
            ui.painter().rect_filled(bar, cr(6.0), cx.pal.panel_2);
            let mut fill = bar;
            fill.set_width((bar.width() * pct).max(if pct > 0.0 { 12.0 } else { 0.0 }));
            ui.painter().rect_filled(fill, cr(6.0), cx.pal.chosen_bg);
            ui::gap(ui, 10.0);
            text(ui, cx, &format!("Reading picture {} of {total}...", (done + 1).min(total.max(1))), 400, true, inner);
        });
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 8, bottom: 16 }).show(ui, |ui| {
            ui.set_width(inner);
            ui::right_aligned(ui, inner, cx.look.metrics().control_h, |ui| {
                if ui::io_btn(ui, cx, Id::unique("video-stop"), "Stop", false, true) {
                    stop = true;
                }
            });
        });
    });
    stop
}

// ---------------------------------------------------------------- the picture window

pub enum PictureOut {
    Open,
    Close,
    Go,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cut {
    Whole,
    Grid,
    Auto,
}

pub struct PictureWin {
    pub name: String,
    pub picture: Picture,
    pub into: bool,
    tex: Option<TextureHandle>,
    cut: Cut,
    cell_w: String,
    cell_h: String,
    gutter: String,
    way: String,
    rows: bool,
    palette: bool,
    fps: String,
    sprite: Option<(String, Sprite)>,
}

impl PictureWin {
    pub fn new(ctx: &Context, name: String, picture: Picture, into: bool, doc_fps: f64) -> PictureWin {
        let tex = picture.frames.first().map(|f| texture(ctx, "import-picture", picture.width, picture.height, &f.pixels));
        let sheet = picture.frames.len() == 1 && looks_like_sheet(&RawImage { width: picture.width, height: picture.height, pixels: picture.frames[0].pixels.clone() });
        PictureWin {
            cut: if sheet { Cut::Auto } else { Cut::Whole },
            cell_w: picture.width.min(32).to_string(),
            cell_h: picture.height.min(32).to_string(),
            gutter: "1".into(),
            way: if picture.frames.len() > 1 || sheet { "animation".into() } else { "picture".into() },
            rows: false,
            palette: false,
            fps: fl_format::load::js::num_str(doc_fps),
            sprite: None,
            name,
            picture,
            into,
            tex,
        }
    }

    fn cut_options(&self) -> CutOptions {
        let (w, h) = (self.picture.width, self.picture.height);
        let cutting = match self.cut {
            Cut::Whole => Cutting::Whole,
            Cut::Grid => Cutting::Grid(GridSpec { cell_w: parse(&self.cell_w, 32.0), cell_h: parse(&self.cell_h, 32.0), ..default_grid(w, h) }),
            Cut::Auto => Cutting::Auto(AutoSpec { gutter: parse(&self.gutter, 1.0), ..default_auto() }),
        };
        CutOptions { cutting, ..default_cut() }
    }

    pub fn sprite(&self) -> Sprite {
        cut_picture(&self.picture, &self.cut_options())
    }

    pub fn options(&self) -> BuildOptions {
        let mut o = BuildOptions::new(&self.way, &self.name);
        o.rows_as_sprites = self.rows;
        o.palette = self.palette;
        if !self.into {
            o.fps = Some(parse(&self.fps, 12.0).clamp(1.0, 120.0));
        }
        o
    }
}

pub fn picture_window(ctx: &Context, shell: &mut Shell, w: &mut PictureWin) -> PictureOut {
    let mut out = PictureOut::Open;
    // The cut, kept while the choices stay the same.
    let key = format!("{}|{}|{}|{}", w.cut as u8, w.cell_w, w.cell_h, w.gutter);
    if w.sprite.as_ref().map(|s| &s.0) != Some(&key) {
        let s = w.sprite();
        w.sprite = Some((key, s));
    }
    let (frames, size, notes) = {
        let s = &w.sprite.as_ref().unwrap().1;
        (s.frames.len(), (s.width, s.height), s.notes.clone())
    };
    let (pal, look) = (shell.palette().clone(), shell.look());
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    ui::raise(ctx, "import-picture");
    if ui::backdrop(ctx, cx.pal, "import-picture") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out = PictureOut::Close;
    }
    let width = (ctx.content_rect().width() - 48.0).clamp(420.0, 820.0);
    let inner = width - 2.0 * PAD;
    let heading = if w.into { "Add a picture or sprite sheet" } else { "Open a picture or sprite sheet" };
    ui::window(ctx, &mut cx, "import-picture", width, false, |ui, cx| {
        title(ui, cx, heading, inner);
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 8, bottom: 8 }).show(ui, |ui| {
            ui.set_width(inner);
            let two = width >= 700.0;
            let (lw, rw) = if two { (360.0, inner - 360.0 - 24.0) } else { (inner, inner) };
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 220.0).clamp(200.0, 700.0)).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(inner);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 24.0;
                    ui.vertical(|ui| {
                        ui.set_width(lw);
                        let h = (lw * w.picture.height as f32 / w.picture.width.max(1) as f32).clamp(60.0, 320.0);
                        picture_box(ui, cx, w.tex.as_ref(), lw, h, true);
                    });
                    ui.vertical(|ui| {
                        ui.set_width(rw);
                        text(ui, cx, &format!("{}, {} x {}{}", w.name, w.picture.width, w.picture.height, if w.picture.frames.len() > 1 { format!(", {} frames", w.picture.frames.len()) } else { String::new() }), 700, false, rw);
                        ui::gap(ui, 8.0);
                        if w.picture.frames.len() == 1 {
                            text(ui, cx, "How to cut it", 700, true, rw);
                            ui::gap(ui, 4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                for (c, label) in [(Cut::Whole, "One picture"), (Cut::Grid, "A grid"), (Cut::Auto, "By the gaps")] {
                                    if choice(ui, cx, "cut", label, w.cut == c) {
                                        w.cut = c;
                                    }
                                }
                            });
                            if w.cut == Cut::Grid {
                                ui::gap(ui, 6.0);
                                ui.horizontal(|ui| {
                                    text(ui, cx, "Cell width", 400, true, 70.0);
                                    number(ui, cx, "cw", &mut w.cell_w, 60.0);
                                    text(ui, cx, "height", 400, true, 50.0);
                                    number(ui, cx, "ch", &mut w.cell_h, 60.0);
                                });
                            }
                            if w.cut == Cut::Auto {
                                ui::gap(ui, 6.0);
                                ui.horizontal(|ui| {
                                    text(ui, cx, "Empty rows or columns between sprites", 400, true, 240.0);
                                    number(ui, cx, "gut", &mut w.gutter, 50.0);
                                });
                            }
                            ui::gap(ui, 8.0);
                        }
                        text(ui, cx, "How it comes in", 700, true, rw);
                        ui::gap(ui, 4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            for (id, label) in [("picture", "A picture"), ("animation", "An animation"), ("boards", "Boards"), ("sheet", "A sheet of sprites")] {
                                if choice(ui, cx, "way", label, w.way == id) {
                                    w.way = id.to_string();
                                }
                            }
                        });
                        ui::gap(ui, 4.0);
                        let hint = match w.way.as_str() {
                            "picture" => "The first picture, as a still.",
                            "animation" => "Every frame, one after another, on a layer you can paint on.",
                            "boards" => "Each frame on a board of its own.",
                            _ => "A board for each sprite, each with its own clip.",
                        };
                        text(ui, cx, hint, 400, true, rw);
                        if w.way == "sheet" {
                            ui::gap(ui, 6.0);
                            let mut rows = w.rows;
                            ui::tick(ui, cx, Id::unique("import-rows"), &mut rows, "A sprite for each row", 400, cx.pal.text, cx.look.metrics().fs);
                            w.rows = rows;
                        }
                        ui::gap(ui, 8.0);
                        let mut pl = w.palette;
                        ui::tick(ui, cx, Id::unique("import-palette"), &mut pl, "Put the picture's colours in the palette", 400, cx.pal.text, cx.look.metrics().fs);
                        w.palette = pl;
                        if !w.into {
                            ui::gap(ui, 8.0);
                            ui.horizontal(|ui| {
                                text(ui, cx, "Frames a second", 400, true, 110.0);
                                number(ui, cx, "fps", &mut w.fps, 60.0);
                            });
                        }
                        if !notes.is_empty() {
                            ui::gap(ui, 8.0);
                            bullets(ui, cx, &notes, rw);
                        }
                    });
                });
            });
        });
        ui::line(ui, cx.pal, width);
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.set_width(inner);
            ui.horizontal(|ui| {
                let summary = if frames == 0 { "No cells to cut with these settings.".to_string() } else { format!("{} of {} x {}.", fl_import::common::plural_n(frames, "frame"), size.0, size.1) };
                ui::words(ui, &summary, 400, cx.look.metrics().fs, if frames == 0 { cx.pal.danger } else { cx.pal.muted }, cx.look, (inner - 260.0).max(120.0));
                ui::right_aligned(ui, ui.available_width(), cx.look.metrics().control_h, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if frames > 0 && ui::io_btn(ui, cx, Id::unique("picture-go"), if w.into { "Add it" } else { "Open it" }, true, true) {
                        out = PictureOut::Go;
                    }
                    if ui::io_btn(ui, cx, Id::unique("picture-cancel"), "Cancel", false, false) {
                        out = PictureOut::Close;
                    }
                });
            });
        });
    });
    let _ = font;
    out
}

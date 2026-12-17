//! What the timelapse puts on screen: the red badge that shows the whole time it records (`Badge.tsx`), and the "Make a timelapse video"
//! window (`TimelapseDialog.tsx`): how long, what kind of file, then the same progress window as any other export.

use super::{video, Cmd, Status, Timelapse};
use crate::app::ask::{Kind as AskKind, ToastOpts};
use crate::app::export::dialog::progress;
use crate::app::files::ui as fui;
use crate::app::prefs::widgets::{cr, Cx};
use crate::app::shell::Shell;
use egui::{vec2, Area, Context, Id, Key, Modifiers, Order, Sense, Stroke};
use fl_export::run::Progress;
use fl_export::timelapse::{clock, fps_for, speed_up, timing, words, Kind, DEFAULT_LENGTH, FORMATS, LENGTHS};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

const W: f32 = 480.0;
const PAD: f32 = 20.0;

struct Run {
    rx: Receiver<Result<(), video::Stop>>,
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    target: PathBuf,
}

enum Stage {
    Form,
    /// "Where to?" is open on a thread of its own, so the window keeps turning.
    Asking(Receiver<Option<PathBuf>>),
    Running(Run),
}

pub struct Window {
    kind: Kind,
    length: usize,
    stage: Stage,
    problem: Option<String>,
    quill: crate::app::files::quill::Quill,
}

impl Window {
    pub fn new() -> Window {
        let length = LENGTHS.iter().position(|l| l.id == DEFAULT_LENGTH).unwrap_or(0);
        Window { kind: Kind::Mp4, length, stage: Stage::Form, problem: None, quill: Default::default() }
    }
}

// ---------------------------------------------------------------- the badge

/// Pause (or Carry on) and Stop, from the badge.
fn badge(t: &Timelapse, ctx: &Context, cx: &mut Cx) -> Option<Cmd> {
    if t.status == Status::Off {
        return None;
    }
    let paused = t.status == Status::Paused;
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let secs = (super::now_ms() - t.started_at) / 1000.0;
    let n = t.kept.len();
    let label = if paused { "Timelapse paused" } else { "Recording a timelapse" };
    let small = format!("{} \u{b7} {n} {}", clock(secs), if n == 1 { "picture" } else { "pictures" });
    let mut out = None;
    Area::new(Id::unique("timelapse-badge")).order(Order::Foreground).anchor(egui::Align2::LEFT_BOTTOM, vec2(14.0, -42.0)).show(ctx, |ui| {
        let frame = egui::Frame::new().fill(pal.panel).stroke(Stroke::new(2.0, if paused { pal.line } else { pal.danger })).corner_radius(cr(30.0)).shadow(pal.shadow.egui()).inner_margin(egui::Margin { left: 12, right: 8, top: 6, bottom: 6 });
        frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                // A slow pulse while it records; still when paused.
                let pulse = if paused { 1.0 } else { 0.675 + 0.325 * ((ctx.input(|i| i.time) * std::f64::consts::TAU / 1.6).cos() as f32) };
                ui.painter().circle_filled(dot.center(), 5.0, fui::dim(if paused { pal.muted } else { pal.danger }, pulse));
                ui.add_space(2.0);
                let g = ui.painter().layout_no_wrap(label.to_string(), crate::app::shell::theme::font(look, 700, m.fs), pal.text);
                let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                ui.painter().galley(r.min, g, egui::Color32::PLACEHOLDER);
                let g = ui.painter().layout_no_wrap(small.clone(), crate::app::shell::theme::font(look, 600, m.fs_small), pal.muted);
                let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                ui.painter().galley(r.min, g, egui::Color32::PLACEHOLDER);
                if fui::io_btn(ui, cx, Id::unique("timelapse-pause"), if paused { "Carry on" } else { "Pause" }, false, false) {
                    out = Some(Cmd::Pause);
                }
                if fui::io_btn(ui, cx, Id::unique("timelapse-stop"), "Stop", false, false) {
                    out = Some(Cmd::Stop(None));
                }
            });
        });
    });
    if t.status == Status::Recording {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    out
}

// ---------------------------------------------------------------- the window

fn radio(ui: &mut egui::Ui, cx: &Cx, id: Id, on: bool, label: &str, detail: Option<&str>, w: f32) -> bool {
    let (pal, look) = (cx.pal, cx.look);
    let m = look.metrics();
    let start = ui.cursor().min;
    let inner = w - 26.0;
    let g = fui::measure(ui, label, 600, m.fs, look, inner);
    let dg = detail.map(|d| fui::measure(ui, d, 400, m.fs_small, look, inner));
    let h = g.size().y + dg.as_ref().map_or(0.0, |d| d.size().y + 2.0) + 4.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let resp = ui.interact(r, id, Sense::click());
    let c = egui::pos2(start.x + 8.0, start.y + 2.0 + g.size().y / 2.0);
    ui.painter().circle_stroke(c, 7.0, Stroke::new(2.0, if on { pal.chosen_bg } else { pal.line }));
    if on {
        ui.painter().circle_filled(c, 3.5, pal.chosen_bg);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let mut at = egui::pos2(start.x + 26.0, start.y + 2.0);
    let gh = g.size().y;
    let name = ui.painter().layout(label.to_string(), crate::app::shell::theme::font(look, 600, m.fs), pal.text, inner);
    ui.painter().galley(at, name, egui::Color32::PLACEHOLDER);
    if let (Some(d), Some(t)) = (dg, detail) {
        at.y += gh + 2.0;
        let _ = d;
        let galley = ui.painter().layout(t.to_string(), crate::app::shell::theme::font(look, 400, m.fs_small), pal.muted, inner);
        ui.painter().galley(at, galley, egui::Color32::PLACEHOLDER);
    }
    resp.clicked()
}

/// The window's own feet and form. Returns what to do.
enum Do {
    Nothing,
    Close,
    Clear,
    Make,
    Start,
}

fn form(t: &Timelapse, w: &mut Window, ctx: &Context, cx: &mut Cx, pictures: &[fl_export::timelapse::Kept], busy: bool) -> Do {
    let mut out = Do::Nothing;
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let n = pictures.len();
    let empty = n == 0;
    fui::raise(ctx, "timelapse");
    let inner = W - 2.0 * PAD;
    fui::window(ctx, cx, "timelapse", W, false, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 16, bottom: 4 }).show(ui, |ui| {
            ui.set_width(inner);
            fui::words(ui, "Make a timelapse video", 800, 18.0, pal.text, look, inner);
        });
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 10, bottom: 12 }).show(ui, |ui| {
            ui.set_width(inner);
            if empty {
                fui::words(ui, "There is nothing recorded yet. Start recording, draw for a while, and the pictures are kept here until you make the video.", 400, m.fs, pal.text, look, inner);
                fui::gap(ui, 8.0);
                fui::words(ui, "A red badge shows in the corner the whole time it records.", 400, m.fs, pal.muted, look, inner);
                return;
            }
            let drew_for = if n > 1 { (pictures[n - 1].at - pictures[0].at) / 1000.0 } else { 0.0 };
            let sum = format!("{n} {} {}{}", if n == 1 { "picture" } else { "pictures" }, if drew_for >= 1.0 { format!("from about {} of drawing", words(drew_for)) } else { "so far".into() }, if t.status != Status::Off { ", and it is still recording." } else { "." });
            fui::words(ui, &sum, 700, m.fs, pal.text, look, inner);
            fui::gap(ui, 12.0);
            fui::words(ui, "How long should the video be?", 800, m.fs, pal.text, look, inner);
            fui::gap(ui, 6.0);
            for (i, l) in LENGTHS.iter().enumerate() {
                if radio(ui, cx, Id::unique(("timelapse-length", l.id)), w.length == i, l.label, None, inner) && !busy {
                    w.length = i;
                }
                fui::gap(ui, 2.0);
            }
            let tm = timing(n, LENGTHS[w.length].seconds, fps_for(w.kind));
            let faster = speed_up(drew_for, tm.seconds);
            let mut note = String::new();
            if !tm.indices.is_empty() {
                note = format!("Comes out {} long", words(tm.seconds));
                note += &if drew_for >= 1.0 {
                    if faster >= 2.0 { format!(", about {} times faster than you drew it (the time-lapse speed-up).", faster.round()) } else { ", about as fast as you drew it.".into() }
                } else {
                    ".".into()
                };
            }
            fui::words(ui, &note, 400, m.fs_small, pal.muted, look, inner);
            fui::gap(ui, 12.0);
            fui::words(ui, "What kind of file?", 800, m.fs, pal.text, look, inner);
            fui::gap(ui, 6.0);
            for (k, label, detail) in FORMATS {
                if radio(ui, cx, Id::unique(("timelapse-format", k.id())), w.kind == *k, label, Some(detail), inner) && !busy {
                    w.kind = *k;
                }
                fui::gap(ui, 4.0);
            }
            if let Some(p) = &w.problem {
                fui::gap(ui, 6.0);
                fui::words(ui, p, 700, m.fs, pal.danger, look, inner);
            }
        });
        fui::line(ui, &pal, W);
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.set_width(inner);
            ui.horizontal(|ui| {
                if !empty && fui::io_btn(ui, cx, Id::unique("timelapse-clear"), "Throw the pictures away", false, false) {
                    out = Do::Clear;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if empty {
                        if fui::io_btn(ui, cx, Id::unique("timelapse-start"), "Start recording", true, true) {
                            out = Do::Start;
                        }
                        if fui::io_btn(ui, cx, Id::unique("timelapse-not-now"), "Not now", false, false) {
                            out = Do::Close;
                        }
                    } else {
                        if fui::io_btn(ui, cx, Id::unique("timelapse-make"), "Make the video", true, true) {
                            out = Do::Make;
                        }
                        if fui::io_btn(ui, cx, Id::unique("timelapse-close"), "Close", false, false) {
                            out = Do::Close;
                        }
                    }
                });
            });
        });
    });
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out = Do::Close;
    }
    out
}

pub fn show(t: &mut Timelapse, ctx: &Context, shell: &mut Shell) {
    let pal = shell.palette().clone();
    let look = shell.look();
    if let Some(c) = {
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        badge(t, ctx, &mut cx)
    } {
        t.shared.cmds.borrow_mut().push(c);
    }
    let Some(mut w) = t.window.take() else { return };
    let pictures = t.pictures();
    match std::mem::replace(&mut w.stage, Stage::Form) {
        Stage::Form => {
            let action = {
                let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
                form(t, &mut w, ctx, &mut cx, &pictures, false)
            };
            match action {
                Do::Nothing => t.window = Some(w),
                Do::Close => {}
                Do::Clear => {
                    if t.status == Status::Off {
                        t.clear_all();
                    }
                }
                Do::Start => t.shared.cmds.borrow_mut().push(Cmd::Toggle),
                Do::Make => {
                    w.problem = None;
                    let (tx, rx) = channel();
                    let (kind, ctx2) = (w.kind, ctx.clone());
                    // Saved since the recording began: it goes by its file's name now.
                    let (id, now) = t.doc_now();
                    let name = if t.doc_name.is_empty() || id == t.doc_id { now } else { t.doc_name.clone() };
                    let file = format!("{}.{}", fl_export::plan::file_safe(&format!("{name} timelapse"), "Drawing timelapse"), kind.id());
                    let dir = shell_dir();
                    std::thread::Builder::new()
                        .name("timelapse-where".into())
                        .spawn(move || {
                            let target = match std::env::var_os("FRAMELING_AUTOMATION_DIR") {
                                Some(d) => {
                                    let d = PathBuf::from(d);
                                    let _ = std::fs::create_dir_all(&d);
                                    Some(d.join(&file))
                                }
                                None => {
                                    let ext = kind.id().to_string();
                                    let mut dlg = crate::app::files::picker::Picker::new().set_title("Save the timelapse").set_file_name(file.clone()).add_filter(match kind { Kind::Mp4 => "MP4 video", Kind::Webm => "WebM video", Kind::Gif => "GIF picture" }, &[ext.as_str()]);
                                    if let Some(d) = dir {
                                        dlg = dlg.set_directory(d);
                                    }
                                    dlg.save_file().map(|p| if p.extension().is_none() { p.with_extension(&ext) } else { p })
                                }
                            };
                            let _ = tx.send(target);
                            ctx2.request_repaint();
                        })
                        .expect("a thread to ask on");
                    w.stage = Stage::Asking(rx);
                    t.window = Some(w);
                }
            }
        }
        Stage::Asking(rx) => {
            {
                let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
                form(t, &mut w, ctx, &mut cx, &pictures, true);
            }
            match rx.try_recv() {
                Ok(Some(target)) => {
                    let progress = Arc::new(Mutex::new(Progress { done: 0, total: 1, label: "Starting".into() }));
                    let cancel = Arc::new(AtomicBool::new(false));
                    let (tx, rx2) = channel();
                    let req = video::Request { kind: w.kind, seconds: LENGTHS[w.length].seconds, pictures, target: target.clone() };
                    let (p2, c2, ctx2) = (progress.clone(), cancel.clone(), ctx.clone());
                    std::thread::Builder::new()
                        .name("timelapse-video".into())
                        .spawn(move || {
                            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| video::make(&req, &p2, &c2, &ctx2))).unwrap_or_else(|_| Err(video::Stop::Problem("Something went wrong while making the video, so nothing was saved. Please try again.".into())));
                            let _ = tx.send(r);
                            ctx2.request_repaint();
                        })
                        .expect("a thread to make the video on");
                    w.stage = Stage::Running(Run { rx: rx2, progress, cancel, target });
                    t.window = Some(w);
                }
                Ok(None) | Err(TryRecvError::Disconnected) => t.window = Some(w),
                Err(TryRecvError::Empty) => {
                    w.stage = Stage::Asking(rx);
                    t.window = Some(w);
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        Stage::Running(run) => {
            let p = run.progress.lock().unwrap().clone();
            w.quill.ensure(ctx);
            let stop = {
                let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
                progress(ctx, &mut cx, "Making the timelapse video", p.done, p.total, &p.label, &format!("{} pictures", pictures.len()), Some(&w.quill))
            };
            if stop {
                run.cancel.store(true, Ordering::Relaxed);
            }
            match run.rx.try_recv() {
                Ok(Ok(())) => {
                    let target = run.target.clone();
                    t.exported(shell, target);
                }
                Ok(Err(video::Stop::Cancelled)) => t.window = Some(w),
                Ok(Err(video::Stop::Problem(p))) => {
                    w.problem = Some(p);
                    t.window = Some(w);
                }
                Err(TryRecvError::Empty) => {
                    w.stage = Stage::Running(run);
                    t.window = Some(w);
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                Err(TryRecvError::Disconnected) => {
                    shell.asks.toast("The video could not be made.", ToastOpts { kind: Some(AskKind::Warn), ..Default::default() });
                }
            }
        }
    }
}

/// Where the Save question starts: the folder of the last export, when there is one.
fn shell_dir() -> Option<PathBuf> {
    Some(crate::app::export::job::Saved::load().dir())
}

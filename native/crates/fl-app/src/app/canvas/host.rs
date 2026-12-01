//! A window with only the canvas in it: opens a file from the command line, from the Open dialog or dropped on it, and shows it. This
//! is what runs until the rest of the app's parts (the dock, the timeline, the tools) are in; they will take the canvas's place in
//! this file, not change the canvas.

use super::args::Args;
use super::load::{Opened, Opening};
use super::CanvasView;
use super::commands::Act;
use fl_doc::owners::Owners;
use fl_doc::registry::Registry;
use fl_doc::store::{Store, UiPatch};
use serde_json::json;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use crate::app::shell::prefs::{ModePref, Prefs};
use crate::app::shell::Shell;
use crate::app::shell::commands::Handler;
use crate::app::timeline::{Env as TimelineEnv, TimelinePanel};

/// A page with nothing on it, for before a file is opened.
pub fn blank_doc() -> serde_json::Value {
    json!({
        "format": "frameling", "version": 5, "id": "d_blank", "name": "Untitled", "width": 1280, "height": 720, "fps": 12, "length": 24,
        "background": "#ffffff", "layers": [], "drawings": {}, "clips": [], "markers": [], "swatches": []
    })
}

/// Where a screenshot run has got to.
struct Shot {
    path: PathBuf,
    /// Frames drawn with the picture settled, so the card has really finished before it is taken.
    settled: u32,
    asked: bool,
}

pub struct CanvasApp {
    /// Shared with the shell's command handlers, which ask it whether a command is on or ticked. Never borrowed across a frame.
    pub store: Rc<RefCell<Store>>,
    pub shell: Shell,
    pub canvas: CanvasView,
    /// The timeline strip under the canvas (until the dock takes it over).
    pub timeline: TimelinePanel,
    pub registry: Registry,
    opening: Option<Opening>,
    /// What to tell the person about the file (opening it, or why it would not open).
    status: Option<String>,
    args: Args,
    shot: Option<Shot>,
    started: Option<f64>,
    pending_args: bool,
    scrub: Scrub,
    perf: Perf,
}

/// A scrub along the timeline for the pictures of a clip.
#[derive(Default)]
struct Scrub {
    step: usize,
    settle: u32,
    asked: bool,
    saved: Arc<AtomicUsize>,
}

/// What a performance run has measured.
#[derive(Default)]
struct Perf {
    frames: u32,
    worst: f64,
    total: f64,
    over20: u32,
    done: bool,
}

impl CanvasApp {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Args) -> CanvasApp {
        let registry = Registry::new(Owners::new());
        let canvas = CanvasView::new();
        canvas.register(&registry);
        let store = Rc::new(RefCell::new(Store::new(blank_doc())));
        // A picture can ask for a theme without touching the person's settings file.
        let mut shell = match args.theme.as_deref() {
            Some(t) => Shell::with_prefs(&cc.egui_ctx, Prefs { theme: if t == "light" { ModePref::Light } else { ModePref::Dark }, ..Prefs::default() }, false),
            None => Shell::new(&cc.egui_ctx),
        };
        // For pictures of the shell: a few commands that work, beside the greyed ones.
        if let Some(v) = std::env::var_os("FRAMELING_SHELL_DEMO") {
            shell.register_demo(v == "all", |id| log::info!("ran {id}"));
        }
        hand_over(&registry, &mut shell, &store);
        let timeline = TimelinePanel::new();
        timeline.register(&mut shell.commands);
        let mut app = CanvasApp { store, shell, canvas, timeline, registry, opening: None, status: None, shot: args.shot.clone().map(|path| Shot { path, settled: 0, asked: false }), args: args.clone(), started: None, pending_args: true, scrub: Scrub::default(), perf: Perf::default() };
        app.timeline.clean = args.clean;
        app.canvas.stats_visible = args.stats;
        if args.perf {
            let doc = super::perf_doc::perf_doc(600, 40);
            app.store.borrow_mut().load(doc, Default::default(), Some("perf-600x40.frameling".into()), None);
        }
        if let Some(path) = args.path.clone() {
            app.open(path, &cc.egui_ctx);
        }
        app
    }

    /// Reads a file on a worker.
    pub fn open(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.status = Some(format!("Opening {}...", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        let ctx = ctx.clone();
        self.opening = Some(Opening::file(path, move || ctx.request_repaint()));
    }

    fn open_dialog(&mut self, ctx: &egui::Context) {
        if self.opening.is_some() {
            return;
        }
        let start = self.store.borrow().ui().file_path.as_ref().and_then(|p| std::path::Path::new(p).parent().map(PathBuf::from));
        let ctx = ctx.clone();
        self.opening = Some(Opening::dialog(start, move || ctx.request_repaint()));
    }

    fn take_opened(&mut self) {
        let Some(o) = self.opening.as_ref().and_then(Opening::poll) else { return };
        self.opening = None;
        match o {
            Opened::File { path, loaded, ms } => {
                let l = *loaded;
                self.store.borrow_mut().load(l.doc, l.blobs, Some(path.to_string_lossy().into_owned()), l.history);
                self.status = None;
                if self.shot.is_none() {
                    self.canvas.hint(format!("Opened {} in {:.0} ms", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), ms));
                }
                self.pending_args = true;
            }
            Opened::Failed { message, .. } => self.status = Some(message),
            Opened::Cancelled => self.status = None,
        }
    }

    /// The command line's own wishes for the view (the screenshot run), once a file is in.
    fn apply_args(&mut self, ctx: &egui::Context) {
        if !self.pending_args || self.opening.is_some() {
            return;
        }
        self.pending_args = false;
        let a = self.args.clone();
        let length = self.store.borrow().doc().get("length").and_then(serde_json::Value::as_f64).unwrap_or(1.0);
        if let Some(f) = a.frame {
            self.store.borrow_mut().set_ui(UiPatch { frame: Some((f - 1.0).clamp(0.0, length - 1.0)), ..Default::default() });
        }
        if a.onion {
            self.store.borrow_mut().set_ui_with(|ui| ui.onion.enabled = true);
        }
        if a.flip {
            self.canvas.run(Act::Flip);
        }
        if let Some(t) = a.turn {
            self.canvas.turn_to(&mut self.store.borrow_mut(), t);
        }
        if let Some(z) = a.zoom {
            self.canvas.zoom_to_at_open(&mut self.store.borrow_mut(), z);
        }
        if a.timeline_fit {
            self.timeline.zoom_fit(length);
        }
        if a.open_all {
            let ids: Vec<String> = fl_doc::jv::list(self.store.borrow().doc(), "layers").iter().filter_map(|l| fl_doc::jv::s(l, "id").map(str::to_string)).collect();
            for id in ids {
                self.timeline.tl.toggle_open(&id, Some(true));
            }
        }
        if a.play_ms.is_some() {
            self.store.borrow_mut().set_ui(UiPatch { playing: Some(true), ..Default::default() });
        }
        if let Some(p) = &a.prefs {
            match p.split_once(':') {
                Some((page, words)) => self.shell.open_prefs(page, Some(words)),
                None => self.shell.open_prefs(p, None),
            }
            // A picture run has no window manager to hand the window the keyboard, which the search box wants.
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    /// The timeline along the bottom, shown once a file is open. The dock will hold it instead.
    fn timeline_strip(&mut self, ui: &mut egui::Ui) {
        if self.store.borrow().ui().file_path.is_none() {
            return;
        }
        let pal = self.shell.palette().clone();
        let look = self.shell.look();
        let mut requests = Vec::new();
        let height = self.args.timeline_h.unwrap_or(300.0);
        egui::Panel::bottom("timeline").resizable(true).default_size(height).size_range(110.0..=640.0).frame(egui::Frame::NONE).show(ui, |ui| {
            let mut env = TimelineEnv { pal: &pal, look, icons: self.shell.icons_mut(), requests: &mut requests };
            self.timeline.ui(ui, &mut self.store.borrow_mut(), &mut env);
        });
        for id in requests {
            self.shell.request(&id);
        }
    }

    /// A scrub of the playhead from the first frame to the last, a picture at each step (for a clip of the timeline in use).
    fn scrub_shots(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.args.scrub_dir.clone() else { return };
        if self.opening.is_some() || self.pending_args || self.canvas.stats.drawn == 0 {
            return;
        }
        let steps = self.args.scrub_steps.unwrap_or(60).max(2);
        let saved = self.scrub.saved.load(Ordering::SeqCst);
        if saved >= steps {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        ctx.request_repaint();
        if !self.scrub.asked {
            let length = fl_doc::jv::f(self.store.borrow().doc(), "length");
            // Out along the timeline and back again.
            let t = self.scrub.step as f64 / (steps as f64 - 1.0);
            let fr = ((if t < 0.5 { t * 2.0 } else { 2.0 - 2.0 * t }) * (length - 1.0)).round();
            self.store.borrow_mut().set_ui(UiPatch { frame: Some(fr), playing: Some(false), ..Default::default() });
            self.scrub.settle += 1;
            if self.scrub.settle >= if self.scrub.step == 0 { 10 } else { 4 } {
                self.scrub.asked = true;
                self.scrub.settle = 0;
                let (saved, done) = (self.scrub.saved.clone(), ctx.clone());
                let path = dir.join(format!("{:04}.png", self.scrub.step));
                let _ = std::fs::create_dir_all(&dir);
                ctx.request_screenshot(move |image| {
                    if let Err(e) = save_png(&path, &image) {
                        eprintln!("could not write {}: {e}", path.display());
                    }
                    saved.fetch_add(1, Ordering::SeqCst);
                    done.request_repaint();
                });
            }
        } else if saved > self.scrub.step {
            self.scrub.step += 1;
            self.scrub.asked = false;
        }
    }

    /// Scrubs the made-up drawing from end to end, one frame per screen frame, and says how long the frames took.
    fn perf_run(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if !self.args.perf || self.perf.done || self.opening.is_some() {
            return;
        }
        ctx.request_repaint();
        let length = fl_doc::jv::f(self.store.borrow().doc(), "length");
        if self.perf.frames > 20 {
            if let Some(cpu) = frame.info().cpu_usage {
                let ms = cpu as f64 * 1000.0;
                self.perf.worst = self.perf.worst.max(ms);
                self.perf.total += ms;
                if ms > 20.0 {
                    self.perf.over20 += 1;
                }
            }
        }
        let n = self.perf.frames.saturating_sub(20) as f64;
        self.perf.frames += 1;
        let at = (n % length).floor();
        self.store.borrow_mut().set_ui(UiPatch { frame: Some(at), playing: Some(false), ..Default::default() });
        if n >= length * 2.0 {
            self.perf.done = true;
            let s = self.timeline.stats;
            let scrubbed = (self.perf.frames - 20) as f64;
            eprintln!("perf: {scrubbed} frames scrubbed over 600 frames x 40 layers: whole frame mean {:.2} ms, worst {:.2} ms, {} over 20 ms; timeline alone worst {:.2} ms; working out the whole drawing once took {:.1} ms ({} time(s))", self.perf.total / scrubbed, self.perf.worst, self.perf.over20, s.worst_ms, s.rebuild_ms, s.rebuilds);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn shoot(&mut self, ctx: &egui::Context) {
        let Some(shot) = self.shot.as_mut() else { return };
        let now = ctx.input(|i| i.time);
        let started = *self.started.get_or_insert(now);
        // Playing for a while first, if asked.
        if let Some(ms) = self.args.play_ms {
            if self.store.borrow().ui().playing && (now - started) * 1000.0 < ms {
                return;
            }
            self.store.borrow_mut().set_ui(UiPatch { playing: Some(false), ..Default::default() });
        }
        if self.opening.is_some() || self.pending_args || self.canvas.stats.drawn == 0 {
            return;
        }
        shot.settled += 1;
        if shot.settled == 8 && !shot.asked {
            shot.asked = true;
            let store = self.store.borrow();
            let ui = store.ui();
            let adapter = format!("{} (first picture after {:.0} ms, zoom {}, pan {}, {}, frame {}, turn {} flip {})", self.canvas.adapter().unwrap_or("?"), self.canvas.stats.first_ms, ui.zoom, ui.pan_x, ui.pan_y, ui.frame + 1.0, self.canvas.turn.angle, self.canvas.turn.flip);
            let (path, done) = (shot.path.clone(), ctx.clone());
            ctx.request_screenshot(move |image| {
                match save_png(&path, &image) {
                    Ok(()) => eprintln!("wrote {} ({}x{}) on {adapter}", path.display(), image.width(), image.height()),
                    Err(e) => eprintln!("could not write {}: {e}", path.display()),
                }
                done.send_viewport_cmd(egui::ViewportCommand::Close);
                done.request_repaint();
            });
        }
        ctx.request_repaint();
    }
}

fn save_png(path: &std::path::Path, image: &egui::ColorImage) -> anyhow::Result<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, image.width() as u32, image.height() as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header()?;
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    w.write_image_data(&bytes)?;
    Ok(())
}

impl eframe::App for CanvasApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.take_opened();
        // A file dropped on the window opens.
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| Some(f.path().to_path_buf()))) {
            self.open(path, &ctx);
        }
        // The shell first: it reads the keys, runs what they and the palette asked for, and lays its theme on egui.
        {
            let store = self.store.borrow();
            self.shell.env.animated = store.doc().get("animated").and_then(serde_json::Value::as_bool).unwrap_or(false);
        }
        self.shell.begin(&ctx);
        // What Preferences holds for the canvas: the wheel, Ctrl, zoom speed, the Space tap and the person's own keys; and the undo length.
        crate::app::prefs::canvas_link::CanvasSettings::read(&self.shell.prefs_win.choices).apply(&mut self.canvas, self.shell.layered_overrides());
        {
            let steps = self.shell.prefs.history_steps;
            let mut store = self.store.borrow_mut();
            if store.history_steps() as f64 != steps {
                store.set_history_steps(steps);
            }
        }
        let p = self.shell.palette();
        let rgb = |c: egui::Color32| [c.r(), c.g(), c.b()];
        self.canvas.colours = super::backdrop::CanvasColours::from_tokens(rgb(p.canvas_bg), rgb(p.raised), rgb(p.text), self.shell.mode() == crate::app::shell::theme::Mode::Dark);
        let (text_col, faint) = (p.text, p.muted);
        self.shell.top_bar(ui);
        let state = frame.wgpu_render_state().cloned();
        self.timeline_strip(ui);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            self.shell.env.pointer_over_canvas = ui.rect_contains_pointer(ui.max_rect());
            self.canvas.show(ui, &mut self.store.borrow_mut(), state.as_ref());
            if let Some(text) = &self.status {
                let at = ui.max_rect().center();
                ui.painter().text(at, egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(18.0), text_col);
            } else if self.store.borrow().ui().file_path.is_none() && self.opening.is_none() {
                let at = ui.max_rect().center_bottom() - egui::vec2(0.0, 28.0);
                ui.painter().text(at, egui::Align2::CENTER_CENTER, "Open a drawing with Ctrl+O, or drop one here", egui::FontId::proportional(15.0), faint);
            }
        });
        self.shell.overlays(&ctx);
        // After the canvas has taken the new document (opening one gives it a straight view of its own).
        self.apply_args(&ctx);
        if std::mem::take(&mut self.canvas.wants_open) {
            self.open_dialog(&ctx);
        }
        self.shoot(&ctx);
        self.scrub_shots(&ctx);
        self.perf_run(&ctx, frame);
    }
}

/// Gives the shell the canvas's commands: the palette, the menus and the keys then run them through the shell's one table, and
/// the canvas's own key reading only sees what the shell left. On, ticked and greyed are asked of the shared store.
fn hand_over(reg: &Registry, shell: &mut Shell, store: &Rc<RefCell<Store>>) {
    for (act, id, ..) in super::commands::TABLE {
        let Some(c) = reg.get_command(id) else { continue };
        let run = c.clone();
        let mut h = Handler::new(move || (run.run)());
        if c.enabled.is_some() {
            let (c, st) = (c.clone(), store.clone());
            h = h.enabled(move || st.try_borrow().map(|s| (c.enabled.as_ref().unwrap())(&s)).unwrap_or(true));
        }
        if c.checked.is_some() {
            let (c, st) = (c.clone(), store.clone());
            h = h.checked(move || st.try_borrow().map(|s| (c.checked.as_ref().unwrap())(&s)).unwrap_or(false));
        }
        if super::commands::repeats(*act) {
            h = h.repeats();
        }
        shell.commands.register(id, h);
    }
}

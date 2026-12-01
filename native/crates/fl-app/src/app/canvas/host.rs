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
use crate::app::shell::Shell;
use crate::app::shell::commands::Handler;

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
    pub registry: Registry,
    opening: Option<Opening>,
    /// What to tell the person about the file (opening it, or why it would not open).
    status: Option<String>,
    args: Args,
    shot: Option<Shot>,
    started: Option<f64>,
    pending_args: bool,
}

impl CanvasApp {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Args) -> CanvasApp {
        let registry = Registry::new(Owners::new());
        let canvas = CanvasView::new();
        canvas.register(&registry);
        let store = Rc::new(RefCell::new(Store::new(blank_doc())));
        let mut shell = Shell::new(&cc.egui_ctx);
        // For pictures of the shell: a few commands that work, beside the greyed ones.
        if let Some(v) = std::env::var_os("FRAMELING_SHELL_DEMO") {
            shell.register_demo(v == "all", |id| log::info!("ran {id}"));
        }
        hand_over(&registry, &mut shell, &store);
        let mut app = CanvasApp { store, shell, canvas, registry, opening: None, status: None, shot: args.shot.clone().map(|path| Shot { path, settled: 0, asked: false }), args: args.clone(), started: None, pending_args: true };
        app.canvas.stats_visible = args.stats;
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

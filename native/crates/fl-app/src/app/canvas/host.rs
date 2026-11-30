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
use std::path::PathBuf;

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
    pub store: Store,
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
        let mut app = CanvasApp { store: Store::new(blank_doc()), canvas, registry, opening: None, status: None, shot: args.shot.clone().map(|path| Shot { path, settled: 0, asked: false }), args: args.clone(), started: None, pending_args: true };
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
        let start = self.store.ui().file_path.as_ref().and_then(|p| std::path::Path::new(p).parent().map(PathBuf::from));
        let ctx = ctx.clone();
        self.opening = Some(Opening::dialog(start, move || ctx.request_repaint()));
    }

    fn take_opened(&mut self) {
        let Some(o) = self.opening.as_ref().and_then(Opening::poll) else { return };
        self.opening = None;
        match o {
            Opened::File { path, loaded, ms } => {
                let l = *loaded;
                self.store.load(l.doc, l.blobs, Some(path.to_string_lossy().into_owned()), l.history);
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
    fn apply_args(&mut self) {
        if !self.pending_args || self.opening.is_some() {
            return;
        }
        self.pending_args = false;
        let a = self.args.clone();
        let length = self.store.doc().get("length").and_then(serde_json::Value::as_f64).unwrap_or(1.0);
        if let Some(f) = a.frame {
            self.store.set_ui(UiPatch { frame: Some((f - 1.0).clamp(0.0, length - 1.0)), ..Default::default() });
        }
        if a.onion {
            self.store.set_ui_with(|ui| ui.onion.enabled = true);
        }
        if a.flip {
            self.canvas.run(Act::Flip);
        }
        if let Some(t) = a.turn {
            self.canvas.turn_to(&mut self.store, t);
        }
        if let Some(z) = a.zoom {
            self.canvas.zoom_to_at_open(&mut self.store, z);
        }
        if a.play_ms.is_some() {
            self.store.set_ui(UiPatch { playing: Some(true), ..Default::default() });
        }
    }

    fn shoot(&mut self, ctx: &egui::Context) {
        let Some(shot) = self.shot.as_mut() else { return };
        let now = ctx.input(|i| i.time);
        let started = *self.started.get_or_insert(now);
        // Playing for a while first, if asked.
        if let Some(ms) = self.args.play_ms {
            if self.store.ui().playing && (now - started) * 1000.0 < ms {
                return;
            }
            self.store.set_ui(UiPatch { playing: Some(false), ..Default::default() });
        }
        if self.opening.is_some() || self.pending_args || self.canvas.stats.drawn == 0 {
            return;
        }
        shot.settled += 1;
        if shot.settled == 8 && !shot.asked {
            shot.asked = true;
            let ui = self.store.ui();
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
        let state = frame.wgpu_render_state().cloned();
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            self.canvas.show(ui, &mut self.store, state.as_ref());
            if let Some(text) = &self.status {
                let at = ui.max_rect().center();
                ui.painter().text(at, egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(18.0), egui::Color32::from_gray(230));
            } else if self.store.ui().file_path.is_none() && self.opening.is_none() {
                let at = ui.max_rect().center_bottom() - egui::vec2(0.0, 28.0);
                ui.painter().text(at, egui::Align2::CENTER_CENTER, "Open a drawing with Ctrl+O, or drop one here", egui::FontId::proportional(15.0), egui::Color32::from_gray(190));
            }
        });
        // After the canvas has taken the new document (opening one gives it a straight view of its own).
        self.apply_args();
        if std::mem::take(&mut self.canvas.wants_open) {
            self.open_dialog(&ctx);
        }
        self.shoot(&ctx);
    }
}

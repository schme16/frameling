//! File > Export tileset... (`src/tiles/ExportTilesetDialog.tsx`, `commands.ts`): the tiles on one picture, plus a Godot TileSet and level scene,
//! JSON or Tiled files. A small window with the picture as it will be saved, what to put on it, and what else to save; the files themselves are
//! made by `fl_export::tileset`, held to today's. The folder is asked after Export is pressed, and the files are written on a worker thread so
//! the window keeps turning.

use super::dialog::{check, heading, note, number_field};
use super::job::{write_made, Target, Written};
use crate::app::ask::{Action, Kind as AskKind, ToastOpts};
use crate::app::files::disk::write_atomic;
use crate::app::files::saver::show_in_folder;
use crate::app::files::ui::{self, Kind};
use crate::app::prefs::widgets::{cr, Cx};
use crate::app::shell::commands::Handler;
use crate::app::shell::theme::font;
use crate::app::shell::Shell;
use egui::{pos2, vec2, Color32, ColorImage, Context, Id, Key, Modifiers, Rect, Sense, TextureHandle, TextureOptions, Ui};
use fl_doc::jv::{list, s};
use fl_doc::store::Store;
use fl_export::run::{Made, Output};
use fl_export::tileset::{build_atlas, picture_size, tileset_files, tileset_problem, tileset_texture_path, TilesetSettings};
use fl_format::load::Blobs;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

const W: f32 = 540.0;
const PAD: f32 = 20.0;

/// What is kept between runs (`frameling.export.tileset` in today's local storage): the choices and the folder they went to.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Saved {
    pub settings: TilesetSettings,
    pub last_dir: Option<String>,
    #[serde(skip)]
    file: Option<PathBuf>,
}

impl Saved {
    pub fn load() -> Saved {
        Saved::load_from(crate::app::shell::prefs::config_dir().map(|d| d.join("export-tileset.json")))
    }

    pub fn load_from(file: Option<PathBuf>) -> Saved {
        let mut s: Saved = file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        s.file = file;
        s
    }

    pub fn save(&self) {
        let Some(p) = &self.file else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = write_atomic(p, &serde_json::to_vec_pretty(self).unwrap_or_default());
    }

    fn dir(&self) -> PathBuf {
        self.last_dir.as_ref().map(PathBuf::from).filter(|d| d.is_dir()).or_else(|| std::env::var_os("HOME").map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("."))
    }
}

/// The picture as it will be saved, kept as a texture until a choice that changes it.
struct Preview {
    key: (i64, i64, i64, i64),
    size: (u32, u32),
    tex: TextureHandle,
}

/// The window and what it is holding.
struct Win {
    doc: Rc<Value>,
    blobs: Blobs,
    frame: f64,
    st: TilesetSettings,
    columns: String,
    padding: String,
    extrude: String,
    preview: Option<Preview>,
    error: Option<String>,
}

impl Win {
    fn new(doc: Value, blobs: Blobs, frame: f64, st: TilesetSettings) -> Win {
        Win { columns: st.columns.to_string(), padding: st.padding.to_string(), extrude: st.extrude.to_string(), doc: Rc::new(doc), blobs, frame, st, preview: None, error: None }
    }
}

enum Stage {
    Idle,
    Dialog(Box<Win>),
    /// The folder is being asked for, and then the files are written, off the window's thread.
    Working { rx: Receiver<Result<Option<(Written, usize)>, String>>, win: Box<Win> },
}

enum Out {
    Open,
    Close,
    Export,
    Help,
}

#[derive(Default)]
struct Shared {
    open: Cell<bool>,
}

pub struct TilesetExport {
    shared: Rc<Shared>,
    store: Rc<RefCell<Store>>,
    stage: Stage,
    saved: Saved,
    ctx: Context,
    /// Frames to wait before a picture's window opens (so the drawing named on the command line is in).
    demo_wait: u32,
}

impl TilesetExport {
    pub fn new(ctx: &Context, store: Rc<RefCell<Store>>) -> TilesetExport {
        TilesetExport { shared: Rc::new(Shared::default()), store, stage: Stage::Idle, saved: Saved::load(), ctx: ctx.clone(), demo_wait: 0 }
    }

    /// The command: File > Export tileset... It is on once there is a tile.
    pub fn register(&self, shell: &mut Shell) {
        let (shared, store) = (self.shared.clone(), self.store.clone());
        let handler = Handler::new(move || shared.open.set(true)).enabled(move || store.try_borrow().map(|s| has_tiles(&s)).unwrap_or(true));
        shell.commands.register("tiles.export", handler);
    }

    /// For pictures of the window (`--show exporttileset`).
    pub fn show_named(&mut self) {
        self.demo_wait = 20;
        self.shared.open.set(true);
    }

    fn open(&mut self) {
        if !matches!(self.stage, Stage::Idle) {
            return;
        }
        let Ok(st) = self.store.try_borrow() else { return };
        // The whole drawing, with a tile that is open on the canvas put back in it.
        let (mut doc, blobs, frame) = (st.root_doc().into_owned(), st.blobs.clone(), st.ui().frame);
        crate::app::files::names::name_after_file(&mut doc, st.ui().file_path.as_deref());
        drop(st);
        self.stage = Stage::Dialog(Box::new(Win::new(doc, blobs, frame, self.saved.settings.clone())));
    }

    /// Once a frame: opens the window when asked, draws it, and moves on when the person has answered.
    pub fn show(&mut self, ctx: &Context, shell: &mut Shell) {
        if self.demo_wait > 0 {
            self.demo_wait -= 1;
            ctx.request_repaint();
            return;
        }
        if self.shared.open.take() {
            self.open();
        }
        let (pal, look) = (shell.palette().clone(), shell.look());
        match std::mem::replace(&mut self.stage, Stage::Idle) {
            Stage::Idle => {}
            Stage::Dialog(mut win) => {
                let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
                match dialog(ctx, &mut cx, &mut win, true) {
                    Out::Open => self.stage = Stage::Dialog(win),
                    Out::Close => {}
                    Out::Help => {
                        crate::app::help::ask(ctx, "export-tileset", None);
                        self.stage = Stage::Dialog(win);
                    }
                    Out::Export => self.go(win),
                }
            }
            Stage::Working { rx, mut win } => match rx.try_recv() {
                Ok(Ok(Some((w, tiles)))) => {
                    self.saved.settings = win.st.clone();
                    self.saved.last_dir = w.shown.parent().map(|p| p.to_string_lossy().into_owned());
                    self.saved.save();
                    let name = w.shown.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let more = if w.paths.len() > 1 { format!(" and {} more", w.paths.len() - 1) } else { String::new() };
                    let shown = w.shown.clone();
                    log::info!("exported a tileset of {tiles} tiles to {} ({} files, {} bytes)", shown.display(), w.paths.len(), w.bytes);
                    shell.asks.toast(&format!("Exported {name}{more}."), ToastOpts { kind: Some(AskKind::Success), action: Some(Action::new("Show in folder", move || show_in_folder(&shown))), duration_ms: Some(9000), ..Default::default() });
                }
                // Cancelled, or said no to replacing files: back to the window as it was.
                Ok(Ok(None)) => self.stage = Stage::Dialog(win),
                Ok(Err(e)) => {
                    win.error = Some(e);
                    self.stage = Stage::Dialog(win);
                }
                Err(TryRecvError::Empty) => {
                    self.stage = Stage::Working { rx, win };
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                Err(TryRecvError::Disconnected) => {
                    win.error = Some("Something went wrong while exporting, so nothing was saved. Please try again.".into());
                    self.stage = Stage::Dialog(win);
                }
            },
        }
    }

    /// Asks where to put it, then makes the files and writes them, on a thread of their own.
    fn go(&mut self, win: Box<Win>) {
        let (tx, rx) = channel();
        let (doc, blobs, st, frame, start) = (win.doc.clone(), win.blobs.clone(), win.st.clone(), win.frame, self.saved.dir());
        // The worker needs its own copy of the drawing: an `Rc` stays here.
        let doc_owned: Value = (*doc).clone();
        let ctx = self.ctx.clone();
        std::thread::Builder::new()
            .name("export-tileset".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make_and_write(&doc_owned, &blobs, &st, frame, &start)))
                    .unwrap_or_else(|_| Err("Something went wrong while exporting, so nothing was saved. Please try again.".into()));
                let _ = tx.send(result);
                ctx.request_repaint();
            })
            .expect("a thread to export on");
        self.stage = Stage::Working { rx, win };
        self.ctx.request_repaint();
    }
}

fn has_tiles(st: &Store) -> bool {
    st.root_doc().get("tileset").is_some_and(|t| !list(t, "tiles").is_empty())
}

/// Asks for the folder (`FRAMELING_AUTOMATION_DIR` answers for a harness), makes the files and writes them. Ok(None) when the person said no.
fn make_and_write(doc: &Value, blobs: &Blobs, st: &TilesetSettings, frame: f64, start: &std::path::Path) -> Result<Option<(Written, usize)>, String> {
    let automated = std::env::var_os("FRAMELING_AUTOMATION_DIR").map(PathBuf::from);
    let dir = match &automated {
        Some(d) => {
            let _ = std::fs::create_dir_all(d);
            d.clone()
        }
        None => {
            let name = s(doc, "name").filter(|n| !n.is_empty()).unwrap_or("tileset");
            let Some(d) = crate::app::files::picker::Picker::new().set_title("Choose a folder for your tileset").set_directory(start).set_file_name(format!("{name} tileset")).pick_folder() else { return Ok(None) };
            d
        }
    };
    let files = tileset_files(doc, blobs, st, frame)?;
    let main = files.first().map(|f| f.0.clone()).unwrap_or_default();
    let tiles = doc.get("tileset").map_or(0, |t| list(t, "tiles").len());
    let made = Made { output: Output::Files { folder: String::new(), files, main }, notes: Vec::new() };
    let asked = automated.is_none();
    let replace = |there: &[String]| !asked || super::confirm_replace(there);
    Ok(write_made(&made, &Target::Folder(dir), &replace)?.map(|w| (w, tiles)))
}

// ---------------------------------------------------------------- the window

fn key_of(st: &TilesetSettings) -> (i64, i64, i64, i64) {
    (st.columns, st.padding, st.extrude, st.scale)
}

/// The picture as it will be saved, as a texture, remade when a choice that changes it moves.
fn update_preview(ctx: &Context, win: &mut Win, problem: bool) {
    let key = key_of(&win.st);
    if win.preview.as_ref().is_some_and(|p| p.key == key) || problem {
        if problem {
            win.preview = None;
        }
        return;
    }
    let atlas = build_atlas(&win.doc, &win.blobs, &win.st);
    let img = ColorImage::from_rgba_unmultiplied([atlas.image.width as usize, atlas.image.height as usize], &atlas.image.rgba);
    let size = (atlas.image.width, atlas.image.height);
    win.preview = Some(Preview { key, size, tex: ctx.load_texture("tileset-export-preview", img, TextureOptions::NEAREST) });
}

/// The picture, scaled up in whole steps to fit a box (a crisp pixel stays a crisp square).
fn preview(ui: &mut Ui, cx: &Cx, p: &Preview, width: f32) {
    let (w, h) = (p.size.0 as f32, p.size.1 as f32);
    let k = (240.0 / w).min(160.0 / h).floor().max(1.0);
    let fit = (width / (w * k)).min(1.0);
    let size = vec2(w * k * fit, h * k * fit);
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    crate::app::controls::paint_checker(ui.painter(), r, cr(4.0), cx.pal);
    ui.painter().image(p.tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    ui::gap(ui, 10.0);
}

fn dialog(ctx: &Context, cx: &mut Cx, win: &mut Win, can_export: bool) -> Out {
    let mut out = Out::Open;
    ui::raise(ctx, "export-tileset");
    if ui::backdrop(ctx, cx.pal, "export-tileset") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out = Out::Close;
    }
    let width = (ctx.content_rect().width() - 48.0).clamp(380.0, W);
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let doc = win.doc.clone();
    let tiles = doc.get("tileset").map_or(0, |t| list(t, "tiles").len());
    let maps = list(&doc, "layers").iter().filter(|l| s(l, "kind") == Some("tilemap")).count();
    let problem = tileset_problem(&doc, &win.st);
    update_preview(ctx, win, problem.is_some());
    let (pw, ph) = picture_size(&doc, &win.st);
    let summary = problem.clone().unwrap_or_else(|| format!("{tiles} tile{}, {pw} \u{d7} {ph} px", if tiles == 1 { "" } else { "s" }));
    let name = s(&doc, "name").unwrap_or("").to_string();
    ui::window(ctx, cx, "export-tileset", width, false, |ui, cx| {
        let inner = width - 2.0 * PAD;
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 16, bottom: 4 }).show(ui, |ui| {
            ui.set_width(inner);
            ui.horizontal(|ui| {
                let r = ui::words(ui, "Export tileset", 800, 18.0, pal.text, look, inner - 34.0);
                let rect = Rect::from_center_size(pos2(r.right() + 8.0 + 13.0, r.center().y), vec2(26.0, 26.0));
                let resp = ui.interact(rect, Id::unique("export-tileset-help"), Sense::click());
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
            ui.set_max_height((ctx.content_rect().height() - 230.0).clamp(160.0, 900.0));
            egui::ScrollArea::vertical().id_salt("export-tileset-body").auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(inner);
                body(ui, cx, win, inner, maps, &name);
            });
        });
        if let Some(e) = win.error.clone() {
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
                let room = (inner - 230.0).max(120.0);
                let g = ui.painter().layout(summary.clone(), font(look, 400, m.fs), if problem.is_some() { pal.danger } else { pal.muted }, room);
                let (r, _) = ui.allocate_exact_size(vec2(room, g.size().y.max(m.control_h)), Sense::hover());
                ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                ui::right_aligned(ui, ui.available_width(), m.control_h, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let mut b = crate::app::prefs::widgets::Btn::new("Export");
                    b.primary = true;
                    b.icon = Some("export");
                    let size = crate::app::prefs::widgets::btn_size(ui, cx, &b);
                    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                    if crate::app::prefs::widgets::button(ui, cx, Id::unique("export-tileset-go"), r, &b, problem.is_none() && can_export) {
                        out = Out::Export;
                    }
                    if ui::btn(ui, cx, Id::unique("export-tileset-cancel"), "Cancel", Kind::Plain, true) {
                        out = Out::Close;
                    }
                });
            });
        });
    });
    out
}

const SCALES: [i64; 6] = [1, 2, 3, 4, 6, 8];

fn body(ui: &mut Ui, cx: &mut Cx, win: &mut Win, w: f32, maps: usize, name: &str) {
    // ---- the picture
    heading(ui, cx, "Picture", w);
    if let Some(p) = &win.preview {
        preview(ui, cx, p, w);
    }
    let fw = ((w - 10.0) / 2.0).floor();
    let top = ui
        .horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let c = number_field(ui, cx, "ts-columns", "Columns", if win.st.columns == 0 { "Auto" } else { " " }, &mut win.columns, 64, fw);
            let sc = ui
                .vertical(|ui| {
                    ui.set_width(fw);
                    ui::words(ui, "Size", 700, cx.look.metrics().fs, cx.pal.text, cx.look, fw);
                    ui::gap(ui, 4.0);
                    let labels: Vec<String> = SCALES.iter().map(|n| format!("{n}\u{d7}")).collect();
                    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                    let (r, _) = ui.allocate_exact_size(vec2(fw, crate::app::shell::widgets::select_height(cx.look)), Sense::hover());
                    let sel = crate::app::shell::widgets::Select { id: Id::unique("export-tileset-size"), labels: &refs, selected: SCALES.iter().position(|n| *n == win.st.scale).unwrap_or(0), enabled: true };
                    let picked = crate::app::shell::widgets::select(ui, cx.look, cx.pal, &sel, r).map(|i| SCALES[i]);
                    ui::words(ui, "whole numbers keep pixels square", 400, cx.look.metrics().fs_small, cx.pal.muted, cx.look, fw);
                    picked
                })
                .inner;
            (c, sc)
        })
        .inner;
    if let Some(v) = top.0 {
        win.st.columns = v as i64;
    }
    if let Some(v) = top.1 {
        win.st.scale = v;
    }
    ui::gap(ui, 8.0);
    let bottom = ui
        .horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let p = number_field(ui, cx, "ts-padding", "Padding", "empty pixels between tiles", &mut win.padding, 16, fw);
            let e = number_field(ui, cx, "ts-extrude", "Extrude", "edge pixels repeated outwards (stops thin lines between tiles in games)", &mut win.extrude, 8, fw);
            (p, e)
        })
        .inner;
    if let Some(v) = bottom.0 {
        win.st.padding = v as i64;
    }
    if let Some(v) = bottom.1 {
        win.st.extrude = v as i64;
    }
    ui::gap(ui, 14.0);

    // ---- what else to save
    heading(ui, cx, "Also save", w);
    if let Some(v) = check(ui, cx, "ts-godot", win.st.godot, "Godot TileSet (.tres)", true, "", w) {
        win.st.godot = v;
    }
    let scene = format!("Godot scene with your {} (.tscn){}", if maps == 1 { "tilemap" } else { "tilemaps" }, if maps > 0 { "" } else { " (add a tilemap layer first)" });
    if let Some(v) = check(ui, cx, "ts-scene", win.st.godot_scene, &scene, true, "", w) {
        win.st.godot_scene = v;
    }
    if win.st.godot || win.st.godot_scene {
        ui::words(ui, "Moving the picture somewhere else in your Godot project? (optional)", 700, cx.look.metrics().fs, cx.pal.text, cx.look, w);
        ui::gap(ui, 4.0);
        let hint = tileset_texture_path("", name);
        ui::input(ui, cx, Id::unique("export-tileset-path"), &mut win.st.godot_path, w, &hint);
        ui::gap(ui, 8.0);
    }
    if let Some(v) = check(ui, cx, "ts-json", win.st.json, "JSON file with every tile and map", true, "", w) {
        win.st.json = v;
    }
    if let Some(v) = check(ui, cx, "ts-tiled", win.st.tiled, "Tiled tileset and map (.tsj, .tmj)", true, "", w) {
        win.st.tiled = v;
    }
    note(ui, cx, &format!("Maps are saved as they are on frame {}. Animated tiles keep their frames and timing.", win.frame.max(0.0) as i64 + 1), w);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choices_are_kept_and_read_back() {
        let dir = std::env::temp_dir().join(format!("fl-tileset-export-{}", std::process::id()));
        let file = dir.join("export-tileset.json");
        let mut saved = Saved::load_from(Some(file.clone()));
        assert_eq!(saved.settings, TilesetSettings::default());
        saved.settings = TilesetSettings { columns: 4, padding: 1, extrude: 2, scale: 3, json: true, godot_path: "game/art/tiles.png".into(), ..Default::default() };
        saved.last_dir = Some("/tmp".into());
        saved.save();
        let back = Saved::load_from(Some(file));
        assert_eq!(back.settings, saved.settings);
        assert_eq!(back.last_dir.as_deref(), Some("/tmp"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_choice_the_file_leaves_out_is_the_default() {
        let s: Saved = serde_json::from_str(r#"{"settings":{"columns":3}}"#).unwrap();
        assert_eq!((s.settings.columns, s.settings.scale, s.settings.godot, s.settings.godot_scene, s.settings.json), (3, 1, true, true, false));
    }

    #[test]
    fn the_files_are_written_into_the_folder_chosen() {
        let loaded = fl_format::load::load_file(&std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/tiles/export-docs/props.frameling")).unwrap()).unwrap();
        let dir = std::env::temp_dir().join(format!("fl-tileset-export-write-{}", std::process::id()));
        let st = TilesetSettings { json: true, tiled: true, ..Default::default() };
        let files = tileset_files(&loaded.doc, &loaded.blobs, &st, 0.0).unwrap();
        let main = files[0].0.clone();
        let made = Made { output: Output::Files { folder: String::new(), files, main: main.clone() }, notes: vec![] };
        let w = write_made(&made, &Target::Folder(dir.clone()), &|_| true).unwrap().unwrap();
        assert!(w.shown.ends_with(&main));
        for ext in ["png", "tres", "tscn", "json", "tsj", "tmj"] {
            assert!(w.paths.iter().any(|p| p.extension().is_some_and(|e| e == ext)), "no .{ext} file");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

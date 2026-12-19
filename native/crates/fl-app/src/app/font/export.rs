//! File > Export font...: a font file (.ttf) to install and type with, a bitmap font (.fnt and a picture) for a game engine, or both. The folder is
//! asked after Export is pressed, and the files are made and written on a worker thread.

use super::{FontMaker, Now};
use crate::app::ask::{Action, Kind as AskKind, ToastOpts};
use crate::app::export::dialog::{check, heading, note};
use crate::app::export::job::{write_made, Target, Written};
use crate::app::files::saver::show_in_folder;
use crate::app::files::ui::{self, Kind};
use crate::app::prefs::widgets::Cx;
use crate::app::shell::commands::Handler;
use crate::app::shell::theme::font;
use crate::app::shell::Shell;
use egui::{pos2, vec2, Color32, Context, Id, Key, Modifiers, Rect, Sense, Ui};
use fl_export::run::{Made, Output};
use fl_font::{bmfont, ttf, FontInfo};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

const PAD: f32 = 20.0;
const SCALES: [u32; 6] = [1, 2, 3, 4, 6, 8];

/// The choices, and the folder they last went to: kept between runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub ttf: bool,
    pub bitmap: bool,
    pub scale: u32,
    pub xml: bool,
    pub colours: bool,
    pub last_dir: Option<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { ttf: true, bitmap: false, scale: 1, xml: false, colours: false, last_dir: None }
    }
}

fn file() -> Option<PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("export-font.json"))
}

struct Win {
    now: Rc<Now>,
    told: Vec<String>,
    st: Settings,
    error: Option<String>,
}

enum Stage {
    Idle,
    Dialog(Box<Win>),
    Working(Receiver<Result<Option<Written>, String>>, Box<Win>),
}

enum Out {
    Open,
    Close,
    Export,
    Help,
}

pub struct FontExport {
    maker: Rc<FontMaker>,
    open: Rc<Cell<bool>>,
    stage: Stage,
}

/// Every file the choices ask for, the one to show afterwards first.
pub fn font_files(now: &Now, st: &Settings, made: i64) -> Result<Vec<(String, Vec<u8>)>, String> {
    let base = base_name(&now.info);
    let mut out = Vec::new();
    if st.ttf {
        out.push((format!("{base}.ttf"), ttf::write_ttf(&now.info, &now.letters, made)?));
    }
    if st.bitmap {
        let png = format!("{base}.png");
        let (list, picture) = bmfont::write_bmfont(&now.info, &now.letters, bmfont::Options { scale: st.scale, xml: st.xml, colours: st.colours }, &png)?;
        out.push((format!("{base}.fnt"), list.into_bytes()));
        out.push((png, picture));
    }
    Ok(out)
}

fn base_name(info: &FontInfo) -> String {
    let style = info.style();
    fl_doc::boards::file_safe(&if style == "Regular" { info.family().to_string() } else { format!("{} {style}", info.family()) }, "My font")
}

impl FontExport {
    pub fn new(maker: Rc<FontMaker>) -> FontExport {
        FontExport { maker, open: Default::default(), stage: Stage::Idle }
    }

    pub fn register(&self, shell: &mut Shell) {
        let (open, m) = (self.open.clone(), self.maker.clone());
        let ready = move || m.store.try_borrow().map(|s| m.now(&s).is_some_and(|n| n.letters.drawn() > 0)).unwrap_or(true);
        let m = self.maker.clone();
        let why = move || {
            let font = m.store.try_borrow().map(|s| FontInfo::is_font(s.doc())).unwrap_or(true);
            Some(if font { "Draw a letter or two first." } else { "Start a pixel font first (File > New pixel font)." }.to_string())
        };
        shell.commands.register("font.export", Handler::new(move || open.set(true)).enabled(ready).reason(why));
    }

    /// Once a frame: opens the window when asked, draws it, and moves on when the person has answered.
    pub fn show(&mut self, ctx: &Context, shell: &mut Shell) {
        if self.open.take() && matches!(self.stage, Stage::Idle) {
            let st = self.maker.store.borrow();
            if let Some(now) = self.maker.now(&st) {
                let told = fl_font::glyphs::problems(st.doc(), &now.letters);
                let kept = file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
                self.stage = Stage::Dialog(Box::new(Win { now, told, st: kept, error: None }));
            }
        }
        let (pal, look) = (shell.palette().clone(), shell.look());
        match std::mem::replace(&mut self.stage, Stage::Idle) {
            Stage::Idle => {}
            Stage::Dialog(mut win) => {
                let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
                match dialog(ctx, &mut cx, &mut win) {
                    Out::Open => self.stage = Stage::Dialog(win),
                    Out::Close => {}
                    Out::Help => {
                        crate::app::help::ask(ctx, "make-a-font", Some("export"));
                        self.stage = Stage::Dialog(win);
                    }
                    Out::Export => self.stage = go(ctx, win),
                }
            }
            Stage::Working(rx, mut win) => match rx.try_recv() {
                Ok(Ok(Some(w))) => {
                    win.st.last_dir = w.shown.parent().map(|p| p.to_string_lossy().into_owned());
                    if let Some(p) = file() {
                        let _ = crate::app::files::disk::write_atomic(&p, &serde_json::to_vec_pretty(&win.st).unwrap_or_default());
                    }
                    let name = w.shown.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let more = if w.paths.len() > 1 { format!(" and {} more", w.paths.len() - 1) } else { String::new() };
                    let shown = w.shown.clone();
                    shell.asks.toast(&format!("Exported {name}{more}."), ToastOpts { kind: Some(AskKind::Success), action: Some(Action::new("Show in folder", move || show_in_folder(&shown))), duration_ms: Some(9000), ..Default::default() });
                }
                // Cancelled, or said no to replacing files: back to the window as it was.
                Ok(Ok(None)) => self.stage = Stage::Dialog(win),
                Ok(Err(e)) => {
                    win.error = Some(e);
                    self.stage = Stage::Dialog(win);
                }
                Err(TryRecvError::Empty) => {
                    self.stage = Stage::Working(rx, win);
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                Err(TryRecvError::Disconnected) => {
                    win.error = Some("Something went wrong while exporting, so nothing was saved. Please try again.".into());
                    self.stage = Stage::Dialog(win);
                }
            },
        }
    }
}

/// Asks where to put it, then makes the files and writes them, on a thread of their own.
fn go(ctx: &Context, win: Box<Win>) -> Stage {
    let (tx, rx) = channel();
    let (now, st, wake) = (Now { info: win.now.info.clone(), letters: win.now.letters.clone() }, win.st.clone(), ctx.clone());
    let spawned = std::thread::Builder::new().name("export-font".into()).spawn(move || {
        let _ = tx.send(make_and_write(&now, &st));
        wake.request_repaint();
    });
    if let Err(e) = spawned {
        log::warn!("no thread to export a font on: {e}");
    }
    Stage::Working(rx, win)
}

/// Asks for the folder (`FRAMELING_AUTOMATION_DIR` answers for a harness), makes the files and writes them. Ok(None) when the person said no.
fn make_and_write(now: &Now, st: &Settings) -> Result<Option<Written>, String> {
    let automated = std::env::var_os("FRAMELING_AUTOMATION_DIR").map(PathBuf::from);
    let dir = match &automated {
        Some(d) => {
            let _ = std::fs::create_dir_all(d);
            d.clone()
        }
        None => {
            let start = st.last_dir.as_ref().map(PathBuf::from).filter(|d| d.is_dir()).or_else(|| std::env::var_os("HOME").map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("."));
            let Some(d) = crate::app::files::picker::Picker::new().set_title("Choose a folder for your font").set_directory(start).pick_folder() else { return Ok(None) };
            d
        }
    };
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let files = font_files(now, st, seconds)?;
    let main = files.first().map(|f| f.0.clone()).unwrap_or_default();
    let made = Made { output: Output::Files { folder: String::new(), files, main }, notes: Vec::new() };
    let replace = |there: &[String]| automated.is_some() || crate::app::export::confirm_replace(there);
    write_made(&made, &Target::Folder(dir), &replace)
}

fn dialog(ctx: &Context, cx: &mut Cx, win: &mut Win) -> Out {
    let mut out = Out::Open;
    ui::raise(ctx, "export-font");
    if ui::backdrop(ctx, cx.pal, "export-font") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out = Out::Close;
    }
    let width = (ctx.content_rect().width() - 48.0).clamp(380.0, 520.0);
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let ready = win.st.ttf || win.st.bitmap;
    let n = win.now.letters.drawn();
    let summary = if ready { format!("{}, {n} {}", base_name(&win.now.info), if n == 1 { "character" } else { "characters" }) } else { "Tick at least one of them.".into() };
    ui::window(ctx, cx, "export-font", width, false, |ui, cx| {
        let inner = width - 2.0 * PAD;
        let pad = |top: i8, bottom: i8| egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top, bottom });
        pad(16, 4).show(ui, |ui| {
            ui.set_width(inner);
            ui.horizontal(|ui| {
                let r = ui::words(ui, "Export font", 800, 18.0, pal.text, look, inner - 34.0);
                let rect = Rect::from_center_size(pos2(r.right() + 21.0, r.center().y), vec2(26.0, 26.0));
                let resp = ui.interact(rect, Id::unique("export-font-help"), Sense::click());
                cx.icons.paint_at(ui, "help", rect.center(), 14.0, if resp.hovered() { pal.text } else { pal.muted });
                if resp.on_hover_text("About these options").clicked() {
                    out = Out::Help;
                }
            });
        });
        pad(8, 16).show(ui, |ui| {
            ui.set_width(inner);
            body(ui, cx, win, inner);
        });
        if let Some(e) = win.error.clone() {
            pad(0, 8).show(ui, |ui| {
                ui.set_width(inner);
                ui::words(ui, &e, 400, m.fs, pal.danger, look, inner);
            });
        }
        ui::line(ui, &pal, width);
        pad(12, 16).show(ui, |ui| {
            ui.set_width(inner);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let room = (inner - 230.0).max(120.0);
                let g = ui.painter().layout(summary.clone(), font(look, 400, m.fs), if ready { pal.muted } else { pal.danger }, room);
                let (r, _) = ui.allocate_exact_size(vec2(room, g.size().y.max(m.control_h)), Sense::hover());
                ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                ui::right_aligned(ui, ui.available_width(), m.control_h, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let mut b = crate::app::prefs::widgets::Btn::new("Export");
                    b.primary = true;
                    b.icon = Some("export");
                    let size = crate::app::prefs::widgets::btn_size(ui, cx, &b);
                    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                    if crate::app::prefs::widgets::button(ui, cx, Id::unique("export-font-go"), r, &b, ready) {
                        out = Out::Export;
                    }
                    if ui::btn(ui, cx, Id::unique("export-font-cancel"), "Cancel", Kind::Plain, true) {
                        out = Out::Close;
                    }
                });
            });
        });
    });
    out
}

fn body(ui: &mut Ui, cx: &mut Cx, win: &mut Win, w: f32) {
    heading(ui, cx, "What to make", w);
    if let Some(v) = check(ui, cx, "font-ttf", win.st.ttf, "Font file (.ttf)", true, "", w) {
        win.st.ttf = v;
    }
    let tall = win.now.letters.by_char.values().map(|g| g.h).max().unwrap_or(16);
    note(ui, cx, &format!("Install it and type with it anywhere, or use it on a web page or in a game. It's sharpest at {tall}, {}, {} pixels and so on.", tall * 2, tall * 3), w);
    ui::gap(ui, 8.0);
    if let Some(v) = check(ui, cx, "font-bitmap", win.st.bitmap, "Bitmap font (.fnt and .png)", true, "", w) {
        win.st.bitmap = v;
    }
    note(ui, cx, "Every letter on one picture, with a list of where each is. Game engines read this one, and it can keep your colours.", w);
    if win.st.bitmap {
        ui::gap(ui, 8.0);
        let fw = ((w - 10.0) / 2.0).floor();
        let pick = |ui: &mut Ui, cx: &mut Cx, id: &str, title: &str, labels: &[&str], at: usize| -> Option<usize> {
            ui.vertical(|ui| {
                ui.set_width(fw);
                ui::words(ui, title, 700, cx.look.metrics().fs, cx.pal.text, cx.look, fw);
                ui::gap(ui, 4.0);
                let (r, _) = ui.allocate_exact_size(vec2(fw, crate::app::shell::widgets::select_height(cx.look)), Sense::hover());
                let sel = crate::app::shell::widgets::Select { id: Id::unique(("export-font-pick", id)), labels, selected: at, enabled: true };
                crate::app::shell::widgets::select(ui, cx.look, cx.pal, &sel, r)
            })
            .inner
        };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let sizes: Vec<String> = SCALES.iter().map(|n| format!("{n}\u{d7} ({} pixels tall)", n * tall)).collect();
            let sizes: Vec<&str> = sizes.iter().map(String::as_str).collect();
            if let Some(i) = pick(ui, cx, "size", "Size", &sizes, SCALES.iter().position(|n| *n == win.st.scale).unwrap_or(0)) {
                win.st.scale = SCALES[i];
            }
            if let Some(i) = pick(ui, cx, "kind", "Write the list as", &["Plain text (most engines)", "XML (Phaser)"], win.st.xml as usize) {
                win.st.xml = i == 1;
            }
        });
        ui::gap(ui, 8.0);
        if let Some(v) = check(ui, cx, "font-colours", win.st.colours, "Keep the colours I drew in", true, "", w) {
            win.st.colours = v;
        }
        note(ui, cx, "Off, the letters are white, so your game can tint them any colour.", w);
    }
    if !win.told.is_empty() {
        ui::gap(ui, 8.0);
        heading(ui, cx, "Good to know", w);
        for t in &win.told {
            note(ui, cx, t, w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_asked_for_are_made_with_the_fonts_name() {
        let mut letters = fl_font::Letters::default();
        letters.put('a', fl_font::Glyph::from_rows(&["....", ".##.", ".##.", "...."]));
        let info = FontInfo { family: "My/Font".into(), bold: true, ..FontInfo::for_height(4) };
        let now = Now { info, letters };
        let names = |st: &Settings| font_files(&now, st, 0).unwrap().into_iter().map(|f| f.0).collect::<Vec<_>>();
        assert_eq!(names(&Settings::default()), ["MyFont Bold.ttf"]);
        assert_eq!(names(&Settings { bitmap: true, ..Default::default() }), ["MyFont Bold.ttf", "MyFont Bold.fnt", "MyFont Bold.png"]);
        let list = font_files(&now, &Settings { ttf: false, bitmap: true, ..Default::default() }, 0).unwrap();
        assert!(String::from_utf8_lossy(&list[0].1).contains("file=\"MyFont Bold.png\""), "the list names its picture");
        let kept: Settings = serde_json::from_str(r#"{"bitmap":true}"#).unwrap();
        assert!(kept.ttf && kept.bitmap && kept.scale == 1);
    }
}

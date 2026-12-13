//! File > Save as template... and File > Import template... (`src/templates/app.ts`, `actions.ts`, `SaveTemplateDialog.tsx`): keep the open
//! drawing as a starting point in Your templates (and, if ticked, as a file to share), or add a template someone sent. The cards and
//! the folder are `yours.rs`; this is the little form and the file pickers.

use super::ui;
use super::yours;
use crate::app::ask::{Kind, ToastOpts};
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{Context, Id, Key, Modifiers};
use fl_doc::store::Store;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

/// Licences offered when saving: the id kept in the file, the words, and what it means.
pub const LICENCES: [(&str, &str, &str); 5] = [
    ("CC0-1.0", "Free for anything (CC0)", "Anyone can use it for anything, no credit needed."),
    ("CC-BY-4.0", "Free with credit (CC BY 4.0)", "Anyone can use it for anything, as long as they credit you."),
    ("CC-BY-SA-4.0", "Free with credit, share alike (CC BY-SA 4.0)", "As above, and what they make from it must use the same licence."),
    ("CC-BY-NC-4.0", "Free for non-commercial use (CC BY-NC 4.0)", "Anyone can use it with credit, but not to make money."),
    ("personal", "Just for me", "Not for sharing."),
];

/// Tags from a typed list ("walk, cycle, character"): lower case, no repeats, at most 8 (`cleanTags`).
pub fn clean_tags(typed: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in typed.split(',') {
        let s: String = t.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().chars().take(24).collect::<String>().to_lowercase();
        if !s.is_empty() && !out.contains(&s) {
            out.push(s);
        }
        if out.len() >= 8 {
            break;
        }
    }
    out
}

/// Pixel when every layer is pixel art (or tiles), else vector (`guessKind`).
pub fn guess_kind(doc: &Value) -> &'static str {
    let layers = doc["layers"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    if !layers.is_empty() && layers.iter().all(|l| l["kind"] != "vector") { "pixel" } else { "vector" }
}

fn author_file() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("template-author.json"))
}

/// The author and licence used last time, so they don't need typing again.
fn remembered() -> (String, String) {
    let v: Value = author_file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    (v["author"].as_str().unwrap_or("").to_string(), v["licence"].as_str().unwrap_or("CC-BY-4.0").to_string())
}

fn remember(author: &str, licence: &str) {
    if let Some(p) = author_file() {
        let _ = std::fs::write(p, json!({"author": author, "licence": licence}).to_string());
    }
}

/// A file picked to share a template to, and how it went.
type Shared = Receiver<String>;

pub struct Templates {
    pub save_open: Rc<Cell<bool>>,
    /// Import template... was asked for.
    pub import_asked: Rc<Cell<bool>>,
    store: Rc<RefCell<Store>>,
    was_open: bool,
    name: String,
    blurb: String,
    tags: String,
    author: String,
    licence: String,
    share: bool,
    importing: Option<Receiver<Result<String, String>>>,
    sharing: Option<Shared>,
}

impl Templates {
    pub fn new(store: Rc<RefCell<Store>>) -> Templates {
        Templates { save_open: Rc::new(Cell::new(false)), import_asked: Rc::new(Cell::new(false)), store, was_open: false, name: String::new(), blurb: String::new(), tags: String::new(), author: String::new(), licence: "CC-BY-4.0".into(), share: false, importing: None, sharing: None }
    }

    pub fn register(&self, shell: &mut Shell) {
        let (a, b) = (self.save_open.clone(), self.import_asked.clone());
        shell.commands.register("file.saveAsTemplate", crate::app::shell::commands::Handler::new(move || a.set(true)));
        shell.commands.register("file.importTemplate", crate::app::shell::commands::Handler::new(move || b.set(true)));
    }

    fn say(shell: &Shell, msg: &str, kind: Kind) {
        shell.asks.toast(msg, ToastOpts { kind: Some(kind), ..Default::default() });
    }

    /// The drawing as saved (no symbol open), without notes and marks, as bytes with its description.
    fn pack(&self, meta: &Value) -> Result<Vec<u8>, String> {
        let st = self.store.borrow();
        let mut doc = st.root_doc().into_owned();
        if let Value::Object(o) = &mut doc {
            o.shift_remove("notes");
            o.shift_remove("marks");
        }
        let bytes = fl_format::save::save_file(&doc, &st.blobs, env!("CARGO_PKG_VERSION"), &super::saver::iso_now(), &fl_format::save::SaveOptions { preview: None, history: None }).map_err(|e| e.message)?;
        yours::with_meta(&bytes, meta)
    }

    pub fn show(&mut self, ctx: &Context, shell: &mut Shell) {
        // Import: pick a file on a thread, and add it.
        if self.import_asked.take() {
            let (tx, rx) = channel();
            let (c2, start) = (ctx.clone(), None::<std::path::PathBuf>);
            std::thread::spawn(move || {
                let mut d = crate::app::files::picker::Picker::new().set_title("Import a template").add_filter("Frameling templates", &["frameling"]);
                if let Some(s) = start {
                    d = d.set_directory(s);
                }
                let got = match d.pick_file() {
                    None => Err(String::new()),
                    Some(p) => match std::fs::read(&p) {
                        Err(_) => Err("That template couldn't be read.".to_string()),
                        Ok(bytes) => yours::import(&bytes, p.file_stem().and_then(|s| s.to_str()).unwrap_or("")).map_err(|_| "That template couldn't be read.".to_string()),
                    },
                };
                let _ = tx.send(got);
                c2.request_repaint();
            });
            self.importing = Some(rx);
        }
        if let Some(rx) = self.importing.take() {
            match rx.try_recv() {
                Ok(Ok(name)) => {
                    Self::say(shell, &format!("\"{name}\" is in Your templates."), Kind::Success);
                    shell.request("file.new");
                }
                Ok(Err(e)) => {
                    if !e.is_empty() {
                        Self::say(shell, &e, Kind::Error);
                    }
                }
                Err(TryRecvError::Empty) => self.importing = Some(rx),
                Err(_) => {}
            }
        }
        if let Some(rx) = self.sharing.take() {
            match rx.try_recv() {
                Ok(msg) => {
                    if !msg.is_empty() {
                        Self::say(shell, &msg, Kind::Success)
                    }
                }
                Err(TryRecvError::Empty) => self.sharing = Some(rx),
                Err(_) => {}
            }
        }
        // Save as template: the form.
        if !self.save_open.get() {
            self.was_open = false;
            return;
        }
        if !self.was_open {
            self.was_open = true;
            let st = self.store.borrow();
            let doc = st.root_doc();
            self.name = doc["name"].as_str().filter(|n| !n.is_empty()).unwrap_or("My template").to_string();
            let (a, l) = remembered();
            (self.author, self.licence) = (a, l);
            (self.blurb, self.tags, self.share) = (String::new(), String::new(), false);
        }
        let (pal, look) = (shell.palette().clone(), shell.look());
        ui::raise(ctx, "save-template");
        if ui::backdrop(ctx, &pal, "save-template") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.save_open.set(false);
            return;
        }
        let (kind, facts, doc_name) = {
            let st = self.store.borrow();
            let d = st.root_doc();
            let (w, h, n, fps) = (d["width"].as_f64().unwrap_or(0.0), d["height"].as_f64().unwrap_or(0.0), d["length"].as_f64().unwrap_or(1.0), d["fps"].as_f64().unwrap_or(12.0));
            (guess_kind(&d), format!("{} x {}, {} {} at {} fps. The card shows the frame you're on.", w, h, n, if n == 1.0 { "frame" } else { "frames" }, fps), d["name"].as_str().unwrap_or("this drawing").to_string())
        };
        let (mut save, mut cancel) = (false, false);
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        let (name, blurb, tags, author, licence, share) = (&mut self.name, &mut self.blurb, &mut self.tags, &mut self.author, &mut self.licence, &mut self.share);
        ui::window(ctx, &mut cx, "save-template", 440.0, true, |u, cx| {
            let (pal, look) = (cx.pal.clone(), cx.look);
            let m = look.metrics();
            let inner = 440.0 - 44.0;
            egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(u, |u| {
                u.set_width(inner);
                ui::words(u, "Save as template", 800, 17.0, pal.text, look, inner);
                ui::gap(u, 4.0);
                ui::words(u, &format!("Keep \"{doc_name}\" as a starting point. It shows up in Your templates when you start something new."), 400, m.fs_small, pal.muted, look, inner);
                for (label, text, hint, id) in [("Name", &mut *name, "", "tpl-name"), ("What it is, and something to try", &mut *blurb, "A walk cycle on twos. Try it: swap the head for your own character.", "tpl-blurb"), ("Tags", &mut *tags, "walk, character, loop", "tpl-tags"), ("Made by", &mut *author, "Your name", "tpl-author")] {
                    ui::gap(u, 8.0);
                    ui::words(u, label, 700, m.fs_small, pal.muted, look, inner);
                    ui::gap(u, 2.0);
                    ui::input(u, cx, Id::unique(id), text, inner, hint);
                }
                ui::gap(u, 8.0);
                ui::words(u, "Licence", 700, m.fs_small, pal.muted, look, inner);
                for (lid, label, _) in LICENCES {
                    let mut on = *licence == lid;
                    if ui::tick(u, cx, Id::unique(("tpl-licence", lid)), &mut on, label, 400, pal.text, m.fs_small) && on {
                        *licence = lid.to_string();
                    }
                }
                if let Some((_, _, detail)) = LICENCES.iter().find(|(i, _, _)| i == licence) {
                    ui::words(u, detail, 400, m.fs_small, pal.faint, look, inner);
                }
                ui::gap(u, 6.0);
                ui::tick(u, cx, Id::unique("tpl-share"), share, "Also save a copy to share", 400, pal.text, m.fs_small);
                ui::gap(u, 4.0);
                ui::words(u, &format!("{}. {facts}", if kind == "pixel" { "Pixel" } else { "Vector" }), 400, m.fs_small, pal.faint, look, inner);
                ui::gap(u, 6.0);
            });
            ui::line(u, &pal, 440.0);
            egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(u, |u| {
                u.set_width(inner);
                ui::right_aligned(u, inner, 36.0, |u| {
                    if ui::btn(u, cx, Id::unique("tpl-save"), "Save template", ui::Kind::Primary, true) {
                        save = true;
                    }
                    u.add_space(8.0);
                    if ui::btn(u, cx, Id::unique("tpl-cancel"), "Cancel", ui::Kind::Plain, true) {
                        cancel = true;
                    }
                });
            });
        });
        if cancel {
            self.save_open.set(false);
        }
        if save {
            let frame = self.store.borrow().ui().frame;
            let length = self.store.borrow().root_doc()["length"].as_f64().unwrap_or(1.0);
            let name = { let n = self.name.trim().chars().take(60).collect::<String>(); if n.is_empty() { "My template".to_string() } else { n } };
            let mut meta = json!({"name": name, "blurb": self.blurb.chars().take(300).collect::<String>(), "kind": kind, "tags": clean_tags(&self.tags), "author": self.author.trim().chars().take(80).collect::<String>(), "licence": self.licence});
            if frame > 0.0 && frame < length {
                meta["frame"] = json!(frame);
            }
            remember(self.author.trim(), &self.licence);
            match self.pack(&meta).and_then(|bytes| yours::save_template(&bytes, &meta).map(|_| bytes)) {
                Err(_) => Self::say(shell, "Frameling couldn't keep that template. Please try again.", Kind::Error),
                Ok(bytes) => {
                    Self::say(shell, &format!("\"{name}\" is in Your templates. Find it under File > New."), Kind::Success);
                    self.save_open.set(false);
                    if self.share {
                        let (tx, rx) = channel();
                        let (c2, file) = (ctx.clone(), format!("{}.frameling", yours::id_from_name(&name)));
                        std::thread::spawn(move || {
                            let msg = match crate::app::files::picker::Picker::new().set_title("Save the template to share").set_file_name(&file).add_filter("Frameling templates", &["frameling"]).save_file() {
                                Some(p) => match std::fs::write(&p, bytes) {
                                    Ok(()) => format!("Saved {}. Anyone can add it with Import template.", p.file_name().and_then(|n| n.to_str()).unwrap_or("the template")),
                                    Err(_) => "Frameling couldn't save that file.".to_string(),
                                },
                                None => String::new(),
                            };
                            let _ = tx.send(msg);
                            c2.request_repaint();
                        });
                        self.sharing = Some(rx);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_lower_case_without_repeats_and_at_most_eight() {
        assert_eq!(clean_tags("Walk, walk,  Character ,, Loop"), vec!["walk", "character", "loop"]);
        assert_eq!(clean_tags("a,b,c,d,e,f,g,h,i,j").len(), 8);
        assert!(clean_tags("").is_empty());
    }

    #[test]
    fn a_drawing_of_only_pixel_layers_is_pixel_art() {
        assert_eq!(guess_kind(&json!({"layers": [{"kind": "pixel"}]})), "pixel");
        assert_eq!(guess_kind(&json!({"layers": [{"kind": "pixel"}, {"kind": "vector"}]})), "vector");
        assert_eq!(guess_kind(&json!({"layers": []})), "vector");
    }
}

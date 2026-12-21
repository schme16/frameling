//! The font maker: fonts drawn one artboard to a letter. It is an optional feature with a panel of its own that starts put away, so nothing of it
//! shows until somebody starts a font. The letters, the spacing and the files are `fl-font`'s; this is the window side of it.

pub mod export;
pub mod guides;
pub mod panel;

use crate::app::boards::{Ask, Boards};
use crate::app::shell::commands::Handler;
use crate::app::shell::Shell;
use fl_doc::store::{Store, UpdateOpts};
use fl_font::glyphs::Reader;
use fl_font::{FontInfo, Letters};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What the lines and the faint letters are set to, kept between runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shows {
    pub lines: bool,
    pub ghosts: bool,
    /// The words in the panel's "Try it" box.
    pub words: String,
}

impl Default for Shows {
    fn default() -> Shows {
        Shows { lines: true, ghosts: true, words: "The quick brown fox jumps over the lazy dog. 0123456789".into() }
    }
}

/// The font as it is now: what the panel and the canvas both read.
pub struct Now {
    pub info: FontInfo,
    pub letters: Letters,
}

pub struct FontMaker {
    pub store: Rc<RefCell<Store>>,
    pub boards: Rc<Boards>,
    pub shows: RefCell<Shows>,
    reader: RefCell<Reader>,
    now: RefCell<Option<((String, u64), Rc<Now>)>>,
    /// The drawing last looked at, so a font that was just started is shown off once.
    met: RefCell<String>,
    welcome: Cell<u8>,
    persist: bool,
    /// The Letter size part of the panel opens next time it is drawn (its command asked for it).
    pub open_size: Cell<bool>,
}

fn file() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("font-maker.json"))
}

impl FontMaker {
    pub fn new(store: Rc<RefCell<Store>>, boards: Rc<Boards>, persist: bool) -> Rc<FontMaker> {
        let shows = file().filter(|_| persist).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Rc::new(FontMaker { store, boards, shows: RefCell::new(shows), reader: Default::default(), now: RefCell::new(None), met: Default::default(), welcome: Cell::new(0), persist, open_size: Cell::new(false) })
    }

    pub fn set_shows(&self, f: impl FnOnce(&mut Shows)) {
        let was = self.shows.borrow().clone();
        f(&mut self.shows.borrow_mut());
        if let (true, true, Some(p)) = (self.persist, *self.shows.borrow() != was, file()) {
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(std::path::Path::new(".")));
            let _ = crate::app::shell::prefs::write_atomic(&p, serde_json::to_string(&*self.shows.borrow()).unwrap_or_default().as_bytes());
        }
    }

    /// The font in this document, with its letters read again only when something changed. None for any other drawing.
    pub fn now(&self, store: &Store) -> Option<Rc<Now>> {
        let doc = store.doc();
        if !FontInfo::is_font(doc) {
            return None;
        }
        let key = (doc.get("id").and_then(Value::as_str).unwrap_or("").to_string(), store.doc_version);
        if let Some((k, n)) = &*self.now.borrow() {
            if *k == key {
                return Some(n.clone());
            }
        }
        let n = Rc::new(Now { info: FontInfo::read(doc)?, letters: self.reader.borrow_mut().read(doc, &store.blobs) });
        *self.now.borrow_mut() = Some((key, n.clone()));
        Some(n)
    }

    /// Changes the font's details, one undo step for a run of changes to the same thing.
    pub fn edit(&self, label: &str, what: &str, f: impl FnOnce(&mut FontInfo)) {
        let mut st = self.store.borrow_mut();
        let Some(was) = FontInfo::read(st.doc()) else { return };
        let mut info = was.clone();
        f(&mut info);
        if info == was {
            return;
        }
        let mut ext = st.doc().get("ext").and_then(Value::as_object).cloned().unwrap_or_default();
        ext.insert(fl_font::info::KEY.into(), info.to_json());
        st.update(label, |d| { d.put_key(&[], "ext", Some(Value::Object(ext))); }, UpdateOpts { coalesce: Some(format!("font-{what}")), ..Default::default() });
    }

    /// Makes every letter's artboard `w` x `h` art pixels in one undo step, keeping what is drawn as it is. Says how it went.
    pub fn resize(&self, w: u32, h: u32, room: fl_font::start::Room) {
        let mut st = self.store.borrow_mut();
        if !FontInfo::is_font(st.doc()) || fl_font::glyphs::board_pixels(st.doc()) == (w, h) {
            return;
        }
        let r = fl_font::start::resize_letters(st.doc(), &st.blobs, w, h, room);
        let version = st.doc_version;
        st.update(
            "Change the letter size",
            |d| {
                for key in ["width", "height", "layers", "drawings", "guides", "artboards", "ext"] {
                    if let Some(v) = r.doc.get(key) {
                        d.put_key(&[], key, Some(v.clone()));
                    }
                }
            },
            UpdateOpts::default(),
        );
        if st.doc_version != version {
            for c in r.copies {
                c.apply(&mut st.blobs);
            }
        }
        drop(st);
        let cut = if r.cropped { " Anything drawn past the new edges was cut off: Undo brings it back." } else { "" };
        self.boards.say(&format!("Every letter is now {w} x {h} pixels.{cut}"));
        self.boards.ask(Ask::FitAll);
    }

    /// Adds artboards for these characters, and opens the first. Says how it went.
    pub fn add(&self, list: &str) {
        let (mut n, mut first) = (0, None);
        self.store.borrow_mut().update("Add characters", |d| (n, first) = fl_font::start::add_characters(d.root(), list.chars().filter(|c| !c.is_whitespace())), UpdateOpts::default());
        match first {
            Some(id) => {
                self.boards.go(&id);
                self.boards.say(&if n == 1 { "Added 1 artboard.".to_string() } else { format!("Added {n} artboards, under the rest.") });
            }
            None => self.boards.say("Those are all in your font already."),
        }
    }

    /// Once a frame: a font that was just started gets its panel and a view of every letter, once. Opening a saved one leaves the window alone.
    pub fn frame(&self, on: bool, ctx: &egui::Context) {
        let Ok(st) = self.store.try_borrow() else { return };
        let id = st.doc().get("id").and_then(Value::as_str).unwrap_or("");
        if *self.met.borrow() != id {
            *self.met.borrow_mut() = id.to_string();
            let fresh = on && FontInfo::is_font(st.doc()) && st.ui().file_path.is_none() && !st.can_undo() && self.now(&st).is_some_and(|n| n.letters.drawn() == 0);
            // A moment for the panel to open and the canvas to settle into what is left, before the view is fitted to it.
            self.welcome.set(if fresh { 4 } else { 0 });
        }
        drop(st);
        match self.welcome.get() {
            0 => return,
            4 => self.boards.ask(Ask::Panel("font")),
            1 => self.boards.ask(Ask::FitAll),
            _ => {}
        }
        self.welcome.set(self.welcome.get() - 1);
        ctx.request_repaint();
    }
}

pub fn register(shell: &mut Shell, f: &Rc<FontMaker>) {
    let is_font = |f: &Rc<FontMaker>| {
        let f = f.clone();
        move || f.store.try_borrow().map(|s| FontInfo::is_font(s.doc())).unwrap_or(true)
    };
    let why = || Some("Start a pixel font first (File > New pixel font).".to_string());
    {
        let a = f.clone();
        shell.commands.register(
            "font.letterSize",
            Handler::new(move || {
                a.open_size.set(true);
                a.boards.ask(Ask::Panel("font"));
            })
            .enabled(is_font(f))
            .reason(why),
        );
    }
    for (id, read, flip) in [
        ("font.lines", (|s: &Shows| s.lines) as fn(&Shows) -> bool, (|s: &mut Shows| s.lines = !s.lines) as fn(&mut Shows)),
        ("font.ghosts", |s| s.ghosts, |s| s.ghosts = !s.ghosts),
    ] {
        let (a, b) = (f.clone(), f.clone());
        shell.commands.register(id, Handler::new(move || a.set_shows(flip)).enabled(is_font(f)).checked(move || read(&b.shows.borrow())).reason(why));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use fl_format::load::Blobs;

    /// A new 16 x 16 font in a store, and the maker on it.
    pub fn maker() -> Rc<FontMaker> {
        let (doc, blobs) = crate::app::files::new_doc::new_font_doc("Chunky", 16.0, 16.0);
        let mut st = Store::new(doc);
        st.blobs = blobs;
        let store = Rc::new(RefCell::new(st));
        FontMaker::new(store.clone(), Boards::new(store, Default::default()), false)
    }

    #[test]
    fn details_change_in_one_step_and_undo() {
        let m = maker();
        for n in [2, 3, 4] {
            m.edit("Change the letter spacing", "spacing", |i| i.spacing = n);
        }
        let at = |m: &FontMaker| m.now(&m.store.borrow()).unwrap().info.spacing;
        assert_eq!(at(&m), 4);
        m.store.borrow_mut().undo();
        assert_eq!(at(&m), 1);
        assert!(!m.store.borrow().can_undo());
    }

    #[test]
    fn the_letter_size_changes_in_one_step_and_undoes() {
        let m = maker();
        let size = |m: &FontMaker| fl_font::glyphs::board_pixels(m.store.borrow().doc());
        let base = |m: &FontMaker| m.now(&m.store.borrow()).unwrap().info.baseline;
        let was = base(&m);
        m.resize(20, 24, fl_font::start::Room::Above);
        assert_eq!(size(&m), (20, 24));
        assert_eq!(base(&m), was + 8, "the letters moved down with the rows put above them");
        assert!(fl_doc::boards::boxes(m.store.borrow().doc()).iter().all(|b| (b.w, b.h) == (20.0, 24.0)));
        m.store.borrow_mut().undo();
        assert_eq!((size(&m), base(&m)), ((16, 16), was));
        assert!(!m.store.borrow().can_undo());
    }

    #[test]
    fn more_characters_open_the_first_new_one() {
        let m = maker();
        m.add("a é ü");
        let open = |m: &FontMaker| fl_doc::boards::active_artboard(m.store.borrow().doc())["name"].as_str().unwrap().to_string();
        assert_eq!(open(&m), "é");
        assert_eq!(fl_doc::boards::artboards_of(m.store.borrow().doc()).len(), 97);
        m.add("é");
        assert_eq!(fl_doc::boards::artboards_of(m.store.borrow().doc()).len(), 97);
    }

    #[test]
    fn a_new_font_is_shown_off_once_and_other_drawings_never() {
        let ctx = egui::Context::default();
        let m = maker();
        for _ in 0..10 {
            m.frame(true, &ctx);
        }
        let asks = std::mem::take(&mut *m.boards.asks.borrow_mut());
        assert!(matches!(asks[..], [Ask::Panel("font"), Ask::FitAll]), "{}", asks.len());
        let plain = fl_doc::new_doc::new_doc(&Default::default());
        m.store.borrow_mut().load(plain, Blobs::new(), None, None);
        m.frame(true, &ctx);
        assert!(m.boards.asks.borrow().is_empty());
        assert!(m.now(&m.store.borrow()).is_none());
    }
}

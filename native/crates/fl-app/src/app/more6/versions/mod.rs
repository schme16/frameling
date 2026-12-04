//! Save a version... and Versions... (`src/io/versions.ts`, `VersionsDialog.tsx`): copies of the open drawing taken now and then (every ten
//! minutes while it changes, each time you save, and when you ask), kept so you can look back and bring one back. This file is what
//! happens (taking one, bringing one back, the timer); `library.rs` is the folder, `rules.rs` the keep-or-drop rules and the words,
//! `window.rs` the two windows.

pub mod library;
pub mod rules;
mod window;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use fl_doc::choices::{ChoiceDef, ChoiceOption, Choices};
use fl_doc::store::{Store, UiPatch, UpdateOpts};
use fl_format::blobs::Blobs;
use fl_format::load::{load_file, Loaded};
use fl_format::save::{save_file, SaveOptions};
use jiff::tz::TimeZone;
use serde_json::Value;

use self::library::Library;
use self::rules::*;
use crate::app::ask::{Action, Kind, Queue, ToastOpts};
use crate::app::files::ctl::{After, HostAction};
use crate::app::files::saver::{iso_now, preview_png};
use crate::app::files::words::Clock;
use crate::app::shell::commands::{CommandTable, Handler};

/// How a version comes back, asked the first time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum How {
    InPlace,
    Copy,
}

pub const RESTORE_CHOICE: &str = "versions.restore";

/// The answer to "how should a version come back?" is asked once and remembered.
pub fn register_restore_choice(choices: &Choices) {
    let mut place = ChoiceOption::new("in-place", "Replace my drawing");
    place.detail = Some("The version takes the place of what is open now. A copy of how it is now is kept first, and Undo puts it back.".into());
    let mut copy = ChoiceOption::new("copy", "Open it as a new drawing");
    copy.detail = Some("Your drawing stays as it is. The version opens beside it, unsaved, as a copy.".into());
    let mut def = ChoiceDef::new(RESTORE_CHOICE, "Bringing a version back", "How would you like the version to come back?", vec![place, copy], "in-place", "Files");
    def.must_ask = Some(true);
    def.help = Some("version-history".into());
    choices.register_choice(def);
}

/// What a taken version was for, so the toast can say the right thing.
enum Want {
    Named,
    Quiet,
}

struct Taking {
    rx: Receiver<Option<VersionMeta>>,
    want: Want,
}

pub struct Versions {
    store: Rc<RefCell<Store>>,
    lib: Option<Library>,
    asks: Queue,
    choices: Choices,
    pub save_open: Rc<Cell<bool>>,
    pub list_open: Rc<Cell<bool>>,
    tz: TimeZone,
    clock: Clock,
    taking: Vec<Taking>,
    /// What the drawing was when the last version was taken (or it was opened): `doc_version`, the drawing's id, and when.
    baseline: Option<(u64, String, f64)>,
    last_tick: Instant,
    was_dirty: bool,
    /// A version someone asked to bring back, and the way the question was answered.
    restore_for: Option<VersionMeta>,
    answer: Rc<Cell<Option<How>>>,
    /// A change in the library the open window should look again for.
    changed: u64,
    w: window::State,
}

impl Versions {
    pub fn new(store: Rc<RefCell<Store>>, choices: Choices, asks: Queue) -> Versions {
        register_restore_choice(&choices);
        Versions {
            store,
            lib: Library::standard(),
            asks,
            choices,
            save_open: Rc::default(),
            list_open: Rc::default(),
            tz: TimeZone::system(),
            clock: Clock::from_env(),
            taking: Vec::new(),
            baseline: None,
            last_tick: Instant::now(),
            was_dirty: false,
            restore_for: None,
            answer: Rc::default(),
            changed: 1,
            w: window::State::default(),
        }
    }

    pub fn register(&self, table: &mut CommandTable) {
        let (s, l) = (self.save_open.clone(), self.list_open.clone());
        table.register("file.saveVersion", Handler::new(move || s.set(true)));
        table.register("file.versions", Handler::new(move || l.set(true)));
    }

    fn say(&self, msg: &str, kind: Kind, action: Option<Action>) {
        self.asks.toast(msg, ToastOpts { kind: Some(kind), action, ..Default::default() });
    }

    fn doc_id(&self) -> String {
        self.store.try_borrow().map(|s| fl_doc::jv::s_or_empty(&s.root_doc(), "id").to_string()).unwrap_or_default()
    }

    fn now() -> f64 {
        crate::app::files::disk::now_ms()
    }

    /// Says the drawing as it is now needs no automatic version (just opened, or one was just taken).
    pub fn mark_baseline(&mut self) {
        if let Ok(s) = self.store.try_borrow() {
            self.baseline = Some((s.doc_version, fl_doc::jv::s_or_empty(&s.root_doc(), "id").to_string(), Self::now()));
        }
    }

    fn changed_since_baseline(&self) -> bool {
        match (&self.baseline, self.store.try_borrow()) {
            (Some((v, id, _)), Ok(s)) => *v != s.doc_version || *id != fl_doc::jv::s_or_empty(&s.root_doc(), "id"),
            _ => false,
        }
    }

    /// Takes a version of the open drawing (or of `of`, an earlier state of it). Named ones are kept until deleted; automatic ones are
    /// tidied away. The work is done on a thread; the answer comes back through `poll`.
    pub fn take(&mut self, ctx: &egui::Context, name: Option<String>, reason: &str, of: Option<(Value, Blobs)>) {
        let Some(lib) = self.lib.clone() else {
            return self.say("That version couldn't be kept. Please try again.", Kind::Error, None);
        };
        let (doc, blobs) = match of {
            Some(x) => x,
            None => {
                let Ok(s) = self.store.try_borrow() else { return };
                (s.root_doc().into_owned(), s.blobs.clone())
            }
        };
        let now = Self::now();
        let want = if name.is_some() { Want::Named } else { Want::Quiet };
        let (reason, tz) = (reason.to_string(), self.tz.clone());
        let (tx, rx) = channel();
        let wake = ctx.clone();
        std::thread::Builder::new()
            .name("version".into())
            .spawn(move || {
                let _ = tx.send(make_version(&lib, &doc, &blobs, name, &reason, now, &tz));
                wake.request_repaint();
            })
            .ok();
        self.taking.push(Taking { rx, want });
        self.mark_baseline();
    }

    /// Each frame: what the threads finished, the timer, a save that happened, and the windows.
    pub fn frame(&mut self, ctx: &egui::Context, shell: &mut crate::app::shell::Shell, files: &mut crate::app::files::ctl::Files, acts: &mut Vec<HostAction>) {
        // Taken versions that finished.
        let mut i = 0;
        while i < self.taking.len() {
            match self.taking[i].rx.try_recv() {
                Err(TryRecvError::Empty) => i += 1,
                r => {
                    let t = self.taking.remove(i);
                    self.changed += 1;
                    if let (Ok(Some(v)), Want::Named) = (&r, &t.want) {
                        let open = self.list_open.clone();
                        self.say(&format!("Version \"{}\" kept. Find it in File > Versions...", v.name.clone().unwrap_or_default()), Kind::Success, Some(Action::new("Show", move || open.set(true))));
                    } else if matches!(r, Ok(None) | Err(_)) && matches!(t.want, Want::Named) {
                        self.say("That version couldn't be kept. Please try again.", Kind::Error, None);
                    }
                }
            }
        }
        // The timer, and a save: an automatic version when the drawing changed since the last one and it has been long enough.
        if self.baseline.is_none() || self.doc_id() != self.baseline.as_ref().map(|b| b.1.clone()).unwrap_or_default() && self.store.try_borrow().is_ok_and(|s| s.nested_tag().is_none()) {
            self.mark_baseline();
        }
        let dirty = self.store.try_borrow().map(|s| s.ui().dirty).unwrap_or(false);
        let saved = self.was_dirty && !dirty && self.store.try_borrow().is_ok_and(|s| s.ui().file_path.is_some());
        self.was_dirty = dirty;
        let nested = self.store.try_borrow().map(|s| s.nested_tag().is_some()).unwrap_or(true);
        if saved && !nested && self.changed_since_baseline() {
            self.take(ctx, None, "save", None);
        } else if self.last_tick.elapsed() >= Duration::from_secs(60) {
            self.last_tick = Instant::now();
            let due = self.baseline.as_ref().is_some_and(|b| Self::now() - b.2 >= VERSION_EVERY_MS);
            if due && !nested && self.changed_since_baseline() {
                self.take(ctx, None, "timer", None);
            }
        }
        ctx.request_repaint_after(Duration::from_secs(60));
        // A way to bring one back, once it was answered.
        if let Some(how) = self.answer.take() {
            if let Some(v) = self.restore_for.take() {
                match how {
                    How::InPlace => self.restore_in_place(ctx, &v),
                    How::Copy => self.open_as_copy(&v, files, shell, acts),
                }
            }
        }
        window::show(self, ctx, shell);
    }

    /// Brings a version back the way the person chose (asked the first time).
    pub fn restore(&mut self, v: VersionMeta, how: Option<How>) {
        self.restore_for = Some(v);
        match how {
            Some(h) => self.answer.set(Some(h)),
            None => {
                let a = self.answer.clone();
                let _ = self.choices.choose(RESTORE_CHOICE, move |value| a.set(Some(if value == "copy" { How::Copy } else { How::InPlace })));
            }
        }
    }

    fn read(&self, v: &VersionMeta) -> Option<Loaded> {
        self.lib.as_ref()?.read(v).and_then(|b| load_file(&b).ok())
    }

    /// Replaces the open drawing with the version, as one undo step. Keeps a version of how it was first.
    fn restore_in_place(&mut self, ctx: &egui::Context, v: &VersionMeta) {
        let blocked = self.store.try_borrow().map(|s| s.nested_tag().is_some() || fl_doc::jv::truthy(s.doc().get("editing")) && !fl_doc::jv::list(s.doc(), "editing").is_empty()).unwrap_or(true);
        if blocked {
            return self.say("Finish editing the symbol or tile first (press Done), then bring the version back.", Kind::Info, None);
        }
        let Some(loaded) = self.read(v) else {
            return self.say("That version could not be read, so nothing was changed.", Kind::Error, None);
        };
        if self.changed_since_baseline() {
            self.take(ctx, None, "restore", None);
        }
        let label = format!("Bring back version ({})", version_label(v));
        let Ok(mut s) = self.store.try_borrow_mut() else { return };
        bring_in(&mut s, loaded, &label);
        let now_len = fl_doc::jv::f(s.doc(), "length");
        if s.ui().frame >= now_len {
            let last = (now_len - 1.0).max(0.0);
            s.set_ui(UiPatch { frame: Some(last), ..Default::default() });
        }
        let layers = fl_doc::jv::list(s.doc(), "layers");
        let still = s.ui().active_layer_id.as_deref().is_some_and(|a| layers.iter().any(|l| fl_doc::jv::s(l, "id") == Some(a)));
        let next = layers.last().map(|l| fl_doc::jv::s_or_empty(l, "id").to_string());
        if s.ui().active_layer_id.is_some() && !still {
            s.set_ui(UiPatch { active_layer_id: Some(next), selection: Some(vec![]), ..Default::default() });
        } else {
            s.set_ui(UiPatch { selection: Some(vec![]), ..Default::default() });
        }
        drop(s);
        let st = self.store.clone();
        self.say("Version brought back. Press Ctrl+Z to undo it.", Kind::Success, Some(Action::new("Undo", move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.undo();
            }
        })));
        self.mark_baseline();
        self.changed += 1;
    }

    /// Opens the version as a new unsaved drawing with its own history.
    fn open_as_copy(&mut self, v: &VersionMeta, files: &mut crate::app::files::ctl::Files, shell: &mut crate::app::shell::Shell, acts: &mut Vec<HostAction>) {
        let Some(mut loaded) = self.read(v) else {
            return self.say("That version could not be read.", Kind::Error, None);
        };
        let label = version_label(v);
        let after = if label.to_lowercase() == "automatic" { "earlier version".to_string() } else { label };
        if let Value::Object(m) = &mut loaded.doc {
            m.insert("id".into(), Value::String(fl_doc::doc::uid("d")));
            let name = m.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).unwrap_or("Untitled").to_string();
            m.insert("name".into(), Value::String(format!("{name} ({after})")));
        }
        loaded.history = None;
        files.guard(After::Load { path: None, loaded: Box::new(loaded), dirty: true, recent: false, hint: None }, shell, acts);
        self.changed += 1;
    }
}

/// Makes the file, its picture and its place in the library. None when it couldn't be kept.
fn make_version(lib: &Library, doc: &Value, blobs: &Blobs, name: Option<String>, reason: &str, now: f64, tz: &TimeZone) -> Option<VersionMeta> {
    let bytes = save_file(doc, blobs, env!("CARGO_PKG_VERSION"), &iso_now(), &SaveOptions { preview: None, history: None }).ok()?;
    let id = fl_doc::jv::s_or_empty(doc, "id").to_string();
    let thumb = preview_png(doc, blobs, 0.0, &[160.0], 60_000).map(|p| format!("data:image/png;base64,{}", crate::app::files::b64::encode(&p)));
    let salt: String = (0..3).map(|i| (b"abcdefghijklmnopqrstuvwxyz0123456789"[((now as u64).wrapping_mul(2654435761).wrapping_add(i * 7919) % 36) as usize]) as char).collect();
    let mut meta = VersionMeta {
        id: version_file_id(&id, now, &salt),
        doc_id: id,
        taken_at: now,
        name: None,
        reason: None,
        size: bytes.len() as f64,
        thumb,
        frames: Some(fl_doc::jv::f(doc, "length")),
        width: Some(fl_doc::jv::f(doc, "width")),
        height: Some(fl_doc::jv::f(doc, "height")),
    };
    match name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => meta.name = Some(n.chars().take(80).collect()),
        None => meta.reason = Some(if reason.is_empty() { "timer".into() } else { reason.to_string() }),
    }
    let tz = tz.clone();
    lib.keep(meta, &bytes, now, &move |t| day_key(t, &tz))
}

/// Gives a loaded drawing's pixels and sounds keys of their own, so they can't meet (and overwrite) what the open drawing already holds
/// under the same names: Undo needs the old ones exactly as they were.
pub fn rekey_blobs(doc: &mut Value, from: &Blobs, into: &mut Blobs, tag: &str) {
    match doc {
        Value::Object(m) => {
            if m.len() == 1 {
                if let Some(Value::String(k)) = m.get("$blob") {
                    let fresh = format!("{tag}~{k}");
                    if let Some(bytes) = from.get_shared(k) {
                        into.insert(fresh.clone(), bytes.clone());
                    }
                    m.insert("$blob".into(), Value::String(fresh));
                    return;
                }
            }
            for v in m.values_mut() {
                rekey_blobs(v, from, into, tag);
            }
        }
        Value::Array(a) => {
            for v in a {
                rekey_blobs(v, from, into, tag);
            }
        }
        _ => {}
    }
}

/// Puts a loaded drawing in place of the open one, as one undo step, keeping the open drawing's id.
pub fn bring_in(s: &mut Store, loaded: Loaded, label: &str) {
    let tag = format!("v{}", fl_doc::doc::uid("b"));
    let mut next = loaded.doc;
    rekey_blobs(&mut next, &loaded.blobs, &mut s.blobs, &tag);
    let id = fl_doc::jv::s_or_empty(s.doc(), "id").to_string();
    if let Value::Object(m) = &mut next {
        m.insert("id".into(), Value::String(id));
    }
    s.update(label, move |d| *d.root() = next, UpdateOpts::default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn blob_keys_are_made_fresh_and_their_bytes_come_along() {
        let mut from = Blobs::new();
        from.insert("px1".into(), vec![1, 2, 3]);
        from.insert("px2".into(), vec![4]);
        let mut doc = json!({"drawings": {"a": {"pixels": {"$blob": "px1"}}, "b": {"pixels": {"$blob": "px2"}}}, "list": [{"$blob": "px1"}]});
        let mut into = Blobs::new();
        into.insert("px1".into(), vec![9, 9]);
        rekey_blobs(&mut doc, &from, &mut into, "v1");
        assert_eq!(doc["drawings"]["a"]["pixels"]["$blob"], "v1~px1");
        assert_eq!(doc["list"][0]["$blob"], "v1~px1");
        assert_eq!(into.get("v1~px1").unwrap(), &vec![1, 2, 3]);
        assert_eq!(into.get("v1~px2").unwrap(), &vec![4]);
        // What the open drawing held under the same name is exactly as it was.
        assert_eq!(into.get("px1").unwrap(), &vec![9, 9]);
    }

    #[test]
    fn bringing_a_version_in_is_one_undo_step_and_keeps_the_open_drawings_id() {
        let mut s = Store::new(json!({"id": "open", "name": "Now", "width": 10, "height": 10, "length": 2, "layers": [], "drawings": {}}));
        let before = s.doc().clone();
        let loaded = Loaded { doc: json!({"id": "old", "name": "Then", "width": 20, "height": 10, "length": 5, "layers": [], "drawings": {}}), manifest: json!({}), warnings: vec![], blobs: Blobs::new(), history: None };
        bring_in(&mut s, loaded, "Bring back version (Final)");
        assert_eq!(s.doc()["name"], "Then");
        assert_eq!(s.doc()["id"], "open");
        assert_eq!(s.doc()["length"], 5);
        assert_eq!(s.undo_label(), Some("Bring back version (Final)"));
        s.undo();
        assert_eq!(s.doc(), &before);
    }

    #[test]
    fn a_taken_version_is_in_the_library_with_its_picture_and_name() {
        let dir = std::env::temp_dir().join(format!("fl-versions-take-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lib = Library::new(dir.clone());
        let doc = crate::app::files::new_doc::new_doc(&Default::default());
        let id = doc["id"].as_str().unwrap().to_string();
        let now = 1_700_000_000_000.0;
        let m = make_version(&lib, &doc, &Blobs::new(), Some("  Before the big change ".into()), "", now, &TimeZone::UTC).unwrap();
        assert_eq!(m.name.as_deref(), Some("Before the big change"));
        assert!(m.reason.is_none() && m.size > 100.0);
        assert!(m.thumb.as_deref().is_some_and(|t| t.starts_with("data:image/png;base64,")));
        let auto = make_version(&lib, &doc, &Blobs::new(), None, "save", now + 1000.0, &TimeZone::UTC).unwrap();
        assert_eq!(auto.reason.as_deref(), Some("save"));
        let listed = lib.list(&id);
        assert_eq!(listed.len(), 2);
        // The file is an ordinary drawing that opens again.
        let loaded = load_file(&lib.read(&listed[1]).unwrap()).unwrap();
        assert_eq!(loaded.doc["id"].as_str(), Some(id.as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

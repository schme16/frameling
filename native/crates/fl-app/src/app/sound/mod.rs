//! Sound in the native app (`src/audio/`): bringing a sound in (the Sound button, Import sound, a file dropped on the window), the sound
//! rows in the timeline with their waveforms, hearing the sound as the animation plays or you scrub, and the `audio.*` commands. What a
//! sound is and what is done to it lives in `fl-audio`; this is the screen and the keys around it.
//!
//! The pieces: `Sound` (this file) holds the output and the decoded sounds and does the per-frame work; `rows` draws and drives the timeline
//! rows; `commands` registers the commands; `problem` says why a file would not open.

pub mod commands;
pub mod problem;
pub mod room;
pub mod rows;
#[cfg(test)]
pub(crate) mod tests;

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::Arc;

use fl_audio::bank::{Bank, State};
use fl_audio::clips::{clip_gain, mime_for, sound_name, SOUND_EXTENSIONS};
use fl_audio::engine::{Engine, SinkKind};
use fl_audio::follow::{Act, Follower, Tick};
use fl_audio::mixer::VoiceSpec;
use fl_audio::ops;
use fl_doc::store::Store;
use serde_json::Value;

use crate::app::ask::{Kind, ToastOpts};
use crate::app::timeline::edit::Hub;

/// A sound file that has been picked and read, on its way in.
struct Incoming {
    name: String,
    bytes: Vec<u8>,
    /// The frame to start on.
    start: f64,
}

/// A sound being read (decoded) before it is put in the drawing.
struct Waiting {
    key: String,
    name: String,
    mime: String,
    bytes: Arc<Vec<u8>>,
    start: f64,
}

pub struct Sound {
    pub store: Rc<RefCell<Store>>,
    pub hub: Rc<Hub>,
    pub ctx: egui::Context,
    pub bank: Bank,
    /// The sound the commands work on, picked in the timeline. Not in the document, never undone.
    pub picked: Rc<RefCell<Option<String>>>,
    engine: RefCell<Option<Engine>>,
    sink: SinkKind,
    follower: RefCell<Follower>,
    tx: mpsc::Sender<Result<Incoming, String>>,
    rx: mpsc::Receiver<Result<Incoming, String>>,
    waiting: RefCell<Vec<Waiting>>,
    /// The document version the sounds were last asked for at.
    warmed: Cell<u64>,
    last_version: Cell<u64>,
    /// A file dialog is open (a second one is not opened on top).
    picking: Rc<Cell<bool>>,
    counter: Cell<u64>,
    env_done: Cell<bool>,
}

impl Sound {
    pub fn new(ctx: &egui::Context, store: Rc<RefCell<Store>>, hub: Rc<Hub>) -> Rc<Sound> {
        Sound::with_sink(ctx, store, hub, SinkKind::from_env())
    }

    /// The same, with the output named (the tests use a clock that throws the sound away).
    pub fn with_sink(ctx: &egui::Context, store: Rc<RefCell<Store>>, hub: Rc<Hub>, sink: SinkKind) -> Rc<Sound> {
        let (tx, rx) = mpsc::channel();
        let c = ctx.clone();
        Rc::new(Sound {
            store,
            hub,
            ctx: ctx.clone(),
            bank: Bank::new(move || c.request_repaint()),
            picked: Rc::new(RefCell::new(None)),
            engine: RefCell::new(None),
            sink,
            follower: RefCell::new(Follower::new()),
            tx,
            rx,
            waiting: RefCell::new(Vec::new()),
            warmed: Cell::new(u64::MAX),
            last_version: Cell::new(u64::MAX),
            picking: Rc::new(Cell::new(false)),
            counter: Cell::new(0),
            env_done: Cell::new(false),
        })
    }

    // ------------------------------------------------------------ bringing a sound in

    /// Asks for a sound file (a dialog on its own thread, so the window keeps drawing) and adds it.
    pub fn import(&self) {
        // The window lowers the flag when the thread's answer arrives.
        if self.picking.replace(true) {
            return;
        }
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let picked = crate::app::files::picker::Picker::new().set_title("Import sound").add_filter("Sound", &SOUND_EXTENSIONS).pick_file();
            let msg = match picked {
                Some(p) => read_file(&p, 0.0),
                None => Err(String::new()),
            };
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }

    /// Adds a sound from a file already chosen (a file dropped on the window, or named on the command line).
    pub fn import_path(&self, path: &Path, start: f64) {
        let _ = self.tx.send(read_file(path, start));
    }

    /// Is this a sound file, going by its name?
    pub fn is_sound_file(path: &Path) -> bool {
        path.extension().and_then(|e| e.to_str()).is_some_and(|e| SOUND_EXTENSIONS.contains(&e.to_lowercase().as_str()))
    }

    /// `FRAMELING_SOUND=path@frame,path@frame`: sounds to add once a drawing is open (for pictures and clips of the app).
    pub fn apply_env(&self) {
        if self.env_done.replace(true) {
            return;
        }
        let Ok(list) = std::env::var("FRAMELING_SOUND") else { return };
        for item in list.split(',').filter(|s| !s.is_empty()) {
            let (path, start) = match item.rsplit_once('@') {
                Some((p, f)) if f.parse::<f64>().is_ok() => (p, f.parse::<f64>().unwrap_or(0.0) - 1.0),
                _ => (item, 0.0),
            };
            self.import_path(Path::new(path), start);
        }
    }

    /// The per-frame work: bring in what has been read, start reading what the drawing holds, and keep the sound with the playhead.
    pub fn frame(&self, ctx: &egui::Context) {
        self.take_incoming(ctx);
        self.finish_waiting();
        let Ok(store) = self.store.try_borrow() else { return };
        self.warm(&store);
        self.follow(&store);
    }

    fn take_incoming(&self, ctx: &egui::Context) {
        while let Ok(m) = self.rx.try_recv() {
            self.picking.set(false);
            match m {
                Ok(i) => {
                    let n = self.counter.get() + 1;
                    self.counter.set(n);
                    let key = format!("incoming:{n}");
                    let mime = mime_for(&i.name, "");
                    let bytes = Arc::new(i.bytes);
                    self.bank.request(&key, bytes.clone(), &mime);
                    self.waiting.borrow_mut().push(Waiting { key, name: i.name, mime, bytes, start: i.start });
                    ctx.request_repaint();
                }
                Err(why) if why.is_empty() => {}
                Err(why) => self.hub.warn(&why),
            }
        }
    }

    /// Sounds that have finished being read go into the drawing; ones that could not be read say why.
    fn finish_waiting(&self) {
        let ready: Vec<Waiting> = {
            let mut w = self.waiting.borrow_mut();
            let mut done = Vec::new();
            let mut i = 0;
            while i < w.len() {
                if matches!(self.bank.state(&w[i].key), Some(State::Pending) | None) {
                    i += 1;
                } else {
                    done.push(w.remove(i));
                }
            }
            done
        };
        for w in ready {
            match self.bank.state(&w.key) {
                Some(State::Ready(sound)) if sound.duration > 0.0 => self.add(w, sound.duration),
                _ => {
                    self.bank.forget(&w.key);
                    self.hub.warn(&problem::sound_problem(&w.bytes));
                }
            }
        }
    }

    /// Puts a sound in the drawing. When it runs past the last frame, asks (once, then remembers) whether to add frames for it.
    fn add(&self, w: Waiting, duration: f64) {
        let long = ops::runs_long(self.store.borrow().doc(), w.start, duration).is_some();
        let (bank, key) = (self.bank.clone(), w.key.clone());
        let picked = self.picked.clone();
        let job = move |store: &mut Store, hub: &Rc<Hub>, answer: &str| {
            let name = sound_name(&w.name);
            let id = ops::add_sound(store, (*w.bytes).clone(), &w.name, &w.mime, w.start, duration, answer == "extend");
            bank.share(&key, &ops::blob_key(&id));
            bank.forget(&key);
            *picked.borrow_mut() = Some(id);
            hub.asks.toast(&format!("Added \"{name}\" to the timeline. Drag it to line it up."), ToastOpts { kind: Some(Kind::Success), duration_ms: Some(6000), ..Default::default() });
        };
        if long && self.hub.choices.get_choice_def("audio.longSound").is_some() {
            self.hub.ask("audio.longSound", None, false, job);
        } else {
            let hub = self.hub.clone();
            self.hub.defer(Box::new(move |store, _| job(store, &hub, "keep")));
        }
        // The question may be answered at once; do what it left.
        if let Ok(mut s) = self.store.try_borrow_mut() {
            self.hub.run_pending(&mut s);
        }
    }

    // ------------------------------------------------------------ the sounds of the drawing

    /// The bank key a clip's bytes are known by (the blob key).
    pub fn key_of(clip: &Value) -> Option<String> {
        clip.get("data").and_then(|d| d.get("$blob")).and_then(Value::as_str).map(str::to_string)
    }

    /// Starts reading every sound the drawing holds, so playing never waits on it.
    fn warm(&self, store: &Store) {
        if self.warmed.get() == store.doc_version {
            return;
        }
        self.warmed.set(store.doc_version);
        let keys: Vec<String> = fl_doc::jv::list(store.doc(), "audio").iter().filter_map(Self::key_of).collect();
        let waiting: Vec<String> = self.waiting.borrow().iter().map(|w| w.key.clone()).collect();
        self.bank.retain(|k| keys.iter().any(|x| x == k) || waiting.iter().any(|x| x == k));
        for c in fl_doc::jv::list(store.doc(), "audio") {
            let Some(key) = Self::key_of(c) else { continue };
            if self.bank.state(&key).is_none() {
                if let Some(bytes) = store.blobs.get_shared(&key) {
                    self.bank.request(&key, bytes.clone(), c.get("mime").and_then(Value::as_str).unwrap_or("audio/wav"));
                }
            }
        }
    }

    // ------------------------------------------------------------ hearing it

    fn engine<R>(&self, f: impl FnOnce(&Engine) -> R) -> R {
        let mut e = self.engine.borrow_mut();
        let eng = e.get_or_insert_with(|| Engine::start(self.sink.clone()));
        f(eng)
    }

    /// Rings a chime (the Timers panel) at `gain` (0 to 1), on top of whatever else is sounding.
    pub fn ring(&self, kind: fl_audio::chime::Chime, gain: f64) {
        let sound = Arc::new(fl_audio::chime::chime(kind, gain));
        self.engine(|e| e.start_voices(fl_audio::mixer::Group::Snippet, &[VoiceSpec { sound, delay: 0.0, offset: 0.0, gain: 1.0, length: None }]));
    }

    /// Which output is in use, once it has been opened.
    #[allow(dead_code)]
    pub fn output(&self) -> Option<fl_audio::engine::Running> {
        self.engine.borrow().as_ref().map(|e| e.running.clone())
    }

    /// How many voices are sounding now (for tests and pictures).
    #[allow(dead_code)]
    pub fn voices(&self) -> usize {
        self.engine.borrow().as_ref().map(|e| e.voice_count()).unwrap_or(0)
    }

    fn follow(&self, store: &Store) {
        let doc = store.doc();
        let clips = fl_doc::jv::list(doc, "audio");
        let ui = store.ui();
        let doc_changed = self.last_version.replace(store.doc_version) != store.doc_version;
        // Nothing to hear and nothing sounding: keep the playhead known and leave the device alone.
        if clips.is_empty() && self.engine.borrow().is_none() {
            self.follower.borrow_mut().reset(ui.frame);
            return;
        }
        let scrub_on = self.hub.choices.current_choice("audio.scrub").as_deref() != Some("off");
        let now = self.engine.borrow().as_ref().map(|e| e.clock()).unwrap_or(0.0);
        let duration_of = |_: usize, c: &Value| Self::key_of(c).and_then(|k| self.bank.ready(&k)).map(|s| s.duration).unwrap_or(0.0);
        let tick = Tick { clips, fps: fl_doc::jv::f_or(doc, "fps", 12.0), frame: ui.frame, playing: ui.playing, doc_changed, editing: doc.get("editing").and_then(Value::as_array).is_some_and(|e| !e.is_empty()), scrub_on, now, duration_of: &duration_of };
        let acts = self.follower.borrow_mut().step(&tick);
        for act in acts {
            match act {
                Act::Stop(g) => {
                    if let Some(e) = self.engine.borrow().as_ref() {
                        e.stop(g);
                    }
                }
                Act::Start { group, plans, snippet } => {
                    let specs: Vec<VoiceSpec> = plans
                        .iter()
                        .filter_map(|p| {
                            let clip = &clips[p.index];
                            let sound = Self::key_of(clip).and_then(|k| self.bank.ready(&k))?;
                            Some(VoiceSpec { sound: sound.decoded.clone(), delay: p.delay, offset: p.offset, gain: clip_gain(clip), length: snippet })
                        })
                        .collect();
                    if !specs.is_empty() {
                        self.engine(|e| e.start_voices(group, &specs));
                    }
                }
            }
        }
    }
}

fn read_file(path: &Path, start: f64) -> Result<Incoming, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Sound".to_string());
    match std::fs::read(path) {
        Ok(bytes) => Ok(Incoming { name, bytes, start }),
        Err(e) => Err(format!("That file couldn't be opened: {e}")),
    }
}

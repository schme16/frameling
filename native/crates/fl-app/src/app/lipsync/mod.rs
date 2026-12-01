//! Lip sync in the native app (`src/lipsync/`): Auto lip sync (listen to a sound and put a mouth on every frame of the talking), the
//! Lip sync panel (the mouth on each frame around the playhead, and a button for every mouth to change it by hand) and Name a symbol's
//! frames (what makes a symbol a mouth). The listening, the typed line and writing mouths onto a layer are `fl-lipsync`, held to goldens
//! from today's TypeScript; this is the screen and the commands around it.

pub mod commands;
pub mod dialogs;
pub mod panel;
pub mod thumbs;
#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc;

use fl_audio::bank::State as SoundState;
use fl_doc::store::{Store, UiPatch};
use fl_lipsync::analysis::{guess_mouths, MouthOptions};
use fl_lipsync::apply::{apply_mouths, is_mouth_layer};
use fl_lipsync::chart::Mouth;
use fl_lipsync::words::expected_from_text;
use serde_json::Value;

use crate::app::ask::{Action, Kind, ToastOpts};
use crate::app::dock::state::DockModel;
use crate::app::sound::Sound;
use crate::app::timeline::edit::Hub;

/// The frames a sound covers inside the animation: where they start and how many there are (0 when none fit).
pub fn sound_frames(start: f64, duration: f64, fps: f64, doc_length: f64) -> (f64, f64) {
    let total = ((duration * fps - 1e-9).ceil()).max(1.0);
    let first = start.max(0.0);
    let end = doc_length.min(start + total);
    (first, (end - first).max(0.0))
}

/// The mono samples for the frames a sound covers inside the animation.
pub fn samples_for(mono: &[f32], rate: f64, start: f64, fps: f64) -> Vec<f32> {
    let skip = if start < 0.0 { (((-start / fps) * rate) + 0.5).floor() as usize } else { 0 };
    mono[skip.min(mono.len())..].to_vec()
}

/// A listening that is under way.
struct Pending {
    clip_id: String,
    layer_id: String,
    text: String,
}

struct Running {
    rx: mpsc::Receiver<Result<(Vec<Mouth>, f64, f64), String>>,
    clip_name: String,
    layer_id: String,
}

pub struct LipSync {
    pub store: Rc<RefCell<Store>>,
    pub hub: Rc<Hub>,
    pub sound: Rc<Sound>,
    pub dock: Rc<RefCell<DockModel>>,
    ctx: egui::Context,
    /// The line typed for each sound, kept for the session so running it again does not mean typing it again.
    pub typed: RefCell<HashMap<String, String>>,
    pub dialog: RefCell<Option<dialogs::Dialog>>,
    pending: RefCell<Option<Pending>>,
    running: RefCell<Option<Running>>,
    /// "Go to the next frame after each pick" in the panel.
    pub next_after_pick: Cell<bool>,
}

impl LipSync {
    pub fn new(ctx: &egui::Context, store: Rc<RefCell<Store>>, hub: Rc<Hub>, sound: Rc<Sound>, dock: Rc<RefCell<DockModel>>) -> Rc<LipSync> {
        Rc::new(LipSync { store, hub, sound, dock, ctx: ctx.clone(), typed: RefCell::new(HashMap::new()), dialog: RefCell::new(None), pending: RefCell::new(None), running: RefCell::new(None), next_after_pick: Cell::new(false) })
    }

    fn in_symbol(doc: &Value) -> bool {
        doc.get("editing").and_then(Value::as_array).is_some_and(|e| !e.is_empty())
    }

    /// Works out which sound and layer to use, asking only when there is more than one of either.
    pub fn start(&self, force_ask: bool) {
        let (doc, active) = {
            let Ok(st) = self.store.try_borrow() else { return };
            (st.doc().clone(), st.ui().active_layer_id.clone())
        };
        if Self::in_symbol(&doc) {
            self.hub.warn("Go back to the scene first (press Done at the top of the canvas), then lip sync.");
            return;
        }
        let clips = fl_doc::jv::list(&doc, "audio");
        if clips.is_empty() {
            let hub = self.hub.clone();
            self.hub.asks.toast("Add a sound first, then Frameling can match a mouth to it.", ToastOpts { kind: Some(Kind::Warn), action: Some(Action::new("Import sound", move || hub.run_command("audio.import"))), duration_ms: Some(8000), ..Default::default() });
            return;
        }
        let layers = fl_lipsync::apply::mouth_layers(&doc);
        if layers.is_empty() {
            let hub = self.hub.clone();
            self.hub.asks.toast("There's no mouth to move yet. Start from the Lip sync template, or give a symbol's frames names like A, E, O.", ToastOpts { kind: Some(Kind::Warn), action: Some(Action::new("Show templates", move || hub.run_command("file.new"))), duration_ms: Some(8000), ..Default::default() });
            return;
        }
        let layer = fl_lipsync::apply::pick_mouth_layer(&doc, active.as_deref()).map(|l| l["id"].as_str().unwrap_or("").to_string()).unwrap_or_default();
        if !force_ask && clips.len() == 1 && layers.len() == 1 {
            let id = clips[0]["id"].as_str().unwrap_or("").to_string();
            let said = self.typed.borrow().get(&id).cloned().unwrap_or_default();
            self.go(&id, &layer, &said);
            return;
        }
        // Several sounds or mouths: if one is picked or active, still ask once so nobody lip syncs the wrong one.
        let picked = self.sound.picked.borrow().clone();
        let clip_id = picked.filter(|p| clips.iter().any(|c| c["id"] == p.as_str())).unwrap_or_else(|| clips[0]["id"].as_str().unwrap_or("").to_string());
        let text = self.typed.borrow().get(&clip_id).cloned().unwrap_or_default();
        *self.dialog.borrow_mut() = Some(dialogs::Dialog::Picker(dialogs::Picker { clip_id, layer_id: layer, text }));
    }

    /// Listens to a sound and writes the mouths on a layer: when the sound is read, on its own thread, then one undo step.
    pub fn go(&self, clip_id: &str, layer_id: &str, text: &str) {
        *self.pending.borrow_mut() = Some(Pending { clip_id: clip_id.to_string(), layer_id: layer_id.to_string(), text: text.to_string() });
        self.ctx.request_repaint();
    }

    /// The per-frame work: start listening once the sound is read, and write the mouths when it is done.
    pub fn frame(&self) {
        self.begin();
        self.finish();
    }

    /// Is it listening now?
    #[allow(dead_code)]
    pub fn busy(&self) -> bool {
        self.pending.borrow().is_some() || self.running.borrow().is_some()
    }

    fn begin(&self) {
        let Some(p) = self.pending.borrow().as_ref().map(|p| (p.clip_id.clone(), p.layer_id.clone(), p.text.clone())) else { return };
        let (clip_id, layer_id, text) = p;
        let doc = match self.store.try_borrow() {
            Ok(st) => st.doc().clone(),
            Err(_) => return,
        };
        let clip = fl_doc::jv::list(&doc, "audio").iter().find(|c| c["id"] == clip_id.as_str()).cloned();
        let Some(clip) = clip else {
            *self.pending.borrow_mut() = None;
            self.hub.warn("That sound is not in the animation any more.");
            return;
        };
        let layer = fl_doc::doc::find_layer(&doc, Some(&layer_id));
        if !layer.is_some_and(|l| is_mouth_layer(&doc, Some(l))) {
            *self.pending.borrow_mut() = None;
            self.hub.warn("That layer has no mouth on it.");
            return;
        }
        let Some(key) = Sound::key_of(&clip) else {
            *self.pending.borrow_mut() = None;
            return;
        };
        let sound = match self.sound.bank.state(&key) {
            Some(SoundState::Ready(s)) => s,
            Some(SoundState::Failed(_)) => {
                *self.pending.borrow_mut() = None;
                self.hub.warn("This computer couldn't read that sound, so there was nothing to listen to.");
                return;
            }
            // Still being read: wait for the next frame.
            _ => return,
        };
        *self.pending.borrow_mut() = None;
        let (fps, length) = (fl_doc::jv::f_or(&doc, "fps", 12.0), fl_doc::jv::f_or(&doc, "length", 1.0));
        let start = clip.get("start").and_then(Value::as_f64).unwrap_or(0.0);
        let (first, frames) = sound_frames(start, sound.duration, fps, length);
        if frames == 0.0 {
            self.hub.warn("The sound sits outside the animation. Drag it onto the frames, or make the animation longer.");
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        let decoded = sound.decoded.clone();
        std::thread::spawn(move || {
            let said = text.trim().to_string();
            let expected = if said.is_empty() { None } else { Some(expected_from_text(&said)) };
            let mono = decoded.mono();
            let samples = samples_for(&mono, decoded.rate as f64, start, fps);
            let opts = MouthOptions { text: Some(said), expected, ..Default::default() };
            let mouths = guess_mouths(&samples, decoded.rate as f64, fps, frames as usize, &opts);
            let _ = tx.send(Ok((mouths, first, frames)));
            ctx.request_repaint();
        });
        *self.running.borrow_mut() = Some(Running { rx, clip_name: clip.get("name").and_then(Value::as_str).unwrap_or("Sound").to_string(), layer_id });
    }

    fn finish(&self) {
        let done = {
            let r = self.running.borrow();
            let Some(run) = r.as_ref() else { return };
            match run.rx.try_recv() {
                Ok(m) => Some(m),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err("The listening stopped before it finished.".to_string())),
            }
        };
        let Some(run) = self.running.borrow_mut().take() else { return };
        let (mouths, first, frames) = match done {
            Some(Ok(m)) => m,
            Some(Err(why)) => {
                self.hub.warn(&why);
                return;
            }
            None => return,
        };
        let mut keys = 0;
        let Ok(mut st) = self.store.try_borrow_mut() else { return };
        st.update(&format!("Lip sync \"{}\"", run.clip_name), |d| keys = apply_mouths(d, &run.layer_id, first, &mouths), Default::default());
        if keys == 0 {
            drop(st);
            self.hub.warn("Nothing could be written to that layer.");
            return;
        }
        st.set_ui(UiPatch { frame: Some(first), playing: Some(false), ..Default::default() });
        drop(st);
        self.dock.borrow_mut().show_panel("lipsync");
        let store = self.store.clone();
        self.hub.asks.toast(
            &format!("Lip sync done: {keys} mouth keys over {} frames. Play it, then fix any mouth in the Lip sync panel.", fl_geom::js::num_to_string(frames)),
            ToastOpts {
                kind: Some(Kind::Success),
                action: Some(Action::new("Undo", move || {
                    if let Ok(mut s) = store.try_borrow_mut() {
                        s.undo();
                    }
                })),
                duration_ms: Some(10000),
                ..Default::default()
            },
        );
    }
}

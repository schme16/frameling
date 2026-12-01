//! The sounds of the open drawing, decoded once each (`src/audio/decode.ts`): a sound's bytes are read on a worker thread the first
//! time it is asked for, and the samples and the waveform peaks are kept for the playback, the timeline and lip sync. Asking again for
//! the same sound costs nothing, and an edit that moves or changes the volume of a clip never reads it again, because the bytes
//! (found by their blob key) are the same.

use crate::decode::{decode, Decoded};
use crate::peaks::{compute_peaks, PEAKS_PER_SECOND};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A sound that has been read.
pub struct Sound {
    pub decoded: Arc<Decoded>,
    /// Loudest sample in each 2.5 ms, 0 to 255.
    pub peaks: Vec<u8>,
    pub duration: f64,
}

#[derive(Clone)]
pub enum State {
    Pending,
    Ready(Arc<Sound>),
    /// Why it could not be read.
    Failed(String),
}

type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct Bank {
    inner: Arc<Mutex<HashMap<String, State>>>,
    wake: Wake,
    /// Moves each time a sound finishes, so the timeline knows to draw again.
    version: Arc<std::sync::atomic::AtomicU64>,
}

impl Bank {
    /// `wake` is called when a sound finishes (ask for another frame).
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Bank {
        Bank { inner: Arc::new(Mutex::new(HashMap::new())), wake: Arc::new(wake), version: Arc::new(std::sync::atomic::AtomicU64::new(0)) }
    }

    pub fn version(&self) -> u64 {
        self.version.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Starts reading a sound if it isn't known yet. `key` names the bytes (the blob key); `hint` is the media type or file name.
    pub fn request(&self, key: &str, bytes: Arc<Vec<u8>>, hint: &str) {
        {
            let Ok(mut m) = self.inner.lock() else { return };
            if m.contains_key(key) {
                return;
            }
            m.insert(key.to_string(), State::Pending);
        }
        let (inner, wake, version, key, hint) = (self.inner.clone(), self.wake.clone(), self.version.clone(), key.to_string(), hint.to_string());
        let _ = std::thread::Builder::new().name("frameling-decode".into()).spawn(move || {
            let result = decode((*bytes).clone(), Some(&hint));
            let state = match result {
                Ok(d) => {
                    let peaks = {
                        let chans: Vec<&[f32]> = d.channels.iter().map(Vec::as_slice).collect();
                        compute_peaks(&chans, d.rate as f64, PEAKS_PER_SECOND)
                    };
                    let duration = d.duration();
                    State::Ready(Arc::new(Sound { decoded: Arc::new(d), peaks, duration }))
                }
                Err(why) => State::Failed(why),
            };
            if let Ok(mut m) = inner.lock() {
                m.insert(key, state);
            }
            version.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            wake();
        });
    }

    /// Reads a sound now and waits (for lip sync, tests and the command line).
    pub fn request_now(&self, key: &str, bytes: Arc<Vec<u8>>, hint: &str) -> State {
        self.request(key, bytes, hint);
        loop {
            match self.state(key) {
                Some(State::Pending) | None => std::thread::sleep(std::time::Duration::from_millis(5)),
                Some(s) => return s,
            }
        }
    }

    pub fn state(&self, key: &str) -> Option<State> {
        self.inner.lock().ok().and_then(|m| m.get(key).cloned())
    }

    /// Lets a sound that is already read answer to a second key too (a sound just added to the drawing is known by its clip).
    pub fn share(&self, from: &str, to: &str) {
        if let Ok(mut m) = self.inner.lock() {
            if let Some(s) = m.get(from).cloned() {
                m.entry(to.to_string()).or_insert(s);
            }
        }
    }

    /// Lets go of one sound.
    pub fn forget(&self, key: &str) {
        if let Ok(mut m) = self.inner.lock() {
            m.remove(key);
        }
    }

    /// Lets go of every sound `keep` says no to (the ones the drawing no longer holds), so a long session doesn't pile them up. A sound
    /// still being read is left alone.
    pub fn retain(&self, keep: impl Fn(&str) -> bool) {
        if let Ok(mut m) = self.inner.lock() {
            m.retain(|k, v| matches!(v, State::Pending) || keep(k));
        }
    }

    /// The sound, if it has been read.
    pub fn ready(&self, key: &str) -> Option<Arc<Sound>> {
        match self.state(key) {
            Some(State::Ready(s)) => Some(s),
            _ => None,
        }
    }
}

//! Taking a copy of the open drawing so a worker can save it while the window keeps turning.
//!
//! A big drawing is a lot of memory to copy (the document as text-shaped data, and every pixel layer's bytes), and a copy made all
//! at once in one frame would hold the window for as long as it takes. So the copy is made a slice at a time: each frame the job
//! copies for about three milliseconds and hands the rest to the next frame. The drawing may change between frames, and a copy
//! stitched from before and after would not be a drawing that ever existed, so the job looks at the store's `doc_version` each
//! time and starts over when it moved. A drawing being drawn on is copied when the pen lifts.

use fl_doc::store::Store;
use fl_format::history::Step;
use fl_format::load::Blobs;
use serde_json::Value;
use std::time::{Duration, Instant};

/// How long one frame spends copying.
pub const SLICE: Duration = Duration::from_millis(3);
/// How long one frame spends copying when nobody is touching the window: the copy is over about four times sooner, and the first thing
/// done (a key, a click, a move of the pointer) takes the next frame back to `SLICE`.
pub const IDLE_SLICE: Duration = Duration::from_millis(12);
/// How long the window must have been left alone before the longer slices begin.
pub const LEFT_ALONE_FOR: f64 = 0.5;

/// How long this frame's slice is, given how many seconds the window has been left alone.
pub fn slice_for(alone_for: f64) -> Duration {
    if alone_for > LEFT_ALONE_FOR { IDLE_SLICE } else { SLICE }
}
/// A container with more children than this is copied child by child, not in one go.
const SPLIT_OVER: usize = 96;
/// How deep the splitting goes (the root is depth 0).
const SPLIT_DEPTH: usize = 4;
/// Pixel layers are copied in pieces of this many bytes, so one big layer does not take a frame whole.
const CHUNK: usize = 2 * 1024 * 1024;

/// The undo and redo steps, the way the store hands them out.
pub type Steps = (Vec<Step>, Vec<Step>);

/// A whole copy: everything a save needs, owned, so it can go to another thread.
pub struct Snapshot {
    pub doc: Value,
    pub blobs: Blobs,
    pub steps: Option<Steps>,
    /// The store's `doc_version` it was taken at. Whoever gets the result compares it to know if more was drawn since.
    pub version: u64,
    /// The playhead when it was taken, for the little picture that goes in the file.
    pub frame: f64,
    /// How many frames the copy took, and the longest slice (milliseconds), for the timing report.
    pub slices: u32,
    pub worst_slice_ms: f64,
    pub restarts: u32,
}

#[derive(Clone, Debug)]
enum Seg {
    Key(String),
    Index(usize),
}

pub enum Progress {
    /// Not finished: ask again next frame.
    More,
    /// The drawing changed while it was being copied. The job has started over.
    Restarted,
    Done(Box<Snapshot>),
}

/// A copy in the making.
pub struct SnapJob {
    version: u64,
    want_history: bool,
    frame: f64,
    skeleton: Value,
    leaves: Vec<Vec<Seg>>,
    next_leaf: usize,
    keys: Vec<String>,
    next_key: usize,
    /// The big blob being copied in pieces: its key, and the bytes so far.
    partial: Option<(String, Vec<u8>)>,
    blobs: Blobs,
    slices: u32,
    worst: Duration,
    restarts: u32,
    /// A copy that had to be made whole (a tile open for editing): handed back by the first `step`.
    whole: Option<Snapshot>,
}

fn at<'a>(v: &'a Value, path: &[Seg]) -> Option<&'a Value> {
    let mut cur = v;
    for s in path {
        cur = match (s, cur) {
            (Seg::Key(k), Value::Object(m)) => m.get(k)?,
            (Seg::Index(i), Value::Array(a)) => a.get(*i)?,
            _ => return None,
        };
    }
    Some(cur)
}

fn at_mut<'a>(v: &'a mut Value, path: &[Seg]) -> Option<&'a mut Value> {
    let mut cur = v;
    for s in path {
        cur = match (s, cur) {
            (Seg::Key(k), Value::Object(m)) => m.get_mut(k)?,
            (Seg::Index(i), Value::Array(a)) => a.get_mut(*i)?,
            _ => return None,
        };
    }
    Some(cur)
}

/// Lays out what to copy: the containers that are copied child by child become empty shells (keeping their order), and every other
/// value becomes a leaf, copied whole.
fn plan(v: &Value, path: &mut Vec<Seg>, depth: usize, leaves: &mut Vec<Vec<Seg>>) -> Value {
    let kids = match v {
        Value::Object(m) => m.len(),
        Value::Array(a) => a.len(),
        _ => 0,
    };
    if !(depth == 0 || (kids > SPLIT_OVER && depth < SPLIT_DEPTH)) {
        leaves.push(path.clone());
        return Value::Null;
    }
    match v {
        Value::Object(m) => {
            let mut out = serde_json::Map::new();
            for (k, child) in m {
                path.push(Seg::Key(k.clone()));
                let shell = plan(child, path, depth + 1, leaves);
                path.pop();
                out.insert(k.clone(), shell);
            }
            Value::Object(out)
        }
        Value::Array(a) => {
            let mut out = Vec::with_capacity(a.len());
            for (i, child) in a.iter().enumerate() {
                path.push(Seg::Index(i));
                out.push(plan(child, path, depth + 1, leaves));
                path.pop();
            }
            Value::Array(out)
        }
        _ => {
            leaves.push(path.clone());
            Value::Null
        }
    }
}

impl SnapJob {
    /// Starts a copy. Planning looks only at the top few levels of the document, so it is quick.
    pub fn begin(store: &Store, want_history: bool, restarts: u32) -> SnapJob {
        let began = Instant::now();
        let frame = store.ui().frame;
        let version = store.doc_version;
        let mut job = SnapJob { version, want_history, frame, skeleton: Value::Null, leaves: Vec::new(), next_leaf: 0, keys: Vec::new(), next_key: 0, partial: None, blobs: Blobs::new(), slices: 0, worst: Duration::ZERO, restarts, whole: None };
        // A tile open for editing: the saved drawing is the one around it with the tile put back in, which is made whole.
        if store.nested_tag().is_some() {
            job.whole = Some(Snapshot { doc: store.root_doc().into_owned(), blobs: store.blobs.clone(), steps: None, version, frame, slices: 1, worst_slice_ms: 0.0, restarts });
            return job;
        }
        job.skeleton = plan(store.doc(), &mut Vec::new(), 0, &mut job.leaves);
        job.keys = store.blobs.keys().cloned().collect();
        job.note(began);
        job
    }

    /// Copies for one slice. Call once a frame until it says Done.
    pub fn step(&mut self, store: &Store, budget: Duration) -> Progress {
        let t0 = Instant::now();
        if let Some(whole) = self.whole.take() {
            return Progress::Done(Box::new(whole));
        }
        if store.doc_version != self.version {
            *self = SnapJob::begin(store, self.want_history, self.restarts + 1);
            return Progress::Restarted;
        }
        let doc = store.doc();
        while self.next_leaf < self.leaves.len() && t0.elapsed() < budget {
            let path = &self.leaves[self.next_leaf];
            if let (Some(src), Some(dst)) = (at(doc, path), at_mut(&mut self.skeleton, path)) {
                *dst = src.clone();
            }
            self.next_leaf += 1;
        }
        while self.next_leaf >= self.leaves.len() && t0.elapsed() < budget {
            if let Some((key, mut bytes)) = self.partial.take() {
                let src = &store.blobs[&key];
                let end = (bytes.len() + CHUNK).min(src.len());
                bytes.extend_from_slice(&src[bytes.len()..end]);
                if bytes.len() == src.len() {
                    self.blobs.insert(key, bytes);
                } else {
                    self.partial = Some((key, bytes));
                }
                continue;
            }
            let Some(key) = self.keys.get(self.next_key).cloned() else { break };
            self.next_key += 1;
            let src = &store.blobs[&key];
            if src.len() > CHUNK {
                self.partial = Some((key, Vec::with_capacity(src.len())));
            } else {
                self.blobs.insert(key, src.clone());
            }
        }
        let finished = self.next_leaf >= self.leaves.len() && self.next_key >= self.keys.len() && self.partial.is_none();
        if !finished {
            self.note(t0);
            return Progress::More;
        }
        // The steps go in the same frame as the last of the document, so they are a pair.
        let steps = if self.want_history { store.history_for_save() } else { None };
        self.note(t0);
        Progress::Done(Box::new(Snapshot { doc: std::mem::take(&mut self.skeleton), blobs: std::mem::take(&mut self.blobs), steps, version: self.version, frame: self.frame, slices: self.slices, worst_slice_ms: self.worst.as_secs_f64() * 1000.0, restarts: self.restarts }))
    }

    fn note(&mut self, t0: Instant) {
        self.slices += 1;
        self.worst = self.worst.max(t0.elapsed());
    }

    pub fn restarts(&self) -> u32 {
        self.restarts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A drawing with a lot in it: many drawings, one with a lot of shapes, and pixel layers.
    pub fn big_store(drawings: usize, shapes: usize, blobs: usize, blob_bytes: usize) -> Store {
        let mut ds = serde_json::Map::new();
        for d in 0..drawings {
            let list: Vec<Value> = (0..shapes).map(|s| json!({"id": format!("s{d}_{s}"), "type": "stroke", "points": [[0.0, 0.0, 0.5], [10.5, 5.5, 0.5], [20.25, 9.0, 0.7]], "color": "#1d1b26", "size": 4})).collect();
            ds.insert(format!("v{d}"), json!({"id": format!("v{d}"), "kind": "vector", "shapes": list}));
        }
        let doc = json!({"format": "frameling", "version": 3, "id": "d1", "name": "Big", "width": 1280, "height": 720, "fps": 12, "length": 24, "background": "#ffffff", "layers": [], "drawings": ds, "clips": [], "markers": [], "swatches": []});
        let mut store = Store::new(doc);
        for b in 0..blobs {
            store.blobs.insert(format!("drawing:p{b}"), vec![(b % 251) as u8; blob_bytes]);
        }
        store
    }

    fn run(store: &Store) -> Snapshot {
        let mut job = SnapJob::begin(store, false, 0);
        loop {
            match job.step(store, SLICE) {
                Progress::Done(s) => return *s,
                Progress::More | Progress::Restarted => {}
            }
        }
    }

    #[test]
    fn the_copy_is_the_drawing() {
        let store = big_store(40, 300, 3, 20 * 1024 * 1024);
        let snap = run(&store);
        assert_eq!(&snap.doc, store.doc());
        assert_eq!(snap.blobs, store.blobs);
        // Key order is kept, so what is saved reads the same.
        assert_eq!(serde_json::to_string(&snap.doc).unwrap(), serde_json::to_string(store.doc()).unwrap());
        assert!(snap.slices > 1, "a big drawing takes more than one slice");
    }

    #[test]
    fn a_change_in_the_middle_starts_it_over() {
        let mut store = big_store(40, 300, 0, 0);
        let mut job = SnapJob::begin(&store, false, 0);
        assert!(matches!(job.step(&store, Duration::ZERO), Progress::More));
        store.update("Rename", |d| { d.set(&[], "name", json!("Changed")); }, Default::default());
        assert!(matches!(job.step(&store, SLICE), Progress::Restarted));
        let snap = loop {
            if let Progress::Done(s) = job.step(&store, SLICE) {
                break s;
            }
        };
        assert_eq!(snap.doc["name"], "Changed");
        assert_eq!(snap.restarts, 1);
        assert_eq!(snap.version, store.doc_version);
    }

    /// Writes a big drawing to `$FRAMELING_BIG_FILE` for `--save-test` to open: about 40 MB of document and a quarter of a gigabyte of pixels.
    #[test]
    #[ignore = "makes a big file: FRAMELING_BIG_FILE=/tmp/big.frameling cargo test -p fl-app make_big_file -- --ignored"]
    fn make_big_file() {
        let Some(path) = std::env::var_os("FRAMELING_BIG_FILE") else { return };
        let mut store = big_store(600, 300, 0, 0);
        // Pixel layers of a real size: random-ish bytes (a flat colour would squeeze to nothing).
        let mut x: u32 = 12345;
        let mut doc = store.doc().clone();
        for b in 0..16 {
            let bytes: Vec<u8> = (0..16 * 1024 * 1024).map(|_| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 24) as u8 }).collect();
            let key = format!("drawing:px{b}");
            store.blobs.insert(key.clone(), bytes);
            doc["drawings"][format!("px{b}")] = serde_json::json!({"id": format!("px{b}"), "kind": "pixel", "width": 2048, "height": 2048, "pixels": {"$blob": key}});
        }
        let file = fl_format::save::save_file(&doc, &store.blobs, "test", "2026-12-01T00:00:00.000Z", &Default::default()).unwrap();
        std::fs::write(path, file).unwrap();
    }

    /// How long a frame is held by the copy, on a big drawing. Printed with `--nocapture`.
    #[test]
    #[ignore = "a measurement: cargo test -p fl-app copy_timing -- --ignored --nocapture"]
    fn copy_timing() {
        // About 130 MB of document and 320 MB of pixels.
        let store = big_store(1500, 400, 10, 32 * 1024 * 1024);
        let whole = Instant::now();
        let all_at_once = (store.doc().clone(), store.blobs.clone());
        let at_once = whole.elapsed();
        drop(all_at_once);
        let snap = run(&store);
        eprintln!("copy at once: {:.1} ms; sliced: {} slices, worst slice {:.2} ms", at_once.as_secs_f64() * 1000.0, snap.slices, snap.worst_slice_ms);
    }

    #[test]
    fn a_window_left_alone_gets_longer_slices_and_a_touched_one_the_short_ones() {
        assert_eq!(slice_for(0.0), SLICE);
        assert_eq!(slice_for(LEFT_ALONE_FOR), SLICE);
        assert_eq!(slice_for(LEFT_ALONE_FOR + 0.01), IDLE_SLICE);
        assert!(IDLE_SLICE > SLICE && IDLE_SLICE < Duration::from_millis(16));
    }
}

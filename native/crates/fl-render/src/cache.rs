//! What the scene builder remembers from one frame to the next.
//!
//! Most of a frame is the same as the one before it: the strokes of a drawing that is held, the gradients that have not moved.
//! Working a brush stroke's outline out and cutting it into straight pieces is the biggest cost of a scene (about 30 us a stroke,
//! so 5,000 strokes at 4K were the better part of a second), so the builder keeps the result, keyed by what it was worked out
//! from, and a stroke that has not changed costs a lookup.
//!
//! Three things are kept:
//! - a stroke's outline in its own space, keyed by the stroke's content (its points, brush and trim; not its colour), so a
//!   camera move or a zoom does not work outlines out again;
//! - a stroke's finished path in the view (moved, cut to straight pieces, cut off when out of view), keyed by that and the view;
//! - a gradient's dithered picture (`dither.rs`), keyed by the gradient, its place and its size;
//! - a tilemap's bitmap (`pixels.rs`), keyed by the cells in view and the pixels of the tiles they use, so a map that is not being
//!   edited is laid once and not every frame.
//!
//! One cache for the process, so every caller (the canvas, the exports, the tests) shares it and none has to carry it about. It
//! is keyed by content, so a stale hit is not possible; it has a size limit ([`set_budget`]), and when it is over, the entries
//! used longest ago go first. The builder reads it from many threads at once and only writes at the end of a frame.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, RwLock};

use kurbo::BezPath;
use serde_json::Value;

use crate::pixels::Bitmap;
use crate::scene::{Picture, SharedPath};

/// How many bytes of paths and pictures the caches keep by default.
pub const DEFAULT_BUDGET: usize = 256 << 20;

/// How many budgets' worth of bitmaps drawn in the last frame the caches keep, when that many were drawn. Without it a map whose
/// layers add up to more than the budget loses every bitmap before the next frame needs it (the oldest goes first, and the oldest
/// is the next wanted), so a still picture is laid again, in full, every frame.
pub const WORKING_SET_BUDGETS: usize = 3;

/// A 128 bit fingerprint of what something was worked out from.
pub type Key = u128;

/// Builds a [`Key`] out of numbers, strings and JSON, two 64 bit lanes at once so two different things do not meet by chance.
#[derive(Clone, Copy)]
pub struct Hasher {
    a: u64,
    b: u64,
}

impl Default for Hasher {
    fn default() -> Self {
        Hasher { a: 0x243f_6a88_85a3_08d3, b: 0x1319_8a2e_0370_7344 }
    }
}

const MUL_A: u64 = 0x517c_c1b7_2722_0a95;
const MUL_B: u64 = 0x9e37_79b9_7f4a_7c15;

impl Hasher {
    pub fn u64(&mut self, x: u64) {
        self.a = (self.a.rotate_left(5) ^ x).wrapping_mul(MUL_A);
        self.b = (self.b.rotate_left(11) ^ x.wrapping_add(0x6a09_e667_f3bc_c908)).wrapping_mul(MUL_B);
    }

    pub fn f64(&mut self, x: f64) {
        self.u64(x.to_bits());
    }

    pub fn str(&mut self, s: &str) {
        let mut chunks = s.as_bytes().chunks_exact(8);
        for c in &mut chunks {
            self.u64(u64::from_le_bytes(c.try_into().unwrap()));
        }
        let mut last = [0u8; 8];
        let rest = chunks.remainder();
        last[..rest.len()].copy_from_slice(rest);
        self.u64(u64::from_le_bytes(last) ^ ((s.len() as u64) << 56));
    }

    /// A JSON value, all of it, leaving out the object fields named in `skip` (at the top level only).
    pub fn value(&mut self, v: &Value, skip: &[&str]) {
        match v {
            Value::Null => self.u64(1),
            Value::Bool(b) => self.u64(2 + *b as u64),
            Value::Number(n) => match n.as_f64() {
                Some(f) => self.f64(f),
                None => self.u64(4),
            },
            Value::String(s) => {
                self.u64(5);
                self.str(s);
            }
            Value::Array(a) => {
                self.u64(6 | (a.len() as u64) << 8);
                for x in a {
                    self.value(x, &[]);
                }
            }
            Value::Object(o) => {
                self.u64(7);
                for (k, x) in o {
                    if skip.contains(&k.as_str()) {
                        continue;
                    }
                    self.str(k);
                    self.value(x, &[]);
                }
            }
        }
    }

    pub fn key(self) -> Key {
        // One last stir so a short input still spreads over all the bits.
        let mix = |x: u64| {
            let x = (x ^ (x >> 32)).wrapping_mul(0xd6e8_feb8_6659_fd93);
            x ^ (x >> 32)
        };
        (mix(self.a) as u128) << 64 | mix(self.b ^ self.a.rotate_left(17)) as u128
    }
}

struct Entry<T> {
    value: T,
    bytes: usize,
    /// The frame number it was last wanted in.
    used: AtomicU64,
}

/// How a cache has done, for the tests and the examples.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub outlines: usize,
    pub paths: usize,
    pub pictures: usize,
    pub bitmaps: usize,
    pub bytes: usize,
    /// How many frames have been built.
    pub frames: u64,
}

#[derive(Default)]
pub(crate) struct Caches {
    outlines: HashMap<Key, Entry<Arc<BezPath>>>,
    /// A stroke's finished path; None when none of it shows.
    paths: HashMap<Key, Entry<Option<SharedPath>>>,
    pictures: HashMap<Key, Entry<Arc<Picture>>>,
    bitmaps: HashMap<Key, Entry<Arc<Bitmap>>>,
    bytes: usize,
    frame: u64,
    budget: usize,
    /// How many bytes a trim leaves: three quarters of the budget, or more when the last frame drew more bitmaps than that.
    keep: usize,
    /// The views (a layer's matrix with the page size) the last frame drew strokes through, as `Reader::saw_view` asks.
    views: std::collections::HashSet<u64>,
    /// Bytes of bitmaps the last frame drew (found here or made new): a map or a picture drawn every frame is not worth laying again,
    /// so the caches keep that much even past the budget (up to [`WORKING_SET_BUDGETS`] times it).
    working_set: AtomicU64,
}

/// New entries a thread has made, to be added when the frame is done.
#[derive(Default)]
pub struct Fresh {
    outlines: Vec<(Key, Arc<BezPath>)>,
    paths: Vec<(Key, Option<SharedPath>)>,
    pictures: Vec<(Key, Arc<Picture>)>,
    bitmaps: Vec<(Key, Arc<Bitmap>)>,
    /// The views this frame drew strokes through.
    views: Vec<u64>,
}

impl Fresh {
    /// Notes a view this frame drew strokes through (see [`Reader::saw_view`]).
    pub fn view(&mut self, k: u64) {
        if self.views.last() != Some(&k) {
            self.views.push(k);
        }
    }

    pub fn outline(&mut self, k: Key, v: Arc<BezPath>) {
        self.outlines.push((k, v));
    }

    pub fn path(&mut self, k: Key, v: Option<SharedPath>) {
        self.paths.push((k, v));
    }

    pub fn picture(&mut self, k: Key, v: Arc<Picture>) {
        self.pictures.push((k, v));
    }

    pub fn bitmap(&mut self, k: Key, v: Arc<Bitmap>) {
        self.bitmaps.push((k, v));
    }

    /// A picture made earlier in this same frame.
    pub fn find_picture(&self, k: Key) -> Option<Arc<Picture>> {
        self.pictures.iter().find(|(key, _)| *key == k).map(|(_, p)| p.clone())
    }

    pub fn append(&mut self, mut other: Fresh) {
        self.outlines.append(&mut other.outlines);
        self.paths.append(&mut other.paths);
        self.pictures.append(&mut other.pictures);
        self.bitmaps.append(&mut other.bitmaps);
        self.views.append(&mut other.views);
    }

    pub fn is_empty(&self) -> bool {
        self.outlines.is_empty() && self.paths.is_empty() && self.pictures.is_empty() && self.bitmaps.is_empty()
    }
}

static CACHES: LazyLock<RwLock<Caches>> = LazyLock::new(|| RwLock::new(Caches { budget: DEFAULT_BUDGET, ..Default::default() }));

fn path_bytes(p: &BezPath) -> usize {
    p.elements().len() * std::mem::size_of::<kurbo::PathEl>() + 64
}

/// Looks things up under the read lock, as many threads at once as want to.
pub struct Reader {
    c: std::sync::RwLockReadGuard<'static, Caches>,
}

impl Reader {
    pub fn outline(&self, k: Key) -> Option<Arc<BezPath>> {
        let e = self.c.outlines.get(&k)?;
        e.used.store(self.c.frame, Ordering::Relaxed);
        Some(e.value.clone())
    }

    /// Some(None) is a path worked out and found to be out of view.
    pub fn path(&self, k: Key) -> Option<Option<SharedPath>> {
        let e = self.c.paths.get(&k)?;
        e.used.store(self.c.frame, Ordering::Relaxed);
        Some(e.value.clone())
    }

    pub fn picture(&self, k: Key) -> Option<Arc<Picture>> {
        let e = self.c.pictures.get(&k)?;
        e.used.store(self.c.frame, Ordering::Relaxed);
        Some(e.value.clone())
    }

    /// Whether the frame before this one drew strokes through the view `k` (a hash of the matrix and the page). A path in a view that
    /// did not change from one frame to the next is worth keeping; while the view moves, a path kept for each view is never found again.
    pub fn saw_view(&self, k: u64) -> bool {
        self.c.views.contains(&k)
    }

    pub fn bitmap(&self, k: Key) -> Option<Arc<Bitmap>> {
        let e = self.c.bitmaps.get(&k)?;
        e.used.store(self.c.frame, Ordering::Relaxed);
        self.c.working_set.fetch_add(e.bytes as u64, Ordering::Relaxed);
        Some(e.value.clone())
    }
}

/// Runs `f` with the caches open for reading, then adds what it made and, if the caches have grown past their limit, lets the
/// ones used longest ago go. Counts one frame, whose number marks what `f` used.
pub fn frame<R>(f: impl FnOnce(&Reader) -> (R, Fresh)) -> R {
    let (r, fresh) = {
        let g = CACHES.read().unwrap_or_else(|e| e.into_inner());
        f(&Reader { c: g })
    };
    let mut c = CACHES.write().unwrap_or_else(|e| e.into_inner());
    c.frame += 1;
    let frame = c.frame;
    let mut add = 0usize;
    let mut drawn = *c.working_set.get_mut();
    c.views = fresh.views.iter().copied().collect();
    for (k, v) in fresh.outlines {
        let bytes = path_bytes(&v);
        if c.outlines.insert(k, Entry { value: v, bytes, used: AtomicU64::new(frame) }).is_none() {
            add += bytes;
        }
    }
    for (k, v) in fresh.paths {
        let bytes = v.as_ref().map_or(0, SharedPath::bytes) + 64;
        if c.paths.insert(k, Entry { value: v, bytes, used: AtomicU64::new(frame) }).is_none() {
            add += bytes;
        }
    }
    for (k, v) in fresh.pictures {
        let bytes = v.rgba.len() + 64;
        if c.pictures.insert(k, Entry { value: v, bytes, used: AtomicU64::new(frame) }).is_none() {
            add += bytes;
        }
    }
    for (k, v) in fresh.bitmaps {
        let bytes = v.rgba.len() + 64;
        drawn += bytes as u64;
        if c.bitmaps.insert(k, Entry { value: v, bytes, used: AtomicU64::new(frame) }).is_none() {
            add += bytes;
        }
    }
    c.bytes += add;
    *c.working_set.get_mut() = 0;
    // What the last frame drew stays, up to a few budgets (see `WORKING_SET_BUDGETS`); the trim then leaves some room above it, so
    // it is not run every frame.
    c.keep = (drawn as usize).min(c.budget * WORKING_SET_BUDGETS).max(c.budget / 4 * 3);
    if c.bytes > c.keep + c.budget / 4 {
        c.trim();
    }
    r
}

impl Caches {
    /// Drops the entries used longest ago until the caches are at three quarters of their limit.
    fn trim(&mut self) {
        let goal = self.keep.max(self.budget / 4 * 3);
        let mut by_age: Vec<(u64, u8, Key, usize)> = Vec::new();
        by_age.extend(self.outlines.iter().map(|(k, e)| (e.used.load(Ordering::Relaxed), 0, *k, e.bytes)));
        by_age.extend(self.paths.iter().map(|(k, e)| (e.used.load(Ordering::Relaxed), 1, *k, e.bytes)));
        by_age.extend(self.pictures.iter().map(|(k, e)| (e.used.load(Ordering::Relaxed), 2, *k, e.bytes)));
        by_age.extend(self.bitmaps.iter().map(|(k, e)| (e.used.load(Ordering::Relaxed), 3, *k, e.bytes)));
        by_age.sort_unstable_by_key(|e| e.0);
        for (_, which, k, bytes) in by_age {
            if self.bytes <= goal {
                break;
            }
            match which {
                0 => self.outlines.remove(&k).map(drop),
                1 => self.paths.remove(&k).map(drop),
                2 => self.pictures.remove(&k).map(drop),
                _ => self.bitmaps.remove(&k).map(drop),
            };
            self.bytes -= bytes;
        }
    }
}

/// Adds outlines made elsewhere (a line's, worked out as it was drawn) as if a frame had made them. The views and the frame count are
/// left alone.
pub fn seed_outlines(outlines: Vec<(Key, Arc<BezPath>)>) {
    let mut c = CACHES.write().unwrap_or_else(|e| e.into_inner());
    let frame = c.frame;
    let mut add = 0usize;
    for (k, v) in outlines {
        let bytes = path_bytes(&v);
        if c.outlines.insert(k, Entry { value: v, bytes, used: AtomicU64::new(frame) }).is_none() {
            add += bytes;
        }
    }
    c.bytes += add;
}

/// The outline kept under this key, if any (for the tests).
pub fn kept_outline(k: Key) -> Option<Arc<BezPath>> {
    CACHES.read().unwrap_or_else(|e| e.into_inner()).outlines.get(&k).map(|e| e.value.clone())
}

/// Sets how many bytes the caches may keep (the paths and pictures; a small amount of bookkeeping is on top).
pub fn set_budget(bytes: usize) {
    let mut c = CACHES.write().unwrap_or_else(|e| e.into_inner());
    c.budget = bytes;
    c.keep = bytes / 4 * 3;
    if c.bytes > c.budget {
        c.trim();
    }
}

/// Gives back what was kept past the budget for the last frame (see [`WORKING_SET_BUDGETS`]): an export is done and nothing will draw
/// that again.
pub fn relax() {
    let mut c = CACHES.write().unwrap_or_else(|e| e.into_inner());
    c.keep = c.budget / 4 * 3;
    if c.bytes > c.budget {
        c.trim();
    }
}

/// Forgets everything.
pub fn clear() {
    let mut c = CACHES.write().unwrap_or_else(|e| e.into_inner());
    let (budget, frame) = (c.budget, c.frame);
    *c = Caches { budget, frame, ..Default::default() };
}

pub fn stats() -> Stats {
    let c = CACHES.read().unwrap_or_else(|e| e.into_inner());
    Stats { outlines: c.outlines.len(), paths: c.paths.len(), pictures: c.pictures.len(), bitmaps: c.bitmaps.len(), bytes: c.bytes, frames: c.frame }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_key_follows_content_and_leaves_out_what_it_is_told_to() {
        let k = |v: &Value, skip: &[&str]| {
            let mut h = Hasher::default();
            h.value(v, skip);
            h.key()
        };
        let a = json!({"id": "a", "color": "#fff", "points": [[1.0, 2.0, 0.5], [3.0, 4.0, 0.5]]});
        let b = json!({"id": "b", "color": "#000", "points": [[1.0, 2.0, 0.5], [3.0, 4.0, 0.5]]});
        let c = json!({"id": "a", "color": "#fff", "points": [[1.0, 2.0, 0.5], [3.0, 4.5, 0.5]]});
        assert_ne!(k(&a, &[]), k(&b, &[]));
        assert_eq!(k(&a, &["id", "color"]), k(&b, &["id", "color"]));
        assert_ne!(k(&a, &["id", "color"]), k(&c, &["id", "color"]));
        // Nesting matters: [[1, 2], [3]] is not [[1], [2, 3]].
        assert_ne!(k(&json!([[1, 2], [3]]), &[]), k(&json!([[1], [2, 3]]), &[]));
    }

    #[test]
    fn the_oldest_entries_go_first_when_over_the_limit() {
        // Its own caches, so the process-wide one is not disturbed.
        let mut c = Caches { budget: 1000, ..Default::default() };
        for i in 0..10u128 {
            c.pictures.insert(i, Entry { value: Arc::new(Picture::new(0, 0, 1, 1, vec![0; 4])), bytes: 200, used: AtomicU64::new(i as u64) });
            c.bytes += 200;
        }
        c.trim();
        assert!(c.bytes <= 750);
        assert!(c.pictures.contains_key(&9) && !c.pictures.contains_key(&0));
    }
}

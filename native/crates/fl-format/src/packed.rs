//! Drawings kept packed.
//!
//! A big document is mostly drawings, and a drawing is mostly points, each a small map in the tree (72 bytes a value). So a
//! drawing nobody is looking at is kept as a **stub** in its place under `doc["drawings"]`: the drawing's JSON, squeezed and
//! written as text, in a two-field object. Nothing else about the document changes, and nothing outside memory can tell.
//!
//! ```text
//! {"$z": "<base64 of the squeezed JSON>", "$h": <hash of those bytes>, "$n": <how many shapes it holds>, "$f": <facts>}
//! ```
//!
//! `$f` is optional (a stub without it is still a stub): a few bits about the drawing that the timeline needs for every drawing of
//! a layer ([`Facts`]: it may hold instances, trims, a pose), so building its rows opens none of them. A bit is set when the drawing
//! might have the thing and clear only when it surely has not.
//!
//! A stub is made by [`pack`] and read by [`resolve`] (the drawing as a shared, read-only value, kept for a while in a small
//! cache) or opened in place by [`unpack_in_place`] when it is about to change. Every way to reach one drawing goes through
//! this module: [`drawing`] for a read, [`drawing_mut`] for a change. A stub never reaches a file: saving, exporting, the
//! plugins and the typed model all see the drawing itself ([`expanded`], [`expand_deep`]).
//!
//! The rules the rest of the code keeps:
//! - To look inside a drawing, ask [`drawing`] (or [`resolve`] if you already hold the value). Never index `doc["drawings"][id]`
//!   and read fields off it: that can be a stub.
//! - To change one, ask [`drawing_mut`], or work through a `Draft` path (which calls it for you).
//! - Looking at *which* drawings there are (keys, how many, whether one exists, adding or removing one) needs no unpacking.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Deref;
use std::sync::{Arc, Mutex};

use serde_json::Value;

/// The field that holds the packed text.
pub const KEY: &str = "$z";
/// The field that holds the hash of the packed bytes (the cache's key).
const HASH: &str = "$h";
/// The field that holds how many shapes the drawing has (so counting them needs no unpacking).
const COUNT: &str = "$n";
/// The field that holds the facts bits (optional: stubs made before it was added have none).
const FACTS: &str = "$f";
/// How many threads a big pack uses.
const PACK_THREADS: usize = 6;
/// A drawing whose JSON is shorter than this is not worth packing: the stub would be nearly as big.
pub const MIN_PACK_BYTES: usize = 1024;
/// What the cache of unpacked drawings may hold, counted as the packed text's length times [`INFLATE`].
const DEFAULT_BUDGET: usize = 48 << 20;
/// A drawing's tree takes about this many times its JSON's length (measured on the stress documents: 12 to 13).
const INFLATE: usize = 13;

/// Is this value a stub?
pub fn is_stub(v: &Value) -> bool {
    match v {
        Value::Object(o) => {
            (o.len() == 3 || (o.len() == 4 && matches!(o.get(FACTS), Some(Value::Number(_)))))
                && matches!(o.get(KEY), Some(Value::String(_)))
                && matches!(o.get(HASH), Some(Value::Number(_)))
                && matches!(o.get(COUNT), Some(Value::Number(_)))
        }
        _ => false,
    }
}

/// What a packed drawing may hold, known without opening it. Each is true when the drawing might have the thing, false only when it
/// surely has not (so a reader that finds `false` can skip the drawing, and one that finds `true` opens it as before).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    /// A shape of type `instance` (a symbol copy).
    pub instances: bool,
    /// A line (brush line or path outline) that carries a trim.
    pub trims: bool,
    /// A pose (the bones' turn and move on this drawing).
    pub pose: bool,
}

const F_INSTANCES: u64 = 1;
const F_TRIMS: u64 = 2;
const F_POSE: u64 = 4;

impl Facts {
    /// The facts of an open vector drawing.
    pub fn of(d: &Value) -> Facts {
        let shapes: &[Value] = d.get("shapes").and_then(Value::as_array).map_or(&[], Vec::as_slice);
        fn ty(s: &Value) -> Option<&str> {
            s.get("type").and_then(Value::as_str)
        }
        let set = |v: Option<&Value>| v.is_some_and(|v| !v.is_null());
        Facts {
            instances: shapes.iter().any(|s| ty(s) == Some("instance")),
            trims: shapes.iter().any(|s| match ty(s) {
                Some("stroke") => set(s.get("trim")),
                Some("path") => set(s.get("stroke").and_then(|st| st.get("trim"))),
                _ => false,
            }),
            pose: set(d.get("pose")),
        }
    }

    fn bits(self) -> u64 {
        (if self.instances { F_INSTANCES } else { 0 }) | (if self.trims { F_TRIMS } else { 0 }) | (if self.pose { F_POSE } else { 0 })
    }

    fn from_bits(b: u64) -> Facts {
        Facts { instances: b & F_INSTANCES != 0, trims: b & F_TRIMS != 0, pose: b & F_POSE != 0 }
    }
}

/// The facts a stub carries, or `None` for anything else (an open drawing, or a stub made without them): read the drawing then.
pub fn facts(v: &Value) -> Option<Facts> {
    if !is_stub(v) {
        return None;
    }
    v.get(FACTS).and_then(Value::as_u64).map(Facts::from_bits)
}

/// [`facts`] of the drawing `id` in a document.
pub fn facts_of(doc: &Value, id: &str) -> Option<Facts> {
    facts(doc.get("drawings")?.get(id)?)
}

/// Is any drawing in this document a stub?
pub fn has_stubs(doc: &Value) -> bool {
    matches!(doc.get("drawings"), Some(Value::Object(ds)) if ds.values().any(is_stub))
}

// ---------------------------------------------------------------------------------------------------------- the cache

struct Entry {
    value: Arc<Value>,
    cost: usize,
    tick: u64,
    at: std::time::Instant,
}

struct Cache {
    map: HashMap<(u64, usize), Entry>,
    bytes: usize,
    tick: u64,
    budget: usize,
    hits: u64,
    misses: u64,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn with_cache<T>(f: impl FnOnce(&mut Cache) -> T) -> T {
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let c = g.get_or_insert_with(|| Cache { map: HashMap::new(), bytes: 0, tick: 0, budget: DEFAULT_BUDGET, hits: 0, misses: 0 });
    f(c)
}

impl Cache {
    fn evict(&mut self) {
        if self.bytes <= self.budget {
            return;
        }
        // Oldest first, down to three quarters of the budget so the next miss does not have to do this again.
        let target = self.budget / 4 * 3;
        let mut order: Vec<((u64, usize), u64)> = self.map.iter().map(|(k, e)| (*k, e.tick)).collect();
        order.sort_by_key(|(_, t)| *t);
        // The newest always stays, even when it alone is more than the budget (one drawing of thousands of lines).
        order.pop();
        for (k, _) in order {
            if self.bytes <= target {
                break;
            }
            if let Some(e) = self.map.remove(&k) {
                self.bytes -= e.cost;
            }
        }
    }
}

static RELEASE: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// Who gives memory back to the system once a lot of drawings have been packed (the allocator's own call): the app sets this, so
/// the document's old tree does not stay resident after it has been squeezed.
pub fn set_release_hook(f: fn()) {
    let _ = RELEASE.set(f);
}

/// Asks for freed memory to go back to the system, if the app said how.
pub fn release_memory() {
    if let Some(f) = RELEASE.get() {
        f();
    }
}

/// How much unpacked drawings the cache may hold, in bytes of tree (the default is 48 MB).
pub fn set_budget(bytes: usize) {
    with_cache(|c| {
        c.budget = bytes;
        c.evict();
    });
}

/// Drops every unpacked drawing the cache holds. Whoever still holds one keeps it.
pub fn clear_cache() {
    with_cache(|c| {
        c.map.clear();
        c.bytes = 0;
    });
}

/// Drops what has not been asked for in the last `keep_ticks` reads, so a drawing nobody looks at lets go of its memory.
pub fn trim_cache(keep_ticks: u64) {
    with_cache(|c| {
        let now = c.tick;
        let dead: Vec<(u64, usize)> = c.map.iter().filter(|(_, e)| now.saturating_sub(e.tick) > keep_ticks).map(|(k, _)| *k).collect();
        for k in dead {
            if let Some(e) = c.map.remove(&k) {
                c.bytes -= e.cost;
            }
        }
    });
}

/// Lets go of every unpacked drawing nobody has asked for in the last `age`, so a drawing nobody looks at gives its memory back.
/// Returns how many were let go. The app calls this about once a second.
pub fn trim_idle(age: std::time::Duration) -> usize {
    let dropped = with_cache(|c| {
        let now = std::time::Instant::now();
        let dead: Vec<(u64, usize)> = c.map.iter().filter(|(_, e)| now.duration_since(e.at) > age).map(|(k, _)| *k).collect();
        for k in &dead {
            if let Some(e) = c.map.remove(k) {
                c.bytes -= e.cost;
            }
        }
        dead.len()
    });
    // A good many let go at once: their memory was made on other threads (the loader's, the save's), and each of those hands it
    // back only when it is asked to.
    if dropped >= 32 {
        release_memory();
        crate::reuse::release_on_pool();
    }
    dropped
}

/// What the cache holds now: how many drawings, their weight in bytes, and the hits and misses so far.
pub fn cache_stats() -> (usize, usize, u64, u64) {
    with_cache(|c| (c.map.len(), c.bytes, c.hits, c.misses))
}

/// Is this stub's drawing open in the cache right now? (Tests use it to check that a reader did not open a drawing.)
pub fn is_cached(stub: &Value) -> bool {
    let (Some(Value::String(text)), Some(h)) = (stub.get(KEY), stub.get(HASH).and_then(Value::as_u64)) else { return false };
    with_cache(|c| c.map.contains_key(&(h, text.len())))
}

// ---------------------------------------------------------------------------------------------------------- packing

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let mut rev = [255u8; 256];
    for (i, b) in B64.iter().enumerate() {
        rev[*b as usize] = i as u8;
    }
    let bytes = text.as_bytes();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for c in bytes.chunks(4) {
        let pad = c.iter().rev().take_while(|b| **b == b'=').count();
        let mut n = 0u32;
        for (i, b) in c.iter().enumerate() {
            let v = if *b == b'=' { 0 } else { rev[*b as usize] };
            if v == 255 {
                return None;
            }
            n |= (v as u32) << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

fn hash_of(bytes: &[u8]) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    h.write(bytes);
    h.finish()
}

/// The squeezed text is made in pieces of this many bytes, so no piece asks for an output block the size of the whole drawing
/// (the squeezer fills one with zeros before it writes, and for one huge drawing that is tens of megabytes at the open's peak).
const PIECE: usize = 1 << 20;

/// Each piece is its length, its squeezed length, then its squeezed bytes (both lengths four bytes, little end first).
fn squeeze(json: &[u8]) -> Vec<u8> {
    // Most drawings are one piece, and get a block of exactly their size; a many-piece one gets room for half its text.
    let mut out = Vec::with_capacity(if json.len() > PIECE { json.len() / 2 + 16 } else { 0 });
    for piece in json.chunks(PIECE) {
        let z = lz4_flex::block::compress(piece);
        out.reserve_exact(8 + z.len());
        out.extend_from_slice(&(piece.len() as u32).to_le_bytes());
        out.extend_from_slice(&(z.len() as u32).to_le_bytes());
        out.extend_from_slice(&z);
    }
    out
}

fn unsqueeze(zipped: &[u8]) -> Option<Vec<u8>> {
    // The pieces' headers first, so the text is made in one block of the right size.
    let mut pieces: Vec<(usize, &[u8])> = Vec::new();
    let (mut at, mut total) = (0usize, 0usize);
    while at < zipped.len() {
        let head = zipped.get(at..at + 8)?;
        let (len, zlen) = (u32::from_le_bytes(head[0..4].try_into().ok()?) as usize, u32::from_le_bytes(head[4..8].try_into().ok()?) as usize);
        if len > PIECE {
            return None;
        }
        pieces.push((len, zipped.get(at + 8..at + 8 + zlen)?));
        total += len;
        at += 8 + zlen;
    }
    let mut out = vec![0u8; total];
    let mut put = 0usize;
    for (len, body) in pieces {
        let n = lz4_flex::block::decompress_into(body, &mut out[put..put + len]).ok()?;
        if n != len {
            return None;
        }
        put += len;
    }
    Some(out)
}

/// Counts the bytes written and keeps none.
struct Counter(usize);

impl std::io::Write for Counter {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0 += b.len();
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A drawing with at least this many shapes is measured before it is written, so its text is made in one block of the right size.
const MEASURE_SHAPES: usize = 512;

/// `serde_json::to_vec`, except that a big drawing is measured first. A vector that grows by doubling holds the old block and the
/// new one at once and leaves a block of a size nothing freed before can fill: for one huge drawing that is 20 or 30 MB on the
/// open's peak.
fn to_vec_exact(d: &Value) -> Option<Vec<u8>> {
    if d.get("shapes").and_then(Value::as_array).map_or(0, Vec::len) < MEASURE_SHAPES {
        return serde_json::to_vec(d).ok();
    }
    let mut c = Counter(0);
    serde_json::to_writer(&mut c, d).ok()?;
    let mut out = Vec::with_capacity(c.0);
    serde_json::to_writer(&mut out, d).ok()?;
    Some(out)
}

/// A drawing as a stub, or `None` when it is not worth it (not a vector drawing, or smaller than [`MIN_PACK_BYTES`]).
/// Packing a stub gives the stub back.
pub fn pack(d: &Value) -> Option<Value> {
    pack_if(d, MIN_PACK_BYTES)
}

/// [`pack`] with a size of your own (a test packs everything with 0).
pub fn pack_if(d: &Value, min_bytes: usize) -> Option<Value> {
    // Only a vector drawing: points are where the memory goes, and what pixels and tiles hold is already compact.
    if !matches!(d, Value::Object(_)) || is_stub(d) || d.get("kind").and_then(Value::as_str) != Some("vector") || !matches!(d.get("shapes"), Some(Value::Array(_))) {
        return None;
    }
    let json = to_vec_exact(d)?;
    if json.len() < min_bytes {
        return None;
    }
    let zipped = squeeze(&json);
    drop(json);
    let mut o = serde_json::Map::new();
    o.insert(KEY.into(), Value::String(b64_encode(&zipped)));
    o.insert(HASH.into(), Value::from(hash_of(&zipped)));
    o.insert(COUNT.into(), Value::from(d.get("shapes").and_then(Value::as_array).map_or(0, Vec::len)));
    o.insert(FACTS.into(), Value::from(Facts::of(d).bits()));
    Some(Value::Object(o))
}

/// The drawing a stub holds. `None` for anything that is not a stub, or a stub that does not read.
pub fn unpack(stub: &Value) -> Option<Value> {
    let (Some(Value::String(text)), true) = (stub.get(KEY), is_stub(stub)) else { return None };
    let zipped = b64_decode(text)?;
    let json = unsqueeze(&zipped)?;
    serde_json::from_slice(&json).ok()
}

// ---------------------------------------------------------------------------------------------------------- reading

/// A drawing to look at: the one in the document, one made on the way, or the unpacked copy of a stub. Reads as a `&Value`, and
/// is a `Cow` that can also hold a shared copy.
#[derive(Debug, Clone)]
pub enum Drawing<'a> {
    Plain(&'a Value),
    Owned(Value),
    Shared(Arc<Value>),
}

impl Deref for Drawing<'_> {
    type Target = Value;
    fn deref(&self) -> &Value {
        match self {
            Drawing::Plain(v) => v,
            Drawing::Owned(v) => v,
            Drawing::Shared(a) => a,
        }
    }
}

impl<'a> Drawing<'a> {
    /// The drawing as a value of its own.
    pub fn into_owned(self) -> Value {
        match self {
            Drawing::Plain(v) => v.clone(),
            Drawing::Owned(v) => v,
            Drawing::Shared(a) => Arc::try_unwrap(a).unwrap_or_else(|a| (*a).clone()),
        }
    }
    /// Is this the document's own copy (nothing made or shared)?
    pub fn is_plain(&self) -> bool {
        matches!(self, Drawing::Plain(_))
    }
    /// Are these the very same drawing of the document (not two that merely look alike)? A made one never is.
    pub fn same_as(&self, other: &Drawing<'_>) -> bool {
        match (self, other) {
            (Drawing::Plain(a), Drawing::Plain(b)) => std::ptr::eq(*a, *b),
            (Drawing::Shared(a), Drawing::Shared(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
    /// The same drawing, held for as long as the caller likes: borrowed ones stay borrowed, the rest are counted.
    pub fn reborrow(&self) -> Drawing<'_> {
        match self {
            Drawing::Plain(v) => Drawing::Plain(v),
            Drawing::Owned(v) => Drawing::Plain(v),
            Drawing::Shared(a) => Drawing::Shared(a.clone()),
        }
    }
}

impl<'a> From<Cow<'a, Value>> for Drawing<'a> {
    fn from(c: Cow<'a, Value>) -> Self {
        match c {
            Cow::Borrowed(v) => Drawing::Plain(v),
            Cow::Owned(v) => Drawing::Owned(v),
        }
    }
}

impl<'a> From<&'a Value> for Drawing<'a> {
    fn from(v: &'a Value) -> Self {
        resolve(v)
    }
}

impl PartialEq<Value> for Drawing<'_> {
    fn eq(&self, other: &Value) -> bool {
        **self == *other
    }
}

/// The value of a drawing slot as a drawing: a stub is unpacked (through the cache), anything else is itself.
pub fn resolve(v: &Value) -> Drawing<'_> {
    if !is_stub(v) {
        return Drawing::Plain(v);
    }
    let (Some(Value::String(text)), Some(h)) = (v.get(KEY), v.get(HASH).and_then(Value::as_u64)) else { return Drawing::Plain(v) };
    let key = (h, text.len());
    if let Some(hit) = with_cache(|c| {
        c.tick += 1;
        let t = c.tick;
        c.map.get_mut(&key).map(|e| {
            e.tick = t;
            e.at = std::time::Instant::now();
            c.hits += 1;
            e.value.clone()
        })
    }) {
        return Drawing::Shared(hit);
    }
    let Some(value) = unpack(v) else { return Drawing::Plain(v) };
    let value = Arc::new(value);
    let cost = text.len() * INFLATE;
    with_cache(|c| {
        c.misses += 1;
        c.tick += 1;
        let t = c.tick;
        if let Some(old) = c.map.insert(key, Entry { value: value.clone(), cost, tick: t, at: std::time::Instant::now() }) {
            c.bytes -= old.cost;
        }
        c.bytes += cost;
        c.evict();
    });
    Drawing::Shared(value)
}

/// [`resolve`] for a reader that will not come back to the drawing (a save, an export): one that is already open is shared, and one
/// that is not is opened for the caller alone, without going into the cache. A pass over every drawing of a big document then leaves
/// the cache as it was (and holds one drawing at a time).
pub fn resolve_once(v: &Value) -> Drawing<'_> {
    if !is_stub(v) {
        return Drawing::Plain(v);
    }
    let (Some(Value::String(text)), Some(h)) = (v.get(KEY), v.get(HASH).and_then(Value::as_u64)) else { return Drawing::Plain(v) };
    if let Some(hit) = with_cache(|c| c.map.get(&(h, text.len())).map(|e| e.value.clone())) {
        return Drawing::Shared(hit);
    }
    match unpack(v) {
        Some(value) => Drawing::Owned(value),
        None => Drawing::Plain(v),
    }
}

/// The drawing `id`, if the document has one (a null slot comes back as null, as indexing would give it).
pub fn drawing<'a>(doc: &'a Value, id: &str) -> Option<Drawing<'a>> {
    doc.get("drawings")?.get(id).map(resolve)
}

/// The drawing `id` as it stands in the document, for code that looks only at pixel, tile and camera drawings (which are never packed).
/// Meeting a packed one there is a mistake in the caller: it stops a debug build, and in a release one gives nothing.
pub fn drawing_plain<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    let d = doc.get("drawings")?.get(id)?;
    if is_stub(d) {
        debug_assert!(false, "a packed drawing was asked for as a plain one: use `packed::drawing`");
        return None;
    }
    Some(d)
}

/// The drawing `id` as a value of its own.
pub fn drawing_cloned(doc: &Value, id: &str) -> Option<Value> {
    drawing(doc, id).map(Drawing::into_owned)
}

/// How many shapes a vector drawing holds, packed or not (`None` for any other kind of drawing).
pub fn shape_count(d: &Value) -> Option<usize> {
    if is_stub(d) {
        return d.get(COUNT).and_then(Value::as_u64).map(|n| n as usize);
    }
    if d.get("kind").and_then(Value::as_str) != Some("vector") {
        return None;
    }
    Some(d.get("shapes").and_then(Value::as_array).map_or(0, Vec::len))
}

/// Every drawing, unpacked one at a time as the loop asks for it.
pub fn drawings(doc: &Value) -> impl Iterator<Item = (&String, Drawing<'_>)> {
    doc.get("drawings").and_then(Value::as_object).into_iter().flat_map(|o| o.iter().map(|(k, v)| (k, resolve(v))))
}

/// The ids of the drawings, in the order the document keeps them. Needs no unpacking.
pub fn ids(doc: &Value) -> impl Iterator<Item = &String> {
    doc.get("drawings").and_then(Value::as_object).into_iter().flat_map(|o| o.keys())
}

// ---------------------------------------------------------------------------------------------------------- changing

/// Opens a stub where it stands. Anything else is left alone.
pub fn unpack_in_place(v: &mut Value) {
    if is_stub(v) {
        // A drawing that has been looked at is already open in the cache (the canvas drew it): copying that tree is quicker than
        // reading the squeezed text again, which is what the first change to a big drawing used to wait for.
        if let Some(d) = cached_copy(v).or_else(|| unpack(v)) {
            *v = d;
        }
    }
}

/// A copy of the open drawing the cache holds for this stub, if it holds one. The copy is made outside the cache's lock.
fn cached_copy(stub: &Value) -> Option<Value> {
    let (Some(Value::String(text)), Some(h)) = (stub.get(KEY), stub.get(HASH).and_then(Value::as_u64)) else { return None };
    let shared = with_cache(|c| c.map.get(&(h, text.len())).map(|e| e.value.clone()))?;
    Some((*shared).clone())
}

/// The drawing `id`, open and ready to change.
pub fn drawing_mut<'a>(doc: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    let d = doc.get_mut("drawings")?.get_mut(id)?;
    unpack_in_place(d);
    Some(d)
}

/// Opens every stub along `path` where it stands, the last place included: a change about to be made there finds a plain tree.
pub fn open_path(doc: &mut Value, path: &[crate::patch::Seg]) {
    let mut at = doc;
    for seg in path {
        at = match at {
            Value::Object(o) => match o.get_mut(&seg.as_key()) {
                Some(x) => x,
                None => return,
            },
            Value::Array(a) => match seg.index().and_then(|i| a.get_mut(i)) {
                Some(x) => x,
                None => return,
            },
            _ => return,
        };
        unpack_in_place(at);
    }
}

/// Opens every stub in the document where it stands.
pub fn unpack_all(doc: &mut Value) {
    if let Some(Value::Object(ds)) = doc.get_mut("drawings") {
        ds.values_mut().for_each(unpack_in_place);
    }
}

/// Packs every drawing big enough that `keep` does not name. Returns how many were packed.
pub fn pack_cold(doc: &mut Value, keep: &dyn Fn(&str) -> bool, min_bytes: usize) -> usize {
    let Some(Value::Object(ds)) = doc.get_mut("drawings") else { return 0 };
    let mut n = 0;
    for (id, d) in ds.iter_mut() {
        if !matches!(d, Value::Object(_)) || is_stub(d) || keep(id) {
            continue;
        }
        if let Some(p) = pack_if(d, min_bytes) {
            *d = p;
            n += 1;
        }
    }
    n
}

/// Packs the named drawings (the ones big enough). Returns how many were packed.
pub fn pack_ids(doc: &mut Value, ids: &[String], min_bytes: usize) -> usize {
    let Some(Value::Object(ds)) = doc.get_mut("drawings") else { return 0 };
    let mut n = 0;
    for id in ids {
        if let Some(d) = ds.get_mut(id) {
            if let Some(p) = pack_if(d, min_bytes) {
                *d = p;
                n += 1;
            }
        }
    }
    n
}

/// Packs every drawing big enough that `keep` does not name, on several cores for a long list. Returns how many were packed.
pub fn pack_except(doc: &mut Value, keep: &(dyn Fn(&str) -> bool + Sync), min_bytes: usize) -> usize {
    use rayon::prelude::*;
    let Some(Value::Object(ds)) = doc.get_mut("drawings") else { return 0 };
    let one = |id: &String, d: &Value| if keep(id) { None } else { pack_if(d, min_bytes) };
    if ds.len() < 64 {
        let mut n = 0;
        for (id, d) in ds.iter_mut() {
            if let Some(p) = one(id, d) {
                *d = p;
                n += 1;
            }
        }
        return n;
    }
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, PACK_THREADS);
    let entries: Vec<(&String, &Value)> = ds.iter().collect();
    let stubs: Vec<Option<Value>> = match rayon::ThreadPoolBuilder::new().num_threads(threads).build() {
        Ok(pool) => pool.install(|| entries.par_iter().map(|(id, d)| one(id, d)).collect()),
        Err(_) => entries.iter().map(|(id, d)| one(id, d)).collect(),
    };
    let mut n = 0;
    for (d, stub) in ds.values_mut().zip(stubs) {
        if let Some(stub) = stub {
            *d = stub;
            n += 1;
        }
    }
    n
}

/// Packs the drawings of a freshly made document, all of them that are big enough (`min_bytes` 0 packs every one).
/// The packing is done on every core: it is what a big open spends its time on.
pub fn pack_all(doc: &mut Value, min_bytes: usize) -> usize {
    use rayon::prelude::*;
    let Some(Value::Object(ds)) = doc.get_mut("drawings") else { return 0 };
    // The stubs are made on every core, but the old drawings are let go here, by the thread that made them: memory freed by
    // another thread waits in that thread's pages and is slow to go back to the system.
    // The threads are a pool of their own for the length of the job: the pages each thread keeps for itself go back when it ends.
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, PACK_THREADS);
    let stubs: Vec<Option<Value>> = match rayon::ThreadPoolBuilder::new().num_threads(threads).build() {
        Ok(pool) => pool.install(|| ds.values().collect::<Vec<_>>().par_iter().map(|d| pack_if(d, min_bytes)).collect()),
        Err(_) => ds.values().map(|d| pack_if(d, min_bytes)).collect(),
    };
    let mut n = 0;
    for (d, stub) in ds.values_mut().zip(stubs) {
        if let Some(stub) = stub {
            *d = stub;
            n += 1;
        }
    }
    n
}

/// A pool of threads for packing drawings as they are read (see [`pack_batch`]). Drop it when the job is done: the pages each
/// thread keeps for itself go back to the system when it ends.
pub fn pack_pool() -> Option<rayon::ThreadPool> {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, PACK_THREADS);
    rayon::ThreadPoolBuilder::new().num_threads(threads).build().ok()
}

/// The stubs for a few drawings at once, on the pool's threads (`None` where a drawing is not worth packing). The caller lets go of
/// the drawings, on its own thread.
pub fn pack_batch(pool: Option<&rayon::ThreadPool>, drawings: &[&Value], min_bytes: usize) -> Vec<Option<Value>> {
    use rayon::prelude::*;
    match pool {
        Some(pool) if drawings.len() > 1 => pool.install(|| drawings.par_iter().map(|d| pack_if(d, min_bytes)).collect()),
        _ => drawings.iter().map(|d| pack_if(d, min_bytes)).collect(),
    }
}

/// Opens every drawing of the document that is a stub (a file that needs to be looked into whole while it is read).
pub fn expand_drawings(doc: &mut serde_json::Map<String, Value>) {
    if let Some(Value::Object(ds)) = doc.get_mut("drawings") {
        ds.values_mut().for_each(unpack_in_place);
    }
}

// ---------------------------------------------------------------------------------------------------------- whole documents

/// Opens every stub found anywhere in the tree (a drawing copied into a look, a patch's value, a step's old value).
pub fn expand_deep(v: &mut Value) {
    if is_stub(v) {
        unpack_in_place(v);
        return;
    }
    match v {
        Value::Object(o) => o.values_mut().for_each(expand_deep),
        Value::Array(a) => a.iter_mut().for_each(expand_deep),
        _ => {}
    }
}

fn deep_has_stub(v: &Value) -> bool {
    if is_stub(v) {
        return true;
    }
    match v {
        Value::Object(o) => o.values().any(deep_has_stub),
        Value::Array(a) => a.iter().any(deep_has_stub),
        _ => false,
    }
}

/// The document with every drawing in the open, for something that reads it all (an export, a plugin, a file). A document
/// with no stubs is lent as it is. One with stubs is copied, each drawing taken from the cache where it can be.
pub fn expanded(doc: &Value) -> Cow<'_, Value> {
    if !deep_has_stub(doc) {
        return Cow::Borrowed(doc);
    }
    Cow::Owned(expanded_owned(doc))
}

/// [`expanded`], always a copy of its own.
pub fn expanded_owned(doc: &Value) -> Value {
    let mut out = doc.clone();
    expand_deep(&mut out);
    out
}

/// The document's drawings map as a copy of its own with every stub opened (an object, empty when there are none).
pub fn expanded_drawings(doc: &Value) -> Value {
    let mut out = doc.get("drawings").cloned().unwrap_or_else(|| Value::Object(serde_json::Map::new()));
    if let Value::Object(ds) = &mut out {
        ds.values_mut().for_each(unpack_in_place);
    }
    out
}

/// The same value with every stub opened, borrowed when there is none.
pub fn expanded_value(v: &Value) -> Cow<'_, Value> {
    expanded(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The tests that read or change the shared cache's size take turns.
    static CACHE_TESTS: Mutex<()> = Mutex::new(());

    fn big(n: usize) -> Value {
        let pts: Vec<Value> = (0..n).map(|i| json!({"x": i as f64 * 1.5, "y": 2, "p": 0.5})).collect();
        json!({"id": "d1", "kind": "vector", "shapes": [{"id": "s", "type": "stroke", "points": pts, "color": "#fff"}]})
    }

    #[test]
    fn base64_round_trips_every_length() {
        for n in 0..40 {
            let data: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(b64_decode(&b64_encode(&data)).unwrap(), data);
        }
        assert!(b64_decode("a").is_none());
        assert!(b64_decode("a!bc").is_none());
    }

    #[test]
    fn a_drawing_packs_and_comes_back_the_same() {
        let d = big(200);
        let stub = pack(&d).expect("big enough");
        assert!(is_stub(&stub));
        assert_eq!(unpack(&stub).unwrap(), d);
        assert_eq!(*resolve(&stub), d);
        // Packing a stub, or a small drawing, does nothing.
        assert!(pack(&stub).is_none());
        assert!(pack(&json!({"id": "x"})).is_none());
        assert!(pack_if(&json!({"id": "x"}), 0).is_none());
        assert!(pack_if(&json!({"id": "x", "kind": "pixel", "pixels": "p"}), 0).is_none());
        assert!(pack_if(&json!({"id": "x", "kind": "vector", "shapes": []}), 0).is_some());
    }

    #[test]
    fn whole_and_fractional_numbers_survive() {
        let d = json!({"kind": "vector", "shapes": [], "a": 3, "b": 3.0, "c": -0.5, "d": 1e21, "e": 0.1, "f": u64::MAX, "g": "é\u{1F600}", "h": null, "i": [true, false]});
        let stub = pack_if(&d, 0).unwrap();
        assert_eq!(unpack(&stub).unwrap(), d);
    }

    #[test]
    fn a_document_reads_the_same_whether_or_not_it_is_packed() {
        let mut doc = json!({"width": 10, "drawings": {"a": big(100), "b": {"id": "b", "kind": "vector", "shapes": []}, "c": {"id": "c", "kind": "pixel", "pixels": {"$blob": "k"}}}});
        let plain = doc.clone();
        assert_eq!(pack_cold(&mut doc, &|_| false, MIN_PACK_BYTES), 1);
        assert!(is_stub(&doc["drawings"]["a"]) && !is_stub(&doc["drawings"]["b"]));
        assert!(has_stubs(&doc));
        assert_eq!(*drawing(&doc, "a").unwrap(), plain["drawings"]["a"]);
        assert_eq!(*drawing(&doc, "b").unwrap(), plain["drawings"]["b"]);
        assert!(drawing(&doc, "zz").is_none());
        assert_eq!(drawings(&doc).count(), 3);
        assert_eq!(ids(&doc).count(), 3);
        assert_eq!(*expanded(&doc), plain);
        assert!(matches!(expanded(&plain), Cow::Borrowed(_)));
        // Opening one for a change.
        drawing_mut(&mut doc, "a").unwrap()["name"] = json!("n");
        assert!(!is_stub(&doc["drawings"]["a"]));
        assert_eq!(doc["drawings"]["a"]["name"], "n");
        // Packing every one, then opening every one.
        assert_eq!(pack_all(&mut doc, 0), 2);
        assert!(is_stub(&doc["drawings"]["a"]) && is_stub(&doc["drawings"]["b"]) && !is_stub(&doc["drawings"]["c"]));
        unpack_all(&mut doc);
        assert!(!has_stubs(&doc));
    }

    #[test]
    fn a_stub_carries_what_its_drawing_may_hold() {
        let stroke = |trim: Value| json!({"type": "stroke", "id": "a", "trim": trim});
        let cases = [
            (json!({"kind": "vector", "shapes": []}), Facts { instances: false, trims: false, pose: false }),
            (json!({"kind": "vector", "shapes": [{"type": "rect"}, stroke(Value::Null)], "pose": null}), Facts { instances: false, trims: false, pose: false }),
            (json!({"kind": "vector", "shapes": [{"type": "instance", "symbolId": "s"}]}), Facts { instances: true, trims: false, pose: false }),
            (json!({"kind": "vector", "shapes": [stroke(json!({"start": 0, "end": 50}))]}), Facts { instances: false, trims: true, pose: false }),
            (json!({"kind": "vector", "shapes": [{"type": "path", "stroke": {"trim": {"end": 20}}}]}), Facts { instances: false, trims: true, pose: false }),
            (json!({"kind": "vector", "shapes": [{"type": "path", "stroke": {"width": 2}}]}), Facts { instances: false, trims: false, pose: false }),
            (json!({"kind": "vector", "shapes": [], "pose": {"b": {"r": 3}}}), Facts { instances: false, trims: false, pose: true }),
        ];
        for (d, want) in cases {
            assert_eq!(Facts::of(&d), want, "{d}");
            let stub = pack_if(&d, 0).unwrap();
            assert!(is_stub(&stub));
            assert_eq!(facts(&stub), Some(want));
            assert_eq!(unpack(&stub).unwrap(), d);
            // The facts in the stub are those of the drawing it opens to.
            assert_eq!(Facts::of(&unpack(&stub).unwrap()), want);
            assert_eq!(shape_count(&stub), d["shapes"].as_array().map(Vec::len));
        }
        assert_eq!(facts(&json!({"kind": "vector"})), None, "an open drawing has no stub facts");
    }

    #[test]
    fn a_stub_without_facts_is_still_a_stub() {
        let d = big(200);
        let mut stub = pack(&d).unwrap();
        assert!(facts(&stub).is_some());
        stub.as_object_mut().unwrap().remove(FACTS);
        assert!(is_stub(&stub), "stubs made before the facts were added still read");
        assert_eq!(facts(&stub), None);
        assert_eq!(unpack(&stub).unwrap(), d);
        assert_eq!(*resolve(&stub), d);
        assert_eq!(shape_count(&stub), Some(1));
        // A fourth field that is not the facts is not a stub.
        stub.as_object_mut().unwrap().insert("zz".into(), json!(1));
        assert!(!is_stub(&stub));
    }

    #[test]
    fn the_cache_lets_go_of_the_oldest() {
        let _own = CACHE_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        clear_cache();
        let stubs: Vec<Value> = (0..6).map(|i| pack_if(&json!({"kind": "vector", "shapes": [], "pad": "x".repeat(2000 + i)}), 0).unwrap()).collect();
        let one = match &stubs[0] {
            s => s[KEY].as_str().unwrap().len() * INFLATE,
        };
        set_budget(one * 3);
        for s in &stubs {
            let _ = resolve(s);
        }
        let (n, bytes, _, _) = cache_stats();
        assert!(n <= 3 && bytes <= one * 4, "{n} held, {bytes} bytes");
        set_budget(DEFAULT_BUDGET);
    }
}

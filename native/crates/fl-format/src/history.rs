//! Undo and redo steps inside a file: a port of `src/core/historyFile.ts` (`readHistory`, `encodeHistory`).
//!
//! A step is two lists of patches (what it did, and how to take it back). A step that only changed pixel drawings
//! stores the rectangle that changed (its pixels before and after) and the block sizes either side; reading works the
//! rest out from the drawing as it is now. `history/steps.json` holds the steps, `history/data.bin` every byte array
//! they refer to.
//!
//! Byte arrays: a patch value holds pixels and sounds as the document does, `{"$blob": key}` with the bytes in the blob
//! map, and a tilemap's cells as a plain list of numbers. In the file they are `{"$bin": [offset, length, kind]}`; the
//! kind is worked out from where the array sits (`pixels` RGBA, `cells` 32 bit, anything else plain bytes), which is
//! what today's Frameling holds there.
//!
//! Not ported (TODO, with the store): steps held as recipes (`rerun`), and the encoding caches that spare autosave
//! from looking at the same pixels twice.

use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::json;
use crate::load::js::*;
use crate::load::Blobs;
use crate::patch::{apply_keeping_quiet, apply_patches, Op, Patch, Seg};

/// The most a file's history may hold (text plus pixel bytes before zipping): 16 MB.
pub const FILE_HISTORY_BYTES: usize = 16 * 1024 * 1024;
/// Redo steps may take this share of the cap.
const REDO_SHARE: f64 = 0.25;
const ALWAYS_KEEP: usize = 10;
/// The in-memory cap (`HISTORY_BYTES` in store.ts).
pub const HISTORY_BYTES: usize = 192 * 1024 * 1024;
/// How many steps the store keeps when nobody said otherwise (`DEFAULT_HISTORY_STEPS`).
pub const DEFAULT_HISTORY_STEPS: usize = 300;

pub const HISTORY_STEPS_ENTRY: &str = "history/steps.json";
pub const HISTORY_DATA_ENTRY: &str = "history/data.bin";

const MAX_STEPS: usize = 5000;
const MAX_BLOCK_PIXELS: i64 = 1 << 26;
const BIN: &str = "$bin";
const BLOB: &str = "$blob";

/// One undo step: what it did, and how to take it back.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub label: String,
    pub at: f64,
    pub patches: Vec<Patch>,
    pub inverse: Vec<Patch>,
    /// A look at another artboard, not an edit.
    pub view: bool,
}

/// The steps a file carried: `undo` oldest first, `redo` with the next step to redo first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RestoredHistory {
    pub undo: Vec<Step>,
    pub redo: Vec<Step>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Bad;

type R<T> = Result<T, Bad>;

static NEXT_BLOB: AtomicU64 = AtomicU64::new(1);

/// Puts bytes in the blob map under a new key and gives back the placeholder.
fn new_blob(blobs: &mut Blobs, bytes: Vec<u8>) -> Value {
    let key = format!("history:{}", NEXT_BLOB.fetch_add(1, Ordering::Relaxed));
    blobs.insert(key.clone(), bytes);
    crate::load::blob_value(&key)
}

fn blob_key(v: &Value) -> Option<&str> {
    match v {
        Value::Object(o) if o.len() == 1 => o.get("$blob").and_then(|k| k.as_str()),
        _ => None,
    }
}

// ---------------------------------------------------------------- bytes in steps

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    U8c,
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    F32,
    F64,
}

impl Kind {
    fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "u8c" => Kind::U8c,
            "u8" => Kind::U8,
            "i8" => Kind::I8,
            "u16" => Kind::U16,
            "i16" => Kind::I16,
            "u32" => Kind::U32,
            "i32" => Kind::I32,
            "f32" => Kind::F32,
            "f64" => Kind::F64,
            _ => return None,
        })
    }
    fn name(self) -> &'static str {
        match self {
            Kind::U8c => "u8c",
            Kind::U8 => "u8",
            Kind::I8 => "i8",
            Kind::U16 => "u16",
            Kind::I16 => "i16",
            Kind::U32 => "u32",
            Kind::I32 => "i32",
            Kind::F32 => "f32",
            Kind::F64 => "f64",
        }
    }
    fn size(self) -> usize {
        match self {
            Kind::U8c | Kind::U8 | Kind::I8 => 1,
            Kind::U16 | Kind::I16 => 2,
            Kind::U32 | Kind::I32 | Kind::F32 => 4,
            Kind::F64 => 8,
        }
    }
    /// The bytes as the document holds them: pixels and sounds as a blob, anything else as a list of numbers.
    fn to_doc(self, bytes: &[u8], blobs: &mut Blobs) -> Value {
        let nums = |f: &dyn Fn(&[u8]) -> f64| Value::Array(bytes.chunks_exact(self.size()).map(|c| n(f(c))).collect());
        match self {
            Kind::U8c | Kind::U8 => new_blob(blobs, bytes.to_vec()),
            Kind::I8 => nums(&|c| c[0] as i8 as f64),
            Kind::U16 => nums(&|c| u16::from_le_bytes([c[0], c[1]]) as f64),
            Kind::I16 => nums(&|c| i16::from_le_bytes([c[0], c[1]]) as f64),
            Kind::U32 => nums(&|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64),
            Kind::I32 => nums(&|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64),
            Kind::F32 => nums(&|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64),
            Kind::F64 => nums(&|c| f64::from_le_bytes(c.try_into().unwrap())),
        }
    }
}

/// The bytes one step holds beyond its text.
#[derive(Default)]
struct Bytes {
    data: Vec<u8>,
}

impl Bytes {
    fn add(&mut self, b: &[u8]) -> (usize, usize) {
        let at = self.data.len();
        self.data.extend_from_slice(b);
        (at, b.len())
    }
    fn reference(&mut self, b: &[u8]) -> Value {
        let (o, l) = self.add(b);
        Value::Array(vec![n(o as f64), n(l as f64)])
    }
}

/// Where a value sits, for telling which kind of typed array it is.
#[derive(Clone, Copy)]
struct Place<'a> {
    key: Option<&'a str>,
    /// The object it sits in is a tilemap drawing.
    in_tilemap: bool,
}

/// Patch values as plain JSON: a byte array becomes `{"$bin": [offset, length, kind]}` into the step's bytes.
fn pack(v: &Value, place: Place, bytes: &mut Bytes, blobs: &Blobs, depth: usize) -> R<Value> {
    if depth > 40 {
        return Err(Bad);
    }
    // A drawing kept packed goes into the file as the drawing it is.
    if crate::packed::is_stub(v) {
        return pack(&crate::packed::resolve(v), place, bytes, blobs, depth);
    }
    if let Some(key) = blob_key(v) {
        // Bytes that aren't there can't be put back later, so the run of steps ends here.
        let b = blobs.get(key).ok_or(Bad)?.as_slice();
        let kind = if place.key == Some("pixels") { Kind::U8c } else { Kind::U8 };
        let (o, l) = bytes.add(b);
        return Ok(bin(o, l, kind));
    }
    match v {
        Value::Array(a) if place.key == Some("cells") && place.in_tilemap && a.iter().all(|x| x.is_number()) => {
            let raw: Vec<u8> = a.iter().flat_map(|x| (to_u32(x.as_f64().unwrap_or(0.0))).to_le_bytes()).collect();
            let (o, l) = bytes.add(&raw);
            Ok(bin(o, l, Kind::U32))
        }
        Value::Array(a) => Ok(Value::Array(a.iter().map(|x| pack(x, Place { key: None, in_tilemap: false }, bytes, blobs, depth + 1)).collect::<R<_>>()?)),
        Value::Object(o) => {
            if o.contains_key(BIN) {
                return Err(Bad);
            }
            let tilemap = string(o.get("kind")) == Some("tilemap");
            let mut out = Obj::new();
            for (k, x) in o {
                out.insert(k.clone(), pack(x, Place { key: Some(k), in_tilemap: tilemap }, bytes, blobs, depth + 1)?);
            }
            Ok(Value::Object(out))
        }
        _ => Ok(v.clone()),
    }
}

fn to_u32(v: f64) -> u32 {
    if !v.is_finite() { 0 } else { (v.trunc().rem_euclid(4294967296.0)) as u32 }
}

fn bin(o: usize, l: usize, kind: Kind) -> Value {
    Value::Object(make(vec![(BIN, Value::Array(vec![n(o as f64), n(l as f64), kind.name().into()]))]))
}

fn unpack(v: &Value, data: &[u8], blobs: &mut Blobs, depth: usize) -> R<Value> {
    if depth > 40 {
        return Err(Bad);
    }
    match v {
        Value::Array(a) => Ok(Value::Array(a.iter().map(|x| unpack(x, data, blobs, depth + 1)).collect::<R<_>>()?)),
        Value::Object(o) => {
            if let Some(r) = o.get(BIN) {
                let r = r.as_array().ok_or(Bad)?;
                let kind = r.get(2).map(|k| to_js_string(k)).and_then(|k| Kind::parse(&k)).ok_or(Bad)?;
                let (at, len) = (whole(r.first()).ok_or(Bad)?, whole(r.get(1)).ok_or(Bad)?);
                if at < 0 || len < 0 || (at + len) as usize > data.len() || len as usize % kind.size() != 0 {
                    return Err(Bad);
                }
                return Ok(kind.to_doc(&data[at as usize..(at + len) as usize], blobs));
            }
            // A name from the memory of the app that saved it: the bytes it stood for aren't in the file.
            if o.contains_key(BLOB) {
                return Err(Bad);
            }
            let mut out = Obj::new();
            for (k, x) in o {
                out.insert(k.clone(), unpack(x, data, blobs, depth + 1)?);
            }
            Ok(Value::Object(out))
        }
        _ => Ok(v.clone()),
    }
}

/// `Number.isInteger(v)`: the integer, or None.
fn whole(v: Option<&Value>) -> Option<i64> {
    let f = v?.as_f64()?;
    (f.is_finite() && f.fract() == 0.0 && f.abs() < 9.0e15).then_some(f as i64)
}

fn bytes_at<'a>(data: &'a [u8], r: Option<&Value>, want: i64) -> R<&'a [u8]> {
    let r = r.and_then(|r| r.as_array()).ok_or(Bad)?;
    let (at, len) = (whole(r.first()).ok_or(Bad)?, whole(r.get(1)).ok_or(Bad)?);
    if len != want || at < 0 || (at + len) as usize > data.len() {
        return Err(Bad);
    }
    Ok(&data[at as usize..(at + len) as usize])
}

// ---------------------------------------------------------------- rectangles of pixels

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    x: i64,
    y: i64,
    w: i64,
    h: i64,
}

impl Rect {
    fn empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    fn to_value(self) -> Value {
        Value::Object(make(vec![("x", n(self.x as f64)), ("y", n(self.y as f64)), ("w", n(self.w as f64)), ("h", n(self.h as f64))]))
    }
}

/// A drawing's held block (x and y left out when the drawing has none).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Block {
    x: Option<i64>,
    y: Option<i64>,
    w: i64,
    h: i64,
}

impl Block {
    fn rect(&self) -> Rect {
        Rect { x: self.x.unwrap_or(0), y: self.y.unwrap_or(0), w: self.w, h: self.h }
    }
    fn to_value(self) -> Value {
        let mut o = Obj::new();
        if let Some(x) = self.x {
            o.insert("x".into(), n(x as f64));
        }
        if let Some(y) = self.y {
            o.insert("y".into(), n(y as f64));
        }
        o.insert("w".into(), n(self.w as f64));
        o.insert("h".into(), n(self.h as f64));
        Value::Object(o)
    }
}

/// A pixel drawing as the steps see it: its block and its RGBA bytes.
struct PixelSide<'a> {
    block: Block,
    pixels: &'a [u8],
    /// The blob placeholder its pixels sit under.
    placeholder: &'a Value,
}

fn num_or_nan(v: Option<&Value>) -> f64 {
    v.and_then(|v| v.as_f64()).unwrap_or(f64::NAN)
}

fn pixel_side<'a>(d: &'a Value, blobs: &'a Blobs) -> Option<PixelSide<'a>> {
    let o = d.as_object()?;
    if string(o.get("kind")) != Some("pixel") {
        return None;
    }
    let int = |k: &str| -> Option<i64> { o.get(k).map(|v| num_or_nan(Some(v))).map(|f| f as i64) };
    let placeholder = o.get("pixels")?;
    let pixels = blob_key(placeholder).and_then(|k| blobs.get(k)).map(|b| b.as_slice()).unwrap_or(&[]);
    Some(PixelSide { block: Block { x: int("x"), y: int("y"), w: num_or_nan(o.get("width")) as i64, h: num_or_nan(o.get("height")) as i64 }, pixels, placeholder })
}

fn union(a: Rect, b: Rect) -> Option<Rect> {
    if a.empty() {
        return if b.empty() { None } else { Some(b) };
    }
    if b.empty() {
        return Some(a);
    }
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Some(Rect { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y })
}

/// Copies the part of `src` (a block at `sr`) that falls inside `dst` (a block at `dr`).
fn copy_over(dst: &mut [u8], dr: Rect, src: &[u8], sr: Rect) -> R<()> {
    if sr.empty() || dr.empty() {
        return Ok(());
    }
    if (src.len() as i64) < sr.w * sr.h * 4 {
        return Err(Bad);
    }
    let (x0, x1) = (dr.x.max(sr.x), (dr.x + dr.w).min(sr.x + sr.w));
    let (y0, y1) = (dr.y.max(sr.y), (dr.y + dr.h).min(sr.y + sr.h));
    if x1 <= x0 || y1 <= y0 {
        return Ok(());
    }
    let run = ((x1 - x0) * 4) as usize;
    for y in y0..y1 {
        let from = (((y - sr.y) * sr.w + (x0 - sr.x)) * 4) as usize;
        let to = (((y - dr.y) * dr.w + (x0 - dr.x)) * 4) as usize;
        dst[to..to + run].copy_from_slice(&src[from..from + run]);
    }
    Ok(())
}

/// A block of `r` filled from a drawing (see-through where the drawing holds nothing).
fn over(d: &PixelSide, r: Rect) -> R<Vec<u8>> {
    let mut out = vec![0u8; (r.w.max(0) * r.h.max(0) * 4) as usize];
    copy_over(&mut out, r, d.pixels, d.block.rect())?;
    Ok(out)
}

/// The smallest rectangle (in `r`'s coordinates) where two blocks of `r`'s size differ, or None when they match.
fn changed_rect(a: &[u8], b: &[u8], r: Rect) -> R<Option<Rect>> {
    let n = (r.w * r.h * 4) as usize;
    if a.len() < n || b.len() < n {
        return Err(Bad);
    }
    let (w, h) = (r.w as usize, r.h as usize);
    let px = |s: &[u8], i: usize| -> [u8; 4] { s[i * 4..i * 4 + 4].try_into().unwrap() };
    let (mut x0, mut x1, mut y0, mut y1) = (w, -1i64, -1i64, -1i64);
    for y in 0..h {
        let row = y * w;
        // Most rows of a stroke are the same, and whole rows compare far quicker than pixels.
        if a[row * 4..(row + w) * 4] == b[row * 4..(row + w) * 4] {
            continue;
        }
        let Some(first) = (0..w).find(|&x| px(a, row + x) != px(b, row + x)) else { continue };
        let last = (first + 1..w).rev().find(|&x| px(a, row + x) != px(b, row + x)).unwrap_or(first);
        if y0 < 0 {
            y0 = y as i64;
        }
        y1 = y as i64;
        x0 = x0.min(first);
        x1 = x1.max(last as i64);
    }
    Ok((y0 >= 0).then(|| Rect { x: r.x + x0 as i64, y: r.y + y0, w: x1 - x0 as i64 + 1, h: y1 - y0 + 1 }))
}

/// What one pixel drawing did in one step, as the file holds it, or None when it ended up the same.
fn pixel_change(id: &str, before: &PixelSide, after: &PixelSide, bytes: &mut Bytes) -> R<Option<Value>> {
    let (rb, ra) = (before.block.rect(), after.block.rect());
    let mut ch = make(vec![("id", id.into()), ("b", before.block.to_value()), ("a", after.block.to_value())]);
    let mut changed = false;
    if let Some(u) = union(rb, ra) {
        let was_own;
        let now_own;
        let was: &[u8] = if rb == u { before.pixels } else { was_own = over(before, u)?; &was_own };
        let now: &[u8] = if ra == u { after.pixels } else { now_own = over(after, u)?; &now_own };
        if let Some(c) = changed_rect(was, now, u)? {
            changed = true;
            let crop = |src: &[u8]| -> R<Vec<u8>> {
                let mut out = vec![0u8; (c.w * c.h * 4) as usize];
                copy_over(&mut out, c, src, u)?;
                Ok(out)
            };
            ch.insert("c".into(), c.to_value());
            let (pb, pa) = (crop(was)?, crop(now)?);
            ch.insert("pb".into(), bytes.reference(&pb));
            ch.insert("pa".into(), bytes.reference(&pa));
        }
    }
    let same = !changed && rb == ra && before.block == after.block;
    Ok(if same { None } else { Some(Value::Object(ch)) })
}

/// The pixels of one side of a change, worked out from the drawing as it is on the other (or this) side: the drawing's
/// own placeholder when it already holds them, otherwise new bytes.
fn side_pixels(d: &PixelSide, block: Block, own: bool, c: Option<Rect>, cbytes: Option<&[u8]>) -> R<Result<Value, Vec<u8>>> {
    let r = block.rect();
    if r.empty() {
        return Ok(Err(Vec::new()));
    }
    // The side the drawing is on already holds exactly these pixels.
    if own && d.block.rect() == r {
        return Ok(Ok(d.placeholder.clone()));
    }
    let mut out = over(d, r)?;
    if let (Some(c), Some(cb)) = (c, cbytes) {
        copy_over(&mut out, r, cb, c)?;
    }
    Ok(Err(out))
}

/// Patches that make a drawing's block `to`, with these pixels: every field set, not just the ones that differ.
fn turn(id: &str, to: Block, pixels: Value) -> Vec<Patch> {
    let base = |k: &str| vec![Seg::Key("drawings".into()), Seg::Key(id.into()), Seg::Key(k.into())];
    let mut out = vec![Patch::replace(base("width"), n(to.w as f64)), Patch::replace(base("height"), n(to.h as f64))];
    for (k, v) in [("x", to.x), ("y", to.y)] {
        out.push(match v {
            None => Patch::remove(base(k)),
            Some(v) => Patch::replace(base(k), n(v as f64)),
        });
    }
    out.push(Patch::replace(base("pixels"), pixels));
    out
}

// ---------------------------------------------------------------- weights

/// `weighValue`: roughly how much memory a patch value holds.
fn weigh_value(v: Option<&Value>, place: Place, blobs: &Blobs, depth: usize) -> usize {
    let Some(v) = v else { return 8 };
    if v.is_null() || depth > 6 {
        return 8;
    }
    if let Some(key) = blob_key(v) {
        return blobs.get(key).map_or(0, |b| b.len());
    }
    match v {
        Value::String(s) => utf16_len(s) * 2,
        Value::Array(a) if place.key == Some("cells") && place.in_tilemap && a.iter().all(|x| x.is_number()) => a.len() * 4,
        Value::Array(a) => 16 + a.iter().map(|x| weigh_value(Some(x), Place { key: None, in_tilemap: false }, blobs, depth + 1)).sum::<usize>(),
        Value::Object(o) => {
            let tilemap = string(o.get("kind")) == Some("tilemap");
            16 + o.iter().map(|(k, x)| weigh_value(Some(x), Place { key: Some(k), in_tilemap: tilemap }, blobs, depth + 1)).sum::<usize>()
        }
        _ => 8,
    }
}

/// Where a patch's value sits: under its path's last key, in a tilemap when the path is a drawing's field.
fn patch_place(p: &Patch) -> Place<'_> {
    let key = match p.path.last() {
        Some(Seg::Key(k)) => Some(k.as_str()),
        _ => None,
    };
    // A tilemap's cells are only ever replaced whole at drawings/<id>/cells.
    let in_tilemap = p.path.len() == 3 && p.path[0].is_key("drawings") && key == Some("cells");
    Place { key, in_tilemap }
}

/// `weighPatches`.
pub fn weigh_patches(list: &[Patch], blobs: &Blobs) -> usize {
    list.iter().map(|p| weigh_value(p.value.as_ref(), patch_place(p), blobs, 1) + 24).sum()
}

// ---------------------------------------------------------------- reading

fn read_block(v: Option<&Value>) -> R<Block> {
    let o = v.and_then(|v| v.as_object()).ok_or(Bad)?;
    let (w, h) = (whole(o.get("w")).ok_or(Bad)?, whole(o.get("h")).ok_or(Bad)?);
    if w < 0 || h < 0 || w * h > MAX_BLOCK_PIXELS {
        return Err(Bad);
    }
    let opt = |k: &str| -> R<Option<i64>> {
        match o.get(k) {
            None => Ok(None),
            Some(v) => whole(Some(v)).map(Some).ok_or(Bad),
        }
    };
    Ok(Block { x: opt("x")?, y: opt("y")?, w, h })
}

fn read_rect(v: &Value) -> R<Rect> {
    let o = v.as_object().ok_or(Bad)?;
    let g = |k: &str| whole(o.get(k)).ok_or(Bad);
    let r = Rect { x: g("x")?, y: g("y")?, w: g("w")?, h: g("h")? };
    if r.w < 1 || r.h < 1 || r.w * r.h > MAX_BLOCK_PIXELS {
        return Err(Bad);
    }
    Ok(r)
}

fn read_patches(v: Option<&Value>, data: &[u8], blobs: &mut Blobs) -> R<Vec<Patch>> {
    let v = v.filter(|v| v.is_array()).ok_or(Bad)?;
    let Value::Array(list) = unpack(v, data, blobs, 0)? else { return Err(Bad) };
    let mut out = Vec::with_capacity(list.len());
    for p in list {
        let Value::Object(mut p) = p else { return Err(Bad) };
        let op = match p.get("op").and_then(|o| o.as_str()) {
            Some("add") => Op::Add,
            Some("remove") => Op::Remove,
            Some("replace") => Op::Replace,
            _ => return Err(Bad),
        };
        let path = p.get("path").and_then(|p| p.as_array()).ok_or(Bad)?;
        let mut segs = Vec::with_capacity(path.len());
        for s in path {
            segs.push(match s {
                Value::String(k) if k == "__proto__" || k == "constructor" || k == "prototype" => return Err(Bad),
                Value::String(k) => Seg::Key(k.clone()),
                v => Seg::Index(whole(Some(v)).ok_or(Bad)?),
            });
        }
        // Files saved by 0.5.15 and earlier could hold only the name of a drawing's pixels, which says nothing once the app
        // has closed. Undo stops short of such a step rather than scrambling the drawing.
        if segs.last().is_some_and(|s| s.is_key(BLOB)) {
            return Err(Bad);
        }
        out.push(Patch { op, path: segs, value: p.shift_remove("value") });
    }
    Ok(out)
}

/// One step as the file holds it, made into a step. `state` is the document on one side of it: `own_after` for a step
/// Undo will take back, otherwise one Redo will do again.
fn restore(rec: &Value, data: &[u8], state: &Value, own_after: bool, blobs: &mut Blobs) -> R<Step> {
    let rec = rec.as_object().ok_or(Bad)?;
    let label = string(rec.get("l")).ok_or(Bad)?.to_string();
    let at = fin(rec.get("at")).ok_or(Bad)?;
    let (o, len) = (whole(rec.get("o")).ok_or(Bad)?, whole(rec.get("n")).ok_or(Bad)?);
    if o < 0 || len < 0 || (o + len) as usize > data.len() {
        return Err(Bad);
    }
    let mine = &data[o as usize..(o + len) as usize];
    let mut patches = read_patches(rec.get("p"), mine, blobs)?;
    let mut inverse = read_patches(rec.get("i"), mine, blobs)?;
    let px = match rec.get("px") {
        None => &[][..],
        Some(Value::Array(a)) => &a[..],
        Some(_) => return Err(Bad),
    };
    // Worked out against the drawing as the map holds it, and only then are the new bytes put in the map.
    let mut fresh = Vec::new();
    for raw in px {
        let raw = raw.as_object().ok_or(Bad)?;
        let id = string(raw.get("id")).ok_or(Bad)?;
        let d = state.get("drawings").and_then(|ds| ds.get(id)).ok_or(Bad)?; // a pixel drawing: never packed
        let side = pixel_side(d, blobs).ok_or(Bad)?;
        let b = read_block(raw.get("b"))?;
        let a = read_block(raw.get("a"))?;
        let c = raw.get("c").map(read_rect).transpose()?;
        let want = c.map_or(0, |c| c.w * c.h * 4);
        let pb = c.map(|_| bytes_at(mine, raw.get("pb"), want)).transpose()?;
        let pa = c.map(|_| bytes_at(mine, raw.get("pa"), want)).transpose()?;
        let after = side_pixels(&side, a, own_after, c, pa)?;
        let before = side_pixels(&side, b, !own_after, c, pb)?;
        fresh.push((id.to_string(), a, after, b, before));
    }
    for (id, a, after, b, before) in fresh {
        let mut put = |px: Result<Value, Vec<u8>>| px.unwrap_or_else(|bytes| new_blob(blobs, bytes));
        let (after, before) = (put(after), put(before));
        patches.extend(turn(&id, a, after));
        inverse.splice(0..0, turn(&id, b, before));
    }
    Ok(Step { label, at, patches, inverse, view: rec.get("view") == Some(&Value::Bool(true)) })
}

/// True when a document's history can go in a file as it stands (no symbol or variation open for editing).
pub fn history_fits_file(doc: &Value) -> bool {
    let editing = doc.get("editing").and_then(|e| e.as_array()).is_some_and(|e| !e.is_empty());
    let variation = doc.get("artboards").and_then(|a| a.as_array()).is_some_and(|a| a.iter().any(|b| b.get("variationOf").is_some_and(|v| !v.is_null() && v != "" && v != &Value::Bool(false) && v != 0)));
    !editing && !variation
}

/// `readHistory`: the steps a file carried, put back against the drawing as it opened. Newest first from the drawing,
/// so when the in-memory limits are reached it is the oldest that stop. A step that doesn't fit ends the run there.
/// `max_steps` is the store's step limit (`historyStepsNow`). New pixel arrays go into `blobs`.
pub fn read_history(doc: &Value, note: &Value, steps: Option<&[u8]>, data: Option<&[u8]>, max_steps: usize, blobs: &mut Blobs) -> Option<RestoredHistory> {
    if fin(note.as_object()?.get("v")) != Some(1.0) || !history_fits_file(doc) {
        return None;
    }
    let file = crate::load::parse_json(steps?).ok()?;
    let f = file.as_object()?;
    if fin(f.get("v")) != Some(1.0) {
        return None;
    }
    let (undo_recs, redo_recs) = (arr(f.get("undo"))?, arr(f.get("redo"))?);
    if undo_recs.len() > MAX_STEPS || redo_recs.len() > MAX_STEPS {
        return None;
    }
    let bytes = data.unwrap_or(&[]);
    let (mut weight, mut count) = (0usize, 0usize);
    let mut room = |s: &Step, blobs: &Blobs| -> bool {
        let w = weigh_patches(&s.patches, blobs) + weigh_patches(&s.inverse, blobs);
        if count >= max_steps || (count >= ALWAYS_KEEP && weight + w > HISTORY_BYTES) {
            return false;
        }
        weight += w;
        count += 1;
        true
    };
    let mut undo = Vec::new();
    let mut state = doc.clone();
    for rec in undo_recs.iter().rev() {
        let Ok(s) = restore(rec, bytes, &state, true, blobs) else { break };
        if !room(&s, blobs) {
            break;
        }
        // What was read stays; older steps don't fit this drawing.
        let ok = apply_patches(&mut state, &s.inverse).is_ok();
        undo.push(s);
        if !ok {
            break;
        }
    }
    undo.reverse();
    let mut redo = Vec::new();
    let mut state = doc.clone();
    for rec in redo_recs {
        let Ok(s) = restore(rec, bytes, &state, false, blobs) else { break };
        if !room(&s, blobs) {
            break;
        }
        let ok = apply_patches(&mut state, &s.patches).is_ok();
        redo.push(s);
        if !ok {
            break;
        }
    }
    (!undo.is_empty() || !redo.is_empty()).then_some(RestoredHistory { undo, redo })
}

// ---------------------------------------------------------------- writing

/// The undo and redo steps to put in a file, with the document they belong to.
pub struct HistorySource<'a> {
    /// The document as it is now.
    pub doc: &'a Value,
    /// Oldest first.
    pub undo: &'a [Step],
    /// The next step to redo is last.
    pub redo: &'a [Step],
}

impl RestoredHistory {
    /// The stacks the store makes of these steps: redo reversed (its top is the next step) and cut to `max_steps`.
    pub fn as_stacks(&self, max_steps: usize) -> (Vec<Step>, Vec<Step>) {
        let mut redo: Vec<Step> = self.redo.iter().rev().cloned().collect();
        if redo.len() > max_steps {
            redo.drain(..redo.len() - max_steps);
        }
        (self.undo.clone(), redo)
    }
}

pub struct HistorySaved {
    /// `history/steps.json`, and `history/data.bin` when any step holds bytes.
    pub files: Vec<(String, Vec<u8>)>,
    /// For `doc.json`.
    pub note: Value,
    pub kept_undo: usize,
    pub kept_redo: usize,
    /// Steps left out to keep the file small.
    pub dropped: usize,
    /// Text and bytes before zipping.
    pub bytes: usize,
}

struct Encoded {
    rec: Obj,
    bytes: Vec<u8>,
    size: usize,
}

enum Made {
    Done(Encoded),
    Over,
}

fn drawing<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    // Only pixel drawings are looked into (a packed one is a vector drawing, and shows as neither pixel nor tile here).
    doc.get("drawings")?.get(id) // pixel drawings only
}

const PIXEL_KEYS: [&str; 5] = ["pixels", "width", "height", "x", "y"];

/// A step with every byte array named whole. A live step that swaps one for another holds just the new name, at
/// `drawings/<id>/pixels/$blob`; the file needs the array itself, so it becomes a patch on `drawings/<id>/pixels`.
fn whole_arrays(s: &Step) -> std::borrow::Cow<'_, Step> {
    let named = |p: &Patch| p.op != Op::Remove && p.path.last().is_some_and(|k| k.is_key(BLOB));
    if !s.patches.iter().chain(&s.inverse).any(named) {
        return std::borrow::Cow::Borrowed(s);
    }
    let mut s = s.clone();
    for p in s.patches.iter_mut().chain(&mut s.inverse).filter(|p| named(p)) {
        p.path.pop();
        p.value = p.value.take().map(|key| Value::Object(make(vec![(BLOB, key)])));
    }
    std::borrow::Cow::Owned(s)
}

/// The pixel drawings a step only changed by replacing their block (and nothing else about them), in the order the
/// patches name them. Kinds are checked by the caller on both sides.
fn diffable_candidates(s: &Step) -> Vec<String> {
    let mut ok: indexmap::IndexMap<String, bool> = indexmap::IndexMap::new();
    for p in s.patches.iter().chain(&s.inverse) {
        if !p.path.first().is_some_and(|k| k.is_key("drawings")) || p.path.len() < 2 {
            continue;
        }
        let id = p.path[1].as_key();
        let fine = p.path.len() == 3 && PIXEL_KEYS.iter().any(|k| p.path[2].as_key() == *k);
        let e = ok.entry(id).or_insert(true);
        *e = *e && fine;
    }
    ok.into_iter().filter(|(_, f)| *f).map(|(id, _)| id).collect()
}

fn is_pixel(d: Option<&Value>) -> bool {
    d.and_then(|d| d.get("kind")).and_then(|k| k.as_str()) == Some("pixel")
}

/// One step as the file holds it, or `Over` when its pixels alone pass `room`. `before` and `after` are the drawings
/// the candidates had on either side.
fn encode_step(s: &Step, before: &[(String, Value)], after: &[(String, Value)], blobs: &Blobs, room: f64) -> R<Made> {
    let mut bytes = Bytes::default();
    let ids: Vec<&str> = before.iter().zip(after).filter(|((_, b), (_, a))| is_pixel(Some(b)) && is_pixel(Some(a))).map(|((id, _), _)| id.as_str()).collect();
    let mut px = Vec::new();
    for ((id, b), (_, a)) in before.iter().zip(after) {
        if !ids.contains(&id.as_str()) {
            continue;
        }
        let (Some(b), Some(a)) = (pixel_side(b, blobs), pixel_side(a, blobs)) else { continue };
        if let Some(ch) = pixel_change(id, &b, &a, &mut bytes)? {
            px.push(ch);
        }
        if bytes.data.len() as f64 > room {
            return Ok(Made::Over);
        }
    }
    let keep = |p: &&Patch| !(p.path.first().is_some_and(|k| k.is_key("drawings")) && p.path.get(1).is_some_and(|id| ids.contains(&id.as_key().as_str())));
    let pack_list = |list: &[Patch], bytes: &mut Bytes| -> R<Value> {
        let mut out = Vec::new();
        for p in list.iter().filter(keep) {
            let mut o = make(vec![("op", p.op.name().into()), ("path", Value::Array(p.path.iter().map(Seg::to_value).collect()))]);
            if let Some(v) = &p.value {
                o.insert("value".into(), pack(v, patch_place(p), bytes, blobs, 2)?);
            }
            out.push(Value::Object(o));
        }
        Ok(Value::Array(out))
    };
    let mut rec = make(vec![("l", s.label.clone().into()), ("at", n(s.at))]);
    if s.view {
        rec.insert("view".into(), Value::Bool(true));
    }
    rec.insert("p".into(), pack_list(&s.patches, &mut bytes)?);
    rec.insert("i".into(), pack_list(&s.inverse, &mut bytes)?);
    if !px.is_empty() {
        rec.insert("px".into(), Value::Array(px));
    }
    let text = json::to_string(&Value::Object(rec.clone())).map_err(|_| Bad)?;
    let size = utf16_len(&text) + bytes.data.len();
    Ok(Made::Done(Encoded { rec, bytes: bytes.data, size }))
}

/// Walks a stack from the newest step back, encoding each, until `limit` bytes are used or a step can't be run.
fn walk_steps(list: &[Step], start: &Value, undo: bool, mut used: f64, limit: f64, blobs: &Blobs) -> (Vec<Encoded>, f64) {
    let mut out = Vec::new();
    let mut cur = start.clone();
    for s in list.iter().rev() {
        let s = &*whole_arrays(s);
        let ids = diffable_candidates(s);
        let grab = |doc: &Value| -> Vec<(String, Value)> { ids.iter().map(|id| (id.clone(), drawing(doc, id).cloned().unwrap_or(Value::Null))).collect() };
        let was = grab(&cur);
        let ran = if undo { apply_keeping_quiet(&mut cur, &s.inverse, &s.patches) } else { apply_keeping_quiet(&mut cur, &s.patches, &s.inverse) };
        if ran.is_err() {
            break;
        }
        let now = grab(&cur);
        let room = limit - used;
        let made = if undo { encode_step(s, &now, &was, blobs, room) } else { encode_step(s, &was, &now, blobs, room) };
        let enc = match made {
            Ok(Made::Done(e)) => e,
            _ => break,
        };
        if used + enc.size as f64 > limit {
            break;
        }
        used += enc.size as f64;
        out.push(enc);
    }
    (out, used)
}

/// `encodeHistory`: the steps ready for the file, newest kept first and the oldest dropped once `cap` is full. None
/// when there is nothing to keep. A step that can't be written stops there, with everything older.
pub fn encode_history(src: &HistorySource, blobs: &Blobs, cap: usize) -> Option<HistorySaved> {
    if !history_fits_file(src.doc) {
        return None;
    }
    let (redo, used) = walk_steps(src.redo, src.doc, false, 0.0, cap as f64 * REDO_SHARE, blobs);
    let (mut undo, used) = walk_steps(src.undo, src.doc, true, used, cap as f64, blobs);
    undo.reverse();
    if undo.is_empty() && redo.is_empty() {
        return None;
    }
    let mut data = Vec::new();
    let mut record = |enc: &Encoded| -> Value {
        let mut rec = enc.rec.clone();
        rec.insert("o".into(), n(data.len() as f64));
        rec.insert("n".into(), n(enc.bytes.len() as f64));
        data.extend_from_slice(&enc.bytes);
        Value::Object(rec)
    };
    let undo_recs: Vec<Value> = undo.iter().map(&mut record).collect();
    let redo_recs: Vec<Value> = redo.iter().map(&mut record).collect();
    let file = make(vec![("v", n(1.0)), ("undo", Value::Array(undo_recs)), ("redo", Value::Array(redo_recs))]);
    let mut files = vec![(HISTORY_STEPS_ENTRY.to_string(), json::to_vec(&Value::Object(file)).ok()?)];
    if !data.is_empty() {
        files.push((HISTORY_DATA_ENTRY.to_string(), data));
    }
    let dropped = src.undo.len() - undo.len() + src.redo.len() - redo.len();
    let mut note = make(vec![("v", n(1.0)), ("undo", n(undo.len() as f64)), ("redo", n(redo.len() as f64))]);
    if dropped > 0 {
        note.insert("dropped".into(), n(dropped as f64));
    }
    Some(HistorySaved { files, note: Value::Object(note), kept_undo: undo.len(), kept_redo: redo.len(), dropped, bytes: used as usize })
}

/// A step as plain JSON, the form the reference files use: blob placeholders become `{bytes, fnv}`.
pub fn step_to_plain(s: &Step, blobs: &Blobs) -> Value {
    let list = |l: &[Patch]| Value::Array(l.iter().map(Patch::to_value).collect());
    let mut o = make(vec![("label", s.label.clone().into()), ("at", n(s.at)), ("patches", list(&s.patches)), ("inverse", list(&s.inverse))]);
    if s.view {
        o.insert("view".into(), Value::Bool(true));
    }
    let mut v = Value::Object(o);
    crate::load::fill_blobs(&mut v, blobs);
    v
}

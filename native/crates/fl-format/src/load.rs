//! Opening a `.frameling` file: a port of `loadFile` in `src/io/file.ts` (unzip, migrate, repair).
//!
//! The document comes out as a plain `serde_json::Value`, repaired exactly the way the TypeScript loader repairs it, so a
//! later step can deserialise it into the typed model. Byte arrays (pixels, sounds, reference pictures) are not in the
//! Value: a placeholder `{"$blob": key}` stands in, and the bytes sit in `Loaded::blobs` under that key.
//!
//! The undo and redo steps a file carries come back in `Loaded::history` (`readHistory`, see [`crate::history`]).

mod build;
mod order;
pub mod img;
pub mod js;
pub mod read;
mod shapes;
pub use shapes::MAX_FOLDER_DEPTH;
pub mod variations;

use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;

use js::*;

/// What the TypeScript calls `MAX_UNZIPPED`: entries bigger than this are skipped.
pub const MAX_UNZIPPED: u64 = 1024 * 1024 * 1024;
/// The newest file version this loader reads (`NEWEST_FORMAT_VERSION`).
pub const NEWEST_FORMAT_VERSION: f64 = 5.0;

/// An error whose message is already fit to show to a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileProblem {
    pub message: String,
}

impl FileProblem {
    pub fn new(message: impl Into<String>) -> Self {
        FileProblem { message: message.into() }
    }
    pub fn damaged() -> Self {
        Self::new("This file looks damaged, so Frameling could not open it.")
    }
    fn not_a_file() -> Self {
        Self::new("That doesn't look like a Frameling file, so it could not be opened.")
    }
}

impl std::fmt::Display for FileProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FileProblem {}

/// The unzipped entries that matter, by name.
pub type Entries = HashMap<String, Vec<u8>>;
/// Byte arrays held outside the document Value, by the key in the `{"$blob": key}` placeholder (see `blobs.rs`: they are shared).
/// Pixel drawings: `drawing:<drawing id>` (RGBA, the painted part only). Sounds and pictures: their zip entry name.
pub use crate::blobs::Blobs;

pub struct Loaded {
    pub doc: Value,
    pub manifest: Value,
    /// Small repairs made while opening, in plain words.
    pub warnings: Vec<String>,
    pub blobs: Blobs,
    /// The undo and redo steps the file carried, put back against the document. Their pixels are in `blobs` too.
    pub history: Option<crate::history::RestoredHistory>,
}

/// FNV-1a, 32 bits, as eight hex digits.
pub fn fnv1a(bytes: &[u8]) -> String {
    let mut h: u32 = 0x811c9dc5;
    for b in bytes {
        h ^= *b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    format!("{h:08x}")
}

impl Loaded {
    /// The result as plain JSON, the form the reference files use: every blob placeholder becomes `{bytes, fnv}`.
    pub fn to_plain(&self) -> Value {
        let mut doc = self.doc.clone();
        fill_blobs(&mut doc, &self.blobs);
        let mut out = Obj::new();
        out.insert("doc".into(), doc);
        out.insert("manifest".into(), self.manifest.clone());
        out.insert("warnings".into(), Value::Array(self.warnings.iter().map(|w| Value::String(w.clone())).collect()));
        if self.history.is_some() {
            out.insert("history".into(), Value::Bool(true));
        }
        Value::Object(out)
    }
}

pub(crate) fn fill_blobs(v: &mut Value, blobs: &Blobs) {
    match v {
        Value::Object(o) => {
            if o.len() == 1 {
                if let Some(Value::String(key)) = o.get("$blob") {
                    let bytes = blobs.get(key).map(|b| b.as_slice()).unwrap_or(&[]);
                    *v = Value::Object(make(vec![("bytes", n(bytes.len() as f64)), ("fnv", Value::String(fnv1a(bytes)))]));
                    return;
                }
            }
            o.values_mut().for_each(|x| fill_blobs(x, blobs));
        }
        Value::Array(a) => a.iter_mut().for_each(|x| fill_blobs(x, blobs)),
        _ => {}
    }
}

fn wanted(name: &str) -> bool {
    name == "manifest.json" || name == "doc.json" || name.starts_with("pixels/") || name.starts_with("audio/") || name.starts_with("pictures/") || name.starts_with("history/")
}

/// The entries of a file that matter. Entries over 1 GB are skipped.
fn unzip_file(bytes: &[u8]) -> Result<Entries, FileProblem> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| FileProblem::not_a_file())?;
    let mut entries = Entries::new();
    for i in 0..zip.len() {
        let name = {
            let f = zip.by_index_raw(i).map_err(|_| FileProblem::not_a_file())?;
            let Ok(name) = f.name() else { continue };
            if f.size() > MAX_UNZIPPED || !wanted(&name) {
                continue;
            }
            name.into_owned()
        };
        let mut f = zip.by_index(i).map_err(|_| FileProblem::not_a_file())?;
        let mut buf = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut buf).map_err(|_| FileProblem::not_a_file())?;
        entries.insert(name, buf);
    }
    if !entries.contains_key("manifest.json") || !entries.contains_key("doc.json") {
        return Err(FileProblem::not_a_file());
    }
    Ok(entries)
}

/// `strFromU8` then `JSON.parse`: a leading byte order mark is dropped, bad UTF-8 becomes U+FFFD.
pub(crate) fn parse_json(bytes: &[u8]) -> Result<Value, ()> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut v: Value = serde_json::from_str(text).map_err(|_| ())?;
    normalise_numbers(&mut v);
    Ok(v)
}

/// Version 1 counted a back and forth clip's repeat in full trips; version 2 counts each direction (2 per trip).
fn double_bounce_repeats(clips: Option<&mut Value>) {
    let Some(Value::Array(list)) = clips else { return };
    for c in list {
        let Value::Object(c) = c else { continue };
        if !matches!(string(c.get("direction")), Some("pingpong" | "pingpong-reverse")) {
            continue;
        }
        match fin(c.get("repeat")) {
            Some(r) => {
                c.insert("repeat".into(), n(round(r) * 2.0));
            }
            None if !is_true(c.get("loop")) => {
                c.insert("repeat".into(), n(2.0));
            }
            None => {}
        }
    }
}

/// One step per format version. Version 1 to 2: back and forth clips count each direction as one repeat.
/// Version 2 to 3: nothing to change in older files.
fn migrate(raw: &mut Obj, from: f64) {
    let mut v = from;
    while v < build::FORMAT_VERSION {
        if v == 1.0 {
            double_bounce_repeats(raw.get_mut("clips"));
            if let Some(Value::Array(boards)) = raw.get_mut("artboards") {
                for a in boards {
                    let Value::Object(a) = a else { continue };
                    if let Some(Value::Object(c)) = a.get_mut("content") {
                        double_bounce_repeats(c.get_mut("clips"));
                    }
                    if let Some(Value::Object(ov)) = a.get_mut("overrides") {
                        if let Some(Value::Object(stage)) = ov.get_mut("stage") {
                            if let Some(Value::Object(set)) = stage.get_mut("set") {
                                double_bounce_repeats(set.get_mut("clips"));
                            }
                        }
                    }
                }
            }
        }
        raw.insert("version".into(), n(v + 1.0));
        v += 1.0;
    }
}

/// The placeholder that stands in for a byte array in the document.
pub fn blob_value(key: &str) -> Value {
    build::blob(key)
}

/// Opens a `.frameling` file. The document is repaired the way `loadFile` repairs it; `Err` carries the message to show.
pub fn load_file(bytes: &[u8]) -> Result<Loaded, FileProblem> {
    open_file(bytes, false)
}

/// [`load_file`] where the drawings are repaired and packed one after another as the document's text is read, whenever the file
/// allows it (it has its lineage, and no undo steps or variations to look into the drawings). The answer is the same document.
pub fn load_file_streaming(bytes: &[u8]) -> Result<Loaded, FileProblem> {
    open_file(bytes, true)
}

/// What the manifest says about the file: its version, or the message to show when it is not one this loader opens.
fn check_manifest(manifest: &Value, raw_is_object: bool) -> Result<f64, FileProblem> {
    let (Some(mo), true) = (manifest.as_object(), raw_is_object) else { return Err(FileProblem::not_a_file()) };
    if string(mo.get("format")) != Some("frameling") {
        return Err(FileProblem::not_a_file());
    }
    let version = match mo.get("version") {
        Some(Value::Number(v)) => v.as_f64().unwrap_or(f64::NAN),
        _ => return Err(FileProblem::damaged()),
    };
    if !is_int(version) || version < 1.0 {
        return Err(FileProblem::damaged());
    }
    if version > NEWEST_FORMAT_VERSION {
        return Err(FileProblem::new(format!("This file was made with a newer Frameling (file version {}). Update Frameling and try again.", num_str(version))));
    }
    Ok(version)
}

/// How many drawings are read before their stubs are made, and how many shapes at the most they hold together.
const PACK_EVERY: usize = 64;
const PACK_SHAPES: usize = 256;
/// A drawing with this many shapes is left open while the text is read (the last one only) and packed once the text is let go:
/// packed while the text is held, the text sits beside it at the height of the open.
const BIG_DRAWING_SHAPES: usize = 1024;

/// The top level of `doc.json`, read as it is parsed: everything goes into a map as usual except `drawings`, whose drawings are
/// each repaired and (the vector ones) packed the moment they are read, so the file's whole tree never exists at once.
struct Top<'a, 'e> {
    ctx: &'a mut build::Ctx<'e>,
    read: &'a mut Option<Obj>,
}

impl<'de> serde::de::Visitor<'de> for Top<'_, '_> {
    type Value = Obj;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a document")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Obj, A::Error> {
        let mut raw = Obj::new();
        let mut keys: Vec<String> = Vec::new();
        while let Some(key) = m.next_key::<String>()? {
            keys.push(key.clone());
            if key == "drawings" {
                if self.read.is_some() {
                    return Err(serde::de::Error::custom("drawings twice"));
                }
                // Only a file whose drawings need nothing from the rest (each already has its lineage, and the sizes are known).
                let (width, height) = (num(raw.get("width"), 0.0), num(raw.get("height"), 0.0));
                if is_true(raw.get("lineage")) && width >= 1.0 && height >= 1.0 && !raw.contains_key("drawings") {
                    *self.read = Some(m.next_value_seed(Drawings { ctx: &mut *self.ctx, width, height })?);
                    continue;
                }
            }
            let mut v: Value = m.next_value()?;
            normalise_numbers(&mut v);
            raw.insert(key, v);
        }
        self.ctx.top_keys = keys;
        Ok(raw)
    }
}

struct Drawings<'a, 'e> {
    ctx: &'a mut build::Ctx<'e>,
    width: f64,
    height: f64,
}

impl<'de> serde::de::DeserializeSeed<'de> for Drawings<'_, '_> {
    type Value = Obj;
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<Obj, D::Error> {
        d.deserialize_map(self)
    }
}

/// Packs the drawings that wait, and puts each stub where its drawing was held. The drawings are let go of here, on this thread.
fn pack_waiting(out: &mut Obj, waiting: &mut Vec<(String, Value)>, pool: &Option<rayon::ThreadPool>) {
    let stubs = crate::packed::pack_batch(pool.as_ref(), &waiting.iter().map(|(_, d)| d).collect::<Vec<_>>(), crate::packed::MIN_PACK_BYTES);
    for ((id, d), stub) in waiting.drain(..).zip(stubs) {
        if let Some(slot) = out.get_mut(&id) {
            *slot = stub.unwrap_or(d);
        }
    }
}

impl<'de> serde::de::Visitor<'de> for Drawings<'_, '_> {
    type Value = Obj;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the drawings")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Obj, A::Error> {
        use serde::de::Error;
        let mut out = Obj::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut waiting: Vec<(String, Value)> = Vec::new();
        let (mut shapes, mut pool) = (0usize, None);
        // The big drawing left open for after the text (its id).
        let mut big: Option<String> = None;
        while let Some(id) = m.next_key::<String>()? {
            let mut v: Value = m.next_value()?;
            // A repeated id is read the plain way, which keeps the last.
            if !seen.insert(id.clone()) {
                return Err(A::Error::custom("an id twice"));
            }
            normalise_numbers(&mut v);
            let read = self.ctx.read_drawing(&id, &mut v, self.width, self.height).map_err(|e| A::Error::custom(e.message))?;
            drop(v);
            let Some(r) = read else { continue };
            if r.get("kind").and_then(Value::as_str) != Some("vector") {
                out.insert(id, r);
                continue;
            }
            let count = r.get("shapes").and_then(Value::as_array).map_or(0, Vec::len);
            if count >= BIG_DRAWING_SHAPES {
                // Held open, so that it packs after the text is let go. A second big one makes the first pack now.
                if let Some(prev) = big.replace(id.clone()) {
                    if let Some(d) = out.get_mut(&prev).map(std::mem::take) {
                        waiting.push((prev, d));
                        shapes = PACK_SHAPES;
                    }
                }
                out.insert(id, r);
            } else {
                shapes += count;
                out.insert(id.clone(), Value::Null);
                waiting.push((id, r));
            }
            if waiting.len() >= PACK_EVERY || shapes >= PACK_SHAPES {
                let pool = pool.get_or_insert_with(crate::packed::pack_pool);
                pack_waiting(&mut out, &mut waiting, pool);
                shapes = 0;
            }
        }
        if !waiting.is_empty() {
            let pool = pool.get_or_insert_with(crate::packed::pack_pool);
            pack_waiting(&mut out, &mut waiting, pool);
        }
        Ok(out)
    }
}

/// The text of `doc.json` read the streaming way: the document without its drawings, and the drawings read (some of them
/// packed) on the way. `None` when anything is odd, and the caller reads the plain way, which gives the same answer or the error.
fn read_streaming(text: &str, ctx: &mut build::Ctx) -> Option<(Obj, Option<Obj>)> {
    use serde::Deserializer;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut read = None;
    let mut de = serde_json::Deserializer::from_str(text);
    let raw = de.deserialize_map(Top { ctx, read: &mut read }).ok()?;
    de.end().ok()?;
    Some((raw, read))
}

/// [`load_file`], and with `stream` the drawings are repaired and packed one after another as the text is read (the app's open).
fn open_file(bytes: &[u8], stream: bool) -> Result<Loaded, FileProblem> {
    let mut entries = unzip_file(bytes)?;
    // The document's text is let go of as soon as it is read: for a big document it is tens of megabytes that would sit beside its tree.
    let doc_text = entries.remove("doc.json").ok_or_else(FileProblem::not_a_file)?;
    let manifest = parse_json(&entries["manifest.json"]).map_err(|_| FileProblem::damaged())?;
    let entries = entries;
    let mut ctx = build::Ctx::new(&entries);
    let mut streamed: Option<(Obj, Option<Obj>)> = None;
    if stream && check_manifest(&manifest, true).is_ok() {
        let text = String::from_utf8_lossy(&doc_text);
        streamed = read_streaming(&text, &mut ctx);
        if streamed.is_none() {
            ctx = build::Ctx::new(&entries);
        }
    }
    let (raw, read) = match streamed {
        Some((raw, read)) => (raw, read),
        None => match parse_json(&doc_text) {
            Ok(Value::Object(raw)) => (raw, None),
            Ok(_) => return Err(check_manifest(&manifest, false).err().unwrap_or_else(FileProblem::damaged)),
            Err(()) => return Err(FileProblem::damaged()),
        },
    };
    let text_len = doc_text.len();
    drop(doc_text);
    // A big text leaves a big hole: handed back now, the packing of the one huge drawing does not grow the open's peak beside it.
    if read.as_ref().is_some_and(|r| r.values().any(|d| !crate::packed::is_stub(d) && d.get("kind").and_then(Value::as_str) == Some("vector"))) && text_len >> 20 >= 8 {
        crate::packed::release_memory();
    }
    let version = check_manifest(&manifest, true)?;
    let mut raw = raw;
    migrate(&mut raw, version);
    let note = raw.get("history").cloned();
    let doc = ctx.build_doc_with(raw, read)?;
    // The undo steps are put back against a copy of the document that still has its drawings packed: a step that reaches inside one opens
    // it in the copy (`patch::apply_one`), and the pixel drawings the steps look at are never packed. Opening every drawing first cost a
    // big document most of its open (and several times its memory) for nothing.
    let doc = Value::Object(doc);
    let mut blobs = ctx.blobs;
    let steps = entries.get(crate::history::HISTORY_STEPS_ENTRY).map(|b| b.as_slice());
    let data = entries.get(crate::history::HISTORY_DATA_ENTRY).map(|b| b.as_slice());
    let history = note.and_then(|note| crate::history::read_history(&doc, &note, steps, data, crate::history::DEFAULT_HISTORY_STEPS, &mut blobs));
    Ok(Loaded { doc, manifest, warnings: ctx.warnings, blobs, history })
}

/// [`load_file`] for the app: the document comes back with its big vector drawings already packed (see [`crate::packed`]), squeezed by
/// the thread that made them, so the memory the open used goes back to the system when this returns, not when somebody else frees it.
/// `FRAMELING_NO_PACK=1` leaves everything open.
pub fn load_file_packed(bytes: &[u8]) -> Result<Loaded, FileProblem> {
    let packing = std::env::var_os("FRAMELING_NO_PACK").is_none();
    // Each drawing is repaired and packed as it is read, so the whole file's tree is never held (a file that cannot be read that
    // way is, and what is left unpacked is packed below).
    let mut l = if packing && std::env::var_os("FRAMELING_NO_STREAM").is_none() { load_file_streaming(bytes)? } else { load_file(bytes)? };
    if packing {
        let mut n = crate::packed::pack_all(&mut l.doc, crate::packed::MIN_PACK_BYTES);
        if let Some(Value::Object(ds)) = l.doc.get("drawings") {
            n += ds.values().filter(|d| crate::packed::is_stub(d)).count();
        }
        if n >= 64 {
            crate::packed::release_memory();
        }
    }
    Ok(l)
}

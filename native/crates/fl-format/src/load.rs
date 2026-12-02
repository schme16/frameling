//! Opening a `.frameling` file: a port of `loadFile` in `src/io/file.ts` (unzip, migrate, repair).
//!
//! The document comes out as a plain `serde_json::Value`, repaired exactly the way the TypeScript loader repairs it, so a
//! later step can deserialise it into the typed model. Byte arrays (pixels, sounds, reference pictures) are not in the
//! Value: a placeholder `{"$blob": key}` stands in, and the bytes sit in `Loaded::blobs` under that key.
//!
//! The undo and redo steps a file carries come back in `Loaded::history` (`readHistory`, see [`crate::history`]).

mod build;
pub mod img;
pub mod js;
pub mod read;
mod shapes;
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
    let mut entries = unzip_file(bytes)?;
    // The document's text is let go of as soon as it is read: for a big document it is tens of megabytes that would sit beside its tree.
    let doc_text = entries.remove("doc.json").ok_or_else(FileProblem::not_a_file)?;
    let (manifest, raw) = match (parse_json(&entries["manifest.json"]), parse_json(&doc_text)) {
        (Ok(m), Ok(d)) => (m, d),
        _ => return Err(FileProblem::damaged()),
    };
    drop(doc_text);
    let (Some(mo), Value::Object(mut raw)) = (manifest.as_object(), raw) else { return Err(FileProblem::not_a_file()) };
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
    migrate(&mut raw, version);
    let note = raw.get("history").cloned();
    let mut ctx = build::Ctx::new(&entries);
    let doc = Value::Object(ctx.build_doc(raw)?);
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
    let mut l = load_file(bytes)?;
    if std::env::var_os("FRAMELING_NO_PACK").is_none() {
        let n = crate::packed::pack_all(&mut l.doc, crate::packed::MIN_PACK_BYTES);
        if n >= 64 {
            crate::packed::release_memory();
        }
    }
    Ok(l)
}

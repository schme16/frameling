//! Saving a `.frameling` file: a port of `saveFile` in `src/io/file.ts` (and the helpers it calls: `rootDoc`,
//! `trimmedDrawing`, `shapesForSave`, `packShapes`, `versionFor`, `usesPackedPoints`, `packAudio`, `packPictures`,
//! `packArtboards`).
//!
//! It takes the document the way [`crate::load::load_file`] gives it out: a `serde_json::Value` whose byte arrays are
//! `{"$blob": key}` placeholders, with the bytes in a [`Blobs`] map. Pixel drawings are RGBA under `drawing:<id>`, sounds
//! and pictures are their file bytes. Every step keeps the document's own key order, and the loader keeps the file's
//! (`load/order.rs`), so a document that was opened and not changed is written back as the same text.
//!
//! Two things are kept from one save to the next (`reuse.rs`): a pixel drawing's PNG, by the block it was made from, and the
//! squeezed pieces of long entries like `doc.json`, by their bytes. Neither can give a different answer from a fresh save.
//!
//! Not ported yet (TODO):
//! - The drawing-text cache for autosave (the text of an unchanged vector drawing): see the board task `perf-save-reuse-option`.

use serde_json::Value;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::Arc;
use rayon::prelude::*;

use crate::json;
use crate::reuse::{PixelPacked, SaveCache, Trimmed};
use crate::load::js::*;
use crate::load::{Blobs, FileProblem};
use crate::variations::{alias_id, changed_rects, changes_of, closed_for_save, is_derived_drawing, recolour_pixels, union_rect, Block, MAX_DIFF_RECTS};

/// `FORMAT_VERSION`, `OFFSET_FORMAT_VERSION`, `PACKED_POINTS_FORMAT_VERSION` in `src/core/format.ts`.
pub const FORMAT_VERSION: f64 = 3.0;
pub const OFFSET_FORMAT_VERSION: f64 = 4.0;
pub const PACKED_POINTS_FORMAT_VERSION: f64 = 5.0;

/// The deflate level for everything that is squeezed (`zipSync(..., { level: 6 })`).
const ZIP_LEVEL: i64 = 6;

#[derive(Default, Clone)]
pub struct SaveOptions<'a> {
    /// A small PNG of the drawing, kept as `preview.png` for lists of files.
    pub preview: Option<&'a [u8]>,
    /// The undo and redo steps to keep in the file, so whoever opens it can step back through them.
    pub history: Option<&'a crate::history::HistorySource<'a>>,
}

/// One entry of the zip, in the order the TypeScript adds them. `stored`: written as it is (PNGs and sounds are
/// already packed), otherwise squeezed.
pub struct SavedEntry {
    pub name: String,
    pub bytes: Vec<u8>,
    pub stored: bool,
}

/// The `.frameling` bytes for `doc`. `created` is the ISO time for the manifest, also used as every entry's modified time:
/// the time the file was first saved, which a save over the same file passes in again so the bytes do not change.
pub fn save_file(doc: &Value, blobs: &Blobs, app: &str, created: &str, opts: &SaveOptions) -> Result<Vec<u8>, FileProblem> {
    save_file_report(doc, blobs, app, created, opts).map(|(bytes, _)| bytes)
}

/// What saving did besides making the bytes: how much of the undo history went in (today's `onHistory`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SaveReport {
    /// None when no history was asked for, or there was nothing to put in.
    pub history: Option<HistoryReport>,
}

/// How many undo and redo steps the file kept, and how many older ones were left out to keep it small.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistoryReport {
    pub kept_undo: usize,
    pub kept_redo: usize,
    pub dropped: usize,
}

/// `save_file`, and what it did with the history.
pub fn save_file_report(doc: &Value, blobs: &Blobs, app: &str, created: &str, opts: &SaveOptions) -> Result<(Vec<u8>, SaveReport), FileProblem> {
    let (entries, report) = files_to_save_report(doc, blobs, app, created, opts)?;
    let bytes = zip_entries(&entries, created)?;
    drop(entries);
    // A save of a document of packed drawings opened thousands of them on the saving threads: those threads (and this one) give back
    // what they freed, so the memory does not stay resident until the next save.
    if crate::packed::has_stubs(doc) {
        crate::packed::release_memory();
        crate::reuse::release_on_pool();
    }
    Ok((bytes, report))
}

fn not_saved() -> FileProblem {
    FileProblem::new("The drawing could not be saved.")
}

/// Everything that goes in the file, by entry name (the part of saving that has to look at the document).
pub fn files_to_save(open: &Value, blobs: &Blobs, app: &str, created: &str, opts: &SaveOptions) -> Result<Vec<SavedEntry>, FileProblem> {
    files_to_save_report(open, blobs, app, created, opts).map(|(files, _)| files)
}

/// `files_to_save`, and the report of what the history came to.
pub fn files_to_save_report(open: &Value, blobs: &Blobs, app: &str, created: &str, opts: &SaveOptions) -> Result<(Vec<SavedEntry>, SaveReport), FileProblem> {
    let mut report = SaveReport::default();
    let Some(open) = open.as_object() else { return Err(not_saved()) };
    // Saved as if no symbol were open for editing.
    // And with a variation that is open closed, so the file's own fields are a real artboard.
    let root = root_doc(open);
    let (doc, reopen) = closed_for_save(&root);
    let mut files: Vec<SavedEntry> = Vec::new();
    // Where each entry is, by name, so a thousand pictures don't each look through the others.
    let mut index: HashMap<String, usize> = HashMap::new();
    let add = |files: &mut Vec<SavedEntry>, index: &mut HashMap<String, usize>, name: String, bytes: Vec<u8>, stored: bool| {
        // A later entry of the same name replaces the earlier one, in its place (an object key set twice).
        match index.get(&name) {
            Some(&at) => {
                files[at].bytes = bytes;
                files[at].stored = stored;
            }
            None => {
                index.insert(name.clone(), files.len());
                files.push(SavedEntry { name, bytes, stored });
            }
        }
    };

    let tile_frames: HashSet<String> = tile_frame_ids(&doc);
    let mut used: HashSet<String> = HashSet::new();
    let mut drawings = Obj::new();
    // A vector drawing is written out as text as soon as it is made (its tree is let go of at once), and goes into doc.json from here.
    let mut texts: HashMap<String, Vec<u8>> = HashMap::new();
    // A drawing a variation redrew is stored as what differs from its original's, when that is smaller.
    let diffs = variation_diffs(&doc, blobs, &mut files)?;
    for (at, e) in files.iter().enumerate() {
        index.entry(e.name.clone()).or_insert(at);
    }
    let skipped = |id: &str| is_derived_drawing(&doc, id) || diffs.contains_key(id);
    // Every pixel drawing's picture and every vector drawing's packed shapes, worked out together on a few cores (and the pictures
    // from what the last save kept), then used in order.
    let generation = crate::reuse::begin_save();
    let cache = SaveCache::global();
    let mut prepared: HashMap<&str, Prepared> = {
        // A packed drawing is opened inside the job and let go of when it is done, so a big save never holds them all at once.
        let jobs: Vec<(&String, &Value)> = obj(doc.get("drawings")).map(|ds| ds.iter().filter(|(id, _)| !skipped(id)).collect()).unwrap_or_default();
        let tileset = doc.get("tileset");
        crate::reuse::in_pool(|| {
            jobs.par_iter()
                .filter_map(|&(id, slot)| {
                    // Opened for this job only: the save does not fill the cache with every drawing of the document (and push out the ones
                    // someone is looking at).
                    let d = crate::packed::resolve_once(slot);
                    let d = d.as_object()?;
                    match string(d.get("kind")) {
                        Some("pixel") => Some((id.as_str(), Prepared::Pixel(pack_pixel_drawing(d, blobs, tile_frames.contains(id), tileset, cache, generation)))),
                        Some("vector") => Some((id.as_str(), Prepared::Vector(vector_text(d)))),
                        _ => None,
                    }
                })
                .collect()
        })
    };
    if let Some(ds) = obj(doc.get("drawings")) {
        for (id, slot) in ds {
            // A variation's drawings that are worked out from its original are not stored.
            if skipped(id) {
                continue;
            }
            // Only a drawing no job covered (or that was not an object) is looked at again.
            let kind = prepared.get(id.as_str()).map(|p| match p {
                Prepared::Pixel(_) => "pixel",
                Prepared::Vector(_) => "vector",
            });
            let opened;
            let d = match kind {
                Some("vector") => None,
                _ => {
                    opened = crate::packed::resolve(slot);
                    match opened.as_object() {
                        Some(d) => Some(d),
                        None => {
                            drawings.insert(id.clone(), slot.clone());
                            continue;
                        }
                    }
                }
            };
            let kind = match (kind, d) {
                (Some(k), _) => Some(k),
                (None, Some(d)) => string(d.get("kind")),
                (None, None) => None,
            };
            match kind {
                Some("pixel") => {
                    let d = d.or_else(|| slot.as_object()).expect("a pixel drawing is an object");
                    let picture = match prepared.remove(id.as_str()) {
                        Some(Prepared::Pixel(done)) => done?,
                        _ => pack_pixel_drawing(d, blobs, tile_frames.contains(id), doc.get("tileset"), cache, generation)?,
                    };
                    let PixelOut { mut t, png } = picture;
                    let Some(png) = png else {
                        // Nothing painted: no picture entry at all.
                        t.insert("width".into(), n(0.0));
                        t.insert("height".into(), n(0.0));
                        t.insert("pixels".into(), Value::String(String::new()));
                        drawings.insert(id.clone(), Value::Object(t));
                        continue;
                    };
                    let mut name = format!("pixels/{}.png", safe_name(id));
                    while used.contains(&name) {
                        name = format!("{}_.png", &name[..name.len() - 4]);
                    }
                    used.insert(name.clone());
                    add(&mut files, &mut index, name.clone(), png, true);
                    t.insert("pixels".into(), Value::String(name));
                    drawings.insert(id.clone(), Value::Object(t));
                }
                Some("vector") => {
                    let text = match prepared.remove(id.as_str()) {
                        Some(Prepared::Vector(done)) => done?,
                        _ => {
                            let d = crate::packed::resolve_once(slot);
                            vector_text(d.as_object().expect("a vector drawing is an object"))?
                        }
                    };
                    texts.insert(id.clone(), text);
                    // A stand-in that keeps the drawing's place; its text goes in when doc.json is written.
                    drawings.insert(id.clone(), Value::Null);
                }
                _ => {
                    drawings.insert(id.clone(), Value::Object(d.cloned().unwrap_or_default()));
                }
            }
        }
    }

    // The usual version, or a later one when the file holds something an older Frameling would read wrongly rather than refuse.
    let version = version_for(&doc).max(if uses_packed_points(&doc) { PACKED_POINTS_FORMAT_VERSION } else { 0.0 });
    let mut manifest = Obj::new();
    manifest.insert("format".into(), "frameling".into());
    manifest.insert("version".into(), n(version));
    manifest.insert("app".into(), app.into());
    manifest.insert("created".into(), created.into());
    if let Some(name) = doc.get("name") {
        manifest.insert("name".into(), name.clone());
    }
    add(&mut files, &mut index, "manifest.json".into(), json::to_vec_pretty(&Value::Object(manifest)).map_err(|_| not_saved())?, false);
    if let Some(p) = opts.preview.filter(|p| !p.is_empty()) {
        add(&mut files, &mut index, "preview.png".into(), p.to_vec(), true);
    }

    let mut packed: Vec<(String, Vec<u8>)> = Vec::new();
    let audio = pack_audio(doc.get("audio"), blobs, &mut packed);
    for (name, bytes) in packed.drain(..) {
        add(&mut files, &mut index, name, bytes, true);
    }
    let pictures = pack_pictures(&doc, blobs, &mut packed);
    for (name, bytes) in packed.drain(..) {
        add(&mut files, &mut index, name, bytes, true);
    }
    let boards = pack_artboards(&doc, blobs, &mut packed, &diffs);
    for (name, bytes) in packed.drain(..) {
        add(&mut files, &mut index, name, bytes, true);
    }

    // `{ ...doc, version, drawings, audio, pictures, ...packArtboards(...) }`: a key the document has keeps its place,
    // a new one goes on the end, and an undefined one is left out.
    let mut out = Obj::new();
    for (k, v) in doc.iter() {
        out.insert(k.clone(), if k == "drawings" { Value::Null } else { v.clone() });
    }
    out.insert("version".into(), n(version));
    out.insert("drawings".into(), Value::Object(drawings));
    set_or_drop(&mut out, "audio", audio);
    set_or_drop(&mut out, "pictures", pictures);
    if let Some((boards, active)) = boards {
        out.insert("artboards".into(), Value::Array(boards));
        if let Some(a) = active {
            out.insert("activeArtboard".into(), a);
        }
    }
    if let Some(v) = reopen {
        out.insert("variationOpen".into(), v.into());
    }
    if let Some(h) = opts.history.and_then(|h| crate::history::encode_history(h, blobs, crate::history::FILE_HISTORY_BYTES)) {
        for (name, bytes) in h.files {
            add(&mut files, &mut index, name, bytes, false);
        }
        report.history = Some(HistoryReport { kept_undo: h.kept_undo, kept_redo: h.kept_redo, dropped: h.dropped });
        out.insert("history".into(), h.note);
    }
    add(&mut files, &mut index, "doc.json".into(), doc_text(&out, &texts).map_err(|_| not_saved())?, false);
    cache.end_save(generation);
    Ok((files, report))
}

fn set_or_drop(o: &mut Obj, key: &str, v: Option<Value>) {
    match v {
        Some(v) => {
            o.insert(key.into(), v);
        }
        None => {
            o.shift_remove(key);
        }
    }
}

/// `id.replace(/[^A-Za-z0-9_-]/g, '_')`, per UTF-16 unit as JavaScript counts them.
fn safe_name(id: &str) -> String {
    let mut s = String::with_capacity(id.len());
    for c in id.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            s.push(c);
        } else {
            for _ in 0..c.len_utf16() {
                s.push('_');
            }
        }
    }
    s
}

fn blob_of<'a>(v: Option<&Value>, blobs: &'a Blobs) -> Option<&'a [u8]> {
    let key = string(obj(v)?.get("$blob"))?;
    blobs.get(key).map(|b| b.as_slice())
}

// ---------------------------------------------------------------- the document as saved

/// `rootDoc`: the document with every symbol open for editing closed again (innermost first).
fn root_doc(doc: &Obj) -> Cow<'_, Obj> {
    let editing = list(doc.get("editing"));
    if editing.is_empty() {
        return Cow::Borrowed(doc);
    }
    let mut layers = doc.get("layers").cloned();
    let mut length = doc.get("length").cloned();
    let mut symbols = obj(doc.get("symbols")).cloned().unwrap_or_default();
    for f in editing.iter().rev() {
        let f = obj(Some(f));
        let sid = f.and_then(|f| string(f.get("symbolId")));
        if let Some(def) = sid.and_then(|s| symbols.get(s)).and_then(|d| d.as_object()) {
            let mut def = def.clone();
            put(&mut def, "layers", layers.clone());
            put(&mut def, "length", length.clone());
            symbols.insert(sid.unwrap().to_string(), Value::Object(def));
        }
        layers = f.and_then(|f| f.get("layers").cloned());
        length = f.and_then(|f| f.get("length").cloned());
    }
    let mut r = doc.clone();
    put(&mut r, "layers", layers);
    put(&mut r, "length", length);
    r.insert("symbols".into(), Value::Object(symbols));
    r.shift_remove("editing");
    Cow::Owned(r)
}

/// `o[key] = v`, where an undefined `v` keeps the key's place but is not written (so here: left out).
fn put(o: &mut Obj, key: &str, v: Option<Value>) {
    set_or_drop(o, key, v);
}

/// The drawing ids that tile frames use: always saved as whole tiles.
fn tile_frame_ids(doc: &Obj) -> HashSet<String> {
    let mut out = HashSet::new();
    let tiles = obj(doc.get("tileset")).map(|t| list(t.get("tiles"))).unwrap_or_default();
    for t in tiles {
        for f in obj(Some(t)).map(|t| list(t.get("frames"))).unwrap_or_default() {
            if let Some(id) = obj(Some(f)).and_then(|f| string(f.get("drawingId"))) {
                out.insert(id.to_string());
            }
        }
    }
    out
}

/// A tile's frame, always the whole tile: a frame that holds only the painted part (a tile open on the canvas, saved as it is) is laid on a
/// clear tile first. One that is whole already goes as it is.
fn whole_tile_frame(d: &Obj, pixels: &[u8], tileset: Option<&Value>) -> (Obj, Vec<u8>) {
    let ts = tileset.and_then(Value::as_object);
    let (tw, th) = (num(ts.and_then(|t| t.get("tileWidth")), 0.0), num(ts.and_then(|t| t.get("tileHeight")), 0.0));
    let (w, h) = (num(d.get("width"), 0.0), num(d.get("height"), 0.0));
    let (x0, y0) = (num(d.get("x"), 0.0), num(d.get("y"), 0.0));
    let whole = x0 == 0.0 && y0 == 0.0 && w == tw && h == th;
    if whole || tw < 1.0 || th < 1.0 || pixels.len() as f64 != w * h * 4.0 {
        return (d.clone(), pixels.to_vec());
    }
    let (tw_u, th_u) = (tw as i64, th as i64);
    let mut out_px = vec![0u8; (tw_u * th_u * 4) as usize];
    for y in 0..h as i64 {
        let ty = y + y0 as i64;
        if ty < 0 || ty >= th_u {
            continue;
        }
        for x in 0..w as i64 {
            let tx = x + x0 as i64;
            if tx < 0 || tx >= tw_u {
                continue;
            }
            let (si, di) = (((y * w as i64 + x) * 4) as usize, ((ty * tw_u + tx) * 4) as usize);
            out_px[di..di + 4].copy_from_slice(&pixels[si..si + 4]);
        }
    }
    let mut out = d.clone();
    out.insert("width".into(), n(tw));
    out.insert("height".into(), n(th));
    out.shift_remove("x");
    out.shift_remove("y");
    (out, out_px)
}

/// What one drawing was made into ahead of the loop that puts the drawings in order.
enum Prepared {
    Pixel(Result<PixelOut, FileProblem>),
    Vector(Result<Vec<u8>, FileProblem>),
}

/// A vector drawing as it is saved, written as the text doc.json holds for it.
fn vector_text(d: &Obj) -> Result<Vec<u8>, FileProblem> {
    json::to_vec(&pack_vector_drawing(d)).map_err(|_| not_saved())
}

/// A vector drawing as it is saved: points as flat numbers, with any shapes of a kind this build does not know put back where they
/// were. The drawing's other fields are copied in their order, with the shapes where the old ones were (or last).
fn pack_vector_drawing(d: &Obj) -> Obj {
    let shapes = Value::Array(shapes_for_save(d).iter().map(pack_shape).collect());
    let mut rest = Obj::new();
    let mut shapes = Some(shapes);
    for (k, v) in d {
        match k.as_str() {
            "kept" => {}
            "shapes" => {
                if let Some(sh) = shapes.take() {
                    rest.insert(k.clone(), sh);
                }
            }
            _ => {
                rest.insert(k.clone(), v.clone());
            }
        }
    }
    if let Some(sh) = shapes {
        rest.insert("shapes".into(), sh);
    }
    rest
}

/// `JSON.stringify(out)`, with the drawings (nearly all of the text) written in stretches on a few cores at once. Each value is written by
/// the same writer and joined with the same commas and colons, so the bytes are the ones a single pass would make.
fn doc_text(out: &Obj, texts: &HashMap<String, Vec<u8>>) -> serde_json::Result<Vec<u8>> {
    const STRETCH: usize = 64;
    let mut bytes = Vec::with_capacity(1 << 16);
    bytes.push(b'{');
    for (i, (k, v)) in out.iter().enumerate() {
        if i > 0 {
            bytes.push(b',');
        }
        bytes.extend(json::to_vec(k.as_str())?);
        bytes.push(b':');
        match v {
            Value::Object(ds) if k == "drawings" && (ds.len() > STRETCH || !texts.is_empty()) => {
                let entries: Vec<(&String, &Value)> = ds.iter().collect();
                let stretches: Vec<Vec<u8>> = crate::reuse::in_pool(|| {
                    entries
                        .par_chunks(STRETCH)
                        .map(|chunk| -> serde_json::Result<Vec<u8>> {
                            let mut b = Vec::with_capacity(1 << 14);
                            for (j, (id, d)) in chunk.iter().enumerate() {
                                if j > 0 {
                                    b.push(b',');
                                }
                                b.extend(json::to_vec(id.as_str())?);
                                b.push(b':');
                                match texts.get(id.as_str()) {
                                    Some(text) => b.extend_from_slice(text),
                                    None => b.extend(json::to_vec(*d)?),
                                }
                            }
                            Ok(b)
                        })
                        .collect::<serde_json::Result<Vec<_>>>()
                })?;
                bytes.push(b'{');
                for (j, st) in stretches.iter().enumerate() {
                    if j > 0 {
                        bytes.push(b',');
                    }
                    bytes.extend_from_slice(st);
                }
                bytes.push(b'}');
            }
            _ => bytes.extend(json::to_vec(v)?),
        }
    }
    bytes.push(b'}');
    Ok(bytes)
}

/// One pixel drawing as it is saved: its fields (the box trimmed to the painted part) and its PNG (None when nothing is painted).
struct PixelOut {
    t: Obj,
    png: Option<Vec<u8>>,
}

/// `trimmedDrawing` and the PNG: the drawing cut down to its painted part, and that part as a picture. A block that was cut
/// the same way before is not cut and encoded again (see `reuse.rs`).
fn pack_pixel_drawing(d: &Obj, blobs: &Blobs, whole: bool, tileset: Option<&Value>, cache: &SaveCache, generation: u64) -> Result<PixelOut, FileProblem> {
    let shared = obj(d.get("pixels")).and_then(|o| string(o.get("$blob"))).and_then(|key| blobs.get_shared(key));
    let pixels: &[u8] = shared.map_or(&[], |b| b.as_slice());
    if whole {
        let (t, px) = whole_tile_frame(d, pixels, tileset);
        let (w, h) = (num(t.get("width"), 0.0), num(t.get("height"), 0.0));
        let png = if w < 1.0 || h < 1.0 { None } else { Some(encode_png(w as u32, h as u32, &px)?) };
        return Ok(PixelOut { t, png });
    }
    let geometry = [num(d.get("width"), 0.0), num(d.get("height"), 0.0), num(d.get("x"), 0.0), num(d.get("y"), 0.0)];
    if let Some(hit) = shared.and_then(|b| cache.pixel_get(b, geometry, generation)) {
        return Ok(apply_packed(d, &hit));
    }
    let packed = Arc::new(pack_pixels(d, pixels)?);
    if let Some(b) = shared {
        cache.pixel_put(b, geometry, packed.clone(), generation);
    }
    Ok(apply_packed(d, &packed))
}

/// The drawing with its box as it was trimmed.
fn apply_packed(d: &Obj, p: &PixelPacked) -> PixelOut {
    let mut t = d.clone();
    if let Some(c) = &p.trimmed {
        t.insert("width".into(), n(c.width));
        t.insert("height".into(), n(c.height));
        t.insert("pixels".into(), Value::Null);
        put(&mut t, "x", c.x.map(n));
        put(&mut t, "y", c.y.map(n));
    }
    PixelOut { t, png: p.png.clone() }
}

/// Cut a drawing's pixels to the painted part and encode it.
fn pack_pixels(d: &Obj, pixels: &[u8]) -> Result<PixelPacked, FileProblem> {
    use crate::load::img::{crop_pixels, painted_bounds};
    let (w, h) = (num(d.get("width"), 0.0), num(d.get("height"), 0.0));
    let (ox, oy) = (num(d.get("x"), 0.0), num(d.get("y"), 0.0));
    let mut trimmed = None;
    let mut cut: Option<Vec<u8>> = None;
    if !(w < 0.0 || h < 0.0 || w.fract() != 0.0 || h.fract() != 0.0 || pixels.len() as f64 != w * h * 4.0) {
        let (wu, hu) = (w as usize, h as usize);
        let (tx, ty, tw, th, crop) = match painted_bounds(pixels, wu, hu) {
            None => (0, 0, 0, 0, Some(Vec::new())),
            Some(b) if b.2 == wu && b.3 == hu => (ox as i64, oy as i64, wu, hu, None),
            Some(b) => (ox as i64 + b.0 as i64, oy as i64 + b.1 as i64, b.2, b.3, Some(crop_pixels(pixels, wu, b))),
        };
        if !(tw as f64 == w && th as f64 == h && tx as f64 == ox && ty as f64 == oy) {
            trimmed = Some(Trimmed { width: tw as f64, height: th as f64, x: (tx != 0).then_some(tx as f64), y: (ty != 0).then_some(ty as f64) });
            cut = crop;
        }
    }
    let (fw, fh) = trimmed.as_ref().map_or((w, h), |c| (c.width, c.height));
    let png = if fw < 1.0 || fh < 1.0 { None } else { Some(encode_png(fw as u32, fh as u32, cut.as_deref().unwrap_or(pixels))?) };
    Ok(PixelPacked { trimmed, png })
}

fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, FileProblem> {
    if rgba.len() as u64 != w as u64 * h as u64 * 4 {
        return Err(not_saved());
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Balanced);
        let mut wr = enc.write_header().map_err(|_| not_saved())?;
        wr.write_image_data(rgba).map_err(|_| not_saved())?;
    }
    Ok(out)
}

// ---------------------------------------------------------------- shapes and points

/// `shapesForSave`: the drawing's shapes with the kept ones (kinds this build does not know) put back where they were.
fn shapes_for_save(d: &Obj) -> Cow<'_, [Value]> {
    let kept = list(d.get("kept"));
    if kept.is_empty() {
        return Cow::Borrowed(list(d.get("shapes")));
    }
    let mut out: Vec<Value> = list(d.get("shapes")).to_vec();
    let at = |k: &Value| num(obj(Some(k)).and_then(|k| k.get("at")), f64::NAN);
    let mut order: Vec<(usize, &Value)> = kept.iter().enumerate().collect();
    // `a.k.at - b.k.at || a.i - b.i`: a NaN difference counts as equal, so the stable sort keeps the list's order.
    order.sort_by(|a, b| {
        let d = at(a.1) - at(b.1);
        if d < 0.0 { std::cmp::Ordering::Less } else if d > 0.0 { std::cmp::Ordering::Greater } else { a.0.cmp(&b.0) }
    });
    for (added, (_, k)) in order.into_iter().enumerate() {
        let a = at(k);
        // `Math.min(out.length, Math.max(0, k.at) + added)`, then splice's own rounding (towards zero, NaN as 0).
        let mut i = (if a.is_nan() { f64::NAN } else { a.max(0.0) }) + added as f64;
        i = i.min(out.len() as f64);
        let i = if i.is_nan() { 0 } else { i.trunc().max(0.0) as usize };
        out.insert(i.min(out.len()), obj(Some(k)).and_then(|k| k.get("shape")).cloned().unwrap_or(Value::Null));
    }
    Cow::Owned(out)
}

/// `packable`: a list of point objects with something in it.
fn packable(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Array(a)) if matches!(a.first(), Some(Value::Object(_))))
}

fn curve_of(s: &Obj) -> Option<&Obj> {
    obj(obj(s.get("onPath"))?.get("curve"))
}

/// `shapeHasPoints`: saving this shape would write packed points.
fn shape_has_points(s: &Obj) -> bool {
    if packable(s.get("points")) {
        return true;
    }
    if list(s.get("paths")).iter().any(|p| obj(Some(p)).is_some_and(|p| packable(p.get("points")))) {
        return true;
    }
    curve_of(s).is_some_and(|c| packable(c.get("points")))
}

/// `+v` for what a point holds: a number stays, anything else turns into what JavaScript would make of it.
fn pt(p: &Obj, k: &str) -> Value {
    p.get(k).cloned().unwrap_or(Value::Null)
}

fn pack_stroke(points: &[Value]) -> Vec<Value> {
    let mut out = Vec::with_capacity(points.len() * 3);
    let none = Obj::new();
    for p in points {
        let p = obj(Some(p)).unwrap_or(&none);
        out.push(pt(p, "x"));
        out.push(pt(p, "y"));
        // `p.p ?? 0.5`
        out.push(match p.get("p") {
            None | Some(Value::Null) => n(0.5),
            Some(v) => v.clone(),
        });
    }
    out
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(x)) => x.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        _ => true,
    }
}

fn pack_path(points: &[Value]) -> Vec<Value> {
    let mut out = Vec::with_capacity(points.len() * 3);
    let none = Obj::new();
    for p in points {
        let p = obj(Some(p)).unwrap_or(&none);
        let (c1, c2) = (truthy(p.get("c1")), truthy(p.get("c2")));
        out.push(n((c1 as u8 | (c2 as u8) << 1) as f64));
        out.push(pt(p, "x"));
        out.push(pt(p, "y"));
        for (has, k) in [(c1, "c1"), (c2, "c2")] {
            if has {
                let c = obj(p.get(k)).unwrap_or(&none);
                out.push(pt(c, "x"));
                out.push(pt(c, "y"));
            }
        }
    }
    out
}

/// `packShapes` for one entry: a shape with its point lists packed; anything that is not a shape goes through as it is.
fn pack_shape(v: &Value) -> Value {
    let Some(s) = v.as_object() else { return v.clone() };
    if string(s.get("type")).is_none() || !shape_has_points(s) {
        return v.clone();
    }
    // The fields are copied in order, the point lists swapped for their packed ones where they stand (no copy of them first).
    let stroke = string(s.get("type")) == Some("stroke");
    let curve = curve_of(s).filter(|c| packable(c.get("points")));
    let mut out = Obj::new();
    for (k, val) in s {
        let packed = match k.as_str() {
            "points" if packable(Some(val)) => {
                let pts = list(Some(val));
                Some(Value::Array(if stroke { pack_stroke(pts) } else { pack_path(pts) }))
            }
            "paths" => match val {
                Value::Array(paths) => Some(Value::Array(
                    paths
                        .iter()
                        .map(|p| match p.as_object() {
                            Some(po) if packable(po.get("points")) => {
                                let mut q = Obj::new();
                                for (pk, pv) in po {
                                    q.insert(pk.clone(), if pk == "points" { Value::Array(pack_path(list(Some(pv)))) } else { pv.clone() });
                                }
                                Value::Object(q)
                            }
                            _ => p.clone(),
                        })
                        .collect(),
                )),
                _ => None,
            },
            "onPath" if curve.is_some() => {
                let mut on = obj(Some(val)).cloned().unwrap_or_default();
                let mut c = Obj::new();
                for (ck, cv) in curve.into_iter().flatten() {
                    c.insert(ck.clone(), if ck == "points" { Value::Array(pack_path(list(Some(cv)))) } else { cv.clone() });
                }
                on.insert("curve".into(), Value::Object(c));
                Some(Value::Object(on))
            }
            _ => None,
        };
        out.insert(k.clone(), packed.unwrap_or_else(|| val.clone()));
    }
    Value::Object(out)
}

/// `usesPackedPoints`: any vector drawing's shape has points to pack (kept shapes don't count).
fn uses_packed_points(doc: &Obj) -> bool {
    let Some(ds) = obj(doc.get("drawings")) else { return false };
    ds.values().any(|d| {
        let d = crate::packed::resolve(d);
        d.as_object().is_some_and(|d| string(d.get("kind")) == Some("vector") && list(d.get("shapes")).iter().any(|s| obj(Some(s)).is_some_and(shape_has_points)))
    })
}

// ---------------------------------------------------------------- versions

/// `cleanOffset` then `isMoved`: the offset moves something once clamped and rounded to a thousandth.
fn offset_moves(v: &Value) -> bool {
    use crate::types::OFFSET_LIMIT;
    let Some(o) = v.as_object() else { return false };
    let fix = |k: &str| fin(o.get(k)).map(|f| (f.clamp(-OFFSET_LIMIT, OFFSET_LIMIT) * 1000.0).round_ties_even_js() / 1000.0).unwrap_or(0.0);
    fix("x") != 0.0 || fix("y") != 0.0
}

trait JsRound {
    fn round_ties_even_js(self) -> f64;
}
impl JsRound for f64 {
    /// `Math.round`: halves go up.
    fn round_ties_even_js(self) -> f64 {
        (self + 0.5).floor()
    }
}

/// `anyOffset`: a key anywhere in this part of the document (not in drawings or pixels) has an offset.
fn any_offset(v: Option<&Value>, depth: u32) -> bool {
    if depth > 24 {
        return false;
    }
    match v {
        Some(Value::Array(a)) => a.iter().any(|x| any_offset(Some(x), depth + 1)),
        Some(Value::Object(o)) => {
            if o.contains_key("$blob") && o.len() == 1 {
                return false;
            }
            if o.get("offset").is_some_and(offset_moves) {
                return true;
            }
            o.iter().any(|(k, x)| k != "drawings" && k != "pixels" && any_offset(Some(x), depth + 1))
        }
        _ => false,
    }
}

/// `versionFor`: the usual version, or the next when a key has an offset.
fn version_for(doc: &Obj) -> f64 {
    if any_offset(doc.get("layers"), 0) || any_offset(doc.get("symbols"), 0) || any_offset(doc.get("artboards"), 0) { OFFSET_FORMAT_VERSION } else { FORMAT_VERSION }
}

// ---------------------------------------------------------------- sounds, pictures, artboards

/// `audioExt`.
fn audio_ext(mime: &str) -> &'static str {
    match mime.to_lowercase().as_str() {
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/ogg" => "ogg",
        "audio/mp4" | "audio/x-m4a" => "m4a",
        "audio/aac" => "aac",
        "audio/flac" => "flac",
        "audio/webm" => "webm",
        _ => "bin",
    }
}

/// Swaps the ending (`/\.[a-z0-9]+$/` or `/\.[a-z]+$/`) for `_.<ext>`.
fn bump(name: &str, ext: &str, digits: bool) -> String {
    let dot = name.rfind('.').filter(|&i| {
        let tail = &name[i + 1..];
        !tail.is_empty() && tail.chars().all(|c| c.is_ascii_lowercase() || (digits && c.is_ascii_digit()))
    });
    match dot {
        Some(i) => format!("{}_.{ext}", &name[..i]),
        None => name.to_string(),
    }
}

/// `packAudio`: each clip's bytes go in `files`, and the clips for doc.json name them. None when there are none.
fn pack_audio(audio: Option<&Value>, blobs: &Blobs, files: &mut Vec<(String, Vec<u8>)>) -> Option<Value> {
    let clips = list(audio);
    if clips.is_empty() {
        return None;
    }
    let mut used = HashSet::new();
    let out = clips
        .iter()
        .map(|c| {
            let Some(c) = c.as_object() else { return c.clone() };
            let ext = audio_ext(string(c.get("mime")).unwrap_or(""));
            let mut name = format!("audio/{}.{ext}", safe_name(string(c.get("id")).unwrap_or("undefined")));
            while used.contains(&name) {
                name = bump(&name, ext, true);
            }
            used.insert(name.clone());
            put_entry(files, &name, blob_of(c.get("data"), blobs).unwrap_or(&[]).to_vec());
            let mut c = c.clone();
            c.insert("data".into(), Value::String(name));
            Value::Object(c)
        })
        .collect();
    Some(Value::Array(out))
}

fn put_entry(files: &mut Vec<(String, Vec<u8>)>, name: &str, bytes: Vec<u8>) {
    match files.iter_mut().find(|e| e.0 == name) {
        Some(e) => e.1 = bytes,
        None => files.push((name.to_string(), bytes)),
    }
}

/// `picturesInUse`: the picture ids any layer shows, wherever it sits.
fn pictures_in_use(doc: &Obj) -> HashSet<String> {
    fn walk(v: &Value, depth: u32, used: &mut HashSet<String>) {
        if depth > 40 {
            return;
        }
        match v {
            Value::Array(a) => a.iter().for_each(|x| walk(x, depth + 1, used)),
            Value::Object(o) => {
                if let Some(Value::Array(shots)) = o.get("shots") {
                    for s in shots {
                        if let Some(p) = obj(Some(s)).and_then(|s| string(s.get("picture"))) {
                            used.insert(p.to_string());
                        }
                    }
                }
                for (k, x) in o {
                    if k != "drawings" && k != "pictures" && k != "audio" {
                        walk(x, depth + 1, used);
                    }
                }
            }
            _ => {}
        }
    }
    let mut used = HashSet::new();
    for (k, x) in doc {
        // The document itself is depth 0, its keys depth 1.
        if k != "drawings" && k != "pictures" && k != "audio" {
            walk(x, 1, &mut used);
        }
    }
    if let Some(Value::Array(shots)) = doc.get("shots") {
        for s in shots {
            if let Some(p) = obj(Some(s)).and_then(|s| string(s.get("picture"))) {
                used.insert(p.to_string());
            }
        }
    }
    used
}

/// `packPictures`: the pictures some layer still shows, their bytes in `files`. None when there are none.
fn pack_pictures(doc: &Obj, blobs: &Blobs, files: &mut Vec<(String, Vec<u8>)>) -> Option<Value> {
    let pics = list(doc.get("pictures"));
    if pics.is_empty() {
        return None;
    }
    let used = pictures_in_use(doc);
    let mut names = HashSet::new();
    let mut out = Vec::new();
    for p in pics {
        let Some(p) = p.as_object() else { continue };
        let id = string(p.get("id")).unwrap_or("");
        if !used.contains(id) {
            continue;
        }
        let ext = if string(p.get("mime")) == Some("image/png") { "png" } else { "jpg" };
        let mut name = format!("pictures/{}.{ext}", safe_name(id));
        while names.contains(&name) {
            name = bump(&name, ext, false);
        }
        names.insert(name.clone());
        put_entry(files, &name, blob_of(p.get("data"), blobs).unwrap_or(&[]).to_vec());
        let mut o = Obj::new();
        for k in ["id", "name", "mime", "width", "height"] {
            if let Some(v) = p.get(k) {
                o.insert(k.into(), v.clone());
            }
        }
        o.insert("data".into(), Value::String(name));
        out.push(Value::Object(o));
    }
    if out.is_empty() { None } else { Some(Value::Array(out)) }
}

/// `packArtboards`: the artboards with each set-aside one's sounds in `files`, and the open one's id. None when there are none.
fn pack_artboards(doc: &Obj, blobs: &Blobs, files: &mut Vec<(String, Vec<u8>)>, diffs: &HashMap<String, Value>) -> Option<(Vec<Value>, Option<Value>)> {
    let boards = list(doc.get("artboards"));
    if boards.is_empty() {
        return None;
    }
    let out = boards
        .iter()
        .map(|a| {
            let Some(ao) = a.as_object() else { return a.clone() };
            if ao.contains_key("variationOf") {
                return variation_for_save(ao, blobs, files, diffs);
            }
            let Some(content) = obj(ao.get("content")) else { return a.clone() };
            if list(content.get("audio")).is_empty() {
                return a.clone();
            }
            let mut content = content.clone();
            let audio = pack_audio(content.get("audio"), blobs, files);
            set_or_drop(&mut content, "audio", audio);
            let mut ao = ao.clone();
            ao.insert("content".into(), Value::Object(content));
            Value::Object(ao)
        })
        .collect();
    let active = doc.get("activeArtboard").filter(|v| truthy(Some(v))).cloned();
    Some((out, active))
}

/// `variationForSave`: a variation as doc.json has it, without its content; its redrawn drawings' stored changes put in,
/// and the bytes of sounds it added in the zip like any sound.
fn variation_for_save(a: &Obj, blobs: &Blobs, files: &mut Vec<(String, Vec<u8>)>, diffs: &HashMap<String, Value>) -> Value {
    if string(a.get("variationOf")).is_none_or(|v| v.is_empty()) {
        return Value::Object(a.clone());
    }
    let vid = string(a.get("id")).unwrap_or("").to_string();
    let mut rest = a.clone();
    rest.shift_remove("content");
    let mut ov = obj(a.get("overrides")).cloned().unwrap_or_default();
    if let Some(Value::Object(p)) = ov.get("palette") {
        if p.get("legacy").is_some_and(|l| !l.is_null()) {
            let changes = p.get("changes").cloned().unwrap_or(Value::Null);
            ov.insert("palette".into(), Value::Object(make(vec![("changes", changes)])));
        }
    }
    if !diffs.is_empty() {
        if let Some(Value::Object(ds)) = ov.get_mut("drawings") {
            for (orig, o) in ds.iter_mut() {
                if let (Some(diff), Value::Object(o)) = (diffs.get(&alias_id(orig, &vid)), o) {
                    o.insert("diff".into(), diff.clone());
                }
            }
        }
    }
    if let Some(Value::Object(au)) = ov.get_mut("audio") {
        if !list(au.get("added")).is_empty() {
            let added = pack_audio(au.get("added"), blobs, files);
            set_or_drop(au, "added", added);
        }
    }
    rest.insert("overrides".into(), Value::Object(ov));
    Value::Object(rest)
}

/// `variationDiffs`: the drawings variations redrew (pixels, tiles) that are cheaper to store as what changed, by the
/// drawing's own id, with what to write in the override instead. Their PNG rectangles go in `files`. Drawings that
/// changed nearly everywhere are left to be stored whole.
fn variation_diffs(doc: &Obj, blobs: &Blobs, files: &mut Vec<SavedEntry>) -> Result<HashMap<String, Value>, FileProblem> {
    let mut out = HashMap::new();
    let mut used: HashSet<String> = HashSet::new();
    let empty = Obj::new();
    let all = obj(doc.get("drawings")).unwrap_or(&empty);
    for a in list(doc.get("artboards")) {
        let Some(a) = a.as_object() else { continue };
        if string(a.get("variationOf")).is_none_or(|v| v.is_empty()) {
            continue;
        }
        let vid = string(a.get("id")).unwrap_or("");
        let ov = obj(a.get("overrides")).unwrap_or(&empty);
        let changes = changes_of(ov.get("palette"));
        for (orig, o) in obj(ov.get("drawings")).into_iter().flatten() {
            if !is_true(o.get("replaced")) {
                continue;
            }
            let alias = alias_id(orig, vid);
            let (Some(mine), Some(base)) = (obj(all.get(&alias)), obj(all.get(orig))) else { continue };
            if mine.get("kind") != base.get("kind") {
                continue;
            }
            match string(base.get("kind")) {
                Some("pixel") => {
                    let block = |d: &Obj| (num(d.get("x"), 0.0) as i64, num(d.get("y"), 0.0) as i64, num(d.get("width"), 0.0) as usize, num(d.get("height"), 0.0) as usize);
                    let own = blob_of(base.get("pixels"), blobs).unwrap_or(&[]);
                    let recoloured = recolour_pixels(own, &changes);
                    let bp = recoloured.as_deref().unwrap_or(own);
                    let mp = blob_of(mine.get("pixels"), blobs).unwrap_or(&[]);
                    let (bx, by, bw, bh) = block(base);
                    let (mx, my, mw, mh) = block(mine);
                    let b = Block { x: bx, y: by, w: bw, h: bh, px: bp };
                    let m = Block { x: mx, y: my, w: mw, h: mh, px: mp };
                    let rs = changed_rects(&b, &m, MAX_DIFF_RECTS);
                    if let Some((_, _, uw, uh)) = union_rect(&b, &m) {
                        if rs.iter().map(|r| r.2 * r.3).sum::<usize>() as f64 > (uw * uh) as f64 * 0.8 {
                            continue;
                        }
                    }
                    if rs.is_empty() {
                        let rect = make(vec![("x", n(0.0)), ("y", n(0.0)), ("w", n(0.0)), ("h", n(0.0)), ("pixels", "".into())]);
                        out.insert(alias, Value::Object(make(vec![("rect", Value::Object(rect))])));
                        continue;
                    }
                    let mut stored = Vec::new();
                    for (x, y, w, h) in rs {
                        let crop = crate::load::variations::pixels_over(mp, mx, my, mw, mh, x, y, w, h);
                        let mut name = format!("pixels/diff_{}.png", safe_name(&alias));
                        while used.contains(&name) || files.iter().any(|e| e.name == name) {
                            name = format!("{}_.png", &name[..name.len() - 4]);
                        }
                        used.insert(name.clone());
                        files.push(SavedEntry { name: name.clone(), bytes: encode_png(w as u32, h as u32, &crop)?, stored: true });
                        stored.push(Value::Object(make(vec![("x", n(x as f64)), ("y", n(y as f64)), ("w", n(w as f64)), ("h", n(h as f64)), ("pixels", name.into())])));
                    }
                    let diff = if stored.len() == 1 { make(vec![("rect", stored.pop().unwrap())]) } else { make(vec![("rects", Value::Array(stored))]) };
                    out.insert(alias, Value::Object(diff));
                }
                Some("tilemap") => {
                    let (mc, bc) = (list(mine.get("cells")), list(base.get("cells")));
                    if mc.len() != bc.len() {
                        continue;
                    }
                    let mut cells = Vec::new();
                    for (i, (m, b)) in mc.iter().zip(bc).enumerate() {
                        if num(Some(m), 0.0) != num(Some(b), 0.0) {
                            cells.push(n(i as f64));
                            cells.push(m.clone());
                        }
                    }
                    if cells.len() <= mc.len() {
                        out.insert(alias, Value::Object(make(vec![("cells", Value::Array(cells))])));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- the zip

/// Whether an entry goes into the zip as it is. Pictures and sounds are squeezed already; the words (the manifest, the document,
/// the undo steps) are squeezed by the zip. `git/store.rs` goes by this to put a file back the way it was saved.
pub fn stored_by_name(name: &str) -> bool {
    !(name == "manifest.json" || name == "doc.json" || name.starts_with("history/"))
}

/// The DOS time for an ISO time like `2026-11-29T00:00:00.000Z` (1980 if it can't be read).
fn zip_time(iso: &str) -> zip::DateTime {
    let part = |a: usize, b: usize| iso.get(a..b).and_then(|s| s.parse::<u16>().ok());
    (|| zip::DateTime::from_date_and_time(part(0, 4)?, part(5, 7)? as u8, part(8, 10)? as u8, part(11, 13)? as u8, part(14, 16)? as u8, part(17, 19)? as u8).ok())().unwrap_or_default()
}

pub fn zip_entries(entries: &[SavedEntry], created: &str) -> Result<Vec<u8>, FileProblem> {
    use crate::reuse::{squeezed_part, stored_part, write_zip, Part};
    let when = zip_time(created);
    let cache = SaveCache::global();
    let generation = crate::reuse::begin_save();
    // Every entry on every core; a long one is squeezed in pieces, and the pieces seen last time are not squeezed again.
    let parts: Result<Vec<Part>, std::io::Error> = crate::reuse::in_pool(|| {
        entries.par_iter().map(|e| if e.stored { Ok(stored_part(&e.name, &e.bytes)) } else { squeezed_part(cache, &e.name, &e.bytes, generation) }).collect()
    });
    let parts = parts.map_err(|_| not_saved())?;
    let zip = write_zip(&parts, (when.timepart(), when.datepart()));
    cache.end_save(generation);
    match zip {
        Some(z) => Ok(z),
        None => zip_entries_plain(entries, when),
    }
}

/// The long way, with the zip crate: for a file that needs Zip64.
fn zip_entries_plain(entries: &[SavedEntry], when: zip::DateTime) -> Result<Vec<u8>, FileProblem> {
    use zip::write::SimpleFileOptions;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for e in entries {
        let opts = if e.stored {
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)
        } else {
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(ZIP_LEVEL))
        };
        let opts = opts.last_modified_time(when).large_file(e.bytes.len() as u64 >= u32::MAX as u64);
        z.start_file(e.name.as_str(), opts).map_err(|_| not_saved())?;
        z.write_all(&e.bytes).map_err(|_| not_saved())?;
    }
    Ok(z.finish().map_err(|_| not_saved())?.into_inner())
}

/// The array at `v`, or an empty one.
fn list(v: Option<&Value>) -> &[Value] {
    arr(v).map(|a| a.as_slice()).unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::load_file;
    use serde_json::json;

    const WHEN: &str = "2026-11-29T00:00:00.000Z";

    fn doc_with(drawings: Value, extra: Value) -> Value {
        let mut d = json!({"format": "frameling", "version": 3, "id": "d1", "name": "T", "width": 8, "height": 8, "fps": 12, "length": 1, "background": null,
            "layers": [{"id": "l1", "name": "L", "visible": true, "locked": false, "opacity": 1, "kind": "pixel", "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "p1"}]}],
            "drawings": drawings, "clips": [], "markers": [], "swatches": []});
        for (k, v) in extra.as_object().unwrap() {
            d[k] = v.clone();
        }
        d
    }

    /// A 4x4 picture with one painted pixel at (2, 1).
    fn one_dot() -> Vec<u8> {
        let mut px = vec![0u8; 4 * 4 * 4];
        px[(1 * 4 + 2) * 4..(1 * 4 + 2) * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
        px
    }

    /// A document of `n` pixel drawings (some trimmed, one blank, one the whole box) and its pixel blocks.
    fn pixel_doc(n: usize) -> (Value, Blobs) {
        let mut drawings = serde_json::Map::new();
        let mut blobs = Blobs::new();
        for i in 0..n {
            let id = format!("p{i}");
            let mut px = vec![0u8; 8 * 8 * 4];
            match i % 3 {
                0 => px[(((i % 5) + 1) * 8 + (i % 4)) * 4..][..4].copy_from_slice(&[200, 10, i as u8, 255]),
                1 => px.chunks_mut(4).enumerate().for_each(|(k, c)| c.copy_from_slice(&[k as u8, i as u8, 7, 255])),
                _ => {}
            }
            drawings.insert(id.clone(), json!({"id": id, "kind": "pixel", "x": i as i64 - 2, "width": 8, "height": 8, "pixels": {"$blob": format!("drawing:{id}")}}));
            blobs.insert(format!("drawing:{id}"), px);
        }
        (doc_with(Value::Object(drawings), json!({})), blobs)
    }

    #[test]
    fn a_picture_kept_from_the_last_save_is_the_one_a_fresh_save_would_make() {
        let (doc, blobs) = pixel_doc(30);
        let first = files_to_save(&doc, &blobs, "t", WHEN, &SaveOptions::default()).unwrap();
        // The same blocks again: every picture comes from the cache.
        let again = files_to_save(&doc, &blobs, "t", WHEN, &SaveOptions::default()).unwrap();
        // The same pixels in new blocks: every picture is made afresh.
        let mut fresh = Blobs::new();
        for (k, v) in blobs.iter() {
            fresh.insert(k.clone(), v.clone());
        }
        let made = files_to_save(&doc, &fresh, "t", WHEN, &SaveOptions::default()).unwrap();
        let view = |f: &[SavedEntry]| f.iter().map(|e| (e.name.clone(), e.bytes.clone(), e.stored)).collect::<Vec<_>>();
        assert_eq!(view(&first), view(&again));
        assert_eq!(view(&first), view(&made));
        assert!(first.iter().filter(|e| e.name.ends_with(".png")).count() >= 20);
    }

    #[test]
    fn a_change_to_one_picture_changes_only_that_picture() {
        let (doc, mut blobs) = pixel_doc(30);
        let first = files_to_save(&doc, &blobs, "t", WHEN, &SaveOptions::default()).unwrap();
        let mut px = blobs.get("drawing:p4").unwrap().clone();
        px[(5 * 8 + 5) * 4..][..4].copy_from_slice(&[1, 2, 3, 255]);
        blobs.insert("drawing:p4".to_string(), px);
        let second = files_to_save(&doc, &blobs, "t", WHEN, &SaveOptions::default()).unwrap();
        let changed: Vec<&str> = second.iter().filter(|e| first.iter().find(|f| f.name == e.name).is_none_or(|f| f.bytes != e.bytes)).map(|e| e.name.as_str()).collect();
        assert_eq!(changed, ["pixels/p4.png"]);
        let back = load_file(&zip_entries(&second, WHEN).unwrap()).unwrap();
        assert_eq!(&back.blobs["drawing:p4"][(5 * 8 + 5) * 4..][..4], &[1, 2, 3, 255]);
    }

    #[test]
    fn a_picture_is_not_kept_for_another_size_or_place() {
        let (mut doc, blobs) = pixel_doc(3);
        let a = files_to_save(&doc, &blobs, "t", WHEN, &SaveOptions::default()).unwrap();
        doc["drawings"]["p0"]["x"] = json!(40);
        let b = files_to_save(&doc, &blobs, "t", WHEN, &SaveOptions::default()).unwrap();
        let text = |f: &[SavedEntry]| String::from_utf8(f.iter().find(|e| e.name == "doc.json").unwrap().bytes.clone()).unwrap();
        assert_ne!(text(&a), text(&b));
        assert!(text(&b).contains("\"x\":40"), "{}", text(&b));
    }

    #[test]
    fn many_entries_keep_their_order_and_their_names() {
        let (doc, blobs) = pixel_doc(600);
        let files = files_to_save(&doc, &blobs, "t", WHEN, &SaveOptions::default()).unwrap();
        let pngs: Vec<&str> = files.iter().filter(|e| e.name.starts_with("pixels/")).map(|e| e.name.as_str()).collect();
        let mut want: Vec<String> = (0..600).filter(|i| i % 3 != 2).map(|i| format!("pixels/p{i}.png")).collect();
        want.sort_by_key(|n| n[8..n.len() - 4].parse::<usize>().unwrap());
        assert_eq!(pngs, want);
        let zipped = zip_entries(&files, WHEN).unwrap();
        assert_eq!(zip::ZipArchive::new(std::io::Cursor::new(&zipped)).unwrap().len(), files.len());
        assert!(load_file(&zipped).is_ok());
    }

    #[test]
    fn a_long_document_is_squeezed_in_pieces_and_opens_as_the_same_document() {
        // About 3 MB of text, so doc.json goes in many pieces.
        let mut drawings = serde_json::Map::new();
        for i in 0..2500 {
            let shapes: Vec<Value> = (0..4).map(|s| json!({"id": format!("s{i}_{s}"), "type": "stroke", "color": "#1d1b26", "opacity": 1, "brush": {"size": 6, "thinning": 0.6}, "points": (0..24).map(|k| json!({"x": k as f64 * 5.5 + i as f64, "y": (k * s) as f64 * 1.25, "p": 0.5})).collect::<Vec<_>>()})).collect();
            drawings.insert(format!("v{i}"), json!({"id": format!("v{i}"), "kind": "vector", "shapes": shapes}));
        }
        let doc = doc_with(Value::Object(drawings), json!({"layers": []}));
        let files = files_to_save(&doc, &Blobs::new(), "t", WHEN, &SaveOptions::default()).unwrap();
        let text = files.iter().find(|e| e.name == "doc.json").unwrap().bytes.len();
        assert!(text > 1_000_000, "{text} bytes of text");
        // Written in stretches on several cores, it is the text a single pass writes.
        let one_pass: Value = serde_json::from_slice(&files.iter().find(|e| e.name == "doc.json").unwrap().bytes).unwrap();
        assert!(json::to_vec(&one_pass).unwrap() == files.iter().find(|e| e.name == "doc.json").unwrap().bytes);
        assert!(crate::reuse::piece_count(&files.iter().find(|e| e.name == "doc.json").unwrap().bytes) > 2);
        let zipped = zip_entries(&files, WHEN).unwrap();
        // Today's reader, and the zip crate's own check of every entry's CRC.
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&zipped)).unwrap();
        for i in 0..z.len() {
            let mut buf = Vec::new();
            std::io::copy(&mut z.by_index(i).unwrap(), &mut buf).unwrap();
            assert_eq!(buf, files[i].bytes, "{}", files[i].name);
        }
        let back = load_file(&zipped).unwrap();
        let again = load_file(&zip_entries(&files_to_save(&back.doc, &back.blobs, "t", WHEN, &SaveOptions::default()).unwrap(), WHEN).unwrap()).unwrap();
        assert_eq!(back.doc, again.doc);
        // And the pieces make a file about as small as one squeeze of the whole.
        let whole = {
            use std::io::Write as _;
            let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(6));
            e.write_all(&files.iter().find(|e| e.name == "doc.json").unwrap().bytes).unwrap();
            e.finish().unwrap().len()
        };
        assert!(zipped.len() < whole * 103 / 100 + 2000, "{} against {whole}", zipped.len());
    }

    #[test]
    fn a_pixel_drawing_is_saved_as_its_painted_part() {
        let doc = doc_with(json!({"p1": {"id": "p1", "kind": "pixel", "x": 3, "width": 4, "height": 4, "pixels": {"$blob": "drawing:p1"}}}), json!({}));
        let blobs = Blobs::from([("drawing:p1".to_string(), one_dot())]);
        let files = files_to_save(&doc, &blobs, "t", WHEN, &SaveOptions::default()).unwrap();
        let saved: Value = serde_json::from_slice(&files.iter().find(|e| e.name == "doc.json").unwrap().bytes).unwrap();
        assert_eq!(saved["drawings"]["p1"], json!({"id": "p1", "kind": "pixel", "x": 5, "width": 1, "height": 1, "pixels": "pixels/p1.png", "y": 1}));
        let back = load_file(&zip_entries(&files, WHEN).unwrap()).unwrap();
        assert_eq!(back.blobs["drawing:p1"], vec![255, 0, 0, 255]);
    }

    #[test]
    fn pixel_text_kept_as_words_is_saved_and_opened_again() {
        let good = json!({"id": "t1", "text": "Hi", "x": 2, "y": -3, "color": "#ff8800", "style": {"font": "Inter", "size": 12, "bold": true}});
        let texts = json!([good, {"id": "t1", "text": "same id", "x": 0, "y": 0, "color": "#000"}, {"id": "t2", "text": "no colour"}, {"id": "t3", "text": "x", "color": "#000", "x": 1e9, "style": {"align": "sideways", "size": "big"}}]);
        let doc = doc_with(json!({"p1": {"id": "p1", "kind": "pixel", "width": 4, "height": 4, "pixels": {"$blob": "drawing:p1"}, "texts": texts}, "p2": {"id": "p2", "kind": "pixel", "width": 0, "height": 0, "pixels": {"$blob": "drawing:p2"}, "texts": [good]}}), json!({}));
        let blobs = Blobs::from([("drawing:p1".to_string(), one_dot()), ("drawing:p2".to_string(), Vec::new())]);
        let files = files_to_save(&doc, &blobs, "t", WHEN, &SaveOptions::default()).unwrap();
        let back = load_file(&zip_entries(&files, WHEN).unwrap()).unwrap();
        let kept = back.doc["drawings"]["p1"]["texts"].as_array().unwrap();
        assert_eq!(kept.len(), 2, "a repeated id and one with no colour are left out");
        assert_eq!(kept[0], json!({"id": "t1", "text": "Hi", "x": 2, "y": -3, "color": "#ff8800", "style": {"font": "Inter", "size": 12, "bold": true}}));
        assert_eq!(kept[1], json!({"id": "t3", "text": "x", "x": 1048576, "y": 0, "color": "#000", "style": {}}));
        assert_eq!(back.doc["drawings"]["p2"]["texts"][0]["text"], "Hi", "a drawing with nothing painted keeps its words too");
        assert!(back.warnings.iter().any(|w| w.contains("pixel text")));
    }

    #[test]
    fn a_tile_frame_that_holds_only_its_painted_part_is_saved_whole() {
        // A tile open on the canvas holds the painted part of its picture: it is laid on a clear tile, so the file's tile is the whole tile.
        let doc = doc_with(
            json!({"p1": {"id": "p1", "kind": "pixel", "x": 2, "y": 1, "width": 1, "height": 1, "pixels": {"$blob": "drawing:p1"}}}),
            json!({"tileset": {"tileWidth": 4, "tileHeight": 4, "nextKey": 2, "tiles": [{"key": 1, "name": "T", "frames": [{"drawingId": "p1", "duration": 1}]}]}}),
        );
        let blobs = Blobs::from([("drawing:p1".to_string(), vec![255, 0, 0, 255])]);
        let files = files_to_save(&doc, &blobs, "t", WHEN, &SaveOptions::default()).unwrap();
        let saved: Value = serde_json::from_slice(&files.iter().find(|e| e.name == "doc.json").unwrap().bytes).unwrap();
        assert_eq!(saved["drawings"]["p1"]["width"], json!(4));
        assert_eq!(saved["drawings"]["p1"]["height"], json!(4));
        assert!(saved["drawings"]["p1"].get("x").is_none());
        let back = load_file(&zip_entries(&files, WHEN).unwrap()).unwrap();
        let px = &back.blobs["drawing:p1"];
        assert_eq!(px.len(), 64);
        assert_eq!(&px[(1 * 4 + 2) * 4..(1 * 4 + 2) * 4 + 4], &[255, 0, 0, 255]);
        assert_eq!(px.iter().filter(|b| **b != 0).count(), 2);
    }

    #[test]
    fn a_blank_drawing_has_no_picture_and_a_tile_frame_stays_whole() {
        let doc = doc_with(
            json!({"p1": {"id": "p1", "kind": "pixel", "width": 4, "height": 4, "pixels": {"$blob": "drawing:p1"}}, "p2": {"id": "p2", "kind": "pixel", "width": 4, "height": 4, "pixels": {"$blob": "drawing:p2"}}}),
            json!({"tileset": {"tiles": [{"frames": [{"drawingId": "p2"}]}]}}),
        );
        let blobs = Blobs::from([("drawing:p1".to_string(), vec![0u8; 64]), ("drawing:p2".to_string(), one_dot())]);
        let files = files_to_save(&doc, &blobs, "t", WHEN, &SaveOptions::default()).unwrap();
        let saved: Value = serde_json::from_slice(&files.iter().find(|e| e.name == "doc.json").unwrap().bytes).unwrap();
        assert_eq!(saved["drawings"]["p1"], json!({"id": "p1", "kind": "pixel", "width": 0, "height": 0, "pixels": ""}));
        assert_eq!(saved["drawings"]["p2"]["width"], json!(4));
        assert!(files.iter().all(|e| e.name != "pixels/p1.png"));
    }

    #[test]
    fn an_open_symbol_is_closed_for_saving() {
        let doc = doc_with(
            json!({}),
            json!({"layers": [{"id": "inner"}], "length": 4, "symbols": {"s1": {"id": "s1", "name": "S", "layers": [], "length": 1}},
                   "editing": [{"symbolId": "s1", "layers": [{"id": "stage"}], "length": 9}]}),
        );
        let r = root_doc(doc.as_object().unwrap());
        assert_eq!(r.get("layers"), Some(&json!([{"id": "stage"}])));
        assert_eq!(r.get("length"), Some(&json!(9)));
        assert_eq!(r["symbols"]["s1"]["layers"], json!([{"id": "inner"}]));
        assert_eq!(r["symbols"]["s1"]["length"], json!(4));
        assert!(!r.contains_key("editing"));
    }

    #[test]
    fn kept_shapes_go_back_in_their_places() {
        let d = json!({"shapes": [{"id": "a"}, {"id": "b"}], "kept": [{"at": 5, "shape": {"id": "z"}}, {"at": 1, "shape": {"id": "k"}}]});
        let ids: Vec<Value> = shapes_for_save(d.as_object().unwrap()).iter().map(|s| s["id"].clone()).collect();
        assert_eq!(ids, vec![json!("a"), json!("k"), json!("b"), json!("z")]);
    }

    #[test]
    fn safe_names_count_as_javascript_does() {
        assert_eq!(safe_name("a b/c"), "a_b_c");
        assert_eq!(safe_name("x😀"), "x__");
    }
}

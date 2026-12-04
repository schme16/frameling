//! Your templates, the Yours tab on the New drawing screen (`src/templates/user.ts`, `YoursSection.tsx`): ordinary `.frameling` files
//! with a `template.json` beside the drawing (name, blurb, kind, tags), kept in the app's `library/templates` folder. This app's own
//! folder first, then the Electron app's, so what you kept there shows here too. A worker reads them one at a time and draws each one's
//! picture, so the tab opens at once.

use super::templates::Kind;
use crate::app::shell::localecmp::locale_compare;
use crate::app::shell::prefs::config_dir;
use egui::{ColorImage, Context};
use fl_format::load::{Blobs, load_file};
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

pub const ENTRY: &str = "template.json";

/// A template card.
#[derive(Clone, Debug)]
pub struct Yours {
    pub path: PathBuf,
    pub name: String,
    pub blurb: String,
    pub kind: Kind,
    pub aspect: f64,
    /// Found in this app's own folder (so it can be taken away here), not the Electron app's.
    pub own: bool,
}

static VERSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Changes whenever a template is added or taken away, so an open sheet reads the folder again.
pub fn version() -> u64 {
    VERSION.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn bump() {
    VERSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// This app's templates folder, and the Electron app's when it has one.
pub fn folders() -> (Option<PathBuf>, Option<PathBuf>) {
    (config_dir().map(|d| d.join("library").join("templates")), super::disk::electron_dir().map(|d| d.join("library").join("templates")))
}

fn text(v: Option<&Value>, max: usize) -> String {
    v.and_then(Value::as_str).map(|s| s.chars().map(|c| if (c as u32) < 32 { ' ' } else { c }).collect::<String>().trim().chars().take(max).collect()).unwrap_or_default()
}

/// The `template.json` inside a file, when there is one.
fn meta_of(bytes: &[u8]) -> Option<Value> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut e = z.by_name(ENTRY).ok()?;
    if e.size() > 64 * 1024 {
        return None;
    }
    let mut s = String::new();
    e.read_to_string(&mut s).ok()?;
    serde_json::from_str(&s).ok()
}

/// The card for a file's bytes, and the drawing's first picture's frame (`cleanMeta`, `readTemplate`). None when it is not a drawing.
pub fn read_card(path: &Path, bytes: &[u8], own: bool) -> Option<(Yours, Value, Blobs, f64)> {
    let loaded = load_file(bytes).ok()?;
    let raw = meta_of(bytes).filter(Value::is_object).unwrap_or(Value::Null);
    let doc = loaded.doc;
    let all_pixel = doc["layers"].as_array().is_some_and(|l| !l.is_empty() && l.iter().all(|x| x["kind"] != "vector"));
    let kind = match raw.get("kind").and_then(Value::as_str) {
        Some("pixel") => Kind::Pixel,
        Some("vector") => Kind::Vector,
        _ => if all_pixel { Kind::Pixel } else { Kind::Vector },
    };
    let name = Some(text(raw.get("name"), 60)).filter(|n| !n.is_empty()).or_else(|| doc["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string)).unwrap_or_else(|| "Untitled template".into());
    let frame = raw.get("frame").and_then(Value::as_f64).filter(|f| *f > 0.0 && f.fract() == 0.0).unwrap_or(0.0);
    let aspect = doc["width"].as_f64().unwrap_or(1.0) / doc["height"].as_f64().unwrap_or(1.0).max(1.0);
    Some((Yours { path: path.to_path_buf(), name, blurb: text(raw.get("blurb"), 300), kind, aspect, own }, doc, loaded.blobs, frame))
}

/// A new drawing from a template file, with its own id so it never shares an autosave with another.
pub fn make(path: &Path) -> Result<(Value, Blobs), String> {
    let bytes = std::fs::read(path).map_err(|_| "That template could not be opened.".to_string())?;
    let loaded = load_file(&bytes).map_err(|e| e.to_string())?;
    let mut doc = loaded.doc;
    doc["id"] = Value::String(fl_doc::doc::uid("d"));
    Ok((doc, loaded.blobs))
}

/// A file name for a template name: lower case words joined with dashes (`idFromName`).
pub fn id_from_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let t = out.trim_matches('-').to_string();
    if t.is_empty() { "template".into() } else { t.chars().take(60).collect() }
}

/// Adds a file to this app's templates, with a `template.json` if it had none. Returns its name.
pub fn import(bytes: &[u8], file_stem: &str) -> Result<String, String> {
    let loaded = load_file(bytes).map_err(|e| e.to_string())?;
    let (dir, _) = folders();
    let dir = dir.ok_or("Frameling has nowhere to keep templates here.")?;
    let raw = meta_of(bytes);
    let described = raw.as_ref().is_some_and(Value::is_object);
    let name = if described { text(raw.as_ref().and_then(|r| r.get("name")), 60) } else { String::new() };
    let name = if name.is_empty() { Some(file_stem.to_string()).filter(|s| !s.is_empty()).or_else(|| loaded.doc["name"].as_str().map(str::to_string)).unwrap_or_else(|| "Untitled template".into()) } else { name };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let base = id_from_name(&name);
    let mut id = base.clone();
    let mut n = 2;
    while dir.join(format!("{id}.frameling")).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    let out = if described { bytes.to_vec() } else { described_copy(bytes, &name, &loaded.doc)? };
    super::disk::write_atomic(&dir.join(format!("{id}.frameling")), &out).map_err(|e| e.to_string())?;
    bump();
    Ok(name)
}

/// The same drawing with a `template.json` added.
fn described_copy(bytes: &[u8], name: &str, doc: &Value) -> Result<Vec<u8>, String> {
    let all_pixel = doc["layers"].as_array().is_some_and(|l| !l.is_empty() && l.iter().all(|x| x["kind"] != "vector"));
    let meta = serde_json::json!({"name": name, "blurb": "", "kind": if all_pixel { "pixel" } else { "vector" }, "tags": [], "author": "", "licence": ""});
    with_meta(bytes, &meta)
}

/// A drawing's file with `template.json` (this description) beside it, in place of any it had.
pub fn with_meta(bytes: &[u8], meta: &Value) -> Result<Vec<u8>, String> {
    let mut src = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for i in 0..src.len() {
        let mut e = src.by_index(i).map_err(|e| e.to_string())?;
        let mut data = Vec::new();
        e.read_to_end(&mut data).map_err(|e| e.to_string())?;
        let name = e.name().map(|n| n.to_string()).map_err(|e| e.to_string())?;
        if name == ENTRY {
            continue;
        }
        let stored = zip::write::SimpleFileOptions::default().compression_method(if name.ends_with(".png") { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated });
        out.start_file(name, stored).map_err(|e| e.to_string())?;
        out.write_all(&data).map_err(|e| e.to_string())?;
    }
    out.start_file(ENTRY, opts).map_err(|e| e.to_string())?;
    out.write_all(serde_json::to_string_pretty(meta).unwrap_or_default().as_bytes()).map_err(|e| e.to_string())?;
    Ok(out.finish().map_err(|e| e.to_string())?.into_inner())
}

/// Keeps a drawing's file as one of your templates, described by `meta` (`saveUserTemplate`). Gives the new card's file stem.
pub fn save_template(bytes: &[u8], meta: &Value) -> Result<String, String> {
    let (dir, _) = folders();
    let dir = dir.ok_or("Frameling has nowhere to keep templates here.")?;
    let name = meta.get("name").and_then(Value::as_str).unwrap_or("My template");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let base = id_from_name(name);
    let mut id = base.clone();
    let mut n = 2;
    while dir.join(format!("{id}.frameling")).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    let out = with_meta(bytes, meta)?;
    super::disk::write_atomic(&dir.join(format!("{id}.frameling")), &out).map_err(|e| e.to_string())?;
    bump();
    Ok(id)
}

/// The template files in a folder, by name.
fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "frameling")).collect()).unwrap_or_default();
    v.sort();
    v
}

/// What the worker sends: a card, and its picture when one could be drawn.
pub type Found = (Yours, Option<ColorImage>);

pub struct Loading {
    pub rx: Receiver<Option<Found>>,
}

/// Reads and draws every template on a worker. A `None` says it is all done.
pub fn start(ctx: &Context, draw: fn(&Value, &Blobs, f64) -> Option<ColorImage>) -> Loading {
    let (tx, rx) = channel();
    let wake = ctx.clone();
    std::thread::Builder::new()
        .name("your templates".into())
        .spawn(move || {
            let (own, theirs) = folders();
            let mut cards: Vec<Found> = Vec::new();
            for (dir, is_own) in [(own, true), (theirs, false)] {
                let Some(dir) = dir else { continue };
                for f in files_in(&dir) {
                    // A file much bigger than a template is something else.
                    if std::fs::metadata(&f).map(|m| m.len() > 64 << 20).unwrap_or(true) {
                        continue;
                    }
                    let Ok(bytes) = std::fs::read(&f) else { continue };
                    if let Some((card, doc, blobs, frame)) = read_card(&f, &bytes, is_own) {
                        let img = draw(&doc, &blobs, frame);
                        cards.push((card, img));
                    }
                }
            }
            cards.sort_by(|a, b| locale_compare(&a.0.name, &b.0.name));
            for c in cards {
                if tx.send(Some(c)).is_err() {
                    return;
                }
                wake.request_repaint();
            }
            let _ = tx.send(None);
            wake.request_repaint();
        })
        .ok();
    Loading { rx }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_lower_case_words() {
        assert_eq!(id_from_name("My Walk Cycle!"), "my-walk-cycle");
        assert_eq!(id_from_name("***"), "template");
    }

    #[test]
    fn a_plain_drawing_imports_as_a_template_and_reads_back() {
        let dir = std::env::temp_dir().join(format!("fl-yours-{}", std::process::id()));
        // SAFETY: tests that set this variable are the only ones in this module, and they run together.
        unsafe { std::env::set_var("FRAMELING_CONFIG_DIR", &dir) };
        let (doc, blobs) = crate::app::files::templates::all().iter().find(|t| t.id == "blink").map(|t| t.make()).unwrap_or_else(|| crate::app::files::templates::all()[0].make());
        let bytes = fl_format::save::save_file(&doc, &blobs, "t", "2026-12-01T00:00:00.000Z", &fl_format::save::SaveOptions { preview: None, history: None }).unwrap();
        let name = import(&bytes, "my blink").unwrap();
        assert_eq!(name, "my blink");
        let files = files_in(&dir.join("library").join("templates"));
        assert_eq!(files.len(), 1);
        let bytes = std::fs::read(&files[0]).unwrap();
        let (card, _, _, _) = read_card(&files[0], &bytes, true).unwrap();
        assert_eq!(card.name, "my blink");
        assert!(make(&files[0]).is_ok());
        // Importing the same name again does not replace it.
        import(&bytes, "my blink").unwrap();
        assert_eq!(files_in(&dir.join("library").join("templates")).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

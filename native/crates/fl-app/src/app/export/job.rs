//! Where an export goes and what it leaves behind: picking the file or folder, writing what the worker made, and the settings that
//! are remembered between exports (`exporter.ts`, `saved.ts`). The window is in `dialog.rs`; this file has no drawing in it.

use crate::app::files::disk::write_atomic;
use crate::app::shell::prefs::config_dir;
use fl_doc::jv::list;
use fl_export::plan::{art_scale, default_settings, extension_of, in_out_range, scale_allowed, Plan};
use fl_export::run::{Made, Output};
use fl_export::settings::{format_info, has_format, ExportSettings, Items, RangeKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Where the export goes: one file, or a folder for the set of files a sprite sheet makes.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    File(PathBuf),
    Folder(PathBuf),
}

/// What a finished export wrote.
#[derive(Clone, Debug)]
pub struct Written {
    pub paths: Vec<PathBuf>,
    /// The file to point at afterwards.
    pub shown: PathBuf,
    pub bytes: usize,
}

/// The remembered settings: how the last export was set, and where it went.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Saved {
    pub last: Option<ExportSettings>,
    pub last_dir: Option<String>,
    /// The drawing the last export was of: what went out (which layers, which artboards) and the name typed only come back for that one.
    pub last_doc: Option<String>,
    /// The file they are kept in (`export.json` in the settings folder).
    #[serde(skip)]
    file: Option<PathBuf>,
}

impl Saved {
    /// What was kept in the settings folder.
    pub fn load() -> Saved {
        Saved::load_from(config_dir().map(|d| d.join("export.json")))
    }

    pub fn load_from(file: Option<PathBuf>) -> Saved {
        let mut s: Saved = file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        s.file = file;
        s
    }

    pub fn save(&self) {
        let Some(p) = &self.file else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = write_atomic(p, &serde_json::to_vec_pretty(self).unwrap_or_default());
    }

    pub fn dir(&self) -> PathBuf {
        self.last_dir.as_ref().map(PathBuf::from).filter(|d| d.is_dir()).or_else(|| std::env::var_os("HOME").map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("."))
    }
}

/// Saved choices, repaired so they still make sense for this drawing (a clip that is gone, a size it can't do, a format this
/// version doesn't make yet).
pub fn repaired(last: &ExportSettings, doc: &Value) -> ExportSettings {
    let base = default_settings(doc);
    if !has_format(&last.format) || !format_info(&last.format).live {
        return base;
    }
    let mut s = last.clone();
    if s.range == RangeKind::Clip && !list(doc, "clips").iter().any(|c| c.get("id").and_then(Value::as_str) == s.clip_id.as_deref() && s.clip_id.is_some()) {
        s.range = RangeKind::All;
        s.clip_id = None;
    }
    if s.range == RangeKind::InOut && in_out_range(doc).is_none() {
        s.range = RangeKind::All;
    }
    if !scale_allowed(doc, s.scale) && Some(s.scale) != art_scale(doc) {
        s.scale = base.scale;
    }
    // Layers and artboards that are gone are let go of; when none are left, or there is only one artboard now, it starts afresh.
    let there: Vec<&Value> = match s.items {
        Items::Frames => Vec::new(),
        Items::Layers => list(doc, "layers").iter().collect(),
        Items::Artboards => list(doc, "artboards").iter().collect(),
    };
    if s.items == Items::Artboards && there.len() < 2 {
        s.items = Items::Frames;
    }
    if s.items == Items::Frames {
        (s.items_as, s.item_ids) = (None, None);
    } else if let Some(ids) = s.picked_ids() {
        let kept: Vec<String> = ids.into_iter().filter(|id| there.iter().any(|x| fl_doc::jv::s(x, "id") == Some(id))).map(str::to_string).collect();
        s.pick_ids((!kept.is_empty()).then_some(kept));
    }
    // Whether the loop was picked by hand is not remembered: a clip sets it again next time.
    s.loop_touched = false;
    s
}

/// What the person starts the dialog from: how this was last exported on this computer, else the drawing's own defaults.
pub fn starting_settings(saved: &Saved, doc: &Value) -> ExportSettings {
    let Some(last) = &saved.last else { return default_settings(doc) };
    let mut last = last.clone();
    if saved.last_doc.is_none() || saved.last_doc.as_deref() != fl_doc::jv::s(doc, "id") {
        last.plain_items();
    }
    repaired(&last, doc)
}

fn automation_dir() -> Option<PathBuf> {
    std::env::var_os("FRAMELING_AUTOMATION_DIR").map(PathBuf::from)
}

/// Asks where to put it, before anything is drawn so nobody waits for a long render just to cancel at the end. With
/// `FRAMELING_AUTOMATION_DIR` set the question is skipped and the answer is that folder (a test harness's, like Electron's).
pub fn pick_target(settings: &ExportSettings, plan: &Plan, start_dir: &Path) -> Option<Target> {
    let format = settings.format.as_str();
    let info = format_info(format);
    let folder = format == "sheet";
    if let Some(dir) = automation_dir() {
        let _ = std::fs::create_dir_all(&dir);
        return Some(if folder { Target::Folder(dir) } else { Target::File(dir.join(format!("{}.{}", plan.name, extension_of(settings)))) });
    }
    if folder {
        let picked = crate::app::files::picker::Picker::new().set_title("Choose a folder for your sprite sheet").set_directory(start_dir).pick_folder()?;
        return Some(Target::Folder(picked));
    }
    let ext = extension_of(settings);
    let kind = if matches!(format, "pngseq" | "icons" | "favicon") || ext == "zip" { "Zip file" } else if format == "jpeg" { "JPEG picture" } else if format == "ai" { "Adobe Illustrator" } else { info.title };
    let picked = crate::app::files::picker::Picker::new().set_title(format!("Export {}", info.title)).set_directory(start_dir).set_file_name(format!("{}.{ext}", plan.name)).add_filter(kind, &[ext]).save_file()?;
    // A name typed without its ending gets it.
    let has_ext = picked.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext));
    Some(Target::File(if has_ext { picked } else { PathBuf::from(format!("{}.{ext}", picked.display())) }))
}

/// Asks where several artboards or layers (`what`) go, one file each: a folder, or one zip called `name` (what `artboards.exportAs` says).
/// With `FRAMELING_AUTOMATION_DIR` set the question is skipped.
pub fn pick_each_target(zip: bool, name: &str, what: &str, start_dir: &Path) -> Option<Target> {
    if let Some(dir) = automation_dir() {
        let _ = std::fs::create_dir_all(&dir);
        return Some(if zip { Target::File(dir.join(format!("{name}.zip"))) } else { Target::Folder(dir) });
    }
    if !zip {
        return crate::app::files::picker::Picker::new().set_title(format!("Choose a folder for your {what}")).set_directory(start_dir).pick_folder().map(Target::Folder);
    }
    let picked = crate::app::files::picker::Picker::new().set_title(format!("Export {what}")).set_directory(start_dir).set_file_name(format!("{name}.zip")).add_filter("Zip file", &["zip"]).save_file()?;
    let has_ext = picked.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    Some(Target::File(if has_ext { picked } else { PathBuf::from(format!("{}.zip", picked.display())) }))
}

/// A friendly sentence for a disk that said no (`friendly` in `src/main/ipc.ts`).
fn friendly(e: &std::io::Error) -> String {
    crate::app::files::saver::friendly(e, "save")
}

/// Files that are already in the folder, so the person can be asked before they are replaced.
pub fn existing_in(folder: &Path, names: &[&str]) -> Vec<String> {
    names.iter().filter(|n| folder.join(n).exists()).map(|n| n.to_string()).collect()
}

/// Writes what was made where the person said. `replace` is asked once with the names that are already there (a set of files only).
pub fn write_made(made: &Made, target: &Target, replace: &dyn Fn(&[String]) -> bool) -> Result<Option<Written>, String> {
    match (&made.output, target) {
        (Output::File { bytes, .. }, Target::File(p)) => {
            if let Some(dir) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir).map_err(|e| friendly(&e))?;
            }
            write_atomic(p, bytes).map_err(|e| friendly(&e))?;
            Ok(Some(Written { paths: vec![p.clone()], shown: p.clone(), bytes: bytes.len() }))
        }
        (Output::Files { files, main, .. }, Target::Folder(dir)) => {
            let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
            let there = existing_in(dir, &names);
            if !there.is_empty() && !replace(&there) {
                return Ok(None);
            }
            std::fs::create_dir_all(dir).map_err(|e| friendly(&e))?;
            let mut paths = Vec::new();
            let mut total = 0;
            for (name, bytes) in files {
                let p = dir.join(name);
                write_atomic(&p, bytes).map_err(|e| friendly(&e))?;
                total += bytes.len();
                paths.push(p);
            }
            let shown = paths.iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy() == *main)).or(paths.first()).cloned().unwrap_or_else(|| dir.clone());
            Ok(Some(Written { paths, shown, bytes: total }))
        }
        _ => Err("The file and the place it was going did not match.".into()),
    }
}

/// How big a file is, as a person would say it.
pub fn size_words(bytes: usize) -> String {
    let b = bytes as f64;
    if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB", b / 1024.0 / 1024.0)
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{bytes} bytes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc() -> Value {
        json!({"width": 64, "height": 64, "length": 12, "name": "Hero", "background": "#ffffff", "layers": [], "clips": [{"id": "a", "name": "Run", "start": 0, "end": 3, "loop": true}]})
    }

    #[test]
    fn saved_choices_are_repaired_for_the_drawing() {
        let mut last = ExportSettings { format: "gif".into(), range: RangeKind::Clip, clip_id: Some("gone".into()), scale: 7.0, loop_touched: true, ..Default::default() };
        let s = repaired(&last, &doc());
        assert_eq!((s.range, s.clip_id, s.scale, s.loop_touched), (RangeKind::All, None, 1.0, false));
        last.clip_id = Some("a".into());
        last.scale = 2.0;
        let s = repaired(&last, &doc());
        assert_eq!((s.range, s.clip_id.as_deref(), s.scale), (RangeKind::Clip, Some("a"), 2.0));
        // A format this version has never heard of starts the drawing's own way.
        let video = ExportSettings { format: "not-a-format".into(), ..Default::default() };
        assert_eq!(repaired(&video, &doc()).format, default_settings(&doc()).format);
    }

    #[test]
    fn the_name_and_the_layers_come_back_only_for_the_same_drawing() {
        let mut d = doc();
        d["id"] = json!("d1");
        d["layers"] = json!([{"id": "a", "kind": "vector"}, {"id": "b", "kind": "vector"}]);
        let last = ExportSettings { items: Items::Layers, item_ids: Some("gone,b".into()), name: Some("Knight".into()), scale: 2.0, ..Default::default() };
        let mut saved = Saved { last: Some(last), last_doc: Some("d1".into()), ..Default::default() };
        let s = starting_settings(&saved, &d);
        assert_eq!((s.items, s.item_ids.as_deref(), s.name.as_deref()), (Items::Layers, Some("b"), Some("Knight")));
        saved.last_doc = Some("another".into());
        let s = starting_settings(&saved, &d);
        assert_eq!((s.items, s.item_ids, s.name, s.scale), (Items::Frames, None, None, 2.0), "the size is kept, the name is not");
        // A way that sends out artboards, in a drawing that has one now.
        let way = ExportSettings { items: Items::Artboards, items_as: Some("joined".into()), name: Some("Reel".into()), ..Default::default() };
        let s = repaired(&way, &d);
        assert_eq!((s.items, s.items_as, s.name.as_deref()), (Items::Frames, None, Some("Reel")));
    }

    #[test]
    fn a_set_of_files_asks_before_it_replaces_any() {
        let dir = std::env::temp_dir().join(format!("fl-export-job-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.png"), b"old").unwrap();
        let made = Made { output: Output::Files { folder: "a".into(), files: vec![("a.png".into(), b"new".to_vec()), ("a.json".into(), b"{}".to_vec())], main: "a.png".into() }, notes: vec![] };
        let t = Target::Folder(dir.clone());
        assert!(write_made(&made, &t, &|there| there == ["a.png".to_string()] && false).unwrap().is_none());
        assert_eq!(std::fs::read(dir.join("a.png")).unwrap(), b"old");
        let w = write_made(&made, &t, &|_| true).unwrap().unwrap();
        assert_eq!(std::fs::read(dir.join("a.png")).unwrap(), b"new");
        assert_eq!(w.paths.len(), 2);
        assert_eq!(w.shown, dir.join("a.png"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sizes_are_said_plainly() {
        assert_eq!(size_words(500), "500 bytes");
        assert_eq!(size_words(2048), "2 KB");
        assert_eq!(size_words(3 * 1024 * 1024), "3.0 MB");
    }
}

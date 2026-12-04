//! The autosave copy and the copies put aside for a week, in the folders the Electron app keeps (`src/main/store.ts`):
//!
//! ```text
//! autosave/current.frameling + current.json     the newest copy of the open drawing, and a note about it
//! autosave/kept/<id>.frameling + <id>.json      work you chose not to save, for 7 days (Recover unsaved work)
//! ```
//!
//! The data goes first and the note last, so a note always points at a complete copy. Held to `goldens/save/recovery.json`.
//! A copy Electron left shows up in the native app's list, and one the native app leaves shows up in Electron's.

use super::disk::{ms, write_atomic};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// How long a copy put aside by "Don't save" (or left by a crash) is kept.
pub const KEEP_DAYS: f64 = 7.0;
const DAY_MS: f64 = 24.0 * 3600.0 * 1000.0;
/// A picture bigger than this is not kept with a copy.
const MAX_THUMB: usize = 200_000;

/// What a copy is of.
#[derive(Clone, Debug, PartialEq)]
pub struct AutosaveMeta {
    pub name: String,
    pub file_path: Option<String>,
    pub doc_id: String,
}

/// The newest copy, read back.
#[derive(Clone, Debug)]
pub struct AutosaveInfo {
    pub bytes: Vec<u8>,
    pub meta: AutosaveMeta,
    pub saved_at: f64,
    /// When the drawing's own file was last changed, to tell whether the copy is old news.
    pub file_modified_at: Option<f64>,
}

/// A copy put aside.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub id: String,
    pub name: String,
    pub file_path: Option<String>,
    pub saved_at: f64,
    pub kept_at: f64,
    /// A small picture as a `data:image/...` address.
    pub thumb: Option<String>,
}

impl Kept {
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("name".into(), json!(self.name));
        m.insert("filePath".into(), json!(self.file_path));
        m.insert("savedAt".into(), ms(self.saved_at));
        m.insert("keptAt".into(), ms(self.kept_at));
        if let Some(t) = &self.thumb {
            m.insert("thumb".into(), json!(t));
        }
        Value::Object(m)
    }

    fn from_json(v: &Value) -> Option<Kept> {
        Some(Kept {
            id: v.get("id")?.as_str()?.to_string(),
            name: v.get("name").and_then(Value::as_str).unwrap_or_default().to_string(),
            file_path: v.get("filePath").and_then(Value::as_str).map(str::to_string),
            saved_at: v.get("savedAt").and_then(Value::as_f64).unwrap_or(0.0),
            kept_at: v.get("keptAt")?.as_f64()?,
            thumb: v.get("thumb").and_then(Value::as_str).map(str::to_string),
        })
    }
}

/// The folder name for a drawing's kept copy: its id with anything odd made safe, at most 80 characters.
pub fn kept_id(doc_id: &str) -> String {
    let s: String = doc_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).take(80).collect();
    if s.is_empty() { "doc".to_string() } else { s }
}

fn valid_thumb(t: &str) -> bool {
    t.starts_with("data:image/") && t.len() < MAX_THUMB
}

fn read_json(file: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok().filter(|v: &Value| !v.is_null())
}

fn write_json(file: &Path, v: &Value) -> std::io::Result<()> {
    write_atomic(file, v.to_string().as_bytes())
}

/// One `autosave` folder.
pub struct Autosaves {
    dir: PathBuf,
}

impl Autosaves {
    pub fn new(dir: PathBuf) -> Autosaves {
        Autosaves { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn kept_dir(&self) -> PathBuf {
        self.dir.join("kept")
    }

    /// Writes the newest copy.
    pub fn write(&self, bytes: &[u8], meta: &AutosaveMeta, now: f64) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&self.dir.join("current.frameling"), bytes)?;
        write_json(&self.dir.join("current.json"), &json!({"name": meta.name, "filePath": meta.file_path, "docId": meta.doc_id, "savedAt": ms(now)}))
    }

    pub fn read(&self) -> Option<AutosaveInfo> {
        let note = read_json(&self.dir.join("current.json"))?;
        let saved_at = note.get("savedAt")?.as_f64()?;
        let bytes = std::fs::read(self.dir.join("current.frameling")).ok()?;
        let file_path = note.get("filePath").and_then(Value::as_str).map(str::to_string);
        let file_modified_at = file_path.as_deref().and_then(|p| std::fs::metadata(p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64() * 1000.0);
        Some(AutosaveInfo { bytes, meta: AutosaveMeta { name: note.get("name").and_then(Value::as_str).unwrap_or_default().to_string(), file_path, doc_id: note.get("docId").and_then(Value::as_str).unwrap_or_default().to_string() }, saved_at, file_modified_at })
    }

    pub fn clear(&self) {
        for f in ["current.frameling", "current.json"] {
            let _ = std::fs::remove_file(self.dir.join(f));
        }
    }

    /// Deletes kept copies older than a week, and pictures with no note.
    pub fn prune_kept(&self, now: f64) {
        let kept = self.kept_dir();
        let Ok(names) = std::fs::read_dir(&kept) else { return };
        let names: Vec<String> = names.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect();
        for n in names.iter().filter(|n| n.ends_with(".json")) {
            let id = &n[..n.len() - 5];
            // A note nobody can read is as good as old.
            let kept_at = read_json(&kept.join(n)).and_then(|v| v.get("keptAt").and_then(Value::as_f64));
            if kept_at.is_some_and(|k| now - k < KEEP_DAYS * DAY_MS) {
                continue;
            }
            for f in [format!("{id}.frameling"), format!("{id}.json")] {
                let _ = std::fs::remove_file(kept.join(f));
            }
        }
        let Ok(left) = std::fs::read_dir(&kept) else { return };
        for e in left.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if let Some(stem) = n.strip_suffix(".frameling") {
                if !kept.join(format!("{stem}.json")).exists() {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }

    /// Puts the current copy aside. One kept copy a drawing, so the newest wins. False when there is no copy.
    pub fn keep(&self, thumb: Option<&str>, now: f64) -> bool {
        let Some(note) = read_json(&self.dir.join("current.json")) else { return false };
        let current = self.dir.join("current.frameling");
        if !current.exists() {
            return false;
        }
        let doc_id = note.get("docId").and_then(Value::as_str).unwrap_or_default();
        let id = kept_id(doc_id);
        let kept = self.kept_dir();
        if std::fs::create_dir_all(&kept).is_err() {
            return false;
        }
        let (data, notefile) = (kept.join(format!("{id}.frameling")), kept.join(format!("{id}.json")));
        let thumb = thumb.filter(|t| valid_thumb(t));
        let saved_at = note.get("savedAt").and_then(Value::as_f64);
        // This very copy is already put aside (a crash copy kept at every start-up, say): leave its clock alone, and only
        // add the picture if it had none.
        if let Some(had) = read_json(&notefile) {
            let same = std::fs::read(&data).ok().zip(std::fs::read(&current).ok()).is_some_and(|(a, b)| a == b);
            if had.get("savedAt").and_then(Value::as_f64) == saved_at && same {
                if had.get("thumb").is_none() {
                    if let Some(t) = thumb {
                        let mut h = had.clone();
                        h["thumb"] = json!(t);
                        let _ = write_json(&notefile, &h);
                    }
                }
                return true;
            }
        }
        if std::fs::copy(&current, &data).is_err() {
            return false;
        }
        let meta = Kept { id, name: note.get("name").and_then(Value::as_str).unwrap_or_default().to_string(), file_path: note.get("filePath").and_then(Value::as_str).map(str::to_string), saved_at: saved_at.unwrap_or(0.0), kept_at: now, thumb: thumb.map(str::to_string) };
        let _ = write_json(&notefile, &meta.to_json());
        true
    }

    /// The copies put aside, newest first, after the old ones are cleared away.
    pub fn list_kept(&self, now: f64) -> Vec<Kept> {
        self.prune_kept(now);
        let kept = self.kept_dir();
        let Ok(names) = std::fs::read_dir(&kept) else { return Vec::new() };
        let mut names: Vec<String> = names.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.ends_with(".json")).collect();
        names.sort();
        let mut out: Vec<Kept> = names.iter().filter_map(|n| Kept::from_json(&read_json(&kept.join(n))?)).filter(|k| kept.join(format!("{}.frameling", kept_id(&k.id))).exists()).collect();
        out.sort_by(|a, b| b.kept_at.total_cmp(&a.kept_at));
        out
    }

    /// A kept copy's file and what it is of. It comes back with no file of its own, so Save asks where to put it.
    pub fn read_kept(&self, id: &str) -> Option<(Vec<u8>, AutosaveMeta)> {
        let k = kept_id(id);
        let m = read_json(&self.kept_dir().join(format!("{k}.json")))?;
        let bytes = std::fs::read(self.kept_dir().join(format!("{k}.frameling"))).ok()?;
        Some((bytes, AutosaveMeta { name: m.get("name").and_then(Value::as_str).unwrap_or_default().to_string(), file_path: None, doc_id: k }))
    }

    pub fn remove_kept(&self, id: &str) {
        let k = kept_id(id);
        for f in [format!("{k}.frameling"), format!("{k}.json")] {
            let _ = std::fs::remove_file(self.kept_dir().join(f));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::files::disk::ms;

    /// Everything the folder holds, the way the golden writes it down: text files read as text, notes as JSON.
    fn snapshot(dir: &Path) -> Value {
        fn walk(d: &Path, prefix: &str, out: &mut Map<String, Value>) {
            let Ok(rd) = std::fs::read_dir(d) else { return };
            let mut names: Vec<_> = rd.flatten().collect();
            names.sort_by_key(|e| e.file_name());
            for e in names {
                let n = e.file_name().to_string_lossy().into_owned();
                if e.path().is_dir() {
                    walk(&e.path(), &format!("{prefix}{n}/"), out);
                } else if n.ends_with(".json") {
                    out.insert(format!("{prefix}{n}"), serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap());
                } else {
                    out.insert(format!("{prefix}{n}"), json!(e.path().to_str().map(|_| String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()).into_owned())));
                }
            }
        }
        let mut out = Map::new();
        walk(dir, "", &mut out);
        Value::Object(out)
    }

    #[test]
    fn scripts_match_today() {
        let g: Value = serde_json::from_str(include_str!("../../../../../goldens/save/recovery.json")).unwrap();
        assert_eq!(g["keepDays"].as_f64().unwrap(), KEEP_DAYS);
        let root = std::env::temp_dir().join(format!("fl-recovery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let a = Autosaves::new(root.clone());
        for (i, step) in g["script"].as_array().unwrap().iter().enumerate() {
            let s = &step["step"];
            let at = s["at"].as_f64().unwrap();
            let mut got = Value::Null;
            match s["do"].as_str().unwrap() {
                "write" => {
                    let m = &s["meta"];
                    a.write(s["bytes"].as_str().unwrap().as_bytes(), &AutosaveMeta { name: m["name"].as_str().unwrap().into(), file_path: m["filePath"].as_str().map(str::to_string), doc_id: m["docId"].as_str().unwrap().into() }, at).unwrap();
                }
                "read" => {
                    got = a.read().map_or(Value::Null, |r| json!({"bytes": String::from_utf8_lossy(&r.bytes), "meta": {"name": r.meta.name, "filePath": r.meta.file_path, "docId": r.meta.doc_id}, "savedAt": ms(r.saved_at), "fileModifiedAt": r.file_modified_at.map(ms)}));
                }
                "clear" => a.clear(),
                "keep" => got = json!(a.keep(s["thumb"].as_str(), at)),
                "list" => got = Value::Array(a.list_kept(at).iter().map(Kept::to_json).collect()),
                "readKept" => got = a.read_kept(s["id"].as_str().unwrap()).map_or(Value::Null, |(b, m)| json!({"bytes": String::from_utf8_lossy(&b), "meta": {"name": m.name, "filePath": m.file_path, "docId": m.doc_id}})),
                "removeKept" => a.remove_kept(s["id"].as_str().unwrap()),
                "prune" => a.prune_kept(at),
                other => panic!("a step this test does not know: {other}"),
            }
            assert_eq!(got, step["got"], "what step {i} gave: {s}");
            assert_eq!(snapshot(&root), step["folder"], "the folder after step {i}: {s}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn kept_ids_are_safe() {
        assert_eq!(kept_id("d_abc-1"), "d_abc-1");
        assert_eq!(kept_id("d/odd id!"), "d_odd_id_");
        assert_eq!(kept_id(""), "doc");
        assert_eq!(kept_id(&"x".repeat(100)).len(), 80);
    }
}

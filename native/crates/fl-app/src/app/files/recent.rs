//! The list of recent drawings, in the `files.json` the Electron app keeps (`src/main/store.ts`): newest first, twelve at the
//! most, one entry a file, and a file that has gone stays on the list marked as missing. Held to `goldens/save/recent.json`.
//! The folder the last dialog was in is kept in the same file.

use super::disk::{ms, now_ms, write_text};
use super::names::{base_name, path_key};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

pub const MAX_RECENT: usize = 12;

/// One drawing on the list.
#[derive(Clone, Debug, PartialEq)]
pub struct RecentFile {
    pub path: String,
    pub name: String,
    /// When it was last opened or saved (ms since 1970).
    pub opened_at: f64,
    /// The file is not there any more (a drive unplugged, a file moved).
    pub missing: bool,
}

/// What `files.json` holds: the entries as they were written (so a field a newer version added is not lost), and the folder.
#[derive(Clone, Debug, Default)]
struct Saved {
    recent: Vec<Value>,
    last_dir: Option<String>,
}

pub struct RecentStore {
    file: PathBuf,
    /// Where the Open dialog starts when nothing else is remembered.
    documents: PathBuf,
}

/// Node's `path.extname`, for the name a list shows.
fn ext_len(base: &str) -> usize {
    if base == ".." {
        return 0;
    }
    match base.rfind('.') {
        Some(0) | None => 0,
        Some(i) => base.len() - i,
    }
}

/// The name a list shows for a file: its name without the ending.
pub fn shown_name(path: &str) -> String {
    let b = base_name(path.trim_end_matches(['/', '\\']));
    b[..b.len() - ext_len(b)].to_string()
}

impl RecentStore {
    pub fn new(dir: &Path, documents: PathBuf) -> RecentStore {
        RecentStore { file: dir.join("files.json"), documents }
    }

    fn load(&self) -> Saved {
        let v: Value = std::fs::read_to_string(&self.file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
        let recent = v.get("recent").and_then(Value::as_array).map(|a| a.iter().filter(|r| r.get("path").is_some_and(Value::is_string)).cloned().collect()).unwrap_or_default();
        Saved { recent, last_dir: v.get("lastDir").and_then(Value::as_str).map(str::to_string) }
    }

    fn save(&self, s: &Saved) {
        let mut m = Map::new();
        m.insert("recent".into(), Value::Array(s.recent.clone()));
        if let Some(d) = &s.last_dir {
            m.insert("lastDir".into(), json!(d));
        }
        // Not being able to remember is never worth bothering anyone about.
        let _ = write_text(&self.file, &Value::Object(m).to_string());
    }

    /// The recent drawings, each marked when its file has gone.
    pub fn list(&self) -> Vec<RecentFile> {
        self.load()
            .recent
            .iter()
            .map(|r| {
                let path = r["path"].as_str().unwrap_or_default().to_string();
                RecentFile {
                    name: r.get("name").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| shown_name(&path)),
                    opened_at: r.get("openedAt").and_then(Value::as_f64).unwrap_or(0.0),
                    missing: !Path::new(&path).exists(),
                    path,
                }
            })
            .collect()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    /// The list as it stands in the file, the way a list in Electron's would read back (`listRecent`).
    pub fn list_json(&self) -> Vec<Value> {
        self.load()
            .recent
            .into_iter()
            .map(|mut r| {
                if !Path::new(r["path"].as_str().unwrap_or_default()).exists() {
                    if let Value::Object(m) = &mut r {
                        m.insert("missing".into(), json!(true));
                    }
                }
                r
            })
            .collect()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_recent(&self, file: &str) -> bool {
        let key = path_key(file);
        self.load().recent.iter().any(|r| path_key(r["path"].as_str().unwrap_or_default()) == key)
    }

    /// Puts a drawing at the top of the list.
    pub fn add_at(&self, file: &str, now: f64) {
        let mut s = self.load();
        let key = path_key(file);
        s.recent.retain(|r| path_key(r["path"].as_str().unwrap_or_default()) != key);
        s.recent.insert(0, json!({"path": file, "name": shown_name(file), "openedAt": ms(now)}));
        s.recent.truncate(MAX_RECENT);
        self.save(&s);
    }

    pub fn add(&self, file: &str) {
        self.add_at(file, now_ms());
    }

    pub fn remove(&self, file: &str) {
        let mut s = self.load();
        let key = path_key(file);
        s.recent.retain(|r| path_key(r["path"].as_str().unwrap_or_default()) != key);
        self.save(&s);
    }

    pub fn clear(&self) {
        let mut s = self.load();
        s.recent.clear();
        self.save(&s);
    }

    /// The folder the Open and Save dialogs start in: the last one used if it is still there, else Documents.
    pub fn last_dir(&self) -> PathBuf {
        match self.load().last_dir {
            Some(d) if Path::new(&d).exists() => PathBuf::from(d),
            _ => self.documents.clone(),
        }
    }

    /// The folder last opened from or saved to, as written (it may have gone since).
    pub fn remembered_dir(&self) -> Option<String> {
        self.load().last_dir
    }

    /// Remember a folder itself (the file pickers' shared last folder).
    pub fn remember_folder(&self, dir: &str) {
        let mut s = self.load();
        if s.last_dir.as_deref() == Some(dir) {
            return;
        }
        s.last_dir = Some(dir.to_string());
        self.save(&s);
    }

    pub fn remember_dir(&self, file: &str) {
        let mut s = self.load();
        s.last_dir = Some(super::names::dir_name(file));
        self.save(&s);
    }

    /// First run: carries over what Electron's Frameling kept (its `files.json`), when this one has nothing yet.
    pub fn seed_from(&self, electron_dir: &Path) -> bool {
        if self.file.exists() {
            return false;
        }
        let from = RecentStore { file: electron_dir.join("files.json"), documents: self.documents.clone() };
        let s = from.load();
        if s.recent.is_empty() && s.last_dir.is_none() {
            return false;
        }
        self.save(&s);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fl-recent-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The scripts the real recent list was run through, run through this one with the same files.
    #[test]
    fn scripts_match_today() {
        let g: Value = serde_json::from_str(include_str!("../../../../../goldens/save/recent.json")).unwrap();
        let root = tmp("script");
        let (data, files) = (root.join("data"), root.join("recent-files"));
        std::fs::create_dir_all(&files).unwrap();
        let fix = |s: &str| s.replace("$FILES", files.to_str().unwrap()).replace("$DATA", data.to_str().unwrap());
        for p in g["files"].as_array().unwrap() {
            std::fs::write(fix(p.as_str().unwrap()), "x").unwrap();
        }
        let store = RecentStore::new(&data, data.join("Documents"));
        let mut clock = 1_700_000_000_000.0;
        for (i, step) in g["script"].as_array().unwrap().iter().enumerate() {
            clock += 61_000.0;
            let st = &step["step"];
            let path = st["path"].as_str().map(fix);
            let mut note = Value::Null;
            match st["do"].as_str().unwrap() {
                "add" => store.add_at(path.as_deref().unwrap(), clock),
                "remove" => store.remove(path.as_deref().unwrap()),
                "clear" => store.clear(),
                "forget" => std::fs::remove_file(path.as_deref().unwrap()).unwrap(),
                "dir" => {
                    store.remember_dir(path.as_deref().unwrap());
                    note = json!(store.last_dir().to_string_lossy());
                }
                "isRecent" => note = json!(store.is_recent(path.as_deref().unwrap())),
                other => panic!("a step this test does not know: {other}"),
            }
            // Paths go into the JSON text escaped (a Windows path's backslashes would otherwise break it).
            let esc = |p: &std::path::Path| serde_json::to_string(p.to_str().unwrap()).unwrap().trim_matches('"').to_string();
            let want = |v: &Value| -> Value { serde_json::from_str(&v.to_string().replace("$FILES", &esc(&files)).replace("$DATA", &esc(&data))).unwrap() };
            let got_list: Vec<Value> = store.list_json();
            assert_eq!(Value::Array(got_list), want(&step["list"]), "the list after step {i}: {st}");
            let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(data.join("files.json")).unwrap()).unwrap();
            assert_eq!(on_disk, want(&step["file"]), "files.json after step {i}");
            let want_note = if let Some(s) = step["note"].as_str() { json!(fix(s)) } else { step["note"].clone() };
            // The recorded answers join with '/', which Windows writes as '\\'.
            let slashes = |v: Value| if cfg!(windows) { v.as_str().map_or(v.clone(), |s| json!(s.replace('/', "\\"))) } else { v };
            assert_eq!(slashes(note), slashes(want_note), "what step {i} said");
            // The typed list says the same as the stored one.
            assert_eq!(store.list().len(), store.list_json().len());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_first_run_carries_over_electrons_list() {
        let root = tmp("seed");
        // Not "Frameling" and "frameling": on a Mac those are one folder.
        let (electron, native) = (root.join("electron").join("Frameling"), root.join("native").join("frameling"));
        std::fs::create_dir_all(&electron).unwrap();
        std::fs::write(electron.join("files.json"), r#"{"recent":[{"path":"/a/b.frameling","name":"b","openedAt":5}],"lastDir":"/a"}"#).unwrap();
        let store = RecentStore::new(&native, root.join("Documents"));
        assert!(store.seed_from(&electron));
        let list = store.list();
        assert_eq!((list.len(), list[0].name.as_str(), list[0].missing), (1, "b", true));
        // Once this app has its own list, Electron's is left alone.
        std::fs::write(electron.join("files.json"), r#"{"recent":[]}"#).unwrap();
        assert!(!store.seed_from(&electron));
        assert_eq!(store.list().len(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn shown_names_drop_the_ending() {
        assert_eq!(shown_name("/x/walk cycle.frameling"), "walk cycle");
        assert_eq!(shown_name("/x/a.b.c"), "a.b");
        assert_eq!(shown_name("/x/.hidden"), ".hidden");
        assert_eq!(shown_name("walk."), "walk");
    }
}

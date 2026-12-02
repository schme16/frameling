//! Carrying a person's settings over from the Electron Frameling the first time the native one starts.
//!
//! The Electron app keeps its preferences and remembered answers in Chromium's `localStorage`, which is a LevelDB folder inside the
//! app's data folder (`Frameling/Local Storage/leveldb`: `~/.config` on Linux, `%APPDATA%` on Windows, `~/Library/Application
//! Support` on macOS). This reads that folder (a copy of it, so a running Electron app is never disturbed) and writes what the
//! native app keeps into its own files, with the same field names: `shell.json` (`frameling.prefs.v1`, with the dock layout from
//! `frameling.dock.v1`) and `choices.json` (`frameling.choices.v1`). It runs only when `shell.json` doesn't exist yet, so it never
//! overwrites anything the native app saved.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusty_leveldb::{DB, LdbIterator, Options};
use serde_json::{Map, Value};

use super::prefs::{Prefs, write_atomic};

pub const PREFS_KEY: &str = "frameling.prefs.v1";
pub const DOCK_KEY: &str = "frameling.dock.v1";
/// How floating windows look ("titled" or "compact"), which the Electron app keeps apart from its preferences.
pub const CHROME_KEY: &str = "frameling.dock.chrome";
pub const CHOICES_KEY: &str = "frameling.choices.v1";
pub const SHEETS_MET_KEY: &str = "frameling.choices.sheetsMet.v1";
pub use crate::app::quests::saved::QUESTS_KEY;
/// What the Electron app keeps its plugins' decisions under (what is on, what each was allowed).
pub const PLUGINS_KEY: &str = "frameling.plugins.v1";

/// The Electron app's data folder, if there is one to look in. `FRAMELING_ELECTRON_DIR` says where explicitly; without it, a run with
/// `FRAMELING_CONFIG_DIR` set (a harness or a test) never reaches for the real folder.
pub fn electron_data_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("FRAMELING_ELECTRON_DIR") {
        return Some(PathBuf::from(d));
    }
    if std::env::var_os("FRAMELING_CONFIG_DIR").is_some() {
        return None;
    }
    if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Frameling"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/Frameling"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(|x| PathBuf::from(x).join("Frameling")).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/Frameling")))
    }
}

/// How Chromium writes a key: `_`, the page's origin, a zero byte, then a byte for how the name is stored (0 UTF-16, 1 one byte per
/// letter), then the name.
fn parse_key(k: &[u8]) -> Option<(String, String)> {
    let rest = k.strip_prefix(b"_")?;
    let zero = rest.iter().position(|b| *b == 0)?;
    let origin = String::from_utf8_lossy(&rest[..zero]).into_owned();
    Some((origin, decode(&rest[zero + 1..])?))
}

/// A stored string: its first byte says whether the rest is UTF-16 (0) or one byte per letter (1, Latin-1).
fn decode(b: &[u8]) -> Option<String> {
    let (kind, data) = b.split_first()?;
    match kind {
        1 => Some(data.iter().map(|c| *c as char).collect()),
        0 if data.len() % 2 == 0 => Some(String::from_utf16_lossy(&data.chunks(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect::<Vec<_>>())),
        _ => None,
    }
}

/// Every `localStorage` entry in a LevelDB folder, by name. If the page ran from more than one place (the packaged app is `file://`,
/// a dev run is `http://localhost:...`), the packaged app's entries win.
pub fn read_local_storage(leveldb: &Path) -> Result<BTreeMap<String, String>, String> {
    let copy = std::env::temp_dir().join(format!("frameling-import-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)));
    std::fs::create_dir_all(&copy).map_err(|e| e.to_string())?;
    let out = read_copy(leveldb, &copy);
    let _ = std::fs::remove_dir_all(&copy);
    out
}

fn read_copy(leveldb: &Path, copy: &Path) -> Result<BTreeMap<String, String>, String> {
    for e in std::fs::read_dir(leveldb).map_err(|e| e.to_string())?.flatten() {
        // The lock belongs to whoever has the folder open; the copy needs none.
        if e.file_name() != "LOCK" && e.path().is_file() {
            std::fs::copy(e.path(), copy.join(e.file_name())).map_err(|e| e.to_string())?;
        }
    }
    let opts = Options { create_if_missing: false, ..Options::default() };
    let mut db = DB::open(copy, opts).map_err(|e| e.to_string())?;
    let mut it = db.new_iter().map_err(|e| e.to_string())?;
    let mut by_origin: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    while let Some((k, v)) = it.next() {
        if let (Some((origin, name)), Some(value)) = (parse_key(&k), decode(&v)) {
            by_origin.entry(origin).or_default().insert(name, value);
        }
    }
    let mut out = BTreeMap::new();
    // Other places first, the packaged app's last, so its entries replace theirs.
    let mut origins: Vec<_> = by_origin.keys().cloned().collect();
    origins.sort_by_key(|o| o.starts_with("file://"));
    for o in origins {
        out.extend(by_origin.remove(&o).unwrap_or_default());
    }
    Ok(out)
}

/// What the native app keeps, made from the Electron app's entries.
#[derive(Debug, Default, PartialEq)]
pub struct Carried {
    /// `shell.json`'s content.
    pub prefs: Option<Value>,
    /// `choices.json`'s content: `{ "choice.id": "answer" }`.
    pub choices: Option<String>,
    /// How many question sheets have been seen (the first carries the button that answers them all).
    pub sheets_met: Option<u32>,
    /// `quests.json`'s content: the quests finished, the badges earned and the one put down (`frameling.quests.v1`).
    pub quests: Option<String>,
}

/// Reads the entries the way the Electron app does, and repairs them the way it does (`migratePrefs`).
pub fn carry_over(ls: &BTreeMap<String, String>) -> Carried {
    let json = |k: &str| ls.get(k).and_then(|s| serde_json::from_str::<Value>(s).ok());
    let mut prefs = json(PREFS_KEY).filter(Value::is_object);
    let dock = json(DOCK_KEY).filter(Value::is_object);
    let chrome = json(CHROME_KEY).filter(Value::is_string);
    if prefs.is_none() && (dock.is_some() || chrome.is_some()) {
        prefs = Some(Value::Object(Map::new()));
    }
    let prefs = prefs.map(|mut p| {
        if let (Some(d), Some(o)) = (dock, p.as_object_mut()) {
            o.entry("dock").or_insert(d);
        }
        if let (Some(c), Some(o)) = (chrome, p.as_object_mut()) {
            o.entry("floatChrome").or_insert(c);
        }
        Prefs::from_json(&p).to_json()
    });
    let choices = json(CHOICES_KEY).and_then(|v| match v {
        Value::Object(m) => {
            let kept: Map<String, Value> = m.into_iter().filter(|(_, v)| v.is_string()).collect();
            (!kept.is_empty()).then(|| Value::Object(kept).to_string())
        }
        _ => None,
    });
    let sheets_met = ls.get(SHEETS_MET_KEY).and_then(|s| s.trim().parse::<u32>().ok());
    // Read the way the quests read it, so a damaged entry carries over as much as is good.
    let quests = crate::app::quests::saved::read_saved(ls.get(QUESTS_KEY).map(String::as_str)).map(|s| crate::app::quests::saved::saved_json(&crate::app::quests::saved::progress_from(Some(s))));
    Carried { prefs, choices, sheets_met, quests }
}

/// Reads `electron_dir` and writes what it finds into `config_dir`, leaving alone any file that is already there. Says whether the
/// preferences were carried over.
pub fn import_into(electron_dir: &Path, config_dir: &Path) -> bool {
    let leveldb = electron_dir.join("Local Storage").join("leveldb");
    if !leveldb.is_dir() {
        return false;
    }
    let ls = match read_local_storage(&leveldb) {
        Ok(ls) => ls,
        Err(e) => {
            log::warn!("couldn't read the Electron app's settings: {e}");
            return false;
        }
    };
    let c = carry_over(&ls);
    let put = |name: &str, bytes: Vec<u8>| {
        let path = config_dir.join(name);
        if !path.exists() {
            write_atomic(&path, &bytes);
        }
    };
    if let Some(ch) = &c.choices {
        put("choices.json", ch.clone().into_bytes());
    }
    if let Some(n) = c.sheets_met {
        put("sheets-met.txt", n.to_string().into_bytes());
    }
    if let Some(q) = &c.quests {
        put("quests.json", q.clone().into_bytes());
    }
    carry_plugins(electron_dir, config_dir, Some(&ls));
    match &c.prefs {
        Some(p) => {
            put("shell.json", serde_json::to_vec_pretty(p).unwrap_or_default());
            true
        }
        None => false,
    }
}

/// The first start: with no settings file of its own yet, the native app takes the Electron app's. Returns the preferences it made.
pub fn first_run() -> Option<Prefs> {
    let config = super::prefs::config_dir()?;
    if config.join("shell.json").exists() {
        carry_quests(&config);
        carry_plugins_once(&config);
        return None;
    }
    let from = electron_data_dir()?;
    import_into(&from, &config).then(|| super::prefs::load())
}

/// A person who started the native app before it kept quests still has their quests in the Electron app: carry them over once. Whether or not
/// there were any, `quests.json` is there afterwards, so the Electron app's storage is not read again at every start.
fn carry_quests(config: &Path) {
    let file = config.join("quests.json");
    if file.exists() {
        return;
    }
    let Some(from) = electron_data_dir() else { return };
    let leveldb = from.join("Local Storage").join("leveldb");
    if !leveldb.is_dir() {
        return;
    }
    let found = read_local_storage(&leveldb).ok().and_then(|ls| carry_over(&ls).quests);
    let empty = crate::app::quests::saved::saved_json(&Default::default());
    write_atomic(&file, found.unwrap_or(empty).as_bytes());
}

/// The plugins the Electron app installed come over once, with what was allowed to each, so they are there on the first start. They are
/// copied (the Electron app keeps its own), and an `electron-plugins.txt` in the folder says it was done, so a plugin taken away here
/// does not come back at the next start. Nothing is copied over a plugin that is already here. Gives how many plugins came over.
pub fn carry_plugins(electron_dir: &Path, config_dir: &Path, ls: Option<&BTreeMap<String, String>>) -> usize {
    let dir = config_dir.join("plugins");
    let marker = dir.join("electron-plugins.txt");
    if marker.exists() {
        return 0;
    }
    let from = electron_dir.join("library").join("plugins");
    let mut ids: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&from) {
        let _ = std::fs::create_dir_all(&dir);
        for e in rd.flatten() {
            let p = e.path();
            if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")) {
                continue;
            }
            // Read the way the plugins page reads it, so a damaged file is left where it is.
            let Ok(bytes) = std::fs::read(&p) else { continue };
            let Ok(pkg) = fl_plugins::manifest::read_plugin_zip(&bytes) else { continue };
            let to = dir.join(format!("{}.zip", pkg.manifest.id));
            if !to.exists() {
                write_atomic(&to, &bytes);
            }
            ids.push(pkg.manifest.id.clone());
        }
    }
    if !ids.is_empty() {
        let own;
        let ls = match ls {
            Some(l) => Some(l),
            None => {
                own = read_local_storage(&electron_dir.join("Local Storage").join("leveldb")).ok();
                own.as_ref()
            }
        };
        let saved = dir.join("plugins.json");
        if let (false, Some(raw)) = (saved.exists(), ls.and_then(|l| l.get(PLUGINS_KEY))) {
            if let Some(text) = fl_plugins::manager::carry_saved(raw, &ids) {
                write_atomic(&saved, text.as_bytes());
            }
        }
    }
    let _ = std::fs::create_dir_all(&dir);
    write_atomic(&marker, b"The plugins the Electron Frameling had were copied here once.\n");
    ids.len()
}

/// A person who started the native app before it carried plugins over still has them in the Electron app: bring them over, once.
fn carry_plugins_once(config: &Path) {
    if let Some(from) = electron_data_dir() {
        if from.is_dir() {
            carry_plugins(&from, config, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/electron-userdata")
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fl-import-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn keys_and_values_are_read_the_way_chromium_writes_them() {
        assert_eq!(parse_key(b"_file://\0\x01frameling.prefs.v1"), Some(("file://".into(), "frameling.prefs.v1".into())));
        assert_eq!(parse_key(b"META:file://"), None);
        assert_eq!(decode(b"\x01{\"a\":1}").as_deref(), Some("{\"a\":1}"));
        // Latin-1: one byte per letter, so 0xe9 is an e with an acute accent.
        assert_eq!(decode(b"\x01caf\xe9").as_deref(), Some("café"));
        let utf16: Vec<u8> = std::iter::once(0u8).chain("Café ☕".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode(&utf16).as_deref(), Some("Café ☕"));
        assert_eq!(decode(b""), None);
        assert_eq!(decode(b"\x00\x41"), None);
    }

    #[test]
    fn a_damaged_prefs_entry_comes_out_as_good_preferences_and_choices_keep_only_answers() {
        let mut ls = BTreeMap::new();
        ls.insert(PREFS_KEY.to_string(), r#"{"theme":"purple","look":"crisp","uiScale":99}"#.to_string());
        ls.insert(CHOICES_KEY.to_string(), r#"{"a.b":"yes","c.d":3}"#.to_string());
        ls.insert(SHEETS_MET_KEY.to_string(), "4".to_string());
        let c = carry_over(&ls);
        let p = c.prefs.unwrap();
        assert_eq!(p["look"], "crisp");
        assert_eq!(p["theme"], "system");
        assert!(p["uiScale"].as_f64().unwrap() <= 2.0);
        assert_eq!(c.choices.as_deref(), Some(r#"{"a.b":"yes"}"#));
        assert_eq!(c.sheets_met, Some(4));
        assert_eq!(carry_over(&BTreeMap::new()), Carried::default());
    }

    #[test]
    fn a_persons_quest_progress_comes_over_as_the_electron_app_kept_it() {
        let mut ls = BTreeMap::new();
        ls.insert(QUESTS_KEY.to_string(), r#"{"v":1,"completed":["first-animation",4,"tiles"],"badges":["flipbooker"],"paused":{"id":"bouncing-ball","step":2}}"#.to_string());
        let q: Value = serde_json::from_str(&carry_over(&ls).quests.unwrap()).unwrap();
        assert_eq!(q["completed"], serde_json::json!(["first-animation", "tiles"]));
        assert_eq!(q["badges"], serde_json::json!(["flipbooker"]));
        assert_eq!(q["paused"], serde_json::json!({"id": "bouncing-ball", "step": 2}));
        assert_eq!(q["v"], 1);
        // Nothing kept, nothing carried.
        ls.remove(QUESTS_KEY);
        assert_eq!(carry_over(&ls).quests, None);
        // The file the native app reads is the same one it writes.
        let saved = crate::app::quests::saved::read_saved(Some(&q.to_string())).unwrap();
        assert_eq!(saved.completed, ["first-animation", "tiles"]);
        assert_eq!(saved.paused.unwrap().step, 2);
    }

    #[test]
    fn the_dock_layout_is_taken_from_its_own_entry() {
        let mut ls = BTreeMap::new();
        ls.insert(DOCK_KEY.to_string(), r#"{"left":["tools"]}"#.to_string());
        let p = carry_over(&ls).prefs.unwrap();
        assert_eq!(p["dock"]["left"][0], "tools");
    }

    #[test]
    fn the_real_electron_apps_storage_is_read_and_carried_into_the_native_files() {
        let config = temp("config");
        assert!(import_into(&fixture(), &config));
        let shell: Value = serde_json::from_slice(&std::fs::read(config.join("shell.json")).unwrap()).unwrap();
        assert_eq!(shell["look"], "crisp");
        assert_eq!(shell["theme"], "dark");
        assert_eq!(shell["darkTheme"], "midnight-sketchbook");
        assert_eq!(shell["customThemes"][0]["name"], "Café ☕");
        assert_eq!(shell["keymapSet"], "pixel");
        assert_eq!(shell["look"], "crisp");
        assert_eq!(shell["dock"]["right"][1], "layers");
        let choices: Value = serde_json::from_slice(&std::fs::read(config.join("choices.json")).unwrap()).unwrap();
        assert_eq!(choices["canvas.wheel"], "scroll");
        assert_eq!(std::fs::read_to_string(config.join("sheets-met.txt")).unwrap(), "2");
        // A second start finds its own file and leaves it be.
        std::fs::write(config.join("shell.json"), "{}").unwrap();
        assert!(import_into(&fixture(), &config));
        assert_eq!(std::fs::read_to_string(config.join("shell.json")).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(&config);
    }

    #[test]
    fn the_plugins_the_electron_app_installed_come_over_once_with_what_was_allowed_to_them() {
        let electron = temp("el-plugins");
        let config = temp("native-plugins");
        let lib = electron.join("library").join("plugins");
        std::fs::create_dir_all(&lib).unwrap();
        let files = vec![("manifest.json".to_string(), br#"{"id":"hello-plugin","name":"Hello","apiVersion":2,"permissions":["document.read"],"main":"main.js"}"#.to_vec()), ("main.js".to_string(), b"frameling.notify('hi');".to_vec())];
        std::fs::write(lib.join("hello-plugin.zip"), fl_plugins::manifest::pack_plugin(&fl_plugins::manifest::read_plugin_files(files).unwrap())).unwrap();
        std::fs::write(lib.join("broken.zip"), b"not a zip").unwrap();
        let mut ls = BTreeMap::new();
        ls.insert(PLUGINS_KEY.to_string(), r#"{"hello-plugin":{"enabled":true,"permissions":["document.read"],"network":[],"version":"1.0.0"},"gone":{"enabled":true,"permissions":[],"network":[]}}"#.to_string());
        assert_eq!(carry_plugins(&electron, &config, Some(&ls)), 1);
        assert!(config.join("plugins/hello-plugin.zip").exists());
        assert!(!config.join("plugins/broken.zip").exists());
        let saved: Value = serde_json::from_slice(&std::fs::read(config.join("plugins/plugins.json")).unwrap()).unwrap();
        assert_eq!(saved["hello-plugin"]["enabled"], true);
        assert_eq!(saved["hello-plugin"]["permissions"][0], "document.read");
        assert!(saved.get("gone").is_none());
        // Done once: a plugin taken away here stays away.
        std::fs::remove_file(config.join("plugins/hello-plugin.zip")).unwrap();
        assert_eq!(carry_plugins(&electron, &config, Some(&ls)), 0);
        assert!(!config.join("plugins/hello-plugin.zip").exists());
        let _ = std::fs::remove_dir_all(&electron);
        let _ = std::fs::remove_dir_all(&config);
    }

    #[test]
    fn no_electron_folder_means_nothing_to_carry() {
        let config = temp("none");
        assert!(!import_into(&config.join("nothing-here"), &config));
        assert!(!config.join("shell.json").exists());
        let _ = std::fs::remove_dir_all(&config);
    }
}

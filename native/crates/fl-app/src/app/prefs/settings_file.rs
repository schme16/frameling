//! Your settings, backed up and restored (`src/ui/settingsFile.ts`). A backup is one small JSON file in the same envelope the Electron
//! app writes (`{ app, kind, version, savedAt, items }`), so a file made by either app opens in the other. `items` maps the Electron app's
//! storage names to their text: the preferences (`frameling.prefs.v1`), the dock layout (`frameling.dock.v1`), the remembered answers
//! (`frameling.choices.v1`), the quests (`frameling.quests.v1`), how many question sheets have been seen, the pen settings
//! (`frameling.pen.v1`, `pen.json` here) and what each plugin was allowed (`frameling.plugins.v1`, `plugins/plugins.json` here). Anything
//! else in a file from the Electron app is left where it is.
//!
//! The choosing of a file, the questions and the restart are the app's (`frame`); the rest is plain functions over text.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::app::shell::electron_import::{carry_over, CHOICES_KEY, CHROME_KEY, DOCK_KEY, PLUGINS_KEY, PREFS_KEY, QUESTS_KEY, SHEETS_MET_KEY};
use crate::app::shell::prefs::{write_atomic, Prefs};

pub const APP: &str = "frameling";
pub const KIND: &str = "settings";
pub const VERSION: u64 = 1;
const PREFIX: &str = "frameling.";
/// What the Electron app keeps the pen settings under.
pub const PEN_KEY: &str = "frameling.pen.v1";

/// What a person asked for on the General page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Backup,
    Restore,
}

static ASKED: Mutex<Option<Ask>> = Mutex::new(None);
static PICKED: Mutex<Option<Result<Picked, String>>> = Mutex::new(None);
static SAVED: Mutex<Option<Result<usize, String>>> = Mutex::new(None);
static GO: Mutex<Option<Picked>> = Mutex::new(None);

pub fn ask(a: Ask) {
    *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(a);
}

/// A settings file that was read and is good to restore.
#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    pub items: BTreeMap<String, String>,
    pub saved_at: Option<String>,
}

/// Everything the native app has kept, as the Electron app's storage entries.
pub fn collect(config: Option<&Path>, prefs: &Prefs) -> BTreeMap<String, String> {
    let mut items = BTreeMap::new();
    let mut p = prefs.to_json();
    if let Some(o) = p.as_object_mut() {
        if let Some(dock) = o.remove("dock") {
            items.insert(DOCK_KEY.to_string(), dock.to_string());
        }
    }
    items.insert(CHROME_KEY.to_string(), json!(prefs.float_chrome.id()).to_string());
    items.insert(PREFS_KEY.to_string(), p.to_string());
    if let Some(dir) = config {
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok().filter(|s| !s.trim().is_empty());
        if let Some(c) = read("choices.json") {
            items.insert(CHOICES_KEY.to_string(), c);
        }
        if let Some(q) = read("quests.json") {
            items.insert(QUESTS_KEY.to_string(), q);
        }
        if let Some(n) = read("sheets-met.txt") {
            items.insert(SHEETS_MET_KEY.to_string(), n.trim().to_string());
        }
        if let Some(pen) = read("pen.json") {
            items.insert(PEN_KEY.to_string(), pen);
        }
        if let Some(plugins) = read("plugins/plugins.json") {
            items.insert(PLUGINS_KEY.to_string(), plugins);
        }
    }
    items
}

/// The file's text for a set of items.
pub fn file_text(items: &BTreeMap<String, String>, saved_at: &str) -> String {
    serde_json::to_string_pretty(&json!({ "app": APP, "kind": KIND, "version": VERSION, "savedAt": saved_at, "items": items })).unwrap_or_default()
}

/// How many settings a file holds, or why it is not one (the same words as today's).
pub fn read(raw: &Value) -> Result<Picked, String> {
    let (Some(app), Some(kind)) = (raw.get("app").and_then(Value::as_str), raw.get("kind").and_then(Value::as_str)) else {
        return Err("That isn't a Frameling settings file.".into());
    };
    if app != APP || kind != KIND {
        return Err("That isn't a Frameling settings file.".into());
    }
    match raw.get("version").and_then(Value::as_f64) {
        Some(v) if v <= VERSION as f64 => {}
        _ => return Err("That file was saved by a newer Frameling than this one.".into()),
    }
    let Some(items) = raw.get("items").and_then(Value::as_object) else {
        return Err("That settings file looks damaged.".into());
    };
    let clean: BTreeMap<String, String> = items.iter().filter(|(k, _)| k.starts_with(PREFIX)).filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect();
    if clean.is_empty() {
        return Err("That settings file has nothing in it.".into());
    }
    Ok(Picked { items: clean, saved_at: raw.get("savedAt").and_then(Value::as_str).map(str::to_string) })
}

fn settings_word(n: usize) -> String {
    if n == 1 { "1 setting".into() } else { format!("{n} settings") }
}

/// "12 Nov 2026" for a backup's save time, or "an earlier day" when the file has no readable one.
pub fn backup_day(saved_at: Option<&str>) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let parts = saved_at.and_then(|s| s.get(..10)).map(|d| d.split('-').filter_map(|p| p.parse::<u32>().ok()).collect::<Vec<_>>());
    match parts.as_deref() {
        Some([y, m, d]) if (1..=12).contains(m) && (1..=31).contains(d) => format!("{d} {} {y}", MONTHS[*m as usize - 1]),
        _ => "an earlier day".into(),
    }
}

/// The question Restore asks before it replaces anything.
pub fn restore_question(p: &Picked) -> String {
    format!("Restore the backup from {}? It replaces everything you have set now with its {}, and Frameling starts again.", backup_day(p.saved_at.as_deref()), settings_word(p.items.len()))
}

pub fn backed_up_message(count: usize) -> String {
    format!("Backup saved: {}.", settings_word(count))
}

/// Puts a backup in place: the files the native app keeps are written from it, and any it has no entry for are taken away, so what the
/// file holds is all that is left (as today's does). Gives the preferences it made.
pub fn restore(p: &Picked, config: &Path) -> Prefs {
    let c = carry_over(&p.items);
    let put = |name: &str, bytes: Option<Vec<u8>>| {
        let path = config.join(name);
        match bytes {
            Some(b) => write_atomic(&path, &b),
            None => {
                let _ = std::fs::remove_file(&path);
            }
        }
    };
    let prefs = c.prefs.as_ref().map(Prefs::from_json).unwrap_or_default();
    put("shell.json", Some(serde_json::to_vec_pretty(&prefs.to_json()).unwrap_or_default()));
    put("choices.json", c.choices.clone().map(String::into_bytes));
    put("quests.json", c.quests.clone().map(String::into_bytes));
    put("sheets-met.txt", c.sheets_met.map(|n| n.to_string().into_bytes()));
    // The pen settings go back as the pen page keeps them (read as forgivingly as it reads its own file), and what each plugin was allowed
    // goes back for the plugins that are installed here: a decision about a plugin that is not here is left out.
    let pen = p.items.get(PEN_KEY).and_then(|t| serde_json::from_str::<Value>(t).ok()).map(|v| serde_json::to_vec_pretty(&fl_pen::settings::PenSettings::clean(&v).to_json()).unwrap_or_default());
    put("pen.json", pen);
    let installed: Vec<String> = std::fs::read_dir(config.join("plugins")).into_iter().flatten().flatten().filter_map(|e| e.path().file_stem().filter(|_| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("zip"))).map(|n| n.to_string_lossy().into_owned())).collect();
    put("plugins/plugins.json", p.items.get(PLUGINS_KEY).and_then(|raw| fl_plugins::manager::carry_saved(raw, &installed)).map(String::into_bytes));
    prefs
}

fn stamp() -> String {
    crate::app::files::saver::iso_now()
}

fn file_name() -> String {
    format!("frameling-settings-{}.json", stamp().get(..10).unwrap_or("backup"))
}

/// Every frame: a button asked for a file dialog, one finished, or a restore was agreed to. Dialogs run on a thread of their own.
pub fn frame(shell: &mut crate::app::shell::Shell, ctx: &egui::Context) {
    use crate::app::ask::{Action, Kind, ToastOpts};
    let asked = ASKED.lock().unwrap_or_else(|e| e.into_inner()).take();
    let config = crate::app::shell::prefs::config_dir();
    match asked {
        Some(Ask::Backup) => {
            let items = collect(config.as_deref(), &shell.prefs);
            let text = file_text(&items, &stamp());
            let (n, wake) = (items.len(), ctx.clone());
            std::thread::spawn(move || {
                let r = match crate::app::files::picker::Picker::new().set_title("Backup your settings").set_file_name(file_name()).add_filter("Frameling settings", &["json"]).save_file() {
                    Some(path) => std::fs::write(path, text).map(|_| n).map_err(|e| e.to_string()),
                    None => Err(String::new()),
                };
                *SAVED.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                wake.request_repaint();
            });
        }
        Some(Ask::Restore) => {
            let wake = ctx.clone();
            std::thread::spawn(move || {
                let r = match crate::app::files::picker::Picker::new().set_title("Restore your settings").add_filter("Frameling settings", &["json"]).pick_file() {
                    Some(path) => match std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
                        Some(v) => read(&v),
                        None => Err("That file could not be read.".into()),
                    },
                    None => Err(String::new()),
                };
                *PICKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                wake.request_repaint();
            });
        }
        None => {}
    }
    if let Some(r) = SAVED.lock().unwrap_or_else(|e| e.into_inner()).take() {
        match r {
            Ok(n) => shell.asks.toast(&backed_up_message(n), ToastOpts { kind: Some(Kind::Success), ..Default::default() }),
            Err(e) if e.is_empty() => 0,
            Err(_) => shell.asks.toast("That backup could not be saved.", ToastOpts { kind: Some(Kind::Error), ..Default::default() }),
        };
    }
    if let Some(r) = PICKED.lock().unwrap_or_else(|e| e.into_inner()).take() {
        match r {
            Ok(p) => {
                let q = restore_question(&p);
                let opts = ToastOpts {
                    kind: Some(Kind::Warn),
                    duration_ms: Some(0),
                    quill: Some(None),
                    action: Some(Action::new("Restore", move || *GO.lock().unwrap_or_else(|e| e.into_inner()) = Some(p.clone()))),
                    decline: Some(Action::new("Cancel", || {})),
                    ..Default::default()
                };
                shell.asks.toast(&q, opts);
            }
            Err(e) if e.is_empty() => {}
            Err(why) => {
                shell.asks.toast(&why, ToastOpts { kind: Some(Kind::Error), ..Default::default() });
            }
        }
    }
    if let Some(p) = GO.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let Some(dir) = config else {
            shell.asks.toast("That backup could not be restored.", ToastOpts { kind: Some(Kind::Error), ..Default::default() });
            return;
        };
        let prefs = restore(&p, &dir);
        // What is held now is what the file made, so quitting does not write the old settings back over it.
        shell.prefs = prefs;
        shell.prefs_changed();
        shell.asks.toast(&format!("Restored the backup from {}. Frameling is starting again.", backup_day(p.saved_at.as_deref())), ToastOpts { kind: Some(Kind::Success), duration_ms: Some(2400), ..Default::default() });
        crate::app::perf::report::RESTART.store(true, std::sync::atomic::Ordering::SeqCst);
        shell.request("file.quit");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("frameling-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_backup_reads_back_as_it_was_made() {
        let dir = temp("round");
        std::fs::write(dir.join("choices.json"), r#"{"canvas.wheel":"scroll"}"#).unwrap();
        let mut p = Prefs::default();
        p.units = "mm".into();
        p.dock = Some(json!({ "workspaceId": "draw" }));
        let items = collect(Some(&dir), &p);
        assert!(items.contains_key(PREFS_KEY) && items.contains_key(DOCK_KEY) && items.contains_key(CHOICES_KEY));
        let text = file_text(&items, "2026-12-03T01:02:03.000Z");
        let back = read(&serde_json::from_str(&text).unwrap()).unwrap();
        assert_eq!(back.items, items);
        assert_eq!(back.saved_at.as_deref(), Some("2026-12-03T01:02:03.000Z"));
        let prefs = restore(&back, &dir);
        assert_eq!(prefs.units, "mm");
        assert_eq!(prefs.dock, Some(json!({ "workspaceId": "draw" })));
        assert_eq!(std::fs::read_to_string(dir.join("choices.json")).unwrap(), r#"{"canvas.wheel":"scroll"}"#);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_pen_settings_and_plugin_decisions_are_backed_up_and_come_back() {
        let dir = temp("pen");
        let from = temp("pen-from");
        std::fs::create_dir_all(from.join("plugins")).unwrap();
        std::fs::write(from.join("plugins/hello.zip"), b"zip").unwrap();
        std::fs::write(from.join("pen.json"), r#"{"tilt":0.5,"curve":[0.2,0.8]}"#).unwrap();
        std::fs::write(from.join("plugins/plugins.json"), r#"{"hello":{"enabled":true,"permissions":["document.read"],"network":[],"version":"1.0.0"},"gone":{"enabled":true,"permissions":[],"network":[],"version":"1"}}"#).unwrap();
        let items = collect(Some(&from), &Prefs::default());
        assert!(items.contains_key(PEN_KEY) && items.contains_key(PLUGINS_KEY));
        // Restored where the plugin is installed: the pen file is there, the decision for the plugin that is here, and not the one that is not.
        std::fs::create_dir_all(dir.join("plugins")).unwrap();
        std::fs::write(dir.join("plugins/hello.zip"), b"zip").unwrap();
        restore(&Picked { items: items.clone(), saved_at: None }, &dir);
        assert!(dir.join("pen.json").exists());
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("plugins/plugins.json")).unwrap()).unwrap();
        assert!(saved.get("hello").is_some() && saved.get("gone").is_none());
        // A backup without them takes them away.
        let mut bare = items;
        bare.remove(PEN_KEY);
        bare.remove(PLUGINS_KEY);
        restore(&Picked { items: bare, saved_at: None }, &dir);
        assert!(!dir.join("pen.json").exists() && !dir.join("plugins/plugins.json").exists());
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(from);
    }

    #[test]
    fn a_restore_takes_away_what_the_backup_does_not_have() {
        let dir = temp("gone");
        std::fs::write(dir.join("choices.json"), r#"{"a":"b"}"#).unwrap();
        std::fs::write(dir.join("sheets-met.txt"), "3").unwrap();
        let mut items = BTreeMap::new();
        items.insert(PREFS_KEY.to_string(), "{}".to_string());
        restore(&Picked { items, saved_at: None }, &dir);
        assert!(!dir.join("choices.json").exists() && !dir.join("sheets-met.txt").exists());
        assert!(dir.join("shell.json").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn files_that_are_not_settings_are_turned_away_kindly() {
        assert_eq!(read(&json!({ "hello": 1 })).unwrap_err(), "That isn't a Frameling settings file.");
        assert_eq!(read(&json!({ "app": "frameling", "kind": "settings", "version": 9, "items": {} })).unwrap_err(), "That file was saved by a newer Frameling than this one.");
        assert_eq!(read(&json!({ "app": "frameling", "kind": "settings", "version": 1 })).unwrap_err(), "That settings file looks damaged.");
        assert_eq!(read(&json!({ "app": "frameling", "kind": "settings", "version": 1, "items": { "other": "x", "frameling.n": 4 } })).unwrap_err(), "That settings file has nothing in it.");
        assert!(read(&json!({ "app": "frameling", "kind": "settings", "version": 1, "items": { "frameling.prefs.v1": "{}" } })).is_ok());
    }

    #[test]
    fn the_words_match_todays() {
        assert_eq!(backup_day(Some("2026-11-12T03:04:05.000Z")), "12 Nov 2026");
        assert_eq!(backup_day(None), "an earlier day");
        assert_eq!(backup_day(Some("nonsense")), "an earlier day");
        assert_eq!(backed_up_message(1), "Backup saved: 1 setting.");
        assert_eq!(backed_up_message(4), "Backup saved: 4 settings.");
        let p = Picked { items: [("frameling.prefs.v1".to_string(), "{}".to_string())].into(), saved_at: Some("2026-11-12T00:00:00.000Z".into()) };
        assert_eq!(restore_question(&p), "Restore the backup from 12 Nov 2026? It replaces everything you have set now with its 1 setting, and Frameling starts again.");
    }
}

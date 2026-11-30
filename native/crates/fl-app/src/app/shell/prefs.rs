//! What the shell remembers between runs, in the same fields the Electron app's preferences use (`theme`, `darkTheme`,
//! `lightTheme`, `look`, `keymapSet`, `keymap`), plus the recent commands the palette lists. One small JSON file, written
//! to a temporary name and renamed so a crash never leaves half a file.

use std::collections::BTreeMap;
use std::path::PathBuf;

use fl_doc::keys::Overrides;
use fl_doc::keymap_sets::{DEFAULT_KEYMAP_SET, is_keymap_set};
use serde_json::{Value, json};

use super::theme::{Look, Mode};

/// The mode: follow the computer, or always dark, or always light (`prefs.theme`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModePref {
    System,
    Dark,
    Light,
}

#[derive(Clone, Debug)]
pub struct Prefs {
    pub theme: ModePref,
    pub dark_theme: String,
    pub light_theme: String,
    pub look: Look,
    pub keymap_set: String,
    pub keymap: Overrides,
    pub recent: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs { theme: ModePref::System, dark_theme: "midnight-sketchbook".into(), light_theme: "paper-and-honey".into(), look: Look::Cosy, keymap_set: DEFAULT_KEYMAP_SET.into(), keymap: BTreeMap::new(), recent: Vec::new() }
    }
}

impl Prefs {
    pub fn from_json(v: &Value) -> Prefs {
        let d = Prefs::default();
        let s = |k: &str, fallback: &str| v[k].as_str().unwrap_or(fallback).to_string();
        let mut keymap = BTreeMap::new();
        if let Some(o) = v["keymap"].as_object() {
            for (id, keys) in o {
                if let Some(a) = keys.as_array() {
                    keymap.insert(id.clone(), a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect());
                }
            }
        }
        Prefs {
            theme: match v["theme"].as_str() {
                Some("dark") => ModePref::Dark,
                Some("light") => ModePref::Light,
                _ => d.theme,
            },
            dark_theme: s("darkTheme", &d.dark_theme),
            light_theme: s("lightTheme", &d.light_theme),
            look: if v["look"] == "crisp" { Look::Crisp } else { Look::Cosy },
            keymap_set: v["keymapSet"].as_str().filter(|k| is_keymap_set(k)).unwrap_or(DEFAULT_KEYMAP_SET).to_string(),
            keymap,
            recent: v["recentCommands"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).take(8).collect()).unwrap_or_default(),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "theme": match self.theme { ModePref::System => "system", ModePref::Dark => "dark", ModePref::Light => "light" },
            "darkTheme": self.dark_theme,
            "lightTheme": self.light_theme,
            "look": self.look.name(),
            "keymapSet": self.keymap_set,
            "keymap": self.keymap,
            "recentCommands": self.recent,
        })
    }

    /// The mode in use: the pick, or the computer's when it is left on System.
    pub fn mode(&self, system: Option<Mode>) -> Mode {
        match self.theme {
            ModePref::Dark => Mode::Dark,
            ModePref::Light => Mode::Light,
            ModePref::System => system.unwrap_or(Mode::Dark),
        }
    }

    /// The last few commands, newest first, for the palette's Recent list.
    pub fn note_recent(&mut self, id: &str) {
        self.recent.retain(|x| x != id);
        self.recent.insert(0, id.to_string());
        self.recent.truncate(8);
    }
}

/// Where the file lives: `FRAMELING_CONFIG_DIR` if set (the screenshot harness uses it), else the platform's config folder.
pub fn config_path() -> Option<PathBuf> {
    let dir = std::env::var_os("FRAMELING_CONFIG_DIR").map(PathBuf::from).or_else(|| {
        if cfg!(target_os = "windows") {
            std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("frameling"))
        } else if cfg!(target_os = "macos") {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/frameling"))
        } else {
            std::env::var_os("XDG_CONFIG_HOME").map(|x| PathBuf::from(x).join("frameling")).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/frameling")))
        }
    })?;
    Some(dir.join("shell.json"))
}

pub fn load() -> Prefs {
    config_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str::<Value>(&s).ok()).map(|v| Prefs::from_json(&v)).unwrap_or_default()
}

pub fn save(p: &Prefs) {
    let Some(path) = config_path() else { return };
    let Some(dir) = path.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(&p.to_json()).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

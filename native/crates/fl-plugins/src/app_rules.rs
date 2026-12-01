//! What a script or plugin with the `app` power may press and choose (`src/plugins/appRules.ts`). Pure, so the rules can be tested on their own.

use serde_json::{json, Map, Value};

use crate::js::{fin, is_colour8, num};

/// The parts of the app a script cannot press, because pressing them reaches outside the drawing: files and exports, restarting or updating
/// Frameling, accounts and live shows, reports, other windows, the app's own settings and shortcut sets, Undo and Redo (a run is one Undo
/// step, and taken back whole), other plugins and other scripts. Each entry is an id, or a prefix ending in a dot.
pub const NOT_FOR_SCRIPTS: &[&str] = &[
    "file.", "app.", "plugins.", "plugin.", "script.", "scripts.", "audience.", "stream", "twitch.", "votes.", "guess.", "promptjar.", "dares.", "review.", "popout.", "beta.", "update.", "settings.", "help.",
    "perf.", "keys.", "features.",
    // Turning Stream-safe off would show what it hides, and a script has no business doing that.
    "view.streamSafe",
    // The remote door's own switch, key and log.
    "remote.", "quests.", "pixel.new", "view.preferences", "view.commandPalette",
    // A run is one step in Undo and is taken back whole if it fails.
    "edit.undo", "edit.redo", "history.", "golive.", "capture.", "timelapse.",
];

/// True when a script may press the command with this id.
pub fn is_runnable(id: &str) -> bool {
    // ^[A-Za-z0-9][A-Za-z0-9._:-]{0,79}$
    let b = id.as_bytes();
    if b.is_empty() || b.len() > 80 || !b[0].is_ascii_alphanumeric() || !b.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b':' | b'-')) {
        return false;
    }
    !NOT_FOR_SCRIPTS.iter().any(|p| if p.ends_with('.') { id.starts_with(p) } else { id == *p || id.starts_with(p) })
}

/// What a script may choose for the commands to act on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppSet {
    pub frame: Option<f64>,
    pub layer_id: Option<String>,
    pub selection: Option<Vec<String>>,
    pub color: Option<String>,
    /// `Some(None)` is "no fill".
    pub fill_color: Option<Option<String>>,
}

impl AppSet {
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        if let Some(f) = self.frame {
            o.insert("frame".into(), num(f));
        }
        if let Some(l) = &self.layer_id {
            o.insert("layerId".into(), json!(l));
        }
        if let Some(s) = &self.selection {
            o.insert("selection".into(), json!(s));
        }
        if let Some(c) = &self.color {
            o.insert("color".into(), json!(c));
        }
        if let Some(c) = &self.fill_color {
            o.insert("fillColor".into(), json!(c));
        }
        Value::Object(o)
    }
}

const MAX_SELECTION: usize = 5000;

/// Keeps the fields we know, and only when they are the right kind of thing. Fails in plain words for one that is not.
pub fn clean_app_set(raw: &Map<String, Value>) -> Result<AppSet, String> {
    let mut out = AppSet::default();
    if let Some(f) = raw.get("frame") {
        match f.as_f64() {
            Some(x) if x.is_finite() && x >= 0.0 => out.frame = Some(crate::js::round(x)),
            _ => return Err("frame must be a number from 0 up.".into()),
        }
    }
    if let Some(l) = raw.get("layerId") {
        match l.as_str() {
            Some(s) if !s.is_empty() && crate::js::len16(s) <= 80 => out.layer_id = Some(s.to_string()),
            _ => return Err("layerId must be the id of a layer.".into()),
        }
    }
    if let Some(s) = raw.get("selection") {
        let ok = s.as_array().filter(|a| a.len() <= MAX_SELECTION).and_then(|a| a.iter().map(|x| x.as_str().filter(|s| !s.is_empty() && crate::js::len16(s) <= 80)).collect::<Option<Vec<&str>>>());
        let Some(ids) = ok else { return Err(format!("selection must be a list of shape ids (up to {MAX_SELECTION}).")) };
        let mut seen: Vec<String> = Vec::new();
        for i in ids {
            if !seen.iter().any(|x| x == i) {
                seen.push(i.to_string());
            }
        }
        out.selection = Some(seen);
    }
    if let Some(c) = raw.get("color") {
        match c.as_str() {
            Some(s) if is_colour8(s) => out.color = Some(s.to_string()),
            _ => return Err("color must be a colour like \"#ffcc00\".".into()),
        }
    }
    if let Some(c) = raw.get("fillColor") {
        match c {
            Value::Null => out.fill_color = Some(None),
            Value::String(s) if is_colour8(s) => out.fill_color = Some(Some(s.clone())),
            _ => return Err("fillColor must be a colour like \"#ffcc00\", or null for no fill.".into()),
        }
    }
    let _ = fin;
    Ok(out)
}

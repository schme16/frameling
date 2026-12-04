//! The remote door's rules (`src/remotedoor/rules.ts`, `src/plugins/appRules.ts`), pure so each is held to today's on its own: what a request
//! may say, what it may press, when the app is too busy to be driven, and the summary a caller gets of the open drawing.

use fl_doc::jv::{f, has, list, s};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::sync::OnceLock;

/// The most steps one run may have. A run is one Undo step, so this also bounds what one Undo takes back.
pub const MAX_STEPS: usize = 200;
pub const LABEL_MAX: usize = 60;
/// The longest a script from outside may be (the Scripts panel's own limit).
pub const MAX_CODE: usize = 100_000;
/// How long a caller is told to wait before asking again.
pub const RETRY_MS: u64 = 1000;

fn is_odd(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// One short line with nothing odd in it, or "" for none (`cleanLabel`).
pub fn clean_label(v: &Value, max: usize) -> String {
    let Some(t) = v.as_str() else { return String::new() };
    let odd_gone: String = t.chars().map(|c| if is_odd(c) { ' ' } else { c }).collect();
    let mut out = String::new();
    let mut gap = false;
    for c in odd_gone.chars() {
        if is_js_space(c) {
            gap = true;
        } else {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        }
    }
    out.chars().take(max).collect::<String>().trim_end_matches(is_js_space).to_string()
}

fn name_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,79}$").unwrap())
}

/// What a script or the door may not press, because pressing it reaches outside the drawing (`NOT_FOR_SCRIPTS`). Each entry is an id, or a
/// prefix ending in a dot.
pub const NOT_FOR_SCRIPTS: [&str; 34] = [
    "file.", "app.", "plugins.", "plugin.", "script.", "scripts.", "audience.", "stream", "twitch.", "votes.", "guess.", "promptjar.", "dares.", "review.", "popout.", "beta.", "update.", "settings.", "help.", "perf.", "keys.",
    "features.", "view.streamSafe", "remote.", "quests.", "pixel.new", "view.preferences", "view.commandPalette", "edit.undo", "edit.redo", "history.", "golive.", "capture.", "timelapse.",
];

pub fn is_runnable(id: &str) -> bool {
    if !name_re().is_match(id) {
        return false;
    }
    !NOT_FOR_SCRIPTS.iter().any(|p| id.starts_with(p))
}

fn is_colour(v: &Value) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    v.as_str().is_some_and(|t| R.get_or_init(|| Regex::new(r"(?i)^#[0-9a-f]{6}([0-9a-f]{2})?$").unwrap()).is_match(t))
}

fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

const MAX_SELECTION: usize = 5000;

/// Keeps the fields it knows, and only when they are the right kind of thing. The error is in plain words (`cleanAppSet`).
pub fn clean_app_set(raw: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let mut out = Map::new();
    if let Some(v) = raw.get("frame") {
        match v.as_f64() {
            Some(n) if n.is_finite() && n >= 0.0 => out.insert("frame".into(), crate::app::remote::rules::num(js_round(n))),
            _ => return Err("frame must be a number from 0 up.".into()),
        };
    }
    if let Some(v) = raw.get("layerId") {
        match v.as_str() {
            Some(t) if !t.is_empty() && t.chars().count() <= 80 => out.insert("layerId".into(), v.clone()),
            _ => return Err("layerId must be the id of a layer.".into()),
        };
    }
    if let Some(v) = raw.get("selection") {
        let ok = v.as_array().filter(|a| a.len() <= MAX_SELECTION).filter(|a| a.iter().all(|x| x.as_str().is_some_and(|t| !t.is_empty() && t.chars().count() <= 80)));
        let Some(a) = ok else { return Err(format!("selection must be a list of shape ids (up to {MAX_SELECTION}).")) };
        let mut seen: Vec<&str> = Vec::new();
        for x in a {
            let t = x.as_str().unwrap_or("");
            if !seen.contains(&t) {
                seen.push(t);
            }
        }
        out.insert("selection".into(), json!(seen));
    }
    if let Some(v) = raw.get("color") {
        if !is_colour(v) {
            return Err("color must be a colour like \"#ffcc00\".".into());
        }
        out.insert("color".into(), v.clone());
    }
    if let Some(v) = raw.get("fillColor") {
        if !v.is_null() && !is_colour(v) {
            return Err("fillColor must be a colour like \"#ffcc00\", or null for no fill.".into());
        }
        out.insert("fillColor".into(), v.clone());
    }
    Ok(out)
}

/// A whole number as JSON, as a JavaScript number is written.
pub fn num(x: f64) -> Value {
    fl_doc::jv::num(x)
}

/// What a run is made of: presses and choices.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Command(String),
    Set(Map<String, Value>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CleanRun {
    pub steps: Vec<Step>,
    pub label: String,
}

/// Why a request was turned away: not understood, or not something the door may do.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub refused: bool,
    pub message: String,
}

fn invalid(m: impl Into<String>) -> Refusal {
    Refusal { refused: false, message: m.into() }
}

/// `{ steps: [{ command: "edit.duplicate" }, { set: { frame: 3 } }], label?: "Make a row" }`. Nothing is pressed until every step has been
/// checked, so a bad last step cannot leave the first ones done (`cleanRun`).
pub fn clean_run(raw: &Value) -> Result<CleanRun, Refusal> {
    let Some(o) = raw.as_object() else { return Err(invalid("Send { \"steps\": [ { \"command\": \"edit.duplicate\" }, ... ] }.")) };
    let Some(l) = o.get("steps").and_then(Value::as_array).filter(|l| !l.is_empty()) else { return Err(invalid("\"steps\" has to be a list with at least one step in it.")) };
    if l.len() > MAX_STEPS {
        return Err(invalid(format!("A run has at most {MAX_STEPS} steps. Split it into more than one run.")));
    }
    let mut steps = Vec::new();
    for (i, st) in l.iter().enumerate() {
        let at = format!("Step {}", i + 1);
        let Some(so) = st.as_object() else { return Err(invalid(format!("{at} has to be {{ \"command\": \"...\" }} or {{ \"set\": {{ ... }} }}."))) };
        let kinds: Vec<&str> = ["command", "set"].into_iter().filter(|k| so.contains_key(*k)).collect();
        if kinds.len() != 1 {
            return Err(invalid(format!("{at} needs exactly one of \"command\" or \"set\".")));
        }
        if kinds[0] == "command" {
            let id = so.get("command").and_then(Value::as_str).filter(|t| !t.is_empty() && t.chars().count() <= 80);
            let Some(id) = id else { return Err(invalid(format!("{at}: \"command\" has to be a command id, like \"edit.duplicate\"."))) };
            if !is_runnable(id) {
                return Err(Refusal { refused: true, message: format!("{at}: the remote door can't press \"{}\". It reaches what a script reaches: files, exports, accounts, settings, Undo and the audience features are not on the list.", clean_label(&json!(id), 40)) });
            }
            steps.push(Step::Command(id.to_string()));
        } else {
            let Some(set) = so.get("set").and_then(Value::as_object) else { return Err(invalid(format!("{at}: \"set\" has to be an object like {{ \"frame\": 3 }}."))) };
            match clean_app_set(set) {
                Ok(m) => steps.push(Step::Set(m)),
                Err(e) => return Err(invalid(format!("{at}: {e}"))),
            }
        }
    }
    Ok(CleanRun { steps, label: clean_label(o.get("label").unwrap_or(&Value::Null), LABEL_MAX) })
}

#[derive(Clone, Debug, PartialEq)]
pub struct CleanScript {
    pub code: String,
    pub name: String,
}

/// `{ code: "...", name?: "Make a row" }` (`cleanScript`).
pub fn clean_script(raw: &Value) -> Result<CleanScript, Refusal> {
    let Some(o) = raw.as_object() else { return Err(invalid("Send { \"code\": \"await frameling.app.run('view.fit')\" }.")) };
    let Some(code) = o.get("code").and_then(Value::as_str).filter(|t| !t.trim().is_empty()) else { return Err(invalid("\"code\" has to be the text of a script.")) };
    if code.encode_utf16().count() > MAX_CODE {
        return Err(invalid("A script can be at most 100,000 characters."));
    }
    let name = clean_label(o.get("name").unwrap_or(&Value::Null), 40);
    Ok(CleanScript { code: code.to_string(), name: if name.is_empty() { "Remote script".into() } else { name } })
}

/// What is in the way, as the app sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Busy {
    /// A pointer button is down: someone is part way through a stroke or a drag.
    pub pointer_down: bool,
    /// A dialog, the palette, Preferences or Help is open.
    pub dialog_open: bool,
    /// A script is running.
    pub script_running: bool,
    /// Another remote run is part way through.
    pub run_in_progress: bool,
}

/// Why a request that changes the drawing must wait, or None when it may go ahead: (what is in the way, the plain sentence). A request is
/// refused, never queued (`busyReason`).
pub fn busy_reason(b: Busy) -> Option<(&'static str, &'static str)> {
    if b.run_in_progress {
        return Some(("another-request", "Another request is still running. Wait for it to finish, then try again."));
    }
    if b.script_running {
        return Some(("script", "A script is running. Wait for it to finish, then try again."));
    }
    if b.pointer_down {
        return Some(("stroke", "Someone is drawing right now, so Frameling will not change the picture under their pen. Try again in a moment."));
    }
    if b.dialog_open {
        return Some(("dialog", "A dialog is open in Frameling. Close it (or ask the person to), then try again."));
    }
    None
}

/// What a caller learns about the open drawing: its size and what is in it, with counts for shapes. No picture data, no name and no file
/// path (`summarize`).
pub fn summarize(doc: &Value) -> Value {
    let drawings = doc.get("drawings");
    let layers: Vec<Value> = list(doc, "layers")
        .iter()
        .map(|l| {
            let cels = list(l, "cels");
            let shapes: usize = cels.iter().map(|c| drawings.and_then(|d| d.get(s(c, "drawingId").unwrap_or(""))).map_or(0, |d| fl_format::packed::shape_count(d).unwrap_or(0))).sum();
            json!({"id": l.get("id").cloned().unwrap_or(Value::Null), "name": clean_label(l.get("name").unwrap_or(&Value::Null), 80), "kind": l.get("kind").cloned().unwrap_or(Value::Null), "visible": has(l, "visible"), "cels": cels.len(), "shapes": shapes})
        })
        .collect();
    json!({"width": num(f(doc, "width")), "height": num(f(doc, "height")), "fps": num(f(doc, "fps")), "frames": num(f(doc, "length")), "layers": layers})
}

/// One line for the log: what a run did, in plain words, from what was cleaned (`describeRun`).
pub fn describe_run(steps: &[Step], label_of: &dyn Fn(&str) -> Option<String>) -> String {
    let cmds: Vec<&str> = steps.iter().filter_map(|s| if let Step::Command(c) = s { Some(c.as_str()) } else { None }).collect();
    let sets = steps.len() - cmds.len();
    let name = |id: &str| label_of(id).unwrap_or_else(|| id.to_string());
    if steps.len() == 1 && cmds.len() == 1 {
        return format!("Pressed {}", name(cmds[0]));
    }
    if steps.len() == 1 {
        return "Chose the frame, layer, selection or colour".into();
    }
    let mut bits: Vec<String> = Vec::new();
    if !cmds.is_empty() {
        bits.push(if cmds.len() <= 3 { cmds.iter().map(|c| name(c)).collect::<Vec<_>>().join(", then ") } else { format!("{} commands", cmds.len()) });
    }
    if sets > 0 {
        bits.push(format!("{sets} {}", if sets == 1 { "choice" } else { "choices" }));
    }
    format!("Ran {} steps: {}", steps.len(), bits.join(" and "))
}

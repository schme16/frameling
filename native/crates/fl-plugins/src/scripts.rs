//! A script: a few lines of JavaScript with a name, kept so it can be run again, put on a key and found in the palette
//! (`src/scripts/model.ts`, the words of `control.ts`). Everything here is pure (no store, no window), so the rules can be tested on their own.

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::app_rules::is_runnable;
use crate::js::{slice, trim};
use std::sync::OnceLock;

/// Where a script is kept: with the app (every drawing can use it) or inside the drawing (it travels with the file).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Home {
    App,
    Doc,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Script {
    pub id: String,
    pub name: String,
    pub code: String,
    pub home: Home,
    /// False for a script that came from somewhere else (pasted in, dropped in, opened from a file or a drawing): the first run stops and
    /// shows what it does. True for one you typed, or one you looked at and said you trust.
    pub reviewed: bool,
    /// When it was last changed (ms since 1970).
    pub updated: f64,
}

pub const MAX_SCRIPTS: usize = 100;
pub const MAX_CODE: usize = 100_000;
pub const MAX_NAME: usize = 60;

/// The id a script's command has: `script.<id>`.
pub fn command_id_of(id: &str) -> String {
    format!("script.{id}")
}

/// The id of the plugin a script stands in for while it runs (and the sandbox it runs in).
pub fn plugin_id_of(id: &str) -> String {
    format!("script-{id}")
}

/// The script a command id belongs to, or None.
pub fn script_id_of(command_id: &str) -> Option<&str> {
    let rest = command_id.strip_prefix("script.")?;
    valid_id(rest).then_some(rest)
}

/// `^[a-z0-9]{3,20}$`
pub fn valid_id(s: &str) -> bool {
    (3..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// A new id nobody has: `s` and five letters or numbers.
pub fn new_script_id(taken: &[String]) -> String {
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) ^ 0x9e37_79b9_7f4a_7c15;
    loop {
        let mut id = String::from("s");
        for _ in 0..5 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            id.push(char::from_digit((x % 36) as u32, 36).unwrap_or('0'));
        }
        if !taken.contains(&id) {
            return id;
        }
    }
}

/// A name that nobody else has: "Make red", then "Make red 2".
pub fn unique_name(want: &str, taken: &[String]) -> String {
    let collapsed = Regex::new(r"\s+").unwrap().replace_all(trim(want), " ").into_owned();
    let base = slice(&collapsed, MAX_NAME - 4);
    let base = if base.is_empty() { "My script".to_string() } else { base };
    let used: Vec<String> = taken.iter().map(|n| n.to_lowercase()).collect();
    if !used.contains(&base.to_lowercase()) {
        return base;
    }
    let mut n = 2;
    loop {
        let cand = format!("{base} {n}");
        if !used.contains(&cand.to_lowercase()) {
            return cand;
        }
        n += 1;
    }
}

/// Reads what was saved, forgiving: anything that isn't a script is left out.
pub fn sanitize_scripts(raw: &Value, home: Home) -> Vec<Script> {
    let mut out: Vec<Script> = Vec::new();
    let Value::Array(list) = raw else { return out };
    for r in list {
        let Some(o) = r.as_object() else { continue };
        let Some(id) = o.get("id").and_then(Value::as_str).filter(|i| valid_id(i)) else { continue };
        let Some(code) = o.get("code").and_then(Value::as_str) else { continue };
        if out.iter().any(|s| s.id == id) {
            continue;
        }
        if out.len() >= MAX_SCRIPTS {
            break;
        }
        let name = match o.get("name") {
            Some(Value::String(n)) => slice(trim(n), MAX_NAME),
            _ => String::new(),
        };
        out.push(Script {
            id: id.to_string(),
            name: if name.is_empty() { "My script".into() } else { name },
            code: slice(code, MAX_CODE),
            home,
            // A script that came out of a drawing (somebody else's file) is never taken as reviewed, whatever the file says.
            reviewed: home == Home::App && o.get("reviewed") != Some(&Value::Bool(false)),
            updated: o.get("updated").and_then(Value::as_f64).filter(|n| n.is_finite()).unwrap_or(0.0),
        });
    }
    out
}

/// What is written into storage or the drawing for a script: no home (where it is kept says that), and no review mark in a drawing.
pub fn pack_scripts(list: &[Script], home: Home) -> Value {
    Value::Array(
        list.iter()
            .map(|s| {
                let mut o = Map::new();
                o.insert("id".into(), json!(s.id));
                o.insert("name".into(), json!(s.name));
                o.insert("code".into(), json!(s.code));
                o.insert("updated".into(), crate::js::num(s.updated));
                if home == Home::App {
                    o.insert("reviewed".into(), json!(s.reviewed));
                }
                Value::Object(o)
            })
            .collect(),
    )
}

/// The code that actually runs: the script's body inside a command of its own. It sits on the same line as the opening so the line numbers an
/// error reports are the person's own. An async function, so `await` works at the top.
pub fn wrap_script(name: &str, code: &str) -> String {
    format!("frameling.commands.register({{ id: 'run', label: {} }}, async () => {{{}\n}});\n", serde_json::to_string(&slice(name, MAX_NAME)).unwrap_or_default(), code)
}

/// Whether text that arrived in the editor from outside is more than a word or two (so the script now counts as someone else's).
pub fn counts_as_pasted(text: &str) -> bool {
    crate::js::len16(text) >= 24 || trim(text).contains('\n')
}

/// A quick look at a script, for the stop-and-look sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub lines: usize,
    /// Command ids the script names in quotes, in the order they first appear.
    pub command_ids: Vec<String>,
    /// Of those, the ones a script isn't allowed to press.
    pub blocked: Vec<String>,
    pub changes_drawing: bool,
    pub runs_commands: bool,
    /// A loop that may never end (the script is stopped after a few seconds anyway).
    pub endless_loop: bool,
    /// Mentions the internet (a script has none, so this does nothing).
    pub mentions_internet: bool,
}

impl Look {
    pub fn to_json(&self) -> Value {
        json!({ "lines": self.lines, "commandIds": self.command_ids, "blocked": self.blocked, "changesDrawing": self.changes_drawing, "runsCommands": self.runs_commands, "endlessLoop": self.endless_loop, "mentionsInternet": self.mentions_internet })
    }
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}

/// A fast, honest read of what a script says. It reads the words; it can't know what a clever script would really do.
pub fn look_at(code: &str, known: &dyn Fn(&str) -> bool) -> Look {
    static ID: OnceLock<Regex> = OnceLock::new();
    static EDIT: OnceLock<Regex> = OnceLock::new();
    static RUN: OnceLock<Regex> = OnceLock::new();
    static RUNSET: OnceLock<Regex> = OnceLock::new();
    static LOOP: OnceLock<Regex> = OnceLock::new();
    static NET: OnceLock<Regex> = OnceLock::new();
    static URL: OnceLock<Regex> = OnceLock::new();
    let mut ids: Vec<String> = Vec::new();
    for m in re(&ID, r#"['"`]([a-z][A-Za-z0-9]*\.[A-Za-z0-9._-]{1,60})['"`]"#).captures_iter(code) {
        let id = m[1].to_string();
        if known(&id) && !ids.contains(&id) {
            ids.push(id);
        }
    }
    // A command id the script names but that isn't a command (a mistake, or a made-up name) is not worth a line.
    let blocked: Vec<String> = ids.iter().filter(|i| !is_runnable(i)).cloned().collect();
    Look {
        lines: code.split('\n').count(),
        changes_drawing: re(&EDIT, r"document\s*\.\s*edit\s*\(").is_match(code) || ids.iter().any(|i| is_runnable(i)) || re(&RUN, r"\.\s*app\s*\.\s*run\s*\(").is_match(code),
        runs_commands: re(&RUNSET, r"\.\s*app\s*\.\s*(run|set)\s*\(").is_match(code),
        endless_loop: re(&LOOP, r"while\s*\(\s*(true|1)\s*\)|for\s*\(\s*;\s*;\s*\)").is_match(code),
        mentions_internet: re(&NET, r"\b(fetch|XMLHttpRequest|WebSocket|importScripts|import\s*\()\b").is_match(code) || re(&URL, r"https?://").is_match(code),
        command_ids: ids,
        blocked,
    }
}

/// The words of the look-first sheet. Pure given what the commands are called.
pub fn look_words(name: &str, look: &Look, label_of: &dyn Fn(&str) -> Option<String>) -> (String, String) {
    let mut lines: Vec<String> = vec!["It can change your drawing and press Frameling's own commands. It has no internet and can't reach your files.".into()];
    let named: Vec<String> = look.command_ids.iter().filter(|i| is_runnable(i)).filter_map(|i| label_of(i)).collect();
    if !named.is_empty() {
        let first: Vec<String> = named.iter().take(8).cloned().collect();
        let more = if named.len() > 8 { format!(" and {} more", named.len() - 8) } else { String::new() };
        lines.push(format!("It presses: {}{more}.", first.join(", ")));
    }
    if !look.blocked.is_empty() {
        lines.push(format!("It names {}, which scripts aren't allowed to press, so those will fail.", look.blocked.iter().take(4).cloned().collect::<Vec<_>>().join(", ")));
    }
    if look.endless_loop {
        lines.push("It has a loop that might never end. Frameling stops any script that goes quiet for a few seconds.".into());
    }
    if look.mentions_internet {
        lines.push("It mentions the internet. Scripts have none, so that part will fail.".into());
    }
    lines.push("A run is one step in Undo, and a run that goes wrong puts your drawing back how it was.".into());
    (format!("\"{name}\" came from somewhere else. Read it in the editor first. Run it?"), lines.join("\n\n"))
}

/// A plugin id from a name: lower case letters, numbers and dashes, 3 to 60 long.
pub fn plugin_slug(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let mut s = String::new();
    let mut dash = false;
    for c in name.to_lowercase().nfkd() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            s.push(c);
            dash = false;
        } else if !dash {
            s.push('-');
            dash = true;
        }
    }
    let s = s.trim_matches('-');
    let s: String = s.chars().take(50).collect();
    let s = s.trim_end_matches('-').to_string();
    if s.len() >= 3 { s } else { format!("script-{}", if s.is_empty() { "plugin" } else { &s }).trim_end_matches('-').to_string() }
}

/// What a script grows into: the same code in a command of its own, and the powers a script already has.
pub fn script_as_plugin_manifest(name: &str) -> Value {
    json!({
        "id": plugin_slug(name), "name": slice(name, 60), "version": "1.0.0", "description": format!("Made from the script \"{name}\"."), "author": "", "main": "main.js",
        "permissions": ["document.read", "document.edit", "app"], "network": [], "apiVersion": 2, "events": [], "exporterOptions": {},
    })
}

/// The first comment of a script, as its one line of description.
pub fn describe_script(code: &str) -> String {
    static LINE: OnceLock<Regex> = OnceLock::new();
    static BLOCK: OnceLock<Regex> = OnceLock::new();
    let head: String = code.split('\n').take(3).collect::<Vec<_>>().join("\n");
    if let Some(m) = re(&LINE, r"(?m)^\s*//\s*(.+)$").captures(&head) {
        return slice(trim(&m[1]), 120);
    }
    match re(&BLOCK, r"(?m)^\s*/\*+\s*([^*\n][^\n]*?)\s*(\*/)?$").captures(&head) {
        Some(m) => slice(trim(&m[1]), 120),
        None => String::new(),
    }
}

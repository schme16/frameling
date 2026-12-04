//! Everything about a theme that is not drawing (`src/ui/themes/model.ts`): checking one that came from somewhere (a settings file, a
//! theme file), filling in what is missing, making copies, and the small `.json` file a theme is shared as.

use std::collections::HashSet;

use serde_json::{Map, Value, json};

use super::colour::{is_hex, norm_hex};
use super::tokens::{ALL_TOKENS_LEN, CORE_TOKENS, DERIVED_TOKENS, Tokens, all_tokens, derive_tokens, is_shadow_token};
use crate::app::prefs::fields::{js_space, js_trim, slice_utf16};
use crate::app::shell::prefs::{CustomTheme, MAX_CUSTOM_THEMES, MAX_THEME_NAME, clean_name};
use crate::app::shell::theme::Mode;

pub const FILE_KIND: &str = "frameling-theme";
pub const FILE_VERSION: f64 = 1.0;
pub const MAX_FILE_BYTES: usize = 20_000;

/// A shadow is a short run of numbers, units, colour words and brackets. Anything else is junk.
pub fn is_shadow(v: &str) -> bool {
    let low = v.to_lowercase();
    v.encode_utf16().count() <= 120
        && !v.is_empty()
        && v.chars().all(|c| c.is_ascii_alphanumeric() || "#(),.%/-".contains(c) || js_space(c))
        && !(low.contains("url") || low.contains("expression") || low.contains("var("))
}

/// Fills in any token a theme lacks: core ones from the mode's default theme (`base`), derived ones worked out from the core.
pub fn complete_tokens(partial: &Map<String, Value>, mode: Mode, base: &Tokens) -> Tokens {
    let mut given = Tokens::new();
    let mut missing_derived: Vec<&str> = Vec::new();
    for name in all_tokens() {
        let v = partial.get(name).and_then(Value::as_str);
        let good = v.is_some_and(|v| if is_shadow_token(name) { is_shadow(v) } else { is_hex(v) });
        if good {
            let v = v.unwrap_or("");
            given.insert(name.to_string(), if is_shadow_token(name) { js_trim(v).to_string() } else { norm_hex(v) });
        } else if DERIVED_TOKENS.contains(&name) {
            missing_derived.push(name);
        } else if let Some(b) = base.get(name) {
            given.insert(name.to_string(), b.clone());
        }
    }
    let mut out = derive_tokens(&given, mode, None);
    // Derived ones that were supplied (and valid) win over the worked-out value.
    for name in DERIVED_TOKENS {
        if !missing_derived.contains(&name) {
            if let Some(v) = given.get(name) {
                out.insert(name.to_string(), v.clone());
            }
        }
    }
    out
}

/// A whole table as the JSON a custom theme keeps its colours in, in the order the Electron app lists them.
pub fn tokens_json(t: &Tokens) -> Value {
    let mut m = Map::new();
    for name in all_tokens() {
        if let Some(v) = t.get(name) {
            m.insert(name.to_string(), json!(v));
        }
    }
    debug_assert!(m.len() <= ALL_TOKENS_LEN);
    Value::Object(m)
}

/// A theme being made or edited: the colours in full.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub id: String,
    pub name: String,
    pub mode: Mode,
    pub based_on: Option<String>,
    pub tokens: Tokens,
}

impl Made {
    pub fn to_custom(&self) -> CustomTheme {
        CustomTheme { id: self.id.clone(), name: self.name.clone(), mode: self.mode, based_on: self.based_on.clone(), tokens: tokens_json(&self.tokens) }
    }
}

/// A custom theme as it was saved, with every colour worked out.
pub fn made_from(c: &CustomTheme, base: &Tokens) -> Made {
    let empty = Map::new();
    Made { id: c.id.clone(), name: c.name.clone(), mode: c.mode, based_on: c.based_on.clone(), tokens: complete_tokens(c.tokens.as_object().unwrap_or(&empty), c.mode, base) }
}

/// A short random word of base 36 digits for ids, from the clock and a counter (nothing here needs to be secret).
fn random4() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let mut x = t ^ N.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed).wrapping_mul(0x2545_f491_4f6c_dd1d);
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 29;
    let mut n = x % 36u64.pow(4);
    let mut s = Vec::new();
    for _ in 0..4 {
        s.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

fn slug(seed: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in seed.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out.chars().take(24).collect::<String>().trim_matches('-').to_string()
}

/// An id nobody has: `my-` and a word from the name, then four random letters or digits.
pub fn unique_id(taken: &HashSet<String>, seed: &str) -> String {
    let s = slug(seed);
    for _ in 0..1000 {
        let id = format!("my-{}{}", if s.is_empty() { String::new() } else { format!("{s}-") }, random4());
        if !taken.contains(&id) {
            return id;
        }
    }
    format!("my-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0))
}

/// "Name", then "Name copy", "Name copy 2"... whichever is not taken.
pub fn unique_name(name: &str, all: &[String]) -> String {
    let taken: HashSet<String> = all.iter().map(|n| n.to_lowercase()).collect();
    let root = {
        let low = name.to_lowercase();
        let cut = low.rfind(" copy").filter(|i| {
            let rest = &low[*i + 5..];
            rest.is_empty() || (rest.starts_with(' ') && rest.len() > 1 && rest[1..].chars().all(|c| c.is_ascii_digit()))
        });
        let stripped = match cut {
            Some(i) if name.is_char_boundary(i) => &name[..i],
            _ => name,
        };
        slice_utf16(stripped, MAX_THEME_NAME - 8)
    };
    let mut n = format!("{root} copy");
    let mut i = 2;
    while taken.contains(&n.to_lowercase()) {
        n = format!("{root} copy {i}");
        i += 1;
    }
    n
}

/// A custom copy of any theme, ready to edit. `builtin_names` and `custom` are every theme there is; `from_built_in` says whether the
/// source is one of the house themes (the copy then remembers it for Reset).
pub fn copy_theme(source: &Made, from_built_in: bool, names: &[String], ids: &HashSet<String>) -> Made {
    Made {
        id: unique_id(ids, &source.name),
        name: unique_name(&source.name, names),
        mode: source.mode,
        based_on: if from_built_in { Some(source.id.clone()) } else { source.based_on.clone() },
        tokens: source.tokens.clone(),
    }
}

// ---------------------------------------------------------------- files

pub fn theme_to_file(t: &Made) -> String {
    let file = json!({ "kind": FILE_KIND, "version": 1, "name": t.name, "mode": t.mode.name(), "tokens": tokens_json(&t.tokens) });
    serde_json::to_string_pretty(&file).unwrap_or_default() + "\n"
}

pub fn theme_file_name(t: &Made) -> String {
    let s = {
        let mut out = String::new();
        let mut gap = false;
        for c in t.name.to_lowercase().chars() {
            if c.is_ascii_alphanumeric() {
                if gap && !out.is_empty() {
                    out.push('-');
                }
                gap = false;
                out.push(c);
            } else {
                gap = true;
            }
        }
        out
    };
    format!("{}.frameling-theme.json", if s.is_empty() { "theme" } else { &s })
}

pub enum Imported {
    Ok(Made),
    Err(String),
}

fn bad(s: &str) -> Imported {
    Imported::Err(s.to_string())
}

/// Reads the text of a theme file. A bad file is a friendly sentence. A good one comes back as a custom theme with a fresh id.
/// `names` and `ids` are every theme there is; `custom_count` how many of them are the person's own.
pub fn import_theme_text(text: &str, custom_count: usize, names: &[String], ids: &HashSet<String>, base_for: &dyn Fn(Mode) -> Tokens) -> Imported {
    if text.encode_utf16().count() > MAX_FILE_BYTES {
        return bad("That file is too big to be a theme.");
    }
    let Ok(data) = serde_json::from_str::<Value>(text) else { return bad("That file is not a theme. It could not be read.") };
    let Some(d) = data.as_object() else { return bad("That does not look like a Frameling theme file.") };
    if d.get("kind").and_then(Value::as_str) != Some(FILE_KIND) {
        return bad("That does not look like a Frameling theme file.");
    }
    if let Some(v) = d.get("version").and_then(Value::as_f64) {
        if v > FILE_VERSION {
            return bad("That theme was made by a newer Frameling. Update Frameling to use it.");
        }
    }
    let mode = match d.get("mode").and_then(Value::as_str) {
        Some("dark") => Mode::Dark,
        Some("light") => Mode::Light,
        _ => return bad("That theme does not say whether it is for dark or light mode."),
    };
    let Some(tokens) = d.get("tokens").and_then(Value::as_object) else { return bad("That theme has no colours in it.") };
    let got = CORE_TOKENS.iter().filter(|n| tokens.get(**n).and_then(Value::as_str).is_some_and(is_hex)).count();
    if got < 6 {
        return bad("That theme is missing most of its colours.");
    }
    if custom_count >= MAX_CUSTOM_THEMES {
        return bad("You have a lot of themes already. Delete one to make room.");
    }
    let name = clean_name(d.get("name").unwrap_or(&Value::Null), "Imported theme");
    let taken = names.iter().any(|n| n.to_lowercase() == name.to_lowercase());
    Imported::Ok(Made { id: unique_id(ids, &name), name: if taken { unique_name(&name, names) } else { name }, mode, based_on: None, tokens: complete_tokens(tokens, mode, &base_for(mode)) })
}

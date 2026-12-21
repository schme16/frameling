//! Shortcut strings: parsing, matching, labels, overrides and conflicts (`src/ui/keys.ts`). No UI and no globals.
//!
//! A combo is written `Mod+Shift+Z`, `Alt+ArrowLeft`, `F1`, `b`, `Space`. `Mod` is Ctrl on Windows and Linux, Cmd on
//! macOS. Combos are normalised to `Mod+Alt+Shift+key` with letters lower-case, so two spellings of one shortcut are
//! equal. For symbols that need Shift to type (`?`, `+`) Shift isn't part of the combo: the character says it.
//!
//! Today's TypeScript reads the person's own changes from the preferences (key `keymap`, a map of command id to its list
//! of shortcut strings, beside `keymapSet`, the id of the picked set) and the command list from the registry. Here both
//! are arguments: the picked set's id, the commands, and the personal changes as an `Overrides` map. The functions that
//! change them return the new map, so the caller stores it where it likes (the prefs `keymap` field keeps the same shape).
//!
//! "Length" of a key in the TypeScript is UTF-16 units, so `js_len` counts the same way here.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::keymap_sets::{DEFAULT_KEYMAP_SET, keymap_set};

/// Command id to the shortcuts it uses. The prefs field `keymap` has exactly this shape (`Record<string, string[]>`).
pub type Overrides = BTreeMap<String, Vec<String>>;

/// What the keymap code reads from a command: its id, default shortcuts and the layer kinds it works on.
pub trait KeyedCommand {
    fn id(&self) -> &str;
    /// Default shortcuts (`Command.keys`). `None` and an empty list differ only in that neither counts as having keys.
    fn keys(&self) -> Option<&[String]>;
    /// The layer kinds a tool works on (`Command.layers`). `None` means it works anywhere.
    fn layers(&self) -> Option<&[String]>;
}

/// A plain command view, for tests and for callers with nothing better.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CommandKeys {
    pub id: String,
    pub keys: Option<Vec<String>>,
    pub layers: Option<Vec<String>>,
}

impl KeyedCommand for CommandKeys {
    fn id(&self) -> &str {
        &self.id
    }
    fn keys(&self) -> Option<&[String]> {
        self.keys.as_deref()
    }
    fn layers(&self) -> Option<&[String]> {
        self.layers.as_deref()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Combo {
    /// `Mod`: Ctrl, or Cmd on a Mac.
    pub mod_key: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

/// What a keyboard event says (`KeyLike`). `code` is empty when the event has none.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct KeyEvent {
    pub key: String,
    pub code: String,
    pub ctrl: bool,
    pub meta: bool,
    pub alt: bool,
    pub shift: bool,
}

// ---------------------------------------------------------------- JavaScript string rules

/// JavaScript's `.length`: UTF-16 units.
fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// JavaScript's whitespace, which is not quite Rust's: it has the byte order mark and lacks U+0085.
fn is_js_space(c: char) -> bool {
    matches!(c, '\u{9}'..='\u{d}' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// `/^[a-z0-9]$/i` on a key.
fn is_alnum(k: &str) -> bool {
    let mut it = k.chars();
    matches!((it.next(), it.next()), (Some(c), None) if c.is_ascii_alphanumeric())
}

// ---------------------------------------------------------------- the tables

fn alias(lower: &str) -> Option<&'static str> {
    Some(match lower {
        "space" | "spacebar" => " ",
        "esc" | "escape" => "Escape",
        "enter" | "return" => "Enter",
        "tab" => "Tab",
        "del" | "delete" => "Delete",
        "backspace" => "Backspace",
        "up" | "arrowup" => "ArrowUp",
        "down" | "arrowdown" => "ArrowDown",
        "left" | "arrowleft" => "ArrowLeft",
        "right" | "arrowright" => "ArrowRight",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "plus" => "+",
        "comma" => ",",
        _ => return None,
    })
}

/// Symbols and the character Shift makes of them (a US keyboard).
fn shifted(k: &str) -> Option<&'static str> {
    Some(match k {
        "," => "<",
        "." => ">",
        "/" => "?",
        ";" => ":",
        "'" => "\"",
        "[" => "{",
        "]" => "}",
        "\\" => "|",
        "-" => "_",
        "=" => "+",
        "`" => "~",
        _ => return None,
    })
}

fn unshifted(k: &str) -> Option<&'static str> {
    Some(match k {
        "<" => ",",
        ">" => ".",
        "?" => "/",
        ":" => ";",
        "\"" => "'",
        "{" => "[",
        "}" => "]",
        "|" => "\\",
        "_" => "-",
        "+" => "=",
        "~" => "`",
        _ => return None,
    })
}

fn code_base(code: &str) -> Option<&'static str> {
    Some(match code {
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Semicolon" => ";",
        "Quote" => "'",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "Minus" => "-",
        "Equal" => "=",
        "Backquote" => "`",
        _ => return None,
    })
}

fn is_function_key(k: &str) -> bool {
    let b = k.as_bytes();
    matches!(b.first(), Some(b'f' | b'F')) && (2..=3).contains(&b.len()) && b[1..].iter().all(u8::is_ascii_digit)
}

fn norm_key(k: &str) -> String {
    let lower = k.to_lowercase();
    if let Some(a) = alias(&lower) {
        return a.to_string();
    }
    if js_len(k) == 1 {
        return lower;
    }
    if is_function_key(k) {
        return k.to_uppercase();
    }
    k.to_string()
}

// ---------------------------------------------------------------- combos

/// Reads a combo string. Returns `None` for rubbish.
pub fn parse_combo(text: &str) -> Option<Combo> {
    let s = js_trim(text);
    if s.is_empty() {
        return None;
    }
    // A trailing `+` is the plus key itself (`Mod++`), not a separator.
    let (key, rest) = if s == "+" {
        ("+", "")
    } else if let Some(r) = s.strip_suffix("++") {
        ("+", r)
    } else if let Some(i) = s.rfind('+') {
        (&s[i + 1..], &s[..i])
    } else {
        (s, "")
    };
    let mut combo = Combo { mod_key: false, alt: false, shift: false, key: norm_key(key) };
    if combo.key.is_empty() {
        return None;
    }
    for part in rest.split('+').filter(|p| !p.is_empty()) {
        match part.to_lowercase().as_str() {
            "mod" | "ctrl" | "cmd" | "meta" | "control" | "command" => combo.mod_key = true,
            "alt" | "option" | "opt" => combo.alt = true,
            "shift" => combo.shift = true,
            _ => return None,
        }
    }
    // `Shift+,` is `<`. Shift is implied by the symbol, so it drops out.
    if combo.shift {
        if let Some(s) = shifted(&combo.key) {
            combo.key = s.to_string();
        }
    }
    if js_len(&combo.key) == 1 && !is_alnum(&combo.key) {
        combo.shift = false;
    }
    Some(combo)
}

pub fn combo_to_string(c: &Combo) -> String {
    let mut out: Vec<&str> = Vec::new();
    if c.mod_key {
        out.push("Mod");
    }
    if c.alt {
        out.push("Alt");
    }
    if c.shift {
        out.push("Shift");
    }
    let key = if c.key == " " { "Space" } else { c.key.as_str() };
    if !key.is_empty() {
        out.push(key);
    }
    out.join("+")
}

/// The one spelling of a shortcut, so `ctrl+z` and `Mod+Z` compare equal. Returns "" for rubbish.
pub fn normalise_combo(text: &str) -> String {
    parse_combo(text).map(|c| combo_to_string(&c)).unwrap_or_default()
}

/// The combo an event is. Returns `None` for a lone modifier key.
pub fn combo_from_event(e: &KeyEvent, mac: bool) -> Option<Combo> {
    if matches!(e.key.as_str(), "Control" | "Shift" | "Alt" | "Meta" | "AltGraph" | "Dead" | "Unidentified") {
        return None;
    }
    let mut key = e.key.clone();
    let digit_of = |code: &str| code.strip_prefix("Digit").filter(|r| r.len() == 1 && r.as_bytes()[0].is_ascii_digit()).map(str::to_string);
    // Holding Alt changes the character on some keyboards (Option+Z on a Mac), so read the physical key for letters and digits.
    if e.alt && !e.code.is_empty() {
        let letter = e.code.strip_prefix("Key").filter(|r| r.len() == 1 && r.as_bytes()[0].is_ascii_uppercase()).map(str::to_string);
        if let Some(m) = letter.or_else(|| digit_of(&e.code)) {
            key = m;
        }
    }
    // With Shift down, a punctuation key is read from its physical place (Shift+Comma is `<` on any layout).
    if e.shift && !e.code.is_empty() {
        if let Some(base) = code_base(&e.code) {
            key = shifted(base).unwrap().to_string();
        } else if let Some(d) = digit_of(&e.code) {
            key = d;
        }
    }
    let mut combo = Combo { mod_key: if mac { e.meta } else { e.ctrl }, alt: e.alt, shift: e.shift, key: norm_key(&key) };
    // On a Mac the system keeps Cmd+Tab, so Mod+Tab is held with Control there, as a Mac's browsers do.
    if mac && e.ctrl && !e.meta && mac_control_key(&combo.key) {
        combo.mod_key = true;
        return Some(combo);
    }
    // On a Mac, Ctrl is its own key and isn't "Mod". On the others Cmd/Win is left alone, so it never matches.
    if if mac { e.ctrl } else { e.meta } {
        return None;
    }
    if js_len(&combo.key) == 1 && !is_alnum(&combo.key) {
        combo.shift = false;
    }
    Some(combo)
}

/// True when this keyboard event is the given shortcut.
pub fn match_event(e: &KeyEvent, shortcut: &str, mac: bool) -> bool {
    let want = normalise_combo(shortcut);
    match combo_from_event(e, mac) {
        Some(c) => !want.is_empty() && combo_to_string(&c) == want,
        None => false,
    }
}

fn mac_name(k: &str) -> Option<&'static str> {
    Some(match k {
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "Escape" => "Esc",
        "Backspace" => "⌫",
        "Delete" => "⌦",
        "Enter" => "↩",
        " " => "Space",
        "Tab" => "⇥",
        _ => return None,
    })
}

fn pc_name(k: &str) -> Option<&'static str> {
    Some(match k {
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "Escape" => "Esc",
        " " => "Space",
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        _ => return None,
    })
}

/// Keys the Mac keeps for itself with Cmd (Cmd+Tab switches apps), so Mod means Control with them there.
pub fn mac_control_key(key: &str) -> bool {
    key == "Tab"
}

/// The pieces of a shortcut for showing: `["Ctrl", "Shift", "Z"]`, or `["⌘", "⇧", "Z"]` on a Mac.
pub fn combo_parts(shortcut: &str, mac: bool) -> Vec<String> {
    let Some(mut c) = parse_combo(shortcut) else { return vec![shortcut.to_string()] };
    // Ctrl+< reads oddly: with a modifier held, show the symbol as Shift plus its plain key (Ctrl+Shift+,).
    if c.mod_key || c.alt {
        if let Some(u) = unshifted(&c.key) {
            if c.key != "+" {
                c.key = u.to_string();
                c.shift = true;
            }
        }
    }
    let named = if mac { mac_name(&c.key) } else { pc_name(&c.key) };
    let key = match named {
        Some(n) => n.to_string(),
        None if js_len(&c.key) == 1 => c.key.to_uppercase(),
        None => c.key.clone(),
    };
    let mut out = Vec::new();
    if mac {
        if c.alt {
            out.push("⌥".to_string());
        }
        if c.shift {
            out.push("⇧".to_string());
        }
        if c.mod_key {
            out.push(if mac_control_key(&c.key) { "⌃" } else { "⌘" }.to_string());
        }
    } else {
        if c.mod_key {
            out.push("Ctrl".to_string());
        }
        if c.alt {
            out.push("Alt".to_string());
        }
        if c.shift {
            out.push("Shift".to_string());
        }
    }
    out.push(key);
    out
}

/// A shortcut as one string: `Ctrl+Shift+Z`, or `⌘⇧Z` on a Mac.
pub fn combo_label(shortcut: &str, mac: bool) -> String {
    combo_parts(shortcut, mac).join(if mac { "" } else { "+" })
}

// ---------------------------------------------------------------- the keymap

fn normalised(keys: &[String]) -> Vec<String> {
    keys.iter().map(|k| normalise_combo(k)).filter(|k| !k.is_empty()).collect()
}

fn is_default_set(set_id: &str) -> bool {
    keymap_set(Some(set_id)).id == DEFAULT_KEYMAP_SET
}

/// The keys a set gives each command it changes, as an override map: the set's own entries, plus the commands that lose
/// a default key because the set hands it to something else that works in the same place.
pub fn set_base_keys<C: KeyedCommand>(set_id: &str, commands: &[C]) -> Overrides {
    let set = keymap_set(Some(set_id));
    let mut out = Overrides::new();
    let mut given: Vec<(String, &C)> = Vec::new();
    for c in commands {
        let Some(keys) = set.keys_for(c.id()) else { continue };
        let list: Vec<String> = keys.iter().map(|k| normalise_combo(k)).filter(|k| !k.is_empty()).collect();
        for combo in &list {
            given.push((combo.clone(), c));
        }
        out.insert(c.id().to_string(), list);
    }
    if given.is_empty() {
        return out;
    }
    for c in commands {
        let Some(keys) = c.keys().filter(|k| !k.is_empty()) else { continue };
        if out.contains_key(c.id()) {
            continue;
        }
        let mine = normalised(keys);
        let kept: Vec<String> = mine.iter().filter(|k| !given.iter().any(|(combo, cmd)| combo == *k && same_context(*cmd, c))).cloned().collect();
        if kept.len() != mine.len() {
            out.insert(c.id().to_string(), kept);
        }
    }
    out
}

/// A set's keys with the person's own changes on top: the full override map that `effective_keys` reads. This is also
/// what the TypeScript's `activeOverrides()` hands back for the picked set (it only adds a cache).
pub fn layered_overrides<C: KeyedCommand>(set_id: &str, commands: &[C], personal: &Overrides) -> Overrides {
    if is_default_set(set_id) {
        return personal.clone();
    }
    let mut out = set_base_keys(set_id, commands);
    out.extend(personal.iter().map(|(k, v)| (k.clone(), v.clone())));
    out
}

/// What a command gets before the person changes anything: the picked set's keys, else Frameling's.
pub fn base_keys<C: KeyedCommand, K: KeyedCommand>(set_id: &str, commands: &[C], cmd: &K) -> Vec<String> {
    let from_set = if is_default_set(set_id) { None } else { set_base_keys(set_id, commands).remove(cmd.id()) };
    match from_set {
        Some(k) => normalised(&k),
        None => normalised(cmd.keys().unwrap_or(&[])),
    }
}

/// The shortcuts a command uses now: the person's choice if they made one, else the set's, else the default.
/// `overrides` is the layered map (`layered_overrides`).
pub fn effective_keys<K: KeyedCommand>(cmd: &K, overrides: &Overrides) -> Vec<String> {
    let own = overrides.get(cmd.id()).map(Vec::as_slice).or(cmd.keys()).unwrap_or(&[]);
    // A bare Space is the canvas's pan key and is never a shortcut.
    normalised(own).into_iter().filter(|k| k != "Space").collect()
}

/// Shortcut -> commands that use it, in the order the shortcuts first appear. More than one command under a shortcut is
/// a conflict.
pub fn build_keymap<'a, C: KeyedCommand>(commands: &'a [C], overrides: &Overrides) -> Vec<(String, Vec<&'a C>)> {
    let mut map: Vec<(String, Vec<&'a C>)> = Vec::new();
    for c in commands {
        for k in effective_keys(c, overrides) {
            match map.iter_mut().find(|(key, _)| *key == k) {
                Some((_, list)) => {
                    if !list.iter().any(|x| std::ptr::eq(*x, c)) {
                        list.push(c);
                    }
                }
                None => map.push((k, vec![c])),
            }
        }
    }
    map
}

/// True when two commands can both be live at once. Tools for different layer kinds (Brush and Tile brush) never are.
pub fn same_context<A: KeyedCommand, B: KeyedCommand>(a: &A, b: &B) -> bool {
    match (a.layers(), b.layers()) {
        (Some(x), Some(y)) => x.iter().any(|k| y.contains(k)),
        _ => true,
    }
}

/// Other commands already using this shortcut where this one works too.
pub fn conflicts_for<'a, C: KeyedCommand>(shortcut: &str, except_id: &str, commands: &'a [C], overrides: &Overrides) -> Vec<&'a C> {
    let want = normalise_combo(shortcut);
    if want.is_empty() {
        return Vec::new();
    }
    let me = commands.iter().find(|c| c.id() == except_id);
    commands.iter().filter(|c| c.id() != except_id && effective_keys(*c, overrides).contains(&want) && me.is_none_or(|m| same_context(m, *c))).collect()
}

/// Every shortcut that two or more commands share in the same place, with who shares it.
pub fn all_conflicts<'a, C: KeyedCommand>(commands: &'a [C], overrides: &Overrides) -> Vec<(String, Vec<&'a C>)> {
    let mut out = Vec::new();
    for (k, list) in build_keymap(commands, overrides) {
        let clash: Vec<&'a C> = list.iter().copied().filter(|c| list.iter().any(|o| !std::ptr::eq(*o, *c) && same_context(*c, *o))).collect();
        if clash.len() > 1 {
            out.push((k, clash));
        }
    }
    out
}

/// The first shortcut a command has now, as a label. Empty when it has none.
pub fn shortcut_label<K: KeyedCommand>(cmd: &K, overrides: &Overrides, mac: bool) -> String {
    effective_keys(cmd, overrides).first().map(|k| combo_label(k, mac)).unwrap_or_default()
}

// ---------------------------------------------------------------- changing the keymap

/// Gives a command exactly these shortcuts. If that's the same as its defaults, the override is dropped. Returns the new
/// personal overrides.
pub fn set_bindings<C: KeyedCommand, K: KeyedCommand>(personal: &Overrides, set_id: &str, commands: &[C], cmd: &K, keys: &[String]) -> Overrides {
    let mut next: Vec<String> = Vec::new();
    for k in normalised(keys) {
        if !next.contains(&k) {
            next.push(k);
        }
    }
    let defaults = base_keys(set_id, commands, cmd);
    let mut keymap = personal.clone();
    if next == defaults {
        keymap.remove(cmd.id());
    } else {
        keymap.insert(cmd.id().to_string(), next);
    }
    keymap
}

/// Adds a shortcut to a command. With `take`, other commands using it lose it.
pub fn add_binding<C: KeyedCommand, K: KeyedCommand>(personal: &Overrides, set_id: &str, commands: &[C], cmd: &K, shortcut: &str, take: bool) -> Overrides {
    let combo = normalise_combo(shortcut);
    if combo.is_empty() || combo == "Space" {
        return personal.clone();
    }
    let mut cur = personal.clone();
    if take {
        let others = conflicts_for(&combo, cmd.id(), commands, &layered_overrides(set_id, commands, &cur));
        for other in others {
            let kept: Vec<String> = effective_keys(other, &layered_overrides(set_id, commands, &cur)).into_iter().filter(|k| *k != combo).collect();
            cur = set_bindings(&cur, set_id, commands, other, &kept);
        }
    }
    let mut keys = effective_keys(cmd, &layered_overrides(set_id, commands, &cur));
    keys.push(combo);
    set_bindings(&cur, set_id, commands, cmd, &keys)
}

pub fn remove_binding<C: KeyedCommand, K: KeyedCommand>(personal: &Overrides, set_id: &str, commands: &[C], cmd: &K, shortcut: &str) -> Overrides {
    let combo = normalise_combo(shortcut);
    let keys: Vec<String> = effective_keys(cmd, &layered_overrides(set_id, commands, personal)).into_iter().filter(|k| *k != combo).collect();
    set_bindings(personal, set_id, commands, cmd, &keys)
}

/// Back to the set's shortcuts (Frameling's own by default), for one command or for all.
pub fn reset_bindings(personal: &Overrides, id: Option<&str>) -> Overrides {
    let mut keymap = personal.clone();
    match id {
        Some(id) if !id.is_empty() => {
            keymap.remove(id);
        }
        _ => keymap.clear(),
    }
    keymap
}

// ---------------------------------------------------------------- shortcuts written in text

// JavaScript's `\s`, spelt out.
const WS: &str = r"[\x{9}-\x{d}\x{20}\x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}]";

static RE_ASIDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"{WS}*\((\*\*)?Cmd\+[^)*]*(\*\*)?( on a Mac)?\)")).unwrap());
static RE_MOUSE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?-u:\b)((?:(?:Ctrl|Alt|Shift)\+)+)(click(?:s|ing)?|drag(?:s|ging)?|scroll(?:s|ing)?|wheel)(?-u:\b)").unwrap());
static RE_KEYS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?-u:\b)((?:(?:Ctrl|Alt|Shift)\+)*(?:Ctrl|Alt)(?:\+(?:Ctrl|Alt|Shift))*)\+([A-Za-z0-9](?-u:\b)|F[0-9]{1,2}(?-u:\b)|Enter(?-u:\b)|Esc(?-u:\b)|Escape(?-u:\b)|Space(?-u:\b)|Tab(?-u:\b)|Delete(?-u:\b)|Backspace(?-u:\b)|Home(?-u:\b)|End(?-u:\b)|[,.=\-+\[\]/;'`<>])"#).unwrap()
});
static RE_HOLD: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?-u:\b)(hold|Hold|holding|Holding|press|Press|pressing)({WS}+\**)(Ctrl|Alt)(?-u:\b)")).unwrap());

fn mod_word(m: &str) -> &str {
    match m {
        "Ctrl" => "Cmd",
        "Alt" => "Option",
        other => other,
    }
}

/// Help and tips are written with PC keys ("Press **Ctrl+S**", "Alt+drag", "hold Ctrl"). On a Mac this rewrites them
/// the way a Mac shows them: key shortcuts as ⌘⇧S like the key chips, mouse ones as "Cmd+click" and "Option+drag", and
/// drops the "(**Cmd+S** on a Mac)" asides, which would only repeat it. Anywhere else the text is left alone.
pub fn platform_keys_text(text: &str, mac: bool) -> String {
    if !mac || !(text.contains("Ctrl") || text.contains("Alt") || text.contains("Cmd")) {
        return text.to_string();
    }
    // "(**Cmd+S** on a Mac)" and "(**Cmd+O**)" asides.
    let t = RE_ASIDE.replace_all(text, "");
    // Modifier+mouse: Ctrl+click, Alt+drag, Shift+wheel.
    let t = RE_MOUSE.replace_all(&t, |c: &Captures| {
        let mods: Vec<&str> = c[1].split('+').filter(|m| !m.is_empty()).map(mod_word).collect();
        format!("{}+{}", mods.join("+"), &c[2])
    });
    // Key shortcuts with Ctrl or Alt in them: Ctrl+Shift+T -> ⌘⇧T. A trailing + is the plus key.
    let t = RE_KEYS.replace_all(&t, |c: &Captures| {
        let parts: Vec<&str> = c[1].split('+').collect();
        let key = if &c[2] == "Esc" { "Escape" } else { &c[2] };
        let mut combo: Vec<&str> = Vec::new();
        if parts.contains(&"Ctrl") {
            combo.push("Mod");
        }
        if parts.contains(&"Alt") {
            combo.push("Alt");
        }
        if parts.contains(&"Shift") {
            combo.push("Shift");
        }
        combo.push(key);
        combo_label(&combo.join("+"), true)
    });
    // "hold Ctrl", "press **Alt**": the key on its own.
    RE_HOLD.replace_all(&t, |c: &Captures| format!("{}{}{}", &c[1], &c[2], mod_word(&c[3]))).into_owned()
}

// The registry's commands, and the `Rc`s its getters hand out, give the keymap code what it reads.
impl KeyedCommand for crate::registry::Command {
    fn id(&self) -> &str { &self.id }
    fn keys(&self) -> Option<&[String]> { self.keys.as_deref() }
    fn layers(&self) -> Option<&[String]> { self.layers.as_deref() }
}
impl<T: KeyedCommand> KeyedCommand for std::rc::Rc<T> {
    fn id(&self) -> &str { (**self).id() }
    fn keys(&self) -> Option<&[String]> { (**self).keys() }
    fn layers(&self) -> Option<&[String]> { (**self).layers() }
}

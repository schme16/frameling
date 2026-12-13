//! Key presses into commands (`src/ui/keyboard.ts`). egui's key events become the same `KeyEvent` a browser's keydown is, so
//! `fl_doc::keys` (the combo parsing, the sets and the person's own changes, all held to goldens) decides which command a press
//! is. The rules around it are today's: typing in a text box never fires a command unless the command is global, a big overlay
//! lets only global commands through, a held Space is the pan key and fires nothing, and only a command that can run right now
//! takes the key.

use std::collections::HashMap;
use std::rc::Rc;

use egui::{Key, Modifiers};
use fl_doc::keys::{self, KeyEvent, Overrides};
use fl_doc::registry::{Command, Registry};

/// The name a browser gives a key (`KeyboardEvent.key`), for the keys egui names.
pub fn dom_key(key: Key, shift: bool) -> String {
    use Key::*;
    let s = match key {
        ArrowDown => "ArrowDown",
        ArrowLeft => "ArrowLeft",
        ArrowRight => "ArrowRight",
        ArrowUp => "ArrowUp",
        Escape => "Escape",
        Tab => "Tab",
        Backspace => "Backspace",
        Enter => "Enter",
        Space => " ",
        Insert => "Insert",
        Delete => "Delete",
        Home => "Home",
        End => "End",
        PageUp => "PageUp",
        PageDown => "PageDown",
        Colon => ":",
        Comma => ",",
        Backslash => "\\",
        Slash => "/",
        Pipe => "|",
        Questionmark => "?",
        Exclamationmark => "!",
        OpenBracket => "[",
        CloseBracket => "]",
        OpenCurlyBracket => "{",
        CloseCurlyBracket => "}",
        Backtick => "`",
        Minus => "-",
        Period => ".",
        Plus => "+",
        Equals => "=",
        Semicolon => ";",
        Quote => "'",
        Num0 => "0",
        Num1 => "1",
        Num2 => "2",
        Num3 => "3",
        Num4 => "4",
        Num5 => "5",
        Num6 => "6",
        Num7 => "7",
        Num8 => "8",
        Num9 => "9",
        F1 => "F1",
        F2 => "F2",
        F3 => "F3",
        F4 => "F4",
        F5 => "F5",
        F6 => "F6",
        F7 => "F7",
        F8 => "F8",
        F9 => "F9",
        F10 => "F10",
        F11 => "F11",
        F12 => "F12",
        _ => {
            // The letters: the name is the letter, in capitals when Shift is down as a keyboard says it.
            let n = key.name();
            if n.len() == 1 {
                return if shift { n.to_ascii_uppercase() } else { n.to_ascii_lowercase() };
            }
            return n.to_string();
        }
    };
    s.to_string()
}

/// The place a key is on the keyboard (`KeyboardEvent.code`), for the keys whose character changes with Shift or Alt.
pub fn dom_code(key: Key) -> String {
    use Key::*;
    let s = match key {
        Comma => "Comma",
        Period => "Period",
        Slash => "Slash",
        Semicolon => "Semicolon",
        Quote => "Quote",
        OpenBracket => "BracketLeft",
        CloseBracket => "BracketRight",
        Backslash => "Backslash",
        Minus => "Minus",
        Equals => "Equal",
        Backtick => "Backquote",
        Num0 => "Digit0",
        Num1 => "Digit1",
        Num2 => "Digit2",
        Num3 => "Digit3",
        Num4 => "Digit4",
        Num5 => "Digit5",
        Num6 => "Digit6",
        Num7 => "Digit7",
        Num8 => "Digit8",
        Num9 => "Digit9",
        Space => "Space",
        _ => {
            let n = key.name();
            return if n.len() == 1 && n.as_bytes()[0].is_ascii_alphabetic() { format!("Key{}", n.to_ascii_uppercase()) } else { n.to_string() };
        }
    };
    s.to_string()
}

/// One egui key press as the browser event the keys code reads.
pub fn key_event(key: Key, physical: Option<Key>, m: Modifiers) -> KeyEvent {
    KeyEvent {
        key: dom_key(key, m.shift),
        code: dom_code(physical.unwrap_or(key)),
        // `ctrl` is the Control key itself; on a Mac the Command key is its own flag.
        ctrl: m.ctrl,
        meta: m.mac_cmd,
        alt: m.alt,
        shift: m.shift,
    }
}

/// Shortcut to the commands that use it, for the picked set and the person's changes.
pub struct Keymap {
    map: HashMap<String, Vec<Rc<Command>>>,
}

impl Keymap {
    pub fn build(registry: &Registry, set_id: &str, personal: &Overrides) -> Keymap {
        let cmds = registry.all_commands();
        let layered = keys::layered_overrides(set_id, &cmds, personal);
        let map = keys::build_keymap(&cmds, &layered).into_iter().map(|(k, v)| (k, v.into_iter().cloned().collect())).collect();
        Keymap { map }
    }

    pub fn get(&self, combo: &str) -> &[Rc<Command>] {
        self.map.get(combo).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// What is going on around a key press.
#[derive(Default, Clone, Copy)]
pub struct KeyCx {
    /// A text box has the keyboard.
    pub typing: bool,
    /// A dialog, the palette or a menu is open.
    pub overlay: bool,
    /// Space is down, which is the canvas's pan key.
    pub space_held: bool,
    /// A focused control wants this key itself (Enter on a button).
    pub control_wants: bool,
    pub pointer_over_canvas: bool,
    /// A line you pull has the keyboard: the arrows, Home, End and Enter move it, and are not shortcuts.
    pub focus_moving: bool,
    /// The tool in hand has an open line or a shape it just closed, and Enter means "done" to it, not Play.
    pub tool_takes_enter: bool,
}

/// The command a key press runs, or `None` when nothing takes it (so the key is left for whatever else wants it).
pub fn resolve(map: &Keymap, ev: &KeyEvent, mac: bool, cx: KeyCx, enabled: &dyn Fn(&Command) -> bool) -> Option<Rc<Command>> {
    if ev.key == " " || cx.space_held {
        return None;
    }
    let combo = keys::combo_from_event(ev, mac)?;
    let found = map.get(&keys::combo_to_string(&combo));
    if found.is_empty() {
        return None;
    }
    // A bare Tab moves focus round the app, so a shortcut on it only fires from the canvas (Ctrl+Tab is nobody else's).
    if combo.key == "Tab" && !combo.mod_key && !combo.alt && !cx.pointer_over_canvas {
        return None;
    }
    if cx.control_wants && combo.key == "Enter" && !combo.mod_key && !combo.alt {
        return None;
    }
    if cx.tool_takes_enter && combo.key == "Enter" && !combo.mod_key && !combo.alt {
        return None;
    }
    if cx.focus_moving && !combo.mod_key && !combo.alt && matches!(combo.key.as_str(), "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" | "Home" | "End" | "Enter") {
        return None;
    }
    // Only a command that can run right now takes the key. Otherwise the next binding, or the system, gets it.
    found.iter().filter(|c| c.global == Some(true) || (!cx.typing && !cx.overlay)).find(|c| enabled(c)).cloned()
}

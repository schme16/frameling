//! A key press from egui as the key event the shortcut code reads (`KeyLike` in `src/ui/keys.ts`): the web's `key` and `code`.

use fl_doc::keys::KeyEvent;

/// The web's `code` for a physical key and the `key` it types without Shift, for the keys the shortcuts use.
fn names(key: egui::Key) -> Option<(String, String)> {
    use egui::Key::*;
    let s = |code: &str, key: &str| Some((code.to_string(), key.to_string()));
    let named = match key {
        Enter => return s("Enter", "Enter"),
        Home => return s("Home", "Home"),
        End => return s("End", "End"),
        Space => return s("Space", " "),
        Escape => return s("Escape", "Escape"),
        Tab => return s("Tab", "Tab"),
        Backspace => return s("Backspace", "Backspace"),
        Delete => return s("Delete", "Delete"),
        Insert => return s("Insert", "Insert"),
        PageUp => return s("PageUp", "PageUp"),
        PageDown => return s("PageDown", "PageDown"),
        ArrowUp => return s("ArrowUp", "ArrowUp"),
        ArrowDown => return s("ArrowDown", "ArrowDown"),
        ArrowLeft => return s("ArrowLeft", "ArrowLeft"),
        ArrowRight => return s("ArrowRight", "ArrowRight"),
        Comma => (",", "Comma"),
        Period => (".", "Period"),
        Minus => ("-", "Minus"),
        Equals | Plus => ("=", "Equal"),
        Semicolon => (";", "Semicolon"),
        Colon => (";", "Semicolon"),
        Slash => ("/", "Slash"),
        Backslash => ("\\", "Backslash"),
        OpenBracket => ("[", "BracketLeft"),
        CloseBracket => ("]", "BracketRight"),
        Backtick => ("`", "Backquote"),
        Quote => ("'", "Quote"),
        _ => ("", ""),
    };
    if !named.0.is_empty() {
        return s(named.1, named.0);
    }
    let name = key.name();
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphabetic() {
        return s(&format!("Key{}", name.to_ascii_uppercase()), &name.to_ascii_lowercase());
    }
    if name.len() == 1 && name.as_bytes()[0].is_ascii_digit() {
        return s(&format!("Digit{name}"), name);
    }
    if name.starts_with('F') && name[1..].parse::<u8>().is_ok() {
        return s(name, name);
    }
    None
}

/// The event for a key press with these modifiers, or None for a key the shortcuts don't use.
pub fn key_event(key: egui::Key, m: egui::Modifiers) -> Option<KeyEvent> {
    let (code, key_name) = names(key)?;
    // The plus sign is Shift and the equals key.
    let shift = m.shift || key == egui::Key::Plus || key == egui::Key::Colon;
    let typed = match key {
        egui::Key::Plus => "+".to_string(),
        egui::Key::Colon => ":".to_string(),
        _ if shift && key_name.len() == 1 && key_name.as_bytes()[0].is_ascii_alphabetic() => key_name.to_ascii_uppercase(),
        _ => key_name,
    };
    Some(KeyEvent { key: typed, code, ctrl: m.ctrl, meta: m.mac_cmd, alt: m.alt, shift })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_doc::keys::{match_event, Overrides};

    fn press(key: egui::Key, f: impl FnOnce(&mut egui::Modifiers)) -> KeyEvent {
        let mut m = egui::Modifiers::NONE;
        f(&mut m);
        key_event(key, m).unwrap()
    }

    #[test]
    fn the_keys_the_canvas_uses_match_their_shortcuts() {
        assert!(match_event(&press(egui::Key::Comma, |_| {}), ",", false));
        assert!(match_event(&press(egui::Key::Period, |_| {}), ".", false));
        assert!(match_event(&press(egui::Key::Comma, |m| m.shift = true), "<", false));
        assert!(match_event(&press(egui::Key::Period, |m| m.shift = true), ">", false));
        assert!(match_event(&press(egui::Key::Enter, |_| {}), "Enter", false));
        assert!(match_event(&press(egui::Key::Home, |_| {}), "Home", false));
        assert!(match_event(&press(egui::Key::End, |_| {}), "End", false));
        assert!(match_event(&press(egui::Key::Equals, |m| m.ctrl = true), "Mod+=", false));
        assert!(match_event(&press(egui::Key::Plus, |m| m.ctrl = true), "Mod++", false));
        assert!(match_event(&press(egui::Key::Minus, |m| m.ctrl = true), "Mod+-", false));
        assert!(match_event(&press(egui::Key::Num0, |m| m.ctrl = true), "Mod+0", false));
        assert!(match_event(&press(egui::Key::Num1, |m| m.ctrl = true), "Mod+1", false));
        assert!(match_event(&press(egui::Key::Num0, |m| (m.ctrl, m.shift) = (true, true)), "Mod+Shift+0", false));
        assert!(match_event(&press(egui::Key::H, |m| (m.ctrl, m.alt) = (true, true)), "Mod+Alt+H", false));
        assert!(match_event(&press(egui::Key::Comma, |m| m.alt = true), "Alt+,", false));
        assert!(match_event(&press(egui::Key::O, |m| m.shift = true), "Shift+O", false));
        assert!(match_event(&press(egui::Key::O, |m| m.ctrl = true), "Mod+O", false));
    }

    #[test]
    fn each_default_key_finds_its_command() {
        use crate::app::canvas::commands::{act_for_event, Act};
        let none = Overrides::new();
        assert_eq!(act_for_event(&press(egui::Key::Period, |_| {}), false, &none), Some(Act::NextFrame));
        assert_eq!(act_for_event(&press(egui::Key::Comma, |m| m.shift = true), false, &none), Some(Act::PrevKey));
        assert_eq!(act_for_event(&press(egui::Key::Enter, |_| {}), false, &none), Some(Act::Play));
        assert_eq!(act_for_event(&press(egui::Key::Num0, |m| m.ctrl = true), false, &none), Some(Act::Fit));
        assert_eq!(act_for_event(&press(egui::Key::A, |_| {}), false, &none), None);
        // a person's own keys replace the defaults
        let mut own = Overrides::new();
        own.insert("timeline.nextFrame".into(), vec!["N".into()]);
        assert_eq!(act_for_event(&press(egui::Key::N, |_| {}), false, &own), Some(Act::NextFrame));
        assert_eq!(act_for_event(&press(egui::Key::Period, |_| {}), false, &own), None);
    }
}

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

#[cfg(test)]
mod typing_tests {
    use super::super::commands::Act;
    use super::super::CanvasView;
    use fl_doc::new_doc::{new_doc, NewDoc};
    use fl_doc::store::Store;

    fn enter_reaches_the_canvas(typing_at_start: bool) -> bool {
        key_plays(egui::Key::Enter, typing_at_start, false)
    }

    /// Whether a press (and, for Space, the letting go) of this key asks the canvas to play.
    fn key_plays(key: egui::Key, typing_at_start: bool, overlay_up: bool) -> bool {
        let ctx = egui::Context::default();
        let mut canvas = CanvasView::new();
        canvas.typing_at_start = typing_at_start;
        canvas.overlay_up = overlay_up;
        canvas.space_tap_plays = true;
        let mut store = Store::new(new_doc(&NewDoc::default()));
        let ev = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() };
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))), events: vec![ev(true), ev(false)], ..Default::default() };
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let mut out = ctx.run_ui(input, |ui| canvas.input(ui, &mut store, rect, true));
        out.textures_delta.clear();
        canvas.queue.borrow().contains(&Act::Play)
    }

    #[test]
    fn enter_that_finishes_a_text_box_does_not_also_play_the_animation() {
        // The brush picker's search box lets go of the keyboard on Enter before the canvas looks: the canvas must still leave the key alone.
        assert!(enter_reaches_the_canvas(false), "with no text box, Enter plays");
        assert!(!enter_reaches_the_canvas(true), "with a text box having just had the keyboard, it does not");
    }

    /// The report: Enter on a question pressed OK and also started the animation. The canvas is drawn before the sheet, so the sheet
    /// taking the key came too late.
    #[test]
    fn a_key_that_answers_a_question_does_not_also_play_the_animation() {
        assert!(key_plays(egui::Key::Enter, false, false), "with nothing over the page, Enter plays");
        assert!(!key_plays(egui::Key::Enter, false, true), "with a question up, Enter is the question's");
        assert!(key_plays(egui::Key::Space, false, false), "a tap of Space plays");
        assert!(!key_plays(egui::Key::Space, false, true), "and not with a question up");
    }
}

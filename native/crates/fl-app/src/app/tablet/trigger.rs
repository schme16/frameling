//! What a tablet's control can send, as plain values: a key press with its modifiers, a scroll, a mouse button, or a pad button the
//! system lists on its own. Read from egui's events, so the same on every system. Written as short text in `tablet.json`.

use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseKey {
    Right,
    Middle,
    Back,
    Forward,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Trigger {
    /// A key with the modifiers that were held: `Ctrl+Alt+N`, `B`, `Space`, `[`.
    Key(String),
    Scroll(Dir),
    Mouse(MouseKey),
    /// A button on the tablet itself (X11's pad), numbered from 1.
    Pad(u8),
}

impl Trigger {
    /// The short text it is saved as: `key:Ctrl+Z`, `scroll:up`, `mouse:middle`, `pad:3`.
    pub fn to_text(&self) -> String {
        match self {
            Trigger::Key(k) => format!("key:{k}"),
            Trigger::Scroll(d) => format!("scroll:{}", dir_word(*d)),
            Trigger::Mouse(m) => format!("mouse:{}", mouse_word(*m)),
            Trigger::Pad(n) => format!("pad:{n}"),
        }
    }

    pub fn from_text(t: &str) -> Option<Trigger> {
        let (kind, rest) = t.split_once(':')?;
        match kind {
            "key" if !rest.is_empty() => Some(Trigger::Key(rest.to_string())),
            "scroll" => [Dir::Up, Dir::Down, Dir::Left, Dir::Right].into_iter().find(|d| dir_word(*d) == rest).map(Trigger::Scroll),
            "mouse" => [MouseKey::Right, MouseKey::Middle, MouseKey::Back, MouseKey::Forward].into_iter().find(|m| mouse_word(*m) == rest).map(Trigger::Mouse),
            "pad" => rest.parse::<u8>().ok().filter(|n| *n >= 1).map(Trigger::Pad),
            _ => None,
        }
    }

    /// In the words the page shows.
    pub fn words(&self) -> String {
        match self {
            Trigger::Key(k) => k.clone(),
            Trigger::Scroll(d) => format!("Scroll {}", dir_word(*d)),
            Trigger::Mouse(MouseKey::Right) => "Right button".into(),
            Trigger::Mouse(MouseKey::Middle) => "Middle button".into(),
            Trigger::Mouse(MouseKey::Back) => "Back button".into(),
            Trigger::Mouse(MouseKey::Forward) => "Forward button".into(),
            Trigger::Pad(n) => format!("Tablet button {n}"),
        }
    }

    /// Every trigger can be learned; a bare Escape is left out so a stray press can't be mistaken for a control.
    pub fn learnable(&self) -> bool {
        !matches!(self, Trigger::Key(k) if k == "Escape")
    }

    /// Does it come with a release event of its own (a key and a mouse button do; a scroll and a pad press do not)?
    pub fn has_release(&self) -> bool {
        matches!(self, Trigger::Key(_) | Trigger::Mouse(_))
    }
}

fn dir_word(d: Dir) -> &'static str {
    match d {
        Dir::Up => "up",
        Dir::Down => "down",
        Dir::Left => "left",
        Dir::Right => "right",
    }
}

fn mouse_word(m: MouseKey) -> &'static str {
    match m {
        MouseKey::Right => "right",
        MouseKey::Middle => "middle",
        MouseKey::Back => "back",
        MouseKey::Forward => "forward",
    }
}

/// A key and its modifiers as one name: modifiers in the order Ctrl, Alt, Shift, Cmd.
pub fn key_combo(key: Key, m: Modifiers) -> String {
    let mut s = String::new();
    if m.ctrl {
        s.push_str("Ctrl+");
    }
    if m.alt {
        s.push_str("Alt+");
    }
    if m.shift {
        s.push_str("Shift+");
    }
    if m.mac_cmd {
        s.push_str("Cmd+");
    }
    s.push_str(key.symbol_or_name());
    s
}

/// One thing a tablet may have sent, from one event.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub trigger: Trigger,
    pub pressed: bool,
    /// A held key repeating: the control is the same press, so it does nothing again.
    pub repeat: bool,
    /// Where it is in the frame's events (`usize::MAX` for a pad button, which has no event).
    pub index: usize,
    /// Other events that belong to the same press (the letter a key typed), to take away with it.
    pub owns: Vec<usize>,
}

/// The tablet-like things in a frame's events, in order. The pointer's left button and plain movement are never among them.
pub fn seen_in(events: &[Event]) -> Vec<Seen> {
    let mut out = Vec::new();
    for (i, e) in events.iter().enumerate() {
        match e {
            Event::Key { key, pressed, repeat, modifiers, .. } => {
                let combo = key_combo(*key, *modifiers);
                let mut owns = Vec::new();
                // A plain letter or number also arrives as typed text just after: it belongs to the press.
                if *pressed && !modifiers.ctrl && !modifiers.alt && !modifiers.mac_cmd {
                    if let Some((j, _)) = events.iter().enumerate().skip(i + 1).take(3).find(|(_, t)| matches!(t, Event::Text(s) if s.chars().count() == 1 && s.to_uppercase() == key.symbol_or_name().to_uppercase())) {
                        owns.push(j);
                    }
                }
                out.push(Seen { trigger: Trigger::Key(combo), pressed: *pressed, repeat: *repeat, index: i, owns });
            }
            Event::MouseWheel { delta, unit, .. } => {
                let _: &MouseWheelUnit = unit;
                let (dx, dy) = (delta.x, delta.y);
                if dx == 0.0 && dy == 0.0 {
                    continue;
                }
                let d = if dy.abs() >= dx.abs() { if dy > 0.0 { Dir::Up } else { Dir::Down } } else if dx > 0.0 { Dir::Left } else { Dir::Right };
                out.push(Seen { trigger: Trigger::Scroll(d), pressed: true, repeat: false, index: i, owns: Vec::new() });
            }
            Event::PointerButton { button, pressed, .. } => {
                let m = match button {
                    PointerButton::Primary => continue,
                    PointerButton::Secondary => MouseKey::Right,
                    PointerButton::Middle => MouseKey::Middle,
                    PointerButton::Extra1 => MouseKey::Back,
                    PointerButton::Extra2 => MouseKey::Forward,
                };
                out.push(Seen { trigger: Trigger::Mouse(m), pressed: *pressed, repeat: false, index: i, owns: Vec::new() });
            }
            _ => {}
        }
    }
    out
}

//! Pen buttons that arrive as something other than the pen's own button bits. Many tablets (Huion's driver in particular) send a pen
//! button as a key or a key combination (Alt, Ctrl+Z, Space), as a mouse button, or as a button on the tablet itself. Check my pen
//! finds out which, and keeps it in the pen settings (`LearnedButtons`). From then on this treats that key as the pen's own button:
//!
//! - while it is held, the pen's samples carry the button's bit, so the button does what Pen and tablet says it does (move the page,
//!   erase, pick a colour...) in the same path a button on the pen's barrel takes;
//! - the key's events, and the modifier it holds down (Alt, Ctrl), are taken away, so it does not also do what the keyboard would
//!   (Alt showing the eyedropper, Space moving the page, Ctrl+Z undoing). Only while a pen is at the tablet: with no pen near, a
//!   key is just a key.
//!
//! Everything here is plain data over egui's events, so it is tested with made-up ones.

use egui::{Event, Modifiers};
use fl_pen::settings::LearnedButtons;

use super::sample::{RawPen, bits};
use crate::app::tablet::trigger::{MouseKey, Trigger, seen_in};

/// A pen present (in range, or seen lately) for this long still counts, so a hand resting still over the page keeps its buttons.
pub const PRESENT_FOR: f64 = 5.0;

/// Which of the pen's two buttons are held, as far as the learned keys can tell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub button1: bool,
    pub button2: bool,
}

/// A set of modifier keys, without the key they go with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModSet {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
}

impl ModSet {
    pub fn of(m: &Modifiers) -> ModSet {
        ModSet { ctrl: m.ctrl, alt: m.alt, shift: m.shift, cmd: m.mac_cmd }
    }
    pub fn is_empty(self) -> bool {
        self == ModSet::default()
    }
    /// Every modifier in `self` is in `held`.
    pub fn within(self, held: ModSet) -> bool {
        (!self.ctrl || held.ctrl) && (!self.alt || held.alt) && (!self.shift || held.shift) && (!self.cmd || held.cmd)
    }
    pub fn union(self, o: ModSet) -> ModSet {
        ModSet { ctrl: self.ctrl || o.ctrl, alt: self.alt || o.alt, shift: self.shift || o.shift, cmd: self.cmd || o.cmd }
    }
    /// The ones in `now` that were not in `before`.
    pub fn rising(before: ModSet, now: ModSet) -> ModSet {
        ModSet { ctrl: now.ctrl && !before.ctrl, alt: now.alt && !before.alt, shift: now.shift && !before.shift, cmd: now.cmd && !before.cmd }
    }
    /// In the order the key names are written: `Ctrl+Alt`.
    pub fn words(self) -> String {
        let mut v = Vec::new();
        if self.ctrl {
            v.push("Ctrl");
        }
        if self.alt {
            v.push("Alt");
        }
        if self.shift {
            v.push("Shift");
        }
        if self.cmd {
            v.push("Cmd");
        }
        v.join("+")
    }
    /// Takes these modifiers out of what egui is told is held.
    pub fn strip(self, m: &mut Modifiers) {
        if self.ctrl {
            m.ctrl = false;
            if !cfg!(target_os = "macos") {
                m.command = false;
            }
        }
        if self.alt {
            m.alt = false;
        }
        if self.shift {
            m.shift = false;
        }
        if self.cmd {
            m.mac_cmd = false;
            if cfg!(target_os = "macos") {
                m.command = false;
            }
        }
    }
}

/// A key's text (`Ctrl+Alt+Z`, `Alt`, `Ctrl+Alt`) split into its modifiers and the key, which is none for modifiers alone.
pub fn split_combo(text: &str) -> (ModSet, Option<&str>) {
    let mut mods = ModSet::default();
    let mut rest = text;
    loop {
        if let Some(r) = rest.strip_prefix("Ctrl+") {
            mods.ctrl = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Alt+") {
            mods.alt = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Shift+") {
            mods.shift = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Cmd+") {
            mods.cmd = true;
            rest = r;
        } else {
            break;
        }
    }
    match rest {
        "" => (mods, None),
        "Ctrl" => (ModSet { ctrl: true, ..mods }, None),
        "Alt" => (ModSet { alt: true, ..mods }, None),
        "Shift" => (ModSet { shift: true, ..mods }, None),
        "Cmd" => (ModSet { cmd: true, ..mods }, None),
        k => (mods, Some(k)),
    }
}

/// The trigger a set of modifiers alone is (`Alt`, `Ctrl+Shift`).
pub fn modifier_trigger(m: ModSet) -> Option<Trigger> {
    (!m.is_empty()).then(|| Trigger::Key(m.words()))
}

/// What a learned button is, once read.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// Modifier keys alone.
    Mods(ModSet),
    /// A key with its modifiers.
    Key(ModSet, String),
    Mouse(MouseKey),
    Pad(u8),
}

fn parse(text: &str) -> Option<Kind> {
    match Trigger::from_text(text)? {
        Trigger::Key(k) => Some(match split_combo(&k) {
            (m, None) => Kind::Mods(m),
            (m, Some(key)) => Kind::Key(m, key.to_string()),
        }),
        Trigger::Mouse(m) => Some(Kind::Mouse(m)),
        Trigger::Pad(n) => Some(Kind::Pad(n)),
        Trigger::Scroll(_) => None,
    }
}

/// The words for a learned button, for the summary: `Ctrl+Z`, `Right button`, `Tablet button 3`.
pub fn words_of(text: &str) -> String {
    Trigger::from_text(text).map(|t| t.words()).unwrap_or_else(|| text.to_string())
}

#[derive(Clone, Debug, Default)]
pub struct Learned {
    slots: [Option<Kind>; 2],
    down: [bool; 2],
    /// The modifier keys as the system says they are (egui hears of them only through `ModifiersChanged` events).
    real: Modifiers,
    /// What egui was last told is held: `real` without the ones a learned button took.
    told: Modifiers,
}

impl Learned {
    /// Takes the buttons the settings say were learned. A button that is no longer learned lets go.
    pub fn set(&mut self, l: &LearnedButtons) {
        let next = [l.button1.as_deref().and_then(parse), l.button2.as_deref().and_then(parse)];
        for i in 0..2 {
            if self.slots[i] != next[i] {
                self.down[i] = false;
            }
        }
        self.slots = next;
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    /// Lets go of every button (Check my pen is looking at the raw input, or the window went away).
    pub fn release_all(&mut self) {
        self.down = [false; 2];
    }

    /// A learned tablet button that is held now: the tablet page's own bindings leave it alone.
    pub fn pad_taken(&self, n: u8) -> bool {
        self.slots.iter().zip(self.down).any(|(s, d)| d && *s == Some(Kind::Pad(n)))
    }

    /// One frame's raw events: which learned buttons are held, with the events they made (and the modifier keys they hold) taken away.
    /// `pad_down` are the tablet's own buttons held now; `present` is a pen at the tablet (a press only starts then, though one
    /// already held carries on until it is let go). `enabled` false lets go of everything and gives back any modifier that was taken
    /// (Check my pen is open and needs to see it all).
    pub fn filter(&mut self, events: &mut Vec<Event>, pad_down: &[u8], present: bool, enabled: bool) -> Held {
        for e in events.iter() {
            if let Event::ModifiersChanged(m) = e {
                self.real = *m;
            }
        }
        let real = ModSet::of(&self.real);
        if !enabled {
            self.down = [false; 2];
        }
        if self.is_empty() || !enabled {
            self.give_back(events);
            return Held::default();
        }
        if events.iter().any(|e| matches!(e, Event::WindowFocused(false))) {
            self.down = [false; 2];
        }
        let seen = seen_in(events);
        let mut gone: Vec<usize> = Vec::new();
        for i in 0..2 {
            let Some(kind) = self.slots[i].clone() else { continue };
            match kind {
                Kind::Mods(set) => {
                    let held = !set.is_empty() && set.within(real);
                    self.down[i] = held && (self.down[i] || present);
                }
                Kind::Pad(n) => {
                    let held = pad_down.contains(&n);
                    self.down[i] = held && (self.down[i] || present);
                }
                Kind::Key(set, key) => {
                    for s in &seen {
                        let Trigger::Key(text) = &s.trigger else { continue };
                        let (m, k) = split_combo(text);
                        if k != Some(key.as_str()) {
                            continue;
                        }
                        // A press has to carry the same modifiers; a release is the key's, whatever modifiers were still held.
                        if s.pressed {
                            if m == set && (self.down[i] || present) {
                                self.down[i] = true;
                                gone.extend(s.owns.iter().copied());
                                gone.push(s.index);
                            }
                        } else if self.down[i] {
                            self.down[i] = false;
                            gone.push(s.index);
                        }
                    }
                }
                Kind::Mouse(mk) => {
                    for s in &seen {
                        if s.trigger != Trigger::Mouse(mk) {
                            continue;
                        }
                        if s.pressed {
                            if self.down[i] || present {
                                self.down[i] = true;
                                gone.push(s.index);
                            }
                        } else if self.down[i] {
                            self.down[i] = false;
                            gone.push(s.index);
                        }
                    }
                }
            }
        }
        // While a key is held as a pen button, its modifier keys are the pen's too: egui is not told they are down.
        let mut taken = ModSet::default();
        for i in 0..2 {
            if !self.down[i] {
                continue;
            }
            match &self.slots[i] {
                Some(Kind::Mods(set)) | Some(Kind::Key(set, _)) => taken = taken.union(*set),
                _ => {}
            }
        }
        self.tell(events, taken);
        remove_indices(events, gone);
        Held { button1: self.down[0], button2: self.down[1] }
    }
}

impl Learned {
    /// Everything is the system's own again: the modifier keys egui is told about are the real ones.
    fn give_back(&mut self, events: &mut Vec<Event>) {
        self.tell(events, ModSet::default());
    }

    /// Makes the frame's events say the modifiers are `real` without `taken`, and puts a `ModifiersChanged` in if egui was told
    /// something else before and the frame had none.
    fn tell(&mut self, events: &mut Vec<Event>, taken: ModSet) {
        let mut told = self.real;
        taken.strip(&mut told);
        let mut had = false;
        for e in events.iter_mut() {
            match e {
                Event::ModifiersChanged(m) => {
                    taken.strip(m);
                    had = true;
                }
                Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } | Event::MouseWheel { modifiers, .. } => taken.strip(modifiers),
                _ => {}
            }
        }
        if told != self.told && !had {
            events.push(Event::ModifiersChanged(told));
        }
        self.told = told;
    }
}

fn remove_indices(events: &mut Vec<Event>, mut at: Vec<usize>) {
    if at.is_empty() {
        return;
    }
    at.sort_unstable();
    at.dedup();
    let mut n = 0;
    events.retain(|_| {
        let keep = at.binary_search(&n).is_err();
        n += 1;
        keep
    });
}

/// The pen's button bits that the held learned buttons stand for. The button nearest the tip is the first bit, or the second when
/// the person said their buttons come through the other way round, the same as for the pen's own.
pub fn bits_for(h: Held, swap: bool) -> u32 {
    let (first, second) = if swap { (bits::BARREL2, bits::BARREL1) } else { (bits::BARREL1, bits::BARREL2) };
    (if h.button1 { first } else { 0 }) | (if h.button2 { second } else { 0 })
}

/// Puts the held buttons into the pen's samples this frame. A button that went down or up while the pen sent nothing (a pen held
/// still over the page may send nothing for a while, and a key makes no pen sample) gets a copy of the last sample to carry it.
pub fn inject(samples: &mut Vec<RawPen>, last: Option<&RawPen>, held_bits: u32, changed: bool, now: f64) {
    let mut any = false;
    for s in samples.iter_mut().filter(|s| s.source.is_pen() && s.in_range) {
        s.buttons |= held_bits;
        any = true;
    }
    if changed && !any {
        if let Some(l) = last.filter(|l| l.in_range) {
            let mut c = *l;
            c.buttons = (c.buttons & !(bits::BARREL1 | bits::BARREL2)) | held_bits;
            c.arrived = now;
            c.queued = now;
            samples.push(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Key;

    fn key(k: Key, pressed: bool, m: Modifiers) -> Event {
        Event::Key { key: k, physical_key: Some(k), pressed, repeat: false, modifiers: m }
    }
    fn learned(b1: Option<&str>, b2: Option<&str>) -> Learned {
        let mut l = Learned::default();
        l.set(&LearnedButtons { button1: b1.map(String::from), button2: b2.map(String::from) });
        l
    }

    #[test]
    fn a_key_text_is_split_into_its_modifiers_and_its_key() {
        assert_eq!(split_combo("Ctrl+Alt+Z"), (ModSet { ctrl: true, alt: true, ..Default::default() }, Some("Z")));
        assert_eq!(split_combo("Space"), (ModSet::default(), Some("Space")));
        assert_eq!(split_combo("Alt"), (ModSet { alt: true, ..Default::default() }, None));
        assert_eq!(split_combo("Ctrl+Alt"), (ModSet { ctrl: true, alt: true, ..Default::default() }, None));
        assert_eq!(split_combo("Ctrl++"), (ModSet { ctrl: true, ..Default::default() }, Some("+")));
        assert_eq!(modifier_trigger(ModSet { shift: true, ctrl: true, ..Default::default() }), Some(Trigger::Key("Ctrl+Shift".into())));
    }

    fn mods(m: Modifiers) -> Event {
        Event::ModifiersChanged(m)
    }
    /// The modifiers egui ends up told about by a frame: the last `ModifiersChanged` in it.
    fn told(ev: &[Event]) -> Option<Modifiers> {
        ev.iter().rev().find_map(|e| if let Event::ModifiersChanged(m) = e { Some(*m) } else { None })
    }
    const ALT: Modifiers = Modifiers { alt: true, ctrl: false, shift: false, mac_cmd: false, command: false };

    #[test]
    fn a_learned_key_is_the_pens_button_while_it_is_held_and_the_key_does_nothing_else() {
        let mut l = learned(None, Some("key:Space"));
        let mut ev = vec![key(Key::Space, true, Modifiers::NONE), Event::Text(" ".into())];
        let h = l.filter(&mut ev, &[], true, true);
        assert_eq!(h, Held { button1: false, button2: true });
        assert!(ev.iter().all(|e| !matches!(e, Event::Key { .. })), "Space is not Space any more: {ev:?}");
        // Still held on a quiet frame, then let go.
        assert!(l.filter(&mut Vec::new(), &[], true, true).button2);
        let mut up = vec![key(Key::Space, false, Modifiers::NONE)];
        let h = l.filter(&mut up, &[], true, true);
        assert!(!h.button2 && up.is_empty(), "the release is taken too");
    }

    #[test]
    fn alt_as_a_pen_button_does_not_show_the_eyedropper() {
        let mut l = learned(Some("key:Alt"), None);
        // Alt goes down: egui would be told Alt is a held modifier, which is what turns the tool into the eyedropper on a pixel layer.
        let mut ev = vec![mods(ALT), Event::PointerButton { pos: egui::pos2(1.0, 1.0), button: egui::PointerButton::Primary, pressed: true, modifiers: ALT }];
        let h = l.filter(&mut ev, &[], true, true);
        assert!(h.button1);
        assert_eq!(told(&ev), Some(Modifiers::NONE), "the window is not told Alt is down");
        assert!(matches!(&ev[1], Event::PointerButton { modifiers, .. } if !modifiers.alt), "nor is a press made while it is held");
        // Let go of Alt.
        let mut ev = vec![mods(Modifiers::NONE)];
        assert!(!l.filter(&mut ev, &[], true, true).button1);
        assert_eq!(told(&ev), Some(Modifiers::NONE));
    }

    #[test]
    fn a_modifier_that_was_down_before_the_button_was_taken_is_put_back_up_for_the_window() {
        // Ctrl went down first (the window was told), then Z: from then on Ctrl is the pen button's.
        let mut l = learned(Some("key:Ctrl+Z"), None);
        let mut ev = vec![mods(Modifiers::CTRL)];
        assert!(!l.filter(&mut ev, &[], true, true).button1);
        assert!(told(&ev).unwrap().ctrl, "just Ctrl on its own is a Ctrl");
        let mut ev = vec![key(Key::Z, true, Modifiers::CTRL)];
        let h = l.filter(&mut ev, &[], true, true);
        assert!(h.button1);
        let t = told(&ev).expect("the window is told Ctrl is up");
        assert!(!t.ctrl && !t.command, "so the key is not an undo");
        assert!(!ev.iter().any(|e| matches!(e, Event::Key { .. })));
        // The release comes after Ctrl was let go: it still ends the button.
        let mut ev = vec![mods(Modifiers::NONE), key(Key::Z, false, Modifiers::NONE)];
        let h = l.filter(&mut ev, &[], true, true);
        assert!(!h.button1);
        assert!(!ev.iter().any(|e| matches!(e, Event::Key { .. })));
        assert_eq!(told(&ev), Some(Modifiers::NONE));
    }

    #[test]
    fn with_no_pen_near_a_key_is_just_a_key() {
        let mut l = learned(Some("key:Ctrl+Z"), Some("key:Alt"));
        let mut ev = vec![mods(Modifiers::CTRL), key(Key::Z, true, Modifiers::CTRL)];
        let h = l.filter(&mut ev, &[], false, true);
        assert_eq!(h, Held::default());
        assert_eq!(ev.len(), 2, "Undo still works from the keyboard");
        assert!(told(&ev).unwrap().ctrl);
        let mut ev = vec![mods(ALT)];
        assert!(!l.filter(&mut ev, &[], false, true).button2);
        assert!(told(&ev).unwrap().alt);
    }

    #[test]
    fn a_mouse_button_and_a_tablet_button_can_be_a_pen_button_too() {
        let mut l = learned(Some("mouse:right"), Some("pad:3"));
        let press = |pressed| Event::PointerButton { pos: egui::pos2(1.0, 1.0), button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        let mut ev = vec![press(true)];
        let h = l.filter(&mut ev, &[3], true, true);
        assert_eq!(h, Held { button1: true, button2: true });
        assert!(ev.is_empty(), "the right-click is the pen's, not the mouse's");
        assert!(l.pad_taken(3) && !l.pad_taken(4));
        let mut ev = vec![press(false)];
        let h = l.filter(&mut ev, &[], true, true);
        assert_eq!(h, Held::default());
    }

    #[test]
    fn losing_the_window_lets_go_of_everything() {
        let mut l = learned(Some("key:Space"), None);
        let mut ev = vec![key(Key::Space, true, Modifiers::NONE)];
        assert!(l.filter(&mut ev, &[], true, true).button1);
        assert!(!l.filter(&mut vec![Event::WindowFocused(false)], &[], true, true).button1);
    }

    #[test]
    fn while_the_check_is_open_nothing_is_taken_and_the_modifiers_come_back() {
        let mut l = learned(Some("key:Alt"), None);
        assert!(l.filter(&mut vec![mods(ALT)], &[], true, true).button1);
        let mut ev = vec![key(Key::A, true, Modifiers::NONE)];
        let h = l.filter(&mut ev, &[], true, false);
        assert_eq!(h, Held::default());
        assert_eq!(ev.len(), 2, "the key stays, and egui is told the real modifiers again");
        assert_eq!(told(&ev), Some(ALT));
    }

    #[test]
    fn the_buttons_stand_for_the_pens_bits_the_way_round_the_person_set() {
        assert_eq!(bits_for(Held { button1: true, button2: false }, false), bits::BARREL1);
        assert_eq!(bits_for(Held { button1: true, button2: true }, false), bits::BARREL1 | bits::BARREL2);
        assert_eq!(bits_for(Held { button1: true, button2: false }, true), bits::BARREL2);
        assert_eq!(bits_for(Held::default(), false), 0);
    }

    #[test]
    fn the_held_bits_ride_on_the_pens_samples_or_on_a_copy_of_the_last_when_it_sent_none() {
        let pen = RawPen { in_range: true, touching: true, buttons: bits::TIP, ..Default::default() };
        let mut v = vec![pen];
        inject(&mut v, None, bits::BARREL2, true, 1.0);
        assert_eq!(v[0].buttons, bits::TIP | bits::BARREL2);
        // A pen held still sent nothing: the key's press still reaches the stroke code.
        let mut none = Vec::new();
        inject(&mut none, Some(&pen), bits::BARREL1, true, 2.0);
        assert_eq!((none.len(), none[0].buttons, none[0].arrived), (1, bits::TIP | bits::BARREL1, 2.0));
        // No change and no samples: nothing is made up.
        let mut none = Vec::new();
        inject(&mut none, Some(&pen), bits::BARREL1, false, 3.0);
        assert!(none.is_empty());
        // A mouse's samples never take a pen's button.
        let mut m = vec![RawPen { source: super::super::sample::Source::Mouse, ..Default::default() }];
        inject(&mut m, None, bits::BARREL1, true, 4.0);
        assert_eq!(m[0].buttons, 0);
    }
}

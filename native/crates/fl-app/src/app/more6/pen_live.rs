//! What the pen check shows live: the pen's pressure, lean and twist as they are now, which buttons are down (or were a moment ago, so a
//! quick tap still shows), and every key, dial turn and tablet button that arrived. It is the part that finds a tablet's buttons: press
//! one and its name lights up. Plain data over the pen's readings and egui's events, so it is tested with made-up ones.

use egui::{pos2, vec2, Align2, Color32, Event, Rect, Sense, Ui};

use crate::app::pen::sample::{bits, RawPen, Source};
use crate::app::prefs::widgets::cr;
use crate::app::shell::theme::{font, Look, Palette};
use crate::app::tablet::trigger::{seen_in, Trigger};

/// How long a button stays lit after it was seen, in seconds, so a quick tap still shows.
pub const LIT_FOR: f64 = 1.0;
/// A pen unheard of for this long is gone (the live readout goes back to waiting).
pub const GONE_AFTER: f64 = 1.5;
/// The most different keys kept.
const KEYS_MAX: usize = 14;

/// The buttons the readout names, with the bit each is read from.
pub const BUTTONS: [(&str, u32); 5] = [("Tip", bits::TIP), ("Button 1", bits::BARREL1), ("Button 2", bits::BARREL2), ("Button 3", bits::BARREL3 | bits::BARREL4), ("Eraser end", bits::ERASER)];

/// What the readout says the pen is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Headline {
    /// Nothing heard lately.
    Waiting,
    Hovering,
    Touching,
    /// A mouse or finger, which a pen check cannot use.
    Mouse,
    Finger,
}

#[derive(Clone, Debug, Default)]
pub struct Live {
    last: Option<RawPen>,
    heard_at: f64,
    /// When each of `BUTTONS` was last seen down.
    pressed_at: [Option<f64>; 5],
    /// Every different key (or dial turn, or tablet button) seen, newest last, with how many times.
    pub keys: Vec<(String, u32)>,
    pub keys_total: u32,
    pub wheels: u32,
    /// The names of the pen's own buttons seen at all during the check, in the order they first came.
    pub buttons_seen: Vec<&'static str>,
}

impl Live {
    /// One reading from the pen, mouse or finger (`now` in seconds on the window's clock).
    pub fn take(&mut self, s: &RawPen, now: f64) {
        if !s.in_range {
            return;
        }
        self.last = Some(*s);
        self.heard_at = now;
        if !s.source.is_pen() {
            return;
        }
        for (i, (name, mask)) in BUTTONS.iter().enumerate() {
            let down = if *mask == bits::TIP { s.touching } else if *mask == bits::ERASER { s.eraser || s.buttons & mask != 0 } else { s.buttons & mask != 0 };
            if down {
                self.pressed_at[i] = Some(now);
                if !self.buttons_seen.contains(name) {
                    self.buttons_seen.push(name);
                }
            }
        }
    }

    /// A key, a scroll, a mouse button or a tablet button that arrived. A bare Escape is left out (it closes the window).
    pub fn trigger(&mut self, t: &Trigger) {
        if matches!(t, Trigger::Key(k) if k == "Escape") {
            return;
        }
        if matches!(t, Trigger::Scroll(_)) {
            self.wheels += 1;
        }
        self.keys_total += 1;
        let name = t.words();
        if let Some(e) = self.keys.iter_mut().find(|(k, _)| *k == name) {
            e.1 += 1;
            return;
        }
        if self.keys.len() >= KEYS_MAX {
            self.keys.remove(0);
        }
        self.keys.push((name, 1));
    }

    /// The pen's reading if it was heard from lately.
    pub fn now(&self, now: f64) -> Option<&RawPen> {
        self.last.as_ref().filter(|_| now - self.heard_at <= GONE_AFTER)
    }

    pub fn headline(&self, now: f64) -> Headline {
        match self.now(now) {
            None => Headline::Waiting,
            Some(s) => match s.source {
                Source::Mouse => Headline::Mouse,
                Source::Touch => Headline::Finger,
                _ if s.touching => Headline::Touching,
                _ => Headline::Hovering,
            },
        }
    }

    /// For each of `BUTTONS`: down now, or seen down within `LIT_FOR`.
    pub fn lit(&self, now: f64) -> [bool; 5] {
        let mut out = [false; 5];
        for (i, at) in self.pressed_at.iter().enumerate() {
            out[i] = at.is_some_and(|t| now - t <= LIT_FOR);
        }
        out
    }
}

/// Words for the headline, as the Electron check's live line has them.
pub fn headline_words(h: Headline, source: Option<&str>) -> String {
    match h {
        Headline::Waiting => "Waiting for your pen.".into(),
        Headline::Hovering => format!("Pen, hovering{}", via(source)),
        Headline::Touching => format!("Pen, touching{}", via(source)),
        Headline::Mouse => "A mouse, not a pen".into(),
        Headline::Finger => "A finger, not a pen".into(),
    }
}

fn via(source: Option<&str>) -> String {
    source.map(|d| format!(" through {d}")).unwrap_or_default()
}

/// The keys, dial turns and the like in a frame's events, as triggers, for what was pressed (not released, not a held key repeating).
pub fn pressed_in(events: &[Event]) -> Vec<Trigger> {
    seen_in(events).into_iter().filter(|s| s.pressed && !s.repeat).map(|s| s.trigger).collect()
}

/// Whether a trigger counts for the "express keys and ring" step. The keys that move around a window (Tab, Enter, Space) don't: a press on
/// the Next button would otherwise end the step by itself.
pub fn counts_for_keys(t: &Trigger) -> bool {
    !matches!(t, Trigger::Key(k) if matches!(k.as_str(), "Escape" | "Tab" | "Enter" | "Space"))
}

/// The live readout, drawn under the pad: what the pen is doing, how hard it presses, how far it leans and turns, which buttons are down,
/// and the keys and dials that arrived. A row is dim until there is something to say.
pub fn panel(u: &mut Ui, pal: &Palette, look: Look, width: f32, live: &Live, now: f64) {
    let m = look.metrics();
    let pen = live.now(now).filter(|s| s.source.is_pen());
    let head = live.headline(now);
    let src = live.now(now).map(|s| s.source.name());
    let say = headline_words(head, if matches!(head, Headline::Hovering | Headline::Touching) { src } else { None });
    let rh = m.fs + 8.0;
    let label_w = 84.0;
    let value_x = label_w + 8.0;
    let (area, _) = u.allocate_exact_size(vec2(width, rh * 5.0 + 6.0), Sense::hover());
    let p = u.painter();
    p.rect_filled(area, cr(m.radius_small), pal.panel_2);
    let ink = |on: bool| if on { pal.text } else { pal.faint };
    let text = |x: f32, y: f32, t: &str, weight: u16, size: f32, c: Color32, al: Align2| p.text(pos2(area.left() + x, area.top() + y), al, t, font(look, weight, size), c);
    // Row 0: what it is doing.
    text(10.0, 3.0 + rh * 0.5, &say, 700, m.fs, if matches!(head, Headline::Waiting) { pal.muted } else { pal.text }, Align2::LEFT_CENTER);
    // Row 1: pressure, a bar from 0 to 100.
    let y1 = 3.0 + rh * 1.5;
    text(10.0, y1, "Pressure", 600, m.fs_small, pal.muted, Align2::LEFT_CENTER);
    let bar = Rect::from_min_size(area.min + vec2(value_x + 10.0, y1 - 5.0), vec2((width - value_x - 90.0).max(60.0), 10.0));
    p.rect_filled(bar, cr(5.0), pal.line);
    let pr = pen.map(|s| s.pressure.clamp(0.0, 1.0));
    if let Some(v) = pr {
        p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * v, bar.height())), cr(5.0), pal.accent);
    }
    text(bar.right() - area.left() + 10.0, y1, &pr.map_or("-".to_string(), |v| format!("{}%", (v * 100.0).round())), 600, m.fs_small, ink(pr.is_some()), Align2::LEFT_CENTER);
    // Row 2: lean (two bars from the middle) and twist.
    let y2 = 3.0 + rh * 2.5;
    text(10.0, y2, "Lean", 600, m.fs_small, pal.muted, Align2::LEFT_CENTER);
    let tilt = pen.and_then(|s| s.tilt);
    let half = ((width - value_x - 190.0) / 2.0).clamp(30.0, 110.0);
    for (i, name) in ["x", "y"].iter().enumerate() {
        let x0 = value_x + 10.0 + i as f32 * (half + 70.0);
        let bar = Rect::from_min_size(area.min + vec2(x0, y2 - 5.0), vec2(half, 10.0));
        p.rect_filled(bar, cr(5.0), pal.line);
        p.line_segment([pos2(bar.center().x, bar.top() - 2.0), pos2(bar.center().x, bar.bottom() + 2.0)], egui::Stroke::new(1.0, pal.faint));
        let v = tilt.map(|t| t[i]);
        if let Some(v) = v {
            let f = (v / 90.0).clamp(-1.0, 1.0);
            let (a, b) = if f >= 0.0 { (bar.center().x, bar.center().x + f * bar.width() / 2.0) } else { (bar.center().x + f * bar.width() / 2.0, bar.center().x) };
            p.rect_filled(Rect::from_min_max(pos2(a, bar.top()), pos2(b.max(a + 1.0), bar.bottom())), cr(5.0), pal.accent);
        }
        text(x0 + half + 8.0 , y2, &format!("{name} {}", v.map_or("-".to_string(), |v| format!("{v:.0}\u{b0}"))), 600, m.fs_small, ink(v.is_some()), Align2::LEFT_CENTER);
    }
    let twist = pen.and_then(|s| s.twist);
    text(width - 10.0, y2, &format!("Twist {}", twist.map_or("-".to_string(), |v| format!("{v:.0}\u{b0}"))), 600, m.fs_small, ink(twist.is_some()), Align2::RIGHT_CENTER);
    // Row 3: the pen's buttons, lit while down and for a moment after.
    let y3 = 3.0 + rh * 3.5;
    text(10.0, y3, "Buttons", 600, m.fs_small, pal.muted, Align2::LEFT_CENTER);
    let lit = live.lit(now);
    let mut x = value_x;
    for (i, (name, _)) in BUTTONS.iter().enumerate() {
        let g = p.layout_no_wrap(name.to_string(), font(look, 600, m.fs_small), if lit[i] { pal.chosen_fg } else { pal.muted });
        let r = Rect::from_min_size(area.min + vec2(x, y3 - g.size().y / 2.0 - 3.0), vec2(g.size().x + 16.0, g.size().y + 6.0));
        p.rect_filled(r, cr(m.radius_small), if lit[i] { pal.chosen_bg } else { pal.line });
        p.galley(r.min + vec2(8.0, 3.0), g, Color32::PLACEHOLDER);
        x = r.right() - area.left() + 6.0;
    }
    // Row 4: keys, dials and tablet buttons.
    let y4 = 3.0 + rh * 4.5;
    text(10.0, y4, "Keys", 600, m.fs_small, pal.muted, Align2::LEFT_CENTER);
    let words = if live.keys.is_empty() {
        "Press a key or a button on your tablet, or turn its dial.".to_string()
    } else {
        live.keys.iter().map(|(k, n)| if *n > 1 { format!("{k} x{n}") } else { k.clone() }).collect::<Vec<_>>().join("   ")
    };
    let g = p.layout(words, font(look, 600, m.fs_small), if live.keys.is_empty() { pal.faint } else { pal.text }, width - value_x - 10.0);
    p.with_clip_rect(Rect::from_min_max(area.min + vec2(value_x, y4 - rh * 0.5), area.max)).galley(area.min + vec2(value_x, y4 - g.size().y.min(rh) / 2.0), g, Color32::PLACEHOLDER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers};

    fn pen(buttons: u32, touching: bool) -> RawPen {
        RawPen { buttons, touching, pressure: 0.4, in_range: true, ..RawPen::default() }
    }

    #[test]
    fn a_tap_on_a_button_stays_lit_for_a_moment_then_goes() {
        let mut l = Live::default();
        l.take(&pen(bits::BARREL1, false), 10.0);
        l.take(&pen(0, false), 10.1);
        assert_eq!(l.lit(10.2), [false, true, false, false, false]);
        assert_eq!(l.lit(11.5), [false; 5]);
        assert_eq!(l.buttons_seen, ["Button 1"]);
    }

    #[test]
    fn the_tip_the_second_button_and_the_eraser_end_are_told_apart() {
        let mut l = Live::default();
        l.take(&pen(bits::BARREL2, true), 1.0);
        let mut e = pen(0, true);
        e.eraser = true;
        l.take(&e, 1.1);
        assert_eq!(l.lit(1.2), [true, false, true, false, true]);
        assert_eq!(l.buttons_seen, ["Tip", "Button 2", "Eraser end"]);
    }

    #[test]
    fn a_mouse_is_named_as_one_and_lights_nothing() {
        let mut l = Live::default();
        let mut m = pen(bits::LEFT, true);
        m.source = Source::Mouse;
        l.take(&m, 2.0);
        assert_eq!(l.headline(2.0), Headline::Mouse);
        assert_eq!(l.lit(2.0), [false; 5]);
        assert_eq!(headline_words(l.headline(2.0), None), "A mouse, not a pen");
    }

    #[test]
    fn a_pen_not_heard_from_goes_back_to_waiting() {
        let mut l = Live::default();
        assert_eq!(l.headline(0.0), Headline::Waiting);
        l.take(&pen(0, false), 5.0);
        assert_eq!(l.headline(5.5), Headline::Hovering);
        assert_eq!(l.headline(7.0), Headline::Waiting);
        l.take(&pen(0, true), 8.0);
        assert_eq!(headline_words(l.headline(8.0), Some("X11")), "Pen, touching through X11");
    }

    #[test]
    fn keys_dials_and_tablet_buttons_are_listed_with_counts() {
        let mut l = Live::default();
        let ev = vec![
            Event::Key { key: Key::Z, physical_key: Some(Key::Z), pressed: true, repeat: false, modifiers: Modifiers::CTRL },
            Event::Key { key: Key::Z, physical_key: Some(Key::Z), pressed: false, repeat: false, modifiers: Modifiers::CTRL },
            Event::Key { key: Key::B, physical_key: Some(Key::B), pressed: true, repeat: true, modifiers: Modifiers::NONE },
            Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, 1.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Modifiers::NONE },
        ];
        let got = pressed_in(&ev);
        assert_eq!(got.len(), 2, "a release and a held key repeating are not new presses");
        for t in got.iter().chain([&Trigger::Pad(3), &Trigger::Key("Escape".into()), &Trigger::Key("Ctrl+Z".into())]) {
            l.trigger(t);
        }
        assert_eq!(l.keys, [("Ctrl+Z".to_string(), 2), ("Scroll up".to_string(), 1), ("Tablet button 3".to_string(), 1)]);
        assert_eq!(l.wheels, 1);
        assert_eq!(l.keys_total, 4);
    }

    #[test]
    fn only_real_controls_count_for_the_keys_step() {
        assert!(counts_for_keys(&Trigger::Key("Ctrl+Z".into())));
        assert!(counts_for_keys(&Trigger::Pad(2)));
        assert!(counts_for_keys(&Trigger::Scroll(crate::app::tablet::trigger::Dir::Up)));
        assert!(!counts_for_keys(&Trigger::Key("Enter".into())));
        assert!(!counts_for_keys(&Trigger::Key("Space".into())));
    }

    #[test]
    fn the_list_keeps_the_newest_few() {
        let mut l = Live::default();
        for n in 0..30 {
            l.trigger(&Trigger::Pad(n + 1));
        }
        assert_eq!(l.keys.len(), KEYS_MAX);
        assert_eq!(l.keys.last().unwrap().0, "Tablet button 30");
    }
}

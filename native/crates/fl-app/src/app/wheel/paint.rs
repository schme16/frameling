//! The ring's picture: a soft pool under it, a round tile for each place with its little picture and name, a sticker in the middle
//! that says what is in hand (and what the pointer is heading for), and one line below saying what a pick will do, so a flick is never
//! a guess. It pops open a place at a time, and the place under the pointer swells and turns honey. With **Reduce motion** on it simply
//! appears and the swell is instant.

use egui::{Align2, Color32, Context, Id, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, Vec2};

use super::ring::{slot_at, Ring, CHIP, REACH, SLOTS};
use crate::app::shell::icons::Icons;
use crate::app::shell::theme::{font, Drop, Look, Mode, Palette};
use crate::app::shell::widgets::shadow_shape;

/// How long the pool under the ring takes to open, in seconds.
pub const OPEN_FOR: f64 = 0.12;
/// How long one place takes to pop, and how long after its neighbour it starts.
pub const POP_FOR: f64 = 0.13;
pub const STAGGER: f64 = 0.006;
/// How long the swell under the pointer takes.
pub const SWELL_FOR: f32 = 0.09;

/// Which colour a place wears.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hue {
    Peach,
    Grape,
    Rose,
    Mint,
    Sky,
}

/// What one chip says. `None` for a place left empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub label: String,
    pub tip: String,
    /// The name of its picture in the icon set.
    pub icon: String,
    pub hue: Hue,
    /// It is what is in hand now (the tool picked, say).
    pub on: bool,
}

/// How to draw this frame.
pub struct Skin<'a> {
    pub pal: &'a Palette,
    pub look: Look,
    /// Reduce motion is on: no popping, no swelling.
    pub calm: bool,
    pub now: f64,
}

/// How far into opening the ring is, 0 to 1, eased out so it settles.
pub fn opened(age: f64) -> f32 {
    let t = (age / OPEN_FOR).clamp(0.0, 1.0) as f32;
    1.0 - (1.0 - t).powi(3)
}

/// How far place `slot` has popped at `age` seconds: its size (a touch over 1 on the way, so it bounces) and how solid it is.
pub fn pop(age: f64, slot: usize) -> (f32, f32) {
    let t = ((age - slot as f64 * STAGGER) / POP_FOR).clamp(0.0, 1.0) as f32;
    let u = t - 1.0;
    let size = 1.0 + 2.4 * u.powi(3) + 1.4 * u.powi(2);
    (size.max(0.0), (t * 2.5).min(1.0))
}

/// How long until every place has settled, in seconds.
pub fn settled_at() -> f64 {
    POP_FOR + STAGGER * (SLOTS - 1) as f64
}

fn fade(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

fn hue_colour(h: Hue, pal: &Palette) -> Color32 {
    match h {
        Hue::Peach => pal.peach,
        Hue::Grape => pal.grape,
        Hue::Rose => pal.rose,
        Hue::Mint => pal.mint,
        Hue::Sky => pal.sky,
    }
}

/// `text` cut short with an ellipsis until it fits `room` points across.
fn fit(p: &egui::Painter, text: &str, font: &egui::FontId, room: f32) -> String {
    let wide = |t: &str| p.layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x;
    if wide(text) <= room {
        return text.to_string();
    }
    let mut cut: Vec<char> = text.chars().collect();
    while cut.len() > 1 {
        cut.pop();
        let t: String = cut.iter().collect::<String>().trim_end().to_string() + "\u{2026}";
        if wide(&t) <= room {
            return t;
        }
    }
    text.chars().take(1).collect()
}

fn soft(d: &Drop, a: f32) -> Drop {
    Drop { color: fade(d.color, a), ..*d }
}

/// The colour a place's little picture is drawn in: its own hue, pulled toward the text colour so it reads on the tile.
fn tone_ink(pal: &Palette, tone: Color32) -> Color32 {
    tone.lerp_to_gamma(pal.text, if pal.mode == Mode::Dark { 0.15 } else { 0.55 })
}

/// Draws the ring. `chips` is the twelve places; `in_hand` is what is in hand, written in the middle.
pub fn paint(ctx: &Context, ring: &Ring, pointer: Option<Pos2>, chips: &[Option<Chip>], in_hand: Option<&Chip>, icons: &mut Icons, lk: &Skin) {
    let (Some(centre), Some(age)) = (ring.centre(), ring.age(lk.now)) else { return };
    let pal = lk.pal;
    let age = if lk.calm { 60.0 } else { age };
    let e = opened(age);
    if age < settled_at() + 0.02 {
        ctx.request_repaint();
    }
    let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::NULL.with("tool wheel")));
    let slot = ring.pointing(pointer).filter(|s| chips.get(*s).is_some_and(Option::is_some));
    let small = font(lk.look, 600, 10.5);
    let tiny = font(lk.look, 600, 9.5);
    let (reach, half, centre_r) = (REACH.x, CHIP / 2.0, 46.0);

    // A soft pool under it all, so it reads over any drawing, with no hard edge.
    let pool = reach + half.x + 22.0;
    let (mist, mist_a) = if pal.mode == Mode::Dark { (pal.panel, 0.035) } else { (pal.bg, 0.09) };
    for i in 0..9 {
        let k = i as f32 / 8.0;
        p.circle_filled(centre, (pool + 18.0 * (1.0 - k)) * (0.75 + 0.25 * e), fade(mist, mist_a * e));
    }

    // The places.
    let mut swell = 0.0f32;
    let mut order: Vec<usize> = (0..SLOTS).collect();
    // The one under the pointer is drawn last so it sits over its neighbours.
    if let Some(s) = slot {
        order.retain(|x| *x != s);
        order.push(s);
    }
    for s in order {
        let at = centre + slot_at(s);
        let Some(chip) = chips.get(s).and_then(Option::as_ref) else {
            p.circle_filled(at, 3.5 * e, fade(pal.line, e));
            continue;
        };
        let (grow, alpha) = pop(age, s);
        let h = ctx.animate_value_with_time(Id::NULL.with(("wheel swell", s)), if slot == Some(s) { 1.0 } else { 0.0 }, if lk.calm { 0.0 } else { SWELL_FOR });
        swell = swell.max(h);
        let scale = grow * (1.0 + 0.13 * h);
        let tone = hue_colour(chip.hue, pal);
        let lit = h > 0.5;
        let ink = if lit { pal.chosen_fg } else { pal.text };
        let base = if chip.on { pal.peach_soft } else { pal.panel.lerp_to_gamma(tone, 0.16) };
        let fill = base.lerp_to_gamma(pal.chosen_bg, h);
        let edge = if chip.on { pal.sunny_deep } else { pal.line_soft };
        let rect = Rect::from_center_size(at, half * 2.0 * scale);
        p.add(shadow_shape(rect, 20.0 * scale, &soft(&pal.shadow_small, alpha * (0.7 + 0.5 * h))));
        p.rect(rect, 20.0 * scale, fade(fill, alpha), Stroke::new(if chip.on { 2.0 } else { 1.0 }, fade(edge, alpha)), StrokeKind::Inside);
        let icon_c = rect.center() - Vec2::new(0.0, 8.0 * scale);
        icons.paint_at_layer(ctx, &p, &chip.icon, icon_c, (24.0 * scale).round().max(2.0), fade(if lit { ink } else { tone_ink(pal, tone) }, alpha));
        // A long name goes a size smaller before it is cut short.
        let words = if p.layout_no_wrap(chip.label.clone(), small.clone(), ink).size().x > 60.0 { &tiny } else { &small };
        p.text(rect.center() + Vec2::new(0.0, 17.0 * scale), Align2::CENTER_CENTER, fit(&p, &chip.label, words, 60.0), words.clone(), fade(ink, alpha));
    }

    // The sticker in the middle: what is in hand, or what the pointer is heading for.
    let shown = slot.and_then(|s| chips.get(s)).and_then(Option::as_ref).or(in_hand);
    let r = centre_r * pop(age, 0).0.min(1.04);
    p.add(shadow_shape(Rect::from_center_size(centre, Vec2::splat(r * 2.0)), r, &soft(&pal.shadow_small, e)));
    p.circle(centre, r, fade(pal.raised.lerp_to_gamma(pal.chosen_bg, swell), e), Stroke::new(1.0, fade(pal.line.lerp_to_gamma(pal.sunny_deep, swell), e)));
    if let Some(c) = shown {
        let ink = pal.text.lerp_to_gamma(pal.chosen_fg, swell);
        icons.paint_at_layer(ctx, &p, &c.icon, centre - Vec2::new(0.0, 8.0), 28.0, fade(ink, e));
        p.text(centre + Vec2::new(0.0, 17.0), Align2::CENTER_CENTER, fit(&p, &c.label, &small, centre_r * 1.7), small.clone(), fade(ink, e));
    }
    // A little honey bead on the sticker's rim, on the side the pointer is heading.
    if let Some(dir) = ring.aim(pointer) {
        let bead = centre + dir * (centre_r + 6.0);
        p.circle(bead, 5.0 * e, fade(pal.sunny, e), Stroke::new(1.5, fade(pal.sunny_deep, e)));
    }

    // What it will do, under the ring.
    let under = centre + Vec2::new(0.0, reach + half.y + 34.0);
    let chosen = slot.and_then(|s| chips.get(s)).and_then(Option::as_ref);
    let (words, ink) = match chosen {
        Some(c) => (format!("{}: {}", c.label, c.tip), pal.text),
        None if ring.sticky() => ("Click one, or press Esc to put it away".to_string(), pal.muted),
        None => ("Flick the way of one and let go".to_string(), pal.muted),
    };
    let galley = p.layout_no_wrap(words, small, fade(ink, e));
    let back = Rect::from_center_size(under, galley.size() + Vec2::new(26.0, 14.0));
    p.add(shadow_shape(back, back.height() / 2.0, &soft(&pal.shadow_small, e)));
    p.rect(back, back.height() / 2.0, fade(pal.raised, e), Stroke::new(1.0, fade(pal.line_soft, e)), StrokeKind::Inside);
    p.galley(back.center() - galley.size() / 2.0, galley, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_from_nothing_to_whole_and_settles() {
        assert_eq!(opened(0.0), 0.0);
        assert_eq!(opened(OPEN_FOR), 1.0);
        assert_eq!(opened(5.0), 1.0);
        let (a, b) = (opened(OPEN_FOR * 0.25), opened(OPEN_FOR * 0.5));
        assert!(0.0 < a && a < b && b < 1.0, "it only ever grows");
        // Eased out: most of the way there by halfway.
        assert!(b > 0.5);
    }

    #[test]
    fn each_place_pops_in_turn_and_lands_at_full_size() {
        // Nothing before its turn, whole size and fully solid once settled.
        assert_eq!(pop(0.0, 0), (0.0, 0.0));
        assert_eq!(pop(0.0, 5).0, 0.0);
        let (size, alpha) = pop(settled_at() + 0.01, SLOTS - 1);
        assert_eq!((size, alpha), (1.0, 1.0));
        // A later place starts later.
        assert!(pop(0.03, 0).0 > pop(0.03, 6).0);
        // It overshoots a little on the way, which is the bounce, but never wildly.
        let peak = (0..=100).map(|i| pop(i as f64 * 0.0013, 0).0).fold(0.0, f32::max);
        assert!(peak > 1.0 && peak < 1.15, "peak {peak}");
    }
}

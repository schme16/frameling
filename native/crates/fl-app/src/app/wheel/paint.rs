//! The ring's picture: a wiggled circle in the middle that says what is in hand (and what the pointer is heading for), a plain circle for
//! each place round it with its little picture and name, and a line from each to the middle. The tool in hand is in the accent colour.
//! The place the pointer is heading for wiggles: its outline eases from a circle to a wiggle (and back when the pointer moves on), a
//! short spring each way. When one is picked it fades into the accent colour as the rest melt away. Under it all, one line says what a
//! pick will do, so a flick is never a guess. With **Reduce motion** on there is no popping, wiggling or fading: each thing is simply in
//! its end state.

use egui::{Align2, Color32, Context, Id, LayerId, Order, Pos2, Rect, Stroke, Vec2};

use super::ring::{slot_at, Ring, CHIP, REACH, SLOTS};
use super::wiggle;
use crate::app::shell::icons::Icons;
use crate::app::shell::theme::{font, Drop, Look, Mode, Palette};
use crate::app::shell::widgets::shadow_shape;

/// How long the pool under the ring takes to open, in seconds.
pub const OPEN_FOR: f64 = 0.12;
/// How long one place takes to pop, and how long after its neighbour it starts.
pub const POP_FOR: f64 = 0.13;
pub const STAGGER: f64 = 0.006;
/// How long a circle takes to go from round to wiggled (and back), and to fade into the accent colour (and back).
pub const MORPH_FOR: f32 = 0.2;
pub const FADE_FOR: f32 = 0.22;
/// How long what is left of the ring takes to melt away after a pick, and how long before the picked one starts to.
pub const BYE_FOR: f64 = 0.5;
pub const BYE_HOLD: f64 = 0.3;
/// The size of a place's circle (its radius) and of the middle one.
pub const TOOL_R: f32 = 31.0;
pub const MIDDLE_R: f32 = 44.0;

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
    /// Reduce motion is on: no popping, wiggling or fading.
    pub calm: bool,
    pub now: f64,
}

/// What there is to draw: the ring up, or the ring just gone and melting away.
#[derive(Clone, Copy, Debug)]
pub struct Scene {
    pub centre: Pos2,
    /// Which opening it is (the clock time it opened), so each opening starts its animations afresh.
    pub since: f64,
    pub age: f64,
    /// The place the pointer is heading for, and the direction to show on the middle one.
    pub slot: Option<usize>,
    pub aim: Option<Vec2>,
    pub sticky: bool,
    /// After a pick: how long ago it went and which place it took. `None` while the ring is up.
    pub gone: Option<(f64, Option<usize>)>,
}

impl Scene {
    /// The ring as it is while up.
    pub fn up(ring: &Ring, pointer: Option<Pos2>, now: f64) -> Option<Scene> {
        Some(Scene { centre: ring.centre()?, since: ring.since()?, age: ring.age(now)?, slot: ring.pointing(pointer), aim: ring.aim(pointer), sticky: ring.sticky(), gone: None })
    }

    /// The ring as it melts away after it went, or `None` once it is gone (or with Reduce motion on, which skips it).
    pub fn leaving(bye: &super::Bye, now: f64) -> Option<Scene> {
        let gone = now - bye.at;
        (0.0..BYE_FOR).contains(&gone).then_some(Scene { centre: bye.centre, since: bye.since, age: 60.0, slot: bye.picked, aim: None, sticky: false, gone: Some((gone, bye.picked)) })
    }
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

/// How solid the ring is `gone` seconds after a pick: the whole thing melts away over the first stretch, and the picked place
/// (`mine`) stays solid longer, then goes last.
pub fn melt(gone: f64, mine: bool) -> f32 {
    let (from, to) = if mine { (BYE_HOLD, BYE_FOR) } else { (0.0, BYE_HOLD) };
    1.0 - ((gone - from) / (to - from)).clamp(0.0, 1.0) as f32
}

/// The ink that reads on `bg`: the dark one or the light one, whichever is further from it.
pub fn ink_on(bg: Color32, dark: Color32, light: Color32) -> Color32 {
    let lum = |c: Color32| {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    };
    let contrast = |a: Color32, b: Color32| {
        let (x, y) = (lum(a) + 0.05, lum(b) + 0.05);
        x.max(y) / x.min(y)
    };
    if contrast(bg, dark) >= contrast(bg, light) { dark } else { light }
}

/// What moves on the ring: how wiggled each place is (0 round, 1 wiggled) and how much in the accent colour. Kept between frames in the
/// context, and started afresh for each opening.
#[derive(Clone, Debug)]
struct Anims {
    since: f64,
    t: f64,
    hover: [f32; SLOTS],
    on: [f32; SLOTS],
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

/// The colour a place's little picture is drawn in: its own hue, pulled toward the text colour so it reads on the circle.
fn tone_ink(pal: &Palette, tone: Color32) -> Color32 {
    tone.lerp_to_gamma(pal.text, if pal.mode == Mode::Dark { 0.15 } else { 0.55 })
}


/// Draws the ring. `chips` is the twelve places; `in_hand` is what is in hand, written in the middle.
pub fn paint(ctx: &Context, sc: &Scene, chips: &[Option<Chip>], in_hand: Option<&Chip>, icons: &mut Icons, lk: &Skin) {
    let pal = lk.pal;
    let centre = sc.centre;
    let age = if lk.calm { 60.0 } else { sc.age };
    let e = opened(age);
    let mut moving = age < settled_at() + 0.02 || sc.gone.is_some();
    let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::NULL.with("tool wheel")));
    let slot = sc.slot.filter(|s| chips.get(*s).is_some_and(Option::is_some));
    let small = font(lk.look, 600, 10.5);
    let tiny = font(lk.look, 600, 9.5);
    let wee = font(lk.look, 600, 8.5);
    let reach = REACH.x;
    let (whole, picked) = match sc.gone {
        Some((g, pk)) => (melt(g, false), pk),
        None => (1.0, None),
    };

    // Where each place is in its wiggle and its fade, moved on by the time since the last frame.
    let key = Id::NULL.with("tool wheel anims");
    let mut an = ctx.data_mut(|d| d.get_temp::<Anims>(key)).filter(|a| a.since == sc.since).unwrap_or_else(|| Anims { since: sc.since, t: lk.now, hover: [0.0; SLOTS], on: std::array::from_fn(|s| chips.get(s).and_then(Option::as_ref).is_some_and(|c| c.on) as u8 as f32) });
    let dt = (lk.now - an.t).clamp(0.0, 0.1) as f32;
    an.t = lk.now;
    let dur = |d: f32| if lk.calm { 0.0 } else { d };
    for s in 0..SLOTS {
        let on = chips.get(s).and_then(Option::as_ref).is_some_and(|c| c.on) || picked == Some(s);
        let (h, o) = (an.hover[s], an.on[s]);
        an.hover[s] = wiggle::step(h, if slot == Some(s) { 1.0 } else { 0.0 }, dt, dur(MORPH_FOR));
        an.on[s] = wiggle::step(o, if on { 1.0 } else { 0.0 }, dt, dur(FADE_FOR));
        moving |= an.hover[s] != if slot == Some(s) { 1.0 } else { 0.0 } || an.on[s] != if on { 1.0 } else { 0.0 };
    }
    ctx.data_mut(|d| d.insert_temp(key, an.clone()));
    if moving {
        ctx.request_repaint();
    }

    // A soft pool under it all, so it reads over any drawing, with no hard edge.
    let pool = reach + CHIP.x / 2.0 + 22.0;
    let (mist, mist_a) = if pal.mode == Mode::Dark { (pal.panel, 0.035) } else { (pal.bg, 0.09) };
    for i in 0..9 {
        let k = i as f32 / 8.0;
        p.circle_filled(centre, (pool + 18.0 * (1.0 - k)) * (0.75 + 0.25 * e), fade(mist, mist_a * e * whole));
    }

    // The lines first, so every circle sits over the end of its own.
    let mid_edge = MIDDLE_R * 0.9;
    let mut order: Vec<usize> = (0..SLOTS).collect();
    // The one under the pointer is drawn last so it sits over its neighbours.
    if let Some(s) = slot {
        order.retain(|x| *x != s);
        order.push(s);
    }
    let solid = |s: usize| if sc.gone.is_some() { melt(sc.gone.map_or(0.0, |g| g.0), picked == Some(s)) } else { 1.0 };
    for &s in &order {
        if chips.get(s).and_then(Option::as_ref).is_none() {
            continue;
        }
        let (grow, alpha) = pop(age, s);
        let (h, o) = (an.hover[s], an.on[s]);
        let dir = slot_at(s) / reach;
        let from = centre + dir * mid_edge;
        let to = centre + slot_at(s) - dir * (TOOL_R * 0.9);
        let end = from + (to - from) * grow.clamp(0.0, 1.0);
        let quiet = pal.line.lerp_to_gamma(pal.muted, 0.35 * h);
        let colour = quiet.lerp_to_gamma(pal.accent, o);
        p.line_segment([from, end], Stroke::new(1.6 + 1.4 * o, fade(colour, alpha * solid(s))));
    }

    // The places.
    let mut buf: Vec<Pos2> = Vec::new();
    let on_accent = ink_on(pal.accent, pal.chosen_fg, Color32::WHITE);
    for &s in &order {
        let at = centre + slot_at(s);
        let Some(chip) = chips.get(s).and_then(Option::as_ref) else {
            p.circle_filled(at, 3.5 * e, fade(pal.line, e * whole));
            continue;
        };
        let (grow, pop_alpha) = pop(age, s);
        let alpha = pop_alpha * solid(s);
        let (h, o) = (an.hover[s], an.on[s]);
        let tone = hue_colour(chip.hue, pal);
        let scale = grow * (1.0 + 0.08 * h.min(1.0));
        let rad = TOOL_R * scale;
        let fill = pal.panel.lerp_to_gamma(tone, 0.16).lerp_to_gamma(pal.raised, 0.6 * h).lerp_to_gamma(pal.accent, o);
        let edge = pal.line_soft.lerp_to_gamma(pal.accent, o).lerp_to_gamma(pal.sunny_deep, h);
        let ink = pal.text.lerp_to_gamma(on_accent, o);
        p.add(shadow_shape(Rect::from_center_size(at, Vec2::splat(rad * 2.0)), rad, &soft(&pal.shadow_small, alpha * (0.7 + 0.5 * h.min(1.0)))));
        let width = 1.0 + 0.8 * h.min(1.0) + 0.6 * o;
        let wig = wiggle::TOOL.turned(s as f32 * 0.9);
        let amount = wiggle::springy(h);
        if h > 0.0005 {
            // On its way to a wiggle (or back): the rim is drawn point by point, and the fill with it.
            wiggle::outline(&mut buf, at, rad, wig, amount, wiggle::segments(rad, wig));
            wiggle::fill(&p, at, &buf, fade(fill, alpha));
            wiggle::rim(&p, &buf, Stroke::new(width, fade(edge, alpha)));
        } else {
            p.circle(at, rad, fade(fill, alpha), Stroke::new(width, fade(edge, alpha)));
        }
        let icon_c = at - Vec2::new(0.0, 7.0 * scale);
        icons.paint_at_layer(ctx, &p, &chip.icon, icon_c, (22.0 * scale).round().max(2.0), fade(tone_ink(pal, tone).lerp_to_gamma(on_accent, o), alpha));
        // A long name goes a size smaller before it is cut short.
        let words = [&small, &tiny, &wee].into_iter().find(|f| p.layout_no_wrap(chip.label.clone(), (*f).clone(), ink).size().x <= 52.0).unwrap_or(&wee);
        p.text(at + Vec2::new(0.0, 14.0 * scale), Align2::CENTER_CENTER, fit(&p, &chip.label, words, 52.0), words.clone(), fade(ink, alpha));
    }

    // The middle: a wiggled circle with what is in hand, or what the pointer is heading for.
    let swell = slot.map_or(0.0, |s| an.hover[s]).min(1.0);
    let shown = slot.and_then(|s| chips.get(s)).and_then(Option::as_ref).or(in_hand);
    let r = MIDDLE_R * pop(age, 0).0.min(1.04);
    let a = e * whole;
    p.add(shadow_shape(Rect::from_center_size(centre, Vec2::splat(r * 2.0)), r, &soft(&pal.shadow_small, a)));
    let n = wiggle::segments(r, wiggle::MIDDLE);
    wiggle::outline(&mut buf, centre, r, wiggle::MIDDLE, 1.0, n);
    wiggle::fill(&p, centre, &buf, fade(pal.raised, a));
    wiggle::rim(&p, &buf, Stroke::new(1.5, fade(pal.line.lerp_to_gamma(pal.sunny_deep, swell), a)));
    if let Some(c) = shown {
        icons.paint_at_layer(ctx, &p, &c.icon, centre - Vec2::new(0.0, 8.0), 28.0, fade(pal.text, a));
        p.text(centre + Vec2::new(0.0, 17.0), Align2::CENTER_CENTER, fit(&p, &c.label, &small, MIDDLE_R * 1.7), small.clone(), fade(pal.text, a));
    }
    // A little honey bead on the middle one's rim, on the side the pointer is heading.
    if let Some(dir) = sc.aim {
        let bead = centre + dir * (MIDDLE_R + 6.0);
        p.circle(bead, 5.0 * e, fade(pal.sunny, e), Stroke::new(1.5, fade(pal.sunny_deep, e)));
    }

    // What it will do, under the ring.
    let under = centre + Vec2::new(0.0, reach + CHIP.y / 2.0 + 34.0);
    let chosen = slot.and_then(|s| chips.get(s)).and_then(Option::as_ref);
    let (words, ink) = match chosen {
        Some(c) => (format!("{}: {}", c.label, c.tip), pal.text),
        None if sc.sticky => ("Click one, or press Esc to put it away".to_string(), pal.muted),
        None => ("Flick the way of one and let go".to_string(), pal.muted),
    };
    let galley = p.layout_no_wrap(words, small, fade(ink, a));
    let back = Rect::from_center_size(under, galley.size() + Vec2::new(26.0, 14.0));
    p.add(shadow_shape(back, back.height() / 2.0, &soft(&pal.shadow_small, a)));
    p.rect(back, back.height() / 2.0, fade(pal.raised, a), Stroke::new(1.0, fade(pal.line_soft, a)), egui::StrokeKind::Inside);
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

    #[test]
    fn after_a_pick_the_ring_melts_and_the_picked_place_goes_last() {
        assert_eq!(melt(0.0, false), 1.0);
        assert_eq!(melt(0.0, true), 1.0);
        assert_eq!(melt(BYE_HOLD, false), 0.0);
        assert!(melt(BYE_HOLD, true) == 1.0, "the picked one has not started yet");
        assert_eq!(melt(BYE_FOR, true), 0.0);
        assert!(melt(0.1, true) > melt(0.1, false));
    }

    #[test]
    fn writing_on_the_accent_colour_is_whichever_ink_reads_better() {
        let (dark, light) = (Color32::from_rgb(0x1d, 0x1b, 0x26), Color32::WHITE);
        // The dark theme's soft purple wants dark writing, the light theme's rust wants white.
        assert_eq!(ink_on(Color32::from_rgb(0x9b, 0x7b, 0xff), dark, light), dark);
        assert_eq!(ink_on(Color32::from_rgb(0xb0, 0x4f, 0x22), dark, light), light);
    }
}

//! The ring's picture: a wiggled circle in the middle that says what is in hand (and what the pointer is heading for), a plain circle for
//! each place round it with its little picture and name, and a line from each to the middle. The tool in hand is in the accent colour.
//! The place the pointer is heading for wiggles: its outline eases from a circle to a wiggle (and back when the pointer moves on), a
//! short spring each way. The way it opens and goes is `motion.rs`: the middle fades in and the places fan out from it; after a pick the
//! rest fan back in and the picked one flies over the middle and lands on it, in the accent colour. Under it all, one line says what a
//! pick will do, so a flick is never a guess. With **Reduce motion** on there is no fanning, flying, wiggling or fading: each thing is
//! simply in its end state.

use egui::{Align2, Color32, Context, Id, LayerId, Order, Pos2, Rect, Stroke, Vec2};

use super::motion;
use super::ring::{slot_at, Ring, CHIP, REACH, SLOTS};
use super::wiggle;
use crate::app::shell::icons::Icons;
use crate::app::shell::theme::{font, Drop, Look, Mode, Palette};
use crate::app::shell::widgets::shadow_shape;

/// How long a circle takes to go from round to wiggled (and back), and to fade into the accent colour (and back).
pub const MORPH_FOR: f32 = 0.2;
pub const FADE_FOR: f32 = 0.22;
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
    /// It is a tool (so picking it puts it in hand), not a quick action.
    pub tool: bool,
    /// A place on the colour wheel: this colour fills the circle (and the middle one) in place of a little picture and a name.
    pub swatch: Option<Color32>,
    /// For the middle one on the colour wheel: colour B, a small dot beside colour A.
    pub partner: Option<Color32>,
    /// A letter on the place, for the colour wheel's places that always show colour A or colour B.
    pub mark: Option<char>,
}

/// How to draw this frame.
pub struct Skin<'a> {
    pub pal: &'a Palette,
    pub look: Look,
    /// Reduce motion is on: no popping, wiggling or fading.
    pub calm: bool,
    pub now: f64,
    /// How many times slower to run the motion (1 normally; a debug build can slow it to be filmed, see `slow_motion`).
    pub slow: f64,
    /// Which wheel this is (it keeps its own layer and its own wiggles): `"tool wheel"` or `"colour wheel"`.
    pub scope: &'static str,
}

/// What there is to draw: the ring up, or the ring just gone and fanning back in.
#[derive(Clone, Debug)]
pub struct Scene {
    pub centre: Pos2,
    /// Which opening it is (the clock time it opened), so each opening starts its animations afresh.
    pub since: f64,
    /// How long it has been up (once gone: how long it had been up when it went).
    pub age: f64,
    /// The place the pointer is heading for, and the direction to show on the middle one.
    pub slot: Option<usize>,
    pub aim: Option<Vec2>,
    pub sticky: bool,
    /// After a pick: how long ago it went and which place it took. `None` while the ring is up.
    pub gone: Option<(f64, Option<usize>)>,
    /// What to say under the ring in place of the usual line (the drop ring says what dropping will do).
    pub words: Option<String>,
}

impl Scene {
    /// The ring as it is while up.
    pub fn up(ring: &Ring, pointer: Option<Pos2>, now: f64) -> Option<Scene> {
        Some(Scene { centre: ring.centre()?, since: ring.since()?, age: ring.age(now)?, slot: ring.pointing(pointer), aim: ring.aim(pointer), sticky: ring.sticky(), gone: None, words: None })
    }

    /// The ring as it fans back in after it went, or `None` once it is gone (the caller skips it with Reduce motion on).
    pub fn leaving(bye: &super::Bye, now: f64, slow: f64) -> Option<Scene> {
        let gone = now - bye.at;
        (0.0..motion::CLOSE_FOR * slow).contains(&gone).then_some(Scene { centre: bye.centre, since: bye.since, age: (bye.at - bye.since).max(0.0), slot: bye.picked, aim: None, sticky: false, gone: Some((gone, bye.picked)), words: None })
    }
}

/// How many times slower to run the ring's motion, so it can be filmed and judged: `FRAMELING_WHEEL_SLOW=6` in a debug build. Always 1
/// in a release build.
pub fn slow_motion() -> f64 {
    #[cfg(debug_assertions)]
    {
        static SLOW: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
        *SLOW.get_or_init(|| std::env::var("FRAMELING_WHEEL_SLOW").ok().and_then(|v| v.parse::<f64>().ok()).filter(|v| *v >= 1.0).unwrap_or(1.0))
    }
    #[cfg(not(debug_assertions))]
    1.0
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

/// `c` laid over `bg`, so a see-through colour reads as it will on the page.
pub fn over(bg: Color32, c: Color32) -> Color32 {
    let a = c.a() as f32 / 255.0;
    // A Color32 is already multiplied by its alpha.
    let mix = |f: u8, b: u8| (f as f32 + b as f32 * (1.0 - a)).round().min(255.0) as u8;
    Color32::from_rgb(mix(c.r(), bg.r()), mix(c.g(), bg.g()), mix(c.b(), bg.b()))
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
    let slow = lk.slow.max(1.0);
    // The time the motion is run on: slowed down when filming, and with Reduce motion on, everything is already where it ends.
    let age = if lk.calm { 60.0 } else { sc.age / slow };
    let gone = sc.gone.map(|(g, _)| g / slow);
    let mut moving = age < motion::open_total() + 0.02 || sc.gone.is_some();
    let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::NULL.with(lk.scope)));
    let slot = sc.slot.filter(|s| chips.get(*s).is_some_and(Option::is_some));
    let small = font(lk.look, 600, 10.5);
    let tiny = font(lk.look, 600, 9.5);
    let wee = font(lk.look, 600, 8.5);
    let reach = REACH.x;
    let picked = sc.gone.and_then(|(_, pk)| pk).filter(|s| chips.get(*s).is_some_and(Option::is_some));
    // How far each place is out from the middle, and how solid the middle is: opening, up, or fanning back in from where it had got to.
    let out = |s: usize| match gone {
        None => motion::fan_out(age, s),
        Some(g) => motion::fan_in(motion::fan_out(age, s), g, s),
    };
    let c = match gone {
        None => motion::centre_in(age),
        Some(g) => motion::centre_out(motion::centre_in(age), g),
    };

    // Where each place is in its wiggle and its fade, moved on by the time since the last frame.
    let key = Id::NULL.with((lk.scope, "anims"));
    let mut an = ctx.data_mut(|d| d.get_temp::<Anims>(key)).filter(|a| a.since == sc.since).unwrap_or_else(|| Anims { since: sc.since, t: lk.now, hover: std::array::from_fn(|s| (slot == Some(s)) as u8 as f32), on: std::array::from_fn(|s| chips.get(s).and_then(Option::as_ref).is_some_and(|c| c.on) as u8 as f32) });
    let dt = ((lk.now - an.t).clamp(0.0, 0.1) / slow) as f32;
    an.t = lk.now;
    let dur = |d: f32| if lk.calm { 0.0 } else { d };
    for s in 0..SLOTS {
        let on = chips.get(s).and_then(Option::as_ref).is_some_and(|c| c.on);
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
    let spread = (0..SLOTS).map(out).fold(0.0, f32::max);
    for i in 0..9 {
        let k = i as f32 / 8.0;
        p.circle_filled(centre, (pool + 18.0 * (1.0 - k)) * (0.35 + 0.65 * spread), fade(mist, mist_a * c));
    }

    // The lines first, so every circle sits over the end of its own. They run from the middle to the circle's near edge as it fans.
    let mid_edge = MIDDLE_R * 0.9;
    let mut order: Vec<usize> = (0..SLOTS).collect();
    // The one under the pointer is drawn last so it sits over its neighbours.
    if let Some(s) = slot {
        order.retain(|x| *x != s);
        order.push(s);
    }
    // After a pick the picked one is drawn on its own, over the middle, so it is left out of this pass.
    let rest: Vec<usize> = order.iter().copied().filter(|s| Some(*s) != picked).collect();
    // The picked place: where it was when it went, and how far home it has flown.
    let flown = gone.map_or(0.0, motion::fly);
    let from_off = |s: usize| slot_at(s) * motion::fan_out(age, s);
    for &s in order.iter() {
        if chips.get(s).and_then(Option::as_ref).is_none() {
            continue;
        }
        let (h, o) = (an.hover[s], an.on[s]);
        let (off, grow, alpha) = if Some(s) == picked {
            let pp = motion::fan_out(age, s);
            (motion::flight(from_off(s), flown), motion::fan_scale(pp), motion::fan_alpha(pp))
        } else {
            let pp = out(s);
            (slot_at(s) * pp, motion::fan_scale(pp), motion::fan_alpha(pp))
        };
        let o = if Some(s) == picked && chips[s].as_ref().is_some_and(|c| c.tool) { o.max(flown) } else { o };
        let len = off.length();
        let dir = slot_at(s) / reach;
        let from = centre + dir * mid_edge;
        let to = centre + off - dir * (TOOL_R * 0.9 * grow);
        if len < mid_edge + 1.0 || (to - from).dot(dir) < 0.5 {
            continue;
        }
        let quiet = pal.line.lerp_to_gamma(pal.muted, 0.35 * h);
        let colour = quiet.lerp_to_gamma(pal.accent, o);
        p.line_segment([from, to], Stroke::new(1.6 + 1.4 * o, fade(colour, alpha)));
    }

    // The places (and with them the middle, drawn over those that are still coming out of it).
    let mut buf: Vec<Pos2> = Vec::new();
    let on_accent = ink_on(pal.accent, pal.chosen_fg, Color32::WHITE);
    let place = |s: usize, p: &egui::Painter, icons: &mut Icons, buf: &mut Vec<Pos2>| {
        let pp = if Some(s) == picked { motion::fan_out(age, s) } else { out(s) };
        let Some(chip) = chips.get(s).and_then(Option::as_ref) else {
            let at = centre + slot_at(s) * pp;
            p.circle_filled(at, 3.5 * motion::fan_scale(pp).min(1.0), fade(pal.line, motion::fan_alpha(pp)));
            return;
        };
        let flying = Some(s) == picked;
        let landing = flying && chip.tool;
        let off = if flying { motion::flight(from_off(s), flown) } else { slot_at(s) * pp };
        let at = centre + off;
        let (h, o) = (an.hover[s], an.on[s]);
        let o = if landing { o.max(flown) } else { o };
        let mut grow = motion::fan_scale(pp);
        let mut alpha = motion::fan_alpha(pp);
        if flying {
            if landing {
                // It lands as the tool in hand: solid, and then it goes with the middle.
                alpha += (1.0 - alpha) * flown;
                alpha *= gone.map_or(1.0, |g| motion::centre_out(1.0, g));
            } else {
                // A quick action has no tool to hand over: it drifts to the middle and is gone.
                alpha *= 1.0 - flown;
                grow *= 1.0 - 0.4 * flown;
            }
        }
        let tone = hue_colour(chip.hue, pal);
        let scale = grow * (1.0 + 0.08 * h.min(1.0));
        let mut rad = TOOL_R * scale;
        if landing {
            let k = flown;
            rad += (MIDDLE_R - rad) * k;
        }
        let scale = rad / TOOL_R;
        // A colour is its own fill (laid over the panel, in case it is see-through) and shows it is the one in hand by its rim.
        let fill = match chip.swatch {
            Some(col) => over(pal.panel, col),
            None => pal.panel.lerp_to_gamma(tone, 0.16).lerp_to_gamma(pal.raised, 0.6 * h).lerp_to_gamma(pal.accent, o),
        };
        let edge = pal.line_soft.lerp_to_gamma(pal.accent, o).lerp_to_gamma(pal.sunny_deep, h);
        let ink = pal.text.lerp_to_gamma(on_accent, o);
        p.add(shadow_shape(Rect::from_center_size(at, Vec2::splat(rad * 2.0)), rad, &soft(&pal.shadow_small, alpha * (0.7 + 0.5 * h.min(1.0)))));
        let width = 1.0 + 0.8 * h.min(1.0) + if chip.swatch.is_some() { 2.4 } else { 0.6 } * o;
        let wig = wiggle::TOOL.turned(s as f32 * 0.9);
        let amount = wiggle::springy(h);
        if landing && flown > 0.0 {
            // On its way to the middle it grows into the middle one's wiggle.
            let n = wiggle::segments(rad, wiggle::MIDDLE);
            wiggle::outline_blend(buf, at, (rad, wig, amount), (rad, wiggle::MIDDLE, 1.0), flown, n);
            wiggle::fill(p, at, buf, fade(fill, alpha));
            wiggle::rim(p, buf, Stroke::new(width, fade(edge, alpha)));
        } else if h > 0.0005 {
            // On its way to a wiggle (or back): the rim is drawn point by point, and the fill with it.
            wiggle::outline(buf, at, rad, wig, amount, wiggle::segments(rad, wig));
            wiggle::fill(p, at, buf, fade(fill, alpha));
            wiggle::rim(p, buf, Stroke::new(width, fade(edge, alpha)));
        } else {
            p.circle(at, rad, fade(fill, alpha), Stroke::new(width, fade(edge, alpha)));
        }
        if let (Some(m), Some(_)) = (chip.mark, chip.swatch) {
            // A small tag on its upper right says which of the two it is.
            let tag = at + Vec2::new(0.68, -0.68) * rad;
            p.circle(tag, 8.5 * scale, fade(pal.raised, alpha), Stroke::new(1.5, fade(pal.line, alpha)));
            p.text(tag, Align2::CENTER_CENTER, m.to_string(), tiny.clone(), fade(pal.text, alpha));
        }
        if chip.swatch.is_some() {
            return;
        }
        let icon_c = at - Vec2::new(0.0, 7.0 * scale);
        icons.paint_at_layer(ctx, p, &chip.icon, icon_c, (22.0 * scale).round().max(2.0), fade(tone_ink(pal, tone).lerp_to_gamma(on_accent, o), alpha));
        // A long name goes a size smaller before it is cut short.
        let words = [&small, &tiny, &wee].into_iter().find(|f| p.layout_no_wrap(chip.label.clone(), (*f).clone(), ink).size().x <= 52.0).unwrap_or(&wee);
        p.text(at + Vec2::new(0.0, 14.0 * scale), Align2::CENTER_CENTER, fit(p, &chip.label, words, 52.0), words.clone(), fade(ink, alpha));
    };
    for &s in &rest {
        place(s, &p, icons, &mut buf);
    }

    // The middle: a wiggled circle with what is in hand, or what the pointer is heading for.
    let swell = slot.map_or(0.0, |s| an.hover[s]).min(1.0);
    let shown = if sc.gone.is_some() { in_hand } else { slot.and_then(|s| chips.get(s)).and_then(Option::as_ref).or(in_hand) };
    let r = MIDDLE_R * (0.85 + 0.15 * c);
    let a = c;
    p.add(shadow_shape(Rect::from_center_size(centre, Vec2::splat(r * 2.0)), r, &soft(&pal.shadow_small, a)));
    let n = wiggle::segments(r, wiggle::MIDDLE);
    wiggle::outline(&mut buf, centre, r, wiggle::MIDDLE, 1.0, n);
    wiggle::fill(&p, centre, &buf, fade(pal.raised, a));
    wiggle::rim(&p, &buf, Stroke::new(1.5, fade(pal.line.lerp_to_gamma(pal.sunny_deep, swell), a)));
    if let Some(col) = shown.and_then(|ch| ch.swatch) {
        // The colour wheel's middle: the colour (the one in hand, or the one the pointer is heading for) with its name under it, and
        // colour B as a small dot on its rim.
        let disc = Rect::from_center_size(centre - Vec2::new(0.0, 7.0), Vec2::splat(MIDDLE_R * 1.0));
        p.circle(disc.center(), disc.width() / 2.0, fade(over(pal.raised, col), a), Stroke::new(1.5, fade(pal.line, a)));
        if let Some(b) = in_hand.and_then(|ch| ch.partner) {
            let at = disc.center() + Vec2::new(1.0, 1.0).normalized() * (disc.width() / 2.0 + 1.0);
            p.circle(at, 7.5, fade(over(pal.raised, b), a), Stroke::new(1.5, fade(pal.line, a)));
            p.text(at, Align2::CENTER_CENTER, "B", wee.clone(), fade(ink_on(over(pal.raised, b), pal.chosen_fg, Color32::WHITE), a));
        }
        if let Some(ch) = shown {
            p.text(centre + Vec2::new(0.0, 29.0), Align2::CENTER_CENTER, fit(&p, &ch.label, &tiny, MIDDLE_R * 1.7), tiny.clone(), fade(pal.text, a));
        }
    } else if let Some(ch) = shown {
        icons.paint_at_layer(ctx, &p, &ch.icon, centre - Vec2::new(0.0, 8.0), 28.0, fade(pal.text, a));
        p.text(centre + Vec2::new(0.0, 17.0), Align2::CENTER_CENTER, fit(&p, &ch.label, &small, MIDDLE_R * 1.7), small.clone(), fade(pal.text, a));
    }
    // A little honey bead on the middle one's rim, on the side the pointer is heading.
    if let Some(dir) = sc.aim {
        let bead = centre + dir * (MIDDLE_R + 6.0);
        p.circle(bead, 5.0 * c, fade(pal.sunny, c), Stroke::new(1.5, fade(pal.sunny_deep, c)));
    }
    // The picked place lands on the middle, over what was in hand.
    if let Some(s) = picked {
        place(s, &p, icons, &mut buf);
    }

    // What it will do, under the ring (it goes quickly once a pick is made).
    let under = centre + Vec2::new(0.0, reach + CHIP.y / 2.0 + 34.0);
    let chosen = slot.and_then(|s| chips.get(s)).and_then(Option::as_ref);
    let (words, ink) = match chosen {
        _ if sc.words.is_some() => (sc.words.clone().unwrap_or_default(), pal.text),
        Some(ch) if ch.swatch.is_some() => (format!("{}: {}", ch.label, if ch.on { "your colour A now, let go to keep it" } else { ch.tip.as_str() }), pal.text),
        Some(ch) if ch.on && ch.tool => (format!("{}: in hand now, let go to keep it", ch.label), pal.text),
        Some(ch) => (format!("{}: {}", ch.label, ch.tip), pal.text),
        None if sc.sticky => ("Click one, or press Esc to put it away".to_string(), pal.muted),
        None => ("Flick the way of one and let go".to_string(), pal.muted),
    };
    let a = c * gone.map_or(1.0, |g| 1.0 - motion::ease_out(g / 0.08));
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
    fn the_goodbye_scene_lasts_only_as_long_as_the_motion_and_remembers_how_far_open_it_was() {
        let bye = crate::app::wheel::Bye { centre: Pos2::new(100.0, 100.0), since: 1.0, picked: Some(3), at: 1.1 };
        let sc = Scene::leaving(&bye, 1.15, 1.0).expect("still going");
        assert!((sc.age - 0.1).abs() < 1e-9, "it had been open 0.1 s when it went");
        assert!((sc.gone.unwrap().0 - 0.05).abs() < 1e-9);
        assert_eq!((sc.slot, sc.gone.unwrap().1), (Some(3), Some(3)));
        assert!(Scene::leaving(&bye, 1.1 + motion::CLOSE_FOR + 0.01, 1.0).is_none(), "nothing lingers");
        // Slowed down for filming it lasts that much longer.
        assert!(Scene::leaving(&bye, 1.1 + motion::CLOSE_FOR + 0.01, 4.0).is_some());
        assert!(Scene::leaving(&bye, 1.0, 1.0).is_none(), "not before it went");
    }

    #[test]
    fn a_see_through_colour_is_laid_over_what_is_behind_it() {
        let bg = Color32::from_rgb(200, 100, 0);
        assert_eq!(over(bg, Color32::from_rgba_unmultiplied(0, 0, 0, 255)), Color32::from_rgb(0, 0, 0));
        assert_eq!(over(bg, Color32::from_rgba_unmultiplied(10, 20, 30, 0)), bg);
        assert_eq!(over(Color32::BLACK, Color32::from_rgba_unmultiplied(200, 100, 50, 128)), Color32::from_rgb(100, 50, 25));
    }

    #[test]
    fn writing_on_the_accent_colour_is_whichever_ink_reads_better() {
        let (dark, light) = (Color32::from_rgb(0x1d, 0x1b, 0x26), Color32::WHITE);
        // The dark theme's soft purple wants dark writing, the light theme's rust wants white.
        assert_eq!(ink_on(Color32::from_rgb(0x9b, 0x7b, 0xff), dark, light), dark);
        assert_eq!(ink_on(Color32::from_rgb(0xb0, 0x4f, 0x22), dark, light), light);
    }
}

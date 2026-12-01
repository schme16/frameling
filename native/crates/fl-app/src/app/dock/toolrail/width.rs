//! How wide the tool rail is (`src/ui/toolRailWidth.ts`). Pure, so it is held to goldens. The rail starts at its natural width (two
//! buttons across, or one in the one-per-group style); pulling its edge sets a width in pixels instead, kept per workspace. The width
//! decides how many buttons fit across, and how much of a group's name shows.

use super::arrange::builtin_group_names;
use crate::app::shell::theme::Look;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailSize {
    Small,
    Medium,
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailStyle {
    Two,
    Stacked,
}

/// The pixel sizes the rail works from: the size of a button, the room round them, and the gap between.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailSizes {
    pub look: Look,
    pub tool: f64,
    pub pad: f64,
    pub gap: f64,
}

pub fn rail_sizes(look: Look, size: RailSize) -> RailSizes {
    let (tool, pad, gap) = match (look, size) {
        (Look::Cosy, RailSize::Small) => (30.0, 14.0, 4.0),
        (Look::Cosy, RailSize::Medium) => (38.0, 18.0, 4.0),
        (Look::Cosy, RailSize::Large) => (46.0, 20.0, 4.0),
        (Look::Crisp, RailSize::Small) => (28.0, 12.0, 2.0),
        (Look::Crisp, RailSize::Medium) => (34.0, 14.0, 2.0),
        (Look::Crisp, RailSize::Large) => (42.0, 16.0, 2.0),
    };
    RailSizes { look, tool, pad, gap }
}

/// The widest the rail goes.
pub const RAIL_MAX: f64 = 280.0;
/// How far the keys move the edge: a step, and a big step with Shift.
pub const RAIL_STEP: f64 = 16.0;
pub const RAIL_BIG_STEP: f64 = 64.0;

/// The width the buttons alone give the rail: two across, or one for the one-per-group style.
pub fn buttons_rail_width(s: &RailSizes, style: RailStyle) -> f64 {
    if style == RailStyle::Stacked { s.tool + s.pad - 6.0 } else { s.tool * 2.0 + s.pad }
}

/// The width the rail starts at: the largest of the buttons, the Pixels | Vectors switch above them and, when the group names are
/// showing, the longest built-in name. The one-per-group style is one button wide.
pub fn natural_rail_width(s: &RailSizes, style: RailStyle, names: bool) -> f64 {
    let buttons = buttons_rail_width(s, style);
    if style == RailStyle::Stacked {
        return buttons;
    }
    buttons.max(switch_room(s.look)).max(if names { starting_names_room() } else { 0.0 })
}

// How wide a group name is. The names are in small capitals (10px, weight 800, letter-spacing 0.06em), so only the capitals matter.
// Each letter's width in em, measured in the app's own font (Nunito) with the letter-spacing in.
fn letter_em(c: char) -> Option<f64> {
    Some(match c {
        'A' => 0.814, 'B' => 0.756, 'C' => 0.745, 'D' => 0.834, 'E' => 0.666, 'F' => 0.631, 'G' => 0.803, 'H' => 0.841, 'I' => 0.358,
        'J' => 0.433, 'K' => 0.748, 'L' => 0.634, 'M' => 0.938, 'N' => 0.814, 'O' => 0.856, 'P' => 0.725, 'Q' => 0.856, 'R' => 0.756,
        'S' => 0.702, 'T' => 0.692, 'U' => 0.803, 'V' => 0.788, 'W' => 1.181, 'X' => 0.745, 'Y' => 0.692, 'Z' => 0.675, ' ' => 0.338,
        '.' => 0.32, ',' => 0.32, '-' => 0.5, '/' => 0.392, '&' => 0.806, '(' => 0.442, ')' => 0.442, '\'' => 0.317,
        _ => return None,
    })
}
const DIGIT_EM: f64 = 0.661;
/// What a character not in the table is taken to be: wide, so the room is never short.
const OTHER_EM: f64 = 0.9;
/// The name's font size in px, and the room its row takes either side of the words.
pub const HEAD_FONT: f64 = 10.0;
pub const HEAD_SIDES: f64 = 16.0;
/// A little over what is measured, because the page zoom rounds its text a touch differently.
const HEAD_SLACK: f64 = 1.02;

/// How wide a piece of a group name is, in px, as small capitals.
pub fn name_text_width(text: &str) -> f64 {
    let mut em = 0.0;
    for ch in text.to_uppercase().chars() {
        em += letter_em(ch).unwrap_or(if ch.is_ascii_digit() { DIGIT_EM } else { OTHER_EM });
    }
    (em * HEAD_FONT * HEAD_SLACK).ceil()
}

/// The width a name needs to sit on one line, with the room either side of it.
pub fn name_room(name: &str) -> f64 {
    name_text_width(name) + HEAD_SIDES
}

/// The width a name needs when it may take two lines: the best split between two words.
pub fn name_room_two_lines(name: &str) -> f64 {
    let words: Vec<&str> = name.split(|c| super::arrange::is_js_space(c)).filter(|w| !w.is_empty()).collect();
    if words.len() < 2 {
        return name_room(name);
    }
    let mut best = f64::INFINITY;
    for i in 1..words.len() {
        best = best.min(name_text_width(&words[..i].join(" ")).max(name_text_width(&words[i..].join(" "))));
    }
    best + HEAD_SIDES
}

/// The widest of the names, each on one line.
pub fn widest_name_room(names: &[String]) -> f64 {
    names.iter().fold(0.0, |w, n| w.max(name_room(n)))
}

/// The scrollbar the rail grows when its tools do not all fit the window's height.
pub const RAIL_SCROLLBAR: f64 = 10.0;

/// The room the rail starts with when names show: the longest built-in name on one line, and the scrollbar's room.
pub fn starting_names_room() -> f64 {
    RAIL_START_MAX.min(widest_name_room(&builtin_group_names()) + RAIL_SCROLLBAR)
}

/// The most a rail starts at, whatever the names.
pub const RAIL_START_MAX: f64 = 160.0;

// The Pixels | Vectors switch at the top of the rail: two buttons of equal width, each with its word in 12px weight 800.
fn switch_em(look: Look, c: char) -> f64 {
    match (look, c) {
        (Look::Cosy, 'P') => 0.664, (Look::Cosy, 'i') => 0.268, (Look::Cosy, 'x') => 0.56, (Look::Cosy, 'e') => 0.55, (Look::Cosy, 'l') => 0.334,
        (Look::Cosy, 's') => 0.493, (Look::Cosy, 'V') => 0.728, (Look::Cosy, 'c') => 0.48, (Look::Cosy, 't') => 0.405, (Look::Cosy, 'o') => 0.59,
        (Look::Cosy, 'r') => 0.413,
        (Look::Crisp, 'P') => 0.653, (Look::Crisp, 'i') => 0.284, (Look::Crisp, 'x') => 0.596, (Look::Crisp, 'e') => 0.602, (Look::Crisp, 'l') => 0.284,
        (Look::Crisp, 's') => 0.575, (Look::Crisp, 'V') => 0.77, (Look::Crisp, 'c') => 0.597, (Look::Crisp, 't') => 0.383, (Look::Crisp, 'o') => 0.62,
        (Look::Crisp, 'r') => 0.421,
        _ => OTHER_EM,
    }
}
/// The two words on the switch.
pub const SIDE_WORDS: [(&str, &str); 2] = [("pixel", "Pixels"), ("vector", "Vectors")];
/// The word's font size in px.
pub const SWITCH_FONT: f64 = 12.0;
/// What the switch takes around its two words, before the scrollbar.
pub const SWITCH_FRAME: f64 = 24.0;

/// How wide a word on the switch is, in px.
pub fn switch_word_width(word: &str, look: Look) -> f64 {
    let em: f64 = word.chars().map(|c| switch_em(look, c)).sum();
    (em * SWITCH_FONT * HEAD_SLACK).ceil()
}

/// The rail width the switch needs to show both words whole: the buttons share the width equally, so the wider word counts twice.
pub fn switch_room(look: Look) -> f64 {
    2.0 * SIDE_WORDS.iter().map(|w| switch_word_width(w.1, look)).fold(0.0, f64::max) + SWITCH_FRAME + RAIL_SCROLLBAR
}

/// The narrowest the rail goes: one button across, with its edges.
pub fn min_rail_width(s: &RailSizes) -> f64 {
    s.tool + s.pad - 6.0
}

/// JavaScript's `Math.round`: halves go up.
fn js_round(n: f64) -> f64 {
    (n + 0.5).floor()
}

/// A width held to the limits (whole pixels). Anything that is not a number is the narrowest.
pub fn clamp_rail_width(w: f64, s: &RailSizes) -> f64 {
    let n = if w.is_finite() { js_round(w) } else { 0.0 };
    min_rail_width(s).max(RAIL_MAX.min(n))
}

/// How wide the rail is to start with: the natural width, or the saved one held to the limits.
pub fn rail_width_now(saved: Option<f64>, s: &RailSizes, style: RailStyle, names: bool) -> f64 {
    match saved {
        None => natural_rail_width(s, style, names),
        Some(w) => clamp_rail_width(w, s),
    }
}

/// How many buttons fit across a group at a width, at least one.
pub fn buttons_across(width: f64, s: &RailSizes) -> usize {
    let n = ((width - s.pad + 2.0 * s.gap) / (s.tool + s.gap)).floor();
    if n.is_finite() { n.max(1.0) as usize } else { 1 }
}

/// The buttons across for the style: the one-per-group style has one button a group, whatever the width.
pub fn across_for(width: f64, s: &RailSizes, style: RailStyle) -> usize {
    if style == RailStyle::Stacked { 1 } else { buttons_across(width, s) }
}

/// One more (or fewer) button column of width.
pub fn column_step(s: &RailSizes) -> f64 {
    s.tool + s.gap
}

/// The width that shows every group name whole, but never less than the natural width.
pub fn fit_rail_width(wanted: f64, s: &RailSizes, style: RailStyle, names: bool) -> f64 {
    let w = if wanted.is_finite() { wanted.ceil() } else { 0.0 };
    clamp_rail_width(w.max(natural_rail_width(s, style, names)), s)
}

/// True when a width that is saved is not what a style would start at.
pub fn width_differs_from_style(saved: Option<f64>, s: &RailSizes, style: RailStyle, names: bool) -> bool {
    saved.is_some_and(|w| clamp_rail_width(w, s) != natural_rail_width(s, style, names))
}

/// What a saved width becomes once it is chosen: the natural width, or one close enough to it to be the same thing, is kept as "no
/// width" so the rail goes on following its style and button size.
pub fn chosen_rail_width(w: f64, s: &RailSizes, style: RailStyle, names: bool) -> Option<f64> {
    let c = clamp_rail_width(w, s);
    (c != natural_rail_width(s, style, names)).then_some(c)
}

/// A saved width from outside made safe: whole pixels between 20 and `RAIL_MAX`, or nothing.
pub fn clean_rail_width(v: &serde_json::Value) -> Option<f64> {
    let n = v.as_f64().filter(|n| n.is_finite())?;
    let n = js_round(n);
    if n >= 20.0 && n <= RAIL_MAX {
        Some(n)
    } else if n > RAIL_MAX {
        Some(RAIL_MAX)
    } else {
        None
    }
}

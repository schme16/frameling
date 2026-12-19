//! Colours, and what the Colours panel does with them: hex reading and writing, the picker's maths, the recent list, the swatch rules and the
//! two colour boxes, A and B. Ported from `src/canvas/colors.ts`, `src/canvas/paintKinds.ts` (the percent helpers), `src/ui/colour/ColourPicker.tsx`
//! (what a drag or a key does to the picker), `src/tools/recent.ts` and `src/tools/wells.ts`. No UI: held to `native/goldens/panels/colour.json`
//! (`test/native/panels.gen.test.ts`).

use crate::doc::uid;
use crate::store::UiState;
use serde_json::{json, Value};

/// Math.round: halves go up.
fn jround(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// 0 to 1 hue is degrees, saturation and brightness are 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    pub h: f64,
    pub s: f64,
    pub v: f64,
}

/// Reads `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` (the hash is optional, spaces round it are ignored). None for anything else.
pub fn parse_hex(text: &str) -> Option<[u8; 4]> {
    let t = text.trim();
    let t = t.strip_prefix('#').unwrap_or(t);
    if !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let digits: String = if (3..=4).contains(&t.len()) { t.chars().flat_map(|c| [c, c]).collect() } else { t.to_string() };
    if digits.len() != 6 && digits.len() != 8 {
        return None;
    }
    let n = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).unwrap_or(0);
    Some([n(0), n(2), n(4), if digits.len() == 8 { n(6) } else { 255 }])
}

fn h2(n: f64) -> String {
    format!("{:02x}", jround(n).clamp(0.0, 255.0) as u8)
}

/// `toHex`: lower case, with two more digits when it is see-through.
pub fn to_hex(r: f64, g: f64, b: f64, a: f64) -> String {
    let mut s = format!("#{}{}{}", h2(r), h2(g), h2(b));
    if a < 255.0 {
        s.push_str(&h2(a));
    }
    s
}

pub fn hsv_to_rgb(c: Hsv) -> [f64; 3] {
    let hh = (((c.h % 360.0) + 360.0) % 360.0) / 60.0;
    let i = hh.floor();
    let f = hh - i;
    let p = c.v * (1.0 - c.s);
    let q = c.v * (1.0 - c.s * f);
    let t = c.v * (1.0 - c.s * (1.0 - f));
    let v = c.v;
    let (r, g, b) = match (i as i64).rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [r * 255.0, g * 255.0, b * 255.0]
}

pub fn rgb_to_hsv(r: f64, g: f64, b: f64) -> Hsv {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let mut h = 0.0;
    if d != 0.0 {
        if max == r {
            h = ((g - b) / d) % 6.0;
        } else if max == g {
            h = (b - r) / d + 2.0;
        } else {
            h = (r - g) / d + 4.0;
        }
        h *= 60.0;
        if h < 0.0 {
            h += 360.0;
        }
    }
    Hsv { h, s: if max != 0.0 { d / max } else { 0.0 }, v: max }
}

pub fn hsv_to_hex(c: Hsv) -> String {
    let [r, g, b] = hsv_to_rgb(c);
    to_hex(r, g, b, 255.0)
}

pub fn hex_to_hsv(hex: &str) -> Option<Hsv> {
    parse_hex(hex).map(|c| rgb_to_hsv(c[0] as f64, c[1] as f64, c[2] as f64))
}

// ---------------------------------------------------------------- see-through

/// How solid a colour is, 0 (clear) to 255 (solid). Six digits, or anything unreadable, is solid.
pub fn alpha_byte(hex: &str) -> u8 {
    parse_hex(hex).map(|c| c[3]).unwrap_or(255)
}

pub fn has_alpha(hex: &str) -> bool {
    alpha_byte(hex) < 255
}

/// The colour without its see-through part. Unreadable text comes back as it was.
pub fn solid_of(hex: &str) -> String {
    parse_hex(hex).map(|c| to_hex(c[0] as f64, c[1] as f64, c[2] as f64, 255.0)).unwrap_or_else(|| hex.to_string())
}

/// The colour with a new see-through amount (0 to 255); fully solid comes out as six digits.
pub fn with_alpha(hex: &str, a: f64) -> String {
    let Some(c) = parse_hex(hex) else { return hex.to_string() };
    to_hex(c[0] as f64, c[1] as f64, c[2] as f64, jround(a).clamp(0.0, 255.0))
}

pub fn alpha_percent(hex: &str) -> f64 {
    jround(alpha_byte(hex) as f64 / 255.0 * 100.0)
}

pub fn with_alpha_percent(hex: &str, pct: f64) -> String {
    with_alpha(hex, pct.clamp(0.0, 100.0) / 100.0 * 255.0)
}

/// What someone typed or pasted into a colour box. `allow_alpha` false drops any see-through part.
pub fn read_colour_text(text: &str, allow_alpha: bool) -> Option<String> {
    let c = parse_hex(text)?;
    Some(to_hex(c[0] as f64, c[1] as f64, c[2] as f64, if allow_alpha { c[3] as f64 } else { 255.0 }))
}

/// True for text that is a whole colour (`#` then six or eight digits), which the hex box applies as you type.
pub fn is_whole_colour(text: &str) -> bool {
    let t = text.trim();
    let t = t.strip_prefix('#').unwrap_or(t);
    (t.len() == 6 || t.len() == 8) && t.chars().all(|c| c.is_ascii_hexdigit())
}

// ---------------------------------------------------------------- percent

pub fn clamp_percent(n: f64) -> f64 {
    jround(n).clamp(0.0, 100.0)
}

/// `parsePercent`: a number with an optional percent sign; None when it is not one.
pub fn parse_percent(text: &str) -> Option<f64> {
    let t = text.trim();
    let t = t.strip_suffix('%').map(str::trim_end).unwrap_or(t);
    let body = t.strip_prefix('-').unwrap_or(t);
    let (whole, frac) = match body.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (body, None),
    };
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if !digits(whole) || frac.is_some_and(|f| !digits(f)) {
        return None;
    }
    t.parse::<f64>().ok().map(clamp_percent)
}

pub fn nudge_percent(pct: f64, dir: i32, shift: bool) -> f64 {
    clamp_percent(pct + dir as f64 * if shift { 10.0 } else { 1.0 })
}

// ---------------------------------------------------------------- the picker

/// The picker's state: hue and saturation are kept here because greys and blacks have no hue of their own, so dragging down to black
/// does not throw the hue away. Every method says the colour to send out (a hex, with its see-through part when `alpha` is on).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picker {
    pub hsv: Hsv,
}

fn clamp01(n: f64) -> f64 {
    n.clamp(0.0, 1.0)
}

impl Picker {
    pub fn new(value: &str) -> Picker {
        Picker { hsv: hex_to_hsv(&solid_of(value)).unwrap_or(Hsv { h: 0.0, s: 0.0, v: 0.0 }) }
    }

    /// The colour changed from outside: follow it unless it is the one this picker already shows.
    pub fn follow(&mut self, value: &str) {
        let solid = solid_of(value);
        if !hsv_to_hex(self.hsv).eq_ignore_ascii_case(&solid) {
            if let Some(n) = hex_to_hsv(&solid) {
                self.hsv = n;
            }
        }
    }

    fn send(&mut self, n: Hsv, byte: f64, alpha: bool) -> String {
        self.hsv = n;
        let hex = hsv_to_hex(n);
        if alpha { with_alpha(&hex, byte) } else { hex }
    }

    /// A drag in the square: saturation is across, brightness is up. `x` and `y` are 0 to 1 from the top left.
    pub fn drag_square(&mut self, x: f64, y: f64, byte: u8, alpha: bool) -> String {
        self.send(Hsv { s: x, v: 1.0 - y, ..self.hsv }, byte as f64, alpha)
    }

    pub fn drag_hue(&mut self, x: f64, byte: u8, alpha: bool) -> String {
        self.send(Hsv { h: x * 360.0, ..self.hsv }, byte as f64, alpha)
    }

    /// A drag along the opacity strip: whole percents.
    pub fn drag_opacity(&mut self, x: f64) -> String {
        let b = jround(clamp01(x) * 100.0) * 2.55;
        self.send(self.hsv, b, true)
    }

    pub fn key_square(&mut self, dx: f64, dy: f64, shift: bool, byte: u8, alpha: bool) -> String {
        let d = if shift { 0.1 } else { 0.02 };
        self.send(Hsv { s: clamp01(self.hsv.s + dx * d), v: clamp01(self.hsv.v + dy * d), ..self.hsv }, byte as f64, alpha)
    }

    pub fn key_hue(&mut self, dir: i32, shift: bool, byte: u8, alpha: bool) -> String {
        let step = if shift { 20.0 } else { 4.0 };
        self.send(Hsv { h: (self.hsv.h + dir as f64 * step + 360.0) % 360.0, ..self.hsv }, byte as f64, alpha)
    }

    /// The opacity strip's keys: arrows by one percent (ten with Shift), Home and End. `pct` is the percent now.
    pub fn key_opacity(&mut self, pct: f64, to: OpacityKey, shift: bool) -> String {
        let step = if shift { 10.0 } else { 1.0 };
        let next = match to {
            OpacityKey::Less => pct - step,
            OpacityKey::More => pct + step,
            OpacityKey::Home => 0.0,
            OpacityKey::End => 100.0,
        };
        self.send(self.hsv, next.clamp(0.0, 100.0) / 100.0 * 255.0, true)
    }

    /// A typed percent.
    pub fn set_opacity(&mut self, pct: f64) -> String {
        self.send(self.hsv, clamp_percent(pct) / 100.0 * 255.0, true)
    }

    /// A colour typed into the hex box.
    pub fn set_hex(&mut self, hex: &str, alpha: bool) -> String {
        let n = hex_to_hsv(hex).unwrap_or(self.hsv);
        self.send(n, if alpha { alpha_byte(hex) as f64 } else { 255.0 }, alpha)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpacityKey {
    Less,
    More,
    Home,
    End,
}

// ---------------------------------------------------------------- the kinds row

pub const TILE_WIDTH: f64 = 40.0;
pub const TILE_GAP: f64 = 4.0;

/// How many tiles go on a line: all of them, or three to a line when the panel is narrow (`tileColumns`).
pub fn tile_columns(inner_width: f64, tiles: usize) -> usize {
    let below = tiles as f64 * TILE_WIDTH + (tiles as f64 - 1.0) * TILE_GAP;
    if inner_width >= below { tiles } else { tiles.min(3) }
}

// ---------------------------------------------------------------- recent colours

/// How many recent colours are kept.
pub const RECENT_MAX: usize = 8;

/// `noteColorUsed`: the colour goes to the front, lower case, once, and the list keeps eight.
pub fn note_colour_used(list: &[String], colour: &str) -> Vec<String> {
    let c = colour.to_lowercase();
    if list.first() == Some(&c) {
        return list.to_vec();
    }
    let mut out = vec![c.clone()];
    out.extend(list.iter().filter(|x| **x != c).cloned());
    out.truncate(RECENT_MAX);
    out
}

/// What is read back from the saved list: only the strings, at most eight.
pub fn recent_from_json(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).take(RECENT_MAX).collect()).unwrap_or_default()
}

// ---------------------------------------------------------------- swatches

/// "This drawing": the swatches belong to the drawing.
pub fn swatches_where(_count: usize) -> &'static str {
    "This drawing"
}

pub fn swatches_count(count: usize) -> String {
    if count == 1 { ", 1 colour".to_string() } else { format!(", {count} colours") }
}

/// True when a swatch already holds this colour (the add button is off then).
pub fn has_swatch(swatches: &[Value], colour: &str) -> bool {
    swatches.iter().any(|s| s.get("color").and_then(Value::as_str).is_some_and(|c| c.eq_ignore_ascii_case(colour)))
}

/// The swatch a click on the add button makes: named by its own colour.
pub fn new_swatch(colour: &str) -> Value {
    json!({"id": uid("s"), "name": colour, "color": colour})
}

// ---------------------------------------------------------------- the two colour boxes, A and B
//
// Colour A is what you paint with: the brush, pencil and lines, the paint bucket, and the inside of a new shape. Colour B is the second
// colour: the outline of a new shape, and what a right-click paints with in the Pixel workspace. X swaps them. The stored fields keep their
// old names (`color` and `stroke_on` are box A; `fill_color` is box B, and the well ids "stroke" and "fill" are A and B), so saved
// settings and plugins carry on working.

/// The well id of box A.
pub const WELL_A: &str = "stroke";
/// The well id of box B.
pub const WELL_B: &str = "fill";

/// Colour A, or None when it is set to none.
pub fn colour_a(ui: &UiState) -> Option<String> {
    ui.stroke_on.then(|| ui.color.clone())
}

/// Colour B, or None when it is set to none.
pub fn colour_b(ui: &UiState) -> Option<String> {
    ui.fill_color.clone().filter(|c| !c.is_empty())
}

/// The starting pair: black for A and white for B (the Starting colours preference can bring back the older pair). The app puts it
/// in at launch; the store's own first state stays as the recorded goldens have it.
pub const START_A: &str = "#000000";
pub const START_B: &str = "#ffffff";
/// The older pair: a dark ink for A and the highlight colour for B (Shift+D used the theme's own).
pub const DEFAULT_FILL: &str = "#ffc94a";
pub const DEFAULT_STROKE: &str = "#1d1b26";

/// The pair the Starting colours preference names, as A and B. `classic` is the dark ink with the theme's highlight; anything else is
/// black and white.
pub fn start_pair(kind: &str, theme_fill: &str) -> (String, String) {
    if kind == "classic" {
        (DEFAULT_STROKE.to_string(), theme_fill.to_string())
    } else {
        (START_A.to_string(), START_B.to_string())
    }
}

/// The colour in the box that is in front, or None when it is set to none.
pub fn active_colour(ui: &UiState) -> Option<String> {
    if ui.active_well == "fill" { ui.fill_color.clone() } else if ui.stroke_on { Some(ui.color.clone()) } else { None }
}

/// The box a tool paints with (`wellForTool`): the brush, pencil, lines and the paint bucket all paint with colour A, so picking one brings box A to
/// the front and a swatch click then changes the colour about to be painted with. The other tools leave the boxes alone, and so does every tool in the
/// Pixel workspace, where the same two boxes sit in the Palette panel.
pub fn well_for_tool(tool: &str, paint_wells: bool) -> Option<&'static str> {
    if paint_wells {
        return None;
    }
    match tool {
        "fill" | "brush" | "pencil" | "line" | "shade" | "dither" => Some(WELL_A),
        _ => None,
    }
}

/// The inside and the outline a new shape gets (None is none): the inside is colour A and the outline is colour B.
pub fn shape_colours(ui: &UiState) -> (Option<String>, Option<String>) {
    (colour_a(ui), colour_b(ui))
}

/// Sets the colour of the box in front, and turns "none" off for it. False when nothing changed.
pub fn set_active_colour(ui: &mut UiState, c: &str) -> bool {
    if ui.active_well == "fill" {
        if ui.fill_color.as_deref() == Some(c) {
            return false;
        }
        ui.fill_color = Some(c.to_string());
    } else {
        if ui.color == c && ui.stroke_on {
            return false;
        }
        ui.color = c.to_string();
        ui.stroke_on = true;
    }
    true
}

/// Shift+X: bring the other box to the front (the picker and swatches then change that one).
pub fn toggle_well(ui: &mut UiState) {
    ui.active_well = if ui.active_well == "fill" { "stroke" } else { "fill" }.to_string();
}

/// X: swap colours A and B. A of none makes B none, and B of none makes A none.
pub fn swap_colours(ui: &mut UiState) {
    let fill = if ui.stroke_on { Some(ui.color.clone()) } else { None };
    let stroke = ui.fill_color.clone();
    ui.fill_color = fill;
    ui.stroke_on = stroke.is_some();
    if let Some(s) = stroke {
        ui.color = s;
    }
}

/// Shift+D: the starting pair, A then B (what the Starting colours preference says).
pub fn reset_colours(ui: &mut UiState, a: &str, b: &str) {
    ui.fill_color = Some(b.to_string());
    ui.color = a.to_string();
    ui.stroke_on = true;
}

/// /: the box in front becomes none.
pub fn set_active_none(ui: &mut UiState) {
    if ui.active_well == "fill" {
        ui.fill_color = None;
    } else {
        ui.stroke_on = false;
    }
}

/// What the picker works on: the box in front, or colour A when that box is none, so the picker has somewhere to start.
pub fn picker_colour(ui: &UiState) -> String {
    active_colour(ui).unwrap_or_else(|| ui.color.clone())
}

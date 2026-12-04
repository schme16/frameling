//! Pixel text, worked out with no canvas (`src/text/pixel/font.ts`): which font pixels a piece of text is made of, where each letter
//! sits, and where the caret and the selection go. Everything is in whole art pixels (cells), so the result lands on the grid and never
//! needs smoothing. Text indexes count characters (the TypeScript counts UTF-16 units: the same for everything the fonts draw).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::pixel_font::{CLASSIC, TINY};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFont {
    Classic,
    Tiny,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelAlign {
    Left,
    Center,
    Right,
}

pub struct PixelFontInfo {
    pub id: &'static str,
    pub name: &'static str,
    /// Plain words for the picker.
    pub blurb: &'static str,
    /// Rows a capital letter takes.
    pub cap: i64,
    /// Rows tails (g, j, p, q, y) hang below the baseline.
    pub below: i64,
    /// Rows from one line to the next, before the line spacing setting.
    pub pitch: i64,
    /// Empty columns between letters.
    pub gap: i64,
    /// Small letters are drawn as capitals.
    pub caps_only: bool,
}

pub static PIXEL_FONTS: [PixelFontInfo; 2] = [
    PixelFontInfo { id: "classic", name: "Classic", blurb: "5 by 7, with capitals and small letters", cap: 7, below: 2, pitch: 10, gap: 1, caps_only: false },
    PixelFontInfo { id: "tiny", name: "Tiny", blurb: "3 by 5, capitals only, for the smallest labels", cap: 5, below: 1, pitch: 7, gap: 1, caps_only: true },
];

impl PixelFont {
    pub fn of(id: &str) -> PixelFont {
        if id == "tiny" { PixelFont::Tiny } else { PixelFont::Classic }
    }
    pub fn info(self) -> &'static PixelFontInfo {
        &PIXEL_FONTS[self as usize]
    }
    fn table(self) -> &'static [(&'static str, &'static str)] {
        match self {
            PixelFont::Classic => CLASSIC,
            PixelFont::Tiny => TINY,
        }
    }
    fn entry(self, ch: &str) -> Option<&'static str> {
        self.table().iter().find(|(k, _)| *k == ch).map(|(_, v)| *v)
    }
}

/// How new pixel text looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelTextStyle {
    pub font: PixelFont,
    /// Art pixels per font pixel (whole numbers: 1 is the font as drawn, 2 is double).
    pub scale: i64,
    /// Every font pixel gets one more beside it.
    pub bold: bool,
    /// Extra empty columns between letters, in font pixels.
    pub spacing: i64,
    /// Extra (or fewer, when negative) rows between lines, in font pixels.
    pub line_gap: i64,
    pub align: PixelAlign,
}

pub const DEFAULT_PIXEL_TEXT: PixelTextStyle = PixelTextStyle { font: PixelFont::Classic, scale: 1, bold: false, spacing: 0, line_gap: 0, align: PixelAlign::Left };

pub const MIN_SCALE: i64 = 1;
pub const MAX_SCALE: i64 = 8;
pub const MAX_SPACING: i64 = 6;
pub const MIN_LINE_GAP: i64 = -2;
pub const MAX_LINE_GAP: i64 = 10;

impl PixelTextStyle {
    /// Every field in range.
    pub fn clean(self) -> PixelTextStyle {
        PixelTextStyle { scale: self.scale.clamp(MIN_SCALE, MAX_SCALE), spacing: self.spacing.clamp(0, MAX_SPACING), line_gap: self.line_gap.clamp(MIN_LINE_GAP, MAX_LINE_GAP), ..self }
    }

    /// Read from saved JSON, anything odd falling back to the default.
    pub fn from_json(v: &serde_json::Value) -> PixelTextStyle {
        let d = DEFAULT_PIXEL_TEXT;
        let whole = |k: &str, lo: i64, hi: i64, d: i64| v.get(k).and_then(serde_json::Value::as_f64).filter(|x| x.is_finite()).map(|x| (x.round() as i64).clamp(lo, hi)).unwrap_or(d);
        PixelTextStyle {
            font: PixelFont::of(v.get("font").and_then(serde_json::Value::as_str).unwrap_or("")),
            scale: whole("scale", MIN_SCALE, MAX_SCALE, d.scale),
            bold: v.get("bold").and_then(serde_json::Value::as_bool).unwrap_or(d.bold),
            spacing: whole("spacing", 0, MAX_SPACING, d.spacing),
            line_gap: whole("lineGap", MIN_LINE_GAP, MAX_LINE_GAP, d.line_gap),
            align: match v.get("align").and_then(serde_json::Value::as_str) {
                Some("center") => PixelAlign::Center,
                Some("right") => PixelAlign::Right,
                _ => PixelAlign::Left,
            },
        }
    }

    pub fn to_json(self) -> serde_json::Value {
        serde_json::json!({
            "font": self.font.info().id, "scale": self.scale, "bold": self.bold, "spacing": self.spacing, "lineGap": self.line_gap,
            "align": match self.align { PixelAlign::Left => "left", PixelAlign::Center => "center", PixelAlign::Right => "right" },
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    /// Columns.
    pub w: i64,
    /// Rows down from the top of a capital.
    pub top: i64,
    /// One number per row, bit `c` set when column `c` is a pixel.
    pub rows: Vec<i64>,
}

/// Reads one `top|row/row` entry. None for a table entry that is not well formed.
pub fn parse_glyph(spec: &str) -> Option<Glyph> {
    let bar = spec.find('|').filter(|b| *b >= 1)?;
    let top: i64 = spec[..bar].parse().ok().filter(|t| *t >= 0)?;
    let rows: Vec<&str> = spec[bar + 1..].split('/').collect();
    let w = rows[0].chars().count() as i64;
    if w < 1 || rows.iter().any(|r| r.chars().count() as i64 != w || r.chars().any(|c| c != '#' && c != '.')) {
        return None;
    }
    Some(Glyph { w, top, rows: rows.iter().map(|r| r.chars().enumerate().fold(0i64, |n, (i, c)| if c == '#' { n | (1 << i) } else { n })).collect() })
}

fn simpler(ch: &str) -> Option<&'static str> {
    Some(match ch {
        "\u{2018}" | "\u{2019}" => "'",
        "\u{201C}" | "\u{201D}" => "\"",
        "\u{2013}" | "\u{2014}" | "\u{2212}" => "-",
        "\u{2026}" => ".",
        "\u{00A0}" | "\t" => " ",
        "ß" => "s",
        "æ" => "e",
        "Æ" => "E",
        "ø" => "o",
        "Ø" => "O",
        "đ" => "d",
        "ł" => "l",
        "Ł" => "L",
        _ => return None,
    })
}

/// A letter taken apart (NFD) with its combining marks (U+0300 to U+036F) left off: e for é.
fn without_accents(s: &str) -> String {
    icu_normalizer::DecomposingNormalizer::new_nfd().normalize(s).chars().filter(|c| !('\u{300}'..='\u{36F}').contains(c)).collect()
}

/// The character a letter is drawn as: itself, or its plain cousin (e for é, a quote mark for a curly one).
pub fn drawn_as(font: PixelFont, ch: &str) -> String {
    if font.entry(ch).is_some() {
        return ch.to_string();
    }
    let simple = match simpler(ch) {
        Some(s) => s.to_string(),
        None => without_accents(ch),
    };
    if font.entry(&simple).is_some() {
        return simple;
    }
    if font.info().caps_only && font.entry(&simple.to_uppercase()).is_some() {
        return simple.to_uppercase();
    }
    "?".to_string()
}

static CACHE: OnceLock<Mutex<HashMap<(u8, String), Glyph>>> = OnceLock::new();

pub fn glyph_for(font: PixelFont, ch: &str) -> Glyph {
    let drawn = drawn_as(font, ch);
    let key = (font as u8, drawn.clone());
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(g) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return g.clone();
    }
    let g = font.entry(&drawn).and_then(parse_glyph).unwrap_or(Glyph { w: 1, top: 0, rows: vec![1] });
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(key, g.clone());
    g
}

/// True when the font has a picture for this letter (otherwise it draws a question mark in its place).
pub fn has_glyph(font: PixelFont, ch: &str) -> bool {
    drawn_as(font, ch) != "?" || ch == "?"
}

/// A run of pixels on one row, in cells from the anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRect {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelChar {
    /// Where the letter is in the text.
    pub index: usize,
    /// Left edge in cells from the anchor, and how far the caret moves past it.
    pub x: i64,
    pub adv: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelLine {
    /// First and one past the last character of the line in the text.
    pub start: usize,
    pub end: usize,
    /// Top of the line in cells from the anchor.
    pub y: i64,
    /// Where the line starts and how wide the drawn letters are, in cells from the anchor.
    pub x: i64,
    pub w: i64,
    pub chars: Vec<PixelChar>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelLayout {
    /// The pixels, as runs.
    pub rects: Vec<PixelRect>,
    pub lines: Vec<PixelLine>,
    /// The block the text fills, in cells from the anchor.
    pub box_: PixelRect,
    /// Height of one caret, in cells.
    pub caret_h: i64,
    /// Rows between lines, in cells.
    pub pitch: i64,
    pub scale: i64,
}

/// Lays text out. Cells are measured from the anchor (the cell that was clicked): the text starts there, is centred on it or ends at it.
pub fn layout_pixel_text(text: &str, style: &PixelTextStyle) -> PixelLayout {
    let st = style.clean();
    let font = st.font.info();
    let sc = st.scale;
    let pitch_f = (font.pitch + st.line_gap).max(1);
    let step_gap = font.gap + st.spacing;
    let norm = text.replace("\r\n", "\n").replace('\r', "\n");

    struct Pass {
        start: usize,
        end: usize,
        chars: Vec<(usize, String, i64, i64)>,
        drawn: i64,
    }
    let mut passes: Vec<Pass> = Vec::new();
    let mut at = 0usize;
    for line in norm.split('\n') {
        let mut chars = Vec::new();
        let (mut x, mut i) = (0i64, 0usize);
        for ch in line.chars() {
            let s = ch.to_string();
            let g = glyph_for(st.font, &s);
            let adv = g.w + if st.bold { 1 } else { 0 } + step_gap;
            chars.push((at + i, s, x, adv));
            x += adv;
            i += 1;
        }
        let n = line.chars().count();
        passes.push(Pass { start: at, end: at + n, chars, drawn: (x - step_gap).max(0) });
        at += n + 1;
    }
    let block_f = passes.iter().map(|p| p.drawn).max().unwrap_or(0).max(0);
    let shift_f = match st.align {
        PixelAlign::Center => block_f / 2,
        PixelAlign::Right => block_f,
        PixelAlign::Left => 0,
    };
    let mut rects = Vec::new();
    let mut lines = Vec::new();
    for (li, p) in passes.iter().enumerate() {
        let off_f = match st.align {
            PixelAlign::Center => (block_f - p.drawn).div_euclid(2),
            PixelAlign::Right => block_f - p.drawn,
            PixelAlign::Left => 0,
        } - shift_f;
        let top_f = li as i64 * pitch_f;
        for (_, ch, cx, _) in &p.chars {
            let g = glyph_for(st.font, ch);
            for (r, bits) in g.rows.iter().enumerate() {
                let b = if st.bold { bits | (bits << 1) } else { *bits };
                let mut col = 0;
                while col < g.w + 1 {
                    if b & (1 << col) == 0 {
                        col += 1;
                        continue;
                    }
                    let mut end = col;
                    while b & (1 << (end + 1)) != 0 {
                        end += 1;
                    }
                    rects.push(PixelRect { x: (off_f + cx + col) * sc, y: (top_f + g.top + r as i64) * sc, w: (end - col + 1) * sc, h: sc });
                    col = end + 1;
                }
            }
        }
        lines.push(PixelLine {
            start: p.start,
            end: p.end,
            y: top_f * sc,
            x: off_f * sc,
            w: p.drawn * sc,
            chars: p.chars.iter().map(|(index, _, cx, adv)| PixelChar { index: *index, x: (off_f + cx) * sc, adv: adv * sc }).collect(),
        });
    }
    let h_f = (passes.len() as i64 - 1) * pitch_f + font.cap + font.below;
    PixelLayout { rects, lines, box_: PixelRect { x: if shift_f != 0 { -shift_f * sc } else { 0 }, y: 0, w: block_f * sc, h: h_f * sc }, caret_h: (font.cap + font.below) * sc, pitch: pitch_f * sc, scale: sc }
}

fn line_of(l: &PixelLayout, index: usize) -> &PixelLine {
    l.lines.iter().find(|ln| index >= ln.start && index <= ln.end).unwrap_or_else(|| l.lines.last().expect("a layout has a line"))
}

/// Where the caret sits for a text index: a thin bar the height of a line, in cells from the anchor.
pub fn caret_rect(l: &PixelLayout, index: usize) -> PixelRect {
    let ln = line_of(l, index);
    let x = match ln.chars.iter().find(|k| k.index >= index) {
        Some(c) => c.x,
        None => ln.chars.last().map(|c| c.x + c.adv).unwrap_or(ln.x),
    };
    PixelRect { x, y: ln.y, w: l.scale.max(1), h: l.caret_h }
}

/// The boxes a selection from `a` to `b` covers, one per line it touches.
pub fn selection_rects(l: &PixelLayout, a: usize, b: usize) -> Vec<PixelRect> {
    let (lo, hi) = (a.min(b), a.max(b));
    if lo == hi {
        return Vec::new();
    }
    let mut out = Vec::new();
    for ln in &l.lines {
        let (from, to) = (lo.max(ln.start), hi.min(ln.end));
        let crosses = hi > ln.end && lo <= ln.end;
        if to <= from && !crosses {
            continue;
        }
        let x0 = caret_rect(l, from).x;
        let x1 = if to > from { caret_rect(l, to).x } else { x0 };
        out.push(PixelRect { x: x0, y: ln.y, w: l.scale.max(x1 - x0 + if crosses { l.scale * 2 } else { 0 }), h: l.caret_h });
    }
    out
}

/// The text index nearest a point (in cells from the anchor): the line by its height, then the gap between letters by its left or right half.
pub fn index_at(l: &PixelLayout, x: i64, y: i64) -> usize {
    let n = l.lines.len() as i64;
    let li = ((y as f64 / l.pitch.max(1) as f64).floor() as i64).clamp(0, n - 1);
    let ln = &l.lines[li as usize];
    for c in &ln.chars {
        if (x as f64) < c.x as f64 + c.adv as f64 / 2.0 {
            return c.index;
        }
    }
    ln.end
}

/// True when the point is inside the block the text fills (with a cell or two of give, so a click near the edge still counts).
pub fn inside_text(l: &PixelLayout, x: i64, y: i64, slack: i64) -> bool {
    let b = l.box_;
    x >= b.x - slack && x < b.x + b.w.max(l.scale) + slack && y >= b.y - slack && y < b.y + b.h + slack
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_is_its_pixels() {
        let l = layout_pixel_text("I", &DEFAULT_PIXEL_TEXT);
        // I is three wide: a bar, a stem of five, a bar.
        assert_eq!(l.box_.w, 3);
        assert_eq!(l.rects.len(), 7);
        assert_eq!(l.caret_h, 9);
    }
}

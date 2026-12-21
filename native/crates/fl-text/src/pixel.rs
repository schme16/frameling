//! Pixel text, worked out with no canvas (`src/text/pixel/font.ts`): which font pixels a piece of text is made of, where each letter
//! sits, and where the caret and the selection go. Everything is in whole art pixels (cells), so the result lands on the grid and never
//! needs smoothing. Text indexes count characters (the TypeScript counts UTF-16 units: the same for everything the fonts draw).

use crate::parts::{Look, Part};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::pixel_font::{CLASSIC, TINY};

/// A font for pixel text: one of the two little built-in pixel fonts, or any other font by its name (one Frameling ships or one on
/// this computer), turned into pixels by `pixel_outline`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PixelFont {
    Classic,
    Tiny,
    Outline(String),
}

/// The two built-in fonts, which are drawn from their own tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bitfont {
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
    /// The font a saved name means: `classic`, `tiny`, or any other name as a font of that name. Empty or missing is Classic.
    pub fn of(id: &str) -> PixelFont {
        let t = id.trim();
        match t.to_lowercase().as_str() {
            "" | "classic" => PixelFont::Classic,
            "tiny" => PixelFont::Tiny,
            _ => PixelFont::Outline(t.chars().take(200).collect()),
        }
    }

    /// What is saved: `classic`, `tiny` or the font's name.
    pub fn id(&self) -> &str {
        match self {
            PixelFont::Classic => "classic",
            PixelFont::Tiny => "tiny",
            PixelFont::Outline(n) => n,
        }
    }

    /// The name the picker shows.
    pub fn name(&self) -> &str {
        match self {
            PixelFont::Outline(n) => n,
            _ => self.info().map(|i| i.name).unwrap_or(""),
        }
    }

    /// One of the two built-in pixel fonts.
    pub fn is_builtin(&self) -> bool {
        !matches!(self, PixelFont::Outline(_))
    }

    /// A built-in font's sizes (None for any other font).
    pub fn info(&self) -> Option<&'static PixelFontInfo> {
        self.bit().map(|b| b.info())
    }

    fn bit(&self) -> Option<Bitfont> {
        match self {
            PixelFont::Classic => Some(Bitfont::Classic),
            PixelFont::Tiny => Some(Bitfont::Tiny),
            PixelFont::Outline(_) => None,
        }
    }
}

impl Bitfont {
    fn info(self) -> &'static PixelFontInfo {
        &PIXEL_FONTS[self as usize]
    }
    fn table(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Bitfont::Classic => CLASSIC,
            Bitfont::Tiny => TINY,
        }
    }
    fn entry(self, ch: &str) -> Option<&'static str> {
        self.table().iter().find(|(k, _)| *k == ch).map(|(_, v)| *v)
    }
}

/// How new pixel text looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelTextStyle {
    pub font: PixelFont,
    /// Art pixels per font pixel for the built-in fonts (whole numbers: 1 is the font as drawn, 2 is double).
    pub scale: i64,
    /// The size of any other font, in art pixels (its em, as a font size is everywhere else).
    pub size: i64,
    /// Every font pixel gets one more beside it (the built-in fonts); any other font uses its bold.
    pub bold: bool,
    /// Any other font leans (its italic, or the letters sheared when it has none). The built-in fonts don't lean.
    pub italic: bool,
    /// Extra empty columns between letters, in font pixels.
    pub spacing: i64,
    /// Extra (or fewer, when negative) rows between lines, in font pixels.
    pub line_gap: i64,
    pub align: PixelAlign,
}

pub const DEFAULT_PIXEL_TEXT: PixelTextStyle = PixelTextStyle { font: PixelFont::Classic, scale: 1, size: DEFAULT_SIZE, bold: false, italic: false, spacing: 0, line_gap: 0, align: PixelAlign::Left };

pub const MIN_SCALE: i64 = 1;
/// As big as a built-in font goes, so words on art that was scaled up keep their look. The sliders stop at `SLIDER_SCALE`.
pub const MAX_SCALE: i64 = 64;
pub const SLIDER_SCALE: i64 = 8;
/// Sizes of any other font, in art pixels.
pub const MIN_SIZE: i64 = 4;
pub const MAX_SIZE: i64 = 256;
pub const DEFAULT_SIZE: i64 = 16;
pub const MAX_SPACING: i64 = 6;
pub const MIN_LINE_GAP: i64 = -2;
pub const MAX_LINE_GAP: i64 = 10;

impl PixelTextStyle {
    /// Every field in range.
    pub fn clean(&self) -> PixelTextStyle {
        PixelTextStyle { scale: self.scale.clamp(MIN_SCALE, MAX_SCALE), size: self.size.clamp(MIN_SIZE, MAX_SIZE), spacing: self.spacing.clamp(0, MAX_SPACING), line_gap: self.line_gap.clamp(MIN_LINE_GAP, MAX_LINE_GAP), ..self.clone() }
    }

    /// Bigger or smaller by one step: the scale for a built-in font, a pixel (or more, for big sizes) for any other.
    pub fn bigger(&mut self, by: i64) {
        if self.font.is_builtin() {
            self.scale = (self.scale + by).clamp(MIN_SCALE, MAX_SCALE);
        } else {
            let step = if self.size >= 48 { 4 } else if self.size >= 24 { 2 } else { 1 };
            self.size = (self.size + by * step).clamp(MIN_SIZE, MAX_SIZE);
        }
    }

    /// Whether `bigger(by)` would change anything.
    pub fn can_grow(&self, by: i64) -> bool {
        let mut t = self.clone();
        t.bigger(by);
        t != *self
    }

    /// Read from saved JSON, anything odd falling back to the default.
    pub fn from_json(v: &serde_json::Value) -> PixelTextStyle {
        let d = DEFAULT_PIXEL_TEXT;
        let whole = |k: &str, lo: i64, hi: i64, d: i64| v.get(k).and_then(serde_json::Value::as_f64).filter(|x| x.is_finite()).map(|x| (x.round() as i64).clamp(lo, hi)).unwrap_or(d);
        PixelTextStyle {
            font: PixelFont::of(v.get("font").and_then(serde_json::Value::as_str).unwrap_or("")),
            scale: whole("scale", MIN_SCALE, MAX_SCALE, d.scale),
            size: whole("size", MIN_SIZE, MAX_SIZE, d.size),
            bold: v.get("bold").and_then(serde_json::Value::as_bool).unwrap_or(d.bold),
            italic: v.get("italic").and_then(serde_json::Value::as_bool).unwrap_or(d.italic),
            spacing: whole("spacing", 0, MAX_SPACING, d.spacing),
            line_gap: whole("lineGap", MIN_LINE_GAP, MAX_LINE_GAP, d.line_gap),
            align: match v.get("align").and_then(serde_json::Value::as_str) {
                Some("center") => PixelAlign::Center,
                Some("right") => PixelAlign::Right,
                _ => PixelAlign::Left,
            },
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "font": self.font.id(), "scale": self.scale, "size": self.size, "bold": self.bold, "italic": self.italic, "spacing": self.spacing, "lineGap": self.line_gap,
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
fn drawn_as(font: Bitfont, ch: &str) -> String {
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

fn glyph_for(font: Bitfont, ch: &str) -> Glyph {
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

/// True when a built-in font has a picture for this letter (otherwise it draws a question mark in its place). Any other font is
/// asked nothing here: a letter it lacks comes from a font that has it, as everywhere else.
pub fn has_glyph(font: &PixelFont, ch: &str) -> bool {
    match font.bit() {
        Some(b) => drawn_as(b, ch) != "?" || ch == "?",
        None => true,
    }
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
    /// How tall its caret is (lines with bigger letters are taller).
    pub h: i64,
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
    /// The colour each rect is drawn in when its words have one of their own (None: the text's colour). Empty when none do.
    pub inks: Vec<Option<String>>,
}

impl PixelLayout {
    /// The colour rect `i` is drawn in, the text's own being `base`.
    pub fn ink<'a>(&'a self, i: usize, base: &'a str) -> &'a str {
        self.inks.get(i).and_then(|c| c.as_deref()).unwrap_or(base)
    }
}

/// Lays text out. Cells are measured from the anchor (the cell that was clicked): the text starts there, is centred on it or ends at it.
pub fn layout_pixel_text(text: &str, style: &PixelTextStyle) -> PixelLayout {
    let st = style.clean();
    let Some(bit) = st.font.bit() else { return crate::pixel_outline::layout(text, &st) };
    let font = bit.info();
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
            let g = glyph_for(bit, &s);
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
            let g = glyph_for(bit, ch);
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
            h: (font.cap + font.below) * sc,
            chars: p.chars.iter().map(|(index, _, cx, adv)| PixelChar { index: *index, x: (off_f + cx) * sc, adv: adv * sc }).collect(),
        });
    }
    let h_f = (passes.len() as i64 - 1) * pitch_f + font.cap + font.below;
    PixelLayout { rects, lines, box_: PixelRect { x: if shift_f != 0 { -shift_f * sc } else { 0 }, y: 0, w: block_f * sc, h: h_f * sc }, caret_h: (font.cap + font.below) * sc, pitch: pitch_f * sc, scale: sc, inks: Vec::new() }
}

/// The style a part of a text is drawn in: the text's own with the part's look over it.
pub fn style_with(base: &PixelTextStyle, look: &Look) -> PixelTextStyle {
    let mut st = base.clone();
    if let Some(f) = &look.font {
        st.font = PixelFont::of(f);
    }
    if let Some(v) = look.size {
        st.size = v.round() as i64;
    }
    if let Some(v) = look.scale {
        st.scale = v.round() as i64;
    }
    if let Some(v) = look.bold {
        st.bold = v;
    }
    if let Some(v) = look.italic {
        st.italic = v;
    }
    st.clean()
}

/// The look a style has, as a part's is measured against it.
pub fn look_of(st: &PixelTextStyle) -> Look {
    Look { font: Some(st.font.id().to_string()), size: Some(st.size as f64), scale: Some(st.scale as f64), bold: Some(st.bold), italic: Some(st.italic), weight: None, color: None, stretch: None }
}

/// Lays out text whose parts have looks of their own. Each stretch is laid out by itself, then they sit side by side on one baseline, and a
/// line is as tall as its tallest letters.
pub fn layout_pixel_parts(text: &str, style: &PixelTextStyle, parts: &[Part]) -> PixelLayout {
    if parts.is_empty() {
        return layout_pixel_text(text, style);
    }
    let base = PixelTextStyle { align: PixelAlign::Left, ..style.clean() };
    let norm = text.replace("\r\n", "\n").replace('\r', "\n");
    // How far a style's letters reach above the baseline.
    let above = |st: &PixelTextStyle| match st.font.bit() {
        Some(b) => b.info().cap * st.scale,
        None => crate::pixel_outline::above(st),
    };
    struct Run {
        from: usize,
        x: i64,
        above: i64,
        l: PixelLayout,
        ink: Option<String>,
    }
    struct Row {
        start: usize,
        end: usize,
        runs: Vec<Run>,
        drawn: i64,
        above: i64,
        below: i64,
        pitch: i64,
        scale: i64,
    }
    let mut rows: Vec<Row> = Vec::new();
    let mut at = 0usize;
    for line in norm.split('\n') {
        let letters: Vec<char> = line.chars().collect();
        let end = at + letters.len();
        let mut row = Row { start: at, end, runs: Vec::new(), drawn: 0, above: 0, below: 0, pitch: 1, scale: i64::MAX };
        // An empty line is as tall as the text's own letters.
        let stretches = if at == end { vec![(at, at, Look::default())] } else { crate::parts::runs(parts, at, end) };
        let mut x = 0;
        for (a, b, look) in stretches {
            let st = style_with(&base, &look);
            let words: String = letters[a - at..b - at].iter().collect();
            let l = layout_pixel_text(&words, &st);
            let up = above(&st);
            row.drawn = row.drawn.max(x + l.lines[0].w);
            row.above = row.above.max(up);
            row.below = row.below.max(l.caret_h - up);
            row.pitch = row.pitch.max(l.pitch);
            row.scale = row.scale.min(l.scale);
            let next = x + l.lines[0].chars.last().map_or(0, |c| c.x + c.adv);
            row.runs.push(Run { from: a, x, above: up, l, ink: look.color.clone() });
            x = next;
        }
        rows.push(row);
        at = end + 1;
    }
    let block = rows.iter().map(|r| r.drawn).max().unwrap_or(0);
    let shift = match style.align {
        PixelAlign::Center => block / 2,
        PixelAlign::Right => block,
        PixelAlign::Left => 0,
    };
    let (mut rects, mut lines, mut inks) = (Vec::new(), Vec::new(), Vec::new());
    let mut y = 0;
    for (i, r) in rows.iter().enumerate() {
        if i > 0 {
            // From one baseline to the next is this line's own step, so a line of big letters makes room above itself.
            let before: &Row = &rows[i - 1];
            y += before.above + r.pitch - r.above;
        }
        let off = match style.align {
            PixelAlign::Center => (block - r.drawn).div_euclid(2),
            PixelAlign::Right => block - r.drawn,
            PixelAlign::Left => 0,
        } - shift;
        let mut chars = Vec::new();
        for run in &r.runs {
            let (dx, dy) = (off + run.x, y + r.above - run.above);
            rects.extend(run.l.rects.iter().map(|q| PixelRect { x: q.x + dx, y: q.y + dy, ..*q }));
            inks.extend(std::iter::repeat_n(run.ink.clone(), run.l.rects.len()));
            chars.extend(run.l.lines[0].chars.iter().map(|c| PixelChar { index: run.from + c.index, x: c.x + dx, adv: c.adv }));
        }
        lines.push(PixelLine { start: r.start, end: r.end, y, x: off, w: r.drawn, h: r.above + r.below, chars });
    }
    let last = lines.last().expect("a text has a line");
    let h = last.y + last.h;
    if inks.iter().all(Option::is_none) {
        inks.clear();
    }
    PixelLayout { inks, rects, caret_h: lines[0].h, pitch: rows[0].pitch, scale: rows.iter().map(|r| r.scale).min().unwrap_or(1), box_: PixelRect { x: -shift, y: 0, w: block, h }, lines }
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
    PixelRect { x, y: ln.y, w: l.scale.max(1), h: ln.h }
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
        out.push(PixelRect { x: x0, y: ln.y, w: l.scale.max(x1 - x0 + if crosses { l.scale * 2 } else { 0 }), h: ln.h });
    }
    out
}

/// The text index nearest a point (in cells from the anchor): the line by its height, then the gap between letters by its left or right half.
pub fn index_at(l: &PixelLayout, x: i64, y: i64) -> usize {
    let ln = l.lines.iter().rev().find(|ln| ln.y <= y).unwrap_or(&l.lines[0]);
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

// ---------------------------------------------------------------- pixel text kept as words

/// Pixel text kept on a pixel drawing, still words (its `texts` list): turned into pixels each time the picture is drawn, so it can be
/// typed into again, or given another font, until it is turned into pixels for good.
#[derive(Clone, Debug, PartialEq)]
pub struct KeptText {
    pub id: String,
    pub text: String,
    /// The anchor, in the layer's art pixels (not from the drawing's own block, which moves as it is trimmed).
    pub x: i64,
    pub y: i64,
    /// `#rrggbb` or `#rrggbbaa`.
    pub color: String,
    pub style: PixelTextStyle,
    /// Stretches with a look of their own, counted in characters.
    pub parts: Vec<Part>,
}

/// The most letters one kept text holds.
pub const MAX_KEPT_LETTERS: usize = 10_000;

impl KeptText {
    /// Read from a drawing's `texts` entry. None for one that is not well formed (no id, no words or a colour that is not one).
    pub fn from_json(v: &serde_json::Value) -> Option<KeptText> {
        let id = v.get("id")?.as_str().filter(|s| !s.is_empty())?.to_string();
        let text: String = v.get("text")?.as_str()?.chars().take(MAX_KEPT_LETTERS).collect();
        let whole = |k: &str| v.get(k).and_then(serde_json::Value::as_f64).filter(|x| x.is_finite()).map(|x| x.round().clamp(-1_048_576.0, 1_048_576.0) as i64).unwrap_or(0);
        let color = v.get("color").and_then(serde_json::Value::as_str).filter(|c| fl_doc::colour::parse_hex(c).is_some())?.to_string();
        let style = v.get("style").map(PixelTextStyle::from_json).unwrap_or(DEFAULT_PIXEL_TEXT);
        Some(KeptText { id, text, x: whole("x"), y: whole("y"), color, style, parts: crate::parts::read(v.get("parts")) })
    }

    pub fn to_json(&self) -> serde_json::Value {
        let mut v = serde_json::json!({ "id": self.id, "text": self.text, "x": self.x, "y": self.y, "color": self.color, "style": self.style.to_json() });
        crate::parts::put_on(&mut v, &self.parts);
        v
    }

    pub fn layout(&self) -> PixelLayout {
        layout_pixel_parts(&self.text, &self.style, &self.parts)
    }

    /// Its pixels as a block of straight RGBA: where the block's top left sits in the layer's art pixels, its size and its bytes. None when
    /// it has no pixels (only spaces).
    pub fn block(&self) -> Option<(i64, i64, u32, u32, Vec<u8>)> {
        let l = self.layout();
        block_of(&l, &self.color).map(|(x, y, w, h, px)| (self.x + x, self.y + y, w, h, px))
    }
}

/// A layout's pixels in one colour, as a block: its top left in cells from the anchor, its size and its bytes.
pub fn block_of(l: &PixelLayout, color: &str) -> Option<(i64, i64, u32, u32, Vec<u8>)> {
    let base = fl_doc::colour::parse_hex(color)?;
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for r in &l.rects {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.x + r.w);
        y1 = y1.max(r.y + r.h);
    }
    if x1 <= x0 || y1 <= y0 || (x1 - x0) > 16_384 || (y1 - y0) > 16_384 {
        return None;
    }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut px = vec![0u8; w * h * 4];
    for (k, r) in l.rects.iter().enumerate() {
        let c = if l.inks.is_empty() { base } else { fl_doc::colour::parse_hex(l.ink(k, color)).unwrap_or(base) };
        for y in r.y..r.y + r.h {
            let row = (y - y0) as usize * w;
            for x in r.x..r.x + r.w {
                let i = (row + (x - x0) as usize) * 4;
                px[i..i + 4].copy_from_slice(&c);
            }
        }
    }
    Some((x0, y0, w as u32, h as u32, px))
}

/// The texts a pixel drawing keeps as words, in the order they are drawn (later ones on top).
pub fn kept_texts(drawing: &serde_json::Value) -> Vec<KeptText> {
    drawing.get("texts").and_then(serde_json::Value::as_array).map(|a| a.iter().filter_map(KeptText::from_json).collect()).unwrap_or_default()
}

/// The kept text under a cell of the layer (the last drawn first, as it is on top), with a cell of give round each.
pub fn kept_text_at(drawing: &serde_json::Value, x: i64, y: i64) -> Option<KeptText> {
    kept_text_near(drawing, x, y, 1)
}

/// The same, with this many cells of give round the letters.
pub fn kept_text_near(drawing: &serde_json::Value, x: i64, y: i64, give: i64) -> Option<KeptText> {
    kept_texts(drawing).into_iter().rev().find(|k| inside_text(&k.layout(), x - k.x, y - k.y, give))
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

    #[test]
    fn kept_text_goes_round_json_and_becomes_a_block() {
        let k = KeptText { id: "t1".into(), text: "I".into(), x: 10, y: 20, color: "#ff0000".into(), style: DEFAULT_PIXEL_TEXT, parts: Vec::new() };
        let back = KeptText::from_json(&k.to_json()).unwrap();
        assert_eq!(back, k);
        let (x, y, w, h, px) = k.block().unwrap();
        assert_eq!((x, y, w, h), (10, 20, 3, 7));
        assert_eq!(&px[0..4], &[255, 0, 0, 255]);
        let d = serde_json::json!({ "texts": [k.to_json(), { "id": "", "text": "x", "color": "#000" }, { "id": "t2", "text": "x", "color": "nope" }] });
        assert_eq!(kept_texts(&d).len(), 1);
        assert_eq!(kept_text_at(&d, 11, 22).map(|k| k.id), Some("t1".into()));
        assert_eq!(kept_text_at(&d, 40, 22), None);
    }

    #[test]
    fn a_style_from_before_any_font_reads_as_it_did() {
        let s = PixelTextStyle::from_json(&serde_json::json!({ "font": "tiny", "scale": 2 }));
        assert_eq!((s.font, s.scale, s.size, s.italic), (PixelFont::Tiny, 2, DEFAULT_SIZE, false));
        assert_eq!(PixelTextStyle::from_json(&serde_json::json!({ "font": "Inter" })).font, PixelFont::Outline("Inter".into()));
    }

    #[test]
    fn pixel_words_with_a_colour_of_their_own_are_drawn_in_it() {
        let red = Part { from: 1, to: 2, look: Look { color: Some("#ff0000".into()), ..Default::default() } };
        let st = DEFAULT_PIXEL_TEXT;
        let (plain, l) = (layout_pixel_parts("III", &st, &[]), layout_pixel_parts("III", &st, &[red]));
        assert!(plain.inks.is_empty());
        assert_eq!(l.rects.len(), l.inks.len());
        let (x0, _, w, _, px) = block_of(&l, "#000000").unwrap();
        let at = |x: i64| &px[((x - x0) as usize) * 4..((x - x0) as usize) * 4 + 4];
        let first = l.rects.iter().map(|r| r.x).min().unwrap();
        let mid = l.lines[0].chars[1].x;
        assert_eq!(at(first), &[0, 0, 0, 255], "{w}");
        assert_eq!(at(mid), &[255, 0, 0, 255]);
    }

    #[test]
    fn parts_sit_on_one_baseline_and_their_line_is_as_tall_as_the_tallest() {
        let st = DEFAULT_PIXEL_TEXT;
        let big = Part { from: 1, to: 2, look: Look { scale: Some(3.0), ..Default::default() } };
        let (plain, l) = (layout_pixel_text("AAA\nA", &st), layout_pixel_parts("AAA\nA", &st, &[big]));
        assert_eq!(layout_pixel_parts("AAA\nA", &st, &[]), plain);
        assert_eq!(l.lines[0].h, plain.lines[0].h * 3);
        assert_eq!((l.lines[0].chars.len(), l.lines[1].chars[0].index), (3, 4));
        // Every A ends on the same row.
        let bottom = |from: i64, to: i64| l.rects.iter().filter(|r| r.y < l.lines[1].y && r.x >= from && r.x < to).map(|r| r.y + r.h).max().unwrap();
        let c = &l.lines[0].chars;
        assert_eq!(bottom(c[0].x, c[1].x), bottom(c[1].x, c[2].x));
        assert_eq!(l.lines[1].y + PIXEL_FONTS[0].cap - bottom(c[0].x, c[1].x), PIXEL_FONTS[0].pitch, "the next line is a step of its own below");
        assert_eq!(index_at(&l, c[1].x + 1, 2), 1);
        // Another font in the middle of a word.
        let mixed = layout_pixel_parts("AAA", &st, &[Part { from: 1, to: 2, look: Look { font: Some("Inter".into()), size: Some(20.0), ..Default::default() } }]);
        assert!(mixed.lines[0].h > plain.lines[0].h && mixed.lines[0].chars.windows(2).all(|w| w[0].x < w[1].x));
    }

    #[test]
    fn kept_text_keeps_its_parts() {
        let p = vec![Part { from: 0, to: 1, look: Look { font: Some("tiny".into()), ..Default::default() } }];
        let k = KeptText { id: "t".into(), text: "Hi".into(), x: 0, y: 0, color: "#ff0000".into(), style: DEFAULT_PIXEL_TEXT, parts: p };
        assert_eq!(KeptText::from_json(&k.to_json()), Some(k));
    }

}

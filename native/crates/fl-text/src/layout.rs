//! Laying text out: every letter's place, line by line (`layoutText` in `src/text/model.ts`, with `layoutOnPath` from `onPath.ts`).
//! The first baseline is y = 0. A letter is one grapheme; its place is where the text before it ends, measured as a run, so
//! kerning is kept (the same trick as the TypeScript, which measures every prefix).

use fl_geom::jsmath::{atan2, cos, sin};
use unicode_segmentation::UnicodeSegmentation;

use crate::on_path::{default_start, glyph_corners, is_reversed, point_at, poly_of, Poly};
use crate::style::{Align, TextStyle};

/// One letter (a grapheme).
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    pub ch: String,
    /// Left edge and baseline in text space.
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub line: usize,
    /// Word index across the whole text (-1 for spaces).
    pub word: i64,
    /// Letter index across the whole text, spaces skipped (-1 for spaces).
    pub letter: i64,
    /// Radians the letter is turned about its left baseline corner (text on a path; None = 0).
    pub rot: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LineInfo {
    pub y: f64,
    pub x: f64,
    pub w: f64,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextLayout {
    pub glyphs: Vec<Glyph>,
    pub lines: Vec<LineInfo>,
    pub letters: usize,
    pub words: usize,
    /// The box the text covers in its own space (before the transform).
    pub bbox: Rect,
    pub ascent: f64,
    pub descent: f64,
}

/// Width of a run of text in the style's font.
pub type Measure<'a> = &'a dyn Fn(&str) -> f64;

/// JavaScript's `/^\s+$/` on one grapheme: every character is white space (its set, not Rust's).
fn is_js_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

/// Lines longer than this many letters are measured in chunks, so a very long line stays quick.
const EXACT_PREFIXES: usize = 400;
const CHUNK: usize = 64;

/// Where each of a line's letters starts (without the letter spacing): the width of the text before it.
fn prefix_widths(gs: &[&str], measure: Measure) -> (Vec<f64>, f64) {
    let n = gs.len();
    let mut xs = Vec::with_capacity(n);
    if n <= EXACT_PREFIXES {
        let mut prefix = String::new();
        for g in gs {
            xs.push(measure(&prefix));
            prefix.push_str(g);
        }
        return (xs, measure(&prefix));
    }
    // Long line: the width up to every 64th letter exactly, and the part since then measured on its own.
    let mut prefix = String::new();
    let mut base = 0.0;
    let mut part = String::new();
    for (i, g) in gs.iter().enumerate() {
        if i % CHUNK == 0 {
            base = measure(&prefix);
            part.clear();
        }
        xs.push(base + measure(&part));
        prefix.push_str(g);
        part.push_str(g);
    }
    (xs, measure(&prefix))
}

/// `layoutStraight`.
fn layout_straight(s: &TextStyle, measure: Measure) -> TextLayout {
    let spacing = s.letter_spacing;
    let lh = s.line_px();
    let mut glyphs: Vec<Glyph> = Vec::new();
    let mut lines: Vec<LineInfo> = Vec::new();
    let mut letter: i64 = 0;
    let mut word: i64 = 0;
    for (li, text) in s.text.split('\n').enumerate() {
        let gs: Vec<&str> = text.graphemes(true).collect();
        let (base, full) = prefix_widths(&gs, measure);
        let xs: Vec<f64> = base.iter().enumerate().map(|(i, x)| x + i as f64 * spacing).collect();
        let w = if gs.is_empty() { 0.0 } else { full + (gs.len() as f64 - 1.0) * spacing };
        let x0 = match s.align {
            Align::Center => -w / 2.0,
            Align::Right => -w,
            Align::Left => 0.0,
        };
        let y = li as f64 * lh;
        let mut in_word = false;
        for i in 0..gs.len() {
            let ch = gs[i];
            let space = ch.chars().all(is_js_space);
            if space {
                in_word = false;
            } else if !in_word {
                in_word = true;
                word += 1;
            }
            let next = if i + 1 < gs.len() { xs[i + 1] } else { w + spacing };
            glyphs.push(Glyph { ch: ch.to_string(), x: x0 + xs[i], y, w: f64::max(0.0, next - xs[i] - spacing), line: li, word: if space { -1 } else { word - 1 }, letter: if space { -1 } else { letter }, rot: None });
            if !space {
                letter += 1;
            }
        }
        lines.push(LineInfo { y, x: x0, w, text: text.to_string() });
    }
    let ascent = s.size * 0.8;
    let descent = s.size * 0.25;
    let (mut min_x, mut max_x) = (0.0f64, 0.0f64);
    for l in &lines {
        min_x = min_x.min(l.x);
        max_x = max_x.max(l.x + l.w);
    }
    if max_x - min_x < s.size * 0.3 {
        max_x = min_x + s.size * 0.3;
    }
    let h = (lines.len() as f64 - 1.0) * lh + ascent + descent;
    TextLayout { glyphs, lines, letters: letter as usize, words: word as usize, bbox: Rect { x: min_x, y: -ascent, w: max_x - min_x, h }, ascent, descent }
}

/// The walk of an on-path style: the curve flattened and turned the way the words go.
pub fn walk_of(p: &crate::style::OnPath) -> Poly {
    poly_of(&p.curve, is_reversed(&p.curve, p.inside, p.flip))
}

/// `layoutOnPath`: a straight one-line layout's letters moved onto the curve.
fn layout_on_path(s: &TextStyle, measure: Measure) -> TextLayout {
    let p = s.on_path.as_ref().unwrap();
    let mut flat = s.clone();
    flat.on_path = None;
    flat.text = s.text.replace("\r\n", " ").replace('\n', " ");
    flat.align = Align::Left;
    let run = layout_straight(&flat, measure);
    let poly = walk_of(p);
    let total = run.lines.first().map(|l| l.w).unwrap_or(0.0);
    let shift = match s.align {
        Align::Center => total / 2.0,
        Align::Right => total,
        Align::Left => 0.0,
    };
    let begin = p.start * poly.length - shift;
    // Where the baseline sits: on the curve, nudged away on the letters' side, and for an open line hung under it when inside.
    let hang = if p.curve.closed != Some(true) && p.inside { -s.size * 0.72 } else { 0.0 };
    let away = p.offset + hang;
    let mut glyphs = Vec::with_capacity(run.glyphs.len());
    for g in &run.glyphs {
        let a = point_at(&poly, begin + g.x);
        let b = point_at(&poly, begin + g.x + f64::max(g.w, 0.01));
        let rot = atan2(b.y - a.y, b.x - a.x);
        let nx = sin(rot);
        let ny = -cos(rot);
        glyphs.push(Glyph { x: a.x + nx * away, y: a.y + ny * away, line: 0, rot: Some(rot), ..g.clone() });
    }
    let (ascent, descent) = (run.ascent, run.descent);
    let bbox = bounds_of_glyphs(&glyphs, ascent, descent, s.size);
    let first = glyphs.first();
    TextLayout {
        lines: vec![LineInfo { y: first.map(|g| g.y).unwrap_or(0.0), x: first.map(|g| g.x).unwrap_or(0.0), w: total, text: run.lines.first().map(|l| l.text.clone()).unwrap_or_default() }],
        glyphs,
        letters: run.letters,
        words: run.words,
        bbox,
        ascent,
        descent,
    }
}

fn bounds_of_glyphs(glyphs: &[Glyph], ascent: f64, descent: f64, size: f64) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for g in glyphs {
        if g.letter < 0 {
            continue;
        }
        for p in glyph_corners(g.x, g.y, g.w, g.rot.unwrap_or(0.0), ascent, descent) {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
    }
    if x0 > x1 {
        return Rect { x: 0.0, y: -ascent, w: size * 0.3, h: ascent + descent };
    }
    Rect { x: x0, y: y0, w: f64::max(x1 - x0, size * 0.3), h: f64::max(y1 - y0, size * 0.3) }
}

/// `layoutText`: lays the text out. Text on a path runs along its curve.
pub fn layout_text(s: &TextStyle, measure: Measure) -> TextLayout {
    if s.on_path.is_some() { layout_on_path(s, measure) } else { layout_straight(s, measure) }
}

/// Is a point (in the text's space) on one of the letters? `tol` is how far off still counts (`hitGlyphs`).
pub fn hit_glyphs(layout: &TextLayout, x: f64, y: f64, tol: f64) -> bool {
    for g in &layout.glyphs {
        if g.letter < 0 {
            continue;
        }
        let r = g.rot.unwrap_or(0.0);
        let (c, sn) = (cos(r), sin(r));
        let (dx, dy) = (x - g.x, y - g.y);
        let lx = dx * c + dy * sn;
        let ly = -dx * sn + dy * c;
        if lx >= -tol && lx <= g.w + tol && ly >= -layout.ascent - tol && ly <= layout.descent + tol {
            return true;
        }
    }
    false
}

/// A text style's start for a curve (`newOnPath`): where the words begin so they sit well, to three places.
pub fn start_for(curve: &fl_doc::on_path::Curve, inside: bool, flip: bool) -> f64 {
    fl_geom::js::round(default_start(curve, inside, flip) * 1000.0) / 1000.0
}

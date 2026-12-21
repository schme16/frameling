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
    /// Which of the text's styles it is set in (0 is the text's own, then its parts in order), and that style's size.
    pub style: usize,
    pub size: f64,
}

/// How far letters of a size reach above their baseline and below it.
pub fn ascent_of(size: f64) -> f64 {
    size * 0.8
}

pub fn descent_of(size: f64) -> f64 {
    size * 0.25
}

#[derive(Debug, Clone, PartialEq)]
pub struct LineInfo {
    pub y: f64,
    pub x: f64,
    pub w: f64,
    pub text: String,
    /// The size of its biggest letters.
    pub size: f64,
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

/// The same for text with parts: the number is the style the run is set in (a place in `TextStyle::specs`).
pub type MeasureIn<'a> = &'a dyn Fn(&str, usize) -> f64;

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

/// A line's letters in runs of one style each: where every letter starts (without the letter spacing), and the width of the line.
fn styled_widths(gs: &[&str], styles: &[usize], measure: MeasureIn) -> (Vec<f64>, f64) {
    let (mut xs, mut x, mut i) = (Vec::with_capacity(gs.len()), 0.0, 0);
    while i < gs.len() {
        let st = styles[i];
        let end = (i..gs.len()).find(|j| styles[*j] != st).unwrap_or(gs.len());
        let (run, w) = prefix_widths(&gs[i..end], &|t| measure(t, st));
        xs.extend(run.iter().map(|r| x + r));
        x += w;
        i = end;
    }
    (xs, x)
}

/// `layoutStraight`.
fn layout_straight(s: &TextStyle, measure: MeasureIn) -> TextLayout {
    let spacing = s.letter_spacing;
    let lh = s.line_px();
    let mut glyphs: Vec<Glyph> = Vec::new();
    let mut lines: Vec<LineInfo> = Vec::new();
    let mut letter: i64 = 0;
    let mut word: i64 = 0;
    let sizes: Vec<f64> = s.specs().iter().map(|f| f.size).collect();
    // Where the line starts in the whole text, its baseline, and the part the walk has got to.
    let (mut at, mut y, mut pi) = (0usize, 0.0, 0usize);
    for (li, text) in s.text.split('\n').enumerate() {
        let gs: Vec<&str> = text.graphemes(true).collect();
        let styles: Vec<usize> = (at..at + gs.len())
            .map(|i| {
                while s.parts.get(pi).is_some_and(|p| p.to <= i) {
                    pi += 1;
                }
                if s.parts.get(pi).is_some_and(|p| p.from <= i) { pi + 1 } else { 0 }
            })
            .collect();
        at += gs.len() + 1;
        let (base, full) = if s.parts.is_empty() { prefix_widths(&gs, &|t| measure(t, 0)) } else { styled_widths(&gs, &styles, measure) };
        // A line is as tall as its biggest letters.
        let size = styles.iter().map(|st| sizes[*st]).reduce(f64::max).unwrap_or(s.size);
        let xs: Vec<f64> = base.iter().enumerate().map(|(i, x)| x + i as f64 * spacing).collect();
        let w = if gs.is_empty() { 0.0 } else { full + (gs.len() as f64 - 1.0) * spacing };
        let x0 = match s.align {
            Align::Center => -w / 2.0,
            Align::Right => -w,
            Align::Left => 0.0,
        };
        y = if s.parts.is_empty() { li as f64 * lh } else if li == 0 { 0.0 } else { y + size * s.line_times() };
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
            glyphs.push(Glyph { ch: ch.to_string(), x: x0 + xs[i], y, w: f64::max(0.0, next - xs[i] - spacing), line: li, word: if space { -1 } else { word - 1 }, letter: if space { -1 } else { letter }, rot: None, style: styles[i], size: sizes[styles[i]] });
            if !space {
                letter += 1;
            }
        }
        lines.push(LineInfo { y, x: x0, w, text: text.to_string(), size });
    }
    let ascent = ascent_of(lines[0].size);
    let descent = descent_of(lines[lines.len() - 1].size);
    let (mut min_x, mut max_x) = (0.0f64, 0.0f64);
    for l in &lines {
        min_x = min_x.min(l.x);
        max_x = max_x.max(l.x + l.w);
    }
    if max_x - min_x < s.size * 0.3 {
        max_x = min_x + s.size * 0.3;
    }
    let h = if s.parts.is_empty() { (lines.len() as f64 - 1.0) * lh } else { y } + ascent + descent;
    TextLayout { glyphs, lines, letters: letter as usize, words: word as usize, bbox: Rect { x: min_x, y: -ascent, w: max_x - min_x, h }, ascent, descent }
}

/// The walk of an on-path style: the curve flattened and turned the way the words go.
pub fn walk_of(p: &crate::style::OnPath) -> Poly {
    poly_of(&p.curve, is_reversed(&p.curve, p.inside, p.flip))
}

/// `layoutOnPath`: a straight one-line layout's letters moved onto the curve.
fn layout_on_path(s: &TextStyle, measure: MeasureIn) -> TextLayout {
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
    let size = run.lines.first().map(|l| l.size).unwrap_or(s.size);
    let first = glyphs.first();
    TextLayout {
        lines: vec![LineInfo { y: first.map(|g| g.y).unwrap_or(0.0), x: first.map(|g| g.x).unwrap_or(0.0), w: total, text: run.lines.first().map(|l| l.text.clone()).unwrap_or_default(), size }],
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
        for p in glyph_corners(g.x, g.y, g.w, g.rot.unwrap_or(0.0), ascent_of(g.size), descent_of(g.size)) {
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
    layout_text_in(s, &|t, _| measure(t))
}

/// The same with each run measured in its own style, for text with parts.
pub fn layout_text_in(s: &TextStyle, measure: MeasureIn) -> TextLayout {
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
        if lx >= -tol && lx <= g.w + tol && ly >= -ascent_of(g.size) - tol && ly <= descent_of(g.size) + tol {
            return true;
        }
    }
    false
}

/// A text style's start for a curve (`newOnPath`): where the words begin so they sit well, to three places.
pub fn start_for(curve: &fl_doc::on_path::Curve, inside: bool, flip: bool) -> f64 {
    fl_geom::js::round(default_start(curve, inside, flip) * 1000.0) / 1000.0
}

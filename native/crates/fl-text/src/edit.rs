//! Typing into text: positions, selections and the changes keys make (`src/text/TextEditor.tsx` leaves this to the browser's text
//! box; the native app has none, so it is done here on the same layout the picture is drawn from).
//!
//! A position is a count of letters (graphemes) from the start of the text, and a line break counts as one. So 0 is before the first
//! letter and `len` is the end.

use fl_geom::jsmath::{cos, sin};
use unicode_segmentation::UnicodeSegmentation;

use crate::layout::{Rect, TextLayout};

/// The letters of the text (graphemes), line breaks included.
pub fn letters(text: &str) -> Vec<&str> {
    text.graphemes(true).collect()
}

/// How many positions the text has past the first (its length in letters).
pub fn len(text: &str) -> usize {
    text.graphemes(true).count()
}

/// The text between two positions (either way round).
pub fn slice(text: &str, a: usize, b: usize) -> String {
    let (a, b) = (a.min(b), a.max(b));
    letters(text)[a.min(len(text))..b.min(len(text))].concat()
}

/// The text with `from..to` replaced by `with`, and the position just after what went in.
pub fn replace(text: &str, from: usize, to: usize, with: &str) -> (String, usize) {
    let l = letters(text);
    let (a, b) = (from.min(to).min(l.len()), from.max(to).min(l.len()));
    let mut out = l[..a].concat();
    out.push_str(with);
    out.push_str(&l[b..].concat());
    (out, a + len(with))
}

fn is_word(g: &str) -> bool {
    g.chars().any(|c| c.is_alphanumeric() || c == '_')
}

/// The position a word move from `at` lands on: left to the start of the word before, right to the end of the next one.
pub fn word_step(text: &str, at: usize, forward: bool) -> usize {
    let l = letters(text);
    let mut i = at.min(l.len());
    if forward {
        while i < l.len() && !is_word(l[i]) && l[i] != "\n" {
            i += 1;
        }
        if i < l.len() && l[i] == "\n" {
            return i + 1;
        }
        while i < l.len() && is_word(l[i]) {
            i += 1;
        }
    } else {
        while i > 0 && !is_word(l[i - 1]) && l[i - 1] != "\n" {
            i -= 1;
        }
        if i > 0 && l[i - 1] == "\n" {
            return i - 1;
        }
        while i > 0 && is_word(l[i - 1]) {
            i -= 1;
        }
    }
    i
}

/// The word (or the run of spaces or marks) the position is in, for a double click.
pub fn word_at(text: &str, at: usize) -> (usize, usize) {
    let l = letters(text);
    if l.is_empty() {
        return (0, 0);
    }
    let i = at.min(l.len() - 1);
    let kind = |g: &str| if g == "\n" { 2 } else if is_word(g) { 0 } else { 1 };
    let k = kind(l[i]);
    let (mut a, mut b) = (i, i + 1);
    while a > 0 && kind(l[a - 1]) == k {
        a -= 1;
    }
    while b < l.len() && kind(l[b]) == k {
        b += 1;
    }
    (a, b)
}

/// Which line a position is on, and its column on that line.
fn line_col(text: &str, at: usize) -> (usize, usize) {
    let (mut line, mut col) = (0, 0);
    for g in letters(text).into_iter().take(at) {
        if g == "\n" {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    (line, col)
}

/// The position of a line's start, and how many letters it holds.
fn line_span(text: &str, line: usize) -> (usize, usize) {
    let (mut start, mut cur, mut n) = (0, 0, 0);
    let mut here = 0;
    for g in letters(text) {
        if g == "\n" {
            if cur == line {
                return (start, n);
            }
            cur += 1;
            start = here + 1;
            n = 0;
        } else {
            n += 1;
        }
        here += 1;
    }
    if cur == line { (start, n) } else { (here, 0) }
}

/// The place a position is drawn at: the baseline point and which way up is (for words on a curve), in the text's space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub rot: f64,
}

/// Where the caret goes for a position.
pub fn spot(text: &str, layout: &TextLayout, at: usize) -> Spot {
    let on_path = layout.glyphs.first().is_some_and(|g| g.rot.is_some());
    let at = at.min(len(text));
    let (line, col) = line_col(text, at);
    // Words on a curve keep their line breaks as spaces, so the position is the letter's own index.
    let gi = if on_path { at } else { at - line };
    let here = if on_path { layout.glyphs.get(gi) } else { layout.glyphs.get(gi).filter(|g| g.line == line) };
    if let Some(g) = here {
        return Spot { x: g.x, y: g.y, rot: g.rot.unwrap_or(0.0) };
    }
    if on_path {
        return match layout.glyphs.last() {
            Some(g) => {
                let r = g.rot.unwrap_or(0.0);
                Spot { x: g.x + g.w * cos(r), y: g.y + g.w * sin(r), rot: r }
            }
            None => Spot { x: 0.0, y: 0.0, rot: 0.0 },
        };
    }
    let _ = col;
    match layout.lines.get(line) {
        Some(l) => Spot { x: l.x + l.w, y: l.y, rot: 0.0 },
        None => Spot { x: 0.0, y: 0.0, rot: 0.0 },
    }
}

/// The position nearest a point (in the text's space).
pub fn index_at(text: &str, layout: &TextLayout, x: f64, y: f64) -> usize {
    let on_path = layout.glyphs.first().is_some_and(|g| g.rot.is_some());
    if on_path {
        let mut best = (f64::INFINITY, 0);
        for i in 0..=len(text) {
            let s = spot(text, layout, i);
            let d = (s.x - x).hypot(s.y - y);
            if d < best.0 {
                best = (d, i);
            }
        }
        return best.1;
    }
    let n_lines = layout.lines.len().max(1);
    let lh = if layout.lines.len() > 1 { layout.lines[1].y - layout.lines[0].y } else { layout.ascent + layout.descent };
    let line = (((y + layout.ascent) / lh.max(1e-6)).floor().max(0.0) as usize).min(n_lines - 1);
    let (start, count) = line_span(text, line);
    let mut col = count;
    for c in 0..count {
        let gi = start - line + c;
        let Some(g) = layout.glyphs.get(gi) else { break };
        if x < g.x + g.w / 2.0 {
            col = c;
            break;
        }
    }
    start + col
}

/// The boxes a selection covers, in the text's space (one per line; one per letter on a curve, which the caller turns).
pub fn selection_boxes(text: &str, layout: &TextLayout, a: usize, b: usize) -> Vec<(Rect, f64, (f64, f64))> {
    let (a, b) = (a.min(b), a.max(b));
    let mut out = Vec::new();
    if a == b {
        return out;
    }
    let on_path = layout.glyphs.first().is_some_and(|g| g.rot.is_some());
    let l = letters(text);
    if on_path {
        for i in a..b.min(layout.glyphs.len()) {
            let g = &layout.glyphs[i];
            out.push((Rect { x: 0.0, y: -layout.ascent, w: g.w, h: layout.ascent + layout.descent }, g.rot.unwrap_or(0.0), (g.x, g.y)));
        }
        return out;
    }
    let (mut line, mut i) = (0usize, 0usize);
    while i <= l.len() {
        let (start, count) = line_span(text, line);
        let end = start + count;
        let (lo, hi) = (a.max(start), b.min(end));
        if let Some(ln) = layout.lines.get(line) {
            let x_of = |p: usize| if p >= end { ln.x + ln.w } else { layout.glyphs.get(p - line).map_or(ln.x + ln.w, |g| g.x) };
            // A line break inside the selection shows as a little extra at the end of its line.
            let breaks = b > end && a <= end;
            if lo < hi || breaks {
                let x0 = if lo < hi { x_of(lo) } else { ln.x + ln.w };
                let x1 = if lo < hi { x_of(hi) } else { ln.x + ln.w };
                let w = (x1 - x0) + if breaks { layout.ascent * 0.3 } else { 0.0 };
                out.push((Rect { x: x0, y: ln.y - layout.ascent, w, h: layout.ascent + layout.descent }, 0.0, (0.0, 0.0)));
            }
        }
        if end >= l.len() {
            break;
        }
        i = end + 1;
        line += 1;
    }
    out
}

/// What a key asks the caret to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    Up,
    Down,
    TextStart,
    TextEnd,
}

/// Where the caret goes. `stick` is the x an up or down move keeps to along a run of such moves; it comes back for the next one.
pub fn moved(text: &str, layout: &TextLayout, at: usize, m: Motion, stick: Option<f64>) -> (usize, Option<f64>) {
    let n = len(text);
    let at = at.min(n);
    let (line, _) = line_col(text, at);
    match m {
        Motion::Left => (at.saturating_sub(1), None),
        Motion::Right => ((at + 1).min(n), None),
        Motion::WordLeft => (word_step(text, at, false), None),
        Motion::WordRight => (word_step(text, at, true), None),
        Motion::LineStart => (line_span(text, line).0, None),
        Motion::LineEnd => {
            let (s, c) = line_span(text, line);
            (s + c, None)
        }
        Motion::TextStart => (0, None),
        Motion::TextEnd => (n, None),
        Motion::Up | Motion::Down => {
            let lines = text.split('\n').count();
            let target = if m == Motion::Up { line.checked_sub(1) } else { (line + 1 < lines).then_some(line + 1) };
            let Some(t) = target else { return (if m == Motion::Up { 0 } else { n }, stick) };
            let x = stick.unwrap_or_else(|| spot(text, layout, at).x);
            let (start, count) = line_span(text, t);
            let mut col = count;
            for c in 0..count {
                let Some(g) = layout.glyphs.get(start - t + c) else { break };
                if x < g.x + g.w / 2.0 {
                    col = c;
                    break;
                }
            }
            (start + col, Some(x))
        }
    }
}

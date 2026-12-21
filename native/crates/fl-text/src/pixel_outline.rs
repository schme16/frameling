//! Pixel text in any font: the letters' outlines, shaped as everywhere else (`shape`, `outline`), are turned into whole art pixels
//! with no smoothing. Each pixel is looked at in 16 spots (4 by 4) and filled when at least 6 are inside a letter, a bit under half: a
//! font drawn on a pixel grid (most pixel fonts, at their own size) comes out exactly as its maker drew it, since its pixels are wholly
//! in or out, and thin strokes of any other font at a small size keep their pixels rather than falling between two.
//!
//! The result is the same `PixelLayout` the built-in fonts give, so the caret, the selection and painting work the same for both.

use std::cell::RefCell;
use std::collections::HashMap;

use kurbo::{BezPath, PathEl, Point, Shape};

use crate::outline::text_path;
use crate::pixel::{PixelAlign, PixelChar, PixelLayout, PixelLine, PixelRect, PixelTextStyle};
use crate::shape::{measure, FontSpec};

/// How finely curves are cut into straight lines before filling, in art pixels.
const TOLERANCE: f64 = 0.05;

fn spec_of(st: &PixelTextStyle) -> FontSpec {
    FontSpec { font: st.font.id().to_string(), size: st.size as f64, weight: if st.bold { 700.0 } else { 400.0 }, italic: st.italic, stretch: 100.0 }
}

/// Rows above the baseline a tall letter takes, and rows below it a tail hangs: from the font's own letters, so the caret is as tall as
/// the letters are.
fn metrics(spec: &FontSpec) -> (i64, i64) {
    thread_local! {
        static SEEN: RefCell<HashMap<String, (i64, i64)>> = RefCell::new(HashMap::new());
    }
    let key = spec.css();
    if let Some(m) = SEEN.with(|c| c.borrow().get(&key).copied()) {
        return m;
    }
    let size = spec.size.max(1.0);
    let up = text_path("Hbdfhklt", spec).bounding_box();
    let down = text_path("gjpqy", spec).bounding_box();
    let above = if up.height() > 0.0 { (-up.y0).ceil() as i64 } else { (size * 0.8).ceil() as i64 };
    let below = if down.height() > 0.0 { down.y1.ceil() as i64 } else { (size * 0.25).ceil() as i64 };
    let m = (above.max(1), below.max(0));
    SEEN.with(|c| c.borrow_mut().insert(key, m));
    m
}

/// Rows above the baseline the style's letters take.
pub(crate) fn above(st: &PixelTextStyle) -> i64 {
    metrics(&spec_of(st)).0
}

/// Lays text out in any font. Cells are measured from the anchor, as the built-in fonts' are: the top of the first line, and its
/// start, middle or end by the line up.
pub fn layout(text: &str, st: &PixelTextStyle) -> PixelLayout {
    thread_local! {
        static LAID: RefCell<HashMap<String, PixelLayout>> = RefCell::new(HashMap::new());
    }
    let key = format!("{}\u{0}{}", st.to_json(), text);
    if let Some(l) = LAID.with(|c| c.borrow().get(&key).cloned()) {
        return l;
    }
    let l = lay(text, st);
    LAID.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 256 {
            c.clear();
        }
        c.insert(key, l.clone());
    });
    l
}

fn lay(text: &str, st: &PixelTextStyle) -> PixelLayout {
    let spec = spec_of(st);
    let (above, below) = metrics(&spec);
    let tall = above + below;
    // Lines sit a fifth of the size apart, plus the line spacing setting (in whole pixels).
    let pitch = (tall + (st.size as f64 * 0.2).round() as i64 + st.line_gap).max(1);
    let sp = st.spacing;
    let norm = text.replace("\r\n", "\n").replace('\r', "\n");

    struct Pass {
        start: usize,
        end: usize,
        text: String,
        /// (index in the text, the letter, left edge, how far the next one starts)
        chars: Vec<(usize, char, i64, i64)>,
        drawn: i64,
    }
    let mut passes: Vec<Pass> = Vec::new();
    let mut at = 0usize;
    for line in norm.split('\n') {
        let letters: Vec<char> = line.chars().collect();
        let mut xs: Vec<i64> = Vec::with_capacity(letters.len() + 1);
        let mut prefix = String::new();
        xs.push(0);
        for (i, ch) in letters.iter().enumerate() {
            prefix.push(*ch);
            xs.push(measure(&prefix, &spec).round() as i64 + (i as i64 + 1) * sp);
        }
        let chars: Vec<(usize, char, i64, i64)> = letters.iter().enumerate().map(|(i, ch)| (at + i, *ch, xs[i], (xs[i + 1] - xs[i]).max(0))).collect();
        let n = letters.len();
        let drawn = if n == 0 { 0 } else { (xs[n] - sp).max(0) };
        passes.push(Pass { start: at, end: at + n, text: line.to_string(), chars, drawn });
        at += n + 1;
    }
    let block = passes.iter().map(|p| p.drawn).max().unwrap_or(0).max(0);
    let shift = match st.align {
        PixelAlign::Center => block / 2,
        PixelAlign::Right => block,
        PixelAlign::Left => 0,
    };
    let mut path = BezPath::new();
    let mut lines = Vec::new();
    for (li, p) in passes.iter().enumerate() {
        let off = match st.align {
            PixelAlign::Center => (block - p.drawn).div_euclid(2),
            PixelAlign::Right => block - p.drawn,
            PixelAlign::Left => 0,
        } - shift;
        let top = li as i64 * pitch;
        let base = (top + above) as f64;
        if sp == 0 {
            // The whole line at once, so letters keep the font's own pairing (kerning, joined scripts).
            if !p.text.trim().is_empty() {
                let m = kurbo::Affine::translate((off as f64, base));
                path.extend((m * &*text_path(&p.text, &spec)).elements().iter().copied());
            }
        } else {
            for (_, ch, x, _) in &p.chars {
                if ch.is_whitespace() {
                    continue;
                }
                let m = kurbo::Affine::translate(((off + x) as f64, base));
                path.extend((m * &*text_path(&ch.to_string(), &spec)).elements().iter().copied());
            }
        }
        lines.push(PixelLine { start: p.start, end: p.end, y: top, x: off, w: p.drawn, h: tall, chars: p.chars.iter().map(|(index, _, x, adv)| PixelChar { index: *index, x: off + x, adv: *adv }).collect() });
    }
    let h = (passes.len() as i64 - 1) * pitch + tall;
    PixelLayout { rects: fill(&path), lines, box_: PixelRect { x: -shift, y: 0, w: block, h }, caret_h: tall, pitch, scale: 1, inks: Vec::new() }
}

/// Spots looked at across and down each pixel.
const SUB: i64 = 4;
/// How many of a pixel's 16 spots must be inside a letter for it to be filled.
const ENOUGH: u8 = 6;

/// The pixels enough of which is inside a path (non-zero winding), as runs along each row.
pub fn fill(path: &BezPath) -> Vec<PixelRect> {
    let mut segs: Vec<(f64, f64, f64, f64)> = Vec::new();
    let (mut start, mut last) = (Point::ZERO, Point::ZERO);
    let close = |a: Point, b: Point, segs: &mut Vec<(f64, f64, f64, f64)>| {
        if a.y != b.y {
            segs.push((a.x, a.y, b.x, b.y));
        }
    };
    kurbo::flatten(path.elements().iter().copied(), TOLERANCE, |el| match el {
        PathEl::MoveTo(p) => {
            close(last, start, &mut segs);
            start = p;
            last = p;
        }
        PathEl::LineTo(p) => {
            close(last, p, &mut segs);
            last = p;
        }
        PathEl::ClosePath => {
            close(last, start, &mut segs);
            last = start;
        }
        _ => {}
    });
    close(last, start, &mut segs);
    if segs.is_empty() {
        return Vec::new();
    }
    let lo = segs.iter().map(|s| s.1.min(s.3)).fold(f64::MAX, f64::min).floor() as i64;
    let hi = segs.iter().map(|s| s.1.max(s.3)).fold(f64::MIN, f64::max).ceil() as i64;
    let left = segs.iter().map(|s| s.0.min(s.2)).fold(f64::MAX, f64::min).floor() as i64 - 1;
    let right = segs.iter().map(|s| s.0.max(s.2)).fold(f64::MIN, f64::max).ceil() as i64 + 1;
    let cols = (right - left).max(1) as usize;
    // Segments sorted by their top, so each sub-row looks only at the ones that can cross it.
    segs.sort_by(|a, b| a.1.min(a.3).total_cmp(&b.1.min(b.3)));
    let mut out = Vec::new();
    let mut live: Vec<usize> = Vec::new();
    let mut next = 0usize;
    let mut cross: Vec<(f64, i32)> = Vec::new();
    let mut count = vec![0u8; cols];
    let sub = SUB as f64;
    for row in lo..hi {
        count.iter_mut().for_each(|c| *c = 0);
        for k in 0..SUB {
            let yc = row as f64 + (k as f64 + 0.5) / sub;
            while next < segs.len() && segs[next].1.min(segs[next].3) <= yc {
                live.push(next);
                next += 1;
            }
            live.retain(|&i| segs[i].1.max(segs[i].3) > yc);
            cross.clear();
            for &i in &live {
                let (x0, y0, x1, y1) = segs[i];
                if (y0 <= yc && y1 > yc) || (y1 <= yc && y0 > yc) {
                    cross.push((x0 + (yc - y0) * (x1 - x0) / (y1 - y0), if y1 > y0 { 1 } else { -1 }));
                }
            }
            cross.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut wind = 0;
            let mut from = 0.0;
            for &(x, d) in &cross {
                let was = wind;
                wind += d;
                if was == 0 && wind != 0 {
                    from = x;
                } else if was != 0 && wind == 0 {
                    // Sub-columns whose centre ((j + 0.5) / SUB from the left) is in [from, x).
                    let (j0, j1) = (((from - left as f64) * sub - 0.5).ceil() as i64, ((x - left as f64) * sub - 0.5).ceil() as i64);
                    for j in j0.max(0)..j1.min(cols as i64 * SUB) {
                        count[(j / SUB) as usize] += 1;
                    }
                }
            }
        }
        let mut c = 0;
        while c < cols {
            if count[c] < ENOUGH {
                c += 1;
                continue;
            }
            let a = c;
            while c < cols && count[c] >= ENOUGH {
                c += 1;
            }
            out.push(PixelRect { x: left + a as i64, y: row, w: (c - a) as i64, h: 1 });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixel::{layout_pixel_text, PixelFont, DEFAULT_PIXEL_TEXT};

    fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
        let mut p = BezPath::new();
        p.move_to((x0, y0));
        p.line_to((x1, y0));
        p.line_to((x1, y1));
        p.line_to((x0, y1));
        p.close_path();
        p
    }

    #[test]
    fn a_square_on_the_grid_is_exactly_its_pixels() {
        let r = fill(&square(1.0, 2.0, 4.0, 4.0));
        assert_eq!(r, vec![PixelRect { x: 1, y: 2, w: 3, h: 1 }, PixelRect { x: 1, y: 3, w: 3, h: 1 }]);
    }

    #[test]
    fn a_pixel_counts_when_enough_of_it_is_inside() {
        // From 0.4 to 2.6 across: the end pixels are 60% in, so three pixels; 0.7 to 2.3 leaves them 30% in, so one.
        assert_eq!(fill(&square(0.4, 0.0, 2.6, 1.0)), vec![PixelRect { x: 0, y: 0, w: 3, h: 1 }]);
        assert_eq!(fill(&square(0.7, 0.0, 2.3, 1.0)), vec![PixelRect { x: 1, y: 0, w: 1, h: 1 }]);
    }

    #[test]
    fn a_thin_stroke_between_two_pixels_still_shows() {
        // A stroke 0.8 wide from 0.6 to 1.4: no pixel centre is inside, but each pixel is 40% covered.
        assert!(!fill(&square(0.6, 0.0, 1.4, 4.0)).is_empty());
    }

    #[test]
    fn a_hole_stays_empty() {
        let mut p = square(0.0, 0.0, 5.0, 5.0);
        // The inside square goes round the other way.
        p.move_to((1.0, 1.0));
        p.line_to((1.0, 4.0));
        p.line_to((4.0, 4.0));
        p.line_to((4.0, 1.0));
        p.close_path();
        let r = fill(&p);
        assert!(r.contains(&PixelRect { x: 0, y: 2, w: 1, h: 1 }) && r.contains(&PixelRect { x: 4, y: 2, w: 1, h: 1 }));
        assert!(!r.iter().any(|q| q.y == 2 && q.x <= 2 && q.x + q.w > 2));
    }

    fn inter(size: i64) -> PixelTextStyle {
        PixelTextStyle { font: PixelFont::of("Inter"), size, ..DEFAULT_PIXEL_TEXT }
    }

    #[test]
    fn any_font_comes_out_as_whole_pixels_that_grow_with_the_size() {
        let small = layout_pixel_text("Hi", &inter(12));
        let big = layout_pixel_text("Hi", &inter(24));
        assert!(!small.rects.is_empty());
        assert!(small.rects.iter().all(|r| r.h == 1 && r.w >= 1));
        assert!(big.box_.w > small.box_.w && big.caret_h > small.caret_h);
        let count = |l: &PixelLayout| l.rects.iter().map(|r| r.w).sum::<i64>();
        assert!(count(&big) > count(&small) * 3);
    }

    #[test]
    fn the_caret_and_lines_work_as_the_built_in_fonts_do() {
        let l = layout_pixel_text("ab\ncd", &inter(16));
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.lines[1].start, 3);
        assert!(l.lines[1].y >= l.caret_h);
        let c = crate::pixel::caret_rect(&l, 1);
        assert!(c.x > 0 && c.h == l.caret_h);
        assert_eq!(crate::pixel::index_at(&l, 0, l.lines[1].y + 1), 3);
    }

    #[test]
    fn letter_spacing_moves_the_letters_apart() {
        let plain = layout_pixel_text("AB", &inter(16));
        let wide = layout_pixel_text("AB", &PixelTextStyle { spacing: 3, ..inter(16) });
        assert_eq!(wide.box_.w, plain.box_.w + 3);
    }

    #[test]
    fn a_font_this_computer_lacks_still_draws_something() {
        let l = layout_pixel_text("Hello", &PixelTextStyle { font: PixelFont::of("No Such Font Anywhere"), ..inter(16) });
        assert!(!l.rects.is_empty());
    }
}

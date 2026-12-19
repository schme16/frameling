//! Where letters go in a line, in art pixels: the one answer the test text and both kinds of font file use.

use crate::glyphs::{Glyph, Letters};
use crate::info::FontInfo;

/// How a character sits: which columns of its artboard show, where the first of them goes, and how far on the next character starts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    /// The ink on the artboard, `(x, y, w, h)`. No width for a space.
    pub ink: (i32, i32, i32, i32),
    pub left: i32,
    pub advance: i32,
}

/// What every letter of a font shares: in a monospaced one, the columns all the letters use between them, `(first, how many)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fit {
    pub mono: Option<(i32, i32)>,
}

impl Fit {
    pub fn of(info: &FontInfo, letters: &Letters) -> Fit {
        if !info.mono {
            return Fit::default();
        }
        let ends = letters.by_char.values().filter_map(Glyph::ink_box).fold((i32::MAX, i32::MIN), |(a, b), k| (a.min(k.0), b.max(k.0 + k.2)));
        Fit { mono: Some(if ends.0 < ends.1 { (ends.0, ends.1 - ends.0) } else { (0, 0) }) }
    }
}

pub fn place(info: &FontInfo, fit: Fit, c: char, g: &Glyph) -> Place {
    let own = info.letters.get(&c).copied().unwrap_or_default();
    let ink = g.ink_box();
    let (left, advance) = match (fit.mono, ink) {
        // Every letter takes the same room, and stands where it was drawn in it.
        (Some((first, wide)), _) => (ink.map_or(0, |b| b.0 - first), wide + info.spacing),
        (None, None) => (0, info.space),
        (None, Some(b)) => (own.before, own.before + b.2 + info.spacing + own.after),
    };
    Place { ink: ink.unwrap_or_default(), left, advance: advance.max(0) }
}

/// One letter of a laid out text: the character, and where the top left of its ink goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Set {
    pub ch: char,
    pub x: i32,
    pub y: i32,
    pub place: Place,
}

/// Lays text out: the letters, and the size of it all. Characters the font doesn't have are skipped, with their number returned. A line
/// breaks at a space when it passes `wrap` art pixels.
pub fn lay_out(info: &FontInfo, letters: &Letters, text: &str, wrap: Option<i32>) -> (Vec<Set>, (i32, i32), usize) {
    let tall = letters.by_char.values().map(|g| g.h as i32).max().unwrap_or(0);
    let line_h = tall + info.line_gap;
    let fit = Fit::of(info, letters);
    let (mut out, mut widest, mut lost, mut y): (Vec<Set>, i32, usize, i32) = Default::default();
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            y += line_h;
        }
        let (mut x, mut last, mut word): (i32, Option<char>, usize) = (0, None, out.len());
        let mut word_x = 0;
        for c in line.chars() {
            let Some(g) = letters.by_char.get(&c) else {
                if c == ' ' {
                    x += info.space;
                } else {
                    lost += 1;
                }
                last = None;
                continue;
            };
            let p = place(info, fit, c, g);
            x += last.filter(|_| !info.mono).map_or(0, |l| info.pair(l, c));
            if c == ' ' {
                x += p.advance;
                (word, word_x) = (out.len(), x);
            } else {
                // The word in hand goes to the next line once it no longer fits (one longer than the line stays where it is).
                if wrap.is_some_and(|w| x + p.left + p.ink.2 > w) && word_x > 0 {
                    y += line_h;
                    for s in &mut out[word..] {
                        s.x -= word_x;
                        s.y += line_h;
                    }
                    x -= word_x;
                    word_x = 0;
                }
                out.push(Set { ch: c, x: x + p.left, y: y + p.ink.1, place: p });
                x += p.advance;
            }
            last = Some(c);
        }
        widest = widest.max(x);
    }
    let widest = out.iter().map(|s| s.x + s.place.ink.2).max().unwrap_or(0).max(if wrap.is_some() { 0 } else { widest });
    (out, (widest, y + tall), lost)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::info::Letter;

    fn font() -> (FontInfo, Letters) {
        let mut l = Letters::default();
        l.put('i', Glyph::from_rows(&["......", "..#...", "..#...", "......"]));
        l.put('o', Glyph::from_rows(&["......", ".###..", ".###..", "......"]));
        l.put(' ', Glyph::from_rows(&["......"; 4]));
        (FontInfo { space: 3, spacing: 1, ..FontInfo::for_height(4) }, l)
    }

    #[test]
    fn letters_are_as_wide_as_their_ink() {
        let (mut f, l) = font();
        let (set, size, lost) = lay_out(&f, &l, "io i?", None);
        assert_eq!(set.iter().map(|s| s.x).collect::<Vec<_>>(), [0, 2, 9]);
        assert_eq!((size, lost), ((11, 4), 1));
        f.set_pair('i', 'o', -1);
        f.set_letter('o', Letter { before: 0, after: 2 });
        assert_eq!(lay_out(&f, &l, "io i", None).0.iter().map(|s| s.x).collect::<Vec<_>>(), [0, 1, 10]);
    }

    #[test]
    fn in_a_monospaced_font_they_stay_where_they_were_drawn() {
        let (mut f, l) = font();
        f.mono = true;
        // The letters use columns 1 to 3 between them, so each takes 3 and the gap.
        assert_eq!(lay_out(&f, &l, "io i", None).0.iter().map(|s| s.x).collect::<Vec<_>>(), [1, 4, 13]);
    }

    #[test]
    fn a_word_that_does_not_fit_goes_to_the_next_line() {
        let (f, l) = font();
        let (set, size, _) = lay_out(&f, &l, "oo oo\no", Some(12));
        assert_eq!(set.iter().map(|s| (s.x, s.y)).collect::<Vec<_>>(), [(0, 1), (4, 1), (0, 5), (4, 5), (0, 9)]);
        assert_eq!(size, (7, 12));
    }
}

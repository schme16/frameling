//! Words kept on a pixel layer, as the Select tools see them: a click picks them, a box or a lasso all the way round them picks them too, and
//! then they move, copy and delete as words. They sit over the drawing's own pixels, so picking them by a click leaves the paint under them
//! alone.

use super::Pixel;
use crate::app::draw::edit::active_drawing_plain;
use crate::app::draw::{Cx, Draw};
use fl_doc::jv::s;
use fl_doc::store::Store;
use fl_pixel::mask::*;
use fl_text::pixel::{inside_text, kept_text_at, kept_texts, KeptText};
use serde_json::{Map, Value};

/// A selection made by clicking words, and which of it is only their letters: the pixels under those stay where they are.
pub struct Letters {
    sel: Mask,
    letters: Mask,
}

/// How many of those are remembered, so Undo going back to an earlier selection still knows it was words.
const KEEP: usize = 24;

/// Where a text's letters are on a grid, moved by whole cells.
pub fn letter_mask(k: &KeptText, w: usize, h: usize, dx: i64, dy: i64) -> Mask {
    let mut m = Mask::empty(w, h);
    for r in &k.layout().rects {
        for y in (k.y + r.y + dy).max(0)..(k.y + r.y + r.h + dy).min(h as i64) {
            for x in (k.x + r.x + dx).max(0)..(k.x + r.x + r.w + dx).min(w as i64) {
                m.bits[y as usize * w + x as usize] = 1;
            }
        }
    }
    m
}

/// The pixels with some words drawn over them, moved by whole cells.
pub fn with_words(pixels: Vec<u8>, words: &[KeptText], w: usize, h: usize, dx: i64, dy: i64) -> Vec<u8> {
    let mut out = pixels;
    for k in words {
        let Some(base) = fl_doc::colour::parse_hex(&k.color) else { continue };
        let l = k.layout();
        let mut ink = vec![0u8; w * h * 4];
        // Each run of letter cells in its own colour (words with one of their own) or the text's.
        for (i, r) in l.rects.iter().enumerate() {
            let c = fl_doc::colour::parse_hex(l.ink(i, &k.color)).unwrap_or(base);
            for y in (k.y + r.y + dy).max(0)..(k.y + r.y + r.h + dy).min(h as i64) {
                for x in (k.x + r.x + dx).max(0)..(k.x + r.x + r.w + dx).min(w as i64) {
                    let at = (y as usize * w + x as usize) * 4;
                    ink[at..at + 4].copy_from_slice(&c);
                }
            }
        }
        out = overlay_pixels(&out, &ink, w, h, 0, 0);
    }
    out
}

/// A selection with the letters of some words (moved by whole cells) in it as well: the ones that came in from off the edge.
pub fn mask_with_words(m: Mask, words: &[KeptText], dx: i64, dy: i64) -> Mask {
    words.iter().fold(m, |m, k| {
        let l = letter_mask(k, m.width, m.height, dx, dy);
        combine_masks(Some(&m), l, SelectOp::Add)
    })
}

/// How many of a text's letter cells are in a selection, and how many are on the grid at all.
fn cover(k: &KeptText, m: &Mask) -> (usize, usize) {
    let l = letter_mask(k, m.width, m.height, 0, 0);
    l.bits.iter().zip(&m.bits).fold((0, 0), |(a, b), (l, s)| if *l == 0 { (a, b) } else { (a + (*s != 0) as usize, b + 1) })
}

/// The words a selection goes all the way round.
pub fn covered(texts: Vec<KeptText>, m: &Mask) -> Vec<KeptText> {
    texts.into_iter().filter(|k| matches!(cover(k, m), (a, b) if b > 0 && a == b)).collect()
}

/// The words on the drawing showing on the active layer.
pub fn words_here(store: &Store) -> Vec<KeptText> {
    let ui = store.ui();
    active_drawing_plain(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")).map(kept_texts).unwrap_or_default()
}

/// The words under a cell of the active layer.
pub fn word_at(store: &Store, cell: (i64, i64)) -> Option<KeptText> {
    let ui = store.ui();
    kept_text_at(active_drawing_plain(store.doc(), ui.active_layer_id.as_deref(), ui.frame)?, cell.0, cell.1)
}

/// Is a cell in the box of any of these words, moved by whole cells?
pub fn in_words(words: &[KeptText], cell: (i64, i64), dx: i64, dy: i64) -> bool {
    words.iter().any(|k| inside_text(&k.layout(), cell.0 - k.x - dx, cell.1 - k.y - dy, 1))
}

/// New copies of words, each with an id of its own.
pub fn fresh(words: Vec<KeptText>) -> Vec<KeptText> {
    words.into_iter().map(|k| KeptText { id: fl_doc::doc::uid("pt"), ..k }).collect()
}

/// Changes a drawing's words: takes some off, then puts these where they are now (in their own place in the pile when they were there).
pub fn put_words(o: &mut Map<String, Value>, off: &[String], words: &[KeptText], dx: i64, dy: i64) {
    if off.is_empty() && words.is_empty() {
        return;
    }
    let mut texts: Vec<Value> = o.get("texts").and_then(Value::as_array).cloned().unwrap_or_default();
    for k in words {
        let v = KeptText { x: k.x + dx, y: k.y + dy, ..k.clone() }.to_json();
        match texts.iter().position(|t| s(t, "id") == Some(k.id.as_str())) {
            Some(i) => texts[i] = v,
            None => texts.push(v),
        }
    }
    texts.retain(|t| !s(t, "id").is_some_and(|i| off.iter().any(|x| x == i)));
    if texts.is_empty() {
        o.shift_remove("texts");
    } else {
        o.insert("texts".into(), Value::Array(texts));
    }
}

impl Pixel {
    /// Remembers that a selection is the letters of words, not the pixels under them.
    pub(super) fn note_letters(&mut self, sel: Mask, letters: Mask) {
        self.letters.retain(|l| l.sel != sel);
        if self.letters.len() >= KEEP {
            self.letters.remove(0);
        }
        self.letters.push(Letters { sel, letters });
    }

    /// The part of a selection that is only letters, when it was made by clicking words.
    pub(super) fn letters_of(&self, sel: &Mask) -> Option<Mask> {
        self.letters.iter().rev().find(|l| l.sel == *sel).map(|l| l.letters.clone())
    }
}

impl Draw {
    /// What a selection takes: the words it goes round, and the part of it that takes pixels.
    pub(super) fn picked_words(&self, store: &Store, sel: &Mask) -> (Vec<KeptText>, Mask) {
        let words = covered(words_here(store), sel);
        let pixels = match self.px.letters_of(sel) {
            Some(l) => combine_masks(Some(sel), l, SelectOp::Subtract),
            None => sel.clone(),
        };
        (words, pixels)
    }

    /// Picks words: their letters are the selection.
    pub(super) fn pick_word(&mut self, k: &KeptText, (w, h): (usize, usize), op: SelectOp, cx: &mut Cx) {
        let m = letter_mask(k, w, h, 0, 0);
        let was = self.px.selection();
        let old = was.as_ref().and_then(|s| self.px.letters_of(s));
        let sel = combine_masks(was.as_ref(), m.clone(), op);
        let letters = match (op, old) {
            (SelectOp::Replace, _) => Some(m),
            (SelectOp::Add, Some(l)) => Some(combine_masks(Some(&l), m, SelectOp::Add)),
            (SelectOp::Add, None) => Some(m),
            (_, Some(l)) => Some(l),
            (_, None) => None,
        };
        self.set_pixel_selection(Some(sel.clone()), cx);
        if let Some(l) = letters {
            self.px.note_letters(sel, l);
        }
    }

    /// Says so when a box or a lasso only caught part of some words, and nothing else.
    pub(super) fn say_words_whole(&mut self, cx: &Cx) {
        let Some(m) = self.px.sel.clone() else { return };
        let (mut part, mut whole) = (false, false);
        for k in words_here(cx.store) {
            let (a, b) = cover(&k, &m);
            part |= a > 0 && a < b;
            whole |= b > 0 && a == b;
        }
        if part && !whole {
            self.hints.push("Words are picked whole. Go all the way round them, or click them.".into());
        }
    }

    /// Why the selection can't be stretched, turned or flipped: there are words in it. None when there aren't.
    pub(in crate::app::draw) fn words_in_the_way(&self, store: &Store) -> Option<&'static str> {
        let sel = self.px.selection()?;
        let words = match &self.px.float {
            Some(f) => f.has_words(),
            None => !covered(words_here(store), &sel).is_empty(),
        };
        words.then_some(WORDS_STAY)
    }
}

pub const WORDS_STAY: &str = "Words can be moved, but not stretched, turned or flipped. Run Turn pixel text into pixels first (Ctrl+K finds it), then they can.";

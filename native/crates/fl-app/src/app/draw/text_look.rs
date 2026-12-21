//! The look (font, size, weight) of the words being typed into, as the options change it: just the letters that are highlighted, or all of
//! them when none are or every one is. The options are drawn without the tools in reach, so the tools leave word here of what is
//! highlighted, and the options leave word of what to change on pixel text and which font is being tried.

use super::pixel_text::{self, put_style, style};
use super::{text_ops, Draw, Live};
use fl_doc::jv::s;
use fl_doc::store::Store;
use fl_text::parts::{self, Look, Mixed, Part};
use fl_text::pixel::{look_of, style_with, PixelTextStyle};
use serde_json::Value;
use std::cell::RefCell;

/// Pixel text being typed: its parts, how many letters it has and the ones highlighted.
#[derive(Clone)]
struct PixelNow {
    parts: Vec<Part>,
    n: usize,
    range: Option<(usize, usize)>,
}

#[derive(Default)]
struct Word {
    /// The highlighted letters of a vector text, when they are only some of them.
    vector: Option<(String, (usize, usize))>,
    pixel: Option<PixelNow>,
    /// Changes asked of the pixel text being typed.
    asks: Vec<(Option<(usize, usize)>, Look)>,
    /// Colour A changed from the first to the second for highlighted pixel words: the rest keep the colour they were drawn in.
    pin: Option<(String, String)>,
    trying: Option<Look>,
}

thread_local! {
    static WORD: RefCell<Word> = RefCell::new(Word::default());
}

/// The highlight as a range when it is some of the letters: none of them, or every one, is the whole text.
pub(super) fn some_of(a: usize, b: usize, n: usize) -> Option<(usize, usize)> {
    let (a, b) = (a.min(b), a.max(b).min(n));
    (a < b && (a, b) != (0, n)).then_some((a, b))
}

/// The highlighted letters of this vector text, when only some are.
pub fn highlighted(id: Option<&str>) -> Option<(usize, usize)> {
    WORD.with(|w| w.borrow().vector.as_ref().filter(|(i, _)| Some(i.as_str()) == id).map(|v| v.1))
}

/// What the options show for a vector text: the look of its highlighted letters (or of all of them), and what differs among them.
pub fn shown(sh: &Value) -> (Look, Mixed) {
    let n = fl_text::edit::len(s(sh, "text").unwrap_or(""));
    parts::shown(&parts::of_shape(sh), &parts::base_of(sh), n, highlighted(s(sh, "id")))
}

/// What the options show for pixel text: the same for the words being typed, or what new words start with.
pub fn shown_style() -> (PixelTextStyle, Mixed) {
    let base = style();
    match WORD.with(|w| w.borrow().pixel.clone()) {
        Some(p) => {
            let (l, m) = parts::shown(&p.parts, &look_of(&base), p.n, p.range);
            (style_with(&base, &l), m)
        }
        None => (base, Mixed::default()),
    }
}

/// Changes the look of pixel text: the highlighted letters, or all of them and what new words start with.
pub fn set_pixel_look(look: Look) {
    let range = WORD.with(|w| {
        let mut w = w.borrow_mut();
        let range = w.pixel.as_ref().map(|p| p.range)?;
        w.asks.push((range, look.clone()));
        range
    });
    if range.is_none() {
        put_style(|st| *st = style_with(st, &look));
    }
}

/// Colours the highlighted pixel words, when only some are (false when not): colour A goes from `old` to `c` and the other words keep
/// the colour they were drawn in.
pub fn colour_pixel_words(old: &str, c: &str) -> bool {
    WORD.with(|w| {
        let mut w = w.borrow_mut();
        let Some(range) = w.pixel.as_ref().and_then(|p| p.range) else { return false };
        w.asks.push((Some(range), Look { color: Some(c.to_string()), ..Default::default() }));
        w.pin = Some((old.to_string(), c.to_string()));
        true
    })
}

/// Shows the words in a look without keeping it, for as long as the options go on asking (a font under the pointer in the list).
pub fn try_look(look: Option<Look>) {
    if look.is_some() {
        WORD.with(|w| w.borrow_mut().trying = look);
    }
}

impl Draw {
    /// Leaves word of what is highlighted, for the options.
    pub(super) fn text_look_tell(&self) {
        let vector = self.text.session.as_ref().and_then(|ses| Some((ses.id.clone()?, some_of(ses.caret, ses.anchor, fl_text::edit::len(&ses.text))?)));
        let pixel = self.text.pixel.as_ref().map(|ses| {
            let n = ses.text.chars().count();
            PixelNow { parts: ses.parts.clone(), n, range: some_of(ses.start, ses.end, n) }
        });
        WORD.with(|w| {
            let mut w = w.borrow_mut();
            (w.vector, w.pixel) = (vector, pixel);
        });
    }

    /// Takes the changes the options asked of the pixel text being typed.
    pub(super) fn text_look_take(&mut self) {
        let (asks, pin) = WORD.with(|w| {
            let mut w = w.borrow_mut();
            (std::mem::take(&mut w.asks), w.pin.take())
        });
        if asks.is_empty() {
            return;
        }
        if let Some(ses) = self.text.pixel.as_mut() {
            if let Some((old, now)) = pin {
                ses.colour = Some(pixel_text::colour_of(ses, &old));
                ses.colour_a = now;
            }
            let n = ses.text.chars().count();
            for (range, look) in asks {
                ses.parts = match range {
                    Some((a, b)) => parts::set(&ses.parts, n, a, b, &look, &look_of(&style())),
                    None => parts::cleared(&ses.parts, &look),
                };
            }
            self.live_changed = true;
        }
        self.text_look_tell();
    }

    /// Once the options have been drawn: takes what they changed, and the font being tried while a font list is open. True when the page
    /// has to be drawn again.
    pub fn text_look_after_options(&mut self, list_open: bool) -> bool {
        self.text_look_take();
        let want = WORD.with(|w| w.borrow_mut().trying.take()).filter(|_| list_open);
        if want != self.text.trying {
            self.text.trying = want;
            self.live_changed = true;
        }
        self.live_changed
    }

    /// The page with the picked text in the look being tried.
    pub(super) fn text_try_live(&self, store: &Store) -> Option<Live> {
        let look = self.text.trying.as_ref().filter(|_| self.text.pixel.is_none())?;
        let (drawing_id, shapes) = text_ops::tried(store, look)?;
        Some(Live::Erased { drawing_id, shapes })
    }
}

impl pixel_text::Session {
    /// The words laid out, in the look being tried if there is one.
    pub(super) fn layout_trying(&self, trying: Option<&Look>) -> fl_text::pixel::PixelLayout {
        let base = style();
        let Some(look) = trying else { return fl_text::pixel::layout_pixel_parts(&self.text, &base, &self.parts) };
        let n = self.text.chars().count();
        match some_of(self.start, self.end, n) {
            Some((a, b)) => fl_text::pixel::layout_pixel_parts(&self.text, &base, &parts::set(&self.parts, n, a, b, look, &look_of(&base))),
            None => fl_text::pixel::layout_pixel_parts(&self.text, &style_with(&base, look), &parts::cleared(&self.parts, look)),
        }
    }
}

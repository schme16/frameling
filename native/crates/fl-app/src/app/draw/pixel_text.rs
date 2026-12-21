//! Pixel text (`src/text/pixel/`): the Text tool on a pixel layer. Click, type, and the words float over the picture as pixels on the grid
//! in colour A, with no smoothing; Esc (or Ctrl+Enter, or clicking away) keeps them on the drawing as words, as one undo step. They are
//! turned into pixels each time the picture is drawn (`fl_render::pixels::pixel_texts_cached`), so a click on them later opens them for
//! typing again, in any font. Turn into pixels (`text.pixelBake`) paints them in for good, to paint or erase over.
//!
//! The letters come from the two little built-in pixel fonts or any other font (`fl_text::pixel`, `fl_text::pixel_outline`).

use super::pixel::edit::PixelEdit;
use super::edit::EditOpts;
use super::{Cx, Draw, Then};
use crate::app::controls::font_picker::{font_entries, Entry, Face};
use fl_doc::colour::parse_hex;
use fl_doc::jv::{f_or, list, s};
use fl_doc::store::UiPatch;
use fl_pen::stream::ToolPointer;
use fl_pixel::ink::Ink;
use fl_pixel::px::doc_to_pixel;
use fl_text::edit;
use fl_text::pixel::{caret_rect, index_at, inside_text, kept_text_at, kept_text_near, kept_texts, selection_rects, KeptText, PixelLayout, PixelTextStyle, DEFAULT_PIXEL_TEXT};
use serde_json::Value;
use super::text_look::set_pixel_look;
use fl_text::parts::Look;
use std::cell::RefCell;

/// The words being typed, floating over a pixel layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub layer_id: String,
    pub frame: f64,
    /// The cell the text starts at (or is centred on, or ends at, by its line up).
    pub at: (i64, i64),
    pub text: String,
    /// The selection, as letter positions (equal for a plain caret).
    pub start: usize,
    pub end: usize,
    /// What an input method is composing, not yet part of the text.
    pub preedit: String,
    /// When the caret last moved, so it shows solid while you type.
    pub moved: std::time::Instant,
    /// The kept text being typed into again (its id, and the drawing it is on), or None for new words.
    pub editing: Option<(String, String)>,
    /// The kept text's own colour, used until colour A is changed while typing.
    pub colour: Option<String>,
    /// Colour A when the typing began.
    pub colour_a: String,
    /// Stretches of the words with a look of their own.
    pub parts: Vec<fl_text::parts::Part>,
}

fn file() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("pixel-text.json"))
}

thread_local! {
    static STYLE: RefCell<Option<PixelTextStyle>> = const { RefCell::new(None) };
}

/// How new pixel text looks (`getPixelText`), remembered between runs.
pub fn style() -> PixelTextStyle {
    STYLE.with(|d| {
        d.borrow_mut().get_or_insert_with(|| file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| PixelTextStyle::from_json(&v)).unwrap_or(DEFAULT_PIXEL_TEXT)).clone()
    })
}

/// `setPixelText`: what is the whole text's (spacing, line up), and what new words start with. The font, size, bold and italic of words being
/// typed go through `text_look::set_pixel_look`, as they can be a few letters' own.
pub fn set_style(f: impl FnOnce(&mut PixelTextStyle)) {
    put_style(f);
}

pub(super) fn put_style(f: impl FnOnce(&mut PixelTextStyle)) {
    let before = style();
    let mut now = before.clone();
    f(&mut now);
    let now = now.clean();
    if now == before {
        return;
    }
    if let Some(p) = file() {
        let _ = crate::app::shell::prefs::write_atomic(&p, serde_json::to_string_pretty(&now.to_json()).unwrap_or_default().as_bytes());
    }
    STYLE.with(|c| *c.borrow_mut() = Some(now));
}

/// Bigger or smaller by one step (the scale of a built-in font, the size of any other): the highlighted letters, or all of them.
pub fn bigger(by: i64) {
    let mut st = super::text_look::shown_style().0;
    st.bigger(by);
    set_pixel_look(if st.font.is_builtin() { Look { scale: Some(st.scale as f64), ..Default::default() } } else { Look { size: Some(st.size as f64), ..Default::default() } });
}

/// A pixel text font as a row of the font list.
pub fn font_entry(f: &fl_text::pixel::PixelFont) -> Entry {
    if f.is_builtin() {
        Entry { key: f.id().into(), label: f.name().into(), note: "", face: Face::Pixel(f.clone()), top: true }
    } else {
        Entry::font(f.name())
    }
}

/// The fonts pixel text offers: the two built-in pixel fonts, then the fonts Frameling ships and every one on this computer. A font in use
/// that this computer lacks is listed too, so the list can show it.
pub fn font_choices(current: &fl_text::pixel::PixelFont) -> Vec<Entry> {
    use fl_text::pixel::PixelFont;
    let own = [PixelFont::Classic, PixelFont::Tiny].map(|f| Entry { note: "pixel font", ..font_entry(&f) });
    own.into_iter().chain(font_entries(if current.is_builtin() { "" } else { current.name() })).collect()
}

/// The colour the words are drawn in: a kept text's own, until colour A is changed while it is typed into.
pub(super) fn colour_of(ses: &Session, ui_colour: &str) -> String {
    match &ses.colour {
        Some(c) if ui_colour == ses.colour_a => c.clone(),
        _ => ui_colour.to_string(),
    }
}

/// The drawing showing on a layer at a frame.
fn drawing_at<'a>(doc: &'a Value, layer_id: &str, frame: f64) -> Option<&'a Value> {
    super::edit::active_drawing_plain(doc, Some(layer_id), frame)
}

fn chars(t: &str) -> usize {
    t.chars().count()
}

fn byte_at(t: &str, ch: usize) -> usize {
    t.char_indices().nth(ch).map(|(b, _)| b).unwrap_or(t.len())
}

/// The gap between letters at a character position, and back: pixel text counts characters where `fl_text::edit` counts whole letters.
fn letter_at(t: &str, ch: usize) -> usize {
    edit::len(&t[..byte_at(t, ch)])
}

fn chars_at(t: &str, (a, b): (usize, usize)) -> (usize, usize) {
    (chars(&edit::slice(t, 0, a)), chars(&edit::slice(t, 0, b)))
}

impl Session {
    pub(super) fn layout(&self) -> PixelLayout {
        self.layout_trying(None)
    }

    fn set(&mut self, text: String, start: usize, end: usize) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let n = chars(&text);
        self.text = text;
        self.start = start.min(n);
        self.end = end.min(n);
        self.moved = std::time::Instant::now();
    }

    /// Puts words where the selection is (or the caret), leaving the caret after them.
    fn insert(&mut self, with: &str) {
        let (lo, hi) = (self.start.min(self.end), self.start.max(self.end));
        let mut t = self.text.clone();
        t.replace_range(byte_at(&self.text, lo)..byte_at(&self.text, hi), with);
        self.parts = fl_text::parts::replaced(&self.parts, chars(&self.text), lo, hi, chars(with));
        let at = lo + chars(with);
        self.set(t, at, at);
    }

    fn delete(&mut self, forward: bool) {
        if self.start != self.end {
            return self.insert("");
        }
        let n = chars(&self.text);
        let (from, to) = if forward { (self.end, (self.end + 1).min(n)) } else { (self.end.saturating_sub(1), self.end) };
        if from == to {
            return;
        }
        self.parts = fl_text::parts::replaced(&self.parts, n, from, to, 0);
        let mut t = self.text.clone();
        t.replace_range(byte_at(&self.text, from)..byte_at(&self.text, to), "");
        self.set(t, from, from);
    }

    /// Moves the caret by a key (Shift keeps the other end).
    fn go(&mut self, key: egui::Key, extend: bool) {
        let l = self.layout();
        let line = l.lines.iter().position(|ln| self.end >= ln.start && self.end <= ln.end).unwrap_or(0);
        let ln = &l.lines[line];
        let to = match key {
            egui::Key::ArrowLeft => self.end.saturating_sub(1),
            egui::Key::ArrowRight => (self.end + 1).min(chars(&self.text)),
            egui::Key::Home => ln.start,
            egui::Key::End => ln.end,
            egui::Key::ArrowUp | egui::Key::ArrowDown => {
                let x = caret_rect(&l, self.end).x;
                let other = if key == egui::Key::ArrowUp { line.checked_sub(1) } else { (line + 1 < l.lines.len()).then_some(line + 1) };
                match other {
                    Some(o) => index_at(&l, x, l.lines[o].y),
                    None => if key == egui::Key::ArrowUp { 0 } else { chars(&self.text) },
                }
            }
            _ => self.end,
        };
        self.end = to;
        if !extend {
            self.start = to;
        }
        self.moved = std::time::Instant::now();
    }
}

impl Draw {
    /// Mouse down with the Text tool on a pixel layer: start typing here, move the caret, or finish and start somewhere new.
    pub(super) fn pixel_text_down(&mut self, layer: &Value, e: &ToolPointer, cx: &mut Cx) {
        let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
        let cell = doc_to_pixel(e.x, e.y, ps);
        let layer_id = s(layer, "id").unwrap_or("").to_string();
        let give = ((super::text::grab(cx.zoom) / ps).ceil() as i64).max(1);
        if let Some(ses) = self.text.pixel.as_ref() {
            let l = ses.layout();
            let (x, y) = (cell.x - ses.at.0, cell.y - ses.at.1);
            // A little outside the letters still counts, as that is where a highlight from either end begins; other words right under the press
            // have it first, and an empty box has no letters to miss.
            let mine = ses.editing.as_ref().map(|(id, _)| id.clone());
            let other = || drawing_at(cx.store.doc(), &layer_id, cx.store.ui().frame).and_then(|d| kept_text_at(d, cell.x, cell.y)).is_some_and(|k| Some(k.id) != mine);
            let near = inside_text(&l, x, y, 1) || (!ses.text.is_empty() && inside_text(&l, x, y, give) && !other());
            if ses.layer_id == layer_id && near {
                // The caret goes there: a double click takes the word, a triple click all of it, Shift keeps the other end.
                let i = index_at(&l, x, y);
                let clicks = self.text.clicked(e, cx.zoom);
                let ses = self.text.pixel.as_mut().expect("checked");
                let (from, to) = match clicks {
                    3 => (0, chars(&ses.text)),
                    2 => {
                        self.text.word = edit::word_clicked(&ses.text, letter_at(&ses.text, i));
                        chars_at(&ses.text, self.text.word)
                    }
                    _ if e.shift => (ses.start, i),
                    _ => (i, i),
                };
                ses.set(ses.text.clone(), from, to);
                self.text.pdrag = Some(from);
                self.live_changed = true;
                return;
            }
            // A click away finishes the words, and, when the remembered choice `text.pixelClickAway` is "new", starts new ones where it
            // landed. (Today's choice is silent: it is changed in Preferences, under Behaviour, and never asked.)
            let again = cx.choices.current_choice("text.pixelClickAway").as_deref() == Some("new");
            self.pixel_text_stop(cx);
            // Words already kept there open for typing whatever the choice says.
            if !again && !self.pixel_text_open(&layer_id, cell.x, cell.y, give, cx) {
                return;
            }
            if self.text.pixel.is_some() {
                self.text.clicks_so_far(e, 1);
                return;
            }
        } else if self.pixel_text_open(&layer_id, cell.x, cell.y, give, cx) {
            self.text.clicks_so_far(e, 1);
            return;
        }
        self.text.clicks_so_far(e, 1);
        let (_, problem) = super::edit::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            return self.say(p);
        }
        self.text.pdrag = None;
        self.text.pixel = Some(Session { layer_id, frame: cx.store.ui().frame, at: (cell.x, cell.y), text: String::new(), start: 0, end: 0, preedit: String::new(), moved: std::time::Instant::now(), editing: None, colour: None, colour_a: cx.store.ui().color.clone(), parts: Vec::new() });
        self.live_changed = true;
    }

    /// Opens the kept text under a cell of a layer for typing, with the caret where the click was: its look becomes the tool's. False when
    /// there are no kept words there.
    /// `give` is how many cells outside the letters still count.
    fn pixel_text_open(&mut self, layer_id: &str, x: i64, y: i64, give: i64, cx: &mut Cx) -> bool {
        let frame = cx.store.ui().frame;
        let Some(d) = drawing_at(cx.store.doc(), layer_id, frame) else { return false };
        let Some(k) = kept_text_at(d, x, y).or_else(|| kept_text_near(d, x, y, give)) else { return false };
        let drawing_id = s(d, "id").unwrap_or("").to_string();
        let i = index_at(&k.layout(), x - k.x, y - k.y);
        set_style(|st| *st = k.style.clone());
        self.text.pdrag = Some(i);
        self.text.pixel = Some(Session { layer_id: layer_id.to_string(), frame, at: (k.x, k.y), text: k.text, start: i, end: i, preedit: String::new(), moved: std::time::Instant::now(), editing: Some((k.id, drawing_id)), colour: Some(k.color), colour_a: cx.store.ui().color.clone(), parts: k.parts });
        self.live_changed = true;
        true
    }

    /// A double click on kept words with the Select tool types into them: the Text tool takes over, with the caret where you clicked. True
    /// when it did (the click is then not a Select click).
    pub(super) fn select_double_pixel_text(&mut self, layer: &Value, e: &ToolPointer, cx: &mut Cx) -> bool {
        if !self.select_clicked_twice(e, cx.zoom) || self.text.active() {
            return false;
        }
        // Words still being moved land first, so they are where they look to be.
        if self.px.is_floating() {
            self.drop_floating(cx);
        }
        let cell = doc_to_pixel(e.x, e.y, f_or(layer, "pixelSize", 1.0).max(1.0));
        if !self.pixel_text_open(s(layer, "id").unwrap_or(""), cell.x, cell.y, 1, cx) {
            return false;
        }
        self.forget_select_click();
        // One more click straight after makes it a triple click.
        self.text.clicks_so_far(e, 2);
        self.text.pdrag = None;
        self.px.sg = None;
        // The outline round the letters as they were would be wrong as soon as you type.
        self.set_pixel_selection(None, cx);
        cx.store.set_ui(UiPatch { tool: Some("text".into()), ..Default::default() });
        true
    }

    /// While kept words are typed into, the page is drawn without them (the tool draws them as they are being typed).
    pub(super) fn pixel_text_live(&self) -> Option<super::Live> {
        let (text_id, drawing_id) = self.text.pixel.as_ref()?.editing.clone()?;
        Some(super::Live::TextOut { drawing_id, text_id })
    }

    /// Dragging over the words selects them.
    pub(super) fn pixel_text_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(from) = self.text.pdrag else { return };
        let (clicks, word) = (self.text.clicks(), self.text.word);
        if clicks == 3 {
            return;
        }
        let Some(ses) = self.text.pixel.as_mut() else { return };
        let ps = ses_pixel_size(cx, &ses.layer_id);
        let cell = doc_to_pixel(e.x, e.y, ps);
        let l = ses.layout();
        let i = index_at(&l, cell.x - ses.at.0, cell.y - ses.at.1);
        let to = if clicks == 2 { chars_at(&ses.text, edit::word_drag(&ses.text, word, letter_at(&ses.text, i))) } else { (from, i) };
        if (ses.start, ses.end) != to {
            (ses.start, ses.end) = to;
            ses.moved = std::time::Instant::now();
            self.live_changed = true;
        }
    }

    /// Finishes the typing: the words are kept on the drawing of the layer (and frame) the typing began on, as one undo step. New words
    /// that are only spaces keep nothing; kept words typed down to nothing are taken off.
    pub fn pixel_text_stop(&mut self, cx: &mut Cx) {
        self.text.pdrag = None;
        self.text_look_take();
        let Some(ses) = self.text.pixel.take() else { return };
        self.live_changed = true;
        let gone = ses.text.trim().is_empty();
        if gone && ses.editing.is_none() {
            return;
        }
        let layer = list(cx.store.doc(), "layers").iter().find(|l| s(l, "id") == Some(ses.layer_id.as_str())).cloned();
        let Some(layer) = layer.filter(|l| s(l, "kind") == Some("pixel")) else { return };
        if layer.get("locked").and_then(Value::as_bool) == Some(true) {
            return self.hints.push("That layer is locked, so the words weren't kept. Unlock it in the timeline and try again.".into());
        }
        if layer.get("visible").and_then(Value::as_bool) == Some(false) {
            return self.hints.push("That layer is hidden, so the words weren't kept. Show it in the timeline and try again.".into());
        }
        let colour = colour_of(&ses, &cx.store.ui().color);
        let Some(rgba) = parse_hex(&colour) else { return };
        let colour = on_palette(cx.store.doc(), &layer, rgba);
        let id = ses.editing.as_ref().map(|e| e.0.clone()).unwrap_or_else(|| fl_doc::doc::uid("pt"));
        let kept = KeptText { id: id.clone(), text: ses.text.clone(), x: ses.at.0, y: ses.at.1, color: colour, style: style(), parts: ses.parts.clone() };
        let label = if gone { "Delete pixel text" } else if ses.editing.is_some() { "Change pixel text" } else { "Type pixel text" };
        self.on_layer_frame(cx, &ses.layer_id, ses.frame, |me, cx| {
            me.edit(cx, label, EditOpts { adds: !gone, pixel: true, ..Default::default() }, Then::Nothing, move |d, t| {
                if let Some(Value::Object(o)) = d.at(&fl_doc::path!["drawings", &t.drawing_id]) {
                    let mut texts: Vec<Value> = o.get("texts").and_then(Value::as_array).cloned().unwrap_or_default();
                    let at = texts.iter().position(|v| s(v, "id") == Some(id.as_str()));
                    match (gone, at) {
                        (true, Some(i)) => {
                            texts.remove(i);
                        }
                        (false, Some(i)) => texts[i] = kept.to_json(),
                        (false, None) => texts.push(kept.to_json()),
                        (true, None) => {}
                    }
                    if texts.is_empty() {
                        o.shift_remove("texts");
                    } else {
                        o.insert("texts".into(), Value::Array(texts));
                    }
                }
            });
        });
    }

    /// Runs `f` with a layer and frame made the active ones, then puts back the ones that were: an edit goes to the layer and frame the
    /// typing started on, even if you clicked another one to finish.
    fn on_layer_frame(&mut self, cx: &mut Cx, layer_id: &str, frame: f64, f: impl FnOnce(&mut Draw, &mut Cx)) {
        let was = (cx.store.ui().active_layer_id.clone(), cx.store.ui().frame);
        let moved = was.0.as_deref() != Some(layer_id) || was.1 != frame;
        if moved {
            cx.store.set_ui(UiPatch { active_layer_id: Some(Some(layer_id.to_string())), frame: Some(frame), ..Default::default() });
        }
        f(self, cx);
        if moved {
            cx.store.set_ui(UiPatch { active_layer_id: Some(was.0), frame: Some(was.1), ..Default::default() });
        }
    }

    /// Turn into pixels (`text.pixelBake`): the kept words on the drawing showing on the active layer (the ones being typed, if any) are
    /// painted into its pixels and stop being words, as one undo step: then they can be painted and erased over like any pixels.
    pub fn pixel_text_bake(&mut self, cx: &mut Cx) {
        if let Some(ses) = &self.text.pixel {
            let (layer_id, frame) = (ses.layer_id.clone(), ses.frame);
            self.pixel_text_stop(cx);
            return self.on_layer_frame(cx, &layer_id, frame, |me, cx| me.bake_active(cx));
        }
        self.bake_active(cx);
    }

    fn bake_active(&mut self, cx: &mut Cx) {
        let ui = cx.store.ui();
        let (li, problem) = super::edit::active_layer(cx.store.doc(), ui.active_layer_id.as_deref());
        if let Some(p) = problem {
            return self.say(p);
        }
        let Some(layer) = li.map(|i| list(cx.store.doc(), "layers")[i].clone()) else { return };
        if s(&layer, "kind") != Some("pixel") {
            return self.hints.push("Pixel text lives on pixel layers. Pick the pixel layer with the words in the timeline.".into());
        }
        let texts = super::edit::active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame).map(kept_texts).unwrap_or_default();
        if texts.is_empty() {
            return self.hints.push("There are no words to turn into pixels on this layer at this frame. Words typed with the Text tool on a pixel layer stay words until you do.".into());
        }
        let o = self.px.opts.clone();
        let mut edit = PixelEdit::new(cx.store, &layer, &o, None, true);
        for k in &texts {
            let Some(c) = parse_hex(&k.color) else { continue };
            let l = k.layout();
            for (i, r) in l.rects.iter().enumerate() {
                let mut ink = Ink::solid(parse_hex(l.ink(i, &k.color)).unwrap_or(c));
                for y in 0..r.h {
                    for x in 0..r.w {
                        edit.paint(k.x + r.x + x, k.y + r.y + y, &mut ink);
                    }
                }
            }
        }
        let from = edit.from.clone();
        let placed = edit.finish();
        self.commit_block_then(cx, "Turn pixel text into pixels", placed, true, from, |o| {
            o.shift_remove("texts");
        });
        self.live_changed = true;
    }

    /// The typing and keys of a frame, while pixel text is being typed.
    pub(super) fn pixel_text_events(&mut self, events: &[egui::Event], ctx: &egui::Context, cx: &mut Cx) {
        self.text_look_take();
        for ev in events {
            let Some(ses) = self.text.pixel.as_mut() else { return };
            match ev {
                egui::Event::Text(t) => {
                    let t: String = t.chars().filter(|c| !c.is_control() || *c == '\n').collect();
                    if !t.is_empty() {
                        ses.insert(&t);
                    }
                }
                egui::Event::Paste(t) => ses.insert(&t.replace("\r\n", "\n").replace('\r', "\n")),
                egui::Event::Copy | egui::Event::Cut => {
                    let (lo, hi) = (ses.start.min(ses.end), ses.start.max(ses.end));
                    if lo != hi {
                        ctx.copy_text(ses.text.chars().skip(lo).take(hi - lo).collect());
                        if matches!(ev, egui::Event::Cut) {
                            ses.insert("");
                        }
                    }
                }
                egui::Event::Ime(egui::ImeEvent::Preedit { text: t, .. }) => ses.preedit = t.clone(),
                egui::Event::Ime(egui::ImeEvent::Commit(t)) => {
                    ses.preedit.clear();
                    if !t.is_empty() {
                        ses.insert(t);
                    }
                }
                egui::Event::Ime(_) => ses.preedit.clear(),
                egui::Event::Key { key, pressed: true, modifiers: m, .. } => {
                    if !ses.preedit.is_empty() {
                        continue;
                    }
                    let word = m.command || m.ctrl;
                    match *key {
                        egui::Key::Escape => self.pixel_text_stop(cx),
                        egui::Key::Enter if word => self.pixel_text_stop(cx),
                        egui::Key::Enter => ses.insert("\n"),
                        egui::Key::Backspace => ses.delete(false),
                        egui::Key::Delete => ses.delete(true),
                        // Alt and the arrows move the whole text by whole pixels.
                        egui::Key::ArrowLeft | egui::Key::ArrowRight | egui::Key::ArrowUp | egui::Key::ArrowDown if m.alt => {
                            let (dx, dy) = match *key {
                                egui::Key::ArrowLeft => (-1, 0),
                                egui::Key::ArrowRight => (1, 0),
                                egui::Key::ArrowUp => (0, -1),
                                _ => (0, 1),
                            };
                            ses.at = (ses.at.0 + dx, ses.at.1 + dy);
                        }
                        // Ctrl and up or down change the size while you type.
                        egui::Key::ArrowUp if word => {
                            self.text_look_tell();
                            bigger(1);
                            self.text_look_take();
                        }
                        egui::Key::ArrowDown if word => {
                            self.text_look_tell();
                            bigger(-1);
                            self.text_look_take();
                        }
                        egui::Key::ArrowLeft | egui::Key::ArrowRight | egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::Home | egui::Key::End => ses.go(*key, m.shift),
                        egui::Key::A if word => {
                            (ses.start, ses.end) = (0, chars(&ses.text));
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            self.live_changed = true;
        }
    }

    /// Stops the typing when the tool is put down, or the document changed under it.
    pub(super) fn pixel_text_frame(&mut self, cx: &mut Cx) {
        if self.text.pixel.is_some() && cx.store.ui().tool != "text" {
            self.pixel_text_stop(cx);
        }
    }
}

/// A colour as the layer takes it: its nearest palette colour when the layer's palette lock is on.
fn on_palette(doc: &Value, layer: &Value, c: [u8; 4]) -> String {
    let hex = |c: [u8; 4]| if c[3] == 255 { format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]) } else { format!("#{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3]) };
    if !fl_doc::jv::has(layer, "paletteLock") {
        return hex(c);
    }
    let p = super::pixel::edit::doc_palette(doc);
    let (rgb, alpha) = (p.rgb(), p.alpha());
    let i = fl_pixel::palette::nearest_index(&rgb, c[0], c[1], c[2]);
    if i < 0 {
        return hex(c);
    }
    let i = i as usize;
    hex([rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2], alpha.get(i).copied().unwrap_or(255)])
}

fn ses_pixel_size(cx: &Cx, layer_id: &str) -> f64 {
    list(cx.store.doc(), "layers").iter().find(|l| s(l, "id") == Some(layer_id)).map(|l| f_or(l, "pixelSize", 1.0).max(1.0)).unwrap_or(1.0)
}

/// What the tool draws over the page while pixel text is typed: the floating pixels, a dashed box (the words are not in the drawing yet),
/// the selection and the caret.
pub fn paint(painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> egui::Pos2, ink: egui::Color32, draw: &Draw, store: &fl_doc::store::Store) {
    use egui::{Color32, Pos2, Rect, Stroke};
    let Some(ses) = draw.text.pixel.as_ref() else { return };
    let Some(layer) = list(store.doc(), "layers").iter().find(|l| s(l, "id") == Some(ses.layer_id.as_str())) else { return };
    let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
    let l = ses.layout_trying(draw.text.trying.as_ref());
    let rect = |x: i64, y: i64, w: i64, h: i64| -> Rect {
        let a = to_win(((ses.at.0 + x) as f64 * ps, (ses.at.1 + y) as f64 * ps));
        let b = to_win(((ses.at.0 + x + w) as f64 * ps, (ses.at.1 + y + h) as f64 * ps));
        Rect::from_two_pos(a, b)
    };
    let base = colour_of(ses, &store.ui().color);
    if let Some(c) = parse_hex(&base) {
        for (i, r) in l.rects.iter().enumerate() {
            let c = parse_hex(l.ink(i, &base)).unwrap_or(c);
            painter.rect_filled(rect(r.x, r.y, r.w, r.h), 0.0, Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]));
        }
    }
    let b = l.box_;
    let boxed = rect(b.x - 1, b.y - 1, b.w.max(l.scale) + 2, b.h + 2);
    let corners = vec![boxed.left_top(), boxed.right_top(), boxed.right_bottom(), boxed.left_bottom(), boxed.left_top()];
    painter.extend(egui::Shape::dashed_line(&corners, Stroke::new(3.0, Color32::from_white_alpha(180)), 6.0, 4.0));
    painter.extend(egui::Shape::dashed_line(&corners, Stroke::new(1.5, Color32::from_rgba_unmultiplied(155, 123, 255, 242)), 6.0, 4.0));
    let wash = Color32::from_rgba_unmultiplied(155, 123, 255, 100);
    for r in selection_rects(&l, ses.start, ses.end) {
        painter.rect_filled(rect(r.x, r.y, r.w, r.h), 0.0, wash);
    }
    if ses.start == ses.end {
        let since = ses.moved.elapsed().as_secs_f64();
        let on = since < 0.5 || ((since - 0.5) / 0.53) as u64 % 2 == 1;
        painter.ctx().request_repaint_after(std::time::Duration::from_millis(if since < 0.5 { 520 } else { 530 }));
        if on {
            let k = caret_rect(&l, ses.end);
            let r = rect(k.x, k.y, k.w, k.h);
            painter.rect_filled(r, 0.0, Color32::from_white_alpha(242));
            painter.rect_stroke(r, 0.0, Stroke::new(1.5, Color32::from_rgb(155, 123, 255)), egui::StrokeKind::Outside);
        }
    }
    let _ = (ink, Pos2::ZERO);
}

/// Where an input method's window should open for pixel text: under the caret.
pub fn ime_spot(draw: &Draw, store: &fl_doc::store::Store, to_win: &dyn Fn((f64, f64)) -> egui::Pos2) -> Option<egui::Pos2> {
    let ses = draw.text.pixel.as_ref()?;
    let layer = list(store.doc(), "layers").iter().find(|l| s(l, "id") == Some(ses.layer_id.as_str()))?;
    let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
    let k = caret_rect(&ses.layout(), ses.end);
    Some(to_win(((ses.at.0 + k.x) as f64 * ps, (ses.at.1 + k.y + k.h) as f64 * ps)))
}

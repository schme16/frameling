//! Pixel text (`src/text/pixel/`): the Text tool on a pixel layer. Click, type, and the words float over the picture as pixels on the grid
//! in the Paint colour, with no smoothing; Esc (or Ctrl+Enter, or clicking away) paints them into the layer as one undo step, and from then
//! on they are plain pixels. The letters come from two little built-in pixel fonts (`fl_text::pixel`), so there is nothing to load.

use super::pixel::edit::PixelEdit;
use super::{Cx, Draw};
use fl_doc::colour::parse_hex;
use fl_doc::jv::{f_or, list, s};
use fl_doc::store::UiPatch;
use fl_pen::stream::ToolPointer;
use fl_pixel::ink::Ink;
use fl_pixel::px::doc_to_pixel;
use fl_text::pixel::{caret_rect, index_at, inside_text, layout_pixel_text, selection_rects, PixelLayout, PixelTextStyle, DEFAULT_PIXEL_TEXT, MAX_SCALE, MIN_SCALE};
use serde_json::Value;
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
        *d.borrow_mut().get_or_insert_with(|| file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| PixelTextStyle::from_json(&v)).unwrap_or(DEFAULT_PIXEL_TEXT))
    })
}

/// `setPixelText`.
pub fn set_style(f: impl FnOnce(&mut PixelTextStyle)) {
    let before = style();
    let mut now = before;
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

pub fn bigger(by: i64) {
    set_style(|s| s.scale = (s.scale + by).clamp(MIN_SCALE, MAX_SCALE));
}

fn chars(t: &str) -> usize {
    t.chars().count()
}

fn byte_at(t: &str, ch: usize) -> usize {
    t.char_indices().nth(ch).map(|(b, _)| b).unwrap_or(t.len())
}

impl Session {
    fn layout(&self) -> PixelLayout {
        layout_pixel_text(&self.text, &style())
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
        if let Some(ses) = self.text.pixel.as_mut() {
            let l = layout_pixel_text(&ses.text, &style());
            let (x, y) = (cell.x - ses.at.0, cell.y - ses.at.1);
            if ses.layer_id == s(layer, "id").unwrap_or("") && inside_text(&l, x, y, 1) {
                let i = index_at(&l, x, y);
                ses.set(ses.text.clone(), i, i);
                self.text.pdrag = Some(i);
                self.live_changed = true;
                return;
            }
            // A click away finishes the words, and, when the remembered choice `text.pixelClickAway` is "new", starts new ones where it
            // landed. (Today's choice is silent: it is changed in Preferences, under Behaviour, and never asked.)
            let again = cx.choices.current_choice("text.pixelClickAway").as_deref() == Some("new");
            self.pixel_text_stop(cx);
            if !again {
                return;
            }
        }
        let (_, problem) = super::edit::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            return self.say(p);
        }
        self.text.pdrag = None;
        self.text.pixel = Some(Session { layer_id: s(layer, "id").unwrap_or("").to_string(), frame: cx.store.ui().frame, at: (cell.x, cell.y), text: String::new(), start: 0, end: 0, preedit: String::new(), moved: std::time::Instant::now() });
        self.live_changed = true;
    }

    /// Dragging over the words selects them.
    pub(super) fn pixel_text_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(from) = self.text.pdrag else { return };
        let Some(ses) = self.text.pixel.as_mut() else { return };
        let ps = ses_pixel_size(cx, &ses.layer_id);
        let cell = doc_to_pixel(e.x, e.y, ps);
        let l = layout_pixel_text(&ses.text, &style());
        let i = index_at(&l, cell.x - ses.at.0, cell.y - ses.at.1);
        if (ses.start, ses.end) != (from.min(i), from.max(i)) {
            (ses.start, ses.end) = (from.min(i), from.max(i));
            ses.moved = std::time::Instant::now();
            self.live_changed = true;
        }
    }

    /// Finishes the typing: the pixels are painted into the layer (and frame) the typing began on, as one undo step. Words that are only
    /// spaces paint nothing.
    pub fn pixel_text_stop(&mut self, cx: &mut Cx) {
        self.text.pdrag = None;
        let Some(ses) = self.text.pixel.take() else { return };
        self.live_changed = true;
        if ses.text.trim().is_empty() {
            return;
        }
        let layer = list(cx.store.doc(), "layers").iter().find(|l| s(l, "id") == Some(ses.layer_id.as_str())).cloned();
        let Some(layer) = layer.filter(|l| s(l, "kind") == Some("pixel")) else { return };
        if layer.get("locked").and_then(Value::as_bool) == Some(true) {
            return self.hints.push("That layer is locked, so the words weren't painted. Unlock it in the timeline and try again.".into());
        }
        if layer.get("visible").and_then(Value::as_bool) == Some(false) {
            return self.hints.push("That layer is hidden, so the words weren't painted. Show it in the timeline and try again.".into());
        }
        let Some(colour) = parse_hex(&cx.store.ui().color) else { return };
        // The edit goes to the layer and frame the typing started on, even if you clicked another one to finish.
        let was = (cx.store.ui().active_layer_id.clone(), cx.store.ui().frame);
        let moved = was.0.as_deref() != Some(ses.layer_id.as_str()) || was.1 != ses.frame;
        if moved {
            cx.store.set_ui(UiPatch { active_layer_id: Some(Some(ses.layer_id.clone())), frame: Some(ses.frame), ..Default::default() });
        }
        let o = self.px.opts.clone();
        let mut edit = PixelEdit::new(cx.store, &layer, &o, self.px.selection().as_ref(), true);
        let mut ink = edit.lock(Ink::solid(colour));
        let l = layout_pixel_text(&ses.text, &style());
        for r in &l.rects {
            for y in 0..r.h {
                for x in 0..r.w {
                    edit.paint(ses.at.0 + r.x + x, ses.at.1 + r.y + y, &mut ink);
                }
            }
        }
        if edit.changed() {
            let from = edit.from.clone();
            let placed = edit.finish();
            self.commit_block(cx, "Type pixel text", placed, true, from);
        }
        if moved {
            cx.store.set_ui(UiPatch { active_layer_id: Some(was.0), frame: Some(was.1), ..Default::default() });
        }
    }

    /// The typing and keys of a frame, while pixel text is being typed.
    pub(super) fn pixel_text_events(&mut self, events: &[egui::Event], ctx: &egui::Context, cx: &mut Cx) {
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
                        egui::Key::ArrowUp if word => bigger(1),
                        egui::Key::ArrowDown if word => bigger(-1),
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
    let l = layout_pixel_text(&ses.text, &style());
    let rect = |x: i64, y: i64, w: i64, h: i64| -> Rect {
        let a = to_win(((ses.at.0 + x) as f64 * ps, (ses.at.1 + y) as f64 * ps));
        let b = to_win(((ses.at.0 + x + w) as f64 * ps, (ses.at.1 + y + h) as f64 * ps));
        Rect::from_two_pos(a, b)
    };
    if let Some(c) = parse_hex(&store.ui().color) {
        let fill = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
        for r in &l.rects {
            painter.rect_filled(rect(r.x, r.y, r.w, r.h), 0.0, fill);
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
    let k = caret_rect(&layout_pixel_text(&ses.text, &style()), ses.end);
    Some(to_win(((ses.at.0 + k.x) as f64 * ps, (ses.at.1 + k.y + k.h) as f64 * ps)))
}

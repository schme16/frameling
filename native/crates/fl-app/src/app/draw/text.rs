//! The Text tool [T] (`src/text/tool.ts`, `TextEditor.tsx`): click to type new text, click text to type into it. Today's editor is a
//! see-through text box over the canvas that holds the caret and selection; here there is no box to borrow, so the caret, the
//! selection and the keys are done on the same layout the picture is drawn from (`fl_text::edit`). One undo step per run of typing
//! ("Type", joined by the same key as today's), "Add text" for the first letter, "Remove empty text" when you leave with nothing.

use super::edit::EditOpts;
use super::pending::Then;
use super::{active_shapes, Cx, Draw, Tool};
use fl_doc::jv::{f_or, list, s};
use fl_doc::path;
use fl_doc::store::UiPatch;
use fl_pen::stream::ToolPointer;
use fl_text::edit::{self, Motion};
use serde_json::{json, Value};
use std::cell::RefCell;

/// What new text starts with (the Text tool's options), remembered between runs.
#[derive(Clone, Debug, PartialEq)]
pub struct TextDefaults {
    pub font: String,
    pub size: f64,
    pub weight: f64,
    pub align: String,
}

impl Default for TextDefaults {
    fn default() -> Self {
        TextDefaults { font: "Nunito".into(), size: 48.0, weight: 700.0, align: "left".into() }
    }
}

impl TextDefaults {
    fn from_json(v: &Value) -> TextDefaults {
        let mut d = TextDefaults::default();
        if let Some(f) = v.get("font").and_then(Value::as_str) {
            d.font = f.to_string();
        }
        if let Some(x) = v.get("size").and_then(Value::as_f64).filter(|x| *x > 0.0) {
            d.size = x;
        }
        if let Some(x) = v.get("weight").and_then(Value::as_f64) {
            d.weight = x;
        }
        if let Some(a) = v.get("align").and_then(Value::as_str).filter(|a| matches!(*a, "center" | "right")) {
            d.align = a.to_string();
        }
        d
    }
}

fn file() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("text.json"))
}

thread_local! {
    static DEFAULTS: RefCell<Option<TextDefaults>> = const { RefCell::new(None) };
}

/// What new text starts with (`textDefaults`).
pub fn defaults() -> TextDefaults {
    DEFAULTS.with(|d| {
        d.borrow_mut()
            .get_or_insert_with(|| file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| TextDefaults::from_json(&v)).unwrap_or_default())
            .clone()
    })
}

/// `setTextDefaults`: remembered for next time.
pub fn set_defaults(f: impl FnOnce(&mut TextDefaults)) {
    let mut d = defaults();
    let before = d.clone();
    f(&mut d);
    if d == before {
        return;
    }
    if let Some(p) = file() {
        let _ = crate::app::shell::prefs::write_atomic(&p, serde_json::to_string_pretty(&json!({"font": d.font, "size": d.size, "weight": d.weight, "align": d.align})).unwrap_or_default().as_bytes());
    }
    DEFAULTS.with(|c| *c.borrow_mut() = Some(d));
}

/// The text being typed into.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// The shape, once it is in the drawing.
    pub id: Option<String>,
    /// New text not yet added (nothing is added until the first letter is typed).
    pub pending: Option<Value>,
    pub text: String,
    /// The caret and the other end of the selection, as letter positions.
    pub caret: usize,
    pub anchor: usize,
    /// The x an up or down run of moves keeps to.
    pub stick: Option<f64>,
    /// What an input method is composing, not yet part of the text.
    pub preedit: String,
    /// When the caret last moved, so it shows solid while you type.
    pub moved: std::time::Instant,
}

#[derive(Default)]
pub struct TextState {
    pub session: Option<Session>,
    /// The pointer is down in the text, dragging a selection.
    dragging: bool,
    /// The last click and how many it makes in a row, for double and triple click.
    last_click: Option<(f64, f64, f64, u8)>,
    /// The word the last double click picked, which dragging on from it keeps.
    pub(super) word: (usize, usize),
    /// The last click with the Select tool, for a double click on text.
    select_click: Option<(f64, f64, f64)>,
    /// Pixel text being typed on a pixel layer, and where a drag in it began.
    pub pixel: Option<super::pixel_text::Session>,
    pub(super) pdrag: Option<usize>,
    /// The look the words are shown in while it is only being tried (a font under the pointer in the font list).
    pub trying: Option<fl_text::parts::Look>,
}

impl TextState {
    pub fn active(&self) -> bool {
        self.session.is_some() || self.pixel.is_some()
    }

    pub fn dragging(&self) -> bool {
        self.dragging || self.pdrag.is_some()
    }

    /// Counts a click into the run it belongs to: 1, 2 for a double click, 3 for a triple click and any straight after it.
    pub(super) fn clicked(&mut self, e: &ToolPointer, zoom: f64) -> u8 {
        let n = match self.last_click {
            Some((x, y, t, n)) if !e.shift && e.time - t < 400.0 && (x - e.x).hypot(y - e.y) < 4.0 / zoom.max(1e-6) => (n + 1).min(3),
            _ => 1,
        };
        self.clicks_so_far(e, n);
        n
    }

    /// How many clicks in a row the last one made.
    pub(super) fn clicks(&self) -> u8 {
        self.last_click.map_or(0, |c| c.3)
    }

    /// Says how many clicks in a row this one makes, for the next to carry on from.
    pub(super) fn clicks_so_far(&mut self, e: &ToolPointer, n: u8) {
        self.last_click = Some((e.x, e.y, e.time, n));
    }
}

/// The text shape being typed into, as it is now: the one in the drawing, or the new one not yet added; with the session's words.
pub fn current_shape(draw: &Draw, store: &fl_doc::store::Store) -> Option<Value> {
    let ses = draw.text.session.as_ref()?;
    let mut sh = match (&ses.id, &ses.pending) {
        (_, Some(p)) => p.clone(),
        (Some(id), None) => active_shapes(store).into_iter().find(|v| s(v, "id") == Some(id))?,
        _ => return None,
    };
    sh["text"] = Value::String(ses.text.clone());
    if let Some(look) = &draw.text.trying {
        let range = super::text_look::some_of(ses.caret, ses.anchor, edit::len(&ses.text));
        fl_text::parts::change(&mut sh, range, look);
    }
    Some(sh)
}

impl Draw {
    /// The press of the Text tool: into the text under it, or a new text there.
    /// A double click on text with the Select tool types into it (`onTextDoubleClick`): the Text tool takes over, with the caret where
    /// you clicked. True when it did (the click is then not a Select click).
    pub(super) fn select_double_text(&mut self, e: &ToolPointer, cx: &mut Cx) -> bool {
        let tol = 4.0 / cx.zoom.max(1e-6);
        if !self.select_clicked_twice(e, cx.zoom) || self.text.active() {
            return false;
        }
        // Only the shape on top counts: a double click on a shape that sits over text is not for the text.
        let shapes = active_shapes(cx.store);
        let hits = super::hit::HitIndex::new(cx.store.doc(), &self.kinds, &shapes);
        let Some(i) = hits.top_at(&shapes, cx.store.doc(), &self.kinds, e.x, e.y, tol) else { return false };
        let sh = shapes[i].clone();
        if s(&sh, "type") != Some("text") || !self.can_edit(cx.store, Tool::Text) {
            return false;
        }
        self.text.select_click = None;
        let id = s(&sh, "id").unwrap_or("").to_string();
        let at = text_index(&sh, e.x, e.y);
        cx.store.set_ui(UiPatch { selection: Some(vec![id.clone()]), tool: Some("text".into()), ..Default::default() });
        self.text.session = Some(Session { id: Some(id), pending: None, text: s(&sh, "text").unwrap_or("").to_string(), caret: at, anchor: at, stick: None, preedit: String::new(), moved: std::time::Instant::now() });
        // One more click straight after makes it a triple click.
        self.text.clicks_so_far(e, 2);
        self.live_changed = true;
        true
    }

    /// Is this press of Select the second of a double click? Either way it is remembered as the last one.
    pub(super) fn select_clicked_twice(&mut self, e: &ToolPointer, zoom: f64) -> bool {
        let last = self.text.select_click.replace((e.x, e.y, e.time));
        last.is_some_and(|(x, y, t)| e.time - t < 400.0 && (x - e.x).hypot(y - e.y) < 4.0 / zoom.max(1e-6))
    }

    /// The next press of Select is a first click, whatever came before it.
    pub(super) fn forget_select_click(&mut self) {
        self.text.select_click = None;
    }

    /// Types into the text with this id on the canvas: the Text tool takes over with the caret at the end of the words.
    pub(super) fn type_into(&mut self, cx: &mut Cx, id: &str) {
        let shapes = active_shapes(cx.store);
        let Some(sh) = shapes.iter().find(|v| s(v, "type") == Some("text") && s(v, "id") == Some(id)).cloned() else { return };
        if !self.can_edit(cx.store, Tool::Text) {
            return;
        }
        let words = s(&sh, "text").unwrap_or("").to_string();
        let at = fl_text::edit::len(&words);
        cx.store.set_ui(UiPatch { selection: Some(vec![id.to_string()]), tool: Some("text".into()), ..Default::default() });
        self.text.session = Some(Session { id: Some(id.to_string()), pending: None, text: words, caret: at, anchor: at, stick: None, preedit: String::new(), moved: std::time::Instant::now() });
        self.live_changed = true;
    }

    pub(super) fn text_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        // On a pixel layer the words are pixels (`pixel_text`).
        let layer = super::edit::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref()).0.map(|i| list(cx.store.doc(), "layers")[i].clone()).filter(|l| s(l, "kind") == Some("pixel"));
        if let Some(layer) = layer {
            return self.pixel_text_down(&layer, e, cx);
        }
        if !self.can_edit(cx.store, Tool::Text) {
            return;
        }
        let tol = 4.0 / cx.zoom.max(1e-6);
        // In the text being typed in: the caret goes there (a double click takes the word, a triple click all of it, Shift keeps the other end).
        let near = grab(cx.zoom);
        let on = |v: &Value, t: f64| s(v, "type") == Some("text") && fl_text::draw::hit(v, e.x, e.y, t);
        if let Some(sh) = current_shape(self, cx.store) {
            let mine = s(&sh, "id").unwrap_or("").to_string();
            // A little outside the letters still counts, as that is where a highlight from either end begins; another text right under the
            // press has it first, and an empty one has no letters to miss.
            let inside = on(&sh, tol) || (!s(&sh, "text").unwrap_or("").is_empty() && on(&sh, near) && !active_shapes(cx.store).iter().any(|v| s(v, "id") != Some(mine.as_str()) && on(v, tol)));
            if inside {
                let at = text_index(&sh, e.x, e.y);
                let clicks = self.text.clicked(e, cx.zoom);
                let ses = self.text.session.as_mut().expect("checked");
                if clicks == 3 {
                    (ses.anchor, ses.caret) = (0, edit::len(&ses.text));
                } else if clicks == 2 {
                    let (a, b) = edit::word_clicked(&ses.text, at);
                    (ses.anchor, ses.caret) = (a, b);
                    self.text.word = (a, b);
                } else {
                    ses.caret = at;
                    if !e.shift {
                        ses.anchor = at;
                    }
                }
                ses.stick = None;
                ses.moved = std::time::Instant::now();
                self.text.dragging = true;
                self.live_changed = true;
                return;
            }
        }
        self.text_stop(cx);
        let shapes = active_shapes(cx.store);
        let hit = [tol, near].into_iter().find_map(|t| shapes.iter().rev().find(|v| on(v, t))).cloned();
        self.text.clicks_so_far(e, 1);
        match hit {
            Some(sh) => {
                let id = s(&sh, "id").unwrap_or("").to_string();
                let at = text_index(&sh, e.x, e.y);
                cx.store.set_ui(UiPatch { selection: Some(vec![id.clone()]), ..Default::default() });
                self.text.session = Some(Session { id: Some(id), pending: None, text: s(&sh, "text").unwrap_or("").to_string(), caret: at, anchor: at, stick: None, preedit: String::new(), moved: std::time::Instant::now() });
                self.text.dragging = true;
            }
            None => {
                let d = defaults();
                // The first line's baseline goes a little under the click, so the letters sit where it was.
                let id = fl_doc::doc::uid("tx");
                let sh = json!({
                    "id": id, "type": "text", "text": "", "font": d.font, "size": d.size, "weight": d.weight, "color": cx.store.ui().color,
                    "align": d.align, "lineHeight": 1.2, "letterSpacing": 0, "opacity": 1,
                    "transform": {"x": e.x, "y": e.y + d.size * 0.8, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0}
                });
                self.text.session = Some(Session { id: None, pending: Some(sh), text: String::new(), caret: 0, anchor: 0, stick: None, preedit: String::new(), moved: std::time::Instant::now() });
            }
        }
        self.live_changed = true;
    }

    /// The pointer moved with the press still down inside text: the selection follows.
    pub(super) fn text_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        // A triple click has everything already.
        if self.text.clicks() == 3 {
            return;
        }
        if self.text.pdrag.is_some() {
            return self.pixel_text_move(e, cx);
        }
        if !self.text.dragging {
            return;
        }
        if let Some(sh) = current_shape(self, cx.store) {
            let at = text_index(&sh, e.x, e.y);
            let (words, word) = (self.text.clicks() == 2, self.text.word);
            if let Some(ses) = self.text.session.as_mut() {
                let (anchor, caret) = if words { edit::word_drag(&ses.text, word, at) } else { (ses.anchor, at) };
                if (ses.anchor, ses.caret) != (anchor, caret) {
                    (ses.anchor, ses.caret) = (anchor, caret);
                    ses.stick = None;
                    ses.moved = std::time::Instant::now();
                    self.live_changed = true;
                }
            }
        }
    }

    pub(super) fn text_up(&mut self) {
        self.text.dragging = false;
        self.text.pdrag = None;
    }

    /// Stops typing. Text that was never typed into is never added, and text emptied while typing goes away.
    pub fn text_stop(&mut self, cx: &mut Cx) {
        self.pixel_text_stop(cx);
        let Some(ses) = self.text.session.take() else { return };
        self.text.dragging = false;
        self.live_changed = true;
        if let Some(id) = ses.id {
            if ses.text.trim().is_empty() {
                self.change_with(cx, "Remove empty text", None, Then::Nothing, {
                    let id = id.clone();
                    move |shapes| shapes.retain(|v| s(v, "id") != Some(id.as_str()))
                });
                cx.store.set_ui(UiPatch { selection: Some(Vec::new()), ..Default::default() });
            }
        }
    }

    /// Puts what the session says into the drawing. `put` new letters went in where `a` to `b` of the `n` there were had been, so the parts
    /// of the text move along.
    fn text_push(&mut self, cx: &mut Cx, n: usize, (a, b): (usize, usize)) {
        let Some(ses) = self.text.session.as_mut() else { return };
        self.live_changed = true;
        ses.moved = std::time::Instant::now();
        let put = edit::len(&ses.text).saturating_sub(n - a.abs_diff(b));
        if let Some(id) = ses.id.clone() {
            let text = ses.text.clone();
            let key = format!("type-{id}");
            self.change_with(cx, "Type", Some(&key), Then::Nothing, move |shapes| {
                if let Some(sh) = shapes.iter_mut().find(|v| s(v, "id") == Some(id.as_str())) {
                    sh["text"] = Value::String(text);
                    let parts = fl_text::parts::of_shape(sh);
                    if !parts.is_empty() {
                        fl_text::parts::put_on(sh, &fl_text::parts::replaced(&parts, n, a, b, put));
                    }
                }
            });
        } else if let Some(mut sh) = ses.pending.clone() {
            if ses.text.is_empty() {
                return;
            }
            sh["text"] = Value::String(ses.text.clone());
            let id = s(&sh, "id").unwrap_or("").to_string();
            ses.id = Some(id.clone());
            ses.pending = None;
            self.edit(cx, "Add text", EditOpts { adds: true, ..Default::default() }, Then::Select(vec![id]), move |d, t| {
                d.append(&path!["drawings", &t.drawing_id, "shapes"], sh);
            });
        }
    }

    fn text_insert(&mut self, cx: &mut Cx, with: &str) {
        let Some(ses) = self.text.session.as_mut() else { return };
        let (n, gone) = (edit::len(&ses.text), (ses.caret, ses.anchor));
        let (text, at) = edit::replace(&ses.text, ses.caret, ses.anchor, with);
        ses.text = text;
        ses.caret = at;
        ses.anchor = at;
        ses.stick = None;
        ses.preedit.clear();
        self.text_push(cx, n, gone);
    }

    fn text_delete(&mut self, cx: &mut Cx, forward: bool, word: bool) {
        let Some(ses) = self.text.session.as_mut() else { return };
        let n = edit::len(&ses.text);
        let (a, b) = if ses.caret != ses.anchor {
            (ses.caret, ses.anchor)
        } else if forward {
            (ses.caret, if word { edit::word_step(&ses.text, ses.caret, true) } else { (ses.caret + 1).min(n) })
        } else {
            (if word { edit::word_step(&ses.text, ses.caret, false) } else { ses.caret.saturating_sub(1) }, ses.caret)
        };
        if a == b {
            return;
        }
        let (text, at) = edit::replace(&ses.text, a, b, "");
        ses.text = text;
        ses.caret = at;
        ses.anchor = at;
        ses.stick = None;
        self.text_push(cx, n, (a, b));
    }

    fn text_move_caret(&mut self, cx: &Cx, m: Motion, extend: bool) {
        let Some(sh) = current_shape(self, cx.store) else { return };
        let layout = fl_text::draw::prepared(&sh);
        let Some(ses) = self.text.session.as_mut() else { return };
        // A selection that is not extended collapses to the side the move heads for.
        let (at, stick) = if ses.caret != ses.anchor && !extend && matches!(m, Motion::Left | Motion::Right) {
            (if m == Motion::Left { ses.caret.min(ses.anchor) } else { ses.caret.max(ses.anchor) }, None)
        } else {
            edit::moved(&ses.text, &layout.layout, ses.caret, m, ses.stick)
        };
        ses.caret = at;
        ses.stick = stick;
        if !extend {
            ses.anchor = at;
        }
        ses.moved = std::time::Instant::now();
        self.live_changed = true;
    }

    /// Keeps the session in step with the drawing: the text went away (undo, another frame, deleted), or was changed from outside.
    pub fn text_frame(&mut self, cx: &mut Cx) {
        if !self.text.active() {
            return;
        }
        self.pixel_text_frame(cx);
        if cx.store.ui().tool != "text" {
            return self.text_stop(cx);
        }
        let Some(ses) = self.text.session.as_mut() else { return };
        // New text with nothing typed yet follows the options, so a font picked before the first letter counts.
        if let Some(p) = ses.pending.as_mut() {
            let d = defaults();
            let was = f_or(p, "size", d.size);
            if s(p, "font") != Some(d.font.as_str()) || was != d.size || f_or(p, "weight", d.weight) != d.weight || s(p, "align") != Some(d.align.as_str()) {
                let y = f_or(&p["transform"], "y", 0.0) + (d.size - was) * 0.8;
                (p["font"], p["size"], p["weight"], p["align"], p["transform"]["y"]) = (json!(d.font), json!(d.size), json!(d.weight), json!(d.align), json!(y));
                self.live_changed = true;
            }
        }
        if let (Some(id), None) = (ses.id.clone(), ses.pending.as_ref()) {
            match active_shapes(cx.store).into_iter().find(|v| s(v, "id") == Some(id.as_str())) {
                None => {
                    self.text.session = None;
                    self.live_changed = true;
                }
                Some(sh) => {
                    let now = s(&sh, "text").unwrap_or("");
                    if now != ses.text {
                        ses.text = now.to_string();
                        let n = edit::len(&ses.text);
                        ses.caret = ses.caret.min(n);
                        ses.anchor = ses.anchor.min(n);
                        self.live_changed = true;
                    }
                }
            }
        }
    }

    /// The keys and typing of a frame, while a text is being typed into.
    pub fn text_events(&mut self, events: &[egui::Event], ctx: &egui::Context, cx: &mut Cx) {
        if !self.text.active() {
            return;
        }
        if self.text.pixel.is_some() {
            return self.pixel_text_events(events, ctx, cx);
        }
        for ev in events {
            match ev {
                egui::Event::Text(t) => {
                    let t: String = t.chars().filter(|c| !c.is_control() || *c == '\n').collect();
                    if !t.is_empty() {
                        self.text_insert(cx, &t);
                    }
                }
                egui::Event::Paste(t) => {
                    let t = t.replace("\r\n", "\n").replace('\r', "\n");
                    if !t.is_empty() {
                        self.text_insert(cx, &t);
                    }
                }
                egui::Event::Copy | egui::Event::Cut => {
                    let picked = self.text.session.as_ref().map(|s| edit::slice(&s.text, s.caret, s.anchor)).unwrap_or_default();
                    if !picked.is_empty() {
                        ctx.copy_text(picked);
                        if matches!(ev, egui::Event::Cut) {
                            self.text_delete(cx, false, false);
                        }
                    }
                }
                egui::Event::Ime(egui::ImeEvent::Preedit { text: t, .. }) => {
                    if let Some(ses) = self.text.session.as_mut() {
                        ses.preedit = t.clone();
                        self.live_changed = true;
                    }
                }
                egui::Event::Ime(egui::ImeEvent::Commit(t)) => {
                    if !t.is_empty() {
                        self.text_insert(cx, t);
                    }
                }
                egui::Event::Ime(_) => {
                    if let Some(ses) = self.text.session.as_mut() {
                        ses.preedit.clear();
                    }
                }
                egui::Event::Key { key, pressed: true, modifiers, .. } => self.text_key(*key, *modifiers, cx),
                _ => {}
            }
            if !self.text.active() {
                return;
            }
        }
    }

    fn text_key(&mut self, key: egui::Key, m: egui::Modifiers, cx: &mut Cx) {
        use egui::Key;
        // While a composition is open the input method owns the keys.
        if self.text.session.as_ref().is_some_and(|s| !s.preedit.is_empty()) {
            return;
        }
        let word = m.command || m.ctrl;
        match key {
            Key::Escape => self.text_stop(cx),
            Key::Enter if m.command || m.ctrl => self.text_stop(cx),
            Key::Enter => self.text_insert(cx, "\n"),
            Key::Backspace => self.text_delete(cx, false, word),
            Key::Delete => self.text_delete(cx, true, word),
            Key::ArrowLeft => self.text_move_caret(cx, if word { Motion::WordLeft } else { Motion::Left }, m.shift),
            Key::ArrowRight => self.text_move_caret(cx, if word { Motion::WordRight } else { Motion::Right }, m.shift),
            Key::ArrowUp => self.text_move_caret(cx, Motion::Up, m.shift),
            Key::ArrowDown => self.text_move_caret(cx, Motion::Down, m.shift),
            Key::Home => self.text_move_caret(cx, if word { Motion::TextStart } else { Motion::LineStart }, m.shift),
            Key::End => self.text_move_caret(cx, if word { Motion::TextEnd } else { Motion::LineEnd }, m.shift),
            Key::A if word => {
                if let Some(ses) = self.text.session.as_mut() {
                    (ses.anchor, ses.caret) = (0, edit::len(&ses.text));
                    self.live_changed = true;
                }
            }
            Key::Z if word => {
                if m.shift {
                    cx.store.redo();
                } else {
                    cx.store.undo();
                }
                self.live_changed = true;
            }
            Key::Y if word => {
                cx.store.redo();
                self.live_changed = true;
            }
            _ => {}
        }
    }
}

/// How far outside its letters a press still lands in a text, in screen pixels.
const GRAB_PX: f64 = 20.0;

/// `GRAB_PX` as document pixels.
pub(super) fn grab(zoom: f64) -> f64 {
    GRAB_PX / zoom.max(1e-6)
}

/// The letter position nearest a point on the stage, for a text shape.
fn text_index(sh: &Value, x: f64, y: f64) -> usize {
    let m = fl_text::draw::text_matrix(sh);
    let inv = fl_doc::symbols::invert(&m);
    let (lx, ly) = fl_doc::symbols::apply_mat(&inv, x, y);
    let p = fl_text::draw::prepared(sh);
    edit::index_at(s(sh, "text").unwrap_or(""), &p.layout, lx, ly)
}

/// Is a number of the shape set (for the overlay's sake)?
pub fn size_of(sh: &Value) -> f64 {
    f_or(sh, "size", 48.0)
}

/// What the tool draws over the page while text is being typed into: the box, the selection, the caret and a composition in progress.
pub fn paint(painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> egui::Pos2, ink: egui::Color32, draw: &Draw, store: &fl_doc::store::Store) {
    use egui::{Color32, Pos2, Stroke};
    let Some(ses) = draw.text.session.as_ref() else { return };
    let Some(sh) = current_shape(draw, store) else { return };
    let m = fl_text::draw::text_matrix(&sh);
    let at = |x: f64, y: f64| -> Pos2 {
        let (sx, sy) = fl_doc::symbols::apply_mat(&m, x, y);
        to_win((sx, sy))
    };
    let p = fl_text::draw::prepared(&sh);
    let (l, text) = (&p.layout, ses.text.as_str());
    let b = l.bbox;
    let boxed = [at(b.x, b.y), at(b.x + b.w, b.y), at(b.x + b.w, b.y + b.h), at(b.x, b.y + b.h)];
    let faint = Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), 150);
    painter.add(egui::Shape::closed_line(boxed.to_vec(), Stroke::new(1.0, faint)));
    // The selection.
    let wash = Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), 70);
    for (r, rot, origin) in edit::selection_boxes(text, l, ses.caret, ses.anchor) {
        let (c, sn) = (rot.cos(), rot.sin());
        let corner = |x: f64, y: f64| at(origin.0 + (r.x + x) * c - (r.y + y) * sn, origin.1 + (r.x + x) * sn + (r.y + y) * c);
        let pts = if rot == 0.0 && origin == (0.0, 0.0) { vec![at(r.x, r.y), at(r.x + r.w, r.y), at(r.x + r.w, r.y + r.h), at(r.x, r.y + r.h)] } else { vec![corner(0.0, 0.0), corner(r.w, 0.0), corner(r.w, r.h), corner(0.0, r.h)] };
        painter.add(egui::Shape::convex_polygon(pts, wash, Stroke::NONE));
    }
    // The caret blinks, and shows solid for a moment after anything you do.
    let since = ses.moved.elapsed().as_secs_f64();
    let on = since < 0.5 || ((since - 0.5) / 0.53) as u64 % 2 == 1;
    painter.ctx().request_repaint_after(std::time::Duration::from_millis(if since < 0.5 { 520 } else { 530 }));
    if on && ses.caret == ses.anchor {
        let sp = edit::spot(text, l, ses.caret);
        let (sn, c) = (sp.rot.sin(), sp.rot.cos());
        let (up, down) = (fl_text::layout::ascent_of(sp.size), fl_text::layout::descent_of(sp.size));
        let top = at(sp.x + sn * up, sp.y - c * up);
        let bottom = at(sp.x - sn * down, sp.y + c * down);
        painter.line_segment([top, bottom], Stroke::new(1.5, ink));
    }
    // An input method's half-typed word, shown at the caret until it is chosen.
    if !ses.preedit.is_empty() {
        let sp = edit::spot(text, l, ses.caret);
        let size = (size_of(&sh) * m[0].hypot(m[1])) as f32 * painter.ctx().input(|i| i.viewport().native_pixels_per_point.unwrap_or(1.0)).max(1.0).recip() * 0.0 + 14.0;
        let pos = at(sp.x, sp.y);
        let galley = painter.layout_no_wrap(ses.preedit.clone(), egui::FontId::proportional(size), ink);
        let w = galley.size().x;
        painter.rect_filled(egui::Rect::from_min_size(pos - egui::vec2(0.0, size), egui::vec2(w, size + 4.0)), 2.0, Color32::from_rgba_unmultiplied(255, 255, 255, 200));
        painter.galley(pos - egui::vec2(0.0, size), galley, ink);
        painter.line_segment([pos + egui::vec2(0.0, 3.0), pos + egui::vec2(w, 3.0)], Stroke::new(1.0, ink));
    }
}

/// Gives `id` the keyboard, only when it doesn't have it already. egui's `request_focus` also tells the window to cut short any word the
/// input method is half way through (it resets the system's input context), so asking on every frame meant no word ever got composed:
/// the letters came through plain. Ask once, then leave it.
pub fn keep_focus(ctx: &egui::Context, id: egui::Id) {
    if !ctx.memory(|m| m.has_focus(id)) {
        ctx.memory_mut(|m| m.request_focus(id));
    }
}

/// The events of a frame that are for the words on the page. A control of the options that has the keyboard keeps the keys it works with
/// (the arrows step through fonts and sizes); anything else that is typed gives the keyboard back to the words and goes to them, as does
/// Escape. A number being typed keeps everything.
pub fn keys_for_the_page(ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<egui::Event> {
    use egui::{Event, Key};
    if !crate::app::controls::has_the_keyboard(ctx) {
        return events;
    }
    let Some(id) = ctx.memory(|m| m.focused()) else { return events };
    if egui::text_edit::TextEditState::load(ctx, id).is_some() {
        return Vec::new();
    }
    let its = |e: &Event| match e {
        Event::Key { key, modifiers, .. } => !modifiers.command && !modifiers.ctrl && matches!(key, Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight | Key::Enter | Key::Tab | Key::PageUp | Key::PageDown | Key::Escape),
        _ => false,
    };
    let typed = |e: &Event| matches!(e, Event::Key { pressed: true, .. } | Event::Text(_) | Event::Paste(_) | Event::Copy | Event::Cut | Event::Ime(_));
    let escape = events.iter().any(|e| matches!(e, Event::Key { key: Key::Escape, pressed: true, .. }));
    let rest: Vec<Event> = events.into_iter().filter(|e| !its(e)).collect();
    if escape || rest.iter().any(typed) {
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
    rest
}

/// Keeps keyboard focus with the typing (so the shell's shortcuts leave the letters alone and arrows do not move focus away), and
/// tells the system where an input method's window should open.
pub fn focus_and_ime(ctx: &egui::Context, rect: egui::Rect, to_win: &dyn Fn((f64, f64)) -> egui::Pos2, draw: &Draw, store: &fl_doc::store::Store) {
    let id = egui::Id::NULL.with("frameling text editing");
    crate::app::controls::words_are_typed(ctx, draw.text.active());
    if !draw.text.active() {
        if ctx.memory(|m| m.has_focus(id)) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        return;
    }
    // A font list's search box has the keyboard while it is open; the typing takes it back when the list closes.
    if crate::app::controls::font_picker::is_open(ctx) {
        return;
    }
    // So has a slider, a number or the font button once you clicked it, until you type on the page again (`keys_for_the_page`).
    if crate::app::controls::has_the_keyboard(ctx) {
        return;
    }
    egui::Area::new(id.with("area")).fixed_pos(rect.min).order(egui::Order::Background).interactable(false).show(ctx, |ui| {
        let r = ui.allocate_response(egui::vec2(1.0, 1.0), egui::Sense::focusable_noninteractive());
        keep_focus(ctx, r.id);
        // It is typing, as a text box is: every key is a letter for it, never a shortcut.
        crate::app::shell::mark_typing_area(ctx, r.id);
        ctx.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
    });
    if let Some(spot) = super::pixel_text::ime_spot(draw, store, to_win) {
        let cursor = egui::Rect::from_min_size(spot - egui::vec2(0.0, 18.0), egui::vec2(2.0, 20.0));
        ctx.output_mut(|o| o.ime = Some(egui::output::IMEOutput { purpose: egui::IMEPurpose::Normal, rect, cursor_rect: cursor, should_interrupt_composition: false }));
    }
    if let (Some(ses), Some(sh)) = (draw.text.session.as_ref(), current_shape(draw, store)) {
        let m = fl_text::draw::text_matrix(&sh);
        let p = fl_text::draw::prepared(&sh);
        let sp = edit::spot(&ses.text, &p.layout, ses.caret);
        let (x, y) = fl_doc::symbols::apply_mat(&m, sp.x, sp.y);
        let c = to_win((x, y));
        let cursor = egui::Rect::from_min_size(c - egui::vec2(0.0, 18.0), egui::vec2(2.0, 20.0));
        ctx.output_mut(|o| o.ime = Some(egui::output::IMEOutput { purpose: egui::IMEPurpose::Normal, rect, cursor_rect: cursor, should_interrupt_composition: false }));
    }
}

#[cfg(test)]
mod ime_tests {
    use super::*;

    /// One pass of the window, with what the typing area does and the input method's spot set as the real code does.
    fn pass(ctx: &egui::Context) -> egui::PlatformOutput {
        let mut full = ctx.run_pass(egui::RawInput::default(), |ctx| {
            let id = egui::Id::NULL.with("frameling text editing");
            egui::Area::new(id.with("area")).fixed_pos(egui::pos2(0.0, 0.0)).order(egui::Order::Background).interactable(false).show(ctx, |ui| {
                let r = ui.allocate_response(egui::vec2(1.0, 1.0), egui::Sense::focusable_noninteractive());
                keep_focus(ctx, r.id);
            });
            let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(10.0, 10.0));
            ctx.output_mut(|o| o.ime = Some(egui::output::IMEOutput { purpose: egui::IMEPurpose::Normal, rect, cursor_rect: rect, should_interrupt_composition: false }));
        });
        full.textures_delta.clear();
        full.platform_output
    }

    /// The regression: egui turns every `request_focus` into "reset the input method", so after the typing area has the keyboard no later
    /// pass may ask for it again. A pass that did would make the window drop and re-open its input context around every key.
    #[test]
    fn the_typing_area_never_resets_the_input_method_after_it_has_focus() {
        let ctx = egui::Context::default();
        let first = pass(&ctx);
        assert!(first.ime.is_some());
        for n in 2..8 {
            let out = pass(&ctx);
            let ime = out.ime.expect("the input method stays on while typing");
            assert!(!ime.should_interrupt_composition, "pass {n} reset the input method");
        }
    }
}

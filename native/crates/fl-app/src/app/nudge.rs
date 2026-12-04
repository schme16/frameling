//! Two gentle nudges for a person looking at a new, empty page (`src/nudge/`): a faint line on the page itself ("Draw something. The brush
//! is ready.") that goes at the first stroke, and one warm line from Quill after the first drawing, about what comes next. Both stay quiet
//! with Show Quill off, and each has its own switch (`quill.nudges` flips both). The rules are plain functions of what is true right now.
//! The line is drawn over the page and never in an export.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, Painter, Pos2};
use fl_doc::choices::Choices;
use fl_doc::jv::{f, list, s, s_or_empty};
use fl_doc::store::{Store, UiPatch};
use serde_json::Value;

use crate::app::ask::{Action, Kind, Queue, ToastOpts};
use crate::app::mascot::lines::lines;

/// The Quill nudge after the first drawing is shown this many times at most, and never again once it's answered.
pub const MAX_SHOWS: u32 = 3;
/// Tools that draw straight away, so the page can say "the brush is ready".
pub const DRAWING_TOOLS: [&str; 2] = ["brush", "pencil"];
/// How long after the first stroke Quill waits before saying it.
const WAIT: Duration = Duration::from_millis(900);

/// What is true about the person's wishes right now.
#[derive(Clone, Copy, Debug)]
pub struct Mood {
    /// Show Quill in Preferences. Off means no nudges of any kind.
    pub quill: bool,
    /// Pointing at the nudges' own switch.
    pub on: bool,
}

/// Whether nudges are allowed at all right now (`nudgesAllowed`).
pub fn nudges_allowed(m: Mood) -> bool {
    m.quill && m.on
}

/// An empty page that is a plain vector drawing: nothing drawn, no pixel or tile layers, no artboards, not inside a symbol (`isFreshVectorPage`).
pub fn is_fresh_vector_page(doc: &Value) -> bool {
    // A mark over the picture (an arrow, a circle, a scribble) is something on the page too: the line goes with the first one.
    if !list(doc, "artboards").is_empty() || !list(doc, "editing").is_empty() || list(doc, "layers").is_empty() || !list(doc, "marks").is_empty() {
        return false;
    }
    if !list(doc, "layers").iter().all(|l| s(l, "kind") == Some("vector")) {
        return false;
    }
    doc.get("drawings").and_then(Value::as_object).is_none_or(|m| m.values().all(|d| { let d = fl_format::packed::resolve(d); s(&d, "kind") == Some("vector") && list(&d, "shapes").is_empty() }))
}

fn has_shapes(doc: &Value) -> bool {
    doc.get("drawings").and_then(Value::as_object).is_some_and(|m| m.values().any(|d| { let d = fl_format::packed::resolve(d); s(&d, "kind") == Some("vector") && !list(&d, "shapes").is_empty() }))
}

/// The faint line on the empty page (`pageLineShows`).
pub fn page_line_shows(m: Mood, fresh: bool, drawn_on: bool, playing: bool, stroking: bool) -> bool {
    nudges_allowed(m) && fresh && !drawn_on && !playing && !stroking
}

/// Quill's line after the first drawing: once per file, a few times at most, and only while it still makes sense (`drawnNudgeShows`).
pub fn drawn_nudge_shows(m: Mood, first_stroke: bool, shown: u32, frames: f64, playing: bool) -> bool {
    nudges_allowed(m) && first_stroke && shown < MAX_SHOWS && frames > 1.0 && !playing
}

/// Ink for the faint line: dark on a light page, light on a dark one. A page with no colour is drawn white (`pageLineInk`).
pub fn page_line_ink(background: Option<&str>) -> Color32 {
    let hex = background.unwrap_or("").trim_start_matches('#');
    let lum = if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let n = u32::from_str_radix(hex, 16).unwrap_or(0xffffff);
        (0.2126 * ((n >> 16) & 255) as f64 + 0.7152 * ((n >> 8) & 255) as f64 + 0.0722 * (n & 255) as f64) / 255.0
    } else {
        1.0
    };
    if hex.len() != 6 || lum > 0.5 { Color32::from_rgba_unmultiplied(40, 36, 56, 107) } else { Color32::from_rgba_unmultiplied(245, 242, 255, 128) }
}

fn shown_file() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("nudges.json"))
}

/// How many times Quill has said it, kept on this computer.
fn shown_count() -> u32 {
    shown_file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.get("shown").and_then(Value::as_u64)).unwrap_or(0) as u32
}

fn set_shown(n: u32) {
    if let Some(p) = shown_file() {
        let _ = std::fs::write(p, serde_json::json!({"shown": n}).to_string());
    }
}

/// Turning the nudges back on lets Quill say his line again.
pub fn reset_shown() {
    set_shown(0);
}

/// A small number from the clock, for picking a line.
fn dice(n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as usize).unwrap_or(0) / 997) % n
}

pub struct Nudge {
    /// Files that have had their first stroke: undoing back to blank doesn't bring the page line back.
    drawn_on: HashSet<String>,
    watched: Option<String>,
    say_at: Option<Instant>,
    /// Which line each drawing gets, picked once so the page says the same thing while you look at it.
    picked: Vec<(String, usize)>,
    seen_version: u64,
}

impl Nudge {
    pub fn new() -> Nudge {
        Nudge { drawn_on: HashSet::new(), watched: None, say_at: None, picked: Vec::new(), seen_version: u64::MAX }
    }

    fn mood(quill: bool, choices: &Choices, id: &str) -> Mood {
        Mood { quill, on: choices.current_choice(id).as_deref() != Some("off") }
    }

    /// Watches the document for the first stroke (`installNudges`), and says the line when its moment comes.
    pub fn frame(&mut self, ctx: &egui::Context, store: &Rc<RefCell<Store>>, quill: bool, choices: &Choices, asks: &Queue) {
        let Ok(st) = store.try_borrow() else { return };
        let id = s_or_empty(st.doc(), "id").to_string();
        if st.doc_version != self.seen_version {
            self.seen_version = st.doc_version;
            if !self.drawn_on.contains(&id) {
                if is_fresh_vector_page(st.doc()) {
                    self.watched = Some(id.clone());
                } else if self.watched.as_deref() == Some(id.as_str()) && st.ui().dirty && has_shapes(st.doc()) {
                    self.watched = None;
                    self.drawn_on.insert(id.clone());
                    self.say_at = Some(Instant::now() + WAIT);
                    ctx.request_repaint_after(WAIT);
                }
            }
        }
        let Some(at) = self.say_at else { return };
        if Instant::now() < at {
            ctx.request_repaint_after(at - Instant::now());
            return;
        }
        self.say_at = None;
        let shown = shown_count();
        if !drawn_nudge_shows(Self::mood(quill, choices, "nudge.drawn"), true, shown, f(st.doc(), "length"), st.ui().playing) {
            return;
        }
        set_shown(shown + 1);
        let all = lines("nudge.drawn", &[]);
        let Some(line) = all.get(dice(all.len())).cloned() else { return };
        let st2 = store.clone();
        let play = Action::new("Play it", move || {
            set_shown(MAX_SHOWS);
            if let Ok(mut s) = st2.try_borrow_mut() {
                s.set_ui(UiPatch { playing: Some(true), ..Default::default() });
            }
        });
        let ch = choices.clone();
        let not_now = Action::new("Not now", move || ch.set_choice("nudge.drawn", Some("off")));
        asks.toast(
            &line,
            ToastOpts { kind: Some(Kind::Info), action: Some(play), decline: Some(not_now), duration_ms: Some(10000), quill: Some(Some(crate::app::mascot::timing::to_beats_named("cheer", Some("idle")))), ..Default::default() },
        );
    }

    /// The faint line on the page, in the middle: sized to read at any zoom, and shrunk to fit a small page (`registerDecoration`).
    pub fn paint(&mut self, painter: &Painter, to_window: &dyn Fn([f64; 2]) -> Pos2, zoom: f64, st: &Store, quill: bool, choices: &Choices, tool_label: &str, tool_id: &str, stroking: bool) {
        let doc = st.doc();
        let id = s_or_empty(doc, "id").to_string();
        let m = Self::mood(quill, choices, "nudge.page");
        if !page_line_shows(m, is_fresh_vector_page(doc), self.drawn_on.contains(&id), st.ui().playing, stroking) {
            return;
        }
        let named = DRAWING_TOOLS.contains(&tool_id);
        let key = if named { "nudge.page" } else { "nudge.page.other" };
        let all = if named { lines(key, &[("tool", &tool_label.to_lowercase())]) } else { lines(key, &[]) };
        if all.is_empty() {
            return;
        }
        let memo = format!("{id}:{key}");
        let at = match self.picked.iter().find(|(k, _)| *k == memo) {
            Some((_, i)) if *i < all.len() => *i,
            _ => {
                let i = dice(all.len());
                self.picked.retain(|(k, _)| *k != memo);
                self.picked.push((memo, i));
                i
            }
        };
        let text = &all[at];
        let mut size = 22.0f32;
        let room = (f(doc, "width") * 0.86 * zoom) as f32;
        let galley = painter.layout_no_wrap(text.clone(), FontId::proportional(size), Color32::WHITE);
        if galley.size().x > room && room > 0.0 {
            size *= room / galley.size().x;
        }
        let middle = to_window([f(doc, "width") / 2.0, f(doc, "height") / 2.0]);
        painter.text(middle, Align2::CENTER_CENTER, text, FontId::proportional(size), page_line_ink(doc.get("background").and_then(Value::as_str)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ON: Mood = Mood { quill: true, on: true };

    #[test]
    fn nudges_need_quill_and_the_switch() {
        assert!(nudges_allowed(ON));
        assert!(!nudges_allowed(Mood { quill: false, on: true }));
        assert!(!nudges_allowed(Mood { quill: true, on: false }));
    }

    #[test]
    fn the_page_line_shows_on_an_empty_vector_page_until_the_first_stroke() {
        let empty = json!({"layers": [{"kind": "vector"}], "drawings": {"d": {"kind": "vector", "shapes": []}}});
        assert!(is_fresh_vector_page(&empty));
        assert!(!is_fresh_vector_page(&json!({"layers": [{"kind": "vector"}], "drawings": {"d": {"kind": "vector", "shapes": [{}]}}})));
        assert!(!is_fresh_vector_page(&json!({"layers": [{"kind": "pixel"}], "drawings": {}})));
        assert!(!is_fresh_vector_page(&json!({"layers": [], "drawings": {}})));
        assert!(!is_fresh_vector_page(&json!({"layers": [{"kind": "vector"}], "artboards": [{"id": "a"}], "drawings": {}})));
        // Marks over the picture count as something drawn.
        assert!(!is_fresh_vector_page(&json!({"layers": [{"kind": "vector"}], "marks": [{"id": "m", "kind": "arrow", "pts": [0, 0, 5, 5]}], "drawings": {}})));
        assert!(page_line_shows(ON, true, false, false, false));
        assert!(!page_line_shows(ON, true, true, false, false));
        assert!(!page_line_shows(ON, true, false, true, false));
        assert!(!page_line_shows(ON, true, false, false, true));
    }

    #[test]
    fn quills_tip_comes_a_few_times_and_only_for_an_animation() {
        assert!(drawn_nudge_shows(ON, true, 0, 24.0, false));
        assert!(!drawn_nudge_shows(ON, true, 3, 24.0, false));
        assert!(!drawn_nudge_shows(ON, true, 0, 1.0, false));
        assert!(!drawn_nudge_shows(ON, true, 0, 24.0, true));
        assert!(!drawn_nudge_shows(ON, false, 0, 24.0, false));
    }

    #[test]
    fn the_ink_follows_the_page_colour() {
        assert_eq!(page_line_ink(Some("#ffffff")), Color32::from_rgba_unmultiplied(40, 36, 56, 107));
        assert_eq!(page_line_ink(Some("#101010")), Color32::from_rgba_unmultiplied(245, 242, 255, 128));
        assert_eq!(page_line_ink(None), Color32::from_rgba_unmultiplied(40, 36, 56, 107));
    }
}

//! Marks over the picture (`src/notes/marks*.ts`, `MarksLayer.tsx`, `MarkShape.tsx`, `MarksOptions.tsx`, `marksCommands.ts`): arrows, rings, sketches
//! and words drawn over the canvas for you or a reviewer. They live in the file (`marks`) and never come out in an export. The sums and the
//! changes to the file are `fl_doc::marks` and `fl_doc::tl::marks_ops`, held to today's; this is the pen's state, the commands, and what is
//! drawn over the page (and in the second window and the capture view).

pub mod paint;

use eframe::egui;
use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::jv::s_or_empty;
use fl_doc::marks::{count_marks, visible_marks, MarksPen};
use fl_doc::notes::marks_quiet;
use fl_doc::store::{Store, UiPatch};
use serde_json::Value;

use crate::app::ask::{Action, Kind, Queue, ToastOpts};
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::timeline::edit::Hub;

pub type Shared = Rc<RefCell<MarksPen>>;
type Sto = Rc<RefCell<Store>>;

/// The id of the tool, and the choice that says where new marks belong.
pub const TOOL: &str = "marks";
pub const PIN_CHOICE: &str = "marks.pin";

fn file() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("marks.json"))
}

/// The pen as this computer last left it (whether marks show, the shape, colour and thickness).
pub fn load() -> MarksPen {
    file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| MarksPen::from_json(&v)).unwrap_or_default()
}

pub fn save(pen: &MarksPen) {
    if let Some(p) = file() {
        let _ = std::fs::write(p, pen.to_json().to_string());
    }
}

/// Changes the pen and keeps what is kept.
pub fn change(pen: &Shared, f: impl FnOnce(&mut MarksPen)) {
    if let Ok(mut p) = pen.try_borrow_mut() {
        let before = p.to_json();
        f(&mut p);
        if p.to_json() != before {
            save(&p);
        }
    }
}

/// `MarksLayer`'s `quiet`: no marks while it plays or while you look through the camera.
pub fn quiet(playing: bool, looking_through: bool) -> bool {
    marks_quiet(playing, looking_through)
}

/// What to paint over the page now: the marks in the file that show on this frame, then the strokes still waiting for an answer and the one
/// in hand (none of those while quiet).
pub struct Shown {
    pub kept: Vec<Value>,
    pub extra: Vec<Value>,
}

pub fn shown(store: &Store, pen: &MarksPen, quiet: bool) -> Shown {
    let kept = if pen.show && !quiet { visible_marks(store.doc(), store.ui().frame) } else { Vec::new() };
    let mut extra = Vec::new();
    if !quiet {
        extra.extend(pen.pending.iter().cloned());
        extra.extend(pen.draft.iter().cloned());
    }
    // Words being typed show as marks too, as soon as they have some.
    if let Some(t) = pen.typing.as_ref().filter(|t| !s_or_empty(t, "text").is_empty()) {
        extra.push(t.clone());
    }
    Shown { kept, extra }
}

fn toast_cleared(asks: &Queue, store: &Sto, n: usize, scope: &str) {
    let store = store.clone();
    let what = if n == 1 { "it" } else { "them" };
    let words = if scope == "frame" { format!("Cleared {n} mark{} on this frame. Undo brings {what} back.", if n == 1 { "" } else { "s" }) } else { format!("Cleared {n} mark{}. Undo brings {what} back.", if n == 1 { "" } else { "s" }) };
    asks.toast(&words, ToastOpts { kind: Some(Kind::Success), action: Some(Action::new("Undo", move || if let Ok(mut s) = store.try_borrow_mut() { s.undo() })), ..Default::default() });
}

/// The `marks.*` commands: the five pens, the one switch for all of them, and the two ways to clear.
pub fn register(table: &mut CommandTable, store: &Sto, hub: &Rc<Hub>, pen: &Shared) {
    for shape in ["arrow", "circle", "scribble", "text", "erase"] {
        let (st, p) = (store.clone(), pen.clone());
        table.register(
            &format!("marks.{shape}"),
            Handler::new(move || {
                change(&p, |m| {
                    m.shape = shape.to_string();
                    m.ensure_shown();
                });
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.set_ui(UiPatch { tool: Some(TOOL.to_string()), ..Default::default() });
                }
            }),
        );
    }
    let (p, p2) = (pen.clone(), pen.clone());
    table.register("marks.toggleShow", Handler::new(move || change(&p, |m| m.show = !m.show)).checked(move || p2.try_borrow().map(|m| m.show).unwrap_or(true)));
    for (id, all) in [("marks.clearFrame", false), ("marks.clearAll", true)] {
        let (st, hb, st2) = (store.clone(), hub.clone(), store.clone());
        table.register(
            id,
            Handler::new(move || {
                let n = {
                    let Ok(mut s) = st.try_borrow_mut() else { return };
                    hb.run(&mut s, |ops| ops.clear_marks(all))
                };
                if n > 0 {
                    toast_cleared(&hb.asks, &st, n, if all { "all" } else { "frame" });
                }
            })
            .enabled(move || {
                st2.try_borrow().map(|s| {
                    let (every, here) = count_marks(s.doc(), s.ui().frame);
                    if all { every > 0 } else { here > 0 }
                }).unwrap_or(true)
            }),
        );
    }
}

// ---------------------------------------------------------------- the words box

/// How far round the words their dashed ring sits.
const RING: f32 = 3.0;

/// What the words box said this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    /// Enter, or clicking away: keep the words.
    Keep,
    /// Esc: drop them.
    Drop,
}

/// The box you type the words of a mark in, right where the words will sit (`Typing`). Enter keeps them, Shift+Enter starts a new line, Esc
/// drops them. Clicking away keeps them, but not in the first moments, while the press that made the box is still going.
pub fn typing_box(ctx: &egui::Context, to: paint::To, zoom: f64, pen: &Shared, focus: egui::Color32) -> Option<Typed> {
    let typing = pen.try_borrow().ok()?.typing.clone()?;
    let (at, size, colour) = paint::typing_place(&typing, to, zoom);
    let mark_id = s_or_empty(&typing, "id").to_string();
    let id = egui::Id::unique(("marks-typing", mark_id.clone()));
    let born = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with::<std::time::Instant>(id.with("born"), std::time::Instant::now));
    let young = born.elapsed().as_millis() < 200;
    let mut text = s_or_empty(&typing, "text").to_string();
    let lines = text.split('\n').count().max(1);
    let widest = text.split('\n').map(|l| l.encode_utf16().count()).max().unwrap_or(0).max(12) as f32 + 2.0;
    let mut out = None;
    // Enter keeps the words, so the box never sees it (Shift+Enter is a new line).
    let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift && !i.modifiers.command);
    if enter {
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if !modifiers.shift)));
        out = Some(Typed::Keep);
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        out = Some(Typed::Drop);
    }
    egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(at - egui::vec2(RING, RING)).show(ctx, |ui| {
        // The box reaches out to its ring, so a highlight can start a little before the first letter.
        let te = egui::TextEdit::multiline(&mut text)
            .id(id.with("edit"))
            .font(egui::FontId::proportional(size))
            .text_color(colour)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::symmetric(2 + RING as i8, RING as i8))
            .desired_rows(lines)
            .desired_width(widest * size * 0.55 + 2.0 * RING)
            .hint_text("Type, then Enter");
        let resp = ui.add(te);
        crate::app::controls::one_line::one_line(ui.ctx(), resp.id, lines == 1);
        // The dashed ring that says "you are typing here".
        ui.painter().rect_stroke(resp.rect, 3.0, egui::Stroke::new(2.0, focus), egui::StrokeKind::Outside);
        if young || out.is_some() {
            resp.request_focus();
        } else if !resp.has_focus() {
            out = Some(Typed::Keep);
        }
    });
    if let Ok(mut p) = pen.try_borrow_mut() {
        p.type_text(&text);
    }
    if out.is_some() {
        ctx.data_mut(|d| d.remove::<std::time::Instant>(id.with("born")));
    } else if young {
        ctx.request_repaint();
    }
    out
}

//! The notes on the canvas (`NotesLayer.tsx`): a small marker at each note (drag it about, click it to open it) and the card that opens beside
//! it, with the words, who and when, the answers, a tick for done and where the note belongs. The card sits on the canvas, not in the panel,
//! and any tool can open it: a marker is a button over the picture. The changes are the notes' own (`apply_acts`), one undo step each.

use std::rc::Rc;

use egui::{pos2, vec2, Align2, Color32, Context, Id, Order, Rect, Sense, Stroke};
use fl_doc::jv::{list, s_or_empty, truthy};
use fl_doc::notes::{by_line, pin_of, visible_notes};
use serde_json::Value;

use super::{apply_acts, now_ms, Act, Shared, Sto};
use crate::app::shell::theme::Palette;
use crate::app::timeline::edit::Hub;

/// Screen pixels a press must move before it is a drag and not a click.
const DRAG_PX: f32 = 4.0;
const CARD_W: f32 = 272.0;

/// What the card remembers between frames: the words and the answer being typed.
#[derive(Default)]
pub struct Card {
    text: Option<(String, String)>,
    answer: String,
    /// The note the card opened for last frame (a new one starts on the words).
    was_open: Option<String>,
    /// The marker being dragged, and how far it has been taken.
    moved: Option<(String, f32)>,
}

/// Every marker that should show now: the notes that show on this frame, the open one even if it would be hidden, and the draft.
fn shown(st: &fl_doc::store::Store, state: &super::NotesState) -> Vec<Value> {
    let doc = st.doc();
    let mut v = if state.show { visible_notes(doc, st.ui().frame, state.hide_done) } else { Vec::new() };
    if state.show && list(doc, "editing").is_empty() {
        if let Some(open) = state.open_id.as_deref().and_then(|id| list(doc, "notes").iter().find(|n| s_or_empty(n, "id") == id)) {
            if !v.iter().any(|n| s_or_empty(n, "id") == s_or_empty(open, "id")) {
                v.push(open.clone());
            }
        }
    }
    if let Some(d) = &state.draft {
        if !v.iter().any(|n| s_or_empty(n, "id") == s_or_empty(d, "id")) {
            v.push(d.clone());
        }
    }
    v
}

impl Card {
    /// The markers (the part of each that takes the pointer) and the open note's card, over the canvas.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ctx: &Context, canvas: Rect, to: &dyn Fn([f64; 2]) -> egui::Pos2, from: &dyn Fn(egui::Pos2) -> [f64; 2], store: &Sto, hub: &Rc<Hub>, state: &Shared, centre: &dyn Fn() -> (f64, f64), pal: &Palette) {
        let (notes, open_id, frame, layer_id, layers, doc_len) = {
            let (Ok(st), Ok(state)) = (store.try_borrow(), state.try_borrow()) else { return };
            let doc = st.doc();
            let layers: Vec<(String, String)> = list(doc, "layers").iter().map(|l| (s_or_empty(l, "id").to_string(), s_or_empty(l, "name").to_string())).collect();
            (shown(&st, &state), state.open_id.clone(), st.ui().frame, st.ui().active_layer_id.clone(), layers, fl_doc::jv::f(doc, "length"))
        };
        let mut acts: Vec<Act> = Vec::new();
        let mut marker_at: Option<egui::Pos2> = None;
        // The markers: a button over the picture, so a press on one is not a press on the canvas.
        for n in &notes {
            let id = s_or_empty(n, "id").to_string();
            let at = to([fl_doc::jv::f(n, "x"), fl_doc::jv::f(n, "y")]);
            if !canvas.expand(10.0).contains(at) {
                continue;
            }
            let area = egui::Area::new(Id::unique(("note-marker", id.clone()))).order(Order::Foreground).fixed_pos(at - vec2(11.0, 11.0)).constrain(false).show(ctx, |ui| {
                let (_, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click_and_drag());
                crate::app::shell::pointer::hand(&resp);
                resp.on_hover_text(format!("{}{}. Click to open, drag to move.", fl_doc::notes::note_title(n, 80), if truthy(n.get("done")) { " (done)" } else { "" }))
            });
            let resp = area.inner;
            if resp.dragged() {
                let d = resp.drag_delta();
                let (a, b) = (from(at), from(at + d));
                let moved = self.moved.get_or_insert((id.clone(), 0.0));
                moved.1 += d.length();
                acts.push(Act::Move(id.clone(), fl_doc::jv::f(n, "x") + (b[0] - a[0]), fl_doc::jv::f(n, "y") + (b[1] - a[1])));
            }
            if resp.drag_stopped() {
                let was_click = self.moved.take().is_none_or(|(_, far)| far < DRAG_PX);
                if was_click {
                    acts.push(if open_id.as_deref() == Some(id.as_str()) { Act::Close } else { Act::OpenHere(id.clone()) });
                }
            } else if resp.clicked() {
                acts.push(if open_id.as_deref() == Some(id.as_str()) { Act::Close } else { Act::OpenHere(id.clone()) });
            }
            if open_id.as_deref() == Some(id.as_str()) {
                marker_at = Some(at);
            }
        }
        // The card.
        let open = open_id.as_deref().and_then(|id| notes.iter().find(|n| s_or_empty(n, "id") == id)).cloned();
        if self.was_open != open_id {
            self.text = None;
            self.answer.clear();
        }
        if let (Some(n), Some(at)) = (open.clone(), marker_at) {
            let id = s_or_empty(&n, "id").to_string();
            if self.text.as_ref().map(|t| t.0.as_str()) != Some(id.as_str()) {
                self.text = Some((id.clone(), s_or_empty(&n, "text").to_string()));
            }
            let new_card = self.was_open != open_id;
            // Beside the marker, on whichever side has room, and on the canvas.
            let mut left = at.x + 21.0;
            if left + CARD_W > canvas.right() - 8.0 {
                left = at.x - 21.0 - CARD_W;
            }
            left = left.clamp(canvas.left() + 8.0, (canvas.right() - CARD_W - 8.0).max(canvas.left() + 8.0));
            let top = (at.y - 17.0).clamp(canvas.top() + 8.0, (canvas.bottom() - 120.0).max(canvas.top() + 8.0));
            let pin = pin_of(&n);
            let has_text = !s_or_empty(&n, "text").trim().is_empty();
            let layer_pick = if pin == "layer" { s_or_empty(&n, "layer").to_string() } else { layer_id.clone().unwrap_or_default() };
            let layer_name = layers.iter().find(|l| l.0 == layer_pick).map(|l| l.1.clone());
            let frame_word = if pin == "frame" { format!("Frame {}", fl_doc::jv::f(&n, "frame") as i64 + 1) } else { format!("This frame ({})", frame as i64 + 1) };
            let layer_word = match (&layer_name, pin == "layer") {
                (Some(nm), true) => format!("Layer {nm}"),
                (Some(nm), false) => format!("This layer ({nm})"),
                (None, _) => "This layer".to_string(),
            };
            let layer_ok = layer_name.is_some();
            let who = by_line(n.get("by").and_then(Value::as_str), n.get("at").and_then(Value::as_f64), now_ms());
            let _ = doc_len;
            egui::Area::new(Id::unique("note-card")).order(Order::Foreground).fixed_pos(pos2(left, top)).constrain(false).show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(pal.raised)
                    .stroke(Stroke::new(1.0, pal.line))
                    .corner_radius(crate::app::shell::theme::card_radius())
                    .inner_margin(egui::Margin::same(10))
                    .shadow(egui::epaint::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(70) })
                    .show(ui, |ui| {
                        ui.set_width(CARD_W - 22.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(if who.is_empty() { "Your note".to_string() } else { who }).small().color(pal.muted));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("\u{2715}").on_hover_text("Close (Esc)").clicked() {
                                    acts.push(Act::Close);
                                }
                            });
                        });
                        let mut text = self.text.as_ref().map(|t| t.1.clone()).unwrap_or_default();
                        let resp = ui.add(egui::TextEdit::multiline(&mut text).id(Id::unique(("note-card-text", id.clone()))).desired_rows(3).desired_width(f32::INFINITY).hint_text("Write a note..."));
                        if new_card {
                            resp.request_focus();
                        }
                        if resp.changed() {
                            self.text = Some((id.clone(), text.clone()));
                            acts.push(Act::Text(id.clone(), text));
                        }
                        for r in list(&n, "replies") {
                            let line = by_line(r.get("by").and_then(Value::as_str), r.get("at").and_then(Value::as_f64), now_ms());
                            ui.label(egui::RichText::new(if line.is_empty() { "Answer".to_string() } else { line }).small().color(pal.muted));
                            ui.label(egui::RichText::new(s_or_empty(r, "text")).color(pal.text));
                        }
                        if has_text {
                            ui.horizontal(|ui| {
                                let w = ui.available_width() - 64.0;
                                let resp = ui.add(egui::TextEdit::singleline(&mut self.answer).desired_width(w).hint_text("Answer..."));
                                let go = ui.add_enabled(!self.answer.trim().is_empty(), egui::Button::new("Answer")).clicked() || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                                if go && !self.answer.trim().is_empty() {
                                    acts.push(Act::Answer(id.clone(), std::mem::take(&mut self.answer)));
                                }
                            });
                        }
                        ui.horizontal(|ui| {
                            let mut done = truthy(n.get("done"));
                            if ui.add_enabled(has_text, egui::Checkbox::new(&mut done, "Done")).on_hover_text("Tick it off when it has been dealt with").changed() {
                                acts.push(Act::Tick(id.clone(), done));
                            }
                            let current = match pin {
                                "frame" => frame_word.clone(),
                                "layer" => layer_word.clone(),
                                _ => "The page".to_string(),
                            };
                            egui::ComboBox::from_id_salt(Id::unique("note-card-pin")).selected_text(current).width(130.0).show_ui(ui, |ui| {
                                for (word, label, on) in [("page", "The page".to_string(), true), ("frame", frame_word.clone(), true), ("layer", layer_word.clone(), pin == "layer" || layer_ok)] {
                                    if ui.add_enabled(on, egui::Button::selectable(pin == word, label)).clicked() && pin != word {
                                        acts.push(Act::Pin(id.clone(), match word { "frame" => "frame", "layer" => "layer", _ => "page" }));
                                    }
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("\u{1F5D1}").on_hover_text("Remove this note").clicked() {
                                    acts.push(Act::Remove(id.clone()));
                                }
                            });
                        });
                    });
            });
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                acts.push(Act::Close);
            }
        }
        self.was_open = open_id;
        let _ = Align2::LEFT_TOP;
        if acts.is_empty() {
            return;
        }
        let (Ok(mut st), Ok(mut state)) = (store.try_borrow_mut(), state.try_borrow_mut()) else { return };
        apply_acts(acts, &mut st, &mut state, hub, centre);
    }
}

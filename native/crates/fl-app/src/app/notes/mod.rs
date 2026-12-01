//! Notes on the canvas (`src/notes/`): leave one, show or hide them all, step through them, tick them off. A note is pinned to the page, a
//! frame or a layer and has words, an answer or two, who wrote it and when. The Notes panel lists them and edits the open one; a little
//! pin on the canvas shows where each is. The edits are `fl_doc::tl::notes_ops`, held to today's. The Notes tool (click to leave one)
//! waits for the tools; Add a note in the middle of the view does the same without it.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{vec2, Align2, Color32, FontId, Id, Painter, Stroke, Ui};
use fl_doc::doc::find_layer;
use fl_doc::jv::{f, list, s, s_or_empty, truthy};
use fl_doc::notes::{count_notes, jump_target, make_note, note_title, on_open_board, pin_of, sorted_notes, visible_notes, where_text, MAX_NOTES};
use fl_doc::store::{Store, UiPatch};
use serde_json::Value;

use crate::app::ask::{Action, Kind, ToastOpts};
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::edit::widgets::chip;
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::theme::Palette;
use crate::app::shell::widgets::themed_scroll;
use crate::app::timeline::edit::Hub;

pub mod card;

type Sto = Rc<RefCell<Store>>;

/// What the notes area remembers between launches (`show`, `hide_done`, `name`) and what is open right now.
#[derive(Clone, Debug)]
pub struct NotesState {
    /// One switch for every note on the canvas.
    pub show: bool,
    /// Leave finished notes out of sight.
    pub hide_done: bool,
    /// The name that goes on notes and answers (empty = none).
    pub name: String,
    /// The note whose card is open.
    pub open_id: Option<String>,
    /// A note that has been started and has no words yet. It is in no document until it does.
    pub draft: Option<Value>,
}

impl Default for NotesState {
    fn default() -> Self {
        NotesState { show: true, hide_done: false, name: String::new(), open_id: None, draft: None }
    }
}

pub type Shared = Rc<RefCell<NotesState>>;

fn file() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("notes.json"))
}

/// The kept part of the state, from this computer's own file.
pub fn load() -> NotesState {
    let mut st = NotesState::default();
    if let Some(v) = file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        st.show = v.get("show").and_then(Value::as_bool).unwrap_or(true);
        st.hide_done = v.get("hideDone").and_then(Value::as_bool).unwrap_or(false);
        st.name = v.get("name").and_then(Value::as_str).unwrap_or("").chars().take(80).collect();
    }
    st
}

fn save(st: &NotesState) {
    if let Some(p) = file() {
        let _ = std::fs::write(p, serde_json::json!({"show": st.show, "hideDone": st.hide_done, "name": st.name}).to_string());
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

fn find_note(st: &Store, state: &NotesState, id: &str) -> Option<Value> {
    list(st.doc(), "notes").iter().find(|n| s_or_empty(n, "id") == id).cloned().or_else(|| state.draft.clone().filter(|d| s_or_empty(d, "id") == id))
}

/// The notes you can step through, in reading order: the ones on the open artboard, finished ones only while they show (`stepList`).
pub fn step_list(doc: &Value, hide_done: bool) -> Vec<Value> {
    let all: Vec<Value> = list(doc, "notes").iter().filter(|n| on_open_board(n, doc) && !(hide_done && truthy(n.get("done")))).cloned().collect();
    sorted_notes(&all)
}

/// Takes the playhead and the layer to a note and opens it (`goToNote`). The view stays where it is.
pub fn go_to_note(st: &mut Store, state: &mut NotesState, id: &str) {
    let Some(n) = list(st.doc(), "notes").iter().find(|n| s_or_empty(n, "id") == id).cloned() else { return };
    let (frame, layer) = jump_target(st.doc(), &n, st.ui().frame);
    let mut patch = UiPatch::default();
    if frame != st.ui().frame {
        patch.frame = Some(frame);
    }
    if let Some(l) = layer.filter(|l| Some(l.as_str()) != st.ui().active_layer_id.as_deref()) {
        patch.active_layer_id = Some(Some(l));
        patch.selection = Some(Vec::new());
    }
    st.set_ui(patch);
    state.show = true;
    if truthy(n.get("done")) && state.hide_done {
        state.hide_done = false;
    }
    state.open_id = Some(id.to_string());
    state.draft = None;
    save(state);
}

/// Goes to the next (1) or previous (-1) note after the one open, or after where you are, wrapping round (`stepNote`).
pub fn step_note(st: &mut Store, state: &mut NotesState, dir: i32) {
    let list = step_list(st.doc(), state.hide_done);
    if list.is_empty() {
        return;
    }
    let at = list.iter().position(|n| Some(s_or_empty(n, "id")) == state.open_id.as_deref());
    let next = match at {
        Some(i) => list[(i as i64 + dir as i64).rem_euclid(list.len() as i64) as usize].clone(),
        None => {
            // Not on a note: the first one after this frame (or the last one before it).
            let frame = st.ui().frame;
            let rank = |n: &Value| if pin_of(n) == "frame" { f(n, "frame") } else { -1.0 };
            let ahead = if dir == 1 { list.iter().find(|n| rank(n) > frame) } else { list.iter().rev().find(|n| rank(n) < frame) };
            ahead.cloned().unwrap_or_else(|| if dir == 1 { list[0].clone() } else { list[list.len() - 1].clone() })
        }
    };
    let id = s_or_empty(&next, "id").to_string();
    go_to_note(st, state, &id);
}

/// Starts a note at a page point: it joins the file when it gets its first words (`startNote`).
pub fn start_note(st: &Store, state: &mut NotesState, x: f64, y: f64, pin: &str) -> String {
    let ui = st.ui();
    let where_ = if pin == "layer" && ui.active_layer_id.is_none() { "page" } else { pin };
    let board = fl_doc::notes::board_of(st.doc());
    let note = make_note(&fl_doc::doc::uid("n"), x, y, where_, ui.frame, ui.active_layer_id.as_deref(), board.as_deref(), Some(&state.name), Some(now_ms()));
    let id = s_or_empty(&note, "id").to_string();
    state.open_id = Some(id.clone());
    state.draft = Some(note);
    state.show = true;
    save(state);
    id
}

/// The `notes.*` commands. `centre` says where the middle of the view is, in page pixels.
pub fn register(table: &mut CommandTable, store: &Sto, hub: &Rc<Hub>, state: &Shared, centre: Rc<dyn Fn() -> (f64, f64)>, show_panel: Rc<dyn Fn()>) {
    let any_notes = |st: &Sto| {
        let st = st.clone();
        move || st.try_borrow().map(|s| !list(s.doc(), "notes").is_empty()).unwrap_or(true)
    };
    // Add a note in the middle of the view.
    let (st, ns, sp) = (store.clone(), state.clone(), show_panel.clone());
    table.register(
        "notes.add",
        Handler::new(move || {
            let (Ok(s), Ok(mut n)) = (st.try_borrow(), ns.try_borrow_mut()) else { return };
            let (x, y) = centre();
            if list(s.doc(), "notes").len() >= MAX_NOTES {
                return;
            }
            start_note(&s, &mut n, x, y, "page");
            sp();
        }),
    );
    let ns = state.clone();
    let (ns2, st2) = (state.clone(), store.clone());
    table.register(
        "notes.toggleShow",
        Handler::new(move || {
            if let Ok(mut n) = ns.try_borrow_mut() {
                n.show = !n.show;
                save(&n);
            }
        })
        .checked(move || ns2.try_borrow().map(|n| n.show).unwrap_or(true)),
    );
    let _ = st2;
    let (ns, ns2) = (state.clone(), state.clone());
    table.register(
        "notes.hideDone",
        Handler::new(move || {
            if let Ok(mut n) = ns.try_borrow_mut() {
                n.hide_done = !n.hide_done;
                save(&n);
            }
        })
        .checked(move || ns2.try_borrow().map(|n| n.hide_done).unwrap_or(false)),
    );
    for (id, dir) in [("notes.next", 1), ("notes.previous", -1)] {
        let (st, ns) = (store.clone(), state.clone());
        table.register(
            id,
            Handler::new(move || {
                if let (Ok(mut s), Ok(mut n)) = (st.try_borrow_mut(), ns.try_borrow_mut()) {
                    step_note(&mut s, &mut n, dir);
                }
            })
            .enabled(any_notes(store)),
        );
    }
    let (st, ns, hb, st2, ns2) = (store.clone(), state.clone(), hub.clone(), store.clone(), state.clone());
    table.register(
        "notes.toggleDone",
        Handler::new(move || {
            let (Ok(mut s), Ok(n)) = (st.try_borrow_mut(), ns.try_borrow()) else { return };
            let Some(id) = n.open_id.clone() else { return };
            let done = list(s.doc(), "notes").iter().find(|x| s_or_empty(x, "id") == id).is_some_and(|x| truthy(x.get("done")));
            hb.run(&mut s, |ops| ops.tick_note(&id, !done));
        })
        .enabled(move || {
            let (Ok(s), Ok(n)) = (st2.try_borrow(), ns2.try_borrow()) else { return true };
            n.open_id.as_deref().and_then(|id| find_note(&s, &n, id)).is_some_and(|x| !s_or_empty(&x, "text").is_empty())
        }),
    );
    let (st, ns, hb, st2, sto) = (store.clone(), state.clone(), hub.clone(), store.clone(), store.clone());
    table.register(
        "notes.clearDone",
        Handler::new(move || {
            let (Ok(mut s), Ok(mut n)) = (st.try_borrow_mut(), ns.try_borrow_mut()) else { return };
            if n.open_id.as_deref().and_then(|id| find_note(&s, &n, id)).is_some_and(|x| truthy(x.get("done"))) {
                n.open_id = None;
            }
            let count = hb.run(&mut s, |ops| ops.clear_done_notes());
            if count > 0 {
                let st3 = sto.clone();
                hb.asks.toast(
                    &format!("{count} finished {} removed.", if count == 1 { "note" } else { "notes" }),
                    ToastOpts { kind: Some(Kind::Success), action: Some(Action::new("Undo", move || if let Ok(mut s) = st3.try_borrow_mut() { s.undo() })), ..Default::default() },
                );
            }
        })
        .enabled(move || st2.try_borrow().map(|s| list(s.doc(), "notes").iter().any(|n| truthy(n.get("done")))).unwrap_or(true)),
    );
}

/// A little pin on the canvas at each note that shows on this frame: filled while it is open, hollow once it is done.
pub fn paint_pins(painter: &Painter, to_window: &dyn Fn([f64; 2]) -> egui::Pos2, pal: &Palette, st: &Store, state: &NotesState) {
    if !state.show {
        return;
    }
    let frame = st.ui().frame;
    let order = sorted_notes(list(st.doc(), "notes"));
    for n in visible_notes(st.doc(), frame, state.hide_done) {
        let at = to_window([f(&n, "x"), f(&n, "y")]);
        let open = state.open_id.as_deref() == Some(s_or_empty(&n, "id"));
        let done = truthy(n.get("done"));
        let num = order.iter().position(|o| s_or_empty(o, "id") == s_or_empty(&n, "id")).map_or(0, |i| i + 1);
        let r = 10.0;
        let ink = if done { pal.muted } else { pal.grape };
        painter.circle_filled(at + vec2(1.0, 2.0), r, Color32::from_black_alpha(40));
        painter.circle_filled(at, r, if done { pal.raised } else { ink });
        painter.circle_stroke(at, r, Stroke::new(if open { 2.5 } else { 1.5 }, if open { pal.focus } else { ink }));
        painter.text(at, Align2::CENTER_CENTER, num.to_string(), FontId::proportional(10.0), if done { ink } else { Color32::WHITE });
    }
}

pub(crate) enum Act {
    Add,
    /// A marker was clicked on the canvas: its card opens (the playhead stays where it is).
    OpenHere(String),
    Move(String, f64, f64),
    Open(String),
    Close,
    Text(String, String),
    Tick(String, bool),
    Remove(String),
    Answer(String, String),
    Pin(String, &'static str),
    ShowAll(bool),
    HideDone(bool),
    ClearDone,
    Name(String),
}

pub struct NotesPanel {
    store: Sto,
    hub: Rc<Hub>,
    state: Shared,
    centre: Rc<dyn Fn() -> (f64, f64)>,
    /// The words being typed in the open note, and in its answer box.
    text: (Option<String>, String),
    answer: String,
    height: f32,
}

impl NotesPanel {
    pub fn new(store: Sto, hub: Rc<Hub>, state: Shared, centre: Rc<dyn Fn() -> (f64, f64)>) -> NotesPanel {
        NotesPanel { store, hub, state, centre, text: (None, String::new()), answer: String::new(), height: 280.0 }
    }
}

impl Panel for NotesPanel {
    fn id(&self) -> &str {
        "notes"
    }
    fn title(&self) -> &str {
        "Notes"
    }
    fn icon(&self) -> &str {
        "note"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let (Ok(st), Ok(state)) = (self.store.try_borrow(), self.state.try_borrow()) else { return };
        let doc = st.doc().clone();
        let state = state.clone();
        drop(st);
        let (pal, before, mut used) = (cx.pal.clone(), self.height, 0.0);
        let mut acts: Vec<Act> = Vec::new();
        // The open note's words are typed into a box of ours, and written when they change.
        let open = state.open_id.clone().and_then(|id| list(&doc, "notes").iter().find(|n| s_or_empty(n, "id") == id).cloned().or_else(|| state.draft.clone().filter(|d| s_or_empty(d, "id") == id)));
        if self.text.0.as_deref() != open.as_ref().map(|n| s_or_empty(n, "id")) {
            self.text = (open.as_ref().map(|n| s_or_empty(n, "id").to_string()), open.as_ref().map(|n| s_or_empty(n, "text").to_string()).unwrap_or_default());
            self.answer.clear();
        }
        themed_scroll(ui, &pal, "notes-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                let sk = Skin::new(&pal, cx.look);
                let (all, open_n, done) = count_notes(&doc);
                controls::head(ui, sk, "Notes", Some(&format!("{all} ({open_n} open, {done} done)")));
                ui.horizontal_wrapped(|ui| {
                    if chip(ui, sk, Id::unique("notes-add"), "Add a note", false, list(&doc, "notes").len() < MAX_NOTES).on_hover_text("Leaves a note in the middle of the view, ready to type in").clicked() {
                        acts.push(Act::Add);
                    }
                    if chip(ui, sk, Id::unique("notes-show"), "Show on the canvas", state.show, true).clicked() {
                        acts.push(Act::ShowAll(!state.show));
                    }
                    if chip(ui, sk, Id::unique("notes-hide-done"), "Hide done", state.hide_done, true).clicked() {
                        acts.push(Act::HideDone(!state.hide_done));
                    }
                    if done > 0 && chip(ui, sk, Id::unique("notes-clear-done"), "Remove done", false, true).clicked() {
                        acts.push(Act::ClearDone);
                    }
                });
                ui.add_space(6.0);
                if let Some(n) = &open {
                    let id = s_or_empty(n, "id").to_string();
                    controls::head(ui, sk, "Open note", Some(&where_text(&doc, n)));
                    let mut text = self.text.1.clone();
                    let resp = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(3).desired_width(f32::INFINITY).hint_text("Write the note here"));
                    if resp.changed() {
                        self.text.1 = text.clone();
                        acts.push(Act::Text(id.clone(), text));
                    }
                    let by = [s_or_empty(n, "by").to_string()].into_iter().filter(|b| !b.is_empty()).collect::<Vec<_>>().join(", ");
                    if !by.is_empty() {
                        ui.label(egui::RichText::new(by).small().color(pal.muted));
                    }
                    for r in list(n, "replies") {
                        ui.label(egui::RichText::new(format!("{}: {}", s(r, "by").unwrap_or("Someone"), s_or_empty(r, "text"))).small().color(pal.text));
                    }
                    let mut ans = self.answer.clone();
                    let resp = ui.add(egui::TextEdit::singleline(&mut ans).desired_width(f32::INFINITY).hint_text("Answer"));
                    self.answer = ans.clone();
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !ans.trim().is_empty() {
                        acts.push(Act::Answer(id.clone(), ans));
                        self.answer.clear();
                    }
                    ui.horizontal_wrapped(|ui| {
                        let done = truthy(n.get("done"));
                        if chip(ui, sk, Id::unique("note-done"), if done { "Reopen" } else { "Tick off" }, done, !s_or_empty(n, "text").is_empty()).clicked() {
                            acts.push(Act::Tick(id.clone(), !done));
                        }
                        for (word, label) in [("page", "Pin to the page"), ("frame", "Pin to this frame"), ("layer", "Pin to this layer")] {
                            if chip(ui, sk, Id::unique(("note-pin", word)), label, pin_of(n) == word, !s_or_empty(n, "text").is_empty()).clicked() {
                                acts.push(Act::Pin(id.clone(), word));
                            }
                        }
                        if chip(ui, sk, Id::unique("note-remove"), "Remove", false, true).clicked() {
                            acts.push(Act::Remove(id.clone()));
                        }
                        if chip(ui, sk, Id::unique("note-close"), "Close", false, true).clicked() {
                            acts.push(Act::Close);
                        }
                    });
                    ui.add_space(8.0);
                }
                let notes = step_list(&doc, false);
                if notes.is_empty() {
                    controls::tip(ui, sk, "No notes yet. Add a note, and leave a word for yourself or whoever reviews this next.");
                }
                for n in notes {
                    let id = s_or_empty(&n, "id").to_string();
                    let is_open = state.open_id.as_deref() == Some(id.as_str());
                    let done = truthy(n.get("done"));
                    let label = format!("{}{}   ({})", if done { "Done: " } else { "" }, note_title(&n, 44), where_text(&doc, &n));
                    if ui.selectable_label(is_open, egui::RichText::new(label).color(if done { pal.muted } else { pal.text })).clicked() {
                        acts.push(Act::Open(id));
                    }
                }
                if state.name.is_empty() {
                    ui.add_space(6.0);
                    let mut name = String::new();
                    let resp = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY).hint_text("Your name for notes (optional), then Enter"));
                    if resp.lost_focus() && !name.trim().is_empty() {
                        acts.push(Act::Name(name));
                    }
                }
            });
            used = ui.min_rect().bottom() - top;
        });
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used.min(520.0);
            ui.ctx().request_repaint();
        }
        if acts.is_empty() {
            return;
        }
        let (Ok(mut st), Ok(mut state)) = (self.store.try_borrow_mut(), self.state.try_borrow_mut()) else { return };
        apply_acts(acts, &mut st, &mut state, &self.hub, &*self.centre);
    }
}

/// Does what the panel or the card on the canvas asked, one undo step each.
pub(crate) fn apply_acts(acts: Vec<Act>, st: &mut Store, state: &mut NotesState, hub: &Rc<Hub>, centre: &dyn Fn() -> (f64, f64)) {
        for a in acts {
            match a {
                Act::Move(id, x, y) => {
                hub.run(st, |ops| ops.move_note(&id, x, y));
            }
            Act::Add => {
                    let (x, y) = centre();
                    start_note(st, state, x, y, "page");
                }
                Act::Open(id) => go_to_note(st, state, &id),
                Act::OpenHere(id) => {
                    state.open_id = Some(id);
                    state.show = true;
                }
                Act::Close => {
                    // A note that was never given words is dropped.
                    if let Some(id) = state.open_id.take() {
                        let empty = list(st.doc(), "notes").iter().find(|n| s_or_empty(n, "id") == id).is_some_and(|n| s_or_empty(n, "text").trim().is_empty() && list(n, "replies").is_empty());
                        if empty {
                            hub.run(st, |ops| ops.remove_note(&id));
                        }
                    }
                    state.draft = None;
                }
                Act::Text(id, text) => {
                    if let Some(mut d) = state.draft.clone().filter(|d| s_or_empty(d, "id") == id) {
                        d["text"] = Value::String(text.chars().take(fl_doc::notes::MAX_TEXT).collect());
                        // Its first words put it in the file.
                        if !s_or_empty(&d, "text").trim().is_empty() {
                            state.draft = None;
                            hub.run(st, |ops| ops.add_note(d));
                        } else {
                            state.draft = Some(d);
                        }
                    } else {
                        hub.run(st, |ops| ops.write_note(&id, &text));
                    }
                }
                Act::Tick(id, on) => {
                    hub.run(st, |ops| ops.tick_note(&id, on));
                }
                Act::Remove(id) => {
                    if state.draft.as_ref().is_some_and(|d| s_or_empty(d, "id") == id) {
                        state.draft = None;
                    } else {
                        hub.run(st, |ops| ops.remove_note(&id));
                    }
                    state.open_id = None;
                }
                Act::Answer(id, text) => {
                    let name = state.name.clone();
                    hub.run(st, |ops| ops.answer_note(&id, &text, Some(&name), now_ms()));
                }
                Act::Pin(id, pin) => {
                    let (frame, layer) = (st.ui().frame, st.ui().active_layer_id.clone());
                    let layer_ok = layer.as_deref().is_some_and(|l| find_layer(st.doc(), Some(l)).is_some());
                    hub.run(st, |ops| ops.repin_note(&id, pin, frame, if layer_ok { layer.as_deref() } else { None }));
                }
                Act::ShowAll(on) => {
                    state.show = on;
                    save(state);
                }
                Act::HideDone(on) => {
                    state.hide_done = on;
                    save(state);
                }
                Act::ClearDone => {
                    if state.open_id.as_deref().and_then(|id| find_note(st, state, id)).is_some_and(|x| truthy(x.get("done"))) {
                        state.open_id = None;
                    }
                    hub.run(st, |ops| ops.clear_done_notes());
                }
                Act::Name(n) => {
                    state.name = n.trim().chars().take(80).collect();
                    save(state);
                }
            }
        }
}


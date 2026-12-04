//! The "Record a move" tool (`src/symbols/recordTool.ts`, `recording.ts`, `RecordBar.tsx`): press on the canvas and the timeline plays from the
//! playhead; whatever is picked follows your hand while you drag, and when you let go the drag becomes keys. Nothing here changes the document
//! for good: while dragging the thing is moved live, and at the end all of that is taken back and the result is added as one undo step
//! (`fl_doc::tl::record_ops`, held to today's by `goldens/timeline-edit`). After it, a bar says what was made and offers Detail, Keep, Play and
//! Record again.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use eframe::egui::{self, Color32, Stroke};
use fl_doc::choices::AskOpts;
use fl_doc::doc::{cel_at, find_layer};
use fl_doc::jv::{f, list, s, s_or_empty};
use fl_doc::record_motion::{Keep, Sample, MAX_RECORD_SECONDS};
use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::motions::{motion_problem_with, where_of, Where};
use fl_doc::tl::ops::{Behave, Ops};
use fl_doc::tl::record_ops::{runs_over, Live, RecordRoom, RecordSet, SavedUi, Take, TakeError};
use fl_pen::stream::ToolPointer;

use super::ui::ToWin;
use crate::app::draw::{Cx, Draw};

pub const TOOL: &str = "record-move";
pub const ROOM_CHOICE: &str = "record.room";

/// What the bar and the commands ask of the last recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecAct {
    /// Watch it from the start.
    Play,
    /// Take it back and get ready to record again.
    Again,
    /// Keep it: the bar goes away.
    Done,
}

struct Going {
    live: Live,
    where_: Where,
    saved: SavedUi,
    mark: Option<u64>,
    /// The press by the event clock (ms), and by the page clock (to drive the playhead).
    t0: f64,
    clock0: Instant,
    samples: Vec<Sample>,
    x0: f64,
    y0: f64,
    latest: (f64, f64),
    dirty: bool,
    frame: f64,
}

/// A recording waiting for the answer to what to do about later keys it runs over.
struct Waiting {
    samples: Vec<Sample>,
    where_: Where,
    saved: SavedUi,
}

#[derive(Default)]
pub struct Record {
    going: Option<Going>,
    /// The last recording, kept for tidying.
    pub take: Option<Take>,
    waiting: Option<Waiting>,
    rooms: Rc<RefCell<Vec<String>>>,
    cancel_asked: bool,
}

impl Record {
    pub fn pressed(&self) -> bool {
        self.going.is_some()
    }
    pub fn going(&self) -> bool {
        self.going.is_some()
    }
}

fn set_of(d: &super::super::DrawSettings) -> RecordSet {
    RecordSet { detail: d.record_detail, keep: if d.record_path { Keep::Path } else { Keep::Keys }, face: d.record_face }
}

impl Draw {
    fn record_ops<'a>(&self, cx: &'a mut Cx) -> Ops<'a> {
        Ops::new(cx.store, Behave::from_choices(cx.choices))
    }

    pub(super) fn record_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if self.gest.record.going.is_some() {
            return;
        }
        self.gest.record.take = None;
        let Some(w) = where_of(cx.store, None, None) else {
            self.hints.push("Add a layer first, then draw something to move.".into());
            return;
        };
        let ui = cx.store.ui();
        let saved = SavedUi { frame: ui.frame, active_layer_id: ui.active_layer_id.clone(), selection: ui.selection.clone() };
        let mark = cx.store.history_ids().0;
        let kinds = super::super::kinds::kinds();
        let live = match self.record_ops(cx).begin_live(&kinds, &w) {
            Ok(l) => l,
            Err(why) => {
                self.hints.push(why);
                return;
            }
        };
        cx.store.set_ui(UiPatch { active_layer_id: Some(Some(live.layer_id.clone())), selection: Some(live.targets.clone()), playing: Some(false), ..Default::default() });
        let frame = saved.frame;
        self.gest.record.going = Some(Going { live, where_: w, saved, mark, t0: e.time, clock0: Instant::now(), samples: vec![Sample { t: 0.0, x: e.x, y: e.y }], x0: e.x, y0: e.y, latest: (e.x, e.y), dirty: false, frame });
    }

    pub(super) fn record_move(&mut self, e: &ToolPointer) {
        if let Some(g) = self.gest.record.going.as_mut() {
            g.samples.push(Sample { t: (e.time - g.t0) / 1000.0, x: e.x, y: e.y });
            g.latest = (e.x, e.y);
            g.dirty = true;
        }
    }

    pub(super) fn record_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if let Some(g) = self.gest.record.going.as_mut() {
            g.samples.push(Sample { t: (e.time - g.t0) / 1000.0, x: e.x, y: e.y });
        }
        self.record_finish(true, cx);
    }

    /// Esc or the tool was switched: the recording is let go of (the next frame, when the store is to hand).
    pub(super) fn record_cancel(&mut self) {
        if self.gest.record.going.is_some() {
            self.gest.record.cancel_asked = true;
        }
    }

    /// Every frame: the playhead follows the clock while the hand is down, and the thing follows the hand.
    pub fn record_tick(&mut self, cx: &mut Cx) {
        if std::mem::take(&mut self.gest.record.cancel_asked) || (self.gest.record.going.is_some() && cx.store.ui().tool != TOOL) {
            self.record_finish(false, cx);
        }
        self.record_resolve(cx);
        let fps = f(cx.store.doc(), "fps");
        let Some(g) = self.gest.record.going.as_mut() else { return };
        let secs = MAX_RECORD_SECONDS.min(g.clock0.elapsed().as_secs_f64());
        let frame = g.live.start + (secs * fps).floor();
        let moved = frame != g.frame;
        if moved {
            g.frame = frame;
            cx.store.set_ui(UiPatch { frame: Some(frame), selection: Some(g.live.targets.clone()), ..Default::default() });
        }
        if g.dirty || moved {
            g.dirty = false;
            let (live, dx, dy) = (g.live.clone(), g.latest.0 - g.x0, g.latest.1 - g.y0);
            Ops::new(cx.store, Behave::from_choices(cx.choices)).move_live(&live, dx, dy, frame);
            self.live_changed = true;
        }
        if secs >= MAX_RECORD_SECONDS {
            self.hints.push("That is the longest one recording can be (30 seconds), so it stopped there.".into());
            self.record_finish(true, cx);
        }
    }

    /// Ends the drag: takes back everything done live, then turns what the hand did into keys.
    fn record_finish(&mut self, keep: bool, cx: &mut Cx) {
        let Some(g) = self.gest.record.going.take() else { return };
        self.record_ops(cx).back_to(g.mark);
        cx.store.set_ui(UiPatch { frame: Some(g.saved.frame), active_layer_id: Some(g.saved.active_layer_id.clone()), selection: Some(g.saved.selection.clone()), playing: Some(false), ..Default::default() });
        self.live_changed = true;
        if keep && g.samples.len() > 1 {
            self.record_commit(g.samples, g.where_, g.saved, cx);
        }
    }

    /// `commitTake`: the keys from the readings, asking what to do about later keys the move runs over.
    fn record_commit(&mut self, samples: Vec<Sample>, w: Where, saved: SavedUi, cx: &mut Cx) {
        let set = set_of(&self.settings);
        let plan = self.record_ops(cx).take_plan(&samples, set.detail, set.keep);
        let Some(plan) = plan else {
            self.gest.record.take = None;
            self.hints.push("That was too quick to catch. Press, then drag for a moment, then let go.".into());
            return;
        };
        if runs_over(cx.store.doc(), &w, &plan) {
            self.gest.record.waiting = Some(Waiting { samples, where_: w, saved });
            let q = self.gest.record.rooms.clone();
            let _ = cx.choices.with_choice(ROOM_CHOICE, move |v| q.borrow_mut().push(v.to_string()), &AskOpts::default());
            self.record_resolve(cx);
        } else {
            self.record_make(samples, w, saved, RecordRoom::Replace, cx);
        }
    }

    /// The answer came: the recording is made that way.
    fn record_resolve(&mut self, cx: &mut Cx) {
        let rooms = std::mem::take(&mut *self.gest.record.rooms.borrow_mut());
        let (Some(room), Some(wait)) = (rooms.last(), self.gest.record.waiting.take()) else {
            return;
        };
        self.record_make(wait.samples, wait.where_, wait.saved, RecordRoom::from_choice(room), cx);
    }

    fn record_make(&mut self, samples: Vec<Sample>, w: Where, saved: SavedUi, room: RecordRoom, cx: &mut Cx) {
        let (set, kinds) = (set_of(&self.settings), super::super::kinds::kinds());
        match self.record_ops(cx).commit_take(&kinds, &samples, &w, &saved, &set, room) {
            Ok(t) => {
                self.gest.record.take = Some(t);
                self.rec_seen = (set.detail, set.keep == Keep::Path, set.face);
            }
            Err(TakeError::TooQuick) => {
                self.gest.record.take = None;
                self.hints.push("That was too quick to catch. Press, then drag for a moment, then let go.".into());
            }
            Err(TakeError::Why(why)) => self.hints.push(why),
        }
        self.live_changed = true;
    }

    /// Is the last recording still the latest thing done, so tidying it is safe?
    pub fn record_latest(&self, store: &Store) -> bool {
        self.gest.record.take.as_ref().is_some_and(|t| t.undo_id.is_some() && store.history_ids().0 == t.undo_id)
    }

    /// The last recording, while it is still the latest step (what the bar shows).
    pub fn record_take(&self, store: &Store) -> Option<&Take> {
        self.gest.record.take.as_ref().filter(|_| self.record_latest(store))
    }

    /// What the bar and the commands asked.
    pub fn record_act(&mut self, a: RecAct, cx: &mut Cx) {
        match a {
            RecAct::Play => {
                if let Some(t) = &self.gest.record.take {
                    cx.store.set_ui(UiPatch { frame: Some(t.start), playing: Some(true), ..Default::default() });
                }
            }
            RecAct::Again => {
                let take = self.gest.record.take.take();
                self.record_ops(cx).record_again(take.as_ref());
                self.live_changed = true;
            }
            RecAct::Done => self.gest.record.take = None,
        }
    }

    /// Detail, Keep or Face changed: when a recording was just made, it is redone that way (`changeRecordSetting`).
    pub fn record_retune(&mut self, cx: &mut Cx) {
        let now = (self.settings.record_detail, self.settings.record_path, self.settings.record_face);
        if now == self.rec_seen {
            return;
        }
        self.rec_seen = now;
        let Some(t) = self.gest.record.take.clone() else { return };
        if !self.record_latest(cx.store) {
            return;
        }
        let (set, kinds) = (set_of(&self.settings), super::super::kinds::kinds());
        let plan = self.record_ops(cx).take_plan(&t.samples, set.detail, set.keep);
        let room = match &plan {
            Some(p) if runs_over(cx.store.doc(), &t.where_, p) => RecordRoom::from_choice(&cx.choices.current_choice(ROOM_CHOICE).unwrap_or_else(|| "replace".into())),
            _ => RecordRoom::Replace,
        };
        let out = self.record_ops(cx).retune(&kinds, &t, &set, room);
        match out {
            Some(Ok(t)) => self.gest.record.take = Some(t),
            Some(Err(_)) => self.gest.record.take = None,
            None => {}
        }
        self.live_changed = true;
    }

    /// The route the hand is taking (while it is down) or took (the dashed line and a dot on each key, after).
    pub(super) fn record_paint(&self, painter: &egui::Painter, to: ToWin, zoom: f64, store: &Store, ink: Color32) {
        if let Some(g) = &self.gest.record.going {
            if g.samples.len() >= 2 {
                let pts: Vec<egui::Pos2> = g.samples.iter().map(|p| to((p.x, p.y))).collect();
                let last = *pts.last().expect("two or more");
                painter.add(egui::Shape::line(pts, Stroke::new(2.5, ink.gamma_multiply(0.7))));
                painter.circle_filled(last, 6.0, Color32::from_rgb(0xff, 0xc9, 0x4a));
                painter.circle_stroke(last, 6.0, Stroke::new(1.5, ink));
            }
            return;
        }
        let _ = zoom;
        let Some(t) = self.record_take(store) else { return };
        let (doc, ui) = (store.doc(), store.ui());
        if ui.playing {
            return;
        }
        let Some(layer) = find_layer(doc, ui.active_layer_id.as_deref()) else { return };
        let Some(first) = t.samples.first() else { return };
        let Some(ci) = cel_at(layer, t.start) else { return };
        let Some(d0) = fl_format::packed::drawing(doc, s_or_empty(&list(layer, "cels")[ci], "drawingId")).filter(|d| s(d, "kind") == Some("vector")) else { return };
        let d0 = &*d0;
        let Some(at) = list(d0, "shapes").iter().position(|x| ui.selection.iter().any(|i| i == s_or_empty(x, "id")) && s(x, "type") == Some("instance")) else { return };
        let inst = &list(d0, "shapes")[at];
        let (ix, iy) = (f(&inst["transform"], "x"), f(&inst["transform"], "y"));
        let route: Vec<egui::Pos2> = t.samples.iter().map(|p| to((ix + p.x - first.x, iy + p.y - first.y))).collect();
        let faint = ink.gamma_multiply(0.35);
        for seg in route.windows(2) {
            dashed_line(painter, seg[0], seg[1], Stroke::new(1.5, faint));
        }
        for c in list(layer, "cels") {
            if f(c, "start") < t.start || f(c, "start") > t.start + t.frames {
                continue;
            }
            let drawn = fl_format::packed::drawing(doc, s_or_empty(c, "drawingId"));
            let Some(sh) = drawn.as_deref().and_then(|dr| list(dr, "shapes").get(at)).filter(|sh| s(sh, "type") == Some("instance")) else { continue };
            let p = to((f(&sh["transform"], "x"), f(&sh["transform"], "y")));
            painter.circle_filled(p, 4.0, Color32::WHITE);
            painter.circle_stroke(p, 4.0, Stroke::new(1.4, ink));
        }
    }
}

fn dashed_line(painter: &egui::Painter, a: egui::Pos2, b: egui::Pos2, stroke: Stroke) {
    painter.extend(egui::Shape::dashed_line(&[a, b], stroke, 3.0, 4.0));
}

/// Why a move can't be recorded here (the reason the command says), or None when it can.
pub fn problem(store: &Store) -> Option<String> {
    match where_of(store, None, None) {
        None => Some("Add a layer first, then draw something to move.".into()),
        Some(w) => motion_problem_with(store.doc(), &w, true).map(str::to_string),
    }
}

/// The Record a move commands (`recordCommands.ts`): the one that gets ready, and the two that use the last take.
pub fn register(table: &mut crate::app::shell::commands::CommandTable, store: &Rc<RefCell<Store>>, cmds: &Rc<RefCell<Vec<crate::app::draw::clip::ToolCmd>>>, latest: &Rc<std::cell::Cell<bool>>, asks: &crate::app::ask::Queue) {
    use crate::app::ask::{Kind as ToastKind, ToastOpts};
    use crate::app::shell::commands::Handler;
    let (st, st2, q) = (store.clone(), store.clone(), asks.clone());
    table.register(
        "tween.recordMove",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Some(why) = problem(&s) {
                q.toast(&why, ToastOpts { kind: Some(ToastKind::Warn), ..Default::default() });
                return;
            }
            s.set_ui(UiPatch { tool: Some(TOOL.to_string()), ..Default::default() });
            q.toast("Ready. Press on the canvas and drag: the timeline plays while you move it. Let go to make the keys.", ToastOpts { duration_ms: Some(3000), ..Default::default() });
        })
        .enabled(move || st2.try_borrow().map(|s| problem(&s).is_none()).unwrap_or(true)),
    );
    for (id, act) in [("tween.recordAgain", RecAct::Again), ("tween.recordPlay", RecAct::Play)] {
        let (q, l) = (cmds.clone(), latest.clone());
        table.register(id, Handler::new(move || q.borrow_mut().push(crate::app::draw::clip::ToolCmd::Record(act))).enabled(move || l.get()));
    }
}

/// The bar over the canvas after a recording: how closely the keys follow your hand, play it, or try again (`RecordBar.tsx`). Says what was
/// asked of the take, and the new Detail or Keep, for the host to carry out.
pub struct BarOut {
    pub act: Option<RecAct>,
    pub detail: Option<f64>,
    pub path: Option<bool>,
}

pub fn bar(ctx: &egui::Context, canvas: egui::Rect, pal: &crate::app::shell::theme::Palette, take: &Take, fps: f64, detail: f64, path: bool) -> BarOut {
    let mut out = BarOut { act: None, detail: None, path: None };
    let secs = (take.frames / fps.max(1.0) * 10.0).round() / 10.0;
    let what = if path { format!("One path, {secs} s") } else if take.keys == 1 { format!("1 key, {secs} s") } else { format!("{} keys, {secs} s", take.keys) };
    egui::Area::new(egui::Id::unique("record-bar-body"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(canvas.center().x, canvas.bottom() - 14.0))
        .pivot(egui::Align2::CENTER_BOTTOM)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(pal.panel)
                .stroke(Stroke::new(1.0, pal.line))
                .corner_radius(egui::CornerRadius::same(14))
                .inner_margin(egui::Margin::symmetric(14, 8))
                .shadow(egui::epaint::Shadow { offset: [0, 3], blur: 12, spread: 0, color: Color32::from_black_alpha(60) })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(what).strong().color(pal.text));
                        ui.separator();
                        ui.label(egui::RichText::new("Detail").color(pal.muted));
                        let mut d = detail as f32;
                        if ui.add(egui::Slider::new(&mut d, 0.0..=1.0).show_value(false)).on_hover_text("Low gives a few smooth keys. High follows your hand closely.").changed() {
                            out.detail = Some(d as f64);
                        }
                        for (is_path, label, tip) in [(false, "Keys", "Keys with in-betweens"), (true, "One path", "Two keys and one smooth line to follow")] {
                            if ui.selectable_label(path == is_path, label).on_hover_text(tip).clicked() && path != is_path {
                                out.path = Some(is_path);
                            }
                        }
                        ui.separator();
                        if ui.button("Play").on_hover_text("Watch it from the start").clicked() {
                            out.act = Some(RecAct::Play);
                        }
                        if ui.button("Record again").on_hover_text("Take this back and record it again").clicked() {
                            out.act = Some(RecAct::Again);
                        }
                        if ui.button("Done").on_hover_text("Keep it").clicked() {
                            out.act = Some(RecAct::Done);
                        }
                    });
                });
        });
    out
}

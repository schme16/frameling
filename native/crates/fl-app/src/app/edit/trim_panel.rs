//! Lines that draw themselves, from the app's side (`src/trim/`): the three commands (Make the line draw itself, erase itself, and show the
//! whole line) and the Draw on panel, whose sliders say how much of the picked line shows at the playhead. The edits are
//! `fl_doc::tl::trim_ops`, held to today's; this is the picking, the question for several outlines and the saying.

use super::widgets::{chip, note};
use crate::app::ask::{Action, Kind, ToastOpts};
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::widgets::themed_scroll;
use crate::app::timeline::edit::Hub;
use egui::{Id, Ui};
use fl_doc::doc::{cel_at, find_layer};
use fl_doc::jv::{list, s, s_or_empty};
use fl_doc::pose::Kinds;
use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::trim_ops::{outline_count, trim_lines, trim_view, DrawWay, TrimPatch, TrimView};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const PAD: f32 = 12.0;

type Sto = Rc<RefCell<Store>>;

/// What the commands and the panel share: how long the next "draw it on" takes.
#[derive(Default)]
pub struct TrimShared {
    frames: Cell<Option<f64>>,
}

impl TrimShared {
    /// How long (in frames) the next "draw it on" takes: a second at the document's speed unless one was asked for (`drawFrames`).
    pub fn frames(&self, store: &Store) -> f64 {
        self.frames.get().unwrap_or_else(|| store.doc().get("fps").and_then(|v| v.as_f64()).unwrap_or(12.0).clamp(2.0, 48.0))
    }

    pub fn set_frames(&self, n: f64) {
        self.frames.set(n.is_finite().then(|| n.round().clamp(2.0, 600.0)));
    }
}

/// The picked shapes' layer and lines, or a hint saying what to do (`picked`).
struct Picked {
    layer_id: String,
    lines: Vec<String>,
    multi: bool,
}

fn picked(store: &Store) -> Result<Picked, &'static str> {
    let (doc, ui) = (store.doc(), store.ui());
    let layer = find_layer(doc, ui.active_layer_id.as_deref()).filter(|l| s(l, "kind") == Some("vector")).ok_or("Pick a drawing layer, then pick the line you want to draw itself.")?;
    let cel = cel_at(layer, ui.frame).map(|i| &list(layer, "cels")[i]);
    let d = cel.and_then(|c| fl_format::packed::drawing(doc, s_or_empty(c, "drawingId"))).filter(|d| s(d, "kind") == Some("vector")).ok_or("There is no drawing on this frame. Go to a frame with the line on it.")?;
    let d = &*d;
    let lines = trim_lines(list(d, "shapes"), &ui.selection);
    if lines.is_empty() {
        return Err("Pick a line first: a brush line, or a shape with an outline. Then try again.");
    }
    let multi = list(d, "shapes").iter().any(|sh| ui.selection.iter().any(|i| i == s_or_empty(sh, "id")) && outline_count(sh) > 1);
    Ok(Picked { layer_id: s_or_empty(layer, "id").to_string(), lines, multi })
}

/// `setPickedTrim`: how much of the picked lines shows at the playhead (a key is cut there when it is not on one).
fn set_picked(store: &mut Store, hub: &Rc<Hub>, patch: TrimPatch, label: &str) {
    let p = match picked(store) {
        Ok(p) => p,
        Err(why) => return hub.warn(why),
    };
    let frame = store.ui().frame;
    match hub.run(store, |ops| ops.set_trim(&p.layer_id, frame, &p.lines, &patch, Some(label))) {
        // A key cut at the playhead has shapes with new ids: keep them picked.
        Ok(ids) => store.set_ui(UiPatch { selection: Some(ids), ..Default::default() }),
        Err(why) => hub.warn(&why),
    }
}

/// `drawPickedLine`: makes the picked lines draw themselves (or erase themselves) from the playhead. Several outlines ask once how they
/// go (`trim.order`).
pub fn draw_picked(store: &mut Store, hub: &Rc<Hub>, sto: &Sto, shared: &Rc<TrimShared>, way: DrawWay) {
    let p = match picked(store) {
        Ok(p) => p,
        Err(why) => return hub.warn(why),
    };
    let go = {
        let (sto, shared, p_layer, p_lines) = (sto.clone(), shared.clone(), p.layer_id.clone(), p.lines.clone());
        move |store: &mut Store, hub: &Rc<Hub>, in_order: bool| {
            let frame = store.ui().frame;
            let frames = shared.frames(store);
            let out = hub.run(store, |ops| ops.draw_line(way, &p_layer, frame, &p_lines, frames, in_order.then_some("inOrder")));
            match out {
                Err(why) => hub.warn(&why),
                Ok(d) => {
                    let ids: Vec<String> = find_layer(store.doc(), Some(&p_layer))
                        .and_then(|l| list(l, "cels").iter().find(|c| fl_doc::jv::f(c, "start") == d.start_frame))
                        .and_then(|c| fl_format::packed::drawing(store.doc(), s_or_empty(c, "drawingId")))
                        .as_deref()
                        .filter(|dr| s(dr, "kind") == Some("vector"))
                        .map(|dr| list(dr, "shapes").iter().filter(|sh| p_lines.iter().any(|l| l == fl_doc::trim_tween::shape_line(sh))).map(|sh| s_or_empty(sh, "id").to_string()).collect())
                        .unwrap_or_default();
                    store.set_ui(UiPatch { frame: Some(d.start_frame), playing: Some(false), selection: if ids.is_empty() { None } else { Some(ids) }, ..Default::default() });
                    let st = sto.clone();
                    let undo = Action::new("Undo", move || {
                        if let Ok(mut s) = st.try_borrow_mut() {
                            s.undo();
                        }
                    });
                    let what = if way == DrawWay::On { "The line draws itself" } else { "The line erases itself" };
                    hub.asks.toast(
                        &format!("{what} from frame {} to frame {}. Press play, or drag the End slider on either key to change it.", d.start_frame + 1.0, d.end_frame + 1.0),
                        ToastOpts { kind: Some(Kind::Success), action: Some(undo), ..Default::default() },
                    );
                }
            }
        }
    };
    if p.multi {
        hub.ask("trim.order", None, false, move |store, hub, v| go(store, hub, v == "inOrder"));
        hub.run_pending(store);
    } else {
        go(store, hub, false);
    }
}

/// `showWholeLine`: takes the trim off the picked lines on every key, so the whole line shows.
pub fn show_whole(store: &mut Store, hub: &Rc<Hub>, sto: &Sto) {
    let p = match picked(store) {
        Ok(p) => p,
        Err(why) => return hub.warn(why),
    };
    let n = hub.run(store, |ops| ops.show_whole_line(&p.layer_id, &p.lines));
    let st = sto.clone();
    let action = (n > 0).then(|| {
        Action::new("Undo", move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.undo();
            }
        })
    });
    hub.asks.toast(if n > 0 { "The whole line shows again, on every key." } else { "That line was already showing all of itself." }, ToastOpts { action, ..Default::default() });
}

/// The three `trim.*` commands.
pub fn register(table: &mut CommandTable, store: &Sto, hub: &Rc<Hub>, shared: &Rc<TrimShared>) {
    for (id, way) in [("trim.drawOn", Some(DrawWay::On)), ("trim.drawOff", Some(DrawWay::Off)), ("trim.whole", None)] {
        let (st, hb, sh, st2) = (store.clone(), hub.clone(), shared.clone(), store.clone());
        table.register(
            id,
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                match way {
                    Some(w) => draw_picked(&mut s, &hb, &st, &sh, w),
                    None => show_whole(&mut s, &hb, &st),
                }
            })
            .enabled(move || st2.try_borrow().map(|s| !s.ui().selection.is_empty()).unwrap_or(true)),
        );
    }
}

enum Act {
    Set(TrimPatch, &'static str),
    Draw(DrawWay),
    Whole,
    Frames(f64),
}

pub struct TrimPanel {
    store: Sto,
    hub: Rc<Hub>,
    shared: Rc<TrimShared>,
    kinds: Kinds,
    height: f32,
}

impl TrimPanel {
    pub fn new(store: Sto, hub: Rc<Hub>, shared: Rc<TrimShared>) -> TrimPanel {
        TrimPanel { store, hub, shared, kinds: Kinds::new(), height: 220.0 }
    }
}

fn pct(v: f64) -> String {
    format!("{}%", (v * 10.0).round() / 10.0)
}

fn body(ui: &mut Ui, sk: Skin, v: Option<&TrimView>, frame: f64, playing: bool, takes: f64, acts: &mut Vec<Act>) {
    controls::head(ui, sk, "Draw on", None);
    let Some(v) = v else {
        note(ui, sk, "Pick a line on the canvas (a brush line, or a shape with an outline) and it can draw itself in: Start and End say how much of it shows, and they can change over time.");
        return;
    };
    if v.mixed {
        note(ui, sk, "The picked lines show different amounts. Moving a slider sets them all the same.");
    }
    let round = |x: f64| (x * 10.0).round() / 10.0;
    if let Some(n) = slider(ui, sk, "trim-start", "Start", round(v.now.0), &SliderSpec::new(0.0, 100.0), &pct(v.now.0), true).value {
        acts.push(Act::Set(TrimPatch { start: Some(n), ..Default::default() }, "Change where the line starts"));
    }
    if let Some(n) = slider(ui, sk, "trim-end", "End", round(v.now.1), &SliderSpec::new(0.0, 100.0), &pct(v.now.1), true).value {
        acts.push(Act::Set(TrimPatch { end: Some(n), ..Default::default() }, "Change where the line ends"));
    }
    if let Some(n) = slider(ui, sk, "trim-offset", "Offset", round(v.now.2), &SliderSpec::new(-100.0, 100.0), &pct(v.now.2), true).value {
        acts.push(Act::Set(TrimPatch { offset: Some(n), ..Default::default() }, "Slide the drawn part of the line"));
    }
    if !v.on_key && !playing {
        let how = if v.glides { "blended up to this frame and changes from here" } else { "a different amount from here on" };
        note(ui, sk, &format!("You are partway through a key, on frame {}. Moving a slider adds a key here, so the line is {how}.", frame + 1.0));
    }
    if v.outlines > 1 {
        controls::head(ui, sk, "Several outlines", None);
        ui.horizontal_wrapped(|ui| {
            for (word, label, title) in [("together", "All at once", "Every outline draws at the same time, each by the same amount"), ("inOrder", "One after another", "The outlines draw in turn, as if they were one long line")] {
                if chip(ui, sk, Id::unique(("trim-order", word)), label, v.order == word, true).on_hover_text(title).clicked() {
                    acts.push(Act::Set(TrimPatch { order: Some(word.to_string()), ..Default::default() }, "Change how the outlines draw"));
                }
            }
        });
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        if chip(ui, sk, Id::unique("trim-draw-on"), "Draw it on", false, true).on_hover_text("Hide the line here and draw it in by the next key (Ctrl+Alt+W)").clicked() {
            acts.push(Act::Draw(DrawWay::On));
        }
        if chip(ui, sk, Id::unique("trim-draw-off"), "Rub it out", false, true).on_hover_text("Start whole and rub the line out by the next key").clicked() {
            acts.push(Act::Draw(DrawWay::Off));
        }
        if chip(ui, sk, Id::unique("trim-whole"), "Show it all", false, true).on_hover_text("Take Start, End and Offset off, on every key").clicked() {
            acts.push(Act::Whole);
        }
    });
    ui.add_space(6.0);
    if let Some(n) = slider(ui, sk, "trim-takes", "Takes (frames)", takes, &SliderSpec { type_max: 600.0, ..SliderSpec::new(2.0, 48.0) }, &format!("{takes}"), true).value {
        acts.push(Act::Frames(n));
    }
}

impl Panel for TrimPanel {
    fn id(&self) -> &str {
        "draw-on"
    }
    fn title(&self) -> &str {
        "Draw on"
    }
    fn icon(&self) -> &str {
        "draw-on"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let (view, frame, playing, takes) = match self.store.try_borrow() {
            Ok(st) => {
                let u = st.ui();
                (trim_view(&self.kinds, st.doc(), u.active_layer_id.as_deref(), u.frame, &u.selection), u.frame, u.playing, self.shared.frames(&st))
            }
            Err(_) => return,
        };
        let (pal, before, mut used) = (cx.pal.clone(), self.height, 0.0);
        let mut acts: Vec<Act> = Vec::new();
        themed_scroll(ui, &pal, "draw-on-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let sk = Skin::new(&pal, cx.look);
                body(ui, sk, view.as_ref(), frame, playing, takes, &mut acts);
            });
            used = ui.min_rect().bottom() - top;
        });
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
        for a in acts {
            match a {
                Act::Frames(n) => self.shared.set_frames(n),
                a => {
                    let Ok(mut st) = self.store.try_borrow_mut() else { continue };
                    match a {
                        Act::Set(p, label) => set_picked(&mut st, &self.hub, p, label),
                        Act::Draw(w) => draw_picked(&mut st, &self.hub, &self.store, &self.shared, w),
                        Act::Whole => show_whole(&mut st, &self.hub, &self.store),
                        Act::Frames(_) => {}
                    }
                }
            }
        }
    }
}

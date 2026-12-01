//! The Repeat section (`src/repeat/RepeatControls.tsx`): pick a shape, choose rows and columns, a ring or a mirror image, then change it any
//! time. Every box changes the repeat live, so the page follows as you type or slide; each change is one undo step (a run of them on one box is
//! one). It reads the picked shapes and queues `EditCmd`s for the drawing tools, like the Edit menu's Repeat commands do.

use super::cmds::{EditCmd, RepeatEdit};
use super::commands::Queue;
use super::repeat_ops::held_words;
use super::widgets::{note, num_box, shown, two_cells, NumOut};
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::draw::clip::{selected_shapes, ToolCmd};
use crate::app::shell::widgets::themed_scroll;
use egui::{vec2, Id, Ui};
use fl_doc::jv::{f, s};
use fl_doc::repeats::can_repeat;
use fl_doc::shape_geom::shapes_bounds;
use fl_doc::shape_kinds::ShapeKinds;
use fl_geom::repeat::{MAX_REPEAT, RING_FULL};
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

const PAD: f32 = 12.0;

pub struct RepeatPanel {
    store: Rc<RefCell<fl_doc::store::Store>>,
    cmds: Queue,
    kinds: ShapeKinds,
    height: f32,
}

impl RepeatPanel {
    pub fn new(store: Rc<RefCell<fl_doc::store::Store>>, cmds: Queue) -> RepeatPanel {
        RepeatPanel { store, cmds, kinds: crate::app::draw::kinds::kinds(), height: 220.0 }
    }
}

/// What the panel reads off the picked shapes.
struct Seen {
    pickable: usize,
    repeat: Option<Value>,
    bbox: Option<(f64, f64, f64, f64)>,
    page: (f64, f64),
}

impl Panel for RepeatPanel {
    fn id(&self) -> &str {
        "repeat"
    }
    fn title(&self) -> &str {
        "Repeat"
    }
    fn icon(&self) -> &str {
        "repeat"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let seen = {
            let st = self.store.borrow();
            let picked: Vec<Value> = selected_shapes(&st).into_iter().filter(can_repeat).collect();
            Seen {
                pickable: picked.len(),
                repeat: picked.iter().find_map(|v| v.get("repeat").filter(|r| !r.is_null()).cloned()),
                bbox: shapes_bounds(st.doc(), &self.kinds, &picked).map(|b| (b.x, b.y, b.w, b.h)),
                page: (f(st.doc(), "width"), f(st.doc(), "height")),
            }
        };
        let (pal, before, mut used) = (cx.pal.clone(), self.height, 0.0);
        let cmds = self.cmds.clone();
        themed_scroll(ui, &pal, "repeat-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let sk = Skin::new(&pal, cx.look);
                body(ui, sk, &seen, &cmds);
            });
            used = ui.min_rect().bottom() - top;
        });
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
    }
}

fn kind_of(r: &Value) -> &str {
    s(r, "kind").unwrap_or("")
}

fn body(ui: &mut Ui, sk: Skin, seen: &Seen, cmds: &Queue) {
    let send = |c: EditCmd| cmds.borrow_mut().push(ToolCmd::Edit(c));
    let none = seen.pickable == 0;
    let Some(r) = &seen.repeat else {
        note(ui, sk, if none { "Pick a shape on a vector layer, then choose how to repeat it." } else { "Choose how to repeat what you picked. It shows on the page straight away, and you can change it afterwards." });
        ui.add_space(8.0);
        for (label, c) in [("Rows and columns", EditCmd::RepeatGrid), ("A ring", EditCmd::RepeatRing { upright: None }), ("Mirror image", EditCmd::RepeatMirror)] {
            if controls::button(ui, sk, ("repeat-new", label), label, true, !none).clicked() {
                send(c);
            }
            ui.add_space(4.0);
        }
        return;
    };
    let kind = kind_of(r);
    let kinds = ["grid", "ring", "mirror"];
    if let Some(i) = controls::choice(ui, sk, "repeat-as", "Repeat as", &["Rows and columns", "A ring", "Mirror image"], kinds.iter().position(|k| *k == kind).unwrap_or(0), true) {
        send(EditCmd::RepeatChange(RepeatEdit::SwitchTo(kinds[i].into())));
    }
    ui.add_space(controls::FIELD_GAP);
    let edit = |e: RepeatEdit| send(EditCmd::RepeatChange(e));
    let num = |ui: &mut Ui, name: &str, key: &'static str, v: f64, suffix: &str, a: egui::Rect| {
        if let Some(o) = num_box(ui, sk, Id::unique(("repeat-num", key)), name, &shown(v), suffix, a, 1.0, false) {
            let (NumOut::Set(x) | NumOut::Step(x)) = o;
            edit(RepeatEdit::Num { key, value: x });
        }
    };
    match kind {
        "grid" => {
            let (cols, rows) = (f(r, "cols"), f(r, "rows"));
            let spec = SliderSpec::new(1.0, 12.0).step(1.0).curved(MAX_REPEAT);
            if let Some(v) = slider(ui, sk, "repeat-cols", "Across", cols, &spec, &shown(cols), true).value {
                edit(RepeatEdit::Num { key: "cols", value: v });
            }
            ui.add_space(8.0);
            if let Some(v) = slider(ui, sk, "repeat-rows", "Down", rows, &spec, &shown(rows), true).value {
                edit(RepeatEdit::Num { key: "rows", value: v });
            }
            if cols * rows > MAX_REPEAT {
                note(ui, sk, &held_words());
            }
            ui.add_space(8.0);
            let (a, c) = two_cells(ui, sk);
            num(ui, "Step across", "dx", f(r, "dx"), "px", a);
            num(ui, "Step down", "dy", f(r, "dy"), "px", c);
            ui.add_space(8.0);
            if controls::button(ui, sk, "repeat-edge", "Edge to edge", true, true).on_hover_text("Set the steps to the shape's own width and height, so the copies touch").clicked() {
                edit(RepeatEdit::EdgeToEdge);
            }
        }
        "ring" => {
            let count = f(r, "count");
            let sweep = r.get("sweep").and_then(Value::as_f64).unwrap_or(RING_FULL);
            let spec = SliderSpec::new(2.0, 36.0).step(1.0).curved(MAX_REPEAT);
            if let Some(v) = slider(ui, sk, "repeat-count", "How many", count, &spec, &shown(count), true).value {
                edit(RepeatEdit::Num { key: "count", value: v });
            }
            note(ui, sk, "The shape and its copies in all.");
            ui.add_space(8.0);
            let sel = if sweep >= RING_FULL { 0 } else if sweep == 180.0 { 1 } else if sweep == 90.0 { 2 } else { 3 };
            if let Some(i) = controls::choice(ui, sk, "repeat-goes", "Goes round", &["All the way", "Half", "Quarter"], sel, true) {
                edit(RepeatEdit::Sweep([RING_FULL, 180.0, 90.0][i]));
            }
            ui.add_space(8.0);
            let (a, c) = two_cells(ui, sk);
            if let Some(o) = num_box(ui, sk, Id::unique("repeat-sweep"), "Through", &shown(sweep), "\u{b0}", a, 1.0, false) {
                let (NumOut::Set(x) | NumOut::Step(x)) = o;
                edit(RepeatEdit::Sweep(x.clamp(-RING_FULL, RING_FULL)));
            }
            let _ = c;
            ui.add_space(8.0);
            let (a, c) = two_cells(ui, sk);
            num(ui, "Centre X", "cx", f(r, "cx"), "px", a);
            num(ui, "Centre Y", "cy", f(r, "cy"), "px", c);
            ui.add_space(8.0);
            if controls::toggle(ui, sk, "repeat-turn", "Turn each copy to follow the ring", r.get("turn") != Some(&Value::Bool(false)), true) {
                edit(RepeatEdit::Turn(r.get("turn") == Some(&Value::Bool(false))));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if controls::button(ui, sk, "repeat-page-mid", "Page middle", false, true).clicked() {
                    edit(RepeatEdit::Centre { x: seen.page.0 / 2.0, y: seen.page.1 / 2.0 });
                }
                if controls::button(ui, sk, "repeat-shape-mid", "Shape middle", false, seen.bbox.is_some()).clicked() {
                    if let Some(b) = seen.bbox {
                        edit(RepeatEdit::Centre { x: b.0 + b.2 / 2.0, y: b.1 + b.3 / 2.0 });
                    }
                }
            });
        }
        _ => {
            let point = r.get("point") == Some(&Value::Bool(true));
            let angle = r.get("angle").and_then(Value::as_f64).unwrap_or(90.0);
            if let Some(i) = controls::choice(ui, sk, "repeat-across", "Across", &["A line", "A point"], usize::from(point), true) {
                edit(RepeatEdit::Point(i == 1));
            }
            ui.add_space(8.0);
            let (a, c) = two_cells(ui, sk);
            num(ui, if point { "Point X" } else { "Line X" }, "x", f(r, "x"), "px", a);
            num(ui, if point { "Point Y" } else { "Line Y" }, "y", f(r, "y"), "px", c);
            if !point {
                ui.add_space(8.0);
                let (a, _) = two_cells(ui, sk);
                if let Some(o) = num_box(ui, sk, Id::unique("repeat-angle"), "Angle", &shown(angle), "\u{b0}", a, 1.0, false) {
                    let (NumOut::Set(x) | NumOut::Step(x)) = o;
                    edit(RepeatEdit::Angle(x));
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if !point {
                    if controls::button(ui, sk, "repeat-updown", "Up and down", false, true).clicked() {
                        edit(RepeatEdit::Angle(90.0));
                    }
                    if controls::button(ui, sk, "repeat-sideways", "Sideways", false, true).clicked() {
                        edit(RepeatEdit::Angle(0.0));
                    }
                }
                if controls::button(ui, sk, "repeat-mirror-mid", "Page middle", false, true).clicked() {
                    edit(RepeatEdit::Centre { x: seen.page.0 / 2.0, y: seen.page.1 / 2.0 });
                }
            });
        }
    }
    ui.add_space(controls::FIELD_GAP);
    ui.horizontal(|ui| {
        if controls::button(ui, sk, "repeat-expand", "Turn into shapes", false, true).on_hover_text("Make every copy a shape of its own, so you can pick and change each one. The repeat is gone after.").clicked() {
            send(EditCmd::RepeatExpand);
        }
        if controls::button(ui, sk, "repeat-off", "Take the repeat off", false, true).on_hover_text("Keep the shape and drop all its copies").clicked() {
            send(EditCmd::RepeatOff);
        }
    });
    ui.add_space(6.0);
    note(ui, sk, "Change the original and every copy follows. The copies can't be picked on the page: pick the original, or turn the repeat into shapes first.");
    let _ = vec2(0.0, 0.0);
}

//! The Symbol and motion panel's In-betweens section (`TweenSection` in `src/symbols/PropertiesPanel.tsx`): make in-betweens from the key at
//! the playhead, and switch the ones that are there between **Move** (symbols glide as whole pieces) and **Morph** (the shapes melt into
//! the next key's drawing). What a click does is `edit/anywhere.rs`; the panel only queues it with the hub, so the store is never touched
//! while it draws.

use std::cell::RefCell;
use std::rc::Rc;

use egui::Ui;
use fl_doc::doc::{cel_at, find_layer, layers};
use fl_doc::jv::{f, list, s};
use fl_doc::store::Store;
use fl_doc::tl::symbols_make::TweenKind;

use super::{anywhere, Hub};
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::edit::widgets::note;
use crate::app::shell::widgets::themed_scroll;

const PAD: f32 = 12.0;

pub struct MotionPanel {
    store: Rc<RefCell<Store>>,
    hub: Rc<Hub>,
    height: f32,
}

impl MotionPanel {
    pub fn new(store: Rc<RefCell<Store>>, hub: Rc<Hub>) -> MotionPanel {
        MotionPanel { store, hub, height: 160.0 }
    }
}

/// What the panel reads off the key at the playhead.
struct Seen {
    camera: bool,
    /// The in-betweens there, and whether they morph.
    tween: Option<bool>,
    /// From this key's frame to the next key's frame, one-based as the timeline numbers them; None when no key follows straight on.
    span: Option<(f64, f64)>,
}

fn seen(store: &Store) -> Option<Seen> {
    let doc = store.doc();
    let layer = find_layer(doc, store.ui().active_layer_id.as_deref()).or_else(|| layers(doc).last())?;
    let kind = s(layer, "kind")?;
    if kind != "vector" && kind != "camera" {
        return None;
    }
    let ci = cel_at(layer, store.ui().frame)?;
    let cel = &list(layer, "cels")[ci];
    let tween = cel.get("tween").filter(|t| !t.is_null()).map(|t| s(t, "kind") == Some("shape"));
    let end = f(cel, "start") + f(cel, "length");
    let span = list(layer, "cels").iter().find(|c| f(c, "start") == end).map(|n| (f(cel, "start") + 1.0, f(n, "start") + 1.0));
    Some(Seen { camera: kind == "camera", tween, span })
}

impl Panel for MotionPanel {
    fn id(&self) -> &str {
        "symbol-props"
    }
    fn title(&self) -> &str {
        "Symbol and motion"
    }
    fn icon(&self) -> &str {
        "tween"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let seen = self.store.try_borrow().ok().and_then(|st| seen(&st));
        let (pal, before, mut used) = (cx.pal.clone(), self.height, 0.0);
        let hub = self.hub.clone();
        themed_scroll(ui, &pal, "symbol-props-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let sk = Skin::new(&pal, cx.look);
                body(ui, sk, seen.as_ref(), &hub);
            });
            used = ui.min_rect().bottom() - top;
        });
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
    }
}

fn body(ui: &mut Ui, sk: Skin, seen: Option<&Seen>, hub: &Rc<Hub>) {
    let Some(seen) = seen else {
        return note(ui, sk, "Pick a frame with a drawing (or a camera key) on a vector layer, then make in-betweens: the drawing glides, grows, turns or fades from this key to the next one.");
    };
    let defer = |job: super::Job| hub.defer(job);
    match seen.tween {
        None if seen.camera => {
            note(ui, sk, "Glide the camera from this key to the next: pan, zoom and turn smoothly, with easing.");
            ui.add_space(8.0);
            if controls::button(ui, sk, "motion-make", "Make in-betweens", true, true).clicked() {
                defer(Box::new(|st, hub| {
                    anywhere::make_tween(st, hub, None, None, TweenKind::Classic);
                }));
            }
        }
        None => {
            note(ui, sk, "Make the drawing glide, grow, turn or fade from this key to the next one. Frameling draws every frame in between.");
            ui.add_space(8.0);
            if controls::button(ui, sk, "motion-make", "Make in-betweens", true, true).clicked() {
                defer(Box::new(|st, hub| anywhere::make_tween_asking(st, hub, None, None)));
            }
            ui.add_space(4.0);
            if controls::button(ui, sk, "motion-morph", "Morph between shapes", true, true).clicked() {
                defer(Box::new(|st, hub| {
                    anywhere::make_tween(st, hub, None, None, TweenKind::Shape);
                }));
            }
        }
        Some(morph) => {
            if !seen.camera {
                if let Some(i) = controls::choice(ui, sk, "motion-kind", "How it changes", &["Move", "Morph"], usize::from(morph), true) {
                    defer(Box::new(move |st, hub| anywhere::set_kind(st, hub, i == 1)));
                }
                ui.add_space(controls::FIELD_GAP);
                note(ui, sk, if morph { "The outlines and colours melt from one drawing into the next (a shape tween)." } else { "Symbols glide, turn, resize and fade as whole pieces (a classic tween)." });
                ui.add_space(4.0);
            }
            match seen.span {
                Some((a, b)) => note(ui, sk, &format!("From frame {} to frame {}.", fl_geom::js::num_to_string(a), fl_geom::js::num_to_string(b))),
                None => note(ui, sk, "The next key doesn't start straight after this one, so nothing moves. Drag them together in the timeline."),
            }
        }
    }
}

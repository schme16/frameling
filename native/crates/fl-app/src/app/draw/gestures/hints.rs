//! The Shape hints tool (`src/symbols/hints.ts`): lettered markers on a morph's first key, and their twins on its last key. Click an outline
//! on the first key to add one (a, b, c...), drag a marker to move it, Alt+click to take it away. The markers show whenever the playhead is
//! on either key of the morph, with any tool.

use super::ui::ToWin;
use crate::app::draw::{Cx, Draw};
use eframe::egui::{self, Color32, Stroke};
use fl_doc::jv::{f, s, s_or_empty};
use fl_doc::shape_tween::{hint_letter, snap_hint, P};
use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::symbol_ops::{add_shape_hint, hint_target, move_shape_hint, remove_shape_hint, HintEnd};
use fl_pen::stream::ToolPointer;

const RADIUS: f64 = 9.0;

struct Drag {
    id: String,
    end: HintEnd,
    key: String,
}

#[derive(Default)]
pub struct Hints {
    drag: Option<Drag>,
    count: u64,
}

impl Hints {
    pub fn pressed(&self) -> bool {
        self.drag.is_some()
    }
}

/// A marker: its place in the morph's list, its id and where it shows (snapped to the outline).
pub struct Marker {
    pub id: String,
    pub index: usize,
    pub x: f64,
    pub y: f64,
}

/// The markers on the key at the playhead, and which end that is; none away from the keys (in between, the drawing is a blend).
pub fn hint_markers(store: &Store) -> Option<(HintEnd, Vec<Marker>)> {
    let t = hint_target(store)?;
    let ui = store.ui();
    if ui.frame != if t.end == HintEnd::From { t.cel_start } else { t.next_start } {
        return None;
    }
    let did = if t.end == HintEnd::From { &t.cel_drawing } else { &t.next_drawing };
    let d = fl_format::packed::drawing(store.doc(), did.as_str()).filter(|d| s(d, "kind") == Some("vector"))?;
    let d = &*d;
    let markers = t
        .hints
        .iter()
        .enumerate()
        .map(|(index, h)| {
            let at = h.get(t.end.key()).cloned().unwrap_or_default();
            let p = snap_hint(d, P { x: f(&at, "x"), y: f(&at, "y") });
            Marker { id: s_or_empty(h, "id").to_string(), index, x: p.x, y: p.y }
        })
        .collect();
    Some((t.end, markers))
}

fn marker_at(store: &Store, x: f64, y: f64, zoom: f64) -> Option<(String, usize)> {
    let (_, markers) = hint_markers(store)?;
    let r = (RADIUS + 3.0) / zoom;
    let (mut best, mut bd) = (None, r * r);
    for k in &markers {
        let d = (k.x - x).powi(2) + (k.y - y).powi(2);
        if d <= bd {
            bd = d;
            best = Some((k.id.clone(), k.index));
        }
    }
    best
}

impl Draw {
    pub(super) fn hints_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(t) = hint_target(cx.store) else {
            return self.hints.push("Shape hints go on a morph. Put the playhead on its first or last key.".into());
        };
        if cx.store.ui().frame != if t.end == HintEnd::From { t.cel_start } else { t.next_start } {
            // In the middle of the morph: hop to its first key, where hints go.
            cx.store.set_ui(UiPatch { frame: Some(t.cel_start), ..Default::default() });
            return self.hints.push("Hints go on the keys. This is the first key of the morph: click its outline to add one.".into());
        }
        self.gest.hints.count += 1;
        let hit = marker_at(cx.store, e.x, e.y, cx.zoom);
        if let (Some((id, _)), true) = (&hit, e.alt) {
            if let Err(why) = remove_shape_hint(cx.store, id) {
                self.says.push(why);
            }
            return;
        }
        if let Some((id, _)) = hit {
            let key = format!("hint-{id}-{}", self.gest.hints.count);
            self.gest.hints.drag = Some(Drag { id, end: t.end, key });
            return;
        }
        if t.end == HintEnd::To {
            return self.hints.push("Add hints on the first key of the morph, then drag their twins here.".into());
        }
        match add_shape_hint(cx.store, (e.x, e.y)) {
            Err(why) => self.says.push(why),
            // Keep dragging the new one, so a press-and-drag places it exactly.
            Ok(id) => {
                let key = format!("hint-{id}-{}", self.gest.hints.count);
                self.gest.hints.drag = Some(Drag { id, end: HintEnd::From, key });
            }
        }
        self.live_changed = true;
    }

    pub(super) fn hints_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(d) = self.gest.hints.drag.as_ref() else { return };
        let (id, end, key) = (d.id.clone(), d.end, d.key.clone());
        if let Err(why) = move_shape_hint(cx.store, &id, end, (e.x, e.y), Some(&key)) {
            self.says.push(why);
        }
        self.live_changed = true;
    }

    pub(super) fn hints_cancel(&mut self) {
        self.gest.hints.drag = None;
        self.live_changed = true;
    }

    /// The lettered markers: gold on the first key, mint on the last, so you can tell which end you are looking at.
    pub(super) fn hints_paint(&self, painter: &egui::Painter, to: ToWin, zoom: f64, store: &Store) {
        let _ = zoom;
        if store.ui().playing {
            return;
        }
        let Some((end, markers)) = hint_markers(store) else { return };
        let fill = if end == HintEnd::From { Color32::from_rgb(0xff, 0xc9, 0x4a) } else { Color32::from_rgb(0x4f, 0xd1, 0xa5) };
        let ink = Color32::from_rgb(0x1d, 0x1b, 0x26);
        for k in &markers {
            let c = to((k.x, k.y));
            painter.circle(c, RADIUS as f32, fill, Stroke::new(1.5, ink));
            painter.text(c, egui::Align2::CENTER_CENTER, hint_letter(k.index).to_string(), egui::FontId::proportional(11.0), ink);
        }
    }
}

//! The Zoom tool (`src/tools/view-tools.ts`): click to zoom in, Alt+click to zoom out, drag a box to zoom to it. The page itself belongs
//! to the canvas, so the tool leaves what it wants as a `ViewAct` and the host carries it out between frames.

use super::ui::ToWin;
use crate::app::draw::{Cx, Draw};
use eframe::egui::{self, Color32, Stroke};
use fl_pen::stream::ToolPointer;

/// How far (screen pixels) a drag must go before it's a box rather than a click.
const DRAG_PX: f64 = 5.0;

/// What the zoom tool asks the canvas to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ViewAct {
    /// Zoom in (1) or out (-1) one step, about a point of the page.
    Step { dir: i32, x: f64, y: f64 },
    /// Zoom to fit a box of the page.
    Box { x: f64, y: f64, w: f64, h: f64 },
}

#[derive(Default)]
pub struct Zoom {
    start: Option<(f64, f64)>,
    cur: (f64, f64),
    alt: bool,
}

impl Zoom {
    pub fn pressed(&self) -> bool {
        self.start.is_some()
    }
}

impl Draw {
    pub(super) fn zoom_down(&mut self, e: &ToolPointer) {
        self.gest.zoom = Zoom { start: Some((e.x, e.y)), cur: (e.x, e.y), alt: e.alt };
    }

    pub(super) fn zoom_move(&mut self, e: &ToolPointer) {
        self.gest.zoom.cur = (e.x, e.y);
    }

    pub(super) fn zoom_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(a) = self.gest.zoom.start.take() else { return };
        let alt = self.gest.zoom.alt;
        let b = (e.x, e.y);
        if (b.0 - a.0).hypot(b.1 - a.1) * cx.zoom >= DRAG_PX && !alt {
            self.view_acts.push(ViewAct::Box { x: a.0.min(b.0), y: a.1.min(b.1), w: (b.0 - a.0).abs(), h: (b.1 - a.1).abs() });
        } else {
            self.view_acts.push(ViewAct::Step { dir: if alt || e.alt { -1 } else { 1 }, x: b.0, y: b.1 });
        }
    }

    pub(super) fn zoom_cancel(&mut self) {
        self.gest.zoom.start = None;
    }

    pub(super) fn zoom_paint(&self, painter: &egui::Painter, to: ToWin) {
        let z = &self.gest.zoom;
        let Some(a) = z.start else { return };
        let r = egui::Rect::from_two_pos(to(a), to(z.cur));
        painter.rect_stroke(r, 0.0, Stroke::new(3.0, Color32::from_white_alpha(204)), egui::StrokeKind::Middle);
        painter.extend(egui::Shape::dashed_line(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()], Stroke::new(1.0, Color32::from_black_alpha(217)), 5.0, 4.0));
    }
}

//! What the audience dares do to how the screen looks (`src/dares/catalogue.ts`'s view dares): flip, turn, zoom in, shake, go greyscale. Each is
//! remembered, so putting it back gives the page exactly as it was, however the dare ended.

use super::core::ViewOp;
use crate::app::canvas::ctl::{DocSize, ViewCtl};
use crate::app::canvas::turn::{Turn, NO_TURN, flipped};
use crate::app::canvas::view::View;
use crate::app::canvas::CanvasView;
use fl_doc::store::Store;

#[derive(Default)]
pub struct Mem {
    saved_turn: Option<Turn>,
    saved_view: Option<(View, bool)>,
    shake: (f64, f64),
    zoomed: bool,
}

/// Does one thing to the view.
pub fn apply(canvas: &mut CanvasView, store: &mut Store, mem: &mut Mem, op: &ViewOp) {
    match op {
        ViewOp::Save => {
            if mem.saved_turn.is_none() {
                mem.saved_turn = Some(canvas.turn);
            }
        }
        ViewOp::Flip => {
            let t = flipped(&canvas.turn);
            canvas.dare_turn(store, t);
        }
        ViewOp::Turn(by) => {
            let base = mem.saved_turn.unwrap_or(NO_TURN);
            canvas.dare_turn(store, Turn { angle: base.angle + by, flip: base.flip });
        }
        ViewOp::Zoom => {
            let mut saved = None;
            canvas.dare_view(store, |ctl: &mut ViewCtl, doc: &DocSize| {
                saved = Some((ctl.view, ctl.is_auto_fit()));
                let target = ctl.view.zoom * 3.0;
                ctl.zoom_to(target, None, doc);
            });
            if mem.saved_view.is_none() {
                mem.saved_view = saved;
            }
            mem.zoomed = true;
        }
        ViewOp::Shake(now) => {
            // A small tremble about where the page is: the offset is added up, so it can be taken out again.
            let t = now / 1000.0;
            let target = ((t * 37.0).sin() * 4.0, (t * 29.0).cos() * 4.0);
            let (dx, dy) = (target.0 - mem.shake.0, target.1 - mem.shake.1);
            mem.shake = target;
            canvas.dare_view(store, |ctl, doc| {
                ctl.pan_by(dx, dy, doc);
            });
        }
        ViewOp::Grey(on) => canvas.dare_grey(*on),
        ViewOp::Restore => {
            canvas.dare_grey(false);
            if let Some(t) = mem.saved_turn.take() {
                canvas.dare_turn(store, t);
            }
            let (sx, sy) = std::mem::take(&mut mem.shake);
            let saved = mem.saved_view.take();
            if sx != 0.0 || sy != 0.0 || saved.is_some() {
                canvas.dare_view(store, |ctl, doc| match saved {
                    Some((v, auto)) => {
                        if auto {
                            ctl.fit(true, doc);
                        } else {
                            ctl.set_view(v, true, doc);
                        }
                    }
                    None => {
                        ctl.pan_by(-sx, -sy, doc);
                    }
                });
            }
            mem.zoomed = false;
        }
    }
}

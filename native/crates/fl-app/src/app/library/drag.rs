//! Dragging a symbol from the Library onto the canvas (`LibraryPanel.tsx` sets the drag, `EditBar.tsx` takes the drop). A row carries a
//! [`SymbolDrag`] while it is held; the window draws a small picture of the symbol at the pointer, outlines the canvas when it is over
//! it, and on letting go places the symbol at that point, as one undo step, the same way the row's plus button does.

use crate::app::canvas::CanvasView;
use crate::app::draw::clip::ToolCmd;
use crate::app::edit::cmds::EditCmd;
use crate::app::edit::commands::Queue;
use crate::app::shell::theme::Palette;
use egui::{Color32, Context, DragAndDrop, Id, LayerId, Order, Pos2, Rect, Stroke, TextureId};

/// What a row carries while it is dragged.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolDrag {
    pub id: String,
    pub name: String,
    pub tex: Option<TextureId>,
}

/// A row was picked up.
pub fn start(ctx: &Context, drag: SymbolDrag) {
    DragAndDrop::set_payload(ctx, drag);
}

/// Where on the canvas a drop at the window position `p` lands: `Some` only when it is inside the canvas's area.
pub fn drop_point(canvas_rect: Option<Rect>, p: Option<Pos2>) -> Option<Pos2> {
    let (r, p) = canvas_rect.zip(p)?;
    r.contains(p).then_some(p)
}

/// Once a frame, after the dock: the picture at the pointer, the outline over the canvas, and the drop itself.
pub fn frame(ctx: &Context, canvas_rect: Option<Rect>, canvas: &CanvasView, pal: &Palette, cmds: &Queue) {
    let Some(drag) = DragAndDrop::payload::<SymbolDrag>(ctx) else { return };
    // Escape puts it back.
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        DragAndDrop::clear_payload(ctx);
        return;
    }
    let pointer = ctx.pointer_latest_pos();
    let over = drop_point(canvas_rect, pointer);
    if ctx.input(|i| i.pointer.any_released()) {
        DragAndDrop::clear_payload(ctx);
        if let (Some(p), Some(r)) = (over, canvas_rect) {
            let at = canvas.window_to_doc(p, r);
            cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::PlaceSymbol { id: drag.id.clone(), at: Some(at) }));
            ctx.request_repaint();
        }
        return;
    }
    ctx.set_cursor_icon(if over.is_some() { egui::CursorIcon::Copy } else { egui::CursorIcon::Grabbing });
    // The outline Electron shows (a dashed grape line, 6 px in) while the drop would land.
    if let (Some(r), Some(_)) = (canvas_rect, over) {
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("symbol-drop-outline"))).with_clip_rect(r);
        let inner = r.shrink(6.0);
        let path = [inner.left_top(), inner.right_top(), inner.right_bottom(), inner.left_bottom(), inner.left_top()];
        for s in egui::Shape::dashed_line(&path, Stroke::new(3.0, pal.grape), 10.0, 6.0) {
            painter.add(s);
        }
    }
    if let Some(p) = pointer {
        ghost(ctx, &drag, p, pal);
    }
    ctx.request_repaint();
}

/// The symbol's picture and name, a little way from the pointer so the place it lands stays in view.
fn ghost(ctx: &Context, drag: &SymbolDrag, p: Pos2, pal: &Palette) {
    egui::Area::new(Id::unique("symbol-drag-ghost")).order(Order::Tooltip).fixed_pos(p + egui::vec2(14.0, 14.0)).interactable(false).show(ctx, |ui| {
        egui::Frame::NONE.fill(pal.raised.gamma_multiply(0.92)).stroke(Stroke::new(1.0, pal.grape)).corner_radius(8.0).inner_margin(egui::Margin::same(5)).show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(t) = drag.tex {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 5.0, pal.bg);
                    ui.painter().image(t, r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                }
                ui.label(egui::RichText::new(&drag.name).color(pal.text));
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, Rect};

    #[test]
    fn a_drop_lands_only_inside_the_canvas() {
        let r = Rect::from_min_max(pos2(100.0, 50.0), pos2(500.0, 400.0));
        assert_eq!(drop_point(Some(r), Some(pos2(120.0, 60.0))), Some(pos2(120.0, 60.0)));
        assert_eq!(drop_point(Some(r), Some(pos2(20.0, 60.0))), None, "over the panel");
        assert_eq!(drop_point(Some(r), Some(pos2(120.0, 450.0))), None, "over the timeline");
        assert_eq!(drop_point(None, Some(pos2(120.0, 60.0))), None, "no canvas");
        assert_eq!(drop_point(Some(r), None), None);
    }
}

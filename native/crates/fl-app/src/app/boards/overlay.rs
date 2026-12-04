//! What the boards draw over the page: every board's name above its top-left corner (the open one in the accent), and, with the
//! Artboard tool, a box round every board, handles on the open one, and what a drag will make with its size.

use fl_doc::boards::{active_artboard, active_id, boxes, has_artboards};
use fl_doc::jv::{f, has, s_or_empty};
use fl_doc::store::Store;

use super::Boards;
use crate::app::shell::theme::{font, Palette};

/// Paints the boards' marks. `to_win` takes a point in the open board's own space to the window.
pub fn paint(b: &Boards, painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> egui::Pos2, zoom: f64, pal: &Palette, look: crate::app::shell::theme::Look, store: &Store) {
    let doc = store.doc();
    if !fl_doc::jv::list(doc, "editing").is_empty() {
        return;
    }
    let tool = store.ui().tool == "artboard";
    if !has_artboards(doc) && !tool {
        return;
    }
    let act = active_artboard(doc);
    let (ax, ay) = (f(&act, "x"), f(&act, "y"));
    let open = active_id(doc);
    let toned = |c: egui::Color32| c;
    // Names, in a colour that reads on the pasteboard.
    if has_artboards(doc) {
        for board in fl_doc::boards::artboards_of(doc).iter() {
            let id = s_or_empty(board, "id");
            let name = if has(board, "variationOf") { format!("{} (variation)", s_or_empty(board, "name")) } else { s_or_empty(board, "name").to_string() };
            let p0 = to_win((f(board, "x") - ax, f(board, "y") - ay));
            let g = painter.layout_no_wrap(name, font(look, 600, 12.0), toned(if id == open { if pal.mode == crate::app::shell::theme::Mode::Dark { pal.chosen_bg } else { pal.sunny_deep } } else { pal.muted }));
            painter.galley(egui::pos2(p0.x, p0.y - 4.0 - g.size().y), g, egui::Color32::PLACEHOLDER);
        }
    }
    if !tool {
        return;
    }
    let t = b.tool.borrow();
    let px = 1.0 / zoom.max(1e-6);
    let accent = if pal.mode == crate::app::shell::theme::Mode::Dark { pal.chosen_bg } else { pal.sunny_deep };
    let local = |x: f64, y: f64, w: f64, h: f64| egui::Rect::from_min_max(to_win((x - ax, y - ay)), to_win((x - ax + w, y - ay + h)));
    for bx in boxes(doc) {
        let r = local(bx.x, bx.y, bx.w, bx.h);
        let is_open = bx.id == open;
        let hover = t.hover.as_ref().is_some_and(|(id, _)| *id == bx.id);
        let col = if is_open || hover { accent } else { egui::Color32::from_rgba_unmultiplied(128, 128, 128, 204) };
        let stroke = egui::Stroke::new(if is_open { 2.0 } else { 1.0 }, col);
        if is_open {
            painter.rect_stroke(r, 0.0, stroke, egui::StrokeKind::Middle);
        } else {
            painter.extend(egui::Shape::dashed_line(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()], stroke, 4.0, 3.0));
        }
    }
    // Handles on the open artboard.
    if let Some(ob) = boxes(doc).into_iter().find(|x| x.id == open) {
        let r = local(ob.x, ob.y, ob.w, ob.h);
        let (cx, cy) = (r.center().x, r.center().y);
        for (px_, py_) in [(r.left(), r.top()), (cx, r.top()), (r.right(), r.top()), (r.right(), cy), (r.right(), r.bottom()), (cx, r.bottom()), (r.left(), r.bottom()), (r.left(), cy)] {
            let hr = egui::Rect::from_center_size(egui::pos2(px_, py_), egui::vec2(7.0, 7.0));
            painter.rect_filled(hr, 0.0, egui::Color32::WHITE);
            painter.rect_stroke(hr, 0.0, egui::Stroke::new(1.5, accent), egui::StrokeKind::Middle);
        }
    }
    // What a drag will make, and the lines that just snapped.
    if let Some(g) = t.ghost() {
        let r = local(g.x, g.y, g.w, g.h);
        painter.extend(egui::Shape::dashed_line(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()], egui::Stroke::new(2.0, accent), 6.0, 4.0));
        let text = painter.layout_no_wrap(format!("{} x {}", g.w.round(), g.h.round()), font(look, 600, 12.0), accent);
        painter.galley(egui::pos2(r.left(), r.bottom() + 4.0), text, egui::Color32::PLACEHOLDER);
    }
    for l in &t.lines {
        let (a, c) = match l.axis {
            crate::app::snap::Axis::X => (to_win((l.at - ax, -1.0e6)), to_win((l.at - ax, 1.0e6))),
            crate::app::snap::Axis::Y => (to_win((-1.0e6, l.at - ay)), to_win((1.0e6, l.at - ay))),
        };
        painter.line_segment([a, c], egui::Stroke::new(1.0, pal.rose));
    }
    let _ = px;
}

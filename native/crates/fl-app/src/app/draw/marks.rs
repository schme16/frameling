//! What the tools draw over the page that is not the drawing (`overlay` of each tool in `src/tools/`): the box and handles on the
//! selection, the marquee and the lasso, the snap lines, the ring where the brush will land and the bucket's little pop. Drawn with
//! egui straight over the canvas, never part of the picture, so none of it is exported or followed by a second window.

use super::select::SelectionFrame;
use super::Draw;
use crate::app::snap::Axis;
use eframe::egui::{self, Color32, Pos2, Shape, Stroke};
use fl_doc::store::Store;

/// The colours the overlays use, from the theme.
#[derive(Clone, Copy)]
pub struct Inks {
    /// The selection's ink (`--grape`).
    pub ink: Color32,
    /// The colour of snap lines.
    pub snap: Color32,
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0) as u8)
}

fn poly(painter: &egui::Painter, pts: &[Pos2], closed: bool, stroke: Stroke) {
    if pts.len() < 2 {
        return;
    }
    painter.add(if closed { Shape::closed_line(pts.to_vec(), stroke) } else { Shape::line(pts.to_vec(), stroke) });
}

/// A little pencil with its tip at `tip` and the rest reaching up and right, outlined dark and light so it reads on any colour and in
/// both themes. The pointer's hot spot is the tip.
pub fn paint_pencil(painter: &egui::Painter, tip: Pos2) {
    let d = egui::vec2(1.0, -1.0).normalized();
    let n = egui::vec2(1.0, 1.0).normalized();
    let at = |t: f32, w: f32| tip + d * t + n * w;
    let (cone, body_end, cap_end) = (7.0, 23.0, 27.0);
    let half = 3.5;
    let quad = |a: f32, b: f32| vec![at(a, -half), at(b, -half), at(b, half), at(a, half)];
    let outline = Stroke::new(3.0, Color32::from_white_alpha(230));
    let line = Stroke::new(1.0, Color32::from_black_alpha(230));
    let parts: [(Vec<Pos2>, Color32); 4] = [
        (vec![tip, at(cone, -half), at(cone, half)], Color32::from_rgb(0x3a, 0x30, 0x40)),
        (quad(cone, body_end), Color32::from_rgb(0xff, 0xc9, 0x4a)),
        (quad(body_end, body_end + 1.5), Color32::from_rgb(0xb8, 0xb8, 0xc8)),
        (quad(body_end + 1.5, cap_end), Color32::from_rgb(0xff, 0x8f, 0xa8)),
    ];
    // The light halo first, over the whole pencil, then the parts, then the dark line.
    let whole = vec![tip, at(cone, -half), at(cap_end, -half), at(cap_end, half), at(cone, half)];
    painter.add(Shape::closed_line(whole.clone(), outline));
    for (pts, fill) in &parts {
        painter.add(Shape::convex_polygon(pts.clone(), *fill, Stroke::NONE));
    }
    painter.add(Shape::closed_line(whole, line));
    painter.line_segment([at(cone, -half), at(cone, half)], line);
}

fn dashed(painter: &egui::Painter, pts: &[Pos2], closed: bool, stroke: Stroke, dash: f32, gap: f32) {
    let mut all = pts.to_vec();
    if closed && !pts.is_empty() {
        all.push(pts[0]);
    }
    painter.extend(Shape::dashed_line(&all, stroke, dash, gap));
}

fn ring_points(c: Pos2, r: f32) -> Vec<Pos2> {
    (0..48).map(|i| c + egui::vec2((i as f32 / 48.0 * std::f32::consts::TAU).cos(), (i as f32 / 48.0 * std::f32::consts::TAU).sin()) * r).collect()
}

/// The slices of the shown pixel layers, drawn whatever tool is in hand (the Slices view option can hide them), and the one being dragged
/// (`registerDecoration` in `src/pixel/slices/tool.ts`).
fn paint_slices(painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> Pos2, zoom: f64, draw: &Draw, store: &Store) {
    use super::pixel::slices::{slice_layer, slice_layers, SliceDrag};
    use fl_doc::pixel_slices::{slice_at, slice_color, slices_of, Slice};
    let doc = store.doc();
    let frame = store.ui().frame;
    let picked = draw.slice.picked_id();
    let layers = fl_doc::jv::list(doc, "layers");
    let ps_of = |l: &serde_json::Value| fl_doc::jv::f_or(l, "pixelSize", 1.0).max(1.0);
    let dragged = match &draw.slice.drag {
        Some(SliceDrag::Edit { id, .. }) => Some(id.as_str()),
        _ => None,
    };
    for li in slice_layers(doc) {
        let ps = ps_of(&layers[li]);
        for sl in slices_of(&layers[li]) {
            if dragged == Some(sl.id.as_str()) {
                continue;
            }
            let on = picked.as_deref() == Some(sl.id.as_str());
            draw_slice(painter, to_win, zoom, &slice_at(&sl, frame), ps, on, false);
        }
    }
    match &draw.slice.drag {
        Some(SliceDrag::Edit { layer_id, now, .. }) => {
            if let Some(l) = layers.iter().find(|l| fl_doc::jv::s(l, "id") == Some(layer_id.as_str())) {
                draw_slice(painter, to_win, zoom, now, ps_of(l), true, true);
            }
        }
        Some(SliceDrag::Make { from, to }) => {
            if let Some(li) = slice_layer(store) {
                let r = fl_doc::pixel_slices::rect_between(*from, *to);
                let tmp = Slice::made("new".into(), format!("{} x {}", r.w, r.h), r);
                draw_slice(painter, to_win, zoom, &tmp, ps_of(&layers[li]), true, true);
            }
        }
        None => {}
    }
    fn draw_slice(painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> Pos2, zoom: f64, s: &fl_doc::pixel_slices::Slice, ps: f64, on: bool, ghost: bool) {
        let _ = zoom;
        let hex = slice_color(&s.name, s.color.as_deref());
        let c = parse_hex(&hex).unwrap_or(Color32::from_rgb(0xff, 0x5d, 0x73));
        let a = if ghost { 0.7 } else { 1.0 };
        let r = s.g.r;
        let (p0, p1) = (to_win((r.x * ps, r.y * ps)), to_win(((r.x + r.w) * ps, (r.y + r.h) * ps)));
        let rect = egui::Rect::from_two_pos(p0, p1);
        painter.rect_filled(rect, 0.0, with_alpha(c, 0.13 * a));
        painter.rect_stroke(rect, 0.0, Stroke::new(if on { 3.0 } else { 2.0 }, Color32::from_black_alpha((140.0 * a) as u8)), egui::StrokeKind::Middle);
        painter.rect_stroke(rect, 0.0, Stroke::new(if on { 1.6 } else { 1.0 }, with_alpha(c, a)), egui::StrokeKind::Middle);
        if let Some(m) = s.g.center {
            let lines = [(m.x, r.y, m.x, r.y + r.h), (m.x + m.w, r.y, m.x + m.w, r.y + r.h), (r.x, m.y, r.x + r.w, m.y), (r.x, m.y + m.h, r.x + r.w, m.y + m.h)];
            for (x0, y0, x1, y1) in lines {
                let pts = [to_win((x0 * ps, y0 * ps)), to_win((x1 * ps, y1 * ps))];
                dashed(painter, &pts, false, Stroke::new(3.0, Color32::from_black_alpha(128)), 5.0, 4.0);
                dashed(painter, &pts, false, Stroke::new(1.2, c), 5.0, 4.0);
            }
        }
        if let Some((px, py)) = s.g.pivot {
            let at = to_win((px * ps, py * ps));
            let k = 6.0;
            for (w, col) in [(3.0, Color32::from_black_alpha(153)), (1.4, c)] {
                let st = Stroke::new(w, col);
                painter.circle_stroke(at, k, st);
                painter.line_segment([at - egui::vec2(k * 1.7, 0.0), at + egui::vec2(k * 1.7, 0.0)], st);
                painter.line_segment([at - egui::vec2(0.0, k * 1.7), at + egui::vec2(0.0, k * 1.7)], st);
            }
        }
        // The name, in a small tag above the rectangle (below it at the top edge).
        let galley = painter.layout_no_wrap(s.name.clone(), egui::FontId::proportional(11.0), Color32::from_rgb(0x10, 0x13, 0x1a));
        let (tw, th) = (galley.size().x + 8.0, galley.size().y + 4.0);
        let top = if rect.top() - th - 4.0 < painter.clip_rect().top() { rect.bottom() } else { rect.top() - th - 4.0 };
        let tag = egui::Rect::from_min_size(Pos2::new(rect.left(), top), egui::vec2(tw, th));
        painter.rect_filled(tag, 0.0, c);
        painter.galley(Pos2::new(tag.left() + 4.0, tag.top() + 2.0), galley, Color32::PLACEHOLDER);
    }
}

/// Draws the tools' overlays. `to_win` is the canvas's document to window map; `rect` the canvas.
pub fn paint(painter: &egui::Painter, rect: egui::Rect, to_win: &dyn Fn((f64, f64)) -> Pos2, zoom: f64, inks: Inks, draw: &mut Draw, store: &Store, tool: &str) {
    let white = |a: f32| Color32::from_white_alpha((a * 255.0) as u8);
    let px = 1.0f32;
    if tool == "text" {
        super::text::paint(painter, to_win, inks.ink, draw, store);
        super::pixel_text::paint(painter, to_win, inks.ink, draw, store);
    }
    draw.tile_marks(painter, to_win, zoom, store, tool);
    if draw.px.opts.show_slices {
        paint_slices(painter, to_win, zoom, draw, store);
    }
    let mut own_cursor = false;
    draw.hide_pointer = false;
    draw.gest_paint(painter, to_win, zoom, store, inks.ink, tool);
    if tool == "transform" {
        draw.xf_paint(painter, to_win, zoom, store, inks.ink);
    }
    draw.many_paint(painter, to_win, zoom, store, inks.ink, tool);
    // The snap lines that just lit up.
    for l in &draw.snap_show.lines {
        let (a, b) = match l.axis {
            Axis::X => (to_win((l.at, 0.0)), to_win((l.at, 1.0))),
            Axis::Y => (to_win((0.0, l.at)), to_win((1.0, l.at))),
        };
        let (a, b) = match l.axis {
            Axis::X => (Pos2::new(a.x, rect.min.y), Pos2::new(a.x, rect.max.y)),
            Axis::Y => (Pos2::new(rect.min.x, a.y), Pos2::new(rect.max.x, b.y)),
        };
        painter.line_segment([a, b], Stroke::new(1.0, inks.snap));
    }
    if let Some(m) = draw.snap_show.mark {
        let c = to_win(m);
        painter.circle_stroke(c, 6.0, Stroke::new(1.5, inks.snap));
    }
    // The mirror lines, over the page, for the tools that copy across them (`drawVectorMirrorLines`).
    if matches!(tool, "brush" | "pencil" | "pen" | "rect" | "ellipse" | "line" | "polygon" | "star" | "eraser") {
        if let Some(m) = draw.mirror.active(store) {
            let n = |k: &str| store.doc().get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let (w, h) = (n("width"), n("height"));
            let line = |a: (f64, f64), b: (f64, f64)| {
                let pts = [to_win(a), to_win(b)];
                dashed(painter, &pts, false, Stroke::new(3.0 * px, white(0.7)), 6.0, 4.0);
                dashed(painter, &pts, false, Stroke::new(1.5 * px, with_alpha(inks.ink, 0.95)), 6.0, 4.0);
            };
            if matches!(m.mode, super::mirror::Mode::Across | super::mirror::Mode::Both) {
                line((m.ax, 0.0), (m.ax, h));
            }
            if matches!(m.mode, super::mirror::Mode::Down | super::mirror::Mode::Both) {
                line((0.0, m.ay), (w, m.ay));
            }
        }
    }
    // On a pixel layer the mirror lines stand in art pixels.
    if matches!(tool, "pencil" | "eraser" | "shade" | "dither" | "spray" | "line" | "rect" | "ellipse" | "brush" | "pixel-brush" | "clone-stamp") {
        if let Some((ax, ay, w, h)) = draw.pixel_mirror_lines(store) {
            let line = |a: (f64, f64), b: (f64, f64)| {
                let pts = [to_win(a), to_win(b)];
                dashed(painter, &pts, false, Stroke::new(3.0 * px, white(0.7)), 6.0, 4.0);
                dashed(painter, &pts, false, Stroke::new(1.5 * px, with_alpha(inks.ink, 0.95)), 6.0, 4.0);
            };
            if let Some(x) = ax {
                line((x, 0.0), (x, h));
            }
            if let Some(y) = ay {
                line((0.0, y), (w, y));
            }
        }
    }
    // The clone stamp: a cross on the spot you chose and a ring where the next dab copies from.
    if tool == "clone-stamp" {
        if let Some(m) = draw.clone_marks(store) {
            let both = |f: &dyn Fn(Stroke)| {
                f(Stroke::new(3.0 * px, white(0.8)));
                f(Stroke::new(px, Color32::from_black_alpha(217)));
            };
            if let Some(src) = m.source {
                let c = to_win(src);
                let arm = (5.0f32).max(1.5 * m.pixel as f32 * zoom as f32);
                both(&|st| {
                    painter.line_segment([c - egui::vec2(arm, 0.0), c + egui::vec2(arm, 0.0)], st);
                    painter.line_segment([c - egui::vec2(0.0, arm), c + egui::vec2(0.0, arm)], st);
                });
            }
            if let Some(r) = m.ring {
                let c = to_win(r);
                let rad = ((m.radius * zoom) as f32).max(2.0);
                both(&|st| dashed(painter, &ring_points(c, rad), true, st, 4.0, 3.0));
            }
        }
    }
    // On a pixel layer the tool shows the pixels it would paint instead.
    if draw.hover.is_some() && !draw.busy() {
        if let Some(f) = draw.pixel_cursor(store, tool) {
            paint_footprint(painter, to_win, zoom, &f, white);
            own_cursor = true;
        }
    }
    // The drawing tools on a pixel layer hold a pencil in place of the system's crosshair (also mid-stroke). It follows the pointer
    // smoothly; the outlined pixels show where the paint will land.
    if draw.px.opts.pencil_cursor && matches!(tool, "pencil" | "shade" | "dither" | "line" | "rect" | "ellipse") && draw.pixel_cursor(store, tool).is_some() {
        if let Some(at) = draw.hover {
            paint_pencil(painter, to_win(at));
            draw.hide_pointer = true;
        }
    }
    // The ring where the brush would land.
    if draw.hover.is_some() && !draw.busy() && !own_cursor {
        if let Some(at) = draw.hover_spot().or(draw.hover) {
            let r = match tool {
                "brush" => Some(store.ui().brush.size / 2.0),
                "pencil" => Some(draw.settings.pencil_size / 2.0),
                "eraser" => Some(draw.reach(zoom, 1.0)),
                _ => None,
            };
            if let Some(r) = r {
                let r = (r * zoom).max(1.5) as f32;
                // Mirror drawing puts a ring at each reflection too.
                let spots = draw.mirror.active(store).map_or_else(|| vec![at], |m| m.spots(at.0, at.1));
                // The pencil's square and chisel tips show their own shape in place of the circle.
                let corners = |c: egui::Pos2| (tool == "pencil").then(|| super::pencil_tip_corners(draw.settings.pencil_tip, c.x as f64, c.y as f64, r as f64)).flatten();
                for at in spots {
                    let c = to_win(at);
                    if let Some(pts) = corners(c) {
                        let pts: Vec<egui::Pos2> = pts.iter().map(|p| egui::pos2(p[0] as f32, p[1] as f32)).collect();
                        painter.add(egui::Shape::closed_line(pts.clone(), Stroke::new(3.0 * px, white(0.75))));
                        painter.add(egui::Shape::closed_line(pts, Stroke::new(px, Color32::from_black_alpha(204))));
                        continue;
                    }
                    painter.circle_stroke(c, r, Stroke::new(3.0 * px, white(0.75)));
                    painter.circle_stroke(c, r, Stroke::new(px, Color32::from_black_alpha(204)));
                }
            }
        }
    }
    // The bucket's pop.
    if let Some(p) = &draw.pop {
        let t = (p.at.elapsed().as_secs_f32() / 0.42).min(1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let c = parse_hex(&p.color).unwrap_or(inks.ink);
        let at = to_win((p.x, p.y));
        painter.circle_stroke(at, 6.0 + 34.0 * ease, Stroke::new(3.0 * (1.0 - t) + 1.0, with_alpha(c, 1.0 - t)));
        painter.circle_filled(at, 5.0 * (1.0 - ease) + 1.0, with_alpha(c, 1.0 - t));
    }
    // The gradient being dragged: the line, the circle or the diamond it spreads over, and its two ends.
    if let Some((g, shape)) = draw.gradient_marks() {
        use fl_pixel::gradient::GradientShape;
        let (a, b) = (to_win(g.start), to_win(g.end));
        let line = |painter: &egui::Painter, stroke: Stroke| {
            match shape {
                GradientShape::Diamond => {
                    let (dx, dy) = (g.end.0 - g.start.0, g.end.1 - g.start.1);
                    let len = dx.hypot(dy);
                    let (ux, uy) = if len > 1e-9 { (dx / len, dy / len) } else { (1.0, 0.0) };
                    let reach = len.max(0.001);
                    let at = |p: f64, q: f64| to_win((g.start.0 + (ux * p - uy * q) * reach, g.start.1 + (uy * p + ux * q) * reach));
                    poly(painter, &[at(1.0, 0.0), at(0.0, 1.0), at(-1.0, 0.0), at(0.0, -1.0)], true, stroke);
                }
                GradientShape::Linear => {}
                _ => {
                    let r = (a - b).length();
                    painter.circle_stroke(a, r, stroke);
                }
            }
            painter.line_segment([a, b], stroke);
        };
        line(painter, Stroke::new(3.0, white(0.8)));
        line(painter, Stroke::new(1.25, inks.ink));
        for (p, on) in [(a, false), (b, true)] {
            painter.circle_filled(p, 5.0, if on { inks.ink } else { Color32::WHITE });
            painter.circle_stroke(p, 5.0, Stroke::new(1.5, inks.ink));
        }
    }
    // The pixel selection: its outline, the box or the lasso being made.
    if let Some(m) = draw.select_marks(store) {
        let ps = m.pixel_size;
        let ink = inks.ink;
        for (x0, y0, x1, y1) in &m.edges {
            let (a, b) = (to_win((x0 * ps, y0 * ps)), to_win((x1 * ps, y1 * ps)));
            painter.line_segment([a, b], Stroke::new(3.0, white(0.8)));
            painter.extend(Shape::dashed_line(&[a, b], Stroke::new(1.25, ink), 4.0, 3.0));
        }
        if let Some((x, y, w, h)) = m.marquee {
            let r = egui::Rect::from_two_pos(to_win((x, y)), to_win((x + w, y + h)));
            painter.rect_filled(r, 0.0, with_alpha(ink, 0.14));
            painter.rect_stroke(r, 0.0, Stroke::new(px, ink), egui::StrokeKind::Middle);
        }
        if let Some(l) = m.lasso {
            let mut w: Vec<Pos2> = l.pts.iter().map(|p| to_win(*p)).collect();
            if let Some(r) = &l.rubber {
                w.extend(r.iter().map(|p| to_win(*p)));
            }
            if w.len() >= 3 {
                painter.add(Shape::convex_polygon(w.clone(), with_alpha(ink, 0.12), Stroke::NONE));
            }
            poly(painter, &w, false, Stroke::new(2.5, white(0.8)));
            dashed(painter, &w, false, Stroke::new(1.25, ink), 5.0, 4.0);
            if l.rubber.is_some() {
                let c = to_win(l.pts[0]);
                painter.circle_filled(c, 4.0, Color32::WHITE);
                painter.circle_stroke(c, 4.0, Stroke::new(1.25, ink));
            }
            if let Some(c) = l.cling {
                // Where it has hold of an edge.
                let c = to_win(c);
                painter.circle_filled(c, 3.5, ink);
                painter.circle_stroke(c, 3.5, Stroke::new(1.5, Color32::WHITE));
            }
        }
    }
    if !matches!(tool, "select" | "select-lasso" | "select-polygon" | "select-magnetic") {
        return;
    }
    let o = draw.select_overlay(store, zoom);
    let ink = inks.ink;
    if let Some(m) = o.marquee {
        let r = egui::Rect::from_two_pos(to_win((m.x, m.y)), to_win((m.x + m.w, m.y + m.h)));
        painter.rect_filled(r, 0.0, with_alpha(ink, 0.14));
        painter.rect_stroke(r, 0.0, Stroke::new(px, ink), egui::StrokeKind::Middle);
    }
    if let Some(l) = o.lasso {
        let mut w: Vec<Pos2> = l.pts.iter().map(|p| to_win(*p)).collect();
        if let Some(r) = &l.rubber {
            w.extend(r.iter().map(|p| to_win(*p)));
        }
        if w.len() >= 3 {
            painter.add(Shape::convex_polygon(w.clone(), with_alpha(ink, 0.12), Stroke::NONE));
        }
        poly(painter, &w, true, Stroke::new(2.5, white(0.8)));
        dashed(painter, &w, true, Stroke::new(1.25, ink), 5.0, 4.0);
        if l.rubber.is_some() {
            // The first point: click it to close the lasso.
            let c = to_win(l.pts[0]);
            painter.circle_filled(c, 4.0, Color32::WHITE);
            painter.circle_stroke(c, 4.0, Stroke::new(1.25, ink));
        }
        if let Some(c) = l.cling {
            // Where it has hold of an edge.
            let c = to_win(c);
            painter.circle_filled(c, 3.5, ink);
            painter.circle_stroke(c, 3.5, Stroke::new(1.5, Color32::WHITE));
        }
    }
    // The selection tool's box is the Transform one while its handles are on.
    if draw.sel_xf_shown(store) {
        draw.xf_paint(painter, to_win, zoom, store, ink);
    } else if let Some(f) = o.frame {
        paint_frame(painter, to_win, &f, ink);
    }
}

/// The pixels a pixel tool would paint, outlined in white then black so they read on any artwork, with the colour lightly in them.
fn paint_footprint(painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> Pos2, zoom: f64, f: &super::pixel::cursor::Footprint, white: impl Fn(f32) -> Color32) {
    use super::pixel::cursor::Footprint;
    let (w, b) = (Stroke::new(3.0, white(0.75)), Stroke::new(1.0, Color32::from_black_alpha(204)));
    match f {
        Footprint::Cells { cells, size, fill } => {
            let fill = fill.as_deref().and_then(parse_hex).map(|c| with_alpha(c, 0.55));
            let rects: Vec<egui::Rect> = cells.iter().map(|(x, y)| egui::Rect::from_two_pos(to_win((*x, *y)), to_win((*x + size, *y + size)))).collect();
            if let Some(c) = fill {
                for r in &rects {
                    painter.rect_filled(*r, 0.0, c);
                }
            }
            // A very big footprint is one outline round the box it fits, as a rect for each pixel is too many to draw.
            if rects.len() > 900 {
                let bx = rects.iter().fold(rects[0], |a, r| a.union(*r));
                painter.rect_stroke(bx, 0.0, w, egui::StrokeKind::Middle);
                painter.rect_stroke(bx, 0.0, b, egui::StrokeKind::Middle);
                return;
            }
            for st in [w, b] {
                for r in &rects {
                    painter.rect_stroke(*r, 0.0, st, egui::StrokeKind::Middle);
                }
            }
        }
        Footprint::Outline { at, rx, ry, angle, square } => {
            let n = if *square { 4 } else { 48 };
            let (sa, ca) = angle.sin_cos();
            let pts: Vec<Pos2> = (0..n)
                .map(|i| {
                    let (lx, ly) = if *square {
                        [(-rx, -ry), (*rx, -ry), (*rx, *ry), (-rx, *ry)][i]
                    } else {
                        let t = i as f64 / n as f64 * std::f64::consts::TAU;
                        (rx * t.cos(), ry * t.sin())
                    };
                    to_win((at.0 + lx * ca - ly * sa, at.1 + lx * sa + ly * ca))
                })
                .collect();
            let _ = zoom;
            poly(painter, &pts, true, w);
            poly(painter, &pts, true, b);
        }
    }
}

fn paint_frame(painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> Pos2, f: &SelectionFrame, ink: Color32) {
    let q = |c: &[(f64, f64); 4]| -> Vec<Pos2> { c.iter().map(|p| to_win(*p)).collect() };
    // Each selected shape gets a thin outline of its own box, so you can see what's in.
    for b in &f.each {
        poly(painter, &q(b), true, Stroke::new(1.0, with_alpha(ink, 0.5)));
    }
    // The points picked on their own, as little squares.
    for p in &f.points {
        let r = egui::Rect::from_center_size(to_win(*p), egui::vec2(7.0, 7.0));
        painter.rect_filled(r, 0.0, ink);
        painter.rect_stroke(r, 0.0, Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Middle);
    }
    // The box round the lot, in white then ink so it reads on any artwork.
    let box_pts = q(&f.corners);
    poly(painter, &box_pts, true, Stroke::new(3.0, Color32::from_white_alpha(204)));
    poly(painter, &box_pts, true, Stroke::new(1.25, ink));
    // Handles: four corners and the round one on a stem.
    let (top, rot) = (to_win(f.stem.0), to_win(f.stem.1));
    painter.line_segment([top, rot], Stroke::new(1.25, ink));
    for h in &f.handles {
        let r = egui::Rect::from_center_size(to_win(*h), egui::vec2(8.0, 8.0));
        painter.rect_filled(r, 0.0, Color32::WHITE);
        painter.rect_stroke(r, 0.0, Stroke::new(1.5, ink), egui::StrokeKind::Middle);
    }
    painter.circle_filled(rot, 5.0, Color32::WHITE);
    painter.circle_stroke(rot, 5.0, Stroke::new(1.25, ink));
}

fn parse_hex(c: &str) -> Option<Color32> {
    let h = c.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

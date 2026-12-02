//! Toasts (`ToastView.tsx`, `.ui-toast`): a card at the bottom of the window with a coloured edge, an icon, the words, one or two
//! buttons and a small close. They go on their own (a few seconds, longer with a button), wait while the pointer is on them,
//! and stack newest at the bottom.

use egui::{Area, Color32, Context, CursorIcon, Id, Order, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use crate::app::shell::pointer::PointerExt;

use super::{Kind, Queue, Toast};
use crate::app::prefs::widgets::cr;
use crate::app::shell::icons::Icons;
use crate::app::shell::theme::{Look, Palette, font};
use crate::app::shell::widgets::{layout, shadow_shape};
use super::sheet::wrap;

fn edge(pal: &Palette, k: Kind) -> Color32 {
    match k {
        Kind::Info => pal.accent,
        Kind::Success => pal.ok,
        Kind::Warn => pal.peach,
        Kind::Error => pal.danger,
    }
}

fn icon(k: Kind) -> &'static str {
    match k {
        Kind::Info => "info",
        Kind::Success => "check",
        Kind::Warn | Kind::Error => "warning",
    }
}

/// Draws the toasts, and takes off the ones whose time is up.
pub fn show(ctx: &Context, q: &Queue, pal: &Palette, look: Look, icons: &mut Icons, quill: &mut crate::app::files::quill::Quill, show_quill: bool) {
    if let Some(next) = q.sweep() {
        ctx.request_repaint_after(next.min(std::time::Duration::from_millis(250)));
    }
    let toasts = q.toasts();
    if toasts.is_empty() {
        return;
    }
    quill.ensure(ctx);
    // Whose Quill shows: his goodbye is the hello's (nothing outranks it) and shows even with him turned off, until it has played.
    let gone = |id: u64| ctx.data(|d| d.get_temp::<std::collections::HashSet<u64>>(Id::unique("farewell-gone")).is_some_and(|s| s.contains(&id)));
    let shown: std::collections::HashSet<u64> = toasts
        .iter()
        .filter(|t| t.quill.is_some() && (show_quill || (t.farewell && !gone(t.id))) && !(t.farewell && gone(t.id)))
        .filter(|t| {
            let (surface, id) = (if t.farewell { "hello" } else { "toast" }, t.id.to_string());
            crate::app::mascot::stage::want(ctx, surface, &id);
            crate::app::mascot::stage::holds(ctx, surface, &id)
        })
        .map(|t| t.id)
        .collect();
    let m = look.metrics();
    let screen = ctx.content_rect();
    let measure = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("toast-measure")));
    let max_w = 560.0_f32.min(screen.width() * 0.9);
    // Each card: 4px edge, 10px gap between its parts, 18 on the left, 12 on the right and 13 above and below.
    struct Part {
        t: Toast,
        text: std::sync::Arc<egui::Galley>,
        btns: Vec<(String, f32)>,
        size: egui::Vec2,
        iw: f32,
    }
    let mut parts: Vec<Part> = Vec::new();
    for t in toasts {
        let iw = if shown.contains(&t.id) { 40.0 } else { 16.0 };
        let btns: Vec<(String, f32)> = [&t.action, &t.decline].into_iter().flatten().map(|a| (a.label.clone(), layout(&measure, &a.label, font(look, 800, m.fs), pal.chosen_fg).size().x + 24.0)).collect();
        let fixed = 1.0 + 4.0 + 18.0 + iw + 10.0 + btns.iter().map(|b| b.1 + 10.0).sum::<f32>() + 24.0 + 8.0 + 12.0 + 1.0;
        let text = wrap(&measure, &t.msg, font(look, 400, m.fs), pal.text, (max_w - fixed).max(120.0), 1.35);
        let h = (text.size().y + 26.0 + 2.0).max(if iw > 16.0 { 36.0 } else { 26.0 } + 26.0 + 2.0);
        let w = fixed + text.size().x;
        parts.push(Part { t, text, btns, size: vec2(w, h), iw });
    }
    let total_h: f32 = parts.iter().map(|p| p.size.y).sum::<f32>() + 8.0 * (parts.len() as f32 - 1.0);
    let mut y = screen.bottom() - 44.0 - total_h;
    let mut run: Option<(u64, Option<std::rc::Rc<dyn Fn()>>)> = None;
    let mut dismiss: Option<u64> = None;
    for part in parts {
        let r = Rect::from_min_size(pos2(screen.center().x - part.size.x / 2.0, y), part.size);
        y += part.size.y + 8.0;
        let t = &part.t;
        Area::new(Id::unique(("toast", t.id))).order(Order::Tooltip).fixed_pos(r.min).show(ctx, |ui| {
            let (_, whole) = ui.allocate_exact_size(r.size(), Sense::hover());
            let p = ui.painter().clone();
            let colour = edge(pal, t.kind);
            p.add(shadow_shape(r, m.radius, &pal.shadow));
            p.rect_filled(r, cr(m.radius), colour);
            // The edge colour shows only on the left: the card sits over it, 4px in.
            p.rect_filled(Rect::from_min_max(r.min + vec2(4.0, 0.0), r.max), egui::CornerRadius { nw: 0, sw: 0, ne: cr(m.radius).ne, se: cr(m.radius).se }, pal.raised);
            p.rect_stroke(r, cr(m.radius), Stroke::new(1.0, pal.line), StrokeKind::Inside);
            p.rect_filled(Rect::from_min_size(r.min + vec2(0.0, 1.0), vec2(4.0, r.height() - 2.0)), 0.0, colour);
            let cy = r.center().y;
            let mut x = r.left() + 1.0 + 4.0 + 18.0;
            if part.iw > 16.0 {
                // Quill, 48 across with a margin of -6 on the left, so he leans out over the edge of the card.
                let beats = t.quill.clone().unwrap_or_default();
                let side = quill.drawn(48.0);
                let done = {
                    let pose = crate::app::mascot::stage::pose(ui.ctx(), quill.sheet(), &beats);
                    pose.done
                };
                quill.paint(&p, pos2(x - 6.0, cy - side / 2.0), &beats, 48.0);
                if t.farewell && done {
                    ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<std::collections::HashSet<u64>>(Id::unique("farewell-gone")).insert(t.id));
                }
            } else {
                icons.paint_at(ui, icon(t.kind), pos2(x + 8.0, cy), 16.0, colour);
            }
            x += part.iw + 10.0;
            p.galley(pos2(x, cy - part.text.size().y / 2.0), part.text.clone(), Color32::PLACEHOLDER);
            x += part.text.size().x + 10.0;
            let acts: Vec<&super::Action> = [&t.action, &t.decline].into_iter().flatten().collect();
            for (a, (label, w)) in acts.iter().zip(&part.btns) {
                let br = Rect::from_min_size(pos2(x, cy - 13.0), vec2(*w, 26.0));
                let resp = ui.interact(br, Id::unique(("toast-act", t.id, label.as_str())), Sense::click()).hand();
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                p.rect_filled(br, cr(13.0), if resp.hovered() { pal.sunny_deep } else { pal.chosen_bg });
                let g = layout(&p, label, font(look, 800, m.fs), pal.chosen_fg);
                p.galley(pos2(br.center().x - g.size().x / 2.0, cy - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                if resp.clicked() {
                    run = Some((t.id, Some(a.run.clone())));
                }
                x += w + 10.0;
            }
            let xr = Rect::from_center_size(pos2(r.right() - 1.0 - 12.0 - 12.0, cy), vec2(24.0, 24.0));
            let xresp = ui.interact(xr, Id::unique(("toast-x", t.id)), Sense::click()).hand();
            if xresp.hovered() {
                p.rect_filled(xr, cr(m.radius_small), pal.hover_bg);
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            icons.paint_at(ui, "close", xr.center(), 14.0, pal.muted);
            if xresp.clicked() {
                dismiss = Some(t.id);
            }
            // The clock waits while the pointer is on the card.
            if whole.hovered() || ui.rect_contains_pointer(r) {
                q.hold(t.id);
            }
        });
    }
    if let Some((id, f)) = run {
        q.dismiss(id);
        if let Some(f) = f {
            f();
        }
    }
    if let Some(id) = dismiss {
        q.dismiss(id);
    }
}

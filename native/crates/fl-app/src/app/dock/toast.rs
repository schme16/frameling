//! A message with a button on it, at the bottom of the window (`toast.ts`, `ToastView.tsx`, the `.ui-toast` rules of `ui.css`): "The
//! panels are back the way they come." with Undo. The shell's own note has no button, so the dock puts up its own for the moments
//! that need one.

use std::time::{Duration, Instant};
use crate::app::shell::pointer::PointerExt;

use egui::{Area, Color32, Context, Id, Order, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use super::ui::{Dock, Skin};
use super::view::cr;
use crate::app::shell::Shell;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout_fit, shadow_shape};

/// What Undo does: it gets the dock and the shell, as the toast is long gone from the call that made it.
pub type UndoFn = std::boxed::Box<dyn FnOnce(&mut Dock, &mut Shell)>;

pub struct Toast {
    pub text: String,
    pub label: String,
    pub undo: Option<UndoFn>,
    pub born: Instant,
}

/// How long a toast with a button stays.
const STAYS: Duration = Duration::from_millis(7000);

impl Dock {
    /// Puts up a message with one button (usually Undo).
    pub fn toast_with_undo(&mut self, text: &str, label: &str, undo: UndoFn) {
        self.st.toast = Some(Toast { text: text.to_string(), label: label.to_string(), undo: Some(undo), born: Instant::now() });
    }

    /// Draws it, and runs the button when it is pressed.
    pub fn draw_toast(&mut self, ctx: &Context, shell: &mut Shell, skin: &Skin) {
        let Some(t) = self.st.toast.as_ref() else { return };
        let age = t.born.elapsed();
        if age >= STAYS {
            self.st.toast = None;
            return;
        }
        ctx.request_repaint_after(STAYS - age);
        let pal = &skin.pal;
        let m = &skin.m;
        let screen = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::new("dock-toast-measure")));
        let text = layout_fit(&p, &t.text, font(skin.look, 600, m.fs), pal.text, (screen.width() - 200.0).min(480.0), false);
        let label = p.layout_no_wrap(t.label.clone(), font(skin.look, 800, m.fs), pal.chosen_fg);
        let btn_w = label.size().x + 24.0;
        // Room round the words: 18 on the left, 14 on the right, 13 above and below.
        let w = 18.0 + 16.0 + 12.0 + text.size().x + 12.0 + btn_w + 8.0 + 24.0 + 14.0;
        let h = 13.0 + 26.0f32.max(text.size().y) + 13.0;
        let at = pos2(screen.center().x, screen.bottom() - 44.0);
        let mut pressed = false;
        let mut closed = false;
        Area::new(Id::new("dock-toast")).order(Order::Tooltip).fixed_pos(at).pivot(egui::Align2::CENTER_BOTTOM).show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let p = ui.painter().clone();
            p.add(shadow_shape(r, m.radius, &pal.shadow));
            p.rect_filled(r, cr(m.radius), pal.raised);
            p.rect_stroke(r, cr(m.radius), Stroke::new(1.0, pal.line), StrokeKind::Inside);
            // The strip down the left, in the colour of what happened.
            let strip = Rect::from_min_max(r.min + vec2(0.0, m.radius * 0.6), pos2(r.left() + 4.0, r.bottom() - m.radius * 0.6));
            p.rect_filled(strip, cr(2.0), pal.ok);
            let mut x = r.left() + 18.0;
            shell.icons_mut().paint_at(ui, "check", pos2(x + 8.0, r.center().y), 16.0, pal.ok);
            x += 16.0 + 12.0;
            p.galley(pos2(x, r.center().y - text.size().y / 2.0), text.clone(), Color32::PLACEHOLDER);
            x += text.size().x + 12.0;
            let br = Rect::from_min_size(pos2(x, r.center().y - 13.0), vec2(btn_w, 26.0));
            let resp = ui.interact(br, Id::new("dock-toast-action"), Sense::click()).hand();
            p.rect_filled(br, cr(13.0), if resp.hovered() { pal.sunny_deep } else { pal.chosen_bg });
            p.galley(br.center() - label.size() / 2.0, label.clone(), Color32::PLACEHOLDER);
            pressed = resp.clicked();
            let xr = Rect::from_min_size(pos2(br.right() + 8.0, r.center().y - 12.0), vec2(24.0, 24.0));
            let xresp = ui.interact(xr, Id::new("dock-toast-x"), Sense::click()).hand();
            if xresp.hovered() {
                p.circle_filled(xr.center(), 12.0, pal.hover_bg);
            }
            shell.icons_mut().paint_at(ui, "close", xr.center(), 12.0, pal.muted);
            closed = xresp.clicked();
        });
        if pressed {
            if let Some(undo) = self.st.toast.take().and_then(|mut t| t.undo.take()) {
                undo(self, shell);
            }
        } else if closed {
            self.st.toast = None;
        }
    }
}

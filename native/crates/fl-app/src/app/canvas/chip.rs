//! The note on the canvas while the view is turned or flipped (`TurnChip.tsx`, `.tv-chip` in `canvas.css`): a pill in the theme's
//! colours, shadow and fonts with an icon, what the view is, the reminder that only the view changed, and a button to put it back.

use crate::app::shell::icons::Icons;
use crate::app::shell::theme::{font, Look, Palette};
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::shadow_shape;
use egui::{pos2, vec2, Area, Context, CornerRadius, Id, Order, Rect, Sense, Stroke, StrokeKind};

/// What the chip says.
#[derive(Clone, Debug, PartialEq)]
pub struct ChipInfo {
    /// "flipped", "turned 30 degrees"...
    pub what: String,
    pub flipped: bool,
    /// The view is turned (so the button says Straighten) rather than only flipped (Unflip).
    pub turned: bool,
}

const NOTE: &str = "Only how you look at it. Your drawing and exports aren't changed. Alt and drag to turn it more.";

/// Draws the chip at the top middle of the canvas `rect`. True when its button was pressed.
pub fn show(ctx: &Context, rect: Rect, info: &ChipInfo, pal: &Palette, look: Look, icons: &mut Icons) -> bool {
    let m = look.metrics();
    let fs = m.fs_small;
    let small = fs * 10.0 / 12.0;
    let title = layout_one(ctx, &format!("View {}", info.what), font(look, 700, fs), pal.text);
    let sub = layout_one(ctx, NOTE, font(look, 400, small), pal.muted);
    let label = if info.turned { "Straighten" } else { "Unflip" };
    let btn_text = layout_one(ctx, label, font(look, 700, fs), pal.text);
    let text_w = title.size().x.max(sub.size().x);
    let line = |s: f32| (s * 1.25).round();
    let text_h = line(fs) + line(small);
    let btn_w = btn_text.size().x + 22.0 + 2.0;
    let btn_h = (btn_text.size().y + 8.0 + 2.0).max(22.0);
    // padding 5px 6px 5px 12px, a border of 1, and 8 between the parts (the icon is 14 wide).
    let inner_h = text_h.max(btn_h);
    let w = 1.0 + 12.0 + 14.0 + 8.0 + text_w + 8.0 + btn_w + 6.0 + 1.0;
    let h = 1.0 + 5.0 + inner_h + 5.0 + 1.0;
    let at = pos2(rect.center().x - w / 2.0, rect.top() + 12.0);
    let chip = Rect::from_min_size(at, vec2(w, h));
    let mut pressed = false;
    Area::new(Id::unique("canvas turn chip")).order(Order::Foreground).fixed_pos(chip.min).fade_in(false).show(ctx, |ui| {
        ui.allocate_exact_size(chip.size(), Sense::hover());
        let p = ui.painter().clone();
        let radius = h / 2.0;
        p.add(shadow_shape(chip, radius, &pal.shadow_small));
        p.rect_filled(chip, CornerRadius::same(radius.round() as u8), pal.raised);
        p.rect_stroke(chip, CornerRadius::same(radius.round() as u8), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        let cy = chip.center().y;
        icons.paint_with(&p, if info.flipped { "mirror" } else { "rotate" }, Rect::from_center_size(pos2(chip.left() + 1.0 + 12.0 + 7.0, cy), vec2(14.0, 14.0)), pal.rose);
        let tx = chip.left() + 1.0 + 12.0 + 14.0 + 8.0;
        let top = cy - text_h / 2.0;
        p.galley(pos2(tx, top + (line(fs) - title.size().y) / 2.0), title, egui::Color32::PLACEHOLDER);
        p.galley(pos2(tx, top + line(fs) + (line(small) - sub.size().y) / 2.0), sub, egui::Color32::PLACEHOLDER);
        let b = Rect::from_min_size(pos2(chip.right() - 1.0 - 6.0 - btn_w, cy - btn_h / 2.0), vec2(btn_w, btn_h));
        let resp = ui.interact(b, Id::unique("canvas turn chip button"), Sense::click()).tip_full(if info.turned { "Straighten the view" } else { "Unflip the view" }, Some("Put the page back the way it was. Ctrl+Shift+0 does it too."), &[]);
        if resp.hovered() {
            p.rect_filled(b, CornerRadius::same((btn_h / 2.0).round() as u8), pal.hover_bg);
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        p.rect_stroke(b, CornerRadius::same((btn_h / 2.0).round() as u8), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        p.galley(pos2(b.center().x - btn_text.size().x / 2.0, b.center().y - btn_text.size().y / 2.0), btn_text, egui::Color32::PLACEHOLDER);
        pressed = resp.clicked();
    });
    pressed
}

fn layout_one(ctx: &Context, text: &str, f: egui::FontId, c: egui::Color32) -> std::sync::Arc<egui::Galley> {
    ctx.fonts_mut(|fonts| fonts.layout_no_wrap(text.to_string(), f, c))
}

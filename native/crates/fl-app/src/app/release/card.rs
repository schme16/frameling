//! The small card in the corner (`UpdateOffer.tsx`, `.up-offer`): a title, a few plain lines, the release notes, a bar for a download
//! and the buttons. It sits in the corner rather than stopping the whole window, so nothing here takes the pen or the keys from the drawing.
//! The update offer, the "Frameling stopped last time" note and the answers to a check by hand are all this card with different words.

use egui::{Area, Color32, Context, Id, Key, Modifiers, Order, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::app::ask::sheet::wrap;
use crate::app::prefs::widgets::{Btn, Cx, button, cr};
use crate::app::shell::icons::Icons;
use crate::app::shell::theme::{Look, Palette, font};
use crate::app::shell::widgets::{layout, shadow_shape};

pub const WIDTH: f32 = 380.0;
const SIDE: f32 = 16.0;

/// What a card says and offers.
#[derive(Clone, Debug, Default)]
pub struct Spec {
    pub id: String,
    pub icon: &'static str,
    pub title: String,
    /// A small label beside the title ("draft").
    pub tag: Option<String>,
    /// Plain paragraphs.
    pub paras: Vec<String>,
    /// The release notes: heading or not, and the words.
    pub notes: Vec<(bool, String)>,
    pub more_notes: bool,
    /// 0 to 100, for a download.
    pub bar: Option<f32>,
    pub buttons: Vec<Btn>,
    /// Escape means this button (when set), as long as the card is only asking.
    pub escape: Option<usize>,
}

/// What the person did with the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Button(usize),
}

/// Draws the card at the bottom right, and says which button was pressed this frame.
pub fn show(ctx: &Context, pal: &Palette, look: Look, icons: &mut Icons, spec: &Spec) -> Option<Pressed> {
    let m = look.metrics();
    let screen = ctx.content_rect();
    let measure = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique(("release-card-measure", spec.id.as_str()))));
    let width = WIDTH.min(screen.width() - 24.0).max(240.0);
    let inner = width - 2.0 * SIDE - 2.0;

    let title = layout(&measure, &spec.title, font(look, 800, m.fs + 1.0), pal.text);
    let tag = spec.tag.as_ref().map(|t| layout(&measure, t, font(look, 700, m.fs_small), pal.muted));
    let paras: Vec<_> = spec.paras.iter().map(|p| wrap(&measure, p, font(look, 400, m.fs), pal.text, inner, 1.45)).collect();
    let notes: Vec<_> = spec
        .notes
        .iter()
        .map(|(h, t)| {
            if *h {
                wrap(&measure, t, font(look, 700, m.fs_small), pal.text, inner - 20.0, 1.4)
            } else {
                wrap(&measure, &format!("\u{2022} {t}"), font(look, 400, m.fs_small), pal.muted, inner - 20.0, 1.4)
            }
        })
        .collect();
    let more = spec.more_notes.then(|| wrap(&measure, "There is more on the release page.", font(look, 400, m.fs_small), pal.muted, inner - 20.0, 1.4));
    let btn_w: Vec<f32> = spec.buttons.iter().map(|b| layout(&measure, &b.label, font(look, 600, m.fs), pal.text).size().x + 28.0).collect();

    // Measure everything first, so the card can be put in its corner.
    let mut h = 1.0 + 14.0 + title.size().y.max(20.0) + 8.0;
    for p in &paras {
        h += p.size().y + 8.0;
    }
    let notes_h: f32 = notes.iter().map(|g| g.size().y + 3.0).sum::<f32>() + more.as_ref().map_or(0.0, |g| g.size().y + 3.0);
    if notes_h > 0.0 {
        h += notes_h + 16.0 + 8.0;
    }
    if spec.bar.is_some() {
        h += 6.0 + 8.0;
    }
    if !spec.buttons.is_empty() {
        h += m.control_h + 4.0;
    }
    h += 14.0 + 1.0;
    let size = vec2(width, h);
    let rect = Rect::from_min_size(pos2(screen.right() - size.x - 18.0, screen.bottom() - size.y - 18.0), size);

    let mut pressed = None;
    if let Some(i) = spec.escape {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            pressed = Some(Pressed::Button(i));
        }
    }
    Area::new(Id::unique(("release-card", spec.id.as_str()))).order(Order::Tooltip).fixed_pos(rect.min).show(ctx, |ui| {
        ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter().clone();
        p.add(shadow_shape(rect, m.radius, &pal.shadow));
        p.rect_filled(rect, cr(m.radius), pal.raised);
        p.rect_stroke(rect, cr(m.radius), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        // The coloured edge on the left, as a toast has.
        p.rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 1.0), vec2(4.0, size.y - 2.0)), 0.0, pal.accent);
        let left = rect.left() + 1.0 + SIDE;
        let mut y = rect.top() + 1.0 + 14.0;
        icons.paint_at(ui, spec.icon, pos2(left + 8.0, y + 10.0), 16.0, pal.accent);
        p.galley(pos2(left + 24.0, y + (20.0 - title.size().y).max(0.0) / 2.0), title.clone(), Color32::PLACEHOLDER);
        if let Some(t) = &tag {
            let tx = left + 24.0 + title.size().x + 8.0;
            let tr = Rect::from_min_size(pos2(tx, y + 1.0), vec2(t.size().x + 12.0, 18.0));
            p.rect_stroke(tr, cr(9.0), Stroke::new(1.0, pal.line), StrokeKind::Inside);
            p.galley(pos2(tr.left() + 6.0, tr.center().y - t.size().y / 2.0), t.clone(), Color32::PLACEHOLDER);
        }
        y += title.size().y.max(20.0) + 8.0;
        for g in &paras {
            p.galley(pos2(left, y), g.clone(), Color32::PLACEHOLDER);
            y += g.size().y + 8.0;
        }
        if notes_h > 0.0 {
            let nr = Rect::from_min_size(pos2(left, y), vec2(inner, notes_h + 16.0));
            p.rect_filled(nr, cr(m.radius_small), pal.panel);
            p.rect_stroke(nr, cr(m.radius_small), Stroke::new(1.0, pal.line), StrokeKind::Inside);
            let mut ny = nr.top() + 8.0;
            for g in notes.iter().chain(more.iter()) {
                p.galley(pos2(nr.left() + 10.0, ny), g.clone(), Color32::PLACEHOLDER);
                ny += g.size().y + 3.0;
            }
            y += nr.height() + 8.0;
        }
        if let Some(pct) = spec.bar {
            let br = Rect::from_min_size(pos2(left, y), vec2(inner, 6.0));
            p.rect_filled(br, cr(3.0), pal.panel);
            let fill = Rect::from_min_size(br.min, vec2(br.width() * (pct / 100.0).clamp(0.0, 1.0), 6.0));
            p.rect_filled(fill, cr(3.0), pal.chosen_bg);
            y += 6.0 + 8.0;
        }
        if !spec.buttons.is_empty() {
            // Right aligned, the answer that goes ahead last.
            let total: f32 = btn_w.iter().sum::<f32>() + 8.0 * (btn_w.len() as f32 - 1.0);
            let mut x = rect.right() - 1.0 - SIDE - total;
            let mut cx = Cx { pal, look, icons: &mut *icons };
            for (i, (b, w)) in spec.buttons.iter().zip(&btn_w).enumerate() {
                let r = Rect::from_min_size(pos2(x, y + 4.0), vec2(*w, m.control_h));
                if button(ui, &mut cx, Id::unique(("release-card-btn", spec.id.as_str(), i)), r, b, b.enabled) {
                    pressed = Some(Pressed::Button(i));
                }
                x += w + 8.0;
            }
        }
    });
    pressed
}

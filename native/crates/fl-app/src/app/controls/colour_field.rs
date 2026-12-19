//! The colour field (`ColourField` in `src/ui/colour/ColourPicker.tsx`): a round swatch you click, which opens the picker (the square, the hue
//! strip, the opacity strip when there is opacity to give, a hex box) in a small card under it. Any panel can use it: say what colour it is
//! now, and it says what the person made it, as they drag (`changed`) and when they let go (`committed`), so a panel can keep one undo step
//! for each colour picked rather than one for every pixel of a drag.

use super::{paint_checker, Skin};
use crate::app::colours::picker_paint as paint;
use crate::app::shell::pointer::PointerExt;
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use egui::{pos2, vec2, Color32, CornerRadius, Id, Order, Sense, Stroke, StrokeKind, Ui};
use fl_doc::colour as c;

/// What the field is told each frame.
pub struct ColourField<'a> {
    /// Tells this field from the others in the panel.
    pub id: Id,
    /// What the colour is for ("Grass colour"), for the tip and the card's title.
    pub label: &'a str,
    /// The colour now, `#rrggbb` (or `#rrggbbaa`).
    pub value: &'a str,
    /// Whether the colour can be see-through. Off: the opacity strip is not there, and the colour is always solid.
    pub alpha: bool,
    /// A line for the card saying why, when there is something to know ("It only marks the terrain in the editor").
    pub why: &'a str,
    /// The swatch's width and height.
    pub size: f32,
    /// A ring round the swatch (the one the panel is working on).
    pub ring: bool,
    /// A square with soft corners, as the theme editor has it, instead of round.
    pub square: bool,
    /// How thick the line round the swatch is (1 for the round ones; the theme editor's are 2).
    pub edge: f32,
    /// The card offers your colours too: A and B, the recent ones and the drawing's swatches and palette, one click each.
    pub quick: bool,
}

thread_local! {
    /// Your colours, for the card's row of them: set by the app while a card that shows them is open.
    static QUICK: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// A card that shows your colours was drawn this frame, so the app should keep the list fresh.
    static WANTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Hands over your colours for the cards: A, B, the recent ones and the drawing's own.
pub fn set_quick_colours(v: Vec<String>) {
    QUICK.with(|q| *q.borrow_mut() = v);
}

/// Whether a card showing your colours was open last frame (and clears the mark).
pub fn quick_wanted() -> bool {
    WANTED.with(|w| w.replace(false))
}

/// The row of your colours: each once (by its solid colour unless see-through counts), at most `max`.
pub fn quick_list(a: &str, b: Option<&str>, recent: &[String], document: &[String], max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in std::iter::once(a).chain(b).chain(recent.iter().map(String::as_str)).chain(document.iter().map(String::as_str)) {
        let v = v.trim().to_lowercase();
        if c::parse_hex(&v).is_some() && !out.iter().any(|o| *o == v) {
            out.push(v);
        }
        if out.len() >= max {
            break;
        }
    }
    out
}

/// What the person did.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct FieldOut {
    /// The colour moved (every step of a drag, every good hex typed).
    pub changed: Option<String>,
    /// The colour was settled: the drag ended, Enter was pressed in the hex box, or the card was closed on a colour that had moved.
    pub committed: Option<String>,
    /// The card is open.
    pub open: bool,
}

#[derive(Clone)]
struct State {
    open: bool,
    picker: c::Picker,
    /// The colour while the card is open: what the swatch shows and the card edits, before it is committed.
    now: String,
    /// The hex box's text.
    text: String,
    /// The colour moved since the card opened or since it was last committed.
    moved: bool,
}

const CARD_W: f32 = 240.0;

fn rgb(hex: &str) -> Color32 {
    c::parse_hex(hex).map_or(Color32::GRAY, |[r, g, b, _]| Color32::from_rgb(r, g, b))
}

/// Draws the swatch, and the card when it is open.
pub fn colour_field(ui: &mut Ui, s: Skin, f: &ColourField) -> FieldOut {
    let ctx = ui.ctx().clone();
    let key = f.id.with("colour-field");
    let mut st: Option<State> = ctx.data(|d| d.get_temp(key));
    let mut out = FieldOut::default();
    let solid = |v: &str| if f.alpha { v.to_string() } else { c::solid_of(v) };
    let shown = st.as_ref().map(|x| x.now.clone()).unwrap_or_else(|| solid(f.value));

    let (r, _) = ui.allocate_exact_size(vec2(f.size, f.size), Sense::hover());
    let resp = ui.interact(r, f.id, Sense::click()).hand();
    let p = ui.painter();
    // Round, with the chequerboard behind a see-through colour.
    let rad = if f.square { CornerRadius::same(s.look.metrics().radius_small.round() as u8) } else { CornerRadius::same((f.size / 2.0).round() as u8) };
    if f.alpha && c::has_alpha(&shown) && c::alpha_byte(&shown) < 255 {
        paint_checker(p, r, rad, s.pal);
    }
    let a = if f.alpha { c::alpha_byte(&shown) } else { 255 };
    p.rect_filled(r, rad, Color32::from_rgba_unmultiplied(rgb(&shown).r(), rgb(&shown).g(), rgb(&shown).b(), a));
    p.rect_stroke(r, rad, Stroke::new(if f.ring { 2.0 } else { f.edge }, if f.ring { s.pal.chosen_bg } else { s.pal.line }), StrokeKind::Inside);
    if resp.has_focus() {
        p.rect_stroke(r.expand(2.0), rad, Stroke::new(2.0, s.pal.focus), StrokeKind::Outside);
    }
    let words = format!("{}: {}. Click to change it.", f.label, shown);
    resp.clone().tip(words);

    if resp.clicked() {
        match st.take() {
            Some(open) if open.open => {
                // A second click closes it.
                if open.moved {
                    out.committed = Some(open.now.clone());
                }
            }
            _ => {
                let now = solid(f.value);
                st = Some(State { open: true, picker: c::Picker::new(&now), text: now.clone(), now, moved: false });
            }
        }
    }
    let Some(mut state) = st else {
        ctx.data_mut(|d| d.remove::<State>(key));
        return out;
    };
    if !state.open {
        ctx.data_mut(|d| d.remove::<State>(key));
        return out;
    }
    out.open = true;

    let screen = ctx.content_rect();
    let at = pos2((r.left()).min(screen.right() - CARD_W - 12.0).max(screen.left() + 4.0), r.bottom() + 6.0);
    let mut close = false;
    let area = egui::Area::new(f.id.with("card")).order(Order::Foreground).fixed_pos(at).constrain_to(screen).show(&ctx, |ui| {
        egui::Frame::NONE.fill(s.pal.panel).stroke(Stroke::new(1.0, s.pal.line)).corner_radius(CornerRadius::same(s.look.metrics().radius.round() as u8)).shadow(s.pal.shadow.egui()).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
            ui.set_width(CARD_W);
            let w = CARD_W;
            let byte = c::alpha_byte(&state.now);
            let id = f.id.with("pick");
            let mut sent: Option<String> = None;
            let mut let_go = false;
            let g = ui.painter().layout(f.label.to_string(), font(s.look, 700, s.look.metrics().fs), s.pal.text, w);
            let (tr, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            ui.painter().galley(tr.min, g, Color32::PLACEHOLDER);
            ui.add_space(8.0);
            let (sq, _) = ui.allocate_exact_size(vec2(w, 128.0), Sense::hover());
            let resp = ui.interact(sq, id.with("sv"), Sense::click_and_drag());
            if resp.dragged() || resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    sent = Some(state.picker.drag_square(((p.x - sq.left()) / sq.width()).clamp(0.0, 1.0) as f64, ((p.y - sq.top()) / sq.height()).clamp(0.0, 1.0) as f64, byte, f.alpha));
                }
            }
            let_go |= resp.drag_stopped() || resp.clicked();
            paint::square(ui, s, sq, state.picker.hsv);
            ui.add_space(10.0);
            let (hr, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
            let resp = ui.interact(hr.expand2(vec2(0.0, 3.0)), id.with("hue"), Sense::click_and_drag());
            if resp.dragged() || resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    sent = Some(state.picker.drag_hue(((p.x - hr.left()) / hr.width()).clamp(0.0, 1.0) as f64, byte, f.alpha));
                }
            }
            let_go |= resp.drag_stopped() || resp.clicked();
            paint::hue_strip(ui, s, hr, state.picker.hsv);
            if f.alpha {
                ui.add_space(10.0);
                let (or, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
                let resp = ui.interact(or.expand2(vec2(0.0, 3.0)), id.with("opacity"), Sense::click_and_drag());
                if resp.dragged() || resp.clicked() {
                    if let Some(p) = resp.interact_pointer_pos() {
                        sent = Some(state.picker.drag_opacity(((p.x - or.left()) / or.width()).clamp(0.0, 1.0) as f64));
                    }
                }
                let_go |= resp.drag_stopped() || resp.clicked();
                paint::opacity_strip(ui, s, or, &state.now);
                ui.add_space(6.0);
                super::tip(ui, s, &format!("Opacity {}%", c::alpha_percent(&state.now)));
            }
            if let Some(v) = sent {
                state.now = v.to_lowercase();
                state.text = state.now.clone();
                state.moved = true;
                out.changed = Some(state.now.clone());
            }
            ui.add_space(8.0);
            let before = state.text.clone();
            let bad = c::read_colour_text(&state.text, f.alpha).is_none();
            let hex_id = id.with("hex");
            let r = super::text_box(ui, s, hex_id, &mut state.text, 120.0, true, bad, true);
            if state.text != before {
                if let Some(v) = c::read_colour_text(&state.text, f.alpha) {
                    state.picker.set_hex(&v, f.alpha);
                    state.now = v.to_lowercase();
                    state.moved = true;
                    out.changed = Some(state.now.clone());
                }
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let_go = true;
            }
            let quick: Vec<String> = if f.quick { QUICK.with(|q| q.borrow().clone()) } else { Vec::new() };
            if f.quick {
                WANTED.with(|w| w.set(true));
            }
            if !quick.is_empty() {
                ui.add_space(10.0);
                let g = ui.painter().layout_no_wrap("Your colours".into(), font(s.look, 700, s.look.metrics().fs_small), s.pal.muted);
                let (lr, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                ui.painter().galley(lr.min, g, Color32::PLACEHOLDER);
                ui.add_space(6.0);
                const DOT: f32 = 20.0;
                const GAP: f32 = 6.0;
                let per_row = ((w + GAP) / (DOT + GAP)).floor().max(1.0) as usize;
                let rows = quick.len().div_ceil(per_row);
                let (area_r, _) = ui.allocate_exact_size(vec2(w, rows as f32 * (DOT + GAP) - GAP), Sense::hover());
                for (i, q) in quick.iter().enumerate() {
                    let (row, col) = (i / per_row, i % per_row);
                    let dr = egui::Rect::from_min_size(pos2(area_r.left() + col as f32 * (DOT + GAP), area_r.top() + row as f32 * (DOT + GAP)), vec2(DOT, DOT));
                    let resp = ui.interact(dr, id.with(("quick", i)), Sense::click()).hand();
                    let p = ui.painter();
                    let rad = CornerRadius::same((DOT / 2.0) as u8);
                    let a = if f.alpha { c::alpha_byte(q) } else { 255 };
                    if a < 255 {
                        paint_checker(p, dr, rad, s.pal);
                    }
                    let col32 = rgb(q);
                    p.rect_filled(dr, rad, Color32::from_rgba_unmultiplied(col32.r(), col32.g(), col32.b(), a));
                    let on = c::solid_of(q) == c::solid_of(&state.now);
                    p.rect_stroke(dr, rad, Stroke::new(if on { 2.0 } else { 1.0 }, if on { s.pal.chosen_bg } else { s.pal.line }), StrokeKind::Inside);
                    if resp.hovered() {
                        p.rect_stroke(dr.expand(2.0), rad, Stroke::new(1.5, s.pal.focus), StrokeKind::Outside);
                    }
                    resp.clone().tip(format!("{q}: use this colour"));
                    if resp.clicked() {
                        let v = if f.alpha { q.clone() } else { c::solid_of(q) };
                        state.picker.set_hex(&v, f.alpha);
                        state.now = v.to_lowercase();
                        state.text = state.now.clone();
                        state.moved = true;
                        out.changed = Some(state.now.clone());
                        let_go = true;
                    }
                }
            }
            if !f.why.is_empty() {
                ui.add_space(8.0);
                super::tip(ui, s, f.why);
            }
            if let_go && state.moved {
                out.committed = Some(state.now.clone());
                state.moved = false;
            }
        });
    });
    // Closed by Escape, or a press anywhere that is not the card or the swatch.
    let pressed_elsewhere = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p) && !r.contains(p)));
    if pressed_elsewhere || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        close = true;
    }
    if close {
        if state.moved {
            out.committed = Some(state.now.clone());
        }
        ctx.data_mut(|d| d.remove::<State>(key));
        out.open = false;
    } else {
        ctx.data_mut(|d| d.insert_temp(key, state));
    }
    out
}

#[cfg(test)]
mod quick_tests {
    use super::quick_list;

    #[test]
    fn your_colours_are_a_and_b_then_recent_then_the_drawings_each_once() {
        let recent = vec!["#FF0000".to_string(), "#00ff00".to_string()];
        let doc = vec!["#ff0000".to_string(), "#0000ff".to_string(), "nonsense".to_string()];
        assert_eq!(quick_list("#111111", Some("#222222"), &recent, &doc, 10), ["#111111", "#222222", "#ff0000", "#00ff00", "#0000ff"]);
        assert_eq!(quick_list("#111111", None, &recent, &doc, 2), ["#111111", "#ff0000"]);
    }
}

//! The small form controls the panels share (`src/canvas/controls.tsx`, `canvas.css`): a field with its label and value, the slider that
//! takes a typed number, the switch, the row of choices, a note, a button and a text box. Drawn from the palette so they match today's,
//! and held to the slider maths of today's (`fl_doc::tool_options`). Plain words, big targets, theme colours only.

pub mod colour_field;
#[cfg(test)]
mod edit_tests;
pub mod font_picker;
pub mod inline;
pub mod one_line;
pub use colour_field::{colour_field, ColourField};

use crate::app::shell::tip::TipExt;
use crate::app::shell::theme::{font, Look, Palette};
use crate::app::shell::pointer::{Pointer, PointerExt};
use crate::app::shell::widgets::{layout, layout_fit, with_alpha};
use egui::{pos2, vec2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::tool_options::{slider_key, slider_plain, slider_typed, slider_value_at, SliderDrag};

/// What the controls are drawn with.
#[derive(Clone, Copy)]
pub struct Skin<'a> {
    pub pal: &'a Palette,
    pub look: Look,
}

impl<'a> Skin<'a> {
    pub fn new(pal: &'a Palette, look: Look) -> Skin<'a> {
        Skin { pal, look }
    }
    fn small(&self) -> f32 {
        self.look.metrics().fs_small
    }
    fn radius(&self) -> CornerRadius {
        CornerRadius::same(self.look.metrics().radius_small.round() as u8)
    }
}

/// The gap between fields in the options (`.cv-options`).
pub const FIELD_GAP: f32 = 12.0;

/// A label on the left with a value on the right (`.cv-field-head`). Returns the rect of the value, so a caller can put a box over it.
/// In options that run down a column and carry on in the next (a wide dock), starts the next column now when this one has less than `need`
/// left, so a heading isn't left at the bottom of one column with what it names at the top of the next. Does nothing anywhere else.
pub fn keep_room(ui: &mut Ui, need: f32) {
    let l = *ui.layout();
    if !l.main_wrap() || l.main_dir() != egui::Direction::TopDown {
        return;
    }
    let (cur, max) = (ui.cursor(), ui.max_rect());
    if max.bottom() - cur.min.y >= need || cur.min.y <= max.top() + 1.0 {
        return;
    }
    let sp = ui.spacing().item_spacing;
    let w = if cur.width().is_finite() && cur.width() > 0.0 { cur.width() } else { ui.available_width() };
    ui.advance_cursor_after_rect(Rect::from_min_size(pos2(cur.max.x + sp.x, max.top() - sp.y), vec2(w, 0.0)));
}

pub fn head(ui: &mut Ui, s: Skin, label: &str, value: Option<&str>) -> Rect {
    SKIP_TIP.with(|t| t.set(false));
    // A heading stays with the row it names.
    keep_room(ui, 56.0);
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
    let p = ui.painter();
    // The value keeps its place at the right; a long name is cut to leave room for it.
    let vw = value.map_or(0.0, |v| layout(p, v, font(s.look, 400, s.small()), s.pal.text).size().x + 8.0);
    let g = layout_fit(p, label, font(s.look, 700, s.small()), s.pal.muted, (w - vw).max(20.0), false);
    p.galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    let mut vr = Rect::from_min_max(r.right_top(), r.right_bottom());
    if let Some(v) = value {
        let g = layout(p, v, font(s.look, 400, s.small()), s.pal.text);
        let at = pos2(r.right() - g.size().x, r.center().y - g.size().y / 2.0);
        vr = Rect::from_min_size(at, g.size());
        p.galley(at, g, Color32::PLACEHOLDER);
    }
    vr
}

/// A note in the faint colour, wrapped to the width (`.cv-tip`).
pub fn tip(ui: &mut Ui, s: Skin, text: &str) {
    if SKIP_TIP.with(|t| t.replace(false)) {
        return;
    }
    let w = ui.available_width();
    let g = ui.painter().layout(text.to_string(), font(s.look, 400, s.small()), s.pal.faint, w);
    let (r, _) = ui.allocate_exact_size(g.size().max(vec2(w, 0.0)), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
}

thread_local! {
    /// Control ids that draw nothing right now: the bar's More dropdown holds the tool's options without the ones the bar already shows.
    static HIDDEN: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
    /// A control was just left out, so the note that comes under it is left out too (until the next control that does draw).
    static SKIP_TIP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with the controls named by `ids` left out (a control's id is the text it was given, or the first part of a pair).
pub fn hiding<R>(ids: &[&'static str], f: impl FnOnce() -> R) -> R {
    struct Put(Vec<&'static str>);
    impl Drop for Put {
        fn drop(&mut self) {
            HIDDEN.with(|h| *h.borrow_mut() = std::mem::take(&mut self.0));
            SKIP_TIP.with(|t| t.set(false));
        }
    }
    let before = HIDDEN.with(|h| std::mem::replace(&mut *h.borrow_mut(), ids.to_vec()));
    let _put = Put(before);
    f()
}

/// Whether the control with this id is being left out (see `hiding`).
pub fn is_hidden(id: &dyn std::fmt::Debug) -> bool {
    let hidden = HIDDEN.with(|h| {
        let h = h.borrow();
        !h.is_empty() && hidden_in(&h, &format!("{id:?}"))
    });
    if hidden {
        SKIP_TIP.with(|t| t.set(true));
    }
    hidden
}

/// Whether the id, as `Debug` writes it (`"x"` or `("x", ..)`), names one of `ids`.
fn hidden_in(ids: &[&str], written: &str) -> bool {
    let first = written.trim_start_matches('(').split(',').next().unwrap_or("").trim_end_matches(')');
    ids.iter().any(|h| first.strip_prefix('"').and_then(|f| f.strip_suffix('"')) == Some(*h))
}

/// What a slider did this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SliderOut {
    /// The new value, when it changed.
    pub value: Option<f64>,
    /// The drag ended, or the number was typed in: a good moment to save.
    pub done: bool,
}

pub struct SliderSpec {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub curve: bool,
    /// Where the number box stops accepting (more than the slider reaches).
    pub type_max: f64,
    /// Filled in the theme's accent colour (the timeline's menu sliders, `accent-color: var(--accent)`), not the usual gold.
    pub accent: bool,
}

impl SliderSpec {
    pub fn new(min: f64, max: f64) -> SliderSpec {
        SliderSpec { min, max, step: 1.0, curve: false, type_max: max, accent: false }
    }
    pub fn accented(mut self) -> SliderSpec {
        self.accent = true;
        self
    }
    pub fn step(mut self, s: f64) -> SliderSpec {
        self.step = s;
        self
    }
    pub fn curved(mut self, type_max: f64) -> SliderSpec {
        self.curve = true;
        self.type_max = type_max;
        self
    }
}

const THUMB: f32 = 7.0;

/// A slider with its value shown as a button: click the number to type one in (Enter keeps it, Escape cancels). Shift drags in big steps,
/// Alt or Ctrl in fine ones, and the arrow keys do the same (`Slider` in `controls.tsx`).
pub fn slider(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, label: &str, value: f64, spec: &SliderSpec, shown: &str, enabled: bool) -> SliderOut {
    if is_hidden(&id) {
        return SliderOut::default();
    }
    let id = Id::unique(id);
    let mut out = SliderOut::default();
    let typing: Option<String> = ui.ctx().data(|d| d.get_temp(id.with("typing")));
    let vr = head(ui, s, label, if typing.is_some() || !enabled { if enabled { None } else { Some(shown) } } else { Some(shown) });
    if enabled {
        value_box(ui, s, id, vr, value, spec, &mut out);
    }
    // The track.
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
    track(ui, s, id, r, value, spec, enabled, &mut out);
    out
}

/// The number of a slider as a button (click to type one in), or the box it turns into. `vr` is where the number is drawn.
pub(crate) fn value_box(ui: &mut Ui, s: Skin, id: Id, vr: Rect, value: f64, spec: &SliderSpec, out: &mut SliderOut) {
    let typing_id = id.with("typing");
    let mut typing: Option<String> = ui.ctx().data(|d| d.get_temp(typing_id));
    if let Some(text) = typing.as_mut() {
        let box_r = Rect::from_min_size(pos2(vr.right() - 74.0, vr.top() - 3.0), vec2(74.0, 22.0));
        let mut done = false;
        let mut cancel = false;
        {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(box_r));
            let te = egui::TextEdit::singleline(text).font(font(s.look, 400, s.small())).desired_width(box_r.width()).margin(egui::Margin::symmetric(6, 2)).align(egui::Align2::RIGHT_CENTER);
            let r = child.add(te);
            // The keyboard once, when the box opens, never again: asking every pass held it, so a click away or Tab couldn't take it.
            focus_when_opened(&child, &r);
            if r.has_focus() {
                holds_the_keyboard(child.ctx(), r.id);
                // Up and down step the number, ten at a time with Shift, and show it working as they go.
                let by = child.input_mut(|i| {
                    let mut n = |key, m| i.count_and_consume_key(m, key) as f64;
                    let (none, shift) = (egui::Modifiers::NONE, egui::Modifiers::SHIFT);
                    10.0 * (n(egui::Key::ArrowUp, shift) - n(egui::Key::ArrowDown, shift)) + n(egui::Key::ArrowUp, none) - n(egui::Key::ArrowDown, none)
                });
                if by != 0.0 {
                    let from = slider_typed(text, spec.min, spec.max, spec.type_max).unwrap_or(value);
                    let v = (from + by * spec.step).clamp(spec.min, spec.type_max.max(spec.max));
                    *text = fmt_typed((v * 1000.0).round() / 1000.0);
                    out.value = Some(v);
                }
            }
            // A click anywhere else keeps what was typed, the way losing the keyboard does, even if the box never had it.
            let away = child.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !box_r.contains(p)));
            let (enter, escape, tab) = child.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Tab)));
            match leave_of(enter, escape, tab, r.lost_focus(), away).keep(away_keeps) {
                Some(true) => done = true,
                Some(false) => cancel = true,
                None => {}
            }
        }
        if cancel {
            ui.ctx().data_mut(|d| d.remove_temp::<String>(typing_id));
        } else if done {
            if let Some(v) = slider_typed(text, spec.min, spec.max, spec.type_max) {
                out.value = Some(v);
                out.done = true;
            }
            ui.ctx().data_mut(|d| d.remove_temp::<String>(typing_id));
        } else {
            ui.ctx().data_mut(|d| d.insert_temp(typing_id, text.clone()));
        }
    } else {
        let resp = ui.interact(vr.expand2(vec2(4.0, 2.0)), id.with("value"), Sense::click()).pointer(Pointer::Text);
        if resp.hovered() {
            // A ring, not a fill: the number is drawn already, and a fill would cover it.
            ui.painter().rect_stroke(vr.expand2(vec2(4.0, 1.0)), s.radius(), Stroke::new(1.0, s.pal.line), StrokeKind::Outside);
            resp.clone().tip("Click to type a number");
        }
        if resp.clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(typing_id, fmt_typed(value)));
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Keyboard {
    /// The control that had the keyboard when it was last drawn.
    holder: Option<Id>,
    /// Words on the page are being typed.
    typing: bool,
}

fn keyboard_key() -> Id {
    Id::NULL.with("frameling control with the keyboard")
}

/// Says that this control has the keyboard and works with its keys, so words being typed on the page leave it there.
pub(crate) fn holds_the_keyboard(ctx: &egui::Context, id: Id) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Keyboard>(keyboard_key()).holder = Some(id));
}

/// Says whether words on the page are being typed.
pub(crate) fn words_are_typed(ctx: &egui::Context, typing: bool) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Keyboard>(keyboard_key()).typing = typing);
}

/// Whether a slider, a number box or a font button has the keyboard while words on the page are being typed.
pub(crate) fn has_the_keyboard(ctx: &egui::Context) -> bool {
    let k: Keyboard = ctx.data(|d| d.get_temp(keyboard_key())).unwrap_or_default();
    k.typing && k.holder.is_some() && ctx.memory(|m| m.focused()) == k.holder
}

/// Is this the first pass a box has been shown in (it wasn't there the pass before)?
pub(crate) fn opened_now(last_seen: Option<u64>, now: u64) -> bool {
    last_seen.is_none_or(|l| l + 1 < now)
}

/// Gives a box the keyboard the first pass it shows, and never again, so a click elsewhere or Tab can take it away.
pub(crate) fn focus_when_opened(ui: &Ui, r: &egui::Response) {
    let ctx = ui.ctx();
    let (key, now) = (r.id.with("shown-at"), ctx.cumulative_pass_nr());
    let last = ctx.data_mut(|d| {
        let last = d.get_temp::<u64>(key);
        d.insert_temp(key, now);
        last
    });
    if opened_now(last, now) {
        r.request_focus();
    }
}

pub(crate) fn is_typing(ui: &Ui, id: Id) -> bool {
    ui.ctx().data(|d| d.get_temp::<String>(id.with("typing"))).is_some()
}

/// The track of a slider in `r`: the bar, the thumb, the drag, the keys.
pub(crate) fn track(ui: &mut Ui, s: Skin, id: Id, r: Rect, value: f64, spec: &SliderSpec, enabled: bool, out: &mut SliderOut) {
    let resp = ui.interact(r, id, if enabled { Sense::click_and_drag() } else { Sense::hover() });
    if enabled {
        crate::app::shell::pointer::hand(&resp);
    }
    let (left, width) = ((r.left() + THUMB) as f64, (r.width() - 2.0 * THUMB) as f64);
    let fine_id = id.with("fine");
    if enabled {
        if resp.drag_started() || resp.clicked() {
            resp.request_focus();
        }
        if resp.dragged() || resp.clicked() || resp.drag_started() {
            if let Some(p) = resp.interact_pointer_pos() {
                let m = ui.input(|i| i.modifiers);
                let precise = m.alt || m.ctrl || m.command;
                let mut fine: Option<(f64, f64)> = ui.ctx().data(|d| d.get_temp(fine_id));
                if precise && fine.is_none() {
                    fine = Some((p.x as f64, value));
                }
                if !precise {
                    fine = None;
                }
                ui.ctx().data_mut(|d| match fine {
                    Some(f) => {
                        d.insert_temp(fine_id, f);
                    }
                    None => {
                        d.remove_temp::<(f64, f64)>(fine_id);
                    }
                });
                let v = if precise || m.shift {
                    slider_value_at(&SliderDrag { x: p.x as f64, left, width, min: spec.min, max: spec.max, step: spec.step, fine, coarse: m.shift, curve: spec.curve })
                } else {
                    slider_plain((p.x as f64 - left) / width.max(1.0), spec.min, spec.max, spec.step, spec.curve)
                };
                if v != value {
                    out.value = Some(v);
                }
            }
        }
        if resp.drag_stopped() {
            ui.ctx().data_mut(|d| d.remove_temp::<(f64, f64)>(fine_id));
            out.done = true;
        }
        if resp.has_focus() {
            holds_the_keyboard(ui.ctx(), id);
            // The arrows are its own: without this egui takes them to move on to the next control.
            ui.ctx().memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false }));
            let (right, leftk, up, down, sh, fine) = ui.input(|i| (i.key_pressed(egui::Key::ArrowRight), i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown), i.modifiers.shift, i.modifiers.alt || i.modifiers.ctrl || i.modifiers.command));
            let dir = if right || up { 1 } else if leftk || down { -1 } else { 0 };
            if dir != 0 {
                if let Some(v) = slider_key(value, dir, spec.step, spec.min, spec.max, spec.curve, sh, fine) {
                    if v != value {
                        out.value = Some(v);
                    }
                    out.done = true;
                }
            }
        }
    }
    let shown_value = out.value.unwrap_or(value);
    let frac = if spec.curve { fl_doc::tool_options::curve_pos(shown_value, spec.min, spec.max) } else if spec.max > spec.min { ((shown_value - spec.min) / (spec.max - spec.min)).clamp(0.0, 1.0) } else { 0.0 } as f32;
    let fade = if enabled { 1.0 } else { 0.45 };
    let track = Rect::from_center_size(r.center(), vec2(r.width() - 2.0, 6.0));
    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(3), with_alpha(s.pal.line, fade));
    let x = r.left() + THUMB + frac * (r.width() - 2.0 * THUMB);
    let fill = if spec.accent { s.pal.accent } else { s.pal.sunny_deep };
    p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.bottom())), CornerRadius::same(3), with_alpha(fill, fade));
    p.circle_filled(pos2(x, r.center().y), THUMB, with_alpha(fill, fade));
    if enabled && resp.has_focus() {
        p.circle_stroke(pos2(x, r.center().y), THUMB + 2.0, Stroke::new(2.0, s.pal.focus));
    }
}

fn fmt_typed(v: f64) -> String {
    if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") }
}

/// A switch: gold when on, as every chosen state is. Says true when it was clicked this frame.
pub fn toggle(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, label: &str, on: bool, enabled: bool) -> bool {
    if is_hidden(&id) {
        return false;
    }
    SKIP_TIP.with(|t| t.set(false));
    let id = Id::unique(id);
    let w = ui.available_width();
    // The name wraps under itself when the panel is narrow, rather than being cut or running off the edge.
    let g = ui.painter().layout(label.to_string(), font(s.look, 600, s.look.metrics().fs), with_alpha(s.pal.text, if enabled { 1.0 } else { 0.5 }), (w - 44.0).max(20.0));
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y.max(22.0)), Sense::hover());
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    if enabled {
        crate::app::shell::pointer::hand(&resp);
    }
    let fade = if enabled { 1.0 } else { 0.5 };
    let p = ui.painter();
    let track = Rect::from_min_size(pos2(r.left(), r.top() + (22.0f32.min(r.height()) - 20.0) / 2.0), vec2(34.0, 20.0));
    let (bg, border, knob) = if on { (s.pal.chosen_bg, s.pal.chosen_bg, s.pal.chosen_fg) } else { (s.pal.raised, s.pal.line, s.pal.muted) };
    p.rect_filled(track, CornerRadius::same(10), with_alpha(bg, fade));
    p.rect_stroke(track, CornerRadius::same(10), Stroke::new(1.0, with_alpha(border, fade)), StrokeKind::Inside);
    let kx = track.left() + 2.0 + 7.0 + if on { 14.0 } else { 0.0 };
    p.circle_filled(pos2(kx, track.center().y), 7.0, with_alpha(knob, fade));
    if enabled && resp.has_focus() {
        p.rect_stroke(track.expand(2.0), CornerRadius::same(12), Stroke::new(2.0, s.pal.focus), StrokeKind::Outside);
    }
    p.galley(pos2(track.right() + 10.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    enabled && resp.clicked()
}

/// A labelled row of choices, one picked (`Choice`). Says which was clicked.
pub fn choice(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, label: &str, options: &[&str], selected: usize, enabled: bool) -> Option<usize> {
    if is_hidden(&id) {
        return None;
    }
    head(ui, s, label, None);
    ui.add_space(4.0);
    choice_row(ui, s, id, options, selected, enabled)
}

/// The same with more choices than fit in a row: rows of `per_row`, one of them holding the pick.
#[allow(clippy::too_many_arguments)]
pub fn choice_rows(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, label: &str, options: &[&str], selected: usize, enabled: bool, per_row: usize) -> Option<usize> {
    if is_hidden(&id) {
        return None;
    }
    head(ui, s, label, None);
    let mut picked = None;
    for (k, chunk) in options.chunks(per_row.max(1)).enumerate() {
        ui.add_space(4.0);
        let here = selected.checked_sub(k * per_row).filter(|j| *j < chunk.len()).unwrap_or(usize::MAX);
        if let Some(j) = choice_row(ui, s, (&id, k), chunk, here, enabled) {
            picked = Some(k * per_row + j);
        }
    }
    picked
}

/// The width of each choice in a row `spare` wide, given how wide its words are, and how much smaller the words get (1 = not at all).
/// Equal shares while every word fits its share; otherwise the roomy ones lend to the short ones, and past that the words shrink a
/// little (never below 78%) before any is cut short.
pub(crate) fn segment_widths(text: &[f32], spare: f32) -> (Vec<f32>, f32) {
    let n = text.len().max(1);
    let each = spare / n as f32;
    let total: f32 = text.iter().sum();
    let shrink = ((spare - 8.0 * n as f32) / total.max(1.0)).min(1.0);
    if text.iter().any(|w| *w + 8.0 > each) && shrink >= 0.78 {
        let grow = (spare - total * shrink - 8.0 * n as f32).max(0.0) / n as f32;
        (text.iter().map(|w| w * shrink + 8.0 + grow).collect(), shrink)
    } else {
        (vec![each; n], 1.0)
    }
}

pub(crate) fn choice_row(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, options: &[&str], selected: usize, enabled: bool) -> Option<usize> {
    let id = Id::unique(id);
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 32.0), Sense::hover());
    let rad = s.radius();
    let p = ui.painter().clone();
    p.rect_filled(r, rad, s.pal.panel_2);
    p.rect_stroke(r, rad, Stroke::new(1.0, s.pal.line_soft), StrokeKind::Inside);
    // Equal shares, unless a label needs more than its share (see `segment_widths`).
    let fs = s.look.metrics().fs;
    let text: Vec<f32> = options.iter().map(|o| layout(ui.painter(), o, font(s.look, 600, fs), s.pal.text).size().x).collect();
    let spare = r.width() - 4.0 - 2.0 * (options.len().max(1) as f32 - 1.0);
    let (widths, shrink) = segment_widths(&text, spare);
    let fs = fs * shrink;
    let mut picked = None;
    let mut at = r.left() + 2.0;
    let mut cells = Vec::with_capacity(options.len());
    for (i, _) in options.iter().enumerate() {
        cells.push(Rect::from_min_size(pos2(at, r.top() + 2.0), vec2(widths[i], r.height() - 4.0)));
        at += widths[i] + 2.0;
    }
    crate::app::shell::widgets::segment_dividers(&p, s.pal, &cells, Some(selected), if enabled { 1.0 } else { 0.5 });
    for (i, o) in options.iter().enumerate() {
        let b = cells[i];
        let resp = ui.interact(b, id.with(i), if enabled { Sense::click() } else { Sense::hover() });
        if enabled {
            crate::app::shell::pointer::hand(&resp);
        }
        let on = i == selected;
        let fade = if enabled { 1.0 } else { 0.5 };
        if on {
            p.rect_filled(b, CornerRadius::same((s.look.metrics().radius_small - 2.0).round() as u8), with_alpha(s.pal.chosen_bg, fade));
        } else if resp.hovered() && enabled {
            p.rect_filled(b, CornerRadius::same((s.look.metrics().radius_small - 2.0).round() as u8), s.pal.hover_bg);
        }
        let ink = if on { s.pal.chosen_fg } else { s.pal.text };
        let g = layout_fit(&p, o, font(s.look, 600, fs), with_alpha(ink, fade), b.width() - 8.0, false);
        p.galley(pos2(b.center().x - g.size().x / 2.0, b.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        if enabled && resp.clicked() {
            picked = Some(i);
        }
    }
    picked
}

/// A button: the raised colour with a line round it (`.cv-action`). Fills the width when `full`.
pub fn button(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, text: &str, full: bool, enabled: bool) -> egui::Response {
    button_padded(ui, s, id, text, full, enabled, 22.0)
}

/// A button with `pad` across the words in all (half each side): the usual 22, or roomier for a row of small ones.
pub fn button_padded(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, text: &str, full: bool, enabled: bool, pad: f32) -> egui::Response {
    let id = Id::unique(id);
    let f = font(s.look, 600, s.look.metrics().fs);
    let g = layout(ui.painter(), text, f, s.pal.text);
    let w = if full { ui.available_width() } else { g.size().x + pad };
    let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    if enabled {
        crate::app::shell::pointer::hand(&resp);
    }
    let fade = if enabled { 1.0 } else { 0.5 };
    let p = ui.painter();
    p.rect_filled(r, s.radius(), if resp.hovered() && enabled { s.pal.hover_bg } else { with_alpha(s.pal.raised, fade) });
    p.rect_stroke(r, s.radius(), Stroke::new(1.0, with_alpha(s.pal.line, fade)), StrokeKind::Inside);
    let g = layout(p, text, font(s.look, 600, s.look.metrics().fs), with_alpha(s.pal.text, fade));
    p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    resp
}

/// A folding group (`MoreOptions`): a chevron and a title with a line of what is inside, which opens to show the controls.
pub fn fold<R>(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, title: &str, hint: &str, body: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let id = Id::unique(id);
    let open_id = id.with("open");
    let mut open: bool = ui.ctx().data(|d| d.get_temp(open_id)).unwrap_or(false);
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    let resp = ui.interact(r, id, Sense::click()).hand();
    let p = ui.painter().clone();
    let c = pos2(r.left() + 9.0, r.center().y);
    let (a, b, t) = if open { (pos2(c.x - 4.0, c.y - 2.0), pos2(c.x, c.y + 2.0), pos2(c.x + 4.0, c.y - 2.0)) } else { (pos2(c.x - 2.0, c.y - 4.0), pos2(c.x + 2.0, c.y), pos2(c.x - 2.0, c.y + 4.0)) };
    let ink = Stroke::new(1.8, s.pal.text);
    p.line_segment([a, b], ink);
    p.line_segment([b, t], ink);
    let g = layout(&p, title, font(s.look, 700, s.look.metrics().fs_small), s.pal.text);
    p.galley(pos2(r.left() + 26.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    if resp.clicked() {
        open = !open;
        ui.ctx().data_mut(|d| d.insert_temp(open_id, open));
    }
    if !open {
        ui.add_space(2.0);
        let g = ui.painter().layout(hint.to_string(), font(s.look, 400, s.small()), s.pal.muted, (w - 26.0).max(40.0));
        let (hr, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
        ui.painter().galley(pos2(hr.left() + 26.0, hr.top()), g, Color32::PLACEHOLDER);
        return None;
    }
    ui.add_space(FIELD_GAP * 0.5);
    Some(body(ui))
}

/// Puts a one line text box in `boxr`, the box painted for it, with its words where `words` is. The whole box takes the press, edges and
/// icon too: a highlight often starts a little before the first letter or after the last, and a press there must not let go of the box.
pub fn edit_in(ui: &mut Ui, boxr: Rect, words: Rect, te: egui::TextEdit<'_>) -> egui::Response {
    // The words sit in the middle of what the margins leave, so twice the difference moves them where they were asked for.
    let off = 2.0 * (boxr.center().y - words.center().y);
    let pad = margin_of(words.left() - boxr.left(), boxr.right() - words.right(), (-off).max(0.0), off.max(0.0));
    let resp = ui.put(boxr, te.frame(egui::Frame::NONE.inner_margin(pad)).min_size(boxr.size()).desired_width(boxr.width()).align(egui::Align2::LEFT_CENTER));
    one_line::one_line(ui.ctx(), resp.id, true);
    resp
}

/// `edit_in` for a box of several lines, whose words start at the top.
pub fn edit_lines_in(ui: &mut Ui, boxr: Rect, words: Rect, te: egui::TextEdit<'_>) -> egui::Response {
    let pad = margin_of(words.left() - boxr.left(), boxr.right() - words.right(), words.top() - boxr.top(), boxr.bottom() - words.bottom());
    let resp = ui.put(boxr, te.frame(egui::Frame::NONE.inner_margin(pad)).min_size(boxr.size()).desired_width(boxr.width()));
    one_line::one_line(ui.ctx(), resp.id, false);
    resp
}

fn margin_of(left: f32, right: f32, top: f32, bottom: f32) -> egui::Margin {
    let n = |v: f32| v.round().clamp(0.0, 127.0) as i8;
    egui::Margin { left: n(left), right: n(right), top: n(top), bottom: n(bottom) }
}

/// A single line text box in the raised colour, with a line round it (`.cv-hex-input`); red round it when `bad`. Says what changed.
pub fn text_box(ui: &mut Ui, s: Skin, id: Id, text: &mut String, width: f32, mono: bool, bad: bool, enabled: bool) -> egui::Response {
    let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(r, s.radius(), s.pal.raised);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(0.0, 0.0))));
    let f = if mono { egui::FontId::monospace(s.look.metrics().fs) } else { font(s.look, 400, s.look.metrics().fs) };
    let te = egui::TextEdit::singleline(text).id(id).font(f).frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 0))).desired_width(r.width()).min_size(vec2(r.width(), r.height())).align(egui::Align2::LEFT_CENTER).text_color(s.pal.text).interactive(enabled);
    let resp = child.add(te);
    let line = if bad { s.pal.danger } else { s.pal.line };
    p.rect_stroke(r, s.radius(), Stroke::new(1.0, line), StrokeKind::Inside);
    if resp.has_focus() {
        p.rect_stroke(r.expand(2.0), CornerRadius::same(s.look.metrics().radius_small.round() as u8 + 2), Stroke::new(2.0, s.pal.focus), StrokeKind::Inside);
    }
    resp
}

/// The colour with a chequerboard behind it when it is see-through, so it reads as see-through (`chipBackground`).
pub fn paint_chip(p: &egui::Painter, r: Rect, rad: CornerRadius, rgba: [u8; 4], pal: &Palette) {
    if rgba[3] < 255 {
        paint_checker(p, r, rad, pal);
    }
    p.rect_filled(r, rad, Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]));
}

/// A grey chequerboard in a rounded box (`--cp-checker`).
pub fn paint_checker(p: &egui::Painter, r: Rect, rad: CornerRadius, pal: &Palette) {
    let (a, b) = if pal.mode == crate::app::shell::theme::Mode::Dark { (Color32::from_gray(0x55), Color32::from_gray(0x3c)) } else { (Color32::from_gray(0xe6), Color32::from_gray(0xc4)) };
    p.rect_filled(r, rad, a);
    let cell = 5.0;
    let p2 = p.with_clip_rect(r);
    let mut y = r.top();
    let mut row = 0;
    while y < r.bottom() {
        let mut x = r.left() + if row % 2 == 0 { 0.0 } else { cell };
        while x < r.right() {
            p2.rect_filled(Rect::from_min_size(pos2(x, y), vec2(cell, cell)), 0.0, b);
            x += cell * 2.0;
        }
        y += cell;
        row += 1;
    }
}

#[cfg(test)]
mod segment_tests {
    use super::segment_widths;

    #[test]
    fn short_words_keep_equal_shares() {
        let (w, shrink) = segment_widths(&[30.0, 40.0, 35.0], 270.0);
        assert_eq!(w, vec![90.0; 3]);
        assert_eq!(shrink, 1.0);
    }

    #[test]
    fn a_long_word_borrows_from_the_short_ones_and_everything_fits() {
        let text = [22.0, 78.0, 85.0, 62.0];
        let (w, shrink) = segment_widths(&text, 272.0);
        assert!((w.iter().sum::<f32>() - 272.0).abs() < 0.5 || w.iter().sum::<f32>() <= 272.0);
        for (i, t) in text.iter().enumerate() {
            assert!(w[i] - 8.0 >= t * shrink - 0.01, "choice {i} is {} wide for {} of words", w[i], t * shrink);
        }
        assert!(shrink >= 0.78);
    }

    #[test]
    fn far_too_much_text_falls_back_to_equal_shares_to_be_cut_short() {
        let (w, shrink) = segment_widths(&[200.0, 200.0, 200.0], 270.0);
        assert_eq!(w, vec![90.0; 3]);
        assert_eq!(shrink, 1.0);
    }
}

#[cfg(test)]
mod focus_tests {
    use super::{hidden_in, hiding, is_hidden, opened_now};

    #[test]
    fn a_box_takes_the_keyboard_only_when_it_first_shows() {
        assert!(opened_now(None, 10), "never shown before");
        assert!(!opened_now(Some(9), 10), "shown last pass: it has had its chance, clicking away lets it go");
        assert!(!opened_now(Some(10), 10), "a second look in the same pass");
        assert!(opened_now(Some(4), 10), "shown again after it was closed");
    }

    #[test]
    fn a_hidden_control_is_found_by_its_id_or_the_first_part_of_a_pair() {
        assert!(hidden_in(&["tool-brush-size"], "\"tool-brush-size\""));
        assert!(hidden_in(&["tool-stabilizer"], "(\"tool-stabilizer\", \"pencil\")"));
        assert!(!hidden_in(&["tool-brush-size"], "\"tool-brush-sizes\""));
        assert!(!hidden_in(&["pencil"], "(\"tool-stabilizer\", \"pencil\")"));
        assert!(!hidden_in(&[], "\"x\""));
    }

    #[test]
    fn hiding_lasts_only_as_long_as_the_closure() {
        assert!(!is_hidden(&"a"));
        hiding(&["a"], || {
            assert!(is_hidden(&"a"));
            assert!(!is_hidden(&"b"));
            hiding(&["b"], || assert!(!is_hidden(&"a") && is_hidden(&"b")));
            assert!(is_hidden(&"a"));
        });
        assert!(!is_hidden(&"a"));
    }
}

#[cfg(test)]
mod typing_tests {
    use super::{is_typing, value_box, Skin, SliderOut, SliderSpec};
    use crate::app::shell::theme::{Look, Palette, Themes};
    use egui::{pos2, vec2, Id, Rect};

    /// The report: typing a size in the bar, the box held the keyboard and couldn't be left. One pass of a box at 100,20, with
    /// `events` and the pointer at `at`; says whether it is still open and what it gave.
    fn pass(ctx: &egui::Context, i: u32, at: egui::Pos2, events: Vec<egui::Event>) -> (bool, SliderOut) {
        let pal = Palette::from_theme(&Themes::from_json(&serde_json::from_str(crate::app::shell::data::THEMES).unwrap()).list[0]);
        let mut ev = vec![egui::Event::PointerMoved(at)];
        ev.extend(events);
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 300.0))), time: Some(i as f64 * 0.1), events: ev, ..Default::default() };
        let (mut open, mut got) = (false, SliderOut::default());
        let id = Id::new("size");
        let mut o = ctx.run_ui(raw, |ui| {
            let mut out = SliderOut::default();
            value_box(ui, Skin::new(&pal, Look::Cosy), id, Rect::from_min_size(pos2(100.0, 20.0), vec2(30.0, 16.0)), 6.0, &SliderSpec::new(1.0, 100.0), &mut out);
            open = is_typing(ui, id);
            got = out;
        });
        o.textures_delta.clear();
        (open, got)
    }

    fn click(at: egui::Pos2, down: bool) -> egui::Event {
        egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: down, modifiers: Default::default() }
    }

    #[test]
    fn a_typed_number_lets_go_when_you_click_away_and_keeps_what_you_typed() {
        let ctx = egui::Context::default();
        crate::app::shell::fonts::install(&ctx);
        let num = pos2(110.0, 28.0);
        let mut i = 0;
        let mut step = |at, ev| { i += 1; pass(&ctx, i, at, ev) };
        step(num, vec![]);
        step(num, vec![click(num, true)]);
        assert!(step(num, vec![click(num, false)]).0, "a click on the number opens the box");
        for _ in 0..3 { step(num, vec![]); }
        step(num, vec![egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }]);
        step(num, vec![egui::Event::Text("12".into())]);
        let away = pos2(400.0, 200.0);
        let (open, out) = step(away, vec![click(away, true)]);
        let (open2, out2) = step(away, vec![click(away, false)]);
        assert!(!open || !open2, "a click away closes it");
        assert_eq!(out.value.or(out2.value), Some(12.0), "and keeps what was typed");
        for _ in 0..3 { assert!(!step(away, vec![]).0, "and it stays closed"); }
    }
}

/// What clicking away from a box you were typing in does (`ui.textClickAway`): asked the first time it happens, then remembered.
pub const AWAY_CHOICE: &str = "ui.textClickAway";

thread_local! {
    /// The remembered answers, for `away_keeps`. Set once when the app starts.
    static AWAY_CHOICES: std::cell::RefCell<Option<fl_doc::choices::Choices>> = const { std::cell::RefCell::new(None) };
}

/// Hands over the book of remembered answers, so every text box follows `ui.textClickAway`.
pub fn set_away_choices(c: fl_doc::choices::Choices) {
    AWAY_CHOICES.with(|x| *x.borrow_mut() = Some(c));
}

/// The question, for the book of choices.
pub fn away_choice() -> fl_doc::choices::ChoiceDef {
    use fl_doc::choices::{ChoiceDef, ChoiceOption};
    let mut keep = ChoiceOption::new("keep", "Keep what I typed");
    keep.detail = Some("Clicking away finishes the box, the same as Enter.".into());
    let mut back = ChoiceOption::new("discard", "Put it back as it was");
    back.detail = Some("Clicking away leaves things as they were, the same as Escape. Only Enter keeps what you typed.".into());
    let mut d = ChoiceDef::new(
        AWAY_CHOICE,
        "Clicking away from a box you're typing in",
        "You clicked away from a box you were typing in, and what you typed was kept. From now on, what should clicking away do?",
        vec![keep, back],
        "keep",
        "Typing",
    );
    d.dismiss = Some("keep".into());
    d.help = Some("behaviour#typing".into());
    d
}

/// What a remembered answer means: None when there is none yet.
pub fn away_rule(remembered: Option<&str>) -> Option<bool> {
    remembered.map(|v| v != "discard")
}

/// Whether clicking away keeps what was typed. The first time, it keeps it and asks what to do from then on.
pub fn away_keeps() -> bool {
    let Some(choices) = AWAY_CHOICES.with(|c| c.borrow().clone()) else { return true };
    if let Some(keep) = away_rule(choices.remembered_choice(AWAY_CHOICE).as_deref()) {
        return keep;
    }
    let _ = choices.with_choice(AWAY_CHOICE, |_| {}, &Default::default());
    true
}

/// How typing in a box ended this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// Still typing.
    Still,
    /// Enter or Tab: keep it.
    Keep,
    /// Escape: put it back.
    Cancel,
    /// A click somewhere else, or the keyboard taken by something else.
    Away,
}

impl Leave {
    /// What to do with the text: Some(true) keep it, Some(false) put it back, None go on typing. `away_keeps` decides `Away`.
    pub fn keep(self, away_keeps: impl FnOnce() -> bool) -> Option<bool> {
        match self {
            Leave::Still => None,
            Leave::Keep => Some(true),
            Leave::Cancel => Some(false),
            Leave::Away => Some(away_keeps()),
        }
    }
}

/// How typing ended: from the keys this frame, whether the box let go, and whether a press landed outside `rect` (the box itself
/// only lets go on the click's release).
pub fn leave_of(enter: bool, escape: bool, tab: bool, lost: bool, pressed_away: bool) -> Leave {
    if escape {
        Leave::Cancel
    } else if enter || tab {
        Leave::Keep
    } else if lost || pressed_away {
        Leave::Away
    } else {
        Leave::Still
    }
}

#[cfg(test)]
mod away_tests {
    use super::*;

    #[test]
    fn enter_and_tab_keep_escape_puts_back_and_a_click_away_follows_the_choice() {
        assert_eq!(leave_of(false, false, false, false, false), Leave::Still);
        assert_eq!(leave_of(true, false, false, true, false), Leave::Keep);
        assert_eq!(leave_of(false, false, true, true, false), Leave::Keep);
        assert_eq!(leave_of(true, true, false, true, false), Leave::Cancel);
        assert_eq!(leave_of(false, false, false, true, false), Leave::Away);
        assert_eq!(leave_of(false, false, false, false, true), Leave::Away);
        assert_eq!(Leave::Away.keep(|| true), Some(true));
        assert_eq!(Leave::Away.keep(|| false), Some(false));
        assert_eq!(Leave::Keep.keep(|| false), Some(true));
        assert_eq!(Leave::Cancel.keep(|| true), Some(false));
        assert_eq!(Leave::Still.keep(|| true), None);
    }

    #[test]
    fn nothing_remembered_yet_means_ask_and_keep_this_time() {
        assert_eq!(away_rule(None), None);
        assert_eq!(away_rule(Some("keep")), Some(true));
        assert_eq!(away_rule(Some("discard")), Some(false));
        let d = away_choice();
        assert_eq!((d.default.as_str(), d.dismiss.as_deref()), ("keep", Some("keep")));
        assert!(!d.question.contains('\u{2014}'));
    }
}

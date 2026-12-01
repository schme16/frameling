//! The small menus the timeline pops up (right-click on a drawing, a key, a marker, a clip, the ruler, a layer; the layer row's "..."):
//! a heading, items with a tick, a hint, greyed ones that say why, and a red one for taking things away. Drawn by hand with the
//! theme (like the palette and the dock's menus), not egui's own.

use crate::app::shell::tip::TipExt;
use std::rc::Rc;

use egui::{pos2, vec2, Align2, Area, Context, CornerRadius, Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind};
use fl_doc::store::Store;

use super::Hub;
use crate::app::shell::theme::{Look, Palette};
use crate::app::shell::place;
use crate::app::shell::widgets::{caps_width, layout, paint_caps, with_alpha, CapLook};

/// What an item does when it is picked: runs on the store (with the hub for toasts, questions and the panel's own state).
pub type Run = Rc<dyn Fn(&mut Store, &Rc<Hub>)>;

#[derive(Clone)]
pub struct Item {
    pub label: String,
    /// The key it has, shown on the right.
    pub hint: Option<String>,
    pub checked: bool,
    pub enabled: bool,
    /// Why it is greyed (shown as a tip).
    pub why: Option<String>,
    pub danger: bool,
    /// A little square of this colour before the label (a layer's colour label), by its name.
    pub swatch: Option<String>,
    pub run: Option<Run>,
}

impl Item {
    pub fn new(label: impl Into<String>, run: impl Fn(&mut Store, &Rc<Hub>) + 'static) -> Item {
        Item { label: label.into(), hint: None, checked: false, enabled: true, why: None, danger: false, swatch: None, run: Some(Rc::new(run)) }
    }
    /// An item that runs a command by id (so the keys, the greying and the tick come from the command's own).
    pub fn command(label: impl Into<String>, id: &str, hint: Option<String>) -> Item {
        let id = id.to_string();
        Item { label: label.into(), hint, checked: false, enabled: true, why: None, danger: false, swatch: None, run: Some(Rc::new(move |_, hub| hub.run_command(&id))) }
    }
    pub fn hint(mut self, h: impl Into<String>) -> Item {
        self.hint = Some(h.into());
        self
    }
    pub fn checked(mut self, on: bool) -> Item {
        self.checked = on;
        self
    }
    pub fn disabled(mut self, why: impl Into<String>) -> Item {
        self.enabled = false;
        self.why = Some(why.into());
        self
    }
    pub fn enabled(mut self, on: bool) -> Item {
        self.enabled = on;
        self
    }
    pub fn danger(mut self) -> Item {
        self.danger = true;
        self
    }
    pub fn swatch(mut self, colour: &str) -> Item {
        self.swatch = Some(colour.to_string());
        self
    }
}

/// How a slider in a menu changes something: runs on the store with the number as it is now (0 to 100).
pub type SetPercent = Rc<dyn Fn(&mut Store, &Rc<Hub>, f64)>;

/// A slider that stays in the menu: drag it and the change happens at once, one Undo step however long the drag, and the menu stays open.
#[derive(Clone)]
pub struct SliderRow {
    /// Names it for the drag's memory, so it is the same slider from one frame to the next.
    pub id: String,
    pub label: String,
    pub percent: f64,
    pub set: SetPercent,
}

#[derive(Clone)]
pub enum Entry {
    Heading(String),
    Sep,
    Item(Item),
    Slider(SliderRow),
}

pub struct Menu {
    pub at: Pos2,
    pub entries: Vec<Entry>,
}

/// What a frame of an open menu came to.
pub enum Outcome {
    /// Still open.
    Open,
    /// Pressed outside, or Escape.
    Close,
    /// A slider moved: its change, with the menu still open.
    Live(Run),
    /// An item was picked: its action.
    Picked(Option<Run>),
}

const ROW_H: f32 = 26.0;
const HEAD_H: f32 = 24.0;
const SEP_H: f32 = 9.0;
const PAD: f32 = 5.0;
const SLIDER_H: f32 = 50.0;

/// Draws the menu where it was asked for (kept on screen) and says what happened to it.
pub fn show(ctx: &Context, pal: &Palette, look: Look, menu: &Menu) -> Outcome {
    let m = look.metrics();
    let font = crate::app::shell::theme::font(look, 500, m.fs_small + 1.0);
    let head_font = crate::app::shell::theme::font(look, 700, m.fs_small - 1.0);
    // Measure.
    let measure = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("tl-menu-measure")));
    let mut width = if menu.entries.iter().any(|e| matches!(e, Entry::Slider(_))) { 230f32 } else { 190f32 };
    for e in &menu.entries {
        if let Entry::Item(i) = e {
            let w = layout(&measure, &i.label, font.clone(), pal.text).size().x + 44.0 + if i.swatch.is_some() { 18.0 } else { 0.0 } + i.hint.as_ref().map_or(0.0, |h| caps_width(&measure, std::slice::from_ref(h)) + 24.0);
            width = width.max(w);
        }
    }
    let height: f32 = menu.entries.iter().map(|e| match e {
        Entry::Heading(_) => HEAD_H,
        Entry::Sep => SEP_H,
        Entry::Item(_) => ROW_H,
        Entry::Slider(_) => SLIDER_H,
    }).sum::<f32>() + PAD * 2.0;
    // Where it opens (pinned inside the window, 4 px from the edge), and how tall: never more than the window, so a long one scrolls.
    let placed = place::place_at(menu.at, vec2(width, height), ctx.content_rect(), place::EDGE);
    let rect = placed.rect;
    let menu_id = Id::unique(("tl-menu", menu.at.x.round() as i32, menu.at.y.round() as i32));
    let mut outcome = Outcome::Open;
    Area::new(menu_id).order(Order::Foreground).fixed_pos(rect.min).sense(Sense::hover()).show(ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
        let p = &ui.painter().clone();
        p.add(crate::app::shell::widgets::shadow_shape(rect, m.radius_small, &pal.shadow));
        p.rect_filled(rect, CornerRadius::same(m.radius_small as u8), pal.raised);
        p.rect_stroke(rect, CornerRadius::same(m.radius_small as u8), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        let inner = Rect::from_min_max(rect.min + vec2(0.0, PAD), rect.max - vec2(0.0, PAD));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(inner.intersect(ui.clip_rect()));
        crate::app::shell::widgets::themed_scroll(&mut child, pal, menu_id.with("scroll"), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for (n, e) in menu.entries.iter().enumerate() {
                let h = match e {
                    Entry::Heading(_) => HEAD_H,
                    Entry::Sep => SEP_H,
                    Entry::Item(_) => ROW_H,
                    Entry::Slider(_) => SLIDER_H,
                };
                let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                let p = &ui.painter().clone();
                match e {
                    Entry::Heading(t) => {
                        let g = layout(p, &t.to_uppercase(), head_font.clone(), pal.muted);
                        p.galley(pos2(slot.left() + 12.0, slot.top() + (HEAD_H - g.size().y) / 2.0), g, pal.muted);
                    }
                    Entry::Sep => {
                        p.line_segment([pos2(slot.left() + 8.0, slot.center().y), pos2(slot.right() - 8.0, slot.center().y)], Stroke::new(1.0, pal.line_soft));
                    }
                    Entry::Item(i) => {
                        let row = Rect::from_min_size(pos2(slot.left() + 4.0, slot.top()), vec2(slot.width() - 8.0, ROW_H));
                        let resp = ui.interact(row, menu_id.with(("tl-menu-item", n)), if i.enabled { Sense::click() } else { Sense::hover() });
                        if i.enabled {
                            crate::app::shell::pointer::hand(&resp);
                        }
                        if i.enabled && resp.hovered() {
                            p.rect_filled(row, CornerRadius::same(m.radius_small as u8 / 2 + 1), pal.hover_bg);
                        }
                        let colour = if !i.enabled { pal.faint } else if i.danger { pal.danger } else { pal.text };
                        if i.checked {
                            // The tick, in the accent colour (`.tl-menu-check`).
                            let tick = if i.enabled { pal.accent } else { pal.faint };
                            let c = pos2(row.left() + 12.0, row.center().y);
                            p.line_segment([pos2(c.x - 4.0, c.y), pos2(c.x - 1.0, c.y + 3.0)], Stroke::new(1.8, tick));
                            p.line_segment([pos2(c.x - 1.0, c.y + 3.0), pos2(c.x + 5.0, c.y - 4.0)], Stroke::new(1.8, tick));
                        }
                        let mut x = row.left() + 26.0;
                        if let Some(name) = &i.swatch {
                            let sw = Rect::from_center_size(pos2(x + 6.0, row.center().y), vec2(12.0, 12.0));
                            p.rect_filled(sw, CornerRadius::same(3), with_alpha(crate::app::timeline::style::layer_colour(pal, name), if i.enabled { 1.0 } else { 0.5 }));
                            p.rect_stroke(sw, CornerRadius::same(3), Stroke::new(1.0, with_alpha(pal.text, 0.25)), StrokeKind::Inside);
                            x += 18.0;
                        }
                        let g = layout(p, &i.label, font.clone(), colour);
                        p.galley(pos2(x, row.center().y - g.size().y / 2.0), g, colour);
                        if let Some(h) = &i.hint {
                            // The key as a key cap (`<kbd class="tl-menu-hint">`), the same cap the main menus draw.
                            let cl = if i.enabled && resp.hovered() { CapLook::plain(pal) } else { CapLook::plain(pal) };
                            let cl = CapLook { text: with_alpha(cl.text, if i.enabled { 1.0 } else { 0.6 }), border: with_alpha(cl.border, if i.enabled { 1.0 } else { 0.6 }), ..cl };
                            paint_caps(p, std::slice::from_ref(h), row.right() - 8.0, row.center().y, look, cl);
                        }
                        if !i.enabled {
                            if let Some(w) = &i.why {
                                resp.tip(w.as_str());
                            }
                        } else if resp.clicked() {
                            outcome = Outcome::Picked(i.run.clone());
                        }
                    }
                    Entry::Slider(sl) => {
                        // The number it was dragged to is kept here, since the menu was drawn from the document as it was when it opened.
                        let key = Id::unique(("tl-menu-slider-value", sl.id.as_str()));
                        let now: f64 = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(sl.percent);
                        let inner = Rect::from_min_size(pos2(slot.left() + 12.0, slot.top() + 4.0), vec2(slot.width() - 24.0, SLIDER_H - 8.0));
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
                        let out = crate::app::controls::slider(&mut child, crate::app::controls::Skin::new(pal, look), ("tl-menu-slider", sl.id.as_str()), &sl.label, now, &crate::app::controls::SliderSpec::new(0.0, 100.0).accented(), &format!("{}%", now.round() as i64), true);
                    if let Some(v) = out.value {
                        ui.ctx().data_mut(|d| d.insert_temp(key, v));
                        let (set, v) = (sl.set.clone(), v);
                        outcome = Outcome::Live(Rc::new(move |store: &mut Store, hub: &Rc<Hub>| set(store, hub, v)));
                    }
                    }
                }
            }
        });
        let _ = Align2::LEFT_TOP;
    });
    if matches!(outcome, Outcome::Open) {
        let (pressed, esc, pos) = ctx.input(|i| (i.pointer.any_pressed(), i.key_pressed(egui::Key::Escape), i.pointer.interact_pos()));
        if esc || (pressed && pos.is_some_and(|p| !rect.contains(p))) {
            outcome = Outcome::Close;
        }
    }
    // A slider's dragged number is forgotten with the menu, so the next one opens at what the document says.
    if matches!(outcome, Outcome::Close | Outcome::Picked(_)) {
        for e in &menu.entries {
            if let Entry::Slider(sl) = e {
                ctx.data_mut(|d| d.remove_temp::<f64>(Id::unique(("tl-menu-slider-value", sl.id.as_str()))));
            }
        }
    }
    outcome
}

//! The tool rail on the screen (`ToolStrip.tsx` and the `.ui-tools` rules of `ui.css`): the grip, the Pixels | Vectors switch, the
//! groups with their names, one button for each tool or stack, the pull-out, carrying a tool to somewhere else on the rail, and the
//! edge you pull to change the width. Drawn from the theme tokens and icons; a pick sets the store's tool.

use std::collections::HashMap;
use crate::app::shell::pointer::PointerExt;
use std::time::{Duration, Instant};

use egui::epaint::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, CursorIcon, Id, Key, LayerId, Order, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use fl_doc::store::UiPatch;

use super::arrange::*;
use super::plan::{DocFacts, Plan, RailSettings, ToolTable, doc_facts, only_for, plan};
use super::stacks::*;
use super::width::*;
use crate::app::dock::lock::{Doing, LockKind};
use crate::app::dock::model::{ToolsPlace, Zone};
use crate::app::dock::ui::{Dock, Env, Skin};
use crate::app::dock::view::cr;
use crate::app::shell::prefs::Prefs;
use crate::app::shell::theme::{Look, font};
use crate::app::shell::widgets::{layout, shadow_shape, with_alpha};

/// How the rail sits: on a side of the work area, or floating over the canvas.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Side(Zone),
    Float,
}

impl Place {
    pub fn sideways(self) -> bool {
        matches!(self, Place::Side(Zone::Top | Zone::Bottom))
    }
    fn name(self) -> &'static str {
        match self {
            Place::Side(z) => z.name(),
            Place::Float => "float",
        }
    }
}

/// What a carried tool would do if let go here.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolDrop {
    Place(ToolPlace),
    Away,
}

/// What is marked while a tool is carried.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Before(String),
    After(String),
    Group(String),
    Gap(usize),
    Shelf,
}

#[derive(Clone, Debug)]
pub struct ToolDrag {
    pub id: String,
    pub pos: Pos2,
    pub drop: Option<ToolDrop>,
    pub mark: Option<Mark>,
}

/// A pull-out that is open: the button it came from, and what is in it.
#[derive(Clone, Debug)]
pub struct Fly {
    /// A folded group's id, or a stack's.
    pub unit: String,
    pub anchor: Rect,
}

/// The rail carried by its grip.
#[derive(Clone, Debug)]
pub struct Carry {
    pub grab: egui::Vec2,
    pub home: Option<Zone>,
    pub was: (ToolsPlace, f64, f64),
    pub at: (f64, f64),
    pub drop: Option<super::drop::RailDrop>,
    pub pos: Pos2,
}

/// The edge being pulled.
#[derive(Clone, Debug)]
pub struct Pull {
    pub start: f32,
    pub width: f64,
}

/// Where things are on the rail, as last drawn: what a carried tool lands on.
#[derive(Default, Clone)]
pub struct Hits {
    pub tools: Vec<(String, Rect, bool, String)>,
    pub groups: Vec<(String, Rect)>,
    pub gaps: Vec<(usize, Rect)>,
    pub shelf: Vec<Rect>,
}

pub struct RailUi {
    pub table: ToolTable,
    /// The tool each stack or folded group shows on its button: the one used last.
    pub front: HashMap<String, String>,
    pub fly: Option<Fly>,
    pub drag: Option<ToolDrag>,
    pub hold: Option<(String, Instant)>,
    pub held_fired: bool,
    pub pull: Option<Pull>,
    pub carry: Option<Carry>,
    pub hits: Hits,
    pub prev_hits: Hits,
    pub last_tool: String,
    /// The Change the tools panel is open (`view.toolbarBuilder`).
    pub editing: bool,
    /// Where the rail was drawn last (for the pull-out and the tips).
    pub nav: Option<Rect>,
    /// The line for a screen reader after a move; shown as a note too.
    pub note: String,
}

impl RailUi {
    pub fn new(table: ToolTable) -> RailUi {
        RailUi { table, front: HashMap::new(), fly: None, drag: None, hold: None, held_fired: false, pull: None, carry: None, hits: Hits::default(), prev_hits: Hits::default(), last_tool: String::new(), editing: false, nav: None, note: String::new() }
    }
}

fn settings(env: &mut Env) -> RailSettings {
    let p: &Prefs = &env.shell.prefs;
    let ch = &env.shell.prefs_win.choices;
    RailSettings {
        style: if p.tool_rail == crate::app::prefs::fields::ToolRail::Stacked { RailStyle::Stacked } else { RailStyle::Two },
        size: match crate::app::more6::screen::fit_tool_size(p.tool_size, crate::app::more6::screen::is_compact()) {
            crate::app::prefs::fields::ToolSize::Small => RailSize::Small,
            crate::app::prefs::fields::ToolSize::Medium => RailSize::Medium,
            crate::app::prefs::fields::ToolSize::Large => RailSize::Large,
        },
        names: p.tool_names,
        grey: p.tools_off_layer == crate::app::prefs::fields::OffLayer::Grey,
        share: ch.current_choice(STACK_SHARE_CHOICE).as_deref() != Some("apart"),
        click: if ch.current_choice(STACK_CLICK_CHOICE).as_deref() == Some("first") { StackClick::First } else { StackClick::Last },
    }
}

fn icon_px(size: RailSize) -> f32 {
    match size {
        RailSize::Small => 16.0,
        RailSize::Medium => 20.0,
        RailSize::Large => 25.0,
    }
}

impl Dock {
    /// What the rail is showing right now.
    pub fn rail_plan(&mut self, env: &mut Env, skin: &Skin) -> Plan {
        let set = settings(env);
        let sizes = rail_sizes(skin.look, set.size);
        let facts: DocFacts = doc_facts(&env.store.borrow());
        let m = self.model.borrow();
        let ws = m.state.workspace_id.clone();
        let user_tools = m.state.user.iter().find(|w| w.id == ws).and_then(|w| w.tools.clone());
        let only = facts.kind.as_deref().and_then(|k| only_for(&ws, user_tools.as_ref(), k));
        let saved = m.rail_of();
        plan(&self.rail.table, &facts, set, sizes, saved.as_deref(), only, &self.rail.front)
    }

    /// The arrangement of this workspace, put-away tools too.
    pub fn current_groups(&self) -> Vec<ToolGroup> {
        resolve_groups(self.model.borrow().rail_of().as_deref(), &self.rail.table.refs)
    }

    /// How much room the rail asks across when docked on a side: its width on the left and right, its height along the top and bottom.
    pub fn rail_extent(&mut self, env: &mut Env, skin: &Skin, zone: Zone) -> f32 {
        let set = settings(env);
        let s = rail_sizes(skin.look, set.size);
        if zone.horizontal() {
            let stacked = set.style == RailStyle::Stacked;
            return if stacked { (s.tool + if skin.look == Look::Cosy { 12.0 } else { 10.0 }) as f32 } else { (s.tool * 2.0 + s.pad) as f32 };
        }
        self.rail_width(set, &s) as f32
    }

    /// The width of the rail when it stands on a side or floats.
    fn rail_width(&self, set: RailSettings, s: &RailSizes) -> f64 {
        // On a small screen the rail starts four buttons across, unless a width was pulled to something else.
        let saved = self.model.borrow().rail_width_of();
        let saved = if saved.is_none() && crate::app::more6::screen::is_compact() { Some(crate::app::more6::screen::compact_rail_width(s)) } else { saved };
        rail_width_now(saved, s, set.style, set.names)
    }

    // ------------------------------------------------------------ drawing

    /// The rail docked on a side.
    pub fn draw_tool_rail(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, rect: Rect, zone: Zone) {
        let plan = self.rail_plan(env, skin);
        self.strip(ui, env, skin, &plan, rect, Place::Side(zone));
        if !zone.horizontal() {
            self.rail_splitter(ui, env, skin, &plan, rect, zone);
        }
    }

    /// The rail floating over the canvas, where `layout.tools` says (the window's own room is `win`).
    pub fn draw_tool_float(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, win: Rect) {
        let plan = self.rail_plan(env, skin);
        let t = self.model.borrow().layout().tools.clone();
        let set = plan.set;
        let w = self.rail_width(set, &plan.sizes) as f32;
        let left = (t.x as f32).min(win.right() - 110.0).max(win.left());
        let top = (t.y as f32).min(win.bottom() - 80.0).max(win.top());
        let max_h = (win.bottom() - top - 12.0).max(120.0);
        let h = self.rail_content_height(ui, skin, &plan, w).min(max_h);
        let rect = Rect::from_min_size(pos2(left, top), vec2(w, h));
        let layer = LayerId::new(Order::Middle, Id::new("dock-float-tools"));
        let mut child = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(rect));
        child.set_clip_rect(rect.expand(8.0));
        child.painter().add(shadow_shape(rect, skin.m.radius, &skin.pal.shadow));
        self.strip(&mut child, env, skin, &plan, rect, Place::Float);
    }

    /// How tall the rail is when it floats: all of its content, and the borders.
    fn rail_content_height(&mut self, ui: &Ui, skin: &Skin, plan: &Plan, width: f32) -> f32 {
        let l = self.strip_layout(ui, skin, plan, Place::Float, width, 0.0);
        l.main + 2.0
    }

    fn rail_splitter(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, plan: &Plan, rail: Rect, zone: Zone) {
        let locked = self.model.borrow().is_locked(LockKind::Tools);
        if locked {
            return;
        }
        let gap = skin.m.gap;
        let hit = gap.max(8.0);
        let ex = (hit - gap).max(0.0) / 2.0;
        let r = if zone == Zone::Left { Rect::from_min_max(pos2(rail.right() - ex - 2.0, rail.top()), pos2(rail.right() + gap + ex, rail.bottom())) } else { Rect::from_min_max(pos2(rail.left() - gap - ex, rail.top()), pos2(rail.left() + ex + 2.0, rail.bottom())) };
        let resp = ui.interact(r, Id::new("dock-rail-splitter"), Sense::click_and_drag());
        if resp.clicked() || resp.drag_started() {
            resp.request_focus();
        }
        let s = plan.sizes;
        let set = plan.set;
        let now = self.rail_width(set, &s);
        if resp.hovered() || resp.dragged() {
            crate::app::shell::pointer::set(ui.ctx(), crate::app::shell::pointer::Pointer::ColResize);
        }
        if resp.hovered() || resp.dragged() || resp.has_focus() {
            let grip = if skin.look == Look::Crisp { Rect::from_center_size(r.center(), vec2(2.0, r.height())) } else { Rect::from_center_size(r.center(), vec2(3.0, 44.0)) };
            ui.painter().rect_filled(grip, cr(if skin.look == Look::Crisp { 0.0 } else { 3.0 }), skin.pal.sunny);
        }
        if resp.hovered() && !resp.dragged() {
            self.tip(ui, &resp, "Resize the tool rail", Some("Drag to make it wider or narrower. Double-click to fit the group names."), &[]);
        }
        if resp.drag_started() {
            if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                self.rail.pull = Some(Pull { start: p.x, width: now });
            }
        }
        if let (Some(pull), true) = (self.rail.pull.clone(), resp.dragged()) {
            if let Some(p) = resp.interact_pointer_pos() {
                // A rail on the left grows when pulled right; on the right, when pulled left.
                let sign = if zone == Zone::Left { 1.0 } else { -1.0 };
                self.set_rail_width(pull.width + sign * (p.x - pull.start) as f64, plan, false);
            }
        }
        if resp.drag_stopped() && self.rail.pull.take().is_some() {
            self.model.borrow_mut().flush();
        }
        if resp.double_clicked() {
            self.fit_rail_names(plan);
        }
        // Arrows resize (Shift for bigger steps), Home and End go to the narrowest and widest, Enter fits the names.
        if resp.has_focus() {
            crate::app::dock::view::keep_arrows(ui, &resp);
            self.st.moving_now = true;
            let (grow, shrink) = if zone == Zone::Left { (Key::ArrowRight, Key::ArrowLeft) } else { (Key::ArrowLeft, Key::ArrowRight) };
            let step = if ui.input(|i| i.modifiers.shift) { RAIL_BIG_STEP } else { RAIL_STEP };
            let (g, sh, home, end, enter) = ui.input(|i| (i.num_presses(grow), i.num_presses(shrink), i.key_pressed(Key::Home), i.key_pressed(Key::End), i.key_pressed(Key::Enter)));
            if g > 0 {
                self.set_rail_width(now + step * g as f64, plan, true);
            } else if sh > 0 {
                self.set_rail_width(now - step * sh as f64, plan, true);
            } else if home {
                self.set_rail_width(0.0, plan, true);
            } else if end {
                self.set_rail_width(RAIL_MAX, plan, true);
            } else if enter {
                self.fit_rail_names(plan);
            }
        }
        let _ = env;
    }

    /// Sets the rail's width from a pull or a step. The natural width is kept as "no width" so the rail goes on following its style and
    /// button size (unless the workspace brings a width of its own: then the natural one has to be said out loud).
    pub fn set_rail_width(&mut self, px: f64, plan: &Plan, persist: bool) {
        if self.model.borrow().is_locked(LockKind::Tools) {
            return;
        }
        let (s, set) = (plan.sizes, plan.set);
        let chosen = chosen_rail_width(px, &s, set.style, set.names);
        let brought = {
            let m = self.model.borrow();
            m.default_rail_width_of(&m.state.workspace_id)
        };
        let to = chosen.or_else(|| brought.map(|_| natural_rail_width(&s, set.style, set.names)));
        self.model.borrow_mut().set_rail_width(to, persist);
    }

    /// Double-click on the edge: the width that shows every group name whole, or back to the usual one.
    pub fn fit_rail_names_now(&mut self, plan: &Plan) {
        self.fit_rail_names(plan);
    }

    fn fit_rail_names(&mut self, plan: &Plan) {
        let (s, set) = (plan.sizes, plan.set);
        if !set.names || plan.stacked() {
            return;
        }
        let wanted = plan.groups.iter().filter_map(|g| heading_of(g, &plan.groups)).map(|n| name_room(&n)).fold(0.0, f64::max);
        let now = self.rail_width(set, &s);
        let fit = fit_rail_width(wanted, &s, set.style, set.names);
        let usual = natural_rail_width(&s, set.style, set.names);
        self.set_rail_width(if now == fit { usual } else { fit }, plan, true);
    }

    // ------------------------------------------------------------ the strip itself

    fn strip(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, plan: &Plan, rect: Rect, place: Place) {
        let pal = &skin.pal;
        let cosy = skin.look == Look::Cosy;
        let radius = if cosy { skin.m.radius } else { 0.0 };
        // The frame. A floating rail has a gold-tinted border and its own shadow (drawn by the caller).
        if cosy && place != Place::Float {
            ui.painter().add(shadow_shape(rect, radius, &pal.shadow_small));
        }
        ui.painter().rect_filled(rect, cr(radius), pal.panel);
        let border = if place == Place::Float { mix(pal.sunny, pal.line, 0.45) } else { pal.line_soft };
        ui.painter().rect_stroke(rect, cr(radius), Stroke::new(1.0, border), StrokeKind::Inside);
        // While the tools are being changed the whole rail wears a gold outline.
        if self.rail.editing {
            ui.painter().rect_stroke(rect, cr(radius), Stroke::new(2.0, with_alpha(pal.sunny, 0.7)), StrokeKind::Inside);
        }
        self.rail.nav = Some(rect);
        let sideways = place.sideways();
        let inner = rect.shrink(1.0);
        // The strip's own right-click menu. It is made first, so what is drawn on it is above it and takes its own presses.
        let bg = ui.interact(rect, Id::new(("dock-rail-bg", place.name())), Sense::click());
        if bg.secondary_clicked() {
            let at = ui.input(|i| i.pointer.interact_pos()).unwrap_or(rect.center());
            self.rail_menu_at(at, plan, None, None);
        }
        let layout_info = self.strip_layout(ui, skin, plan, place, rect.width(), inner.height());
        let locked = self.model.borrow().is_locked(LockKind::Tools);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(if sideways { egui::Layout::left_to_right(egui::Align::Min) } else { egui::Layout::top_down(egui::Align::Min) }));
        child.set_clip_rect(inner.intersect(ui.clip_rect()));
        let area = if sideways { egui::ScrollArea::horizontal() } else { egui::ScrollArea::vertical() };
        let id = Id::new(("dock-rail-scroll", place.name()));
        let drawn: Vec<Item> = layout_info.items.clone();
        area.id_salt(id).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).auto_shrink([false, false]).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let size = if sideways { vec2(layout_info.main, inner.height()) } else { vec2(inner.width(), layout_info.main) };
            let (origin, _) = ui.allocate_exact_size(size, Sense::hover());
            let o = origin.min;
            for it in &drawn {
                self.paint_item(ui, env, skin, plan, it, o, place, locked, rect);
            }
        });
        // The pull-out hangs off the button it came from; the ghost follows the pointer.
        self.fly_ui(ui.ctx(), env, skin, plan, place);
        self.carried_ghost(ui.ctx(), env, skin, plan);
        self.builder_ui(ui.ctx(), env, skin, plan, rect, place);
    }

    /// Where everything goes, measured from the top left of the rail's inside (or, sideways, along its length).
    pub fn strip_layout(&mut self, ui: &Ui, skin: &Skin, plan: &Plan, place: Place, outer_w: f32, cross: f32) -> StripLayout {
        let s = plan.sizes;
        let (tool, gap) = (s.tool as f32, s.gap as f32);
        let cosy = skin.look == Look::Cosy;
        let sideways = place.sideways();
        let stacked = plan.stacked();
        let flex_gap = gap;
        let locked = self.model.borrow().is_locked(LockKind::Tools);
        let inner_w = outer_w - 2.0;
        let width = if sideways { 0.0 } else { outer_w as f64 };
        let pulled = !sideways && matches!(place, Place::Side(_)) && self.model.borrow().rail_width_of().is_some();
        // The switch shows its words when the rail has the room for them; narrower it shows two icons, never a word cut short.
        let switch_short = !sideways && width < switch_room(skin.look);
        let show_heads = plan.set.names && !sideways && (!stacked || pulled);
        let cols = if stacked { 1 } else if pulled { across_for(width, &s, plan.set.style) } else { 2 };
        let mut items: Vec<Item> = Vec::new();
        let mut y = if sideways { 2.0 } else if cosy { 8.0 } else { 6.0 };
        let pad_main = y;
        let _ = pad_main;
        let font_head = font(skin.look, 800, 10.0);
        // The grip.
        if !locked {
            if sideways {
                items.push(Item::Grip { rect: Rect::from_min_size(pos2(y, 0.0), vec2(16.0, cross)) });
                y += 16.0 - 2.0;
            } else {
                y -= 4.0;
                let docked_left = place == Place::Side(Zone::Left);
                let docked_right = place == Place::Side(Zone::Right);
                let w = if docked_left || docked_right { inner_w - 8.0 } else { inner_w };
                let x = if docked_right { inner_w - w } else { 0.0 };
                items.push(Item::Grip { rect: Rect::from_min_size(pos2(x, y), vec2(w, 16.0)) });
                y += 16.0 - 2.0 + flex_gap;
            }
        } else if !sideways {
            // No handle: the first thing starts a flex gap after the padding.
        }
        // The switch.
        if let Some(kind) = plan.kind.as_deref() {
            if sideways {
                let w = tool - 8.0 + 4.0 + 2.0;
                let h = 2.0 * (22.0 + 2.0) + 4.0 + 2.0 - 2.0;
                items.push(Item::Switch { rect: Rect::from_min_size(pos2(y + 2.0, ((cross - h) / 2.0).max(0.0)), vec2(w, h)), icons: true });
                y += 2.0 + w + 6.0;
            } else if switch_short {
                let w = tool - 8.0 + 4.0 + 2.0;
                let h = 2.0 * (26.0) + 2.0 + 4.0 + 2.0;
                items.push(Item::Switch { rect: Rect::from_min_size(pos2((inner_w - w) / 2.0, y + 2.0), vec2(w, h)), icons: true });
                y += 2.0 + h + 4.0 + flex_gap;
            } else {
                let h = 14.4 + 8.0 + 4.0 + 2.0;
                items.push(Item::Switch { rect: Rect::from_min_size(pos2(4.0, y + 2.0), vec2(inner_w - 8.0, h)), icons: false });
                y += 2.0 + h + 4.0 + flex_gap;
            }
            let _ = kind;
        }
        // The groups.
        let n = plan.groups.len();
        let box_pad = 2.0f32;
        for (gi, g) in plan.groups.iter().enumerate() {
            let folded = stacked || g.fold;
            // The gap between groups.
            if gi > 0 {
                let carrying = self.rail.drag.is_some() || self.rail.editing;
                let thick = if carrying { if stacked && !sideways { 14.0 } else { 16.0 } } else if stacked && !sideways { 7.0 } else { 9.0 };
                let r = if sideways { Rect::from_min_size(pos2(y, cross * 0.1), vec2(thick, cross * 0.8)) } else { Rect::from_min_size(pos2(0.0, y), vec2(inner_w, thick)) };
                items.push(Item::Gap { rect: r, at: gi });
                y += thick;
            }
            if !sideways && self.rail.editing {
                // While the tools are being changed every group has a name button and a fold button, named or not.
                let hh = 24.0;
                items.push(Item::EditHead { rect: Rect::from_min_size(pos2(0.0, y), vec2(inner_w, hh)), gid: g.id.clone(), name: heading_of(g, &plan.groups), folded });
                y += hh;
            } else if !sideways && show_heads {
                if let Some(h) = heading_of(g, &plan.groups) {
                    let off = if plan.set.grey { 0 } else { off_in_group(&plan.whole, g, plan) };
                    let g_text = head_galley(ui, &h, &font_head, skin.pal.faint, (inner_w - 16.0).max(10.0));
                    let hh = g_text.size().y + 4.0;
                    items.push(Item::Head { rect: Rect::from_min_size(pos2(0.0, y), vec2(inner_w, hh)), text: h, off });
                    y += hh;
                }
            }
            if folded {
                let r = Rect::from_min_size(pos2(((inner_w - tool) / 2.0).floor(), y + box_pad), vec2(tool, tool));
                items.push(Item::Unit { rect: r, unit: RailUnit { id: g.id.clone(), tools: g.tools.clone(), stack: false }, gid: g.id.clone(), folded: true });
                y += tool + 2.0 * box_pad;
                continue;
            }
            let units = rail_units(&g.tools, g.stacks.as_deref(), plan.set.share);
            if sideways {
                let rows = 2usize;
                let cols_n = units.len().div_ceil(rows);
                let w = cols_n as f32 * tool + (cols_n.saturating_sub(1)) as f32 * gap + 2.0 * box_pad;
                let h = rows as f32 * tool + (rows - 1) as f32 * gap + 2.0 * box_pad;
                let top = ((cross - h) / 2.0).max(0.0);
                let gr = Rect::from_min_size(pos2(y, top), vec2(w, h));
                items.push(Item::Group { rect: gr, gid: g.id.clone() });
                for (i, u) in units.iter().enumerate() {
                    let (c, r) = (i / rows, i % rows);
                    items.push(Item::Unit { rect: Rect::from_min_size(pos2(y + box_pad + c as f32 * (tool + gap), top + box_pad + r as f32 * (tool + gap)), vec2(tool, tool)), unit: u.clone(), gid: g.id.clone(), folded: false });
                }
                y += w;
            } else {
                let rows = units.len().div_ceil(cols.max(1));
                let across = cols.min(units.len().max(1));
                let w = across as f32 * tool + (across.saturating_sub(1)) as f32 * gap + 2.0 * box_pad;
                let h = rows as f32 * tool + (rows.saturating_sub(1)) as f32 * gap + 2.0 * box_pad;
                let left = ((inner_w - w) / 2.0).max(0.0).floor();
                let gr = Rect::from_min_size(pos2(left, y), vec2(w, h));
                items.push(Item::Group { rect: gr, gid: g.id.clone() });
                for (i, u) in units.iter().enumerate() {
                    let (r, c) = (i / cols.max(1), i % cols.max(1));
                    items.push(Item::Unit { rect: Rect::from_min_size(pos2(left + box_pad + c as f32 * (tool + gap), y + box_pad + r as f32 * (tool + gap)), vec2(tool, tool)), unit: u.clone(), gid: g.id.clone(), folded: false });
                }
                y += h;
            }
        }
        // While tools are carried, the end of the rail is a gap too, so a tool can start a group of its own there.
        if (self.rail.drag.is_some() || self.rail.editing) && n > 0 {
            let thick = 22.0;
            let r = if sideways { Rect::from_min_size(pos2(y, cross * 0.1), vec2(thick, cross * 0.8)) } else { Rect::from_min_size(pos2(0.0, y), vec2(inner_w, thick)) };
            items.push(Item::Gap { rect: r, at: n });
            y += thick;
        }
        // The chip that says tools are put away.
        if plan.away_count > 0 {
            if sideways {
                y += 4.0;
                let w = 44.0;
                items.push(Item::Away { rect: Rect::from_min_size(pos2(y, ((cross - 22.0) / 2.0).max(0.0)), vec2(w, 22.0)) });
                y += w;
            } else {
                y += 4.0 + flex_gap;
                let w = 44.0;
                items.push(Item::Away { rect: Rect::from_min_size(pos2(((inner_w - w) / 2.0).floor(), y), vec2(w, 22.0)) });
                y += 22.0;
            }
        }
        let end = if sideways { 8.0 } else if cosy { 8.0 } else { 6.0 };
        StripLayout { items, main: y + end }
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 * t + y as f32 * (1.0 - t)).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// How many of a group's tools are waiting for another kind of layer.
fn off_in_group(whole: &[ToolGroup], g: &ToolGroup, plan: &Plan) -> usize {
    let tools = whole.iter().find(|w| w.id == g.id).map_or(&g.tools, |w| &w.tools);
    tools.iter().filter(|t| plan.waiting.iter().any(|w| &w.id == *t)).count()
}

fn head_galley(ui: &Ui, text: &str, f: &egui::FontId, c: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple_format(text.to_uppercase(), TextFormat { font_id: f.clone(), color: c, extra_letter_spacing: 0.6, line_height: Some(12.5), ..Default::default() });
    job.wrap = TextWrapping { max_width: width, max_rows: 2, break_anywhere: false, overflow_character: Some('\u{2026}') };
    ui.painter().layout_job(job)
}

#[derive(Clone, Debug)]
pub enum Item {
    Grip { rect: Rect },
    Switch { rect: Rect, icons: bool },
    Gap { rect: Rect, at: usize },
    Head { rect: Rect, text: String, off: usize },
    /// The name and fold buttons that stand in for a group's heading while the tools are being changed.
    EditHead { rect: Rect, gid: String, name: Option<String>, folded: bool },
    Group { rect: Rect, gid: String },
    Unit { rect: Rect, unit: RailUnit, gid: String, folded: bool },
    Away { rect: Rect },
}

pub struct StripLayout {
    pub items: Vec<Item>,
    /// How long the content is along the rail.
    pub main: f32,
}

// ---------------------------------------------------------------- painting what the layout placed

impl Dock {
    #[allow(clippy::too_many_arguments)]
    fn paint_item(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, plan: &Plan, it: &Item, o: Pos2, place: Place, locked: bool, strip: Rect) {
        let pal = &skin.pal;
        let off = o.to_vec2();
        let sideways = place.sideways();
        match it {
            Item::Grip { rect } => {
                let r = rect.translate(off);
                let resp = ui.interact(r, Id::new(("dock-rail-grip", place.name())), Sense::click_and_drag());
                let col = if resp.hovered() || resp.dragged() { pal.text } else { pal.faint };
                let c = r.center();
                // Two columns of three dots, turned to lie across a rail that stands up.
                for (dx, dy) in [(-3.0f32, -3.0f32), (3.0, -3.0), (-3.0, 0.0), (3.0, 0.0), (-3.0, 3.0), (3.0, 3.0)] {
                    let p = if sideways { c + vec2(dx * 0.6, dy * 0.9) } else { c + vec2(dy * 1.0, dx * 0.6) };
                    ui.painter().circle_filled(p, 0.9, col);
                }
                if resp.hovered() && self.rail.carry.is_none() {
                    ui.ctx().set_cursor_icon(CursorIcon::Grab);
                    self.tip(ui, &resp, "Move the tools", Some("Drag to dock them on any side, or onto the canvas to float them. Let go anywhere else and they go back. Right-click for more."), &[]);
                }
                if resp.drag_started() && !self.rail_edge_press(ui, place, strip) {
                    if self.model.borrow().is_locked(LockKind::Tools) {
                        env.shell.say(crate::app::dock::lock::locked_reason(LockKind::Tools, Doing::Move));
                    } else {
                        let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(r.center());
                        self.begin_rail_carry(ui, press, r);
                    }
                }
                if resp.has_focus() {
                    crate::app::dock::view::keep_arrows(ui, &resp);
                    self.st.moving_now = true;
                }
                if resp.has_focus() && place == Place::Float {
                    let step = if ui.input(|i| i.modifiers.shift) { 64.0 } else { 16.0 };
                    let d = ui.input(|i| {
                        if i.key_pressed(Key::ArrowLeft) { Some((-step, 0.0) ) } else if i.key_pressed(Key::ArrowRight) { Some((step, 0.0)) } else if i.key_pressed(Key::ArrowUp) { Some((0.0, -step)) } else if i.key_pressed(Key::ArrowDown) { Some((0.0, step)) } else { None }
                    });
                    if let Some((dx, dy)) = d {
                        let t = self.model.borrow().layout().tools.clone();
                        self.model.borrow_mut().place_tools(ToolsPlace::Float, Some(((t.x + dx).max(0.0), (t.y + dy).max(0.0))), true);
                    }
                }
                if resp.secondary_clicked() {
                    let at = ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.center());
                    self.rail_menu_at(at, plan, None, None);
                }
            }
            Item::Switch { rect, icons } => self.paint_switch(ui, env, skin, plan, rect.translate(off), *icons, sideways),
            Item::Gap { rect, at } => {
                let r = rect.translate(off);
                self.rail.hits.gaps.push((*at, r));
                let carrying = self.rail.drag.is_some();
                // While the tools are being changed every divider has a gold + on it, and an end one for a group of its own.
                let editing = self.rail.editing;
                let on = matches!(self.rail.drag.as_ref().and_then(|d| d.mark.as_ref()), Some(Mark::Gap(a)) if a == at);
                let (col, thick) = if on { (pal.sunny_deep, 4.0) } else if carrying { (mix(pal.sunny, pal.line, 0.45), 1.0) } else if editing { (mix(pal.sunny, pal.line, 0.55), 1.0) } else { (pal.line, 1.0) };
                let lift = carrying || editing;
                let line = if sideways {
                    let x = r.left() + if on { 6.0 } else if lift { 7.0 } else { 4.0 };
                    Rect::from_min_max(pos2(x, r.top() + r.height() * 0.14 / 0.8 * 0.0 + r.height() * 0.1), pos2(x + thick, r.bottom() - r.height() * 0.1))
                } else {
                    let y = r.top() + if on { 6.0 } else if lift { 7.0 } else { 4.0 };
                    Rect::from_min_max(pos2(r.left() + r.width() * 0.14, y), pos2(r.right() - r.width() * 0.14, y + thick))
                };
                ui.painter().rect_filled(line, cr(if on { 2.0 } else { 0.0 }), col);
                if editing {
                    let c = if sideways { pos2(r.left() + 8.0, r.center().y) } else { pos2(r.center().x, r.top() + 8.0) };
                    ui.painter().circle_filled(c, 7.0, pal.sunny_deep);
                    let plus = font(skin.look, 900, 12.0);
                    let g = layout(ui.painter(), "+", plus, pal.chosen_fg);
                    ui.painter().galley(c - g.size() / 2.0, g, Color32::PLACEHOLDER);
                }
                if !carrying {
                    let resp = ui.interact(r, Id::new(("dock-rail-gap", *at)), Sense::click()).hand();
                    if resp.double_clicked() {
                        if let Some(g) = plan.groups.get(*at) {
                            self.ask_group_name(&g.id);
                        }
                    }
                    if resp.secondary_clicked() {
                        if let Some(g) = plan.groups.get(*at) {
                            let at_p = ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.center());
                            self.rail_menu_at(at_p, plan, None, Some(&g.id));
                        }
                    }
                    if resp.hovered() {
                        if let Some(g) = plan.groups.get(*at) {
                            let name = if editing { "A new group goes here".to_string() } else { heading_of(g, &plan.groups).unwrap_or_else(|| group_name(g, &plan.groups)) };
                            let desc = if editing { "Drag a tool onto the +, or click a tool and choose Start a new group here." } else if locked { "Locked in place. Right-click for more." } else { "Double-click to rename this group. Right-click for more." };
                            self.tip(ui, &resp, &name, Some(desc), &[]);
                        }
                    }
                }
            }
            Item::Head { rect, text, off: n_off } => {
                let r = rect.translate(off);
                let g = head_galley(ui, text, &font(skin.look, 800, 10.0), pal.faint, (r.width() - 16.0).max(10.0));
                ui.painter().galley(pos2(r.left() + 8.0, r.top() + 3.0), g.clone(), Color32::PLACEHOLDER);
                if *n_off > 0 {
                    let word = format!("{} {}", n_off, if plan.set.grey { "grey" } else { "off" });
                    let gg = layout(ui.painter(), &word, font(skin.look, 800, 9.0), pal.text);
                    let chip = Rect::from_min_size(pos2(r.left() + 8.0 + g.size().x + 6.0, r.top() + 3.0 + 1.0), vec2(gg.size().x + 10.0, 12.0));
                    ui.painter().rect_filled(chip, crate::app::shell::theme::control_radius(), pal.hover_bg);
                    ui.painter().galley(pos2(chip.left() + 5.0, chip.center().y - gg.size().y / 2.0), gg, Color32::PLACEHOLDER);
                }
                let resp = ui.interact(r, Id::new(("dock-rail-head", text.as_str())), Sense::click()).hand();
                if resp.double_clicked() {
                    if let Some(g) = plan.groups.iter().find(|g| heading_of(g, &plan.groups).as_deref() == Some(text.as_str())) {
                        self.ask_group_name(&g.id);
                    }
                }
            }
            Item::EditHead { rect, gid, name, folded } => {
                let r = rect.translate(off);
                let fold_r = Rect::from_center_size(pos2(r.right() - 4.0 - 10.0, r.center().y + 1.0), vec2(20.0, 20.0));
                let name_r = Rect::from_min_max(pos2(r.left() + 6.0, fold_r.top()), pos2(fold_r.left() - 2.0, fold_r.bottom()));
                let nresp = ui.interact(name_r, Id::new(("dock-rail-name", gid.as_str())), Sense::click()).hand();
                if nresp.hovered() {
                    ui.painter().rect_filled(name_r, crate::app::shell::theme::control_radius(), pal.hover_bg);
                }
                let text_w = (name_r.width() - 8.0).max(10.0);
                let galley = match name {
                    Some(n) => head_galley(ui, n, &font(skin.look, 800, 10.0), if nresp.hovered() { pal.text } else { pal.muted }, text_w),
                    None => layout(ui.painter(), "Name it", font(skin.look, 700, 10.0), pal.faint),
                };
                let ty = (name_r.center().y - galley.size().y / 2.0).max(name_r.top());
                ui.painter().with_clip_rect(name_r).galley(pos2(name_r.left() + 4.0, ty), galley, Color32::PLACEHOLDER);
                if nresp.hovered() {
                    self.tip(ui, &nresp, "Name this group", Some("Type a name. Leave it empty and the group is just a divider."), &[]);
                }
                if nresp.clicked() {
                    self.ask_group_name(gid);
                }
                // Folding is the rail style's job when every group is one button.
                let stacked = plan.stacked();
                let fresp = ui.interact(fold_r, Id::new(("dock-rail-fold", gid.as_str())), Sense::click()).hand();
                if *folded {
                    ui.painter().rect_filled(fold_r, crate::app::shell::theme::control_radius(), pal.chosen_bg);
                } else if fresp.hovered() && !stacked {
                    ui.painter().rect_filled(fold_r, crate::app::shell::theme::control_radius(), pal.hover_bg);
                }
                let fcol = if *folded { pal.chosen_fg } else if fresp.hovered() && !stacked { pal.text } else { pal.faint };
                let fcol = if stacked { with_alpha(fcol, 0.4) } else { fcol };
                env.shell.icons_mut().paint_at(ui, if *folded { "chevron-right" } else { "chevron-down" }, fold_r.center(), 14.0, fcol);
                if fresp.hovered() {
                    let (t, d) = if stacked { ("Every group is one button", "Rail style is One per group. Choose Every tool to fold only some.") } else if *folded { ("Open this group out", "The rest of the group waits behind the button. Press and hold it to reach them.") } else { ("Fold into one button", "The rest of the group waits behind the button. Press and hold it to reach them.") };
                    self.tip(ui, &fresp, t, Some(d), &[]);
                }
                if fresp.clicked() && !stacked {
                    let (gid, fold) = (gid.clone(), !*folded);
                    self.run_rail_act(env.shell, super::menus::RailAct::Fold(gid, fold));
                }
            }
            Item::Group { rect, gid } => {
                let r = rect.translate(off);
                self.rail.hits.groups.push((gid.clone(), r));
                if matches!(self.rail.drag.as_ref().and_then(|d| d.mark.as_ref()), Some(Mark::Group(g)) if g == gid) {
                    dashed_outline(ui, r, Stroke::new(2.0, pal.sunny_deep));
                }
            }
            Item::Unit { rect, unit, gid, folded } => self.paint_unit(ui, env, skin, plan, rect.translate(off), unit, gid, *folded, place, locked),
            Item::Away { rect } => {
                let r = rect.translate(off);
                let resp = ui.interact(r, Id::new("dock-rail-away"), Sense::click()).hand();
                self.rail.hits.shelf.push(r);
                let on = matches!(self.rail.drag.as_ref().and_then(|d| d.mark.as_ref()), Some(Mark::Shelf));
                if resp.hovered() || on {
                    ui.painter().rect_filled(r, cr(11.0), pal.hover_bg);
                }
                ui.painter().rect_stroke(r, cr(11.0), Stroke::new(1.0, if on { pal.sunny_deep } else { pal.line }), StrokeKind::Inside);
                let col = if resp.hovered() { pal.text } else { pal.faint };
                env.shell.icons_mut().paint_at(ui, "eye-off", pos2(r.left() + 13.0, r.center().y), 14.0, col);
                let g = layout(ui.painter(), &plan.away_count.to_string(), font(skin.look, 800, skin.m.fs_small), col);
                ui.painter().galley(pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                if resp.hovered() {
                    self.tip(ui, &resp, &format!("{} put away", plan.away_count), Some("Press to see them and bring any back."), &[]);
                }
                if resp.clicked() {
                    // The panel that changes the tools has the shelf: the tools come back from it.
                    self.rail.editing = true;
                }
            }
        }
    }

    fn rail_edge_press(&self, ui: &Ui, place: Place, strip: Rect) -> bool {
        let Some(p) = ui.input(|i| i.pointer.press_origin()) else { return false };
        let side = match place {
            Place::Side(z) => ToolsPlace::Zone(z),
            Place::Float => ToolsPlace::Float,
        };
        super::drop::in_rail_edge(p.x as f64, strip.left() as f64, strip.right() as f64, side, 6.0)
    }

    fn paint_switch(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, plan: &Plan, r: Rect, icons: bool, sideways: bool) {
        let pal = &skin.pal;
        let kind = plan.kind.as_deref().unwrap_or("vector");
        // What the next stroke will be: the side you pressed on this layer, or else the layer's own kind.
        let drawn = if matches!(kind, "pixel" | "vector") { env.store.try_borrow().ok().and_then(|s| crate::app::draw::anywhere::draw_kind_now(&s)) } else { None };
        let lit = match drawn.as_deref().unwrap_or(kind) {
            "pixel" => Some("pixel"),
            "vector" => Some("vector"),
            _ => None,
        };
        let has_off = !plan.waiting.is_empty() && !plan.set.grey;
        let alert = false;
        let border = if alert { pal.sunny_deep } else if has_off { pal.muted } else { pal.line };
        ui.painter().rect_stroke(r, cr(10.0), Stroke::new(1.0, border), StrokeKind::Inside);
        if alert {
            ui.painter().rect_filled(r.shrink(1.0), cr(9.0), with_alpha(pal.sunny, 0.14));
        }
        let inner = r.shrink(3.0);
        let sides = [("pixel", "Pixels"), ("vector", "Vectors")];
        for (i, (side, word)) in sides.iter().enumerate() {
            let br = if icons && !sideways {
                let h = (inner.height() - 2.0) / 2.0;
                Rect::from_min_size(pos2(inner.left(), inner.top() + i as f32 * (h + 2.0)), vec2(inner.width(), h))
            } else if icons {
                let h = (inner.height() - 2.0) / 2.0;
                Rect::from_min_size(pos2(inner.left(), inner.top() + i as f32 * (h + 2.0)), vec2(inner.width(), h))
            } else {
                let w = (inner.width() - 2.0) / 2.0;
                Rect::from_min_size(pos2(inner.left() + i as f32 * (w + 2.0), inner.top()), vec2(w, inner.height()))
            };
            let on = lit == Some(*side);
            let resp = ui.interact(br, Id::new(("dock-rail-side", *side)), Sense::click()).hand();
            if on {
                if skin.look == Look::Cosy {
                    ui.painter().rect_filled(br.translate(vec2(0.0, 2.0)), crate::app::shell::theme::control_radius(), with_alpha(pal.sunny_deep, 0.7));
                }
                ui.painter().rect_filled(br, crate::app::shell::theme::control_radius(), pal.chosen_bg);
            } else if resp.hovered() {
                ui.painter().rect_filled(br, crate::app::shell::theme::control_radius(), pal.hover_bg);
            }
            let col = if on { pal.chosen_fg } else if resp.hovered() { pal.text } else { pal.muted };
            if icons {
                env.shell.icons_mut().paint_at(ui, side, br.center(), 14.0, col);
            } else {
                let g = layout(ui.painter(), word, font(skin.look, 800, skin.m.fs_small), col);
                ui.painter().galley(br.center() - g.size() / 2.0, g, Color32::PLACEHOLDER);
            }
            if resp.hovered() {
                let desc = if on { "This is the layer you are drawing on.".to_string() } else { format!("Press {word} to go to a {side} layer.") };
                self.tip(ui, &resp, &format!("{word}{}", if on && !plan.layer_name.is_empty() { format!(" \"{}\"", plan.layer_name) } else { String::new() }), Some(&desc), &[]);
            }
            if resp.clicked() && !on {
                // Pressing a side says what the next stroke is (it makes the other half when it lands), or goes to that kind's layer.
                env.shell.request(&format!("layers.draw.{side}"));
            }
        }
    }

    /// Goes to the top layer of a kind and picks it. With none, says so (a layer you did not ask for would be an odd surprise).
    pub fn go_to_kind(&mut self, env: &mut Env, kind: &str) -> bool {
        let target = {
            let st = env.store.borrow();
            fl_doc::doc::layers(st.doc()).iter().rev().find(|l| l.get("kind").and_then(serde_json::Value::as_str).unwrap_or("vector") == kind).map(|l| (l.get("id").and_then(serde_json::Value::as_str).unwrap_or("").to_string(), l.get("name").and_then(serde_json::Value::as_str).unwrap_or("").to_string()))
        };
        match target {
            Some((id, name)) => {
                env.store.borrow_mut().set_ui(UiPatch { active_layer_id: Some(Some(id)), ..Default::default() });
                env.shell.say(format!("Now on the {kind} layer \"{name}\"."));
                true
            }
            None => {
                env.shell.say(format!("There is no {kind} layer yet. Add one with New {kind} layer in the Layers menu, then go to it."));
                false
            }
        }
    }

    /// Picks a tool. One that does not work on this kind of layer takes you to a layer it does work on.
    pub fn choose_tool(&mut self, env: &mut Env, plan: &Plan, id: &str) {
        if plan.off.contains(id) {
            if let Some(t) = self.rail.table.by_id.get(id).cloned() {
                let needs = if t.layers.iter().any(|l| l == "pixel") && !t.layers.iter().any(|l| l == "vector") { "pixel" } else { "vector" };
                if !self.go_to_kind(env, needs) {
                    return;
                }
            }
        }
        env.store.borrow_mut().set_ui(UiPatch { tool: Some(id.to_string()), ..Default::default() });
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_unit(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, plan: &Plan, r: Rect, unit: &RailUnit, gid: &str, folded: bool, place: Place, locked: bool) {
        let pal = &skin.pal;
        let cosy = skin.look == Look::Cosy;
        let more = unit.tools.len() > 1;
        let multi = folded || unit.stack;
        // The tool the button stands for.
        let click = if folded { None } else { Some(plan.set.click) };
        let remembered = self.rail.front.get(&unit.id).cloned();
        let front = front_of_unit(&unit.tools, &plan.current, remembered.as_deref(), &plan.off, click);
        let Some(tool) = self.rail.table.by_id.get(&front).cloned() else { return };
        let is_off = plan.off.contains(&front);
        let chosen = unit.tools.iter().any(|t| *t == plan.current);
        let id = Id::new(("dock-rail-tool", unit.id.as_str(), gid));
        let resp = ui.interact(r, id, Sense::click_and_drag());
        // A quest step can point at the tool.
        for t in &unit.tools {
            crate::app::quests::targets::note(ui.ctx(), &format!("cmd:tools.{t}"), r);
        }
        if crate::app::quests::targets::take_tool_in_view(ui.ctx(), &unit.tools) {
            ui.scroll_to_rect(r.expand(8.0), None);
        }
        let lifted = self.rail.drag.as_ref().is_some_and(|d| d.id == front);
        // Where it is for the carried tool to land on.
        if !multi || unit.tools.len() == 1 {
            self.rail.hits.tools.push((unit.tools[0].clone(), r, !place.sideways(), gid.to_string()));
        }
        let hov = resp.hovered() && self.rail.drag.is_none() && !is_off;
        let lift = if hov { -1.0 } else { 0.0 };
        let rr = r.translate(vec2(0.0, lift));
        let radius = if cosy { (skin.m.radius - 2.0).max(0.0) } else { skin.m.radius_small };
        let alpha = if is_off { 0.45 } else if lifted { 0.35 } else { 1.0 };
        let (bg, fg) = if chosen { (Some(pal.chosen_bg), pal.chosen_fg) } else if hov { (Some(pal.hover_bg), pal.text) } else if is_off { (None, pal.faint) } else { (None, pal.muted) };
        if chosen && cosy {
            ui.painter().rect_filled(rr.translate(vec2(0.0, 2.0)), cr(radius), with_alpha(pal.sunny_deep, 0.7 * alpha));
        }
        if let Some(bg) = bg {
            ui.painter().rect_filled(rr, cr(radius), with_alpha(bg, alpha));
        }
        env.shell.icons_mut().paint_at(ui, &tool.icon, rr.center(), icon_px(plan.set.size), with_alpha(fg, alpha));
        if more {
            // The corner mark that says there is more behind the button.
            let c = rr.right_bottom() - vec2(3.0, 3.0);
            ui.painter().add(Shape::convex_polygon(vec![c, c - vec2(6.0, 0.0), c - vec2(0.0, 6.0)], with_alpha(fg, 0.55 * alpha), Stroke::NONE));
        }
        // A tool carried over this one: a bar before or after it.
        if let Some(m) = self.rail.drag.as_ref().and_then(|d| d.mark.as_ref()) {
            let bar = |before: bool| -> Rect {
                if place.sideways() {
                    if before { Rect::from_min_max(pos2(r.left() + 3.0, r.top() - 4.0), pos2(r.right() - 3.0, r.top() - 1.0)) } else { Rect::from_min_max(pos2(r.left() + 3.0, r.bottom() + 1.0), pos2(r.right() - 3.0, r.bottom() + 4.0)) }
                } else if before {
                    Rect::from_min_max(pos2(r.left() - 4.0, r.top() + 3.0), pos2(r.left() - 1.0, r.bottom() - 3.0))
                } else {
                    Rect::from_min_max(pos2(r.right() + 1.0, r.top() + 3.0), pos2(r.right() + 4.0, r.bottom() - 3.0))
                }
            };
            match m {
                Mark::Before(t) if *t == unit.tools[0] && !multi => {
                    ui.painter().rect_filled(bar(true), cr(2.0), pal.sunny_deep);
                }
                Mark::After(t) if *t == unit.tools[0] && !multi => {
                    ui.painter().rect_filled(bar(false), cr(2.0), pal.sunny_deep);
                }
                _ => {}
            }
            if let Mark::Group(g) = m {
                if folded && g == gid {
                    dashed_outline(ui, r.shrink(1.0), Stroke::new(2.0, pal.sunny_deep));
                }
            }
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(rr.expand(1.0), cr(radius), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
        }
        // The tip: the name, the reason when it is greyed, the key.
        if resp.hovered() && self.rail.drag.is_none() && self.rail.fly.is_none() {
            let keys = env.shell.registry.get_command(&format!("tools.{front}")).map(|c| env.shell.caps(&c)).unwrap_or_default();
            let title = if folded { format!("{}, in {}", tool.label, group_name_of(plan, gid)) } else if unit.stack { format!("{}, with {} more", tool.label, unit.tools.len() - 1) } else { tool.label.clone() };
            let desc = if is_off { why_off(Some(&tool.label), &tool.layers, plan.kind.as_deref()) } else if more { "Press and hold to pick another tool from this button.".to_string() } else { tool.help.clone().map(|_| String::new()).unwrap_or_default() };
            self.tip(ui, &resp, &title, if desc.is_empty() { None } else { Some(&desc) }, &keys);
        }

        // Pressing: a click picks; press and hold (or right click) on a button with more opens the pull-out; carrying lifts the tool.
        if more && resp.is_pointer_button_down_on() && self.rail.drag.is_none() {
            match &self.rail.hold {
                Some((u, t)) if *u == unit.id => {
                    if t.elapsed() >= Duration::from_millis(420) && !self.rail.held_fired {
                        self.rail.held_fired = true;
                        self.rail.fly = Some(Fly { unit: unit.id.clone(), anchor: r });
                    } else if !self.rail.held_fired {
                        ui.ctx().request_repaint_after(Duration::from_millis(60));
                    }
                }
                _ => {
                    self.rail.hold = Some((unit.id.clone(), Instant::now()));
                    self.rail.held_fired = false;
                    ui.ctx().request_repaint_after(Duration::from_millis(430));
                }
            }
        }
        if resp.clicked() {
            if self.rail.held_fired {
                self.rail.held_fired = false;
            } else if self.rail.fly.is_none() {
                self.choose_tool(env, plan, &front);
            }
        }
        if !resp.is_pointer_button_down_on() && self.rail.hold.as_ref().is_some_and(|(u, _)| *u == unit.id) {
            self.rail.hold = None;
        }
        if resp.secondary_clicked() {
            let at = ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.center());
            if more {
                self.rail.fly = Some(Fly { unit: unit.id.clone(), anchor: r });
            } else {
                self.rail_menu_at(at, plan, Some(&front), None);
            }
        }
        if resp.drag_started() && !more {
            if locked {
                env.shell.say(crate::app::dock::lock::locked_reason(LockKind::Tools, Doing::Arrange));
            } else {
                self.rail.drag = Some(ToolDrag { id: front.clone(), pos: ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.center()), drop: None, mark: None });
                // A tool carried toward the page opens the tool wheel to drop it on (`wheel/edit.rs`).
                crate::app::wheel::edit::start(ui.ctx(), crate::app::wheel::edit::Payload::Tool(front.clone()));
            }
        }
    }

    /// While a tool is carried: what is under the pointer, and letting go.
    pub fn follow_tool_drag(&mut self, ctx: &egui::Context, env: &mut Env, skin: &Skin) {
        let Some(mut d) = self.rail.drag.clone() else { return };
        let plan = self.rail_plan(env, skin);
        let down = ctx.input(|i| i.pointer.any_down());
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        if let Some(p) = ctx.pointer_latest_pos() {
            d.pos = p;
            let hit = hit_tool(p, &self.rail.prev_hits, &plan.groups, &d.id);
            d.drop = hit.as_ref().map(|h| h.0.clone());
            d.mark = hit.map(|h| h.1);
        }
        ctx.request_repaint();
        if esc {
            self.rail.drag = None;
            crate::app::wheel::edit::cancel(ctx);
            return;
        }
        if down {
            self.rail.drag = Some(d);
            return;
        }
        self.rail.drag = None;
        crate::app::wheel::edit::finish(ctx);
        if let Some(drop) = d.drop {
            self.move_tool_to(env, &plan, &d.id, &drop);
        }
    }

    /// Does what a carried tool let go on says.
    pub fn move_tool_to(&mut self, env: &mut Env, plan: &Plan, id: &str, to: &ToolDrop) {
        let mates = slot_mates(&self.rail.table.refs);
        let label = self.rail.table.by_id.get(id).map(|t| t.label.clone()).unwrap_or_else(|| id.to_string());
        match to {
            ToolDrop::Away => {
                let m = slot_mates(&self.rail.table.refs);
                if self.arrange(env.shell, |g| hide_tool(g, id, &m)) {
                    self.rail.note = format!("{label} put away. It comes back from the tools menu.");
                    env.shell.say(self.rail.note.clone());
                }
            }
            ToolDrop::Place(p) => {
                let was_away = plan.away.contains(id);
                if self.arrange(env.shell, |g| move_tool(g, id, p, Some(&mates))) {
                    let now = self.current_groups();
                    let v = |t: &str| t == id || plan.visible(t);
                    self.rail.note = format!("{label} {}. {}.", if was_away { "is back" } else { "moved" }, place_words(&now, id, &v));
                }
            }
        }
    }

    /// Saves what a pure move made of the arrangement. Nothing happens when it hands the same one back.
    pub fn arrange(&mut self, shell: &mut crate::app::shell::Shell, f: impl FnOnce(&[ToolGroup]) -> Vec<ToolGroup>) -> bool {
        if self.refuse(shell, Doing::Arrange) {
            return false;
        }
        let now = self.current_groups();
        let next = f(&now);
        if next == now {
            return false;
        }
        let refs = self.rail.table.refs.clone();
        self.model.borrow_mut().set_tool_groups(Some(next), &refs);
        true
    }

    // ------------------------------------------------------------ the pull-out

    fn fly_ui(&mut self, ctx: &egui::Context, env: &mut Env, skin: &Skin, plan: &Plan, place: Place) {
        let Some(fly) = self.rail.fly.clone() else { return };
        let pal = &skin.pal;
        // What it holds: a folded group's tools, or a stack's.
        let pull: Option<(String, Vec<String>, Option<String>)> = plan.groups.iter().find(|g| g.id == fly.unit && (plan.stacked() || g.fold)).map(|g| (group_name(g, &plan.groups), g.tools.clone(), Some(g.id.clone()))).or_else(|| {
            plan.groups.iter().find_map(|g| g.stacks.iter().flatten().find(|s| s.id == fly.unit).map(|s| (stack_name(&s.id).to_string(), s.tools.clone(), None)))
        });
        let Some((title, tools, group)) = pull else {
            self.rail.fly = None;
            return;
        };
        let tools: Vec<String> = tools.into_iter().filter(|t| plan.visible(t)).collect();
        let rows = tools.len() as f32 * 36.0 + 4.0 + 28.0 + if group.is_some() { 38.0 } else { 0.0 };
        // Wide enough for the longest name and its keys side by side.
        let measure = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("dock-rail-fly-measure")));
        let mut w = 230.0f32;
        for id in &tools {
            if let Some(t) = self.rail.table.by_id.get(id) {
                let name = layout(&measure, &t.label, font(skin.look, 700, skin.m.fs), pal.text).size().x;
                let caps = env.shell.registry.get_command(&format!("tools.{id}")).map(|c| env.shell.caps(&c)).filter(|c| !c.is_empty()).map_or(0.0, |c| crate::app::shell::widgets::caps_width(&measure, &c) + 14.0);
                w = w.max(38.0 + name + 18.0 + caps + 18.0);
            }
        }
        let screen = ctx.content_rect();
        let prefer_left = place == Place::Side(Zone::Right) || (place == Place::Float && fly.anchor.left() > screen.width() / 2.0);
        let sideways = place.sideways();
        let pos = if sideways {
            let top = if fly.anchor.bottom() + 6.0 + rows <= screen.bottom() { fly.anchor.bottom() + 6.0 } else { (fly.anchor.top() - 6.0 - rows).max(6.0) };
            pos2(fly.anchor.left().min(screen.right() - w - 6.0).max(6.0), top)
        } else {
            let left = if prefer_left { (fly.anchor.left() - 6.0 - w).max(6.0) } else { fly.anchor.right() + 6.0 };
            pos2(left.min(screen.right() - w - 6.0), fly.anchor.top().min(screen.bottom() - rows - 6.0).max(6.0))
        };
        let mut picked: Option<String> = None;
        let mut rename = false;
        let area = crate::app::shell::popup::show(ctx, Id::unique("dock-rail-fly"), crate::app::shell::popup::Anchor::At(pos), pal, crate::app::shell::popup::Style { radius: skin.m.radius, margin: 4, min_width: w - 8.0, fill: Some(pal.panel) }, |ui| {
            {
                let g = layout(ui.painter(), &title, font(skin.look, 800, skin.m.fs_small), pal.muted);
                let (hr, _) = ui.allocate_exact_size(vec2(w - 8.0, 28.0), Sense::hover());
                ui.painter().galley(pos2(hr.left() + 10.0, hr.top() + 2.0), g, Color32::PLACEHOLDER);
                for id in &tools {
                    let Some(t) = self.rail.table.by_id.get(id).cloned() else { continue };
                    let (r, resp) = ui.allocate_exact_size(vec2(w - 8.0, 34.0), Sense::click());
                    let on = *id == plan.current;
                    let off = plan.off.contains(id);
                    if !off {
                        crate::app::shell::pointer::hand(&resp);
                    }
                    if on {
                        ui.painter().rect_filled(r, cr(skin.m.radius - 3.0), pal.chosen_bg);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, cr(skin.m.radius - 3.0), pal.hover_bg);
                    }
                    let a = if off { 0.45 } else { 1.0 };
                    let fg = if on { pal.chosen_fg } else { pal.text };
                    env.shell.icons_mut().paint_at(ui, &t.icon, pos2(r.left() + 19.0, r.center().y), 18.0, with_alpha(fg, a));
                    let g = layout(ui.painter(), &t.label, font(skin.look, 700, skin.m.fs), with_alpha(fg, a));
                    let note = off.then(|| layout(ui.painter(), &format!("Needs a {} layer", if t.layers.iter().any(|l| l == "pixel") && !t.layers.iter().any(|l| l == "vector") { "pixel" } else { "vector" }), font(skin.look, 600, 11.0), with_alpha(fg, 0.8 * a)));
                    let gh = g.size().y + note.as_ref().map_or(0.0, |n| n.size().y);
                    ui.painter().galley(pos2(r.left() + 38.0, r.center().y - gh / 2.0), g.clone(), Color32::PLACEHOLDER);
                    if let Some(n) = note {
                        ui.painter().galley(pos2(r.left() + 38.0, r.center().y - gh / 2.0 + g.size().y), n, Color32::PLACEHOLDER);
                    }
                    if let Some(c) = env.shell.registry.get_command(&format!("tools.{id}")) {
                        let caps = env.shell.caps(&c);
                        if !caps.is_empty() {
                            let cl = crate::app::shell::widgets::CapLook::plain(pal);
                            let cl = if on { crate::app::shell::widgets::CapLook::picked(fg, 0.75) } else { cl };
                            crate::app::shell::widgets::paint_caps(ui.painter(), &caps, r.right() - 10.0, r.center().y, skin.look, cl);
                        }
                    }
                    if resp.clicked() {
                        picked = Some(id.clone());
                    }
                }
                if group.is_some() {
                    let (r, resp) = ui.allocate_exact_size(vec2(w - 8.0, 34.0), Sense::click());
                    crate::app::shell::pointer::hand(&resp);
                    ui.painter().line_segment([pos2(r.left(), r.top() - 1.0), pos2(r.right(), r.top() - 1.0)], Stroke::new(1.0, pal.line_soft));
                    if resp.hovered() {
                        ui.painter().rect_filled(r, cr(skin.m.radius - 3.0), pal.hover_bg);
                    }
                    env.shell.icons_mut().paint_at(ui, "pencil", pos2(r.left() + 19.0, r.center().y), 16.0, pal.muted);
                    let g = layout(ui.painter(), "Rename group...", font(skin.look, 700, skin.m.fs), pal.muted);
                    ui.painter().galley(pos2(r.left() + 38.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                    if resp.clicked() {
                        rename = true;
                    }
                }
            }
        });
        // A press anywhere else, or Escape, puts it away.
        let away = ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_latest_pos().is_some_and(|p| !area.response.rect.contains(p));
        if away || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.rail.fly = None;
            self.rail.held_fired = false;
        }
        if let Some(id) = picked {
            self.rail.fly = None;
            self.rail.front.insert(fly.unit.clone(), id.clone());
            self.choose_tool(env, plan, &id);
        }
        if rename {
            self.rail.fly = None;
            if let Some(g) = group {
                self.ask_group_name(&g);
            }
        }
    }

    /// The copy of a carried tool that follows the pointer.
    fn carried_ghost(&mut self, ctx: &egui::Context, env: &mut Env, skin: &Skin, plan: &Plan) {
        let Some(d) = self.rail.drag.clone() else { return };
        let Some(t) = self.rail.table.by_id.get(&d.id).cloned() else { return };
        let p = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("dock-rail-ghost")));
        let r = Rect::from_min_size(d.pos + vec2(8.0, 4.0), vec2(38.0, 38.0));
        p.add(shadow_shape(r, skin.m.radius, &skin.pal.shadow));
        p.rect_filled(r, cr(skin.m.radius), skin.pal.chosen_bg);
        env.shell.icons_mut().paint_at_layer(ctx, &p, &t.icon, r.center(), icon_px(plan.set.size), skin.pal.chosen_fg);
    }
}

fn group_name_of(plan: &Plan, gid: &str) -> String {
    plan.groups.iter().find(|g| g.id == gid).map(|g| group_name(g, &plan.groups)).unwrap_or_default()
}

fn dashed_outline(ui: &Ui, r: Rect, stroke: Stroke) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    ui.painter().add(Shape::dashed_line(&pts, stroke, 5.0, 3.0));
}

/// What letting go at a point would do, from what is under it: a tool (before it, or after it), the shelf of put-away tools, the gap
/// between groups, or a whole group (at its end). `groups` is what shows, so "after a tool" means before the next one showing.
pub fn hit_tool(p: Pos2, hits: &Hits, groups: &[ToolGroup], dragged: &str) -> Option<(ToolDrop, Mark)> {
    for (id, r, axis_y, gid) in &hits.tools {
        if !r.contains(p) {
            continue;
        }
        if id == dragged {
            return None;
        }
        let g = groups.iter().find(|g| g.tools.iter().any(|t| t == id)).or_else(|| groups.iter().find(|g| g.id == *gid))?;
        let after = if *axis_y { p.y > r.center().y } else { p.x > r.center().x };
        if !after {
            return Some((ToolDrop::Place(ToolPlace::Group { group: g.id.clone(), before: Some(id.clone()) }), Mark::Before(id.clone())));
        }
        let rest: Vec<&String> = g.tools.iter().filter(|t| *t != dragged).collect();
        let next = rest.iter().position(|t| *t == id).and_then(|i| rest.get(i + 1)).map(|s| (*s).clone());
        return Some((ToolDrop::Place(ToolPlace::Group { group: g.id.clone(), before: next }), Mark::After(id.clone())));
    }
    if hits.shelf.iter().any(|r| r.contains(p)) {
        return Some((ToolDrop::Away, Mark::Shelf));
    }
    if let Some((at, _)) = hits.gaps.iter().find(|(_, r)| r.contains(p)) {
        return Some((ToolDrop::Place(ToolPlace::NewGroupAt(*at as i64)), Mark::Gap(*at)));
    }
    if let Some((gid, _)) = hits.groups.iter().find(|(_, r)| r.contains(p)) {
        return Some((ToolDrop::Place(ToolPlace::Group { group: gid.clone(), before: None }), Mark::Group(gid.clone())));
    }
    None
}

//! The menu bar's looks (`MenuBar.tsx`, the `.ui-menu*` rules in `ui.css`): the brand and the menu names along the top, and under
//! each open one a box of rows with a tick, the name, the shortcut as key caps, and submenus that open to the side. What is in
//! each menu is `menus.rs`; this draws the rows it is given and says what the person did.

use crate::app::shell::tip::TipExt;
use egui::{Area, Color32, Context, CornerRadius, Id, Key, Modifiers, Order, Rect, Sense, TextureHandle, Ui, pos2, vec2};
use crate::app::shell::pointer::PointerExt;

use super::icons::Icons;
use super::theme::{Look, Palette, font};
use super::widgets::{CapLook, caps_width, layout, paint_caps, with_alpha};

/// One row of an open menu, ready to draw.
pub enum Node {
    Command { id: String, label: String, caps: Vec<String>, enabled: bool, checked: bool, why: Option<String> },
    Separator,
    Heading(String),
    Submenu { label: String, rows: Vec<Node> },
    /// In More: a folded menu, by its place in the menu list. Picking it opens that menu.
    Folded { label: String, index: usize },
    /// At the top of a folded menu shown from More: the way back to the list.
    Back,
}

impl Node {
    fn selectable(&self) -> bool {
        match self {
            Node::Command { enabled, .. } => *enabled,
            Node::Submenu { .. } | Node::Folded { .. } | Node::Back => true,
            _ => false,
        }
    }
}

#[derive(Default)]
pub struct State {
    /// Which menu on the bar is open.
    pub open: Option<usize>,
    /// The open submenu inside it, by label.
    pub sub: Option<String>,
    /// The row picked with the keys, in the menu and in its submenu.
    pub focus: Option<usize>,
    pub sub_focus: Option<usize>,
    /// The More list is open (the menus that didn't fit the bar), or a folded menu is open from it.
    pub more: bool,
    /// How many menus the bar shows now; the rest are in More.
    pub shown: usize,
    /// Where the open submenu's box was last drawn, for the safe triangle.
    pub sub_rect: Option<Rect>,
    /// Holds a submenu change back while the pointer is on its way into the open one.
    pub intent: super::hover_intent::Intent,
    /// What a row the pointer is on asked for this frame: no submenu (a plain row), or that one (a submenu row).
    pub want: Option<Option<String>>,
}

impl State {
    pub fn close(&mut self) {
        let shown = self.shown;
        *self = State::default();
        self.shown = shown;
    }
}

#[derive(Default)]
pub struct Outcome {
    /// A command that was picked and can run.
    pub run: Option<String>,
    /// A greyed command that was picked: say why it is greyed.
    pub explain: Option<String>,
    /// A folded menu picked from the More list (its place in the menu list).
    pub open_folded: Option<usize>,
    /// The way back from a folded menu to the More list was picked.
    pub back: bool,
}

const ITEM_H: f32 = 30.0;

fn node_h(n: &Node, first: bool) -> f32 {
    match n {
        Node::Command { .. } | Node::Submenu { .. } | Node::Folded { .. } | Node::Back => ITEM_H,
        Node::Separator => 11.0,
        Node::Heading(_) => (if first { 2.0 } else { 8.0 }) + 16.0 + 2.0,
    }
}

/// What the bar drew: where each menu that shows is, and the More button when some are folded into it.
#[derive(Default)]
pub struct BarRects {
    pub menus: Vec<Rect>,
    pub more: Option<Rect>,
}

impl State {
    /// Opens the menu at `i` on the bar (or, past the end of what shows, one folded into More), keeping what the bar knows.
    fn open_at(&mut self, i: usize, more: bool) {
        let shown = self.shown;
        *self = State { open: Some(i), more, shown, ..State::default() };
    }
}

const MENU_PAD: f32 = 10.0;
const MENU_GAP: f32 = 2.0;
/// The room kept at the bar's right end, so the last menu doesn't touch the window's edge.
const RIGHT_KEEP: f32 = 8.0;

/// The brand and the menu names. The ones that don't fit fold into a More button at the end (`menu_fold.rs`). Returns each shown
/// name's rect, so the open menu hangs from it, and More's.
#[allow(clippy::too_many_arguments)]
pub fn bar(ui: &mut Ui, st: &mut State, titles: &[String], pal: &Palette, look: Look, logo: Option<&TextureHandle>, icons: &mut Icons, end_w: f32, end: &mut dyn FnMut(&mut Ui, &mut Icons)) -> BarRects {
    let m = look.metrics();
    let mut rects = BarRects::default();
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        // The brand: the logo (32 px, in `.ui-brand` with an 8 px gap to the name), then the menus 6 px further on.
        ui.spacing_mut().item_spacing.x = 8.0;
        if let Some(t) = logo {
            let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
            ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let g = layout(ui.painter(), "Frameling", font(look, 800, 15.0), pal.text);
        let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
        ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
        ui.add_space(10.0 + 6.0 - 8.0);
        ui.spacing_mut().item_spacing.x = MENU_GAP;

        // How many menus fit beside the brand; the rest go into More.
        let widths: Vec<f64> = titles.iter().map(|t| (layout(ui.painter(), t, font(look, 600, m.fs), pal.text).size().x + 2.0 * MENU_PAD) as f64).collect();
        let more_w = (layout(ui.painter(), "More", font(look, 600, m.fs), pal.text).size().x + 2.0 * MENU_PAD + 12.0 + 4.0) as f64;
        let room = (ui.available_width() - RIGHT_KEEP - if end_w > 0.0 { end_w + 12.0 } else { 0.0 }).max(0.0) as f64;
        let shown = super::menu_fold::menus_that_fit(&widths, room, more_w, MENU_GAP as f64);
        st.shown = shown;
        if st.more && shown == titles.len() {
            st.more = false;
        }
        for (i, t) in titles.iter().enumerate().take(shown) {
            let g = layout(ui.painter(), t, font(look, 600, m.fs), pal.text);
            let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 2.0 * MENU_PAD, 28.0), Sense::click());
            crate::app::shell::pointer::hand(&resp);
            let open = st.open == Some(i);
            if open || resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(m.radius_small.round() as u8), pal.hover_bg);
            }
            ui.painter().galley(pos2(r.left() + MENU_PAD, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            if resp.clicked() {
                if open {
                    st.close();
                } else {
                    st.open_at(i, false);
                }
            } else if resp.hovered() && (st.open.is_some() || st.more) && !open {
                // Along the bar from an open menu: the next one opens in its place.
                st.open_at(i, false);
            }
            rects.menus.push(r);
        }
        if shown < titles.len() {
            let g = layout(ui.painter(), "More", font(look, 600, m.fs), pal.text);
            let (r, resp) = ui.allocate_exact_size(vec2(more_w as f32, 28.0), Sense::click());
            crate::app::shell::pointer::hand(&resp);
            // More is "open" as a list; with a folded menu showing from it, the menu is what shows as open.
            let open = st.more;
            if open || resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(m.radius_small.round() as u8), pal.hover_bg);
            }
            ui.painter().galley(pos2(r.left() + MENU_PAD, r.center().y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
            icons.paint_at(ui, "chevron-down", pos2(r.right() - MENU_PAD - 6.0, r.center().y), 12.0, pal.text);
            if resp.clicked() {
                if open {
                    st.close();
                } else {
                    let s = st.shown;
                    *st = State { more: true, shown: s, ..State::default() };
                }
            } else if resp.hovered() && st.open.is_some_and(|o| o < shown) {
                // Along the bar from an open menu: More opens in its place. A folded menu already showing in More stays.
                let s = st.shown;
                *st = State { more: true, shown: s, ..State::default() };
            }
            rects.more = Some(r);
        }
        // Whatever sits at the right end (the workspace switcher), up against the edge.
        if end_w > 0.0 {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| end(ui, icons));
        }
    });
    rects
}

/// Draws the open menu (and its submenu) under its name on the bar.
pub fn dropdown(ctx: &Context, st: &mut State, anchor: Rect, rows: &[Node], pal: &Palette, look: Look, icons: &mut Icons, bar: &[Rect]) -> Outcome {
    let mut out = Outcome::default();
    super::tip::menu_shown(ctx);
    let screen = ctx.content_rect();
    let mut inside: Vec<Rect> = bar.to_vec();

    // The keys: up and down move, right opens a submenu, left closes it, Enter picks, Esc closes.
    let (down, up, left, right, enter, esc, home, end) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowLeft),
            i.consume_key(Modifiers::NONE, Key::ArrowRight),
            i.consume_key(Modifiers::NONE, Key::Enter) | i.consume_key(Modifiers::NONE, Key::Space),
            i.consume_key(Modifiers::NONE, Key::Escape),
            i.consume_key(Modifiers::NONE, Key::Home),
            i.consume_key(Modifiers::NONE, Key::End),
        )
    });
    let in_sub = st.sub.is_some() && st.sub_focus.is_some();
    let level: &[Node] = if in_sub { sub_rows(rows, st.sub.as_deref()).unwrap_or(rows) } else { rows };
    let cur = if in_sub { &mut st.sub_focus } else { &mut st.focus };
    let sel: Vec<usize> = (0..level.len()).filter(|i| level[*i].selectable()).collect();
    let step = |cur: &Option<usize>, d: isize| -> Option<usize> {
        if sel.is_empty() {
            return None;
        }
        let at = cur.and_then(|c| sel.iter().position(|s| *s == c));
        let n = sel.len() as isize;
        Some(sel[(match at {
            None => if d > 0 { 0 } else { n - 1 },
            Some(a) => (a as isize + d).rem_euclid(n),
        }) as usize])
    };
    if down {
        *cur = step(cur, 1);
    }
    if up {
        *cur = step(cur, -1);
    }
    if home {
        *cur = sel.first().copied();
    }
    if end {
        *cur = sel.last().copied();
    }
    let focused = *cur;
    if in_sub && left {
        st.sub = None;
        st.sub_focus = None;
    } else if !in_sub && right {
        match st.focus.and_then(|f| rows.get(f)) {
            Some(Node::Submenu { label, rows: inner }) => {
                st.sub = Some(label.clone());
                st.sub_focus = inner.iter().position(Node::selectable);
            }
            Some(Node::Folded { index, .. }) => out.open_folded = Some(*index),
            _ => {}
        }
    }
    if enter {
        if let Some(n) = focused.and_then(|f| level.get(f)) {
            match n {
                Node::Command { id, enabled, .. } => {
                    if *enabled {
                        out.run = Some(id.clone());
                    } else {
                        out.explain = Some(id.clone());
                    }
                }
                Node::Submenu { label, rows: inner } => {
                    st.sub = Some(label.clone());
                    st.sub_focus = inner.iter().position(Node::selectable);
                }
                Node::Folded { index, .. } => out.open_folded = Some(*index),
                Node::Back => out.back = true,
                _ => {}
            }
        }
    }
    if esc {
        if st.sub.is_some() {
            st.sub = None;
            st.sub_focus = None;
        } else {
            st.close();
            return out;
        }
    }

    let top = Placed { anchor_pos: pos2(anchor.left(), anchor.bottom() + 4.0), id: Id::unique("menu-box") };
    // With the pointer inside the open submenu, the row that opened it is the lit one (not a row the pointer crossed on its way in).
    if let (Some(label), Some(r), Some(p)) = (st.sub.as_ref(), st.sub_rect, ctx.input(|i| i.pointer.hover_pos())) {
        if r.contains(p) {
            if let Some(at) = rows.iter().position(|n| matches!(n, Node::Submenu { label: l, .. } if l == label)) {
                st.focus = Some(at);
            }
        }
    }
    let (focus_now, sub_now) = (st.focus, st.sub.clone());
    let (box_rect, row_rects) = menu_box(ctx, &top, rows, focus_now, sub_now.as_deref(), pal, look, icons, screen, &mut out, st, false);
    inside.push(box_rect);
    // A change of submenu from the rows the pointer is on: at once, unless the pointer is heading into the open one.
    let now = ctx.input(|i| (i.time, i.pointer.hover_pos()));
    if let Some(p) = now.1 {
        st.intent.moved((p.x as f64, p.y as f64));
        if st.sub_rect.is_some_and(|r| r.contains(p)) {
            st.intent.clear();
        }
    }
    if let Some(want) = st.want.take().or_else(|| st.intent.pending_want()) {
        let sub_box = st.sub_rect.map(|r| super::hover_intent::Box4 { left: r.left() as f64, top: r.top() as f64, right: r.right() as f64, bottom: r.bottom() as f64 });
        let cur = st.sub.clone();
        let next = st.intent.ask(cur.as_deref(), want.as_deref(), sub_box, now.0);
        if next != st.sub {
            st.sub = next;
            st.sub_focus = None;
            st.sub_rect = None;
        }
    }
    if st.intent.waiting() {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(super::hover_intent::STEP));
    }
    // A submenu opens beside its row.
    if let Some(label) = st.sub.clone() {
        if let Some((Node::Submenu { rows: inner, .. }, rr)) = rows.iter().zip(row_rects.iter()).find(|(n, _)| matches!(n, Node::Submenu { label: l, .. } if *l == label)) {
            let w = box_width(ctx, inner, look);
            let h = (inner.iter().enumerate().map(|(i, n)| node_h(n, i == 0)).sum::<f32>() + 14.0).min(screen.height() - 16.0);
            let side = super::place::place_beside(rr.translate(vec2(0.0, -7.0)), 2.0, vec2(w, h), screen, 8.0).rect;
            let sub = Placed { anchor_pos: side.min, id: Id::unique("menu-sub") };
            let (sub_rect, _) = menu_box(ctx, &sub, inner, st.sub_focus, None, pal, look, icons, screen, &mut out, st, true);
            inside.push(sub_rect);
            st.sub_rect = Some(sub_rect);
        }
    } else {
        st.sub_rect = None;
    }

    // A press anywhere else closes the menu.
    let pressed = ctx.input(|i| i.pointer.any_pressed());
    if pressed {
        if let Some(pt) = ctx.input(|i| i.pointer.interact_pos()) {
            if !inside.iter().any(|r| r.contains(pt)) {
                st.close();
            }
        }
    }
    out
}

fn sub_rows<'a>(rows: &'a [Node], label: Option<&str>) -> Option<&'a [Node]> {
    rows.iter().find_map(|n| match n {
        Node::Submenu { label: l, rows } if Some(l.as_str()) == label => Some(rows.as_slice()),
        _ => None,
    })
}

struct Placed {
    anchor_pos: egui::Pos2,
    id: Id,
}

/// The width a box of rows needs: room for the tick, the name, the shortcut and a submenu's arrow, and at least 250.
fn box_width(ctx: &Context, rows: &[Node], look: Look) -> f32 {
    let m = look.metrics();
    let mut w: f32 = 250.0 - 12.0;
    for n in rows {
        let (label, caps, sub): (&str, &[String], bool) = match n {
            Node::Command { label, caps, .. } => (label, caps, false),
            Node::Submenu { label, .. } => (label, &[], true),
            _ => continue,
        };
        let lw = ctx.fonts_mut(|f| f.layout_no_wrap(label.to_string(), font(look, 400, m.fs), Color32::WHITE, ).size().x);
        let cw = if caps.is_empty() { 0.0 } else { 8.0 + caps.iter().map(|s| ctx.fonts_mut(|f| f.layout_no_wrap(s.clone(), super::theme::mono(11.0), Color32::WHITE).size().x) + 12.0).map(|x| x.max(18.0)).sum::<f32>() + 3.0 * (caps.len() as f32 - 1.0) };
        let need = 6.0 + 16.0 + 8.0 + lw + cw + if sub { 8.0 + 14.0 } else { 0.0 } + 10.0;
        w = w.max(need);
    }
    w + 12.0 + 2.0
}

/// One box of rows, at a place. Returns its rect and where each row ended up.
#[allow(clippy::too_many_arguments)]
fn menu_box(ctx: &Context, at: &Placed, rows: &[Node], focus: Option<usize>, open_sub: Option<&str>, pal: &Palette, look: Look, icons: &mut Icons, screen: Rect, out: &mut Outcome, st: &mut State, is_sub: bool) -> (Rect, Vec<Rect>) {
    let m = look.metrics();
    let w = box_width(ctx, rows, look);
    let full_h: f32 = rows.iter().enumerate().map(|(i, n)| node_h(n, i == 0)).sum::<f32>() + 12.0 + 2.0;
    let max_h = if is_sub { screen.height() - 16.0 } else { screen.height() - 56.0 };
    let h = full_h.min(max_h);
    let rect = super::place::place_at(at.anchor_pos, vec2(w, h), screen, super::place::EDGE).rect;
    let mut rects = Vec::with_capacity(rows.len());
    Area::new(at.id).order(Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        ui.set_clip_rect(rect.expand(40.0));
        ui.allocate_exact_size(rect.size(), Sense::hover());
        let p = ui.painter().clone();
        p.add(super::widgets::shadow_shape(rect, m.radius, &pal.shadow));
        p.rect_filled(rect, m.radius, pal.raised);
        p.rect_stroke(rect, m.radius, egui::Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
        let inner = Rect::from_min_max(rect.min + vec2(7.0, 7.0), rect.max - vec2(7.0, 7.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(inner.intersect(ui.clip_rect()));
        super::widgets::themed_scroll(&mut child, pal, at.id, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for (i, n) in rows.iter().enumerate() {
                // As wide as the room the scroll bar leaves (a row wider than that hides the bar).
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), node_h(n, i == 0)), Sense::hover());
                rects.push(r);
                match n {
                    Node::Separator => {
                        let y = r.center().y;
                        ui.painter().line_segment([pos2(r.left() + 6.0, y), pos2(r.right() - 6.0, y)], egui::Stroke::new(1.0, pal.line_soft));
                    }
                    Node::Heading(t) => {
                        let g = layout(ui.painter(), t, font(look, 700, m.fs_small), pal.muted);
                        ui.painter().galley(pos2(r.left() + 6.0 + 4.0, r.bottom() - 2.0 - g.size().y), g, Color32::PLACEHOLDER);
                    }
                    Node::Command { id, label, caps, enabled, checked, why } => {
                        let mut resp = ui.interact(r, at.id.with(("row", i)), Sense::click());
                        if *enabled {
                            resp = resp.hand();
                        }
                        // A greyed row says why when the pointer rests on it.
                        if let (false, Some(w)) = (*enabled, why) {
                            resp = resp.tip(w.as_str());
                        }
                        let hot = (resp.hovered() || focus == Some(i)) && *enabled;
                        if resp.hovered() && !is_sub {
                            st.want = Some(None);
                            st.focus = Some(i);
                        }
                        draw_item(ui, r, label, caps, *enabled, *checked, false, hot, false, pal, look, icons);
                        if resp.clicked() {
                            if *enabled {
                                out.run = Some(id.clone());
                            } else {
                                out.explain = Some(id.clone());
                            }
                        }
                    }
                    Node::Folded { label, index } => {
                        let resp = ui.interact(r, at.id.with(("row", i)), Sense::click()).hand();
                        if resp.hovered() && !is_sub {
                            st.focus = Some(i);
                        }
                        let hot = focus == Some(i) || resp.hovered();
                        draw_item(ui, r, label, &[], true, false, true, hot, false, pal, look, icons);
                        if resp.clicked() {
                            out.open_folded = Some(*index);
                        }
                    }
                    Node::Back => {
                        let resp = ui.interact(r, at.id.with(("row", i)), Sense::click()).hand();
                        if resp.hovered() && !is_sub {
                            st.focus = Some(i);
                        }
                        let hot = focus == Some(i) || resp.hovered();
                        draw_item(ui, r, "More menus", &[], true, false, false, hot, false, pal, look, icons);
                        let fg = if hot { pal.chosen_fg } else { pal.text };
                        icons.paint_at(ui, "chevron-left", pos2(r.left() + 6.0 + 8.0, r.center().y), 14.0, fg);
                        if resp.clicked() {
                            out.back = true;
                        }
                    }
                    Node::Submenu { label, .. } => {
                        let resp = ui.interact(r, at.id.with(("row", i)), Sense::click()).hand();
                        let is_open = open_sub == Some(label.as_str());
                        if resp.hovered() && !is_sub {
                            st.want = Some(Some(label.clone()));
                            st.focus = Some(i);
                        }
                        if resp.clicked() && !is_sub {
                            st.sub = if is_open { None } else { Some(label.clone()) };
                        }
                        let hot = focus == Some(i) || (resp.hovered() && !is_open);
                        draw_item(ui, r, label, &[], true, false, true, hot, is_open, pal, look, icons);
                    }
                }
            }
        });
    });
    (rect, rects)
}

#[allow(clippy::too_many_arguments)]
fn draw_item(ui: &Ui, r: Rect, label: &str, caps: &[String], enabled: bool, checked: bool, is_sub: bool, hot: bool, is_open: bool, pal: &Palette, look: Look, icons: &mut Icons) {
    let m = look.metrics();
    let p = ui.painter();
    let (bg, fg) = if hot {
        (Some(pal.chosen_bg), pal.chosen_fg)
    } else if is_open {
        (Some(pal.hover_bg), pal.text)
    } else if enabled {
        (None, pal.text)
    } else {
        (None, pal.faint)
    };
    if let Some(bg) = bg {
        p.rect_filled(r, CornerRadius::same(m.radius_small.round() as u8), bg);
    }
    let cy = r.center().y;
    if checked {
        icons.paint_at(ui, "check", pos2(r.left() + 6.0 + 8.0, cy), 14.0, fg);
    }
    let g = layout(p, label, font(look, 400, m.fs), fg);
    p.galley(pos2(r.left() + 6.0 + 16.0 + 8.0, cy - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    if is_sub {
        icons.paint_at(ui, "chevron-right", pos2(r.right() - 10.0 - 7.0, cy), 14.0, with_alpha(fg, 0.7));
    } else if !caps.is_empty() {
        let cl = if hot { CapLook::picked(fg, 0.8) } else { CapLook::plain(pal) };
        paint_caps(p, caps, r.right() - 10.0, cy, look, cl);
        let _ = caps_width;
    }
}

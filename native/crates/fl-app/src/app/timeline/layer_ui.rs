//! Working the layer column: pressing its buttons, double-clicking a name, the right-click and "..." menus, dragging a layer or a
//! folder to a new place, and the tips. What it draws is `layers.rs`; where each part sits is `layer_parts.rs`, which both read.
//!
//! The panel hands over at three points: a press in the column (`press_side`), the frame's pointer and keys before it paints
//! (`side_pre`: release, drag, right-click, F2), and the overlays after it paints (`side_post`: tips, the drag ghost, the name box,
//! the menu). The state lives in [`SideState`], so the panel's own fields stay as they were.

use crate::app::shell::tip::TipExt;
use egui::{pos2, vec2, Align2, Context, CornerRadius, Id, LayerId, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::folders::layer_is_under;
use fl_doc::jv::{has, list, s, s_or_empty};
use fl_doc::settle::pairs::pair_of;
use fl_doc::store::Store;
use fl_doc::tl::effects_edit::{Drop, Node};
use serde_json::Value;

use super::edit::menu::{self, Entry, Menu};
use super::layer_marks::{folder_look, look_summary, mask_links, mask_partner, mask_row_tip, mask_targets, masked_tip, MaskLinks};
use super::layer_menu::{self, pair_name, Acts, SideAct};
use super::layer_parts::*;
use super::layers::{shape_of, DragView, SideView};
use super::layout::{row_at_y, Layout, LayoutRow, RowKind};
use super::state::{EditKind, Editing};
use super::style::{Env, Sizes};
use super::{name_box, TimelinePanel};
use crate::app::layers::swipe::{self, Col, Slot, St, Swipe};

/// Where the column is on screen: the top of its first row, how wide it is, and the part of it you can see.
#[derive(Clone, Copy, Debug)]
pub struct Geo {
    pub origin: Pos2,
    pub side_w: f32,
    pub view: Rect,
}

/// A press that is waiting to see what it was: a button (it acts on release, if you are still on it) or a grab (it becomes a drag
/// once the pointer has moved a little).
#[derive(Clone, Debug)]
struct Press {
    part: Part,
    node: Node,
    at: Pos2,
}

struct OpenMenu {
    menu: Menu,
    fresh: bool,
}

/// What the layer column remembers between frames.
#[derive(Default)]
pub struct SideState {
    /// Where menu items leave what the panel has to do.
    pub acts: Acts,
    press: Option<Press>,
    drag: Option<DragView>,
    menu: Option<OpenMenu>,
    /// A folder being renamed (a layer's name box is `tl.editing`, shared with the rest of the timeline).
    folder_edit: Option<String>,
    buf: String,
    box_key: Option<String>,
    /// When and where the last press on a row was, and whether it was on the name.
    last_click: Option<(f64, Node, bool)>,
    /// A swipe down the eye, lock or onion skin buttons, and the Undo group it fills.
    swipe: Option<(Swipe, fl_doc::store::GroupMark)>,
}

impl SideState {
    /// While a menu is open nothing else in the timeline answers the pointer.
    pub fn blocks(&self) -> bool {
        self.menu.is_some()
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn drag_view(&self) -> Option<&DragView> {
        self.drag.as_ref()
    }

    pub fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    pub fn folder_editing(&self) -> Option<&str> {
        self.folder_edit.as_deref()
    }

    /// Opens a menu where the pointer is.
    pub fn open_menu(&mut self, at: Pos2, entries: Vec<Entry>) {
        if !entries.is_empty() {
            self.menu = Some(OpenMenu { menu: Menu { at, entries }, fresh: true });
        }
    }

    pub fn close_menu(&mut self) {
        self.menu = None;
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
        self.press = None;
    }
}

// ------------------------------------------------------------------------------------------------ pure helpers

/// The column a pressed button belongs to, when a swipe can run down it.
fn swipe_col(p: Part) -> Option<Col> {
    match p {
        Part::Eye => Some(Col::Eye),
        Part::Lock => Some(Col::Lock),
        Part::Onion => Some(Col::Onion),
        _ => None,
    }
}

/// One timeline row as a swipe sees it: its id and its state in the column (a pair's eye and lock count both halves).
fn swipe_slot(doc: &Value, r: &LayoutRow, col: Col) -> Slot {
    let layers = list(doc, "layers");
    let st = |on: bool| if on { St::On } else { St::Off };
    match &r.kind {
        RowKind::Folder { folder, .. } => Slot { id: s_or_empty(folder, "id").to_string(), st: (col == Col::Eye).then(|| st(has(folder, "visible"))) },
        RowKind::Layer { layer, half, .. } => {
            let l = &layers[*layer];
            let pick = |x: &Value| match col {
                Col::Eye => has(x, "visible"),
                Col::Lock => has(x, "locked"),
                Col::Onion => x.get("onion") != Some(&Value::Bool(false)),
            };
            let v = match half.map(|h| &layers[h]) {
                Some(h) if col != Col::Onion => {
                    let (a, b) = (pick(l), pick(h));
                    if a == b {
                        st(a)
                    } else {
                        St::Mixed
                    }
                }
                _ => st(pick(l)),
            };
            Slot { id: s_or_empty(l, "id").to_string(), st: Some(v) }
        }
        RowKind::Prop { .. } => Slot { id: format!("prop:{}", r.key), st: None },
    }
}

/// Sets one row in a swipe's column, with the same edit a click on its button makes.
fn swipe_set(store: &mut Store, hub: &std::rc::Rc<super::edit::Hub>, r: &LayoutRow, col: Col, on: bool) {
    let (id, folder, pair, mask) = {
        let layers = list(store.doc(), "layers");
        match &r.kind {
            RowKind::Folder { folder, .. } => (s_or_empty(folder, "id").to_string(), true, false, false),
            RowKind::Layer { layer, half, .. } => (s_or_empty(&layers[*layer], "id").to_string(), false, half.is_some(), has(&layers[*layer], "mask")),
            RowKind::Prop { .. } => return,
        }
    };
    match col {
        Col::Eye if folder => drop(hub.run(store, |o| o.set_folder_visible(&id, on))),
        _ if folder => {}
        Col::Eye if mask => drop(hub.run(store, |o| o.set_mask_on(&id, on))),
        Col::Eye if pair => drop(hub.run_say(store, |o| o.set_pair_visible(&id, on))),
        Col::Eye => drop(hub.run_say(store, |o| o.set_layer_visible(&id, on))),
        Col::Lock if pair => drop(hub.run_say(store, |o| o.set_pair_locked(&id, on))),
        Col::Lock => drop(hub.run_say(store, |o| o.set_layer_locked(&id, on))),
        Col::Onion => drop(hub.run_say(store, |o| o.set_layer_onion(&id, on))),
    }
}

/// The folders a folder sits inside, nearest first.
fn parents_of(doc: &Value, folder: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = folder.to_string();
    while let Some(p) = doc.get("folders").and_then(|fs| fs.get(&at)).and_then(|f| s(f, "parent")).filter(|p| !p.is_empty()) {
        if out.iter().any(|x| x == p) || out.len() > 16 {
            break;
        }
        out.push(p.to_string());
        at = p.to_string();
    }
    out
}

/// True when `drag` may be dropped near `target`: not on itself, not on its own other half, not inside itself.
pub fn can_drop_on(doc: &Value, drag: &Node, target: &Node) -> bool {
    if drag == target {
        return false;
    }
    let layers = list(doc, "layers");
    match (drag, target) {
        (Node::Layer(d), Node::Layer(t)) => {
            let half = layers.iter().find(|l| s_or_empty(l, "id") == d).and_then(|l| pair_of(layers, l)).map(|o| s_or_empty(o, "id"));
            half != Some(t.as_str())
        }
        (Node::Folder(df), Node::Layer(t)) => layers.iter().find(|l| s_or_empty(l, "id") == t).is_none_or(|l| !layer_is_under(doc, l, df)),
        (Node::Folder(df), Node::Folder(tf)) => !parents_of(doc, tf).iter().any(|p| p == df),
        (Node::Layer(_), Node::Folder(_)) => true,
    }
}

/// The node a layout row stands for (None for a property row).
fn node_of(doc: &Value, r: &LayoutRow) -> Option<Node> {
    match &r.kind {
        RowKind::Folder { folder, .. } => Some(Node::Folder(s_or_empty(folder, "id").to_string())),
        RowKind::Layer { layer, .. } => Some(Node::Layer(s_or_empty(&list(doc, "layers")[*layer], "id").to_string())),
        RowKind::Prop { .. } => None,
    }
}

fn row_of_node(doc: &Value, layout: &Layout, n: &Node) -> Option<usize> {
    layout.rows.iter().position(|r| node_of(doc, r).as_ref() == Some(n))
}

fn row_rect(geo: Geo, r: &LayoutRow) -> Rect {
    Rect::from_min_size(pos2(geo.origin.x, geo.origin.y + r.y as f32), vec2(geo.side_w - 1.0, r.h as f32))
}

fn row_at(layout: &Layout, geo: Geo, pt: Pos2) -> Option<usize> {
    let y = (pt.y - geo.origin.y) as f64;
    if y < 0.0 || y > layout.height || pt.x < geo.origin.x || pt.x > geo.origin.x + geo.side_w {
        return None;
    }
    row_at_y(layout, y)
}

/// Where a drag lands for a pointer at `pt`: the row's node and which side of it (None over a property row or nothing).
pub fn drop_target(doc: &Value, layout: &Layout, geo: Geo, pt: Pos2, drag: &Node) -> Option<(Node, Drop)> {
    if !geo.view.contains(pt) {
        return None;
    }
    let i = row_at(layout, geo, pt)?;
    let r = &layout.rows[i];
    let target = node_of(doc, r)?;
    if !can_drop_on(doc, drag, &target) {
        return None;
    }
    let frac = frac_of(row_rect(geo, r), pt.y);
    let wh = match &r.kind {
        RowKind::Folder { collapsed, .. } => drop_on_folder(frac, *collapsed),
        _ => drop_on_layer(frac),
    };
    Some((target, wh))
}

/// What a layer row's parts say when hovered.
#[allow(clippy::too_many_arguments)]
pub fn layer_tip(doc: &Value, l: &Value, other: Option<&Value>, part: Part, open: bool, track_labels: &[String], links: &MaskLinks) -> String {
    let id = s_or_empty(l, "id");
    let both: Vec<&Value> = std::iter::once(l).chain(other).collect();
    let hidden = both.iter().filter(|x| !has(x, "visible")).count();
    let locked = both.iter().filter(|x| has(x, "locked")).count();
    match part {
        Part::Eye if other.is_some() => match hidden {
            2 => "Show both layers".into(),
            1 => "Show the hidden half".into(),
            _ => "Hide both layers".into(),
        },
        Part::Lock if other.is_some() => match locked {
            2 => "Unlock both layers".into(),
            1 => "Lock both layers".into(),
            _ => "Lock both layers so they can not be changed by accident".into(),
        },
        Part::Eye => button_tip(Part::Eye, has(l, "visible"), has(l, "mask")).into(),
        Part::Lock => button_tip(Part::Lock, has(l, "locked"), false).into(),
        Part::Onion => button_tip(Part::Onion, l.get("onion") != Some(&Value::Bool(false)), false).into(),
        Part::Solo => button_tip(Part::Solo, super::layer_extras::is_solo(doc, id), false).into(),
        Part::More => if other.is_some() { "More: either half, split the pair, move up or down, duplicate, delete".into() } else { button_tip(Part::More, false, false).into() },
        Part::Twisty => {
            if open {
                "Fold away the property rows".into()
            } else {
                format!("Show what changes on this layer: {}", track_labels.join(", "))
            }
        }
        Part::MaskLink => {
            if has(l, "mask") {
                mask_row_tip(l, &mask_targets(doc, id))
            } else {
                links.by.get(id).map(|m| masked_tip(s_or_empty(m, "name"))).unwrap_or_default()
            }
        }
        Part::LookTag => look_summary(l),
        Part::Half(k) => {
            let h = both.iter().copied().find(|x| (s(x, "kind") == Some("pixel")) == (k == 0)).unwrap_or(l);
            let word = if k == 0 { "Pixels" } else { "Vectors" };
            let state = format!("{}{}", if has(h, "visible") { "" } else { ", hidden" }, if has(h, "locked") { ", locked" } else { "" });
            let on = false;
            format!("{word} half: \"{}\"{state}. {} Right-click for hide, lock and more.", s_or_empty(h, "name"), if on { "You are drawing on it." } else { "Click to draw on it." })
        }
        Part::Name => "Double-click to rename".into(),
        Part::Row => String::new(),
    }
}

/// What a folder row's parts say when hovered.
pub fn folder_tip(folder: &Value, collapsed: bool, part: Part) -> String {
    match part {
        Part::Twisty => if collapsed { "Unfold: show this folder's layers".into() } else { "Fold: hide this folder's layers in the timeline (they still show on the canvas)".into() },
        Part::Eye => if has(folder, "visible") { "Hide everything in this folder".into() } else { "Show this folder".into() },
        Part::More => "More: rename, effects, move into or out of folders, take the layers out".into(),
        Part::Name => {
            let look = folder_look(folder);
            format!("Double-click to rename{}", if look.is_empty() { String::new() } else { format!(". {look}") })
        }
        _ => String::new(),
    }
}

// ------------------------------------------------------------------------------------------------ the panel's side

impl TimelinePanel {
    /// The layout and the hub, when there is something to press.
    fn side_geo_ok(&self) -> bool {
        self.cache.is_some()
    }

    /// Starts renaming a layer (or a folder): its name box opens in the column.
    pub fn begin_rename(&mut self, n: &Node) {
        match n {
            Node::Layer(id) => {
                self.side.folder_edit = None;
                self.tl.editing = Some(Editing { kind: EditKind::Layer, id: id.clone() });
            }
            Node::Folder(id) => {
                if self.tl.editing.as_ref().is_some_and(|e| e.kind == EditKind::Layer) {
                    self.tl.editing = None;
                }
                self.side.folder_edit = Some(id.clone());
            }
        }
        self.side.box_key = None;
    }

    /// Does what menu items asked of the panel.
    pub fn take_side_acts(&mut self, ctx: &Context) {
        let acts: Vec<SideAct> = std::mem::take(&mut *self.side.acts.borrow_mut());
        for a in acts {
            match a {
                SideAct::RenameLayer(id) => self.begin_rename(&Node::Layer(id)),
                SideAct::RenameFolder(id) => self.begin_rename(&Node::Folder(id)),
                SideAct::ToggleFolder(id) => self.tl.toggle_folder(&id, None),
                SideAct::SendFolder(id) => crate::app::files::ctl::send_impl::send_asking(ctx, crate::app::files::ctl::send_impl::Pick::Folder(id)),
            }
        }
    }

    /// Picks a layer row's layer: a pair keeps the half you are on, else takes its top one.
    fn pick_row_layer(store: &mut Store, id: &str, other: Option<&str>) {
        if let Some(o) = other {
            let a = store.ui().active_layer_id.clone();
            if a.as_deref() == Some(id) || a.as_deref() == Some(o) {
                return;
            }
        }
        Self::pick_layer(store, id, None);
    }

    /// A press in the layer column. Buttons wait for the release; the rest of a row picks its layer and may become a drag.
    pub(super) fn press_side(&mut self, store: &mut Store, geo: Geo, pt: Pos2, now: f64) {
        if !self.side_geo_ok() {
            return;
        }
        enum Plan {
            Nothing,
            Props(String),
            Keys(String, Vec<String>),
            Button(Part, Node),
            Grab { node: Node, name: bool, pick: Option<(String, Option<String>)> },
        }
        let detailed = !self.clean;
        let plan = {
            let cache = self.cache.as_ref().unwrap();
            let doc = store.doc();
            let layers = list(doc, "layers");
            let Some(i) = row_at(&cache.layout, geo, pt) else { return };
            let r = &cache.layout.rows[i];
            let rect = row_rect(geo, r);
            match &r.kind {
                RowKind::Prop { layer, track, .. } => Plan::Keys(s_or_empty(&layers[*layer], "id").to_string(), track.keys.iter().map(|k| k.r#ref.clone()).collect()),
                RowKind::Folder { folder, depth, .. } => {
                    let node = Node::Folder(s_or_empty(folder, "id").to_string());
                    match part_at(&folder_parts(rect, *depth), pt) {
                        p @ (Part::Twisty | Part::Eye | Part::More) => Plan::Button(p, node),
                        Part::Name => Plan::Grab { node, name: true, pick: None },
                        _ => Plan::Grab { node, name: false, pick: None },
                    }
                }
                RowKind::Layer { layer, half, in_folder, depth, tracks, .. } => {
                    let l = &layers[*layer];
                    let id = s_or_empty(l, "id").to_string();
                    let other = half.map(|h| s_or_empty(&layers[h], "id").to_string());
                    let shape = shape_of(detailed, l, &mask_links(doc), *in_folder, *depth, tracks.len(), half.is_some());
                    match part_at(&layer_parts(rect, &shape), pt) {
                        Part::Twisty => Plan::Props(id),
                        p @ (Part::Eye | Part::Lock | Part::Onion | Part::Solo | Part::More | Part::MaskLink | Part::LookTag | Part::Half(_)) => Plan::Button(p, Node::Layer(id)),
                        Part::Name => Plan::Grab { node: Node::Layer(id.clone()), name: true, pick: Some((id, other)) },
                        _ => Plan::Grab { node: Node::Layer(id.clone()), name: false, pick: Some((id, other)) },
                    }
                }
            }
        };
        match plan {
            Plan::Nothing => {}
            Plan::Props(id) => self.tl.toggle_open(&id, None),
            Plan::Keys(id, refs) => {
                self.tl.pick_keys(refs, false);
                Self::pick_layer(store, &id, None);
            }
            Plan::Button(part, node) => {
                self.side.last_click = None;
                self.side.press = Some(Press { part, node, at: pt });
            }
            Plan::Grab { node, name, pick } => {
                if let Some((id, other)) = pick {
                    Self::pick_row_layer(store, &id, other.as_deref());
                }
                let twice = |side: &SideState, on_name: bool| side.last_click.as_ref().is_some_and(|(t, n, was)| *n == node && *was == on_name && now - *t < 0.45);
                let again = name && twice(&self.side, true);
                // Twice on a layer's row, off the name: its Layer window (name, see-through, blend and effects).
                let window = !name && matches!(node, Node::Layer(_)) && twice(&self.side, false);
                if again {
                    self.side.last_click = None;
                    self.side.press = None;
                    self.begin_rename(&node);
                } else if window {
                    self.side.last_click = None;
                    self.side.press = None;
                    if let (Node::Layer(id), Some(hub)) = (&node, self.hub.clone()) {
                        hub.open_layer_window(id);
                    }
                } else {
                    self.side.last_click = Some((now, node.clone(), name));
                    self.side.press = Some(Press { part: if name { Part::Name } else { Part::Row }, node, at: pt });
                }
            }
        }
    }

    /// What the pointer and keys do this frame in the column, before it paints.
    pub(super) fn side_pre(&mut self, ctx: &Context, store: &mut Store, geo: Geo, hover: Option<Pos2>) {
        self.take_side_acts(ctx);
        if !self.side_geo_ok() {
            return;
        }
        let (down, released, secondary, esc, f2, pos) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.primary_released(), i.pointer.button_pressed(egui::PointerButton::Secondary), i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::F2), i.pointer.interact_pos()));
        // Escape lets go of a drag (and the drop with it).
        if esc && (self.side.drag.is_some() || self.side.press.is_some()) && self.side.menu.is_none() {
            self.side.cancel_drag();
            crate::app::boards::layer_drop::set_over(ctx, None);
        }
        // A grab turns into a drag once the pointer has moved a little.
        if down && self.side.drag.is_none() {
            if let (Some(pr), Some(pt)) = (&self.side.press, pos) {
                if matches!(pr.part, Part::Row | Part::Name) && pt.distance(pr.at) > 4.0 {
                    let node = pr.node.clone();
                    self.side.drag = Some(DragView { node, over: None });
                    self.side.press = None;
                }
            }
        }
        // Pressing the eye, lock or onion skin and dragging up or down is a swipe: every row passed takes the pressed one's new state.
        if down && self.side.swipe.is_none() && self.side.drag.is_none() {
            if let (Some(pr), Some(pt)) = (&self.side.press, pos) {
                if let Some(col) = swipe_col(pr.part).filter(|_| (pt.y - pr.at.y).abs() > 4.0) {
                    let node = pr.node.clone();
                    self.side.press = None;
                    self.begin_swipe(store, col, &node);
                }
            }
        }
        if let (true, Some(pt)) = (down, pos) {
            if self.side.swipe.is_some() {
                self.swipe_to(store, geo, pt);
                ctx.request_repaint();
            }
        }
        if !down {
            if let Some((sw, mark)) = self.side.swipe.take() {
                store.end_group(&mark, swipe::label(sw.col, sw.on, sw.count()));
            }
        }
        if down {
            if let (Some(d), Some(pt)) = (&self.side.drag, pos) {
                let node = d.node.clone();
                let over = self.cache.as_ref().and_then(|c| drop_target(store.doc(), &c.layout, geo, pt, &node));
                // Off the list and over a row of the Artboards panel: that artboard lights up to take it.
                let board = if over.is_none() { crate::app::boards::layer_drop::row_at(ctx, pt).filter(|r| r.takes && matches!(node, Node::Layer(_))) } else { None };
                let on_board = board.is_some();
                crate::app::boards::layer_drop::set_over(ctx, board.map(|r| (r.board, true)));
                // Over another drawing's tab: that tab lights up to take a copy.
                if over.is_none() && !on_board {
                    crate::app::files::ctl::send_impl::over_tab(ctx, Some(pt));
                }
                if let Some(d) = self.side.drag.as_mut() {
                    d.over = over;
                }
                // Near the top or bottom edge the list scrolls to meet it.
                if pt.y < geo.view.top() + 22.0 {
                    self.scroll.1 -= 10.0;
                    ctx.request_repaint();
                } else if pt.y > geo.view.bottom() - 22.0 {
                    self.scroll.1 += 10.0;
                    ctx.request_repaint();
                }
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }
        if released {
            if let Some(d) = self.side.drag.take() {
                crate::app::boards::layer_drop::set_over(ctx, None);
                let alt = ctx.input(|i| i.modifiers.alt);
                let tab = if d.over.is_none() { crate::app::files::ctl::send_impl::over_tab(ctx, pos) } else { None };
                if let (Some((target, wh)), Some(hub)) = (d.over.clone(), self.hub.clone()) {
                    hub.run(store, |ops| ops.move_node(&d.node, &target, wh));
                } else if let Some(tab) = tab {
                    // Let go over another drawing's tab: a copy goes there (the picked layers, when it is one of them).
                    use crate::app::files::ctl::send_impl::{drop_on_tab, Pick};
                    let pick = match &d.node {
                        Node::Layer(id) => {
                            let picks = &store.ui().layer_picks;
                            Pick::Layers(if picks.contains(id) { picks.clone() } else { vec![id.clone()] })
                        }
                        Node::Folder(id) => Pick::Folder(id.clone()),
                    };
                    drop_on_tab(ctx, tab, pick);
                } else if let (Node::Layer(layer), Some(hub), Some(pt)) = (&d.node, self.hub.clone(), pos) {
                    // Dropped on an artboard in the Artboards panel: it moves there, or with Alt a copy goes.
                    if let Some(row) = crate::app::boards::layer_drop::row_at(ctx, pt).filter(|r| r.takes) {
                        super::edit::to_board::drop_on(store, &hub, layer, &row.board, !alt);
                    }
                }
                self.side.press = None;
            } else if let Some(pr) = self.side.press.take() {
                if let Some(pt) = pos {
                    self.release_button(store, geo, pr, pt);
                }
            }
        }
        if !down && !released {
            self.side.press = None;
            if self.side.drag.take().is_some() {
                crate::app::boards::layer_drop::set_over(ctx, None);
            }
        }
        if secondary && self.side.menu.is_none() {
            if let Some(pt) = pos.filter(|p| geo.view.contains(*p)) {
                self.right_click(store, geo, pt);
            }
        }
        if f2 && self.side.menu.is_none() && hover.is_some() && self.tl.editing.is_none() && self.side.folder_edit.is_none() {
            let id = store.ui().active_layer_id.clone().or_else(|| list(store.doc(), "layers").last().and_then(|l| s(l, "id")).map(str::to_string));
            if let Some(id) = id {
                let shown = self.cache.as_ref().is_some_and(|c| row_of_node(store.doc(), &c.layout, &Node::Layer(id.clone())).is_some());
                if shown {
                    self.begin_rename(&Node::Layer(id));
                }
            }
        }
    }

    /// A swipe starts on the pressed row: it takes its button's new state, and an Undo group opens for the rows after it.
    fn begin_swipe(&mut self, store: &mut Store, col: Col, node: &Node) {
        let Some(hub) = self.hub.clone() else { return };
        let Some(cache) = self.cache.as_ref() else { return };
        let Some(i) = row_of_node(store.doc(), &cache.layout, node) else { return };
        let row = cache.layout.rows[i].clone();
        let slot = swipe_slot(store.doc(), &row, col);
        let Some(st) = slot.st else { return };
        let on = swipe::press_sets(st);
        let mark = store.start_group();
        swipe_set(store, &hub, &row, col, on);
        self.side.swipe = Some((Swipe::new(col, on, i, &slot.id), mark));
    }

    /// The pointer is at `pt` during a swipe: set the rows passed since last frame. Past either end it holds to the end row, and near an edge
    /// the list scrolls, as it does for a drag.
    fn swipe_to(&mut self, store: &mut Store, geo: Geo, pt: Pos2) {
        let Some(hub) = self.hub.clone() else { return };
        let Some(col) = self.side.swipe.as_ref().map(|(sw, _)| sw.col) else { return };
        let rows: Vec<LayoutRow> = {
            let Some(cache) = self.cache.as_ref() else { return };
            let layout = &cache.layout;
            if layout.rows.is_empty() || layout.height <= 0.0 {
                return;
            }
            let y = ((pt.y - geo.origin.y) as f64).clamp(0.0, layout.height - 0.01);
            let Some(at) = row_at_y(layout, y) else { return };
            let slots: Vec<Slot> = layout.rows.iter().map(|r| swipe_slot(store.doc(), r, col)).collect();
            let Some((sw, _)) = self.side.swipe.as_mut() else { return };
            sw.pass(at, &slots).into_iter().map(|i| layout.rows[i].clone()).collect()
        };
        let on = self.side.swipe.as_ref().is_some_and(|(sw, _)| sw.on);
        for r in &rows {
            swipe_set(store, &hub, r, col, on);
        }
        if pt.y < geo.view.top() + 22.0 {
            self.scroll.1 -= 10.0;
        } else if pt.y > geo.view.bottom() - 22.0 {
            self.scroll.1 += 10.0;
        }
    }

    /// A button was pressed and let go: if the pointer is still on it, it does its thing.
    fn release_button(&mut self, store: &mut Store, geo: Geo, pr: Press, pt: Pos2) {
        let detailed = !self.clean;
        let Some(hub) = self.hub.clone() else { return };
        // Where the row is now, and the part under the pointer.
        let (part_now, rect, id, other, folder_state) = {
            let Some(cache) = self.cache.as_ref() else { return };
            let doc = store.doc();
            let Some(i) = row_of_node(doc, &cache.layout, &pr.node) else { return };
            let r = &cache.layout.rows[i];
            let rect = row_rect(geo, r);
            let layers = list(doc, "layers");
            match &r.kind {
                RowKind::Folder { folder, depth, collapsed, .. } => (part_at(&folder_parts(rect, *depth), pt), rect, s_or_empty(folder, "id").to_string(), None, Some((folder.clone(), *collapsed))),
                RowKind::Layer { layer, half, in_folder, depth, tracks, .. } => {
                    let l = &layers[*layer];
                    let shape = shape_of(detailed, l, &mask_links(doc), *in_folder, *depth, tracks.len(), half.is_some());
                    (part_at(&layer_parts(rect, &shape), pt), rect, s_or_empty(l, "id").to_string(), half.map(|h| s_or_empty(&layers[h], "id").to_string()), None)
                }
                RowKind::Prop { .. } => return,
            }
        };
        if part_now != pr.part {
            return;
        }
        if let Some((folder, collapsed)) = folder_state {
            match pr.part {
                Part::Twisty => self.tl.toggle_folder(&id, None),
                Part::Eye => {
                    let vis = has(&folder, "visible");
                    hub.run(store, |ops| ops.set_folder_visible(&id, !vis));
                }
                Part::More => {
                    let (n, first) = self.cache.as_ref().and_then(|c| c.layout.rows.iter().find_map(|r| match &r.kind { RowKind::Folder { folder: f, layer_ids, .. } if s_or_empty(f, "id") == id => Some((layer_ids.len(), layer_ids.first().cloned())), _ => None })).unwrap_or((0, None));
                    let entries = layer_menu::folder_menu(&folder, n, collapsed, first.as_deref(), &self.side.acts);
                    self.side.open_menu(pos2(rect.right() - 30.0, rect.bottom() + 2.0), entries);
                }
                _ => {}
            }
            return;
        }
        // What the layer is like now (small facts only: the document can be big).
        let (visible, is_mask, hidden_n, locked_n, onion_off, pixel_half, vector_half) = {
            let layers = list(store.doc(), "layers");
            let Some(l) = layers.iter().find(|x| s_or_empty(x, "id") == id) else { return };
            let o = other.as_deref().and_then(|oid| layers.iter().find(|x| s_or_empty(x, "id") == oid));
            let both: Vec<&Value> = std::iter::once(l).chain(o).collect();
            let kind_id = |k: &str| both.iter().find(|x| s(x, "kind") == Some(k)).map(|x| s_or_empty(x, "id").to_string());
            (has(l, "visible"), has(l, "mask"), both.iter().filter(|x| !has(x, "visible")).count(), both.iter().filter(|x| has(x, "locked")).count(), l.get("onion") == Some(&Value::Bool(false)), kind_id("pixel"), kind_id("vector"))
        };
        let pair_row = other.is_some();
        match pr.part {
            Part::Eye => {
                if is_mask {
                    hub.run(store, |ops| ops.set_mask_on(&id, !visible));
                } else if pair_row {
                    hub.run_say(store, |ops| ops.set_pair_visible(&id, hidden_n > 0));
                } else {
                    hub.run_say(store, |ops| ops.set_layer_visible(&id, !visible));
                }
            }
            Part::Lock => {
                if pair_row {
                    hub.run_say(store, |ops| ops.set_pair_locked(&id, locked_n < 2));
                } else {
                    hub.run_say(store, |ops| ops.set_layer_locked(&id, locked_n == 0));
                }
            }
            Part::Onion => {
                hub.run_say(store, |ops| ops.set_layer_onion(&id, onion_off));
            }
            Part::Solo => {
                let mut mem = hub.solo.borrow_mut();
                hub.ops(store).toggle_solo(&id, &mut mem);
            }
            Part::More => {
                Self::pick_row_layer(store, &id, other.as_deref());
                let entries = if pair_row { layer_menu::pair_menu(store.doc(), &id, &self.side.acts) } else { layer_menu::layer_menu(store.doc(), &id, &self.side.acts) };
                self.side.open_menu(pos2(rect.right() - 4.0 - 10.5 - 10.5, rect.bottom() + 2.0), entries);
            }
            Part::MaskLink => {
                if let Some(partner) = mask_partner(store.doc(), &id) {
                    Self::pick_layer(store, &partner, None);
                }
            }
            Part::Half(k) => {
                if let Some(h) = if k == 0 { pixel_half } else { vector_half } {
                    Self::pick_layer(store, &h, None);
                }
            }
            _ => {}
        }
    }

    /// A right-click: pick what is under it and open its menu.
    fn right_click(&mut self, store: &mut Store, geo: Geo, pt: Pos2) {
        let detailed = !self.clean;
        enum Pick {
            Folder(Value, usize, bool, Option<String>),
            Layer { id: String, other: Option<String>, part: Part },
        }
        let pick = {
            let Some(cache) = self.cache.as_ref() else { return };
            let Some(i) = row_at(&cache.layout, geo, pt) else { return };
            let r = &cache.layout.rows[i];
            let rect = row_rect(geo, r);
            let doc = store.doc();
            let layers = list(doc, "layers");
            match &r.kind {
                RowKind::Prop { .. } => return,
                RowKind::Folder { folder, layer_ids, collapsed, .. } => Pick::Folder(folder.clone(), layer_ids.len(), *collapsed, layer_ids.first().cloned()),
                RowKind::Layer { layer, half, in_folder, depth, tracks, .. } => {
                    let l = &layers[*layer];
                    let shape = shape_of(detailed, l, &mask_links(doc), *in_folder, *depth, tracks.len(), half.is_some());
                    Pick::Layer { id: s_or_empty(l, "id").to_string(), other: half.map(|h| s_or_empty(&layers[h], "id").to_string()), part: part_at(&layer_parts(rect, &shape), pt) }
                }
            }
        };
        match pick {
            Pick::Folder(folder, n, collapsed, first) => {
                let entries = layer_menu::folder_menu(&folder, n, collapsed, first.as_deref(), &self.side.acts);
                self.side.open_menu(pt, entries);
            }
            Pick::Layer { id, other, part } => {
                if let (Part::Half(k), Some(oid)) = (part, other.as_deref()) {
                    // A half's chip opens that half's own menu.
                    let pick_id = {
                        let layers = list(store.doc(), "layers");
                        [id.as_str(), oid].into_iter().find(|x| layers.iter().find(|l| s_or_empty(l, "id") == *x).is_some_and(|l| (s(l, "kind") == Some("pixel")) == (k == 0))).unwrap_or(&id).to_string()
                    };
                    Self::pick_layer(store, &pick_id, None);
                    let entries = layer_menu::half_menu(store.doc(), &pick_id, &self.side.acts);
                    self.side.open_menu(pt, entries);
                    return;
                }
                Self::pick_row_layer(store, &id, other.as_deref());
                let entries = if other.is_some() { layer_menu::pair_menu(store.doc(), &id, &self.side.acts) } else { layer_menu::layer_menu(store.doc(), &id, &self.side.acts) };
                self.side.open_menu(pt, entries);
            }
        }
    }

    /// What the column draws over the rows: the tip, the drag, the name box, the menu.
    pub(super) fn side_post(&mut self, ui: &mut Ui, env: &mut Env, store: &mut Store, geo: Geo, hover: Option<Pos2>) {
        let ctx = ui.ctx().clone();
        // The tip for the part under the pointer (not while dragging, or a menu is up).
        if let (Some(h), true) = (hover.filter(|h| geo.view.contains(*h)), self.side.drag.is_none() && self.side.menu.is_none()) {
            if let Some((rect, tip, key)) = self.tip_at(store, geo, h) {
                // `.tl-layer`, `.tl-twisty`, `.tl-icon-btn`, `.tl-prop` and the rest of the column are all `cursor: pointer`.
                crate::app::shell::pointer::set(&ctx, crate::app::shell::pointer::Pointer::Pointer);
                if !tip.is_empty() {
                    let id = ui.scope_id().with(("tl-side-tip", key));
                    super::a11y::button(ui.interact(rect, id, Sense::hover()).tip(tip.clone()), tip);
                }
            }
        }
        // The thing being dragged follows the pointer.
        if let (Some(d), Some(pt)) = (&self.side.drag, ctx.input(|i| i.pointer.interact_pos())) {
            let name = match &d.node {
                Node::Layer(id) => list(store.doc(), "layers").iter().find(|l| s_or_empty(l, "id") == id).map(|l| s_or_empty(l, "name").to_string()),
                Node::Folder(id) => store.doc().get("folders").and_then(|fs| fs.get(id)).map(|f| s_or_empty(f, "name").to_string()),
            }
            .unwrap_or_default();
            let p = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("tl-side-ghost")));
            let g = p.layout_no_wrap(name, env.font(600, env.small()), env.pal.text);
            let r = Rect::from_min_size(pt + vec2(12.0, 8.0), g.size() + vec2(24.0, 10.0));
            p.rect_filled(r, CornerRadius::same(env.radius() as u8), crate::app::shell::widgets::with_alpha(env.pal.raised, 0.95));
            p.rect_stroke(r, CornerRadius::same(env.radius() as u8), Stroke::new(1.0, env.pal.accent), StrokeKind::Inside);
            p.galley(r.min + vec2(12.0, 5.0), g, env.pal.text);
        }
        self.name_boxes(ui, env, store, geo);
        // The menu.
        if let Some(om) = self.side.menu.as_mut() {
            let fresh = std::mem::replace(&mut om.fresh, false);
            let out = menu::show(&ctx, env.pal, env.look, &om.menu);
            match out {
                menu::Outcome::Open => {}
                menu::Outcome::Live(run) => {
                    if let Some(hub) = self.hub.clone() {
                        run(store, &hub);
                        hub.run_pending(store);
                    }
                }
                menu::Outcome::Close => {
                    if !fresh {
                        self.side.menu = None;
                    }
                }
                menu::Outcome::Picked(run) => {
                    self.side.menu = None;
                    if let (Some(run), Some(hub)) = (run, self.hub.clone()) {
                        run(store, &hub);
                        hub.run_pending(store);
                    }
                    self.take_side_acts(&ctx);
                }
            }
        }
        let _ = Align2::LEFT_TOP;
    }

    /// The box, the tip and a key for the part at a point.
    fn tip_at(&self, store: &Store, geo: Geo, pt: Pos2) -> Option<(Rect, String, (usize, Part))> {
        let cache = self.cache.as_ref()?;
        let i = row_at(&cache.layout, geo, pt)?;
        let r = &cache.layout.rows[i];
        let rect = row_rect(geo, r);
        let doc = store.doc();
        let layers = list(doc, "layers");
        match &r.kind {
            RowKind::Folder { folder, depth, collapsed, .. } => {
                let parts = folder_parts(rect, *depth);
                let part = part_at(&parts, pt);
                let box_ = parts.iter().find(|p| p.0 == part).map_or(rect, |p| p.1);
                Some((box_, folder_tip(folder, *collapsed, part), (i, part)))
            }
            RowKind::Prop { track, .. } => {
                let n = track.keys.len();
                Some((rect, format!("{}: {n} key{}. Click to pick them all.", track.label, if n == 1 { "" } else { "s" }), (i, Part::Row)))
            }
            RowKind::Layer { layer, half, in_folder, depth, tracks, open } => {
                let l = &layers[*layer];
                let links = mask_links(doc);
                let shape = shape_of(!self.clean, l, &links, *in_folder, *depth, tracks.len(), half.is_some());
                let parts = layer_parts(rect, &shape);
                let part = part_at(&parts, pt);
                let box_ = parts.iter().find(|p| p.0 == part).map_or(rect, |p| p.1);
                let labels: Vec<String> = tracks.iter().map(|t| t.label.clone()).collect();
                Some((box_, layer_tip(doc, l, half.map(|h| &layers[h]), part, *open, &labels, &links), (i, part)))
            }
        }
    }

    /// The name box for a layer or a folder being renamed, over its row; keeps or drops the new name when it closes.
    fn name_boxes(&mut self, ui: &mut Ui, env: &mut Env, store: &mut Store, geo: Geo) {
        let target: Option<Node> = match (&self.tl.editing, &self.side.folder_edit) {
            (Some(e), _) if e.kind == EditKind::Layer => Some(Node::Layer(e.id.clone())),
            (_, Some(f)) => Some(Node::Folder(f.clone())),
            _ => None,
        };
        let Some(node) = target else {
            self.side.box_key = None;
            return;
        };
        // Where it goes, and the name it starts with.
        let found = {
            let Some(cache) = self.cache.as_ref() else { return };
            let doc = store.doc();
            row_of_node(doc, &cache.layout, &node).map(|i| {
                let r = &cache.layout.rows[i];
                let rect = row_rect(geo, r);
                let layers = list(doc, "layers");
                match &r.kind {
                    RowKind::Folder { folder, depth, .. } => {
                        let nx = folder_parts(rect, *depth).iter().find(|p| p.0 == Part::Name).map_or(rect.left(), |p| p.1.left());
                        (rect, nx, s_or_empty(folder, "name").to_string(), false)
                    }
                    RowKind::Layer { layer, half, in_folder, depth, .. } => {
                        let l = &layers[*layer];
                        let nx = name_x(rect.left(), !self.clean, if *in_folder { *depth } else { 0 });
                        let pair_row = half.is_some();
                        (rect, nx, if pair_row { pair_name(s_or_empty(l, "name")) } else { s_or_empty(l, "name").to_string() }, pair_row)
                    }
                    RowKind::Prop { .. } => (rect, rect.left(), String::new(), false),
                }
            })
        };
        let Some((rect, nx, name, pair_row)) = found else {
            // The row is gone (folded away, or deleted): there is nothing to name.
            self.tl.editing = self.tl.editing.take().filter(|e| e.kind != EditKind::Layer);
            self.side.folder_edit = None;
            self.side.box_key = None;
            return;
        };
        if !geo.view.intersects(rect) {
            return;
        }
        let key = match &node {
            Node::Layer(id) => format!("l:{id}"),
            Node::Folder(id) => format!("f:{id}"),
        };
        let first = self.side.box_key.as_deref() != Some(key.as_str());
        if first {
            self.side.buf = name;
            self.side.box_key = Some(key);
        }
        let box_rect = Rect::from_min_max(pos2(nx - 2.0, rect.center().y - 11.0), pos2(rect.right() - 6.0, rect.center().y + 11.0)).intersect(geo.view);
        let out = name_box::show(ui, env, box_rect, &mut self.side.buf, first);
        if out == name_box::NameBox::Open {
            return;
        }
        let text = std::mem::take(&mut self.side.buf);
        self.side.box_key = None;
        match &node {
            Node::Layer(_) => self.tl.editing = None,
            Node::Folder(_) => self.side.folder_edit = None,
        }
        if out == name_box::NameBox::Keep {
            if let Some(hub) = self.hub.clone() {
                match &node {
                    Node::Layer(id) if pair_row => {
                        hub.run_say(store, |ops| ops.rename_pair(id, &text));
                    }
                    Node::Layer(id) => {
                        hub.run_say(store, |ops| ops.rename_layer(id, &text));
                    }
                    Node::Folder(id) => {
                        hub.run(store, |ops| ops.rename_folder(id, &text));
                    }
                }
            }
        }
    }

    /// What the layer column needs to draw itself.
    pub(super) fn side_view(&self, hover: Option<Pos2>) -> SideView<'_> {
        SideView { hover: if self.side.menu.is_some() { None } else { hover }, drag: self.side.drag.as_ref() }
    }

    pub(super) fn sizes_now(&self) -> Sizes {
        Sizes::of(!self.clean)
    }
}

//! Tile mode's neighbour slots on the canvas: pointing at one of the eight copies round the drawing names it ("Bench lower 1", or "Same as
//! this one") and says how to change it, and a right-click on it opens a small menu: show another artboard there, put the repeat back,
//! flip it, or give this layout to every artboard. The picks are saved in the drawing (`fl_doc::tiles::slots`).

use crate::app::canvas::CanvasView;
use crate::app::shell::menu_ui::{self, Node};
use crate::app::shell::theme::Palette;
use crate::app::shell::widgets::with_alpha;
use crate::app::shell::Shell;
use egui::{pos2, vec2, Color32, Context, CornerRadius, Pos2, Rect, Shape, Stroke, StrokeKind};
use fl_doc::jv::f_or;
use fl_doc::store::Store;
use fl_doc::tiles::slots::{self, Layout};

/// The menu's rows for a layout: what is ticked and what is greyed, as plain data (the ids come back from the menu when one is picked).
pub fn rows(doc: &serde_json::Value, slot: u8) -> Vec<Node> {
    let layout: Layout = slots::layout_of(doc);
    let cur = &layout[slot as usize - 1];
    let tile = slots::is_tile_doc(doc);
    let boards = slots::sources(doc);
    let cmd = |id: &str, label: &str, enabled: bool, checked: bool, why: Option<&str>| Node::Command { id: id.into(), label: label.into(), caps: Vec::new(), enabled, checked, why: why.map(str::to_string) };
    let mut out = Vec::new();
    if boards.is_empty() {
        let why = if tile { "There is no other tile in the set yet. Add one in the Tileset panel, and it will be here to pick." } else { "There is no other artboard to show yet. Add one from the Artboards panel, and it will be here to pick." };
        out.push(cmd("none", "Show another tile", false, false, Some(why)));
    } else {
        let rows = boards.iter().map(|(id, name)| cmd(&format!("board:{id}"), name, true, cur.board.as_deref() == Some(id.as_str()), None)).collect();
        out.push(Node::Submenu { label: "Show another tile".into(), rows });
    }
    out.push(cmd("same", "Same as this one", true, cur.board.is_none(), None));
    out.push(Node::Separator);
    out.push(cmd("flipx", "Flip left to right", true, cur.flip_x, None));
    out.push(cmd("flipy", "Flip top to bottom", true, cur.flip_y, None));
    // A tile keeps its own layout; sharing one across artboards is for drawing whole artboards as tiles.
    if !tile {
        out.push(Node::Separator);
        out.push(cmd("share", "Use this layout for every artboard", true, false, None));
    }
    out
}

/// What a picked row does to the saved picks: the new `tileSlots` (None removes the field) and the words for the undo step.
pub fn apply(doc: &serde_json::Value, slot: u8, id: &str) -> Option<(Option<serde_json::Value>, &'static str)> {
    Some(match id {
        "same" => (slots::after_pick(doc, slot, None), "Tile mode: same tile in a slot"),
        "flipx" => (slots::after_flip(doc, slot, true), "Tile mode: flip a slot left to right"),
        "flipy" => (slots::after_flip(doc, slot, false), "Tile mode: flip a slot top to bottom"),
        "share" => (slots::after_share(doc), "Tile mode: same layout for every artboard"),
        _ => {
            let board = id.strip_prefix("board:")?;
            (slots::after_pick(doc, slot, Some(board)), "Tile mode: show another tile in a slot")
        }
    })
}

struct Open {
    slot: u8,
    at: Pos2,
    st: menu_ui::State,
}

/// The slot menu while it is open.
#[derive(Default)]
pub struct SlotUi {
    open: Option<Open>,
    /// The first press of what may be a double-click on a slot: when, which slot, and how many undo steps there were before it.
    press: Option<(f64, u8, usize)>,
    /// Undo steps to go back to once the double-click's own clicks have landed (each may have drawn a dot).
    trim: Option<usize>,
}

/// How long the second click of a double-click may take, in seconds (egui's own limit is shorter).
const DOUBLE: f64 = 0.5;

impl SlotUi {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Opens the menu for a slot, where it was double-clicked.
    pub fn open(&mut self, slot: u8, at: Pos2) {
        self.open = Some(Open { slot, at, st: menu_ui::State { open: Some(0), ..Default::default() } });
    }

    /// A press in a slot at `now` with `steps` undo steps so far: the first of a double-click keeps the count, the second leaves it.
    pub fn pressed(&mut self, now: f64, slot: u8, steps: usize) {
        if !self.press.is_some_and(|(t, s, _)| s == slot && now - t <= DOUBLE) {
            self.press = Some((now, slot, steps));
        }
    }

    /// A double-click on a slot: opens its menu, and whatever its two clicks drew there is taken back (with the pen in hand they each
    /// make a dot), so only the menu is left.
    pub fn double_clicked(&mut self, now: f64, slot: u8, at: Pos2) {
        if let Some((t, s, steps)) = self.press.take() {
            if s == slot && now - t <= DOUBLE {
                self.trim = Some(steps);
            }
        }
        self.open(slot, at);
    }

    /// Draws the menu and does what is picked, as one undo step. Closes on a pick, a click away or Esc.
    pub fn show(&mut self, ctx: &Context, shell: &mut Shell, store: &mut Store) {
        // The frame after the double-click, once its strokes are in: back to before them.
        if let Some(steps) = self.trim.take() {
            trim_to(store, steps);
        }
        let Some(o) = self.open.as_mut() else { return };
        let rows = rows(store.doc(), o.slot);
        let anchor = Rect::from_min_size(o.at, vec2(1.0, 1.0));
        let (pal, look) = (shell.palette().clone(), shell.look());
        let res = menu_ui::dropdown(ctx, &mut o.st, anchor, &rows, &pal, look, shell.icons_mut(), &[anchor]);
        let slot = o.slot;
        let mut keep = o.st.open.is_some();
        if let Some(id) = res.run {
            keep = false;
            let doc = store.doc().clone();
            if let Some((to, label)) = apply(&doc, slot, &id) {
                slots::put(store, label, to);
            }
        }
        if let Some(why) = res.explain {
            shell.say(why);
        }
        if !keep {
            self.open = None;
        }
    }
}

/// The slot the pointer is in, as long as tile mode is on and nothing else has the pointer. Used for the hover name and the right-click.
pub fn slot_under(canvas: &CanvasView, store: &Store, rect: egui::Rect, p: Pos2) -> Option<u8> {
    if !rect.contains(p) {
        return None;
    }
    canvas.tile_slot_at(store, p, rect)
}

/// Where a slot lies on the window: its four corners.
fn slot_corners(canvas: &CanvasView, store: &Store, rect: Rect, n: u8) -> Option<[Pos2; 4]> {
    let (dx, dy) = slots::offset(n)?;
    let doc = store.doc();
    let (w, h) = (f_or(doc, "width", 0.0), f_or(doc, "height", 0.0));
    let (x0, y0) = (dx as f64 * w, dy as f64 * h);
    Some([(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)].map(|c| canvas.doc_to_window(c, rect)))
}

/// Points at a copy in tile mode: the slot is outlined and named, with a hint for how to change it. Nothing while a button is down (the
/// pen is drawing there), a menu is open, or another window is over the pointer.
pub fn paint_hover(ctx: &Context, canvas: &CanvasView, store: &Store, rect: Rect, pal: &Palette, menu_open: bool) {
    if menu_open || store.ui().playing || ctx.input(|i| i.pointer.any_down()) {
        return;
    }
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    if ctx.layer_id_at(p).is_some_and(|l| l.order != egui::Order::Background) {
        return;
    }
    let Some(n) = slot_under(canvas, store, rect, p) else { return };
    let Some(corners) = slot_corners(canvas, store, rect, n) else { return };
    let doc = store.doc();
    let name = slots::slot_name(doc, &slots::layout_of(doc)[n as usize - 1]);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("tile-slot-hover"))).with_clip_rect(rect);
    painter.add(Shape::closed_line(corners.to_vec(), Stroke::new(2.0, pal.accent)));
    // The labels sit in the middle of the part of the slot that shows, so they are never lost off the window.
    let (min, max) = corners.iter().fold((pos2(f32::MAX, f32::MAX), pos2(f32::MIN, f32::MIN)), |(a, b), c| (pos2(a.x.min(c.x), a.y.min(c.y)), pos2(b.x.max(c.x), b.y.max(c.y))));
    let seen = Rect::from_min_max(min, max).intersect(rect);
    if seen.width() < 24.0 || seen.height() < 24.0 {
        return;
    }
    let mut y = seen.center().y - 16.0;
    for (text, strong) in [(name, true), ("Double-click to change".to_string(), false)] {
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(if strong { 14.0 } else { 12.0 }), if strong { pal.tip_fg } else { pal.tip_soft });
        let size = galley.size() + vec2(20.0, 10.0);
        let r = Rect::from_center_size(pos2(seen.center().x, y + size.y / 2.0), size);
        painter.rect(r, CornerRadius::same(8), with_alpha(pal.tip_bg, 0.94), Stroke::new(1.0, pal.tip_line), StrokeKind::Inside);
        painter.galley(r.center() - galley.size() / 2.0, galley, Color32::WHITE);
        y += size.y + 4.0;
    }
}

/// Undoes until there are `steps` undo steps (what a double-click's own clicks drew).
fn trim_to(store: &mut Store, steps: usize) {
    let mut left = store.history_list().0.len().saturating_sub(steps);
    while left > 0 {
        store.undo();
        left -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc() -> serde_json::Value {
        json!({"artboards": [{"id": "a", "name": "Bench upper"}, {"id": "b", "name": "Bench middle", "content": {"width": 8, "height": 8}}], "activeArtboard": "a", "width": 8, "height": 8})
    }

    fn labels(rows: &[Node]) -> Vec<String> {
        rows.iter()
            .map(|n| match n {
                Node::Command { label, .. } => label.clone(),
                Node::Submenu { label, rows } => format!("{label} > {}", labels(rows).join(", ")),
                Node::Separator => "-".into(),
                _ => "?".into(),
            })
            .collect()
    }

    #[test]
    fn the_menu_offers_the_other_boards_and_the_ways_to_change_a_slot() {
        let r = rows(&doc(), 2);
        assert_eq!(labels(&r), ["Show another tile > Bench middle", "Same as this one", "-", "Flip left to right", "Flip top to bottom", "-", "Use this layout for every artboard"]);
    }

    #[test]
    fn with_no_other_board_picking_one_is_greyed_with_a_reason() {
        let r = rows(&json!({"width": 8, "height": 8}), 2);
        match &r[0] {
            Node::Command { enabled, why, .. } => assert!(!enabled && why.is_some()),
            _ => panic!("expected a greyed row"),
        }
    }

    #[test]
    fn inside_a_tileset_tile_the_menu_offers_the_other_tiles() {
        let d = json!({"width": 8, "height": 8, "ext": {"tiles.neighbours": [{"id": "tile:2", "name": "Bench middle", "doc": {}}, {"id": "tile:3", "name": "Bench lower", "doc": {}}]}});
        assert_eq!(labels(&rows(&d, 2)), ["Show another tile > Bench middle, Bench lower", "Same as this one", "-", "Flip left to right", "Flip top to bottom"]);
        assert_eq!(apply(&d, 2, "board:tile:3").unwrap().0, Some(json!({"artboard-1": {"2": {"board": "tile:3"}}})));
        let alone = json!({"width": 8, "height": 8, "ext": {"tiles.neighbours": []}});
        match &rows(&alone, 2)[0] {
            Node::Command { enabled, why, .. } => assert!(!enabled && why.as_deref().is_some_and(|w| w.contains("Tileset panel"))),
            _ => panic!("expected a greyed row"),
        }
    }

    #[test]
    fn what_is_in_use_is_ticked() {
        let mut d = doc();
        d["tileSlots"] = json!({"a": {"2": {"board": "b", "flipX": true}}});
        let ticked: Vec<String> = rows(&d, 2).iter().flat_map(|n| match n {
            Node::Command { label, checked: true, .. } => vec![label.clone()],
            Node::Submenu { rows, .. } => rows.iter().filter_map(|r| match r { Node::Command { label, checked: true, .. } => Some(label.clone()), _ => None }).collect(),
            _ => vec![],
        }).collect();
        assert_eq!(ticked, ["Bench middle", "Flip left to right"]);
        // Another slot is untouched: it shows this one.
        let other: Vec<String> = rows(&d, 4).iter().filter_map(|n| match n { Node::Command { label, checked: true, .. } => Some(label.clone()), _ => None }).collect();
        assert_eq!(other, ["Same as this one"]);
    }

    #[test]
    fn a_picked_row_gives_the_new_picks() {
        let d = doc();
        assert_eq!(apply(&d, 2, "board:b").unwrap().0, Some(json!({"a": {"2": {"board": "b"}}})));
        assert_eq!(apply(&d, 6, "flipy").unwrap().0, Some(json!({"a": {"6": {"flipY": true}}})));
        assert!(apply(&d, 2, "nonsense").is_none());
        assert_eq!(apply(&d, 2, "same").unwrap().0, None);
    }

    /// Double-click a copy to change it: the menu opens, and what the two clicks drew is taken back to the count before the first.
    #[test]
    fn a_double_click_on_a_copy_opens_its_menu_and_takes_back_its_dots() {
        let mut u = SlotUi::default();
        u.pressed(10.0, 3, 5);
        u.pressed(10.2, 3, 6);
        u.double_clicked(10.3, 3, Pos2::ZERO);
        assert!(u.is_open());
        assert_eq!(u.trim, Some(5), "back to before the first click");
        let mut u = SlotUi::default();
        u.pressed(10.0, 2, 5);
        u.pressed(10.2, 3, 6);
        u.double_clicked(10.3, 3, Pos2::ZERO);
        assert_eq!(u.trim, Some(6), "the first press was on another copy: only the second is its own");
        let mut u = SlotUi::default();
        u.pressed(10.0, 3, 5);
        u.pressed(11.0, 3, 6);
        u.double_clicked(11.1, 3, Pos2::ZERO);
        assert_eq!(u.trim, Some(6), "a slow second press starts afresh");
    }
}

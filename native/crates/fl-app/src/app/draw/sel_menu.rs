//! The selection's right-click menu on the canvas: the clipboard, then align and space out, flip and arrange, each from the commands
//! that already do them, so their keys, words and greyed reasons come along.

use crate::app::shell::menu_ui::{self, Node};
use crate::app::shell::Shell;
use super::edit::active_layer;
use super::pick::picked_bounds;
use super::Draw;
use egui::{vec2, Context, Pos2, Rect};
use fl_doc::jv::{f_or, list};
use fl_doc::store::Store;
use fl_pixel::px::doc_to_pixel;

/// What is picked, which decides the rows: shapes and pixels on the page, cells on a tile map, or a bone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Shapes,
    Tiles,
    Bone,
    /// Nothing picked: a right-click with the pencil or the brush.
    Canvas,
}

/// The rows, as command ids ("-" a line). Submenus are (their words, their ids).
pub struct Layout {
    pub top: &'static [&'static str],
    pub subs: &'static [(&'static str, &'static [&'static str])],
    pub end: &'static [&'static str],
}

const CLIPBOARD: &[&str] = &["edit.cut", "edit.copy", "edit.paste", "edit.duplicate", "edit.delete"];

/// Shapes and pixels: the clipboard, then Align and space out, Flip and Arrange.
const SHAPES: Layout = Layout {
    top: CLIPBOARD,
    subs: &[
        ("Align and space out", &["select.alignLeft", "select.alignCentre", "select.alignRight", "-", "select.alignTop", "select.alignMiddle", "select.alignBottom", "-", "select.spreadAcross", "select.spreadDown", "-", "select.alignToPage"]),
        ("Flip", &["select.flipH", "select.flipV"]),
        ("Arrange", &["arrange.front", "arrange.forward", "arrange.backward", "arrange.back", "-", "arrange.group", "arrange.ungroup"]),
    ],
    end: &["select.none"],
};

/// Picked cells on a tile map: the clipboard, Flip (the block mirrored, each tile turned to match) and Send to another layer. Align,
/// space out and arrange are left out on purpose: cells sit on the grid, so lining them up has no meaning, and Arrange is for shapes.
const TILES: Layout = Layout {
    top: CLIPBOARD,
    subs: &[("Flip", &["select.flipH", "select.flipV"]), ("Send to another layer", &["tiles.moveToLayer", "tiles.copyToLayer"])],
    end: &["select.none"],
};

/// A picked bone: what you do to a bone. There is no clipboard for bones, so no cut, copy or paste.
const BONE: Layout = Layout {
    top: &["rig.renameBone", "rig.togglePin", "-", "rig.addChildBone"],
    subs: &[("Pick another bone", &["rig.pickParent", "rig.pickChild"])],
    end: &["rig.deleteBone", "rig.deleteBranch"],
};

/// The page itself, with nothing picked: a right-click with the pencil or the brush (a right drag rubs out instead).
const CANVAS: Layout = Layout {
    top: &["edit.undo", "edit.redo", "-", "edit.paste", "select.all"],
    subs: &[],
    end: &["colors.swap", "view.fit"],
};

pub fn layout(kind: Kind) -> &'static Layout {
    match kind {
        Kind::Shapes => &SHAPES,
        Kind::Tiles => &TILES,
        Kind::Bone => &BONE,
        Kind::Canvas => &CANVAS,
    }
}

/// Every command id a kind's menu names, in order.
#[cfg(test)]
pub fn offered(kind: Kind) -> Vec<&'static str> {
    let l = layout(kind);
    l.top.iter().chain(l.subs.iter().flat_map(|(_, s)| s.iter())).chain(l.end.iter()).copied().filter(|i| *i != "-").collect()
}

/// The menu while it is open: what it is for, where it opened, and its own keys and hover.
pub struct SelMenu {
    pub kind: Kind,
    pub at: Pos2,
    pub st: menu_ui::State,
}

impl SelMenu {
    pub fn open(at: Pos2, kind: Kind) -> SelMenu {
        SelMenu { kind, at, st: menu_ui::State { open: Some(0), ..Default::default() } }
    }

    fn rows(&self, shell: &Shell) -> Vec<Node> {
        let l = layout(self.kind);
        let mut rows = shell.command_rows(l.top);
        rows.push(Node::Separator);
        for (label, ids) in l.subs {
            let sub = shell.command_rows(ids);
            if !sub.is_empty() {
                rows.push(Node::Submenu { label: label.to_string(), rows: sub });
            }
        }
        rows.push(Node::Separator);
        rows.extend(shell.command_rows(l.end));
        rows
    }

    /// Draws the menu. False once it has closed (a pick, a click away or Esc); a pick runs its command.
    pub fn show(&mut self, ctx: &Context, shell: &mut Shell) -> bool {
        let rows = self.rows(shell);
        let anchor = Rect::from_min_size(self.at, vec2(1.0, 1.0));
        let (pal, look) = (shell.palette().clone(), shell.look());
        let res = menu_ui::dropdown(ctx, &mut self.st, anchor, &rows, &pal, look, shell.icons_mut(), &[anchor]);
        if let Some(id) = res.run {
            shell.request(&id);
            return false;
        }
        if let Some(why) = res.explain {
            shell.say(why);
        }
        self.st.open.is_some()
    }
}

impl Draw {
    /// Is anything picked that the menu is for: shapes, pixels, or tile cells with the tile Select tool in hand?
    pub fn anything_picked(&self, store: &Store) -> bool {
        !store.ui().selection.is_empty() || self.px.has_selection() || (store.ui().tool == "tile-select" && !self.tile.sel.picked.is_empty())
    }

    /// What a right-click at `art` is on, when something is picked. A selection tool in hand takes a right-click anywhere (a pick is what it
    /// is for); any other tool only when the click lands on the picked things, so a right-click elsewhere is left alone.
    pub fn menu_kind_at(&mut self, store: &Store, select_tool: bool, art: (f64, f64)) -> Option<Kind> {
        if store.ui().tool == "tile-select" {
            return (!self.tile.sel.picked.is_empty()).then_some(Kind::Tiles);
        }
        let shapes = !store.ui().selection.is_empty();
        if !(shapes || self.px.has_selection()) {
            return None;
        }
        (select_tool || self.on_picked(store, art)).then_some(Kind::Shapes)
    }

    /// Is `art` on the picked shapes (inside the box round them) or on a selected pixel?
    fn on_picked(&mut self, store: &Store, art: (f64, f64)) -> bool {
        let sel = self.selected_now(store);
        if !sel.is_empty() {
            let parts = self.current_parts_now(store);
            if let Some(b) = picked_bounds(store.doc(), &self.kinds, sel.iter(), &parts) {
                if art.0 >= b.x && art.0 <= b.x + b.w && art.1 >= b.y && art.1 <= b.y + b.h {
                    return true;
                }
            }
        }
        let Some(mask) = self.px.selection() else { return false };
        let ui = store.ui();
        let (li, _) = active_layer(store.doc(), ui.active_layer_id.as_deref());
        let Some(layer) = li.and_then(|i| list(store.doc(), "layers").get(i)) else { return false };
        let c = doc_to_pixel(art.0, art.1, f_or(layer, "pixelSize", 1.0).max(1.0));
        c.x >= 0 && c.y >= 0 && (c.x as usize) < mask.width && (c.y as usize) < mask.height && mask.bits[c.y as usize * mask.width + c.x as usize] != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_the_menu_names_is_a_real_one() {
        let reg = crate::app::shell::data::load_registry();
        for kind in [Kind::Shapes, Kind::Tiles, Kind::Bone, Kind::Canvas] {
            for id in offered(kind) {
                assert!(reg.get_command(id).is_some(), "{id} is not a command ({kind:?})");
            }
        }
    }

    #[test]
    fn each_kind_offers_what_makes_sense_for_it() {
        let shapes = offered(Kind::Shapes);
        for id in ["edit.cut", "edit.copy", "edit.paste", "edit.duplicate", "edit.delete", "select.alignLeft", "select.spreadAcross", "select.flipH", "select.flipV", "arrange.front", "select.none"] {
            assert!(shapes.contains(&id), "shapes lack {id}");
        }
        // Cells: the clipboard, flip and send to a layer; no align, space out or arrange, which mean nothing on a grid.
        let tiles = offered(Kind::Tiles);
        for id in ["edit.cut", "edit.copy", "edit.paste", "edit.duplicate", "edit.delete", "select.flipH", "select.flipV", "tiles.moveToLayer", "tiles.copyToLayer", "select.none"] {
            assert!(tiles.contains(&id), "tiles lack {id}");
        }
        assert!(!tiles.iter().any(|i| i.starts_with("arrange.") || i.starts_with("select.align") || i.starts_with("select.spread")));
        // Bones: what you do to a bone, with no clipboard.
        let bone = offered(Kind::Bone);
        assert!(bone.contains(&"rig.deleteBone") && bone.contains(&"rig.renameBone") && bone.contains(&"rig.addChildBone"));
        assert!(!bone.iter().any(|i| i.starts_with("edit.")));
    }

    #[test]
    fn a_menu_row_is_never_a_command_twice() {
        for kind in [Kind::Shapes, Kind::Tiles, Kind::Bone, Kind::Canvas] {
            let mut ids = offered(kind);
            let n = ids.len();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), n, "{kind:?} lists a command twice");
        }
    }
}

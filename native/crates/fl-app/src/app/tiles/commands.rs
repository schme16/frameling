//! The tile commands (`src/tiles/commands.ts`): what each one does, when it is on and when it is ticked. Written as plain functions of the store
//! and the tile state, so the palette, the menus, the keys and the tests all land the same way; `register` hands them to the shell's table.

use super::TileHub;
use crate::app::draw::tile::AUTO_EDGES;
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::choices::Choices;
use fl_doc::doc::find_layer;
use fl_doc::jv::{f, list, s};
use fl_doc::store::Store;
use fl_doc::tiles::cells::{mirror_flags, rotate_flags};
use fl_doc::tiles::cover::{drawing_cover, Cover};
use fl_doc::tiles::model::{find_tile, tiles_of};
use fl_doc::tiles::ops::Tiles;
use fl_doc::tiles::slots;
use fl_doc::boards::artboards_of;
use fl_doc::tiles::terrain::has_terrain_tiles;
use fl_doc::tiles::ui::ShapeMode;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

/// Every tile command the native app answers (the tile mode toggle is the view's, `tiles.export` the export dialog's).
pub const IDS: [&str; 33] = [
    "tiles.addLayer", "tiles.gridStart", "tiles.new", "tiles.newAndDraw", "tiles.edit", "tiles.done", "tiles.duplicate", "tiles.delete", "tiles.flipX", "tiles.flipY", "tiles.rotate", "tiles.nextTile",
    "tiles.prevTile", "tiles.solid", "tiles.drawBox", "tiles.drawShape", "tiles.clearShapes", "tiles.oneWay", "tiles.showShapes", "tiles.addValue", "tiles.addTerrain", "tiles.makeEdgeTiles",
    "tiles.guessEdges", "tiles.autoEdges", "tiles.coverReplace", "tiles.coverKeep", "tiles.coverAsk", "tiles.coverMine",
    "tiles.slotsPick", "tiles.slotsReset", "tiles.slotsShare", "tiles.selectAll", "tiles.selectNone",
];

/// The four ways a drawing can answer "tiles in the way": its own three, or none (use the person's preference).
pub fn cover_of(id: &str) -> Option<Option<Cover>> {
    match id {
        "tiles.coverReplace" => Some(Some(Cover::Replace)),
        "tiles.coverKeep" => Some(Some(Cover::Keep)),
        "tiles.coverAsk" => Some(Some(Cover::Ask)),
        "tiles.coverMine" => Some(None),
        _ => None,
    }
}

fn has_tile_layer(st: &Store) -> bool {
    list(&st.root_doc(), "layers").iter().any(|l| s(l, "kind") == Some("tilemap"))
}

fn root_has_tiles(t: &Tiles, st: &Store) -> bool {
    t.with_root(st, |r| !tiles_of(r).is_empty())
}

/// The tile the shape, value and terrain commands work on: the one open on the canvas, else the one you paint with.
fn target(t: &Tiles, st: &Store) -> u32 {
    let k = t.editing_key(st);
    if k != 0 { k } else { t.ui.brush }
}

fn has_target(t: &Tiles, st: &Store) -> bool {
    let k = target(t, st);
    t.with_root(st, |r| find_tile(r, k).is_some())
}

fn has_shapes(t: &Tiles, st: &Store) -> bool {
    t.tile_props(st, target(t, st)).get("collision").is_some_and(|c| !list(c, "shapes").is_empty())
}

fn on_map(t: &Tiles, st: &Store) -> bool {
    root_has_tiles(t, st) && find_layer(st.doc(), st.ui().active_layer_id.as_deref()).is_some_and(|l| s(l, "kind") == Some("tilemap"))
}

fn square(t: &Tiles, st: &Store) -> bool {
    t.with_root(st, |r| r.get("tileset").filter(|x| x.is_object()).is_some_and(|ts| f(ts, "tileWidth") == f(ts, "tileHeight")))
}

fn terrain_chosen(t: &Tiles, st: &Store) -> u32 {
    t.with_root(st, |r| {
        let list_ = r.get("tileset").map(|x| list(x, "terrains")).unwrap_or(&[]);
        if list_.iter().any(|x| f(x, "id") == t.ui.terrain as f64) { t.ui.terrain } else { list_.first().map(|x| f(x, "id") as u32).unwrap_or(0) }
    })
}

fn step_brush(t: &mut Tiles, st: &mut Store, dir: i64) {
    let keys: Vec<u32> = t.with_root(st, |r| tiles_of(r).iter().map(|x| f(x, "key") as u32).collect());
    if keys.is_empty() {
        return;
    }
    let i = keys.iter().position(|k| *k == t.ui.brush).map_or(-1, |i| i as i64);
    let n = keys.len() as i64;
    t.pick_tile(st, keys[((i + dir + n) % n) as usize]);
}

/// Is the command on right now?
pub fn enabled(id: &str, t: &Tiles, st: &Store) -> bool {
    match id {
        "tiles.edit" => t.with_root(st, |r| find_tile(r, t.ui.brush).is_some()),
        "tiles.duplicate" | "tiles.delete" => !t.targets(st).is_empty(),
        "tiles.selectAll" => t.order(st).len() >= 2,
        "tiles.selectNone" => t.ui.sel.is_group(&t.order(st)),
        "tiles.done" => t.editing_key(st) != 0,
        "tiles.flipX" | "tiles.flipY" => on_map(t, st),
        "tiles.rotate" => on_map(t, st) && square(t, st),
        "tiles.nextTile" | "tiles.prevTile" | "tiles.showShapes" | "tiles.addValue" | "tiles.addTerrain" | "tiles.export" => root_has_tiles(t, st),
        "tiles.solid" | "tiles.drawBox" | "tiles.drawShape" => has_target(t, st),
        "tiles.clearShapes" | "tiles.oneWay" => has_shapes(t, st),
        "tiles.makeEdgeTiles" => t.with_root(st, |r| r.get("tileset").is_some_and(|x| !list(x, "terrains").is_empty())),
        "tiles.guessEdges" => has_target(t, st) && t.tile_props(st, target(t, st)).contains_key("terrain"),
        "tiles.autoEdges" => t.with_root(st, |r| has_terrain_tiles(r.get("tileset"))),
        "tiles.coverReplace" | "tiles.coverKeep" | "tiles.coverAsk" | "tiles.coverMine" => has_tile_layer(st),
        "tiles.slotsReset" => slots::has_layout(st.doc()),
        "tiles.slotsShare" => !slots::is_tile_doc(st.doc()) && slots::has_layout(st.doc()) && artboards_of(st.doc()).len() > 1,
        _ => true,
    }
}

/// Is the command ticked? None when it is not a switch.
pub fn checked(id: &str, t: &Tiles, st: &Store, choices: &Choices) -> Option<bool> {
    match id {
        "tiles.tileMode" => Some(t.ui.tile_mode),
        "tiles.oneWay" => Some(t.tile_props(st, target(t, st)).get("collision").is_some_and(|c| c.get("oneWay") == Some(&Value::Bool(true)))),
        "tiles.showShapes" => Some(t.ui.show_shapes),
        "tiles.autoEdges" => Some(choices.current_choice(AUTO_EDGES).as_deref() == Some("on")),
        _ => cover_of(id).map(|c| drawing_cover(&st.root_doc()) == c),
    }
}

/// Does what the command says.
pub fn run(id: &str, t: &mut Tiles, st: &mut Store, choices: &Choices) {
    let show = |t: &mut Tiles| t.panels.push("tileset".into());
    match id {
        "tiles.tileMode" => t.ui.tile_mode = !t.ui.tile_mode,
        "tiles.addLayer" => {
            t.add_tilemap_layer(st, None);
            show(t);
        }
        "tiles.gridStart" => {
            show(t);
            t.ui.size_form = true;
        }
        "tiles.new" => {
            t.new_tile(st, false);
            show(t);
        }
        "tiles.newAndDraw" => {
            t.new_tile(st, true);
            show(t);
        }
        "tiles.edit" => {
            let b = t.ui.brush;
            t.edit_tile(st, b);
        }
        "tiles.done" => t.finish_edit(st),
        // With several tiles chosen these do all of them, as one undo step.
        "tiles.duplicate" => {
            let keys = t.targets(st);
            t.duplicate_tiles(st, &keys, None);
        }
        "tiles.delete" => {
            let keys = t.targets(st);
            t.delete_tiles(st, &keys);
        }
        "tiles.selectAll" => {
            let order = t.order(st);
            t.ui.brush = t.ui.sel.select_all(&order, t.ui.brush);
            show(t);
        }
        "tiles.selectNone" => t.ui.sel.clear(),
        "tiles.flipX" => t.ui.flags = mirror_flags(t.ui.flags, true),
        "tiles.flipY" => t.ui.flags = mirror_flags(t.ui.flags, false),
        "tiles.rotate" => t.ui.flags = rotate_flags(t.ui.flags, 1),
        "tiles.nextTile" => step_brush(t, st, 1),
        "tiles.prevTile" => step_brush(t, st, -1),
        "tiles.solid" => {
            let k = target(t, st);
            t.solid_tile(st, k);
            show(t);
        }
        "tiles.drawBox" | "tiles.drawShape" => {
            let k = target(t, st);
            t.draw_shape(st, k, if id == "tiles.drawBox" { ShapeMode::Box } else { ShapeMode::Polygon });
            show(t);
        }
        "tiles.clearShapes" => {
            let k = target(t, st);
            t.clear_shapes(st, k);
        }
        "tiles.oneWay" => {
            let k = target(t, st);
            let on = t.tile_props(st, k).get("collision").is_some_and(|c| c.get("oneWay") == Some(&Value::Bool(true)));
            t.set_one_way(st, k, !on);
        }
        "tiles.showShapes" => t.ui.show_shapes = !t.ui.show_shapes,
        "tiles.addValue" => {
            show(t);
            t.ui.value_form = true;
        }
        "tiles.addTerrain" => {
            t.add_terrain(st, None);
            show(t);
        }
        "tiles.makeEdgeTiles" => {
            let c = terrain_chosen(t, st);
            if t.make_edge_tiles(st, c) > 0 {
                show(t);
            }
        }
        "tiles.guessEdges" => {
            let k = target(t, st);
            t.guess_edges(st, k);
        }
        "tiles.autoEdges" => {
            let on = choices.current_choice(AUTO_EDGES).as_deref() == Some("on");
            choices.set_choice(AUTO_EDGES, Some(if on { "off" } else { "on" }));
        }
        "tiles.slotsPick" => {
            t.ui.tile_mode = true;
            t.says.push("Right-click a copy round your drawing to choose what shows there.".into());
        }
        "tiles.slotsReset" => {
            let to = slots::after_reset(st.doc());
            slots::put(st, "Tile mode: same tile in every slot", to);
        }
        "tiles.slotsShare" => {
            let to = slots::after_share(st.doc());
            slots::put(st, "Tile mode: same layout for every artboard", to);
        }
        _ => {
            if let Some(c) = cover_of(id) {
                t.set_cover(st, c);
            }
        }
    }
}

/// The tile tools a person picks with a key or the palette (the Collision tool has no place on the rail: Box and Shape in the panel bring it up).
pub const TOOLS: [&str; 6] = ["tile-brush", "tile-rect", "tile-fill", "tile-eraser", "tile-picker", "tile-select"];

/// `toolEnabled(['tilemap'])`: the picked layer (else the top one) is a tilemap, or there is no layer at all.
fn works_here(store: &Store) -> bool {
    let doc = store.doc();
    let layers = fl_doc::jv::list(doc, "layers");
    match fl_doc::doc::find_layer(doc, store.ui().active_layer_id.as_deref()).or_else(|| layers.last()) {
        None => true,
        Some(l) => l.get("kind").and_then(serde_json::Value::as_str) == Some("tilemap"),
    }
}

fn tool_words(id: &str) -> &'static str {
    match id {
        "tile-brush" => "tile brush",
        "tile-rect" => "tile rectangle",
        "tile-fill" => "tile fill",
        "tile-eraser" => "tile eraser",
        "tile-select" => "tile select",
        _ => "tile picker",
    }
}

/// Hands the tile commands to the shell's table (the tile mode switch is the view's own).
pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, hub: &TileHub, choices: &Choices) {
    for id in TOOLS {
        let (st, st2, st3) = (store.clone(), store.clone(), store.clone());
        table.register(
            &format!("tools.{id}"),
            Handler::new(move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.set_ui(fl_doc::store::UiPatch { tool: Some(id.to_string()), ..Default::default() });
                }
            })
            .checked(move || st2.try_borrow().map(|s| s.ui().tool == id).unwrap_or(false))
            // They share keys with the drawing tools (R is Rectangle too), so a key goes to the one that works on this kind of layer.
            .enabled(move || st3.try_borrow().map(|s| works_here(&s)).unwrap_or(true))
            .reason(move || Some(format!("The {} tool works on a tilemap layer. Pick one in the Layers panel, or add one.", tool_words(id)))),
        );
    }
    for id in IDS {
        let (st, tl, ch) = (store.clone(), hub.tiles.clone(), choices.clone());
        let (st2, tl2) = (store.clone(), hub.tiles.clone());
        let mut h = Handler::new(move || {
            let (Ok(mut s), Ok(mut t)) = (st.try_borrow_mut(), tl.try_borrow_mut()) else { return };
            run(id, &mut t, &mut s, &ch);
        })
        .enabled(move || match (st2.try_borrow(), tl2.try_borrow()) {
            (Ok(s), Ok(t)) => enabled(id, &t, &s),
            _ => true,
        });
        if matches!(id, "tiles.oneWay" | "tiles.showShapes" | "tiles.autoEdges") || cover_of(id).is_some() {
            let (st3, tl3, ch3) = (store.clone(), hub.tiles.clone(), choices.clone());
            h = h.checked(move || match (st3.try_borrow(), tl3.try_borrow()) {
                (Ok(s), Ok(t)) => checked(id, &t, &s, &ch3).unwrap_or(false),
                _ => false,
            });
        }
        table.register(id, h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store() -> Store {
        Store::new(json!({"width": 8, "height": 8, "layers": [], "drawings": {}, "artboards": [{"id": "a", "name": "Upper"}, {"id": "b", "name": "Lower", "content": {"width": 8, "height": 8, "layers": []}}], "activeArtboard": "a"}))
    }

    fn go(id: &str, t: &mut Tiles, st: &mut Store) {
        run(id, t, st, &Choices::new(fl_doc::owners::Owners::new(), None));
    }

    #[test]
    fn picking_turns_tile_mode_on_and_says_how_to_choose() {
        let (mut t, mut st) = (Tiles::default(), store());
        assert!(enabled("tiles.slotsPick", &t, &st));
        go("tiles.slotsPick", &mut t, &mut st);
        assert!(t.ui.tile_mode);
        assert!(t.says.iter().any(|s| s.contains("Right-click")));
    }

    #[test]
    fn reset_and_share_wait_for_a_pick_and_undo_cleanly() {
        let (mut t, mut st) = (Tiles::default(), store());
        assert!(!enabled("tiles.slotsReset", &t, &st) && !enabled("tiles.slotsShare", &t, &st));
        let to = slots::after_pick(&st.root_doc(), 2, Some("b"));
        assert!(slots::put(&mut st, "pick", to));
        assert!(enabled("tiles.slotsReset", &t, &st) && enabled("tiles.slotsShare", &t, &st));
        go("tiles.slotsShare", &mut t, &mut st);
        // Board "b" would show itself in that slot, so only "a" says anything.
        assert_eq!(st.root_doc()["tileSlots"], json!({"a": {"2": {"board": "b"}}}));
        go("tiles.slotsReset", &mut t, &mut st);
        assert!(st.root_doc().get("tileSlots").is_none());
        st.undo();
        assert!(slots::has_layout(&st.root_doc()));
    }

    fn with_tiles(n: usize) -> (Tiles, Store, Vec<u32>) {
        let (mut t, mut st) = (Tiles::default(), store());
        for _ in 0..n {
            t.new_tile(&mut st, false);
        }
        let keys = t.order(&st);
        (t, st, keys)
    }

    #[test]
    fn duplicate_and_delete_work_on_every_chosen_tile_in_one_step() {
        let (mut t, mut st, keys) = with_tiles(4);
        t.ui.sel.set(&keys, &keys[1..3], keys[2]);
        t.ui.brush = keys[2];
        go("tiles.duplicate", &mut t, &mut st);
        assert_eq!(st.undo_label(), Some("Duplicate 2 tiles"));
        assert_eq!(t.order(&st).len(), 6);
        let group = t.targets(&st);
        go("tiles.delete", &mut t, &mut st);
        assert_eq!(st.undo_label(), Some("Delete 2 tiles"));
        assert_eq!(t.order(&st).len(), 4);
        assert!(group.iter().all(|k| !t.order(&st).contains(k)));
        st.undo();
        assert_eq!(t.order(&st).len(), 6);
    }

    #[test]
    fn select_all_and_none_are_commands() {
        let (mut t, mut st, keys) = with_tiles(3);
        assert!(enabled("tiles.selectAll", &t, &st) && !enabled("tiles.selectNone", &t, &st));
        go("tiles.selectAll", &mut t, &mut st);
        assert_eq!(t.ui.sel.group(&keys), keys);
        assert!(enabled("tiles.selectNone", &t, &st));
        go("tiles.selectNone", &mut t, &mut st);
        assert!(!t.ui.sel.is_group(&keys));
        let (t1, st1, _) = with_tiles(1);
        assert!(!enabled("tiles.selectAll", &t1, &st1));
    }

    #[test]
    fn a_change_that_changes_nothing_makes_no_undo_step() {
        let mut st = store();
        let before = st.undo_label().map(str::to_string);
        assert!(!slots::put(&mut st, "nothing", None));
        assert_eq!(st.undo_label().map(str::to_string), before);
    }
}

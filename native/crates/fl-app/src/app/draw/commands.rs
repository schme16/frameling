//! The drawing tools' commands, handed to the shell's table so the palette, the menus and the keys run them one way: picking a tool
//! (`tools.<id>` from `src/ui/dynamic.ts`), `eraser.bit` (`src/tools/eraser.ts`), and what you do with the selection
//! (`src/tools/edit-commands.ts`). The registry already lists them; this says the native app does them. Picking a tool sets the one
//! field the tool rail sets too (`ui.tool`), so the two agree. The selection's commands only queue a `ToolCmd`: the tools run it on
//! the next frame, the same way they run a pen stroke.

use super::clip::{selected_shapes, Arrange, ToolCmd};
use crate::app::ask::{Queue, ToastOpts};
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::choices::Choices;
use fl_doc::jv::{list, s};
use fl_doc::store::{Store, UiPatch};
use std::cell::RefCell;
use std::rc::Rc;

/// The tools this wave draws with, as the registry knows them.
pub const TOOLS: &[&str] = &["brush", "pencil", "eraser", "text", "rect", "ellipse", "line", "polygon", "star", "fill", "select", "select-lasso", "select-polygon", "select-magnetic", "soft-brush", "airbrush", "highlighter", "soft-eraser", "smudge", "charcoal", "pen", "points", "zoom", "camera", "motion-path", "shape-hints", "shape-builder", "notes", "hand", "transform", "marks", "record-move"];

/// The commands that work on the selection: id, what they queue, and the keys the registry gives them.
pub const SELECTION: &[(&str, ToolCmd)] = &[
    ("select.all", ToolCmd::SelectAll),
    ("select.none", ToolCmd::SelectNone),
    ("edit.delete", ToolCmd::Delete),
    ("edit.duplicate", ToolCmd::Duplicate),
    ("edit.copy", ToolCmd::Copy),
    ("edit.cut", ToolCmd::Cut),
    ("edit.paste", ToolCmd::Paste),
    ("select.flipH", ToolCmd::Flip { horizontal: true }),
    ("select.flipV", ToolCmd::Flip { horizontal: false }),
    ("arrange.forward", ToolCmd::Arrange(Arrange::Forward)),
    ("arrange.backward", ToolCmd::Arrange(Arrange::Backward)),
    ("arrange.front", ToolCmd::Arrange(Arrange::Front)),
    ("arrange.back", ToolCmd::Arrange(Arrange::Back)),
    ("tiles.moveToLayer", ToolCmd::Tiles(super::tile::select::TileCmd::ToLayer { moving: true })),
    ("tiles.copyToLayer", ToolCmd::Tiles(super::tile::select::TileCmd::ToLayer { moving: false })),
    ("select.nudgeLeft", ToolCmd::Nudge { dx: -1.0, dy: 0.0 }),
    ("select.nudgeRight", ToolCmd::Nudge { dx: 1.0, dy: 0.0 }),
    ("select.nudgeUp", ToolCmd::Nudge { dx: 0.0, dy: -1.0 }),
    ("select.nudgeDown", ToolCmd::Nudge { dx: 0.0, dy: 1.0 }),
    ("select.nudgeLeftMore", ToolCmd::Nudge { dx: -10.0, dy: 0.0 }),
    ("select.nudgeRightMore", ToolCmd::Nudge { dx: 10.0, dy: 0.0 }),
    ("select.nudgeUpMore", ToolCmd::Nudge { dx: 0.0, dy: -10.0 }),
    ("select.nudgeDownMore", ToolCmd::Nudge { dx: 0.0, dy: 10.0 }),
];

/// `enabled` for each: they need a selection, a drawing with shapes, or something copied.
/// What `clip_has` says: a bit for each thing the commands need to know. Shapes have been copied; pixels have been copied; pixels are selected.
pub const HAS_SHAPES: u8 = 1;
pub const HAS_PIXELS: u8 = 2;
pub const HAS_PIXEL_SELECTION: u8 = 4;
/// A transform is open with something changed (Apply and Put back are on), and there is a box to put the pivot in the middle of.
pub const XFORM_DIRTY: u8 = 8;
pub const XFORM_BOX: u8 = 16;
/// Cells are picked on a tilemap layer, and tiles have been copied.
pub const HAS_TILE_SELECTION: u8 = 32;
pub const HAS_TILES: u8 = 64;

fn enabled(cmd: &ToolCmd, store: &Store, flags: u8) -> bool {
    let clip_has = flags & HAS_SHAPES != 0;
    // On a tilemap layer the selection is of cells, which the Select tool looks after.
    if matches!(cmd, ToolCmd::Tiles(_)) {
        return super::on_tile_layer(store) && flags & HAS_TILE_SELECTION != 0;
    }
    if super::on_tile_layer(store) {
        return match cmd {
            ToolCmd::SelectAll => true,
            ToolCmd::Paste => flags & HAS_TILES != 0,
            ToolCmd::SelectNone | ToolCmd::Copy | ToolCmd::Cut | ToolCmd::Delete | ToolCmd::Duplicate | ToolCmd::Flip { .. } | ToolCmd::Nudge { .. } => flags & HAS_TILE_SELECTION != 0,
            _ => false,
        };
    }
    // On a pixel layer the selection is of pixels, which the pixel tools look after.
    if matches!(cmd, ToolCmd::Nudge { .. }) && super::many::takes_arrows(store) {
        return true;
    }
    if super::on_pixel_layer(store) {
        return match cmd {
            ToolCmd::Copy | ToolCmd::Cut | ToolCmd::Duplicate => flags & HAS_PIXEL_SELECTION != 0,
            ToolCmd::Paste => flags & (HAS_PIXELS | HAS_SHAPES) != 0 || super::paste_in::outside_waiting(),
            _ => matches!(cmd, ToolCmd::SelectAll | ToolCmd::SelectNone | ToolCmd::Delete | ToolCmd::Flip { .. } | ToolCmd::Nudge { .. } | ToolCmd::Invert),
        };
    }
    let ui = store.ui();
    let has_selection = !selected_shapes(store).is_empty();
    match cmd {
        ToolCmd::SelectAll => super::active_shapes(store).len() > 0,
        ToolCmd::SelectNone => !ui.selection.is_empty(),
        ToolCmd::Paste => {
            let (li, _) = super::active_layer(store.doc(), ui.active_layer_id.as_deref());
            (clip_has || flags & HAS_PIXELS != 0 || super::paste_in::outside_waiting()) && li.is_some_and(|i| s(&list(store.doc(), "layers")[i], "kind") == Some("vector"))
        }
        _ => has_selection,
    }
}

/// `setLayerDrawMode`: a vector layer's drawing mode, one undo step. False when there is no such vector layer or it is already so.
pub fn set_draw_mode(store: &mut Store, layer_id: &str, merge: bool) -> bool {
    let Some(i) = list(store.doc(), "layers").iter().position(|l| s(l, "id") == Some(layer_id) && s(l, "kind") == Some("vector")) else { return false };
    if (s(&list(store.doc(), "layers")[i], "drawMode") == Some("merge")) == merge {
        return false;
    }
    store.update(if merge { "Merge drawing on" } else { "Merge drawing off" }, |d| {
        d.put_key(&fl_doc::path!["layers", i], "drawMode", merge.then(|| serde_json::json!("merge")));
    }, fl_doc::store::UpdateOpts::default());
    true
}

/// The layer drawn on (the picked one, else the top one) when it is a vector layer: its id, name and whether it merges shapes.
pub fn merge_layer(store: &Store) -> Option<(String, String, bool)> {
    let doc = store.doc();
    let l = fl_doc::doc::find_layer(doc, store.ui().active_layer_id.as_deref()).or_else(|| list(doc, "layers").last())?;
    (s(l, "kind") == Some("vector")).then(|| (s(l, "id").unwrap_or("").to_string(), s(l, "name").unwrap_or("").to_string(), s(l, "drawMode") == Some("merge")))
}

pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, choices: &Choices, asks: &Queue, cmds: &Rc<RefCell<Vec<ToolCmd>>>, clip_has: &Rc<std::cell::Cell<u8>>) {
    super::transform::register(table, store, choices, cmds, clip_has);
    for id in TOOLS {
        let (st, tool) = (store.clone(), id.to_string());
        let (st2, tool2) = (store.clone(), id.to_string());
        let h = Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(UiPatch { tool: Some(tool.clone()), ..Default::default() });
            }
        })
        .checked(move || st2.try_borrow().map(|s| s.ui().tool == tool2).unwrap_or(false));
        // Select has a twin for pixel layers on the same key (`tools.pixel-select`): each answers on its own kind of layer.
        let st3 = store.clone();
        let h = if id.starts_with("select") { h.enabled(move || st3.try_borrow().map(|s| !super::on_pixel_layer(&s)).unwrap_or(true)) } else { h };
        table.register(&format!("tools.{id}"), h);
    }
    // The Width tool is off the rail: the palette and Edit points reach it.
    let (st, st2) = (store.clone(), store.clone());
    table.register(
        "width.tool",
        Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(UiPatch { tool: Some("width".into()), ..Default::default() });
            }
        })
        .enabled(move || {
            st2.try_borrow()
                .map(|s| super::edit::active_layer(s.doc(), s.ui().active_layer_id.as_deref()).0.is_some_and(|i| fl_doc::jv::s(&list(s.doc(), "layers")[i], "kind") == Some("vector")))
                .unwrap_or(true)
        })
        .reason(|| Some("Pick a vector layer first, because the Width tool shapes vector lines.".to_string())),
    );
    // "Eraser rubs out just the bit": on, the eraser cuts lines; off, it removes whole lines.
    let (c1, c2, q) = (choices.clone(), choices.clone(), asks.clone());
    let h = Handler::new(move || {
        let next = if c1.current_choice("eraser.vectorWay").as_deref() == Some("whole") { "bit" } else { "whole" };
        c1.set_choice("eraser.vectorWay", Some(next));
        q.toast(if next == "bit" { "The eraser now rubs out just the bit you drag over." } else { "The eraser now removes whole lines." }, ToastOpts::default());
    })
    .checked(move || c2.current_choice("eraser.vectorWay").as_deref() != Some("whole"));
    table.register("eraser.bit", h);
    // "Selecting picks just the bit I went round": the box and lasso pick points inside (parts) or the whole shape (`select.vectorScope`).
    let (c1, c2, q) = (choices.clone(), choices.clone(), asks.clone());
    let parts = |c: &Choices| super::pick::Scope::of(&c.current_choice(super::select::SCOPE_CHOICE).unwrap_or_default()) == super::pick::Scope::Parts;
    let h = Handler::new(move || {
        let next = if parts(&c1) { "whole" } else { "parts" };
        c1.set_choice(super::select::SCOPE_CHOICE, Some(next));
        q.toast(if next == "parts" { "Selecting now picks just the bit you drag round. Hold Ctrl to pick the whole shape for one drag." } else { "Selecting now picks the whole shape. Hold Ctrl to pick just the bit for one drag." }, ToastOpts::default());
    })
    .checked(move || parts(&c2));
    table.register("select.scope", h);
    // The selection tool's two options, each on or off for good: the Transform handles, and picking what you can see on any layer.
    for (id, choice, now_on, now_off) in [
        ("select.handles", super::sel_xf::HANDLES_CHOICE, "Select now has the Transform handles. Drag a corner, the middle of a side or the round knob; Enter keeps the change.", "Select is back to its own corner and round handles."),
        ("select.autoLayer", super::sel_xf::AUTO_LAYER_CHOICE, "Select now picks whatever you can see, on any layer, and the layer list follows.", "Select now picks only from the layer you are on."),
    ] {
        let (c1, c2, q) = (choices.clone(), choices.clone(), asks.clone());
        table.register(
            id,
            Handler::new(move || {
                let on = super::sel_xf::is_on(c1.current_choice(choice).as_deref());
                c1.set_choice(choice, Some(if on { "off" } else { "on" }));
                q.toast(if on { now_off } else { now_on }, ToastOpts::default());
            })
            .checked(move || super::sel_xf::is_on(c2.current_choice(choice).as_deref())),
        );
    }
    // Hold to tidy: on or off for good (`draw.holdToTidy`), and tidying picked lines now (`arrange.tidyStroke`).
    let (c1, c2, q) = (choices.clone(), choices.clone(), asks.clone());
    table.register(
        "draw.holdToTidy",
        Handler::new(move || {
            let on = c1.remembered_choice(super::quick::TIDY_CHOICE).as_deref() == Some("on");
            c1.set_choice(super::quick::TIDY_CHOICE, Some(if on { "off" } else { "on" }));
            q.toast(if on { "Hold to tidy is off. Your lines stay as you draw them." } else { "Hold to tidy is on. Keep the pen still at the end of a line, circle or box." }, ToastOpts::default());
        })
        .checked(move || c2.remembered_choice(super::quick::TIDY_CHOICE).as_deref() == Some("on")),
    );
    let (st, q) = (store.clone(), cmds.clone());
    table.register(
        "arrange.tidyStroke",
        Handler::new({
            let q = q.clone();
            move || q.borrow_mut().push(ToolCmd::Edit(crate::app::edit::cmds::EditCmd::TidySelected))
        })
        .enabled(move || st.try_borrow().map(|s| super::clip::selected_shapes(&s).iter().any(|v| v.get("type").and_then(|t| t.as_str()) == Some("stroke"))).unwrap_or(false))
        .reason(|| Some("Select a brush line first.".to_string())),
    );
    super::arrange_cmds::register(table, store, cmds);
    // J: the layer's drawing mode (merge or object drawing).
    let (st, st2, q) = (store.clone(), store.clone(), asks.clone());
    let h = Handler::new(move || {
        let Ok(mut s) = st.try_borrow_mut() else { return };
        match merge_layer(&s) {
            Some((id, name, merge)) => {
                set_draw_mode(&mut s, &id, !merge);
                q.toast(&if merge { format!("{name}: shapes now stay separate.") } else { format!("{name}: shapes now merge together.") }, ToastOpts::default());
            }
            None => {
                q.toast("Merge drawing works on vector layers. Pick one in the timeline first.", ToastOpts::default());
            }
        }
    })
    .enabled(move || st2.try_borrow().map(|s| merge_layer(&s).is_some()).unwrap_or(true));
    let st3 = store.clone();
    table.register("draw.toggleMerge", h.checked(move || st3.try_borrow().map(|s| merge_layer(&s).is_some_and(|l| l.2)).unwrap_or(false)));
    // What you do with the selection.
    for (id, cmd) in SELECTION {
        let (q, c) = (cmds.clone(), cmd.clone());
        let (st, has, c2) = (store.clone(), clip_has.clone(), cmd.clone());
        let h = Handler::new(move || q.borrow_mut().push(c.clone())).enabled(move || st.try_borrow().map(|s| enabled(&c2, &s, has.get())).unwrap_or(true));
        let h = if matches!(cmd, ToolCmd::Tiles(_)) { h.reason(|| Some("Pick some tiles first: use the Select tool on a tile layer and drag a box over them.".to_string())) } else { h };
        table.register(id, if matches!(cmd, ToolCmd::Nudge { .. }) { h.repeats() } else { h });
    }
}

//! Layouts for pictures, asked for by the screenshot harness (`FRAMELING_DOCK_DEMO=split|float|float-tabs|drag|band|folded`, and
//! `FRAMELING_FLOAT_AT=x,y` for where a window goes on the desktop). Nothing here runs unless that is set.

use egui::ViewportId;

use super::drag::{DragKind, DragState};
use super::model::*;
use super::ui::{Dock, Drag};

pub fn apply(dock: &mut Dock) {
    let Ok(name) = std::env::var("FRAMELING_DOCK_DEMO") else { return };
    let at: (f64, f64) = std::env::var("FRAMELING_FLOAT_AT").ok().and_then(|s| s.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))).unwrap_or((300.0, 200.0));
    {
        let mut m = dock.model.borrow_mut();
        for n in name.split('+') {
            match n {
                "split" => m.stack_panels_in("layers", "colors", Zone::Right, 0.4),
                "float" => m.float_placement("layers", at.0, at.1, 360.0, 300.0),
                // A window with two panels in it, so its tabs show (the Titled window style puts them in a row under its name).
                "float-tabs" => {
                    m.float_placement("layers", at.0, at.1, 360.0, 300.0);
                    if let Some(id) = m.layout().floats.last().map(|f| f.id.clone()) {
                        m.place_panel("colors", &DropTarget::Float { id, index: None });
                    }
                }
                "float2" => m.float_placement("preview", at.0 + 40.0, at.1 + 40.0, 320.0, 260.0),
                // A panel brought to the front of its group (the tabs side), for pictures.
                "front-layers" => m.show_panel("layers"),
                "front-colors" => m.show_panel("colors"),
                "front-tool-options" => m.show_panel("tool-options"),
                "front-effects" => m.show_panel("effects"),
                "front-particles" => m.show_panel("particles"),
                "front-rig" => m.show_panel("rig"),
                "front-tileset" => m.show_panel("tileset"),
                "front-lipsync" => m.show_panel("lipsync"),
                "left-effects" => m.move_panel("effects", Zone::Left, None),
                "folded" => m.toggle_collapsed(Zone::Right, Some(true)),
                "rail-float" => m.place_tools(ToolsPlace::Float, Some((at.0, at.1)), false),
                "rail-top" => m.place_tools(ToolsPlace::Zone(Zone::Top), None, false),
                "rail-bottom" => m.place_tools(ToolsPlace::Zone(Zone::Bottom), None, false),
                "rail-right" => m.place_tools(ToolsPlace::Zone(Zone::Right), None, false),
                "left" => {
                    m.move_panel("notes", Zone::Left, None);
                    m.move_panel("history", Zone::Left, None);
                }
                // Any panel docked along the bottom, brought to the front (`bottom-layers`), or just brought to the front (`show-layers`).
                w if w.starts_with("bottom-") && !w.starts_with("bottomh-") => {
                    m.move_panel(&w["bottom-".len()..], Zone::Bottom, None);
                    m.show_panel(&w["bottom-".len()..]);
                }
                // A panel docked on the right (`side-scripts`), for the two that start along the bottom.
                w if w.starts_with("side-") => {
                    m.move_panel(&w["side-".len()..], Zone::Right, None);
                    m.show_panel(&w["side-".len()..]);
                }
                w if w.starts_with("show-") => m.show_panel(&w["show-".len()..]),
                // The bottom's height (`bottomh-220`).
                w if w.starts_with("bottomh-") => {
                    if let Ok(n) = w["bottomh-".len()..].parse::<f64>() {
                        m.resize_zone(Zone::Bottom, n, false);
                    }
                }
                // The right side's width, for narrow and wide pictures (`right-200`).
                w if w.starts_with("right-") => {
                    if let Ok(n) = w["right-".len()..].parse::<f64>() {
                        m.resize_zone(Zone::Right, n, false);
                    }
                }
                _ => {}
            }
        }
        m.save_due = false;
    }
    // Reset panels to defaults, with a window out: the dock asks what to do with the window.
    if name.split('+').any(|n| n == "ask") {
        dock.shared.pending.borrow_mut().push(super::menus::Act::PutBack);
    }
    let target = if name.contains("band") {
        Some(DropTarget::zone(Zone::Left))
    } else if name.contains("drag") {
        Some(DropTarget::Zone { zone: Zone::Right, index: Some(2), group: None, split: None })
    } else {
        None
    };
    if name.contains("drag") || name.contains("band") {
        let (x, y) = std::env::var("FRAMELING_POINTER").ok().and_then(|s| s.split_once(',').and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?)))).unwrap_or((1180.0, 72.0));
        let state = DragState { kind: DragKind::Panel, panels: vec!["timeline".into()], label: "Timeline".into(), x, y, target, tools_at: None };
        dock.st.drag = Some(Drag { state, from: ViewportId::from_hash_of("demo"), float: None });
    }
}

/// `FRAMELING_DOCK_DEMO=...+select`: every shape of the drawing on show picked, for pictures of the panels that only have something to
/// say once something is picked (Position and size, Align, Effects on shapes...).
/// The file opens on a worker, so this is tried every frame until there is something to pick, then once.
pub fn select(store: &std::rc::Rc<std::cell::RefCell<fl_doc::store::Store>>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.load(Ordering::Relaxed) {
        return;
    }
    let Ok(name) = std::env::var("FRAMELING_DOCK_DEMO") else {
        DONE.store(true, Ordering::Relaxed);
        return;
    };
    if !name.split('+').any(|n| n == "select") {
        DONE.store(true, Ordering::Relaxed);
        return;
    }
    let ids: Vec<String> = {
        let st = store.borrow();
        let ui = st.ui();
        let Some(d) = crate::app::draw::edit::active_drawing(st.doc(), ui.active_layer_id.as_deref(), ui.frame) else { return };
        fl_doc::jv::list(&d, "shapes").iter().filter_map(|sh| sh.get("id").and_then(|v| v.as_str()).map(str::to_string)).collect()
    };
    if ids.is_empty() {
        return;
    }
    store.borrow_mut().set_ui(fl_doc::store::UiPatch { selection: Some(ids), ..Default::default() });
    DONE.store(true, Ordering::Relaxed);
}

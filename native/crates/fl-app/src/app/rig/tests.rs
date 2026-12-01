//! The rig screens: the tools told what the pen did through the same path the app uses, the commands the registry lists, and the Rig
//! panel's bone list. (The edits themselves are held to today's in `fl-doc`'s `tests/rig_ops.rs`.)

use fl_doc::choices::Choices;
use fl_doc::jv::{list, s};
use fl_doc::owners::Owners;
use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::store::Store;
use fl_pen::buttons::PointerType;
use fl_pen::stream::{Out, ToolPointer};
use serde_json::json;

use super::panel::bone_tree;
use super::Rig;

fn mouse(x: f64, y: f64) -> ToolPointer {
    ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: 0.0, tilt_x: None, tilt_y: None, twist: None }
}

fn down(tool: &str, x: f64, y: f64) -> Out {
    Out::Down { ptr: mouse(x, y), tool: tool.into(), restore: None, pick: false, right_click: false, filtered: false, meaning: None }
}

fn drag(tool: &str, a: (f64, f64), b: (f64, f64)) -> Vec<Out> {
    vec![down(tool, a.0, a.1), Out::Move { ptr: mouse((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), catch_up: false }, Out::Move { ptr: mouse(b.0, b.1), catch_up: false }, Out::Up { ptr: mouse(b.0, b.1), tool: tool.into(), restore: None }]
}

fn doc() -> serde_json::Value {
    json!({ "format": "frameling", "version": 5, "lineage": true, "id": "d", "name": "T", "width": 400, "height": 300, "fps": 12, "length": 12, "background": "#ffffff",
        "layers": [{ "id": "l1", "name": "Arm", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": "c1", "start": 0, "length": 12, "drawingId": "d1" }] }],
        "drawings": { "d1": { "id": "d1", "kind": "vector", "shapes": [{"id": "s1", "type": "fill", "paths": [{"points": [{"x": 40, "y": 100}, {"x": 240, "y": 100}, {"x": 240, "y": 130}, {"x": 40, "y": 130}], "closed": true}], "color": "#cc4444", "opacity": 1}] } },
        "clips": [], "markers": [], "swatches": [] })
}

fn run(rig: &mut Rig, store: &mut Store, tool: &str, outs: &[Out]) -> Vec<String> {
    store.set_ui_with(|u| u.tool = tool.into());
    let choices = Choices::new(Owners::new(), None);
    rig.apply(outs, store, &ShapeKinds::new(), &choices, 1.0)
}

#[test]
fn drawing_bones_with_the_pen_makes_a_skeleton_and_picks_the_new_bone() {
    let mut store = Store::new(doc());
    let mut rig = Rig::new();
    let hints = run(&mut rig, &mut store, "bone", &drag("bone", (40.0, 115.0), (140.0, 115.0)));
    assert_eq!(hints, vec!["Nice, your first bone! Keep drawing from its tip to make a chain."]);
    let layers = list(store.doc(), "layers");
    let rig_layer = layers.iter().find(|l| l.get("rig").is_some()).expect("a bones layer");
    assert_eq!(list(&rig_layer["rig"], "bones").len(), 1);
    assert_eq!(rig.tools.borrow().ui.selected.as_deref(), s(&list(&rig_layer["rig"], "bones")[0], "id"));
    // From the tip of that bone, the next one hangs from it.
    run(&mut rig, &mut store, "bone", &drag("bone", (140.0, 115.0), (240.0, 115.0)));
    let rig_layer = list(store.doc(), "layers").iter().find(|l| l.get("rig").is_some()).unwrap().clone();
    let bones = list(&rig_layer["rig"], "bones");
    assert_eq!(bones.len(), 2);
    assert_eq!(s(&bones[1], "parent"), s(&bones[0], "id"));
    assert_eq!(store.undo_label(), Some("Add bone"));
}

#[test]
fn a_click_on_nothing_lets_go_of_the_picked_bone_and_a_new_file_does_too() {
    let mut store = Store::new(doc());
    let mut rig = Rig::new();
    run(&mut rig, &mut store, "bone", &drag("bone", (40.0, 115.0), (140.0, 115.0)));
    assert!(rig.tools.borrow().ui.selected.is_some());
    run(&mut rig, &mut store, "bone", &[down("bone", 300.0, 250.0), Out::Up { ptr: mouse(300.0, 250.0), tool: "bone".into(), restore: None }]);
    assert!(rig.tools.borrow().ui.selected.is_none());
    run(&mut rig, &mut store, "bone", &drag("bone", (60.0, 115.0), (140.0, 115.0)));
    store.load(doc(), Default::default(), None, None);
    run(&mut rig, &mut store, "bone", &[]);
    assert!(rig.tools.borrow().ui.selected.is_none(), "a new drawing has no bone picked");
}

#[test]
fn posing_by_dragging_a_tip_bends_the_chain_in_one_undo_step() {
    let mut store = Store::new(doc());
    let mut rig = Rig::new();
    run(&mut rig, &mut store, "bone", &drag("bone", (40.0, 115.0), (140.0, 115.0)));
    run(&mut rig, &mut store, "bone", &drag("bone", (140.0, 115.0), (240.0, 115.0)));
    let before = store.history_list().0.len();
    run(&mut rig, &mut store, "pose", &drag("pose", (240.0, 115.0), (180.0, 40.0)));
    assert_eq!(store.history_list().0.len(), before + 1, "a drag is one step");
    assert_eq!(store.undo_label(), Some("Pose bones"));
    store.undo();
    assert_eq!(store.undo_label(), Some("Add bone"));
}

#[test]
fn every_rig_command_the_registry_lists_has_something_to_do() {
    use crate::app::ask::Queue;
    use crate::app::shell::commands::CommandTable;
    use crate::app::timeline::edit::Hub;
    use std::cell::RefCell;
    use std::rc::Rc;
    let store = Rc::new(RefCell::new(Store::new(doc())));
    let rig = Rig::new();
    let choices = Choices::new(Owners::new(), None);
    let hub = Hub::new(choices.clone(), Queue::new(false));
    let acts = super::actions::Acts::new(store, rig.tools.clone(), choices, hub, ShapeKinds::new());
    let mut table = CommandTable::default();
    super::commands::register(&mut table, &acts);
    let reg = crate::app::shell::data::load_registry();
    let missing: Vec<String> = reg.all_commands().iter().filter(|c| c.id.starts_with("rig.")).filter(|c| !table.has(&c.id)).map(|c| c.id.clone()).collect();
    assert!(missing.is_empty(), "no handler for {missing:?}");
    for t in fl_doc::rig_tool::TOOL_IDS {
        assert!(table.has(&format!("tools.{t}")), "tools.{t}");
    }
}

#[test]
fn the_bone_list_goes_down_the_chain_with_its_depth() {
    let rig = json!({"bones": [
        {"id": "a", "name": "Hips", "parent": null}, {"id": "c", "name": "Arm", "parent": "b"}, {"id": "b", "name": "Spine", "parent": "a"},
        {"id": "d", "name": "Leg", "parent": "a"}, {"id": "e", "name": "Lost", "parent": "gone"}
    ]});
    let tree: Vec<(String, usize)> = bone_tree(&rig).iter().map(|(b, d)| (s(b, "id").unwrap().to_string(), *d)).collect();
    assert_eq!(tree, vec![("a".to_string(), 0), ("b".to_string(), 1), ("c".to_string(), 2), ("d".to_string(), 1)]);
}

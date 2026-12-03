//! What the Camera panel reads from the document and the edits it makes, as plain functions on the store so they are tested without a
//! window. Each edit is one undo step; a run on one field of one frame is coalesced into one.

use crate::app::draw::gestures::camera::{set_view, stage_camera, Say};
use fl_doc::camera::{camera_view_on, parallax_factor};
use fl_doc::doc::cel_at;
use fl_doc::jv::{f, has, list, s, s_or_empty};
use fl_doc::store::{Store, UpdateOpts};
use serde_json::Value;

/// Where the camera looks on the playhead's frame.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewSeen {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
    pub rotation: f64,
    /// The playhead is on a camera key's first frame, so a change goes to that key (not to a new one).
    pub on_key: bool,
}

/// One layer's distance from the camera.
#[derive(Clone, Debug, PartialEq)]
pub struct DepthRow {
    pub id: String,
    pub name: String,
    pub depth: f64,
    /// How fast it moves when the camera does, 1 being the stage's own speed.
    pub factor: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CameraSeen {
    pub id: String,
    pub visible: bool,
    /// None when the camera has no key on this frame.
    pub view: Option<ViewSeen>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub in_symbol: bool,
    pub frame: f64,
    pub camera: Option<CameraSeen>,
    /// The camera layer is the one picked in the timeline.
    pub camera_picked: bool,
    /// Every layer but the camera, top first.
    pub depths: Vec<DepthRow>,
    pub dpi: f64,
}

pub fn read(store: &Store) -> Seen {
    let (doc, ui) = (store.doc(), store.ui());
    let in_symbol = !list(doc, "editing").is_empty();
    let frame = ui.frame;
    let cam = stage_camera(doc);
    let camera = cam.map(|c| {
        let view = camera_view_on(doc, c, frame).map(|v| {
            let on_key = cel_at(c, frame).is_some_and(|i| f(&list(c, "cels")[i], "start") == frame);
            ViewSeen { x: f(&v, "x"), y: f(&v, "y"), zoom: f(&v, "zoom"), rotation: f(&v, "rotation"), on_key }
        });
        CameraSeen { id: s_or_empty(c, "id").to_string(), visible: has(c, "visible"), view }
    });
    let camera_picked = camera.as_ref().is_some_and(|c| ui.active_layer_id.as_deref() == Some(c.id.as_str()));
    let mut depths: Vec<DepthRow> = list(doc, "layers")
        .iter()
        .filter(|l| s(l, "kind") != Some("camera"))
        .map(|l| {
            let depth = l.get("depth").and_then(Value::as_f64);
            DepthRow { id: s_or_empty(l, "id").to_string(), name: s_or_empty(l, "name").to_string(), depth: depth.unwrap_or(0.0), factor: parallax_factor(depth) }
        })
        .collect();
    depths.reverse();
    Seen { in_symbol, frame, camera, camera_picked, depths, dpi: fl_doc::edit_ops::clean_dpi(doc.get("dpi").and_then(Value::as_f64)) }
}

/// A box of the "Where it looks" group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    X,
    Y,
    /// In percent, as the box shows it.
    Zoom,
    /// In degrees.
    Turn,
}

/// Sets one field at the playhead (a key is made there when there is none). X and Y are in pixels. One field of one frame is one undo step
/// however many times it is changed in a row.
pub fn set_field(store: &mut Store, field: Field, v: f64) -> Option<Say> {
    let frame = fl_geom::js::num_to_string(store.ui().frame);
    let (key, patch, label) = match field {
        Field::X => ("x", ("x", v), "Move the camera"),
        Field::Y => ("y", ("y", v), "Move the camera"),
        Field::Zoom => ("zoom", ("zoom", v / 100.0), "Zoom the camera"),
        Field::Turn => ("rot", ("rotation", v), "Turn the camera"),
    };
    set_view(store, &[patch], label, Some(&format!("cam-{key}-{frame}")))
}

/// How far a layer is from the camera: 0 is on the stage, below 0 is closer, and it stops at -0.9 and 100. Rounded to two places; 0 takes
/// the key away.
pub fn set_depth(store: &mut Store, layer_id: &str, depth: f64) {
    let v = if depth.is_finite() { depth.clamp(-0.9, 100.0) } else { 0.0 };
    let Some(li) = list(store.doc(), "layers").iter().position(|l| s(l, "id") == Some(layer_id)) else { return };
    store.update(
        "Layer distance",
        |d| {
            if let Some(Value::Object(l)) = d.at(&fl_doc::path!["layers", li]) {
                if v != 0.0 {
                    l.insert("depth".into(), fl_doc::jv::num((v * 100.0).round() / 100.0));
                } else {
                    l.shift_remove("depth");
                }
            }
        },
        UpdateOpts { coalesce: Some(format!("depth-{layer_id}")), ..Default::default() },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_doc::store::UiPatch;
    use serde_json::json;

    fn store() -> Store {
        let doc = json!({
            "format": "frameling", "version": 5, "id": "d", "name": "t", "width": 400, "height": 300, "fps": 12, "length": 8, "background": "#ffffff",
            "layers": [
                {"id": "far", "name": "Hills", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "depth": 1, "cels": [{"id": "c1", "start": 0, "length": 8, "drawingId": "d1"}]},
                {"id": "near", "name": "Grass", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c2", "start": 0, "length": 8, "drawingId": "d2"}]},
                {"id": "cam", "name": "Camera", "kind": "camera", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "k1", "start": 0, "length": 4, "drawingId": "cam1"}, {"id": "k2", "start": 4, "length": 4, "drawingId": "cam2"}]}
            ],
            "drawings": {
                "d1": {"id": "d1", "kind": "vector", "shapes": []}, "d2": {"id": "d2", "kind": "vector", "shapes": []},
                "cam1": {"id": "cam1", "kind": "camera", "view": {"x": 200, "y": 150, "zoom": 1, "rotation": 0}},
                "cam2": {"id": "cam2", "kind": "camera", "view": {"x": 100, "y": 150, "zoom": 2, "rotation": 10}}
            },
            "clips": [], "markers": [], "swatches": []
        });
        let mut s = Store::new(doc);
        s.set_ui(UiPatch { frame: Some(0.0), ..Default::default() });
        s
    }

    fn at(s: &mut Store, frame: f64) {
        s.set_ui(UiPatch { frame: Some(frame), ..Default::default() });
    }

    #[test]
    fn it_reads_where_the_camera_looks_and_whether_that_is_a_key() {
        let mut s = store();
        let seen = read(&s);
        let cam = seen.camera.expect("a camera");
        assert_eq!(cam.view, Some(ViewSeen { x: 200.0, y: 150.0, zoom: 1.0, rotation: 0.0, on_key: true }));
        at(&mut s, 2.0);
        let v = read(&s).camera.unwrap().view.unwrap();
        assert!(!v.on_key, "frame 3 is between keys");
        at(&mut s, 4.0);
        let v = read(&s).camera.unwrap().view.unwrap();
        assert_eq!((v.x, v.zoom, v.rotation, v.on_key), (100.0, 2.0, 10.0, true));
    }

    #[test]
    fn the_layers_are_listed_top_first_without_the_camera_and_with_their_speed() {
        let seen = read(&store());
        assert_eq!(seen.depths.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Grass", "Hills"]);
        assert_eq!((seen.depths[0].depth, seen.depths[0].factor), (0.0, 1.0));
        assert_eq!((seen.depths[1].depth, seen.depths[1].factor), (1.0, 0.5), "twice as far moves at half the speed");
    }

    #[test]
    fn a_field_edit_on_a_frame_with_no_key_makes_a_key_there_and_is_one_step() {
        let mut s = store();
        at(&mut s, 2.0);
        let before = s.history_list().0.len();
        assert_eq!(set_field(&mut s, Field::Zoom, 150.0), None);
        let keys: Vec<f64> = list(&s.doc()["layers"][2], "cels").iter().map(|c| f(c, "start")).collect();
        assert_eq!(keys, [0.0, 2.0, 4.0], "a key on frame 3");
        assert_eq!(s.history_list().0.len(), before + 1);
        assert_eq!(s.undo_label(), Some("Zoom the camera"));
        let v = read(&s).camera.unwrap().view.unwrap();
        assert_eq!((v.zoom, v.x, v.on_key), (1.5, 200.0, true));
    }

    #[test]
    fn typing_in_one_field_over_and_over_is_one_undo_step_but_another_field_is_its_own() {
        let mut s = store();
        let before = s.history_list().0.len();
        set_field(&mut s, Field::X, 210.0);
        set_field(&mut s, Field::X, 220.0);
        set_field(&mut s, Field::X, 230.0);
        assert_eq!(s.history_list().0.len(), before + 1);
        assert_eq!(s.undo_label(), Some("Move the camera"));
        set_field(&mut s, Field::Turn, 20.0);
        assert_eq!(s.history_list().0.len(), before + 2);
        assert_eq!(s.undo_label(), Some("Turn the camera"));
        let v = read(&s).camera.unwrap().view.unwrap();
        assert_eq!((v.x, v.rotation), (230.0, 20.0));
        s.undo();
        s.undo();
        assert_eq!(read(&s).camera.unwrap().view.unwrap().x, 200.0, "both undone");
    }

    #[test]
    fn the_zoom_is_kept_in_range_and_a_locked_camera_says_so() {
        let mut s = store();
        set_field(&mut s, Field::Zoom, 100000.0);
        assert!(read(&s).camera.unwrap().view.unwrap().zoom <= 100.0, "clamped like today's");
        let mut s = store();
        s.update("lock", |d| { d.set(&fl_doc::path!["layers", 2usize], "locked", json!(true)); }, UpdateOpts::default());
        let say = set_field(&mut s, Field::X, 5.0).expect("a refusal");
        assert!(say.warn && say.text.contains("locked"));
    }

    #[test]
    fn a_layers_distance_is_kept_in_range_rounded_and_zero_takes_it_away() {
        let mut s = store();
        set_depth(&mut s, "near", 0.333);
        assert_eq!(s.doc()["layers"][1]["depth"].as_f64(), Some(0.33));
        set_depth(&mut s, "near", -5.0);
        assert_eq!(s.doc()["layers"][1]["depth"].as_f64(), Some(-0.9), "no closer than -0.9");
        set_depth(&mut s, "near", 0.0);
        assert!(s.doc()["layers"][1].get("depth").is_none());
        set_depth(&mut s, "far", 2.0);
        set_depth(&mut s, "far", 3.0);
        let n = s.history_list().0.len();
        set_depth(&mut s, "far", 4.0);
        assert_eq!(s.history_list().0.len(), n, "a run on one layer's box is one step");
        assert_eq!(s.undo_label(), Some("Layer distance"));
    }

    #[test]
    fn the_cameras_in_betweens_are_in_this_section_and_not_in_the_symbol_one() {
        let mut s = store();
        s.set_ui(UiPatch { active_layer_id: Some(Some("cam".into())), ..Default::default() });
        let t = crate::app::edit::symbol_panel::tween_seen(&s).expect("the camera's section has them");
        assert!(t.camera && t.tween.is_none());
        assert_eq!(crate::app::edit::symbol_panel::read_for_tests(&s).2, None);
        assert!(crate::app::edit::symbol_panel::read_for_tests(&s).0.is_none());
    }

    #[test]
    fn inside_a_symbol_there_is_no_camera() {
        let mut s = store();
        s.update("in", |d| { d.set(&fl_doc::path!["layers", 0usize], "name", json!("Hills")); }, UpdateOpts::default());
        assert!(read(&s).camera.is_some());
        let doc = {
            let mut v = s.doc().clone();
            v["editing"] = json!([{"symbolId": "x"}]);
            v
        };
        let seen = read(&Store::new(doc));
        assert!(seen.in_symbol && seen.camera.is_none());
    }
}

use super::logic::*;
use serde_json::json;

#[test]
fn the_folders_round_a_layer_nearest_first() {
    let folders = json!({"a": {"name": "Inner", "parent": "b"}, "b": {"name": "Outer"}, "x": {"name": "Loop", "parent": "y"}, "y": {"name": "Loop 2", "parent": "x"}});
    assert_eq!(around(&folders, Some("a")), vec![("a".to_string(), "Inner".to_string()), ("b".to_string(), "Outer".to_string())]);
    assert!(around(&folders, None).is_empty());
    assert!(around(&folders, Some("gone")).is_empty());
    assert_eq!(around(&folders, Some("x")).len(), 2, "a loop stops");
}

#[test]
fn numbers_read_the_way_the_page_shows_them() {
    assert_eq!(shown_value(4.0, 0.5, "px"), "4px");
    assert_eq!(shown_value(1.5, 0.5, "px"), "1.5px");
    assert_eq!(shown_value(0.45, 0.01, ""), "0.45");
    assert_eq!(shown_value(20.4, 1.0, "%"), "20%");
    assert_eq!(shown_value(-70.0, 1.0, "\u{b0}"), "-70\u{b0}");
}

#[test]
fn a_target_borrows_as_the_edits_want_it() {
    use fl_doc::tl::blend::Target;
    assert_eq!(Tgt::Layer("l".into()).as_target(), Target::Layer("l"));
    assert_eq!(Tgt::Folder("f".into()).as_target(), Target::Folder("f"));
}

// ---------------------------------------------------------------- effects on the picked shapes

mod on_shapes {
    use super::super::shapes::{self, ShapeEdit};
    use fl_doc::choices::Choices;
    use fl_doc::owners::Owners;
    use fl_doc::store::{Store, UiPatch};
    use serde_json::{json, Value};

    fn choices() -> Choices {
        let (_, defs) = crate::app::shell::data::load_catalogue();
        let c = Choices::new(Owners::new(), None);
        for d in defs {
            c.register_choice(d);
        }
        c
    }

    fn store(selection: &[&str]) -> Store {
        let doc = json!({
            "format": "frameling", "version": 5, "id": "d1", "name": "t", "width": 100, "height": 100, "fps": 12, "length": 4, "background": "#ffffff",
            "layers": [{"id": "l1", "name": "Art", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 4, "drawingId": "v1"}]}],
            "drawings": {"v1": {"id": "v1", "kind": "vector", "shapes": [
                {"id": "a", "type": "rect", "x": 0, "y": 0, "w": 10, "h": 10},
                {"id": "b", "type": "rect", "x": 20, "y": 0, "w": 10, "h": 10},
                {"id": "c", "type": "rect", "x": 40, "y": 0, "w": 10, "h": 10}
            ]}}
        });
        let mut s = Store::new(doc);
        s.set_ui(UiPatch { active_layer_id: Some(Some("l1".into())), frame: Some(0.0), selection: Some(selection.iter().map(|x| x.to_string()).collect()), ..Default::default() });
        s
    }

    fn fx_of(s: &Store, id: &str) -> Vec<Value> {
        s.doc()["drawings"]["v1"]["shapes"].as_array().unwrap().iter().find(|x| x["id"] == id).and_then(|x| x["effects"].as_array().cloned()).unwrap_or_default()
    }

    #[test]
    fn an_effect_goes_on_only_the_picked_shapes_with_one_id() {
        let mut s = store(&["a", "b"]);
        shapes::run(&mut s, &choices(), &ShapeEdit::Add("glow".into())).unwrap();
        assert_eq!(fx_of(&s, "a").len(), 1);
        assert_eq!(fx_of(&s, "b").len(), 1);
        assert!(fx_of(&s, "c").is_empty(), "the shape that wasn't picked is left alone");
        assert_eq!(fx_of(&s, "a")[0]["id"], fx_of(&s, "b")[0]["id"], "the same id, so they edit together");
        assert_eq!(s.undo_label(), Some("Add glow to the shape"));
        s.undo();
        assert!(fx_of(&s, "a").is_empty(), "one undo takes it off both");
    }

    #[test]
    fn a_slider_changes_every_picked_shape_and_a_drag_is_one_step() {
        let mut s = store(&["a", "b"]);
        let ch = choices();
        shapes::run(&mut s, &ch, &ShapeEdit::Add("blur".into())).unwrap();
        let id = fx_of(&s, "a")[0]["id"].as_str().unwrap().to_string();
        for r in [3.0, 4.0, 5.0] {
            shapes::run(&mut s, &ch, &ShapeEdit::Value(id.clone(), "radius".into(), json!(r))).unwrap();
        }
        assert_eq!(fx_of(&s, "b")[0]["values"]["radius"].as_f64(), Some(5.0));
        assert_eq!(s.undo_label(), Some("Change effect"));
        s.undo();
        assert_eq!(s.undo_label(), Some("Add soften to the shape"), "the three drags were one step");
    }

    #[test]
    fn taking_the_effects_off_and_the_stack_the_panel_shows() {
        let mut s = store(&["a", "b"]);
        let ch = choices();
        shapes::run(&mut s, &ch, &ShapeEdit::Add("glow".into())).unwrap();
        assert!(shapes::picked_have_fx(&s));
        let picked = shapes::picked(&s);
        let (stack, mixed) = shapes::stack_of(&picked);
        assert_eq!(stack.len(), 1);
        assert!(!mixed);
        // One picked shape on its own now has more than the other: they disagree.
        s.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        shapes::run(&mut s, &ch, &ShapeEdit::Add("shadow".into())).unwrap();
        s.set_ui(UiPatch { selection: Some(vec!["a".into(), "b".into()]), ..Default::default() });
        let (stack, mixed) = shapes::stack_of(&shapes::picked(&s));
        assert_eq!(stack.len(), 2, "you see the first one's");
        assert!(mixed);
        shapes::run(&mut s, &ch, &ShapeEdit::Clear).unwrap();
        assert!(!shapes::picked_have_fx(&s));
        assert_eq!(s.undo_label(), Some("Take the effects off the shapes"));
    }

    #[test]
    fn nothing_picked_changes_nothing_and_a_locked_layer_says_why() {
        let mut s = store(&[]);
        let ch = choices();
        assert!(shapes::run(&mut s, &ch, &ShapeEdit::Add("glow".into())).is_ok());
        assert!(!s.can_undo());
        let mut s = store(&["a"]);
        let mut doc = s.doc().clone();
        doc["layers"][0]["locked"] = json!(true);
        let mut s2 = Store::new(doc);
        s2.set_ui(UiPatch { active_layer_id: Some(Some("l1".into())), selection: Some(vec!["a".into()]), ..Default::default() });
        assert!(shapes::run(&mut s2, &ch, &ShapeEdit::Add("glow".into())).is_err());
        let _ = &mut s;
    }

    #[test]
    fn an_effect_that_does_nothing_is_not_counted() {
        let plain = json!({"id": "a", "effects": [{"id": "f", "kind": "blur", "values": {"radius": 0}}]});
        assert!(!shapes::has_fx(&plain));
        let off = json!({"id": "a", "effects": [{"id": "f", "kind": "glow", "on": false}]});
        assert!(!shapes::has_fx(&off));
        let on = json!({"id": "a", "effects": [{"id": "f", "kind": "glow"}]});
        assert!(shapes::has_fx(&on));
    }
}

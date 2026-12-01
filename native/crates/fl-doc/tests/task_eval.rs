//! Electron bugs the board still lists, shown not to happen here (task-eval): each is a test of what native does instead.

use std::rc::Rc;

use fl_doc::choices::*;
use fl_doc::keys::{combo_label, combo_parts, parse_combo};
use fl_doc::owners::Owners;
use fl_doc::shape_tween::{morph_shapes, plain_blend, Hint};
use serde_json::json;

// bug-choices-saved-shape: saved answers that aren't an object of strings leave nothing remembered, and asking still works.
#[test]
fn saved_answers_of_the_wrong_shape_are_ignored() {
    for saved in ["null", "[1,2]", "7", "\"x\"", "true", "{not json", ""] {
        let c = Choices::new(Owners::new(), Some(saved));
        c.register_choice(ChoiceDef::new("x", "t", "q", vec![ChoiceOption::new("a", "A")], "a", "c"));
        assert_eq!(c.answers(), vec![], "{saved}");
        assert_eq!(c.current_choice("x").as_deref(), Some("a"), "{saved}: the usual answer shows");
    }
    // Only the string values of an object are kept.
    let c = Choices::new(Owners::new(), Some(r#"{"a":"yes","b":3,"c":null,"d":["x"]}"#));
    assert_eq!(c.to_json(), r#"{"a":"yes"}"#);
}

// bug-choices-saved-shape, second half: a choice nobody registered never crashes. With no asker it quietly runs nothing; with one it
// is an error the caller can see (today's runs the function with nothing for the first, and throws for the second).
#[test]
fn a_choice_nobody_registered_never_crashes() {
    let c = Choices::new(Owners::new(), None);
    let ran = Rc::new(std::cell::Cell::new(false));
    let r = ran.clone();
    assert!(c.with_choice("nobody", move |_| r.set(true), &AskOpts::default()).is_ok());
    c.set_asker(Some(Rc::new(|_, _| {})));
    let r = ran.clone();
    assert!(c.with_choice("nobody", move |_| r.set(true), &AskOpts::default()).is_err());
    assert!(!ran.get(), "nothing ran either time");
}

// bug-keys-prototype-names: JavaScript's own object names are ordinary key names here.
#[test]
fn shortcut_names_that_are_javascript_fields_are_plain_keys() {
    for name in ["constructor", "toString", "valueOf", "__proto__", "hasOwnProperty"] {
        let c = parse_combo(name).unwrap();
        assert_eq!(c.key, name);
        assert_eq!(combo_label(name, false), name);
        assert_eq!(combo_parts(&format!("Mod+{name}"), false), vec!["Ctrl".to_string(), name.to_string()], "no stray Shift");
    }
}

// bug-morph-other-kinds: a shape of a kind the tween has never heard of is carried over, never a crash.
#[test]
fn a_shape_kind_the_tween_doesnt_know_doesnt_stop_it() {
    let from = json!({"id": "a", "kind": "vector", "shapes": [{"id": "s1", "type": "widget", "x": 0, "y": 0}, {"id": "s2", "type": "text", "text": "hi", "opacity": 1}]});
    let to = json!({"id": "b", "kind": "vector", "shapes": [{"id": "s1", "type": "widget", "x": 9, "y": 9}]});
    let tw = json!({"ease": "linear", "kind": "shape"});
    let blend = |x: &serde_json::Value, y: Option<&serde_json::Value>, t: f64| fl_doc::symbols::tween_instance(x, y, &tw, t);
    for t in [0.0, 0.5, 1.0] {
        let _ = morph_shapes(&from, &to, t, &Vec::<Hint>::new(), &blend, &plain_blend);
    }
}

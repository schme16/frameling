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

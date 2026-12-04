//! The Library tab (`src/symbols/LibraryPanel.tsx`): every symbol in the drawing with a small picture, what it is used for and what can
//! be done with it. The rows and their sums are in `rows`, the pictures in `thumb`, the panel in `panel`.

pub mod drag;
pub mod panel;
pub mod rows;
pub mod thumb;

#[cfg(test)]
mod tests {
    use crate::app::ask::Queue;
    use crate::app::timeline::edit::Hub;
    use fl_doc::choices::Choices;
    use fl_doc::owners::Owners;
    use fl_doc::store::Store;
    use serde_json::{json, Value};

    fn store() -> Store {
        let rect = json!({"id": "r", "type": "path", "paths": [{"closed": true, "points": [{"x": 0, "y": 0}, {"x": 20, "y": 0}, {"x": 20, "y": 20}, {"x": 0, "y": 20}]}], "fill": "#ff0000", "stroke": null, "opacity": 1});
        let inst = json!({"id": "i1", "type": "instance", "symbolId": "a", "transform": {"x": 5, "y": 6, "rotation": 0, "scaleX": 1, "scaleY": 1, "skew": 0}, "opacity": 1, "play": "loop", "firstFrame": 0});
        Store::new(json!({
            "format": "frameling", "version": 5, "id": "d", "name": "t", "width": 64, "height": 48, "fps": 12, "length": 4, "background": "#ffffff",
            "layers": [{"id": "L", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 4, "drawingId": "d1"}]}],
            "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [inst]}, "sd": {"id": "sd", "kind": "vector", "shapes": [rect]}},
            "symbols": {
                "a": {"id": "a", "name": "Wing", "length": 1, "origin": {"x": 0, "y": 0}, "layers": [{"id": "sl", "name": "s", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "sc", "start": 0, "length": 1, "drawingId": "sd"}]}]},
                "b": {"id": "b", "name": "Spare", "length": 1, "origin": {"x": 0, "y": 0}, "layers": []}
            },
            "clips": [], "markers": [], "swatches": []
        }))
    }

    fn hub() -> std::rc::Rc<Hub> {
        Hub::new(Choices::new(Owners::new(), None), Queue::new(false))
    }

    #[test]
    fn renaming_is_one_step_trimmed_to_sixty_letters_and_an_empty_name_changes_nothing() {
        let (mut s, h) = (store(), hub());
        let n = s.history_list().0.len();
        assert!(!h.run(&mut s, |ops| ops.rename_symbol("a", "   ")));
        assert_eq!(s.history_list().0.len(), n, "nothing to undo");
        assert!(h.run(&mut s, |ops| ops.rename_symbol("a", &format!("  {}  ", "x".repeat(80)))));
        assert_eq!(s.doc()["symbols"]["a"]["name"].as_str().map(str::len), Some(60));
        assert_eq!(s.undo_label(), Some("Rename symbol"));
        s.undo();
        assert_eq!(s.doc()["symbols"]["a"]["name"], "Wing");
        assert!(!h.run(&mut s, |ops| ops.rename_symbol("nope", "Bee")), "a missing symbol is left alone");
    }

    #[test]
    fn a_copy_has_its_own_layers_and_drawings_and_a_free_name_and_is_one_step() {
        let (mut s, h) = (store(), hub());
        let n = s.history_list().0.len();
        let id = h.run(&mut s, |ops| ops.duplicate_symbol("a")).expect("a copy");
        assert_eq!(s.history_list().0.len(), n + 1);
        assert_eq!(s.undo_label(), Some("Duplicate symbol"));
        let (orig, copy) = (&s.doc()["symbols"]["a"], &s.doc()["symbols"][&id]);
        assert_eq!(copy["name"], "Wing copy");
        assert_ne!(copy["layers"][0]["id"], orig["layers"][0]["id"]);
        let (od, cd) = (orig["layers"][0]["cels"][0]["drawingId"].as_str().unwrap().to_string(), copy["layers"][0]["cels"][0]["drawingId"].as_str().unwrap().to_string());
        assert_ne!(&od, &cd, "its drawing is a copy, not shared");
        assert_eq!(s.doc()["drawings"][&cd]["shapes"], s.doc()["drawings"][&od]["shapes"]);
        assert_eq!(s.doc()["drawings"][&cd]["id"], cd.as_str());
        let again = h.run(&mut s, |ops| ops.duplicate_symbol("a")).unwrap();
        assert_eq!(s.doc()["symbols"][&again]["name"], "Wing copy 2");
        s.undo();
        s.undo();
        assert!(s.doc()["symbols"].get(&id).is_none() && s.doc()["drawings"].get(&cd).is_none(), "undo takes the copy and its drawing away");
        assert!(h.run(&mut s, |ops| ops.duplicate_symbol("nope")).is_none());
    }

    #[test]
    fn delete_takes_a_symbol_nothing_uses_and_leaves_one_that_is_used() {
        let (mut s, h) = (store(), hub());
        assert_eq!(h.run(&mut s, |ops| ops.delete_unused(Some("a"))), 0, "Wing is placed on the stage");
        assert_eq!(h.run(&mut s, |ops| ops.delete_unused(Some("b"))), 1);
        assert!(s.doc()["symbols"].get("b").is_none() || s.doc()["symbols"]["b"] == Value::Null);
        assert_eq!(s.undo_label(), Some("Delete symbol"));
    }

    fn place(s: &mut Store, id: &str, at: Option<(f64, f64)>) -> Vec<String> {
        use crate::app::draw::clip::ToolCmd;
        use crate::app::draw::{Cx, Draw};
        use crate::app::edit::cmds::EditCmd;
        let choices = Choices::new(Owners::new(), None);
        let pen = fl_pen::settings::PenSettings::default();
        let mut draw = Draw::new();
        draw.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::PlaceSymbol { id: id.into(), at }));
        let mut cx = Cx { store: s, choices: &choices, pen: &pen, zoom: 1.0, camera: false };
        draw.frame(&mut cx);
        std::mem::take(&mut draw.says)
    }

    #[test]
    fn placing_puts_a_copy_at_the_symbols_own_point_picks_it_and_takes_the_select_tool() {
        let mut s = store();
        s.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("L".into())), ..Default::default() });
        let says = place(&mut s, "a", Some((30.0, 12.0)));
        assert!(says.is_empty(), "{says:?}");
        let shapes = s.doc()["drawings"]["d1"]["shapes"].as_array().unwrap().clone();
        assert_eq!(shapes.len(), 2);
        let new = &shapes[1];
        assert_eq!((new["symbolId"].as_str(), new["transform"]["x"].as_f64(), new["transform"]["y"].as_f64()), (Some("a"), Some(30.0), Some(12.0)));
        assert_eq!(s.ui().selection, vec![new["id"].as_str().unwrap().to_string()]);
        assert_eq!(s.ui().tool, "select");
        assert_eq!(s.undo_label(), Some("Place \"Wing\""));
        let before = s.doc()["drawings"]["d1"]["shapes"].as_array().unwrap().len();
        place(&mut s, "a", None);
        assert_eq!(s.doc()["drawings"]["d1"]["shapes"].as_array().unwrap().len(), before + 1);
    }

    #[test]
    fn a_symbol_cannot_be_placed_inside_itself_or_when_it_is_missing_or_with_no_layer() {
        let mut s = store();
        s.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("L".into())), ..Default::default() });
        let n = s.history_list().0.len();
        assert_eq!(place(&mut s, "nope", None), ["That symbol is missing, so it can't be placed."]);
        s.update("in", |d| { d.root()["editing"] = json!([{"symbolId": "a"}]); }, Default::default());
        let n2 = s.history_list().0.len();
        assert_eq!(place(&mut s, "a", None), ["A symbol can't go inside itself."]);
        assert_eq!(s.history_list().0.len(), n2);
        assert!(n2 > n);
    }

    #[test]
    fn on_a_pixel_layer_the_copy_goes_on_a_new_vector_layer_just_above() {
        let mut s = store();
        s.update("px", |d| {
            let l = json!({"id": "P", "name": "Paint", "kind": "pixel", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "pc", "start": 1, "length": 2, "drawingId": "pd"}]});
            d.root()["layers"].as_array_mut().unwrap().push(l);
            d.root()["drawings"]["pd"] = json!({"id": "pd", "kind": "pixel", "width": 0, "height": 0, "pixels": {"$blob": "drawing:pd"}});
        }, Default::default());
        s.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("P".into())), frame: Some(1.0), ..Default::default() });
        let says = place(&mut s, "a", None);
        assert_eq!(says.len(), 1, "it says where the copy went: {says:?}");
        let layers = s.doc()["layers"].as_array().unwrap().clone();
        assert_eq!(layers.len(), 3);
        assert_eq!((layers[2]["kind"].as_str(), layers[2]["name"].as_str()), (Some("vector"), Some("Wing")), "just above the pixel layer");
        assert_eq!((layers[2]["cels"][0]["start"].as_f64(), layers[2]["cels"][0]["length"].as_f64()), (Some(1.0), Some(2.0)), "as long as the pixel drawing under it");
        assert_eq!(s.ui().active_layer_id.as_deref(), Some(layers[2]["id"].as_str().unwrap()));
    }
}

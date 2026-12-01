//! A terrain's colour while it is dragged: every step lands at once, and the whole drag is one Undo step.

use fl_doc::new_doc::{new_doc, NewDoc};
use fl_doc::store::Store;
use fl_doc::tiles::ops::Tiles;

fn colour(st: &Store, id: u32) -> String {
    st.doc()["tileset"]["terrains"].as_array().unwrap().iter().find(|t| t["id"].as_f64() == Some(id as f64)).unwrap()["color"].as_str().unwrap().to_string()
}

#[test]
fn a_drag_shows_at_once_and_undoes_as_one_step() {
    let mut st = Store::new(new_doc(&NewDoc::default()));
    let mut t = Tiles::default();
    let id = t.add_terrain(&mut st, Some("Grass"));
    let first = colour(&st, id);
    let steps_before = st.history_list().0.len();
    for c in ["#112233", "#223344", "#334455", "#445566"] {
        assert!(t.recolour_terrain_live(&mut st, id, c));
        assert_eq!(colour(&st, id), c, "each step shows at once");
    }
    assert_eq!(st.history_list().0.len(), steps_before + 1, "the whole drag is one step");
    st.undo();
    assert_eq!(colour(&st, id), first);
    st.redo();
    assert_eq!(colour(&st, id), "#445566");
}

#[test]
fn letting_go_on_the_same_colour_adds_nothing() {
    let mut st = Store::new(new_doc(&NewDoc::default()));
    let mut t = Tiles::default();
    let id = t.add_terrain(&mut st, None);
    assert!(t.recolour_terrain_live(&mut st, id, "#123456"));
    let n = st.history_list().0.len();
    assert!(!t.recolour_terrain_live(&mut st, id, "#123456"));
    assert_eq!(st.history_list().0.len(), n);
}

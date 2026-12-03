//! What the Library lists: one row for each symbol, sorted by name, with how often it is used and whether it can be placed here. Pure
//! functions of the document, so the sorting, the counts and the no-nesting rule are tested without a window.

use fl_doc::jv::{list, s, s_or_empty};
use fl_doc::store::Store;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub name: String,
    /// How many times it is placed anywhere.
    pub uses: u32,
    /// How many frames it holds.
    pub frames: u32,
    /// You are inside it (or inside one that holds it), so it can't go here.
    pub self_nest: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    /// A tile is open for painting: the Library says so and waits.
    pub tile_open: bool,
    pub rows: Vec<Row>,
    /// Symbols nothing uses and nobody is inside.
    pub unused: usize,
}

/// `wouldNestInItself`: putting this symbol here would put a symbol inside itself (it is open, or holds one that is).
pub fn would_nest_in_itself(doc: &Value, id: &str) -> bool {
    let open: Vec<&str> = list(doc, "editing").iter().filter_map(|fr| s(fr, "symbolId")).collect();
    if open.is_empty() {
        return false;
    }
    if open.contains(&id) {
        return true;
    }
    let mut inside = Vec::new();
    fl_doc::symbols::symbols_inside(doc, id, &mut inside);
    inside.iter().any(|i| open.contains(&i.as_str()))
}

pub fn read(store: &Store) -> Seen {
    let doc = store.doc();
    let usage = fl_doc::symbols::symbol_usage(doc);
    let used = |id: &str| usage.iter().find(|(k, _)| k == id).map_or(0.0, |(_, n)| *n) as u32;
    let mut rows: Vec<Row> = doc["symbols"]
        .as_object()
        .map(|m| {
            m.iter()
                .filter(|(_, d)| !d.is_null())
                .map(|(id, d)| Row {
                    id: id.clone(),
                    name: s_or_empty(d, "name").to_string(),
                    uses: used(id),
                    frames: fl_doc::symbols::symbol_content(doc, id).map_or(1.0, |c| c.length).max(1.0) as u32,
                    self_nest: would_nest_in_itself(doc, id),
                })
                .collect()
        })
        .unwrap_or_default();
    rows.sort_by(|a, b| crate::app::shell::localecmp::locale_compare(&a.name, &b.name));
    let open: Vec<&str> = list(doc, "editing").iter().filter_map(|fr| s(fr, "symbolId")).collect();
    let unused = rows.iter().filter(|r| r.uses == 0 && !open.contains(&r.id.as_str())).count();
    Seen { tile_open: store.nested_tag().is_some(), rows, unused }
}

/// The small line under a name: "4 frames, used 3 times", "used once", "not used".
pub fn meta(r: &Row) -> String {
    let frames = if r.frames > 1 { format!("{} frames, ", r.frames) } else { String::new() };
    let used = match r.uses {
        0 => "not used".to_string(),
        1 => "used once".to_string(),
        n => format!("used {n} times"),
    };
    format!("{frames}{used}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc() -> Value {
        let inst = |id: &str, sym: &str| json!({"id": id, "type": "instance", "symbolId": sym, "transform": {"x": 0, "y": 0, "rotation": 0, "scaleX": 1, "scaleY": 1, "skew": 0}, "opacity": 1, "play": "loop", "firstFrame": 0});
        let sym = |id: &str, name: &str, length: u32, layers: Value| json!({"id": id, "name": name, "length": length, "origin": {"x": 0, "y": 0}, "layers": layers});
        json!({
            "format": "frameling", "version": 5, "id": "d", "name": "t", "width": 64, "height": 48, "fps": 12, "length": 4, "background": "#ffffff",
            "layers": [{"id": "L", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 4, "drawingId": "d1"}]}],
            "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [inst("i1", "wing"), inst("i2", "wing"), inst("i3", "bird")]},
                         "inner": {"id": "inner", "kind": "vector", "shapes": [inst("j1", "wing")]}},
            "symbols": {
                "wing": sym("wing", "wing", 4, json!([])),
                "bird": sym("bird", "Bird", 1, json!([{"id": "bl", "name": "b", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "bc", "start": 0, "length": 1, "drawingId": "inner"}]}])),
                "lone": sym("lone", "Zed", 1, json!([])),
            },
            "clips": [], "markers": [], "swatches": []
        })
    }

    #[test]
    fn the_rows_are_sorted_by_name_the_way_a_person_would() {
        let seen = read(&Store::new(doc()));
        assert_eq!(seen.rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Bird", "wing", "Zed"], "case does not split them");
    }

    #[test]
    fn each_row_counts_where_the_symbol_is_used_including_inside_other_symbols() {
        let seen = read(&Store::new(doc()));
        let by = |n: &str| seen.rows.iter().find(|r| r.name == n).unwrap().clone();
        assert_eq!((by("wing").uses, by("wing").frames), (3, 4), "twice on the stage and once inside Bird");
        assert_eq!(by("Bird").uses, 1);
        assert_eq!(by("Zed").uses, 0);
        assert_eq!(seen.unused, 1);
        assert_eq!(meta(&by("wing")), "4 frames, used 3 times");
        assert_eq!(meta(&by("Bird")), "used once");
        assert_eq!(meta(&by("Zed")), "not used");
    }

    #[test]
    fn a_symbol_you_are_inside_cannot_be_placed_and_is_not_counted_as_unused() {
        let mut d = doc();
        d["editing"] = json!([{"symbolId": "lone"}]);
        let seen = read(&Store::new(d.clone()));
        let lone = seen.rows.iter().find(|r| r.id == "lone").unwrap();
        assert!(lone.self_nest);
        assert_eq!(seen.unused, 0, "the one that is open is kept by Delete unused too");
        assert!(!seen.rows.iter().find(|r| r.id == "bird").unwrap().self_nest);
        // Inside Bird, wing (which Bird holds) cannot go in either; Bird itself cannot.
        d["editing"] = json!([{"symbolId": "bird"}]);
        assert!(would_nest_in_itself(&d, "bird"));
        assert!(!would_nest_in_itself(&d, "wing"), "wing is held by Bird, not the other way round");
        let mut d2 = doc();
        d2["editing"] = json!([{"symbolId": "wing"}]);
        assert!(would_nest_in_itself(&d2, "bird"), "Bird holds wing, which is open");
    }

    #[test]
    fn with_no_symbols_there_are_no_rows() {
        let mut d = doc();
        d["symbols"] = json!({});
        let seen = read(&Store::new(d));
        assert!(seen.rows.is_empty() && seen.unused == 0 && !seen.tile_open);
    }
}

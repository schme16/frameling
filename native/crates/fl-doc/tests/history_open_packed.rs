//! A file with undo steps opens the same whether its drawings are read packed or whole: the steps put back against a document that still
//! has its big drawings packed (they open where a step reaches inside) are the steps put back against the plain one, and undoing all of
//! them lands on the same documents.

use fl_doc::path;
use fl_doc::store::{Store, UpdateOpts};
use fl_format::history::HistorySource;
use fl_format::load::{load_file, load_file_packed};
use fl_format::save::{save_file, SaveOptions};
use serde_json::{json, Value};

fn stroke(n: usize) -> Value {
    let pts: Vec<Value> = (0..12).map(|k| json!({"x": 10.0 + k as f64 * 3.0, "y": 20.0 + (k + n) as f64, "p": 0.5})).collect();
    json!({"id": format!("s{n}"), "type": "stroke", "color": "#336699", "opacity": 1, "brush": {"size": 6, "thinning": 0.6, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true}, "points": pts})
}

/// Four frames, each a drawing of a few dozen strokes: big enough to be packed when opened.
fn doc() -> Value {
    let mut drawings = serde_json::Map::new();
    let mut cels = Vec::new();
    for f in 0..4 {
        let shapes: Vec<Value> = (0..40).map(|n| stroke(f * 100 + n)).collect();
        drawings.insert(format!("v{f}"), json!({"id": format!("v{f}"), "kind": "vector", "shapes": shapes}));
        cels.push(json!({"id": format!("c{f}"), "start": f, "length": 1, "drawingId": format!("v{f}")}));
    }
    json!({"format": "frameling", "version": 5, "lineage": true, "id": "d1", "name": "history open", "width": 400, "height": 300, "fps": 12, "length": 4, "animated": true,
        "background": "#ffffff", "layers": [{"id": "l1", "name": "Layer", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": cels}],
        "drawings": drawings, "clips": [], "markers": [], "swatches": []})
}

fn plain(mut v: Value) -> Value {
    fl_format::packed::expand_deep(&mut v);
    v
}

#[test]
fn a_file_with_steps_opens_the_same_packed_or_whole() {
    let mut s = Store::new(doc());
    for n in 0..30 {
        let d = format!("v{}", n % 4);
        let sh = stroke(1000 + n);
        s.update("Draw stroke", |dr| {
            dr.append(&path!["drawings", &d, "shapes"], sh);
        }, UpdateOpts::default());
        if n % 5 == 0 {
            let id = d.clone();
            s.update("Change colour", |dr| {
                if let Some(v) = dr.at(&path!["drawings", &id, "shapes", 1usize, "color"]) {
                    *v = json!("#aa0000");
                }
            }, UpdateOpts::default());
        }
    }
    let (undo, redo) = s.history_for_save().expect("steps to save");
    let src = HistorySource { doc: s.doc(), undo: &undo, redo: &redo };
    let root = plain(s.root_doc().into_owned());
    let bytes = save_file(&root, &s.blobs, "test", "2026-12-04T00:00:00.000Z", &SaveOptions { history: Some(&src), ..Default::default() }).expect("saves");

    let whole = load_file(&bytes).expect("opens whole");
    let packed = load_file_packed(&bytes).expect("opens packed");
    assert!(fl_format::packed::has_stubs(&packed.doc), "the big drawings stay packed while the steps are put back");
    assert_eq!(plain(whole.doc.clone()), plain(packed.doc.clone()), "the same document");
    let (hw, hp) = (whole.history.clone().expect("steps"), packed.history.clone().expect("steps"));
    assert_eq!(hw.undo.len(), hp.undo.len());
    assert_eq!(hw.redo.len(), hp.redo.len());

    // Undo through both, all the way back: the same document at every step.
    let (mut a, mut b) = (Store::new(Value::Null), Store::new(Value::Null));
    a.load(whole.doc, whole.blobs, None, whole.history);
    b.load(packed.doc, packed.blobs, None, packed.history);
    b.enable_packing(fl_format::packed::MIN_PACK_BYTES);
    let mut n = 0;
    while a.can_undo() {
        assert!(b.can_undo());
        a.undo();
        b.undo();
        n += 1;
        assert_eq!(plain(a.doc().clone()), plain(b.doc().clone()), "after undoing {n} steps");
    }
    assert!(n > 10, "went through {n} steps");
}

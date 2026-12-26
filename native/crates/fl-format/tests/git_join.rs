//! Two versions of a drawing joined into one (`fl_format::git::join`), on real files: what only one side changed comes across,
//! a true clash keeps both, and whatever comes out opens with nothing to mend.

use fl_format::git::join::join_files;
use fl_format::git::text::text_view;
use fl_format::load::{load_file, Blobs, Loaded};
use fl_format::save::{save_file, SaveOptions};
use serde_json::{json, Value};
use std::path::PathBuf;

const WHEN: &str = "2026-12-24T00:00:00.000Z";

fn golden(name: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/file").join(format!("{name}.frameling"))).unwrap()
}

/// `base` with a change made to it, saved as the app would.
fn edited(base: &[u8], change: impl FnOnce(&mut Value, &mut Blobs)) -> Vec<u8> {
    let mut l = load_file(base).unwrap();
    change(&mut l.doc, &mut l.blobs);
    save_file(&l.doc, &l.blobs, "test", WHEN, &SaveOptions::default()).unwrap()
}

/// The join, opened: it must open with nothing to mend.
fn joined(base: &[u8], ours: &[u8], theirs: &[u8]) -> (Loaded, Vec<String>) {
    let j = join_files(Some(base), ours, theirs, "test").unwrap();
    assert!(j.warnings.is_empty(), "the join needed mending: {:?}", j.warnings);
    let l = load_file(&j.file).unwrap();
    assert!(l.warnings.is_empty(), "the joined file needed mending: {:?}", l.warnings);
    // A save straight after opening it would leave it as it is.
    let preview = fl_format::git::text::entry(&j.file, "preview.png");
    let again = save_file(&l.doc, &l.blobs, "test", l.manifest["created"].as_str().unwrap(), &SaveOptions { preview: preview.as_deref(), ..SaveOptions::default() }).unwrap();
    assert!(again == j.file, "the joined file would change on its first save");
    (l, j.clashes)
}

fn layer<'a>(doc: &'a Value, name: &str) -> &'a Value {
    doc["layers"].as_array().unwrap().iter().find(|l| l["name"] == name).unwrap_or_else(|| panic!("no layer {name}"))
}

fn layer_names(doc: &Value) -> Vec<String> {
    doc["layers"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap().to_string()).collect()
}

/// The drawing on the layer's nth frame.
fn drawing_id(doc: &Value, layer_name: &str, nth: usize) -> String {
    layer(doc, layer_name)["cels"][nth]["drawingId"].as_str().unwrap().to_string()
}

fn shape_ids(doc: &Value, drawing: &str) -> Vec<String> {
    doc["drawings"][drawing]["shapes"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap().to_string()).collect()
}

/// A copy of the drawing's first shape, on top, under a new id.
fn add_shape(doc: &mut Value, drawing: &str, id: &str) {
    let shapes = doc["drawings"][drawing]["shapes"].as_array_mut().unwrap();
    let mut s = shapes[0].clone();
    s["id"] = json!(id);
    shapes.push(s);
}

/// Paints the drawing's first dot.
fn paint(blobs: &mut Blobs, drawing: &str, rgba: [u8; 4]) {
    let key = format!("drawing:{drawing}");
    let mut px = blobs.get(&key).unwrap().clone();
    px[..4].copy_from_slice(&rgba);
    blobs.insert(key, px);
}

fn first_dot(l: &Loaded, drawing: &str) -> Vec<u8> {
    l.blobs.get(&format!("drawing:{drawing}")).unwrap()[..4].to_vec()
}

fn notes_from_the_join(doc: &Value) -> Vec<&Value> {
    doc["notes"].as_array().map(|n| n.iter().filter(|n| n["by"] == "Frameling").collect()).unwrap_or_default()
}

#[test]
fn edits_to_different_drawings_join() {
    let base = golden("template-walk-cycle");
    let doc = load_file(&base).unwrap().doc;
    let (one, two) = (drawing_id(&doc, "Walker", 0), drawing_id(&doc, "Walker", 3));
    let ours = edited(&base, |d, _| add_shape(d, &one, "mine"));
    let theirs = edited(&base, |d, _| add_shape(d, &two, "theirs"));
    let (l, clashes) = joined(&base, &ours, &theirs);
    assert!(clashes.is_empty(), "{clashes:?}");
    assert_eq!(shape_ids(&l.doc, &one).last().unwrap(), "mine");
    assert_eq!(shape_ids(&l.doc, &two).last().unwrap(), "theirs");
    assert_eq!(layer_names(&l.doc), layer_names(&doc));
}

#[test]
fn a_drawing_and_a_layers_name_join() {
    let base = golden("template-walk-cycle");
    let doc = load_file(&base).unwrap().doc;
    let one = drawing_id(&doc, "Walker", 0);
    let ours = edited(&base, |d, _| add_shape(d, &one, "mine"));
    let theirs = edited(&base, |d, _| d["layers"][0]["name"] = json!("Floor"));
    for (a, b) in [(&ours, &theirs), (&theirs, &ours)] {
        let (l, clashes) = joined(&base, a, b);
        assert!(clashes.is_empty(), "{clashes:?}");
        assert_eq!(shape_ids(&l.doc, &one).last().unwrap(), "mine");
        assert_eq!(layer_names(&l.doc)[0], "Floor");
    }
}

#[test]
fn a_stroke_each_in_the_same_drawing_join() {
    let base = golden("template-walk-cycle");
    let doc = load_file(&base).unwrap().doc;
    let one = drawing_id(&doc, "Walker", 0);
    let was = shape_ids(&doc, &one);
    let ours = edited(&base, |d, _| add_shape(d, &one, "mine"));
    let theirs = edited(&base, |d, _| add_shape(d, &one, "theirs"));
    let (l, clashes) = joined(&base, &ours, &theirs);
    assert!(clashes.is_empty(), "{clashes:?}");
    let mut want = was;
    want.extend(["mine".to_string(), "theirs".to_string()]);
    assert_eq!(shape_ids(&l.doc, &one), want);
}

#[test]
fn different_things_about_one_shape_join() {
    let base = golden("template-walk-cycle");
    let doc = load_file(&base).unwrap().doc;
    let one = drawing_id(&doc, "Walker", 0);
    let ours = edited(&base, |d, _| d["drawings"][&one]["shapes"][0]["color"] = json!("#ff0000"));
    let theirs = edited(&base, |d, _| d["drawings"][&one]["shapes"][0]["opacity"] = json!(0.5));
    let (l, clashes) = joined(&base, &ours, &theirs);
    assert!(clashes.is_empty(), "{clashes:?}");
    let s = &l.doc["drawings"][&one]["shapes"][0];
    assert_eq!((&s["color"], &s["opacity"]), (&json!("#ff0000"), &json!(0.5)));
}

#[test]
fn the_same_shape_changed_two_ways_keeps_both() {
    let base = golden("template-walk-cycle");
    let doc = load_file(&base).unwrap().doc;
    let one = drawing_id(&doc, "Walker", 1);
    let ours = edited(&base, |d, _| d["drawings"][&one]["shapes"][0]["color"] = json!("#ff0000"));
    let theirs = edited(&base, |d, _| {
        d["drawings"][&one]["shapes"][0]["color"] = json!("#0000ff");
        add_shape(d, &one, "theirs");
    });
    let (l, clashes) = joined(&base, &ours, &theirs);
    assert_eq!(clashes.len(), 1, "{clashes:?}");
    assert!(clashes[0].contains("Walker, frame 3") && clashes[0].contains("Walker (other version)"), "{clashes:?}");
    // Ours is in place, with what only theirs added.
    assert_eq!(l.doc["drawings"][&one]["shapes"][0]["color"], "#ff0000");
    assert_eq!(shape_ids(&l.doc, &one).last().unwrap(), "theirs");
    // Theirs of that one shape is on a hidden layer just above, on the same frames.
    let names = layer_names(&l.doc);
    let at = names.iter().position(|n| n == "Walker").unwrap();
    assert_eq!(names[at + 1], "Walker (other version)");
    let other = layer(&l.doc, "Walker (other version)");
    assert_eq!((&other["visible"], &other["kind"]), (&json!(false), &json!("vector")));
    let cels = other["cels"].as_array().unwrap();
    assert_eq!(cels.len(), 1);
    assert_eq!((&cels[0]["start"], &cels[0]["length"]), (&layer(&l.doc, "Walker")["cels"][1]["start"], &layer(&l.doc, "Walker")["cels"][1]["length"]));
    let kept = &l.doc["drawings"][cels[0]["drawingId"].as_str().unwrap()]["shapes"];
    assert_eq!(kept.as_array().unwrap().len(), 1);
    assert_eq!(kept[0]["color"], "#0000ff");
    // And a note on that frame says so.
    let notes = notes_from_the_join(&l.doc);
    assert_eq!(notes.len(), 1);
    assert_eq!((&notes[0]["pin"], &notes[0]["frame"]), (&json!("frame"), &cels[0]["start"]));
    assert!(notes[0]["text"].as_str().unwrap().contains("Walker (other version)"));
}

#[test]
fn pixels_painted_on_one_side_come_across() {
    let base = golden("template-hero-sprites");
    let doc = load_file(&base).unwrap().doc;
    let (one, two) = (drawing_id(&doc, "Pip", 0), drawing_id(&doc, "Pip", 1));
    let ours = edited(&base, |_, b| paint(b, &one, [255, 0, 0, 255]));
    let theirs = edited(&base, |_, b| paint(b, &two, [0, 0, 255, 255]));
    let (ours_open, theirs_open) = (load_file(&ours).unwrap(), load_file(&theirs).unwrap());
    let (l, clashes) = joined(&base, &ours, &theirs);
    assert!(clashes.is_empty(), "{clashes:?}");
    assert_eq!(l.blobs.get(&format!("drawing:{one}")), ours_open.blobs.get(&format!("drawing:{one}")));
    assert_eq!(l.blobs.get(&format!("drawing:{two}")), theirs_open.blobs.get(&format!("drawing:{two}")));
    assert_eq!(l.doc["drawings"][&two], theirs_open.doc["drawings"][&two]);
    assert_eq!(layer_names(&l.doc), layer_names(&doc));
}

#[test]
fn the_same_frame_painted_twice_keeps_both() {
    let base = golden("template-hero-sprites");
    let doc = load_file(&base).unwrap().doc;
    let one = drawing_id(&doc, "Pip", 2);
    let ours = edited(&base, |_, b| paint(b, &one, [255, 0, 0, 255]));
    let theirs = edited(&base, |_, b| paint(b, &one, [0, 0, 255, 255]));
    let theirs_open = load_file(&theirs).unwrap();
    let (l, clashes) = joined(&base, &ours, &theirs);
    assert_eq!(clashes.len(), 1, "{clashes:?}");
    assert!(clashes[0].contains("Pip, frame 3"), "{clashes:?}");
    assert_eq!(first_dot(&l, &one), [255, 0, 0, 255]);
    let other = layer(&l.doc, "Pip (other version)");
    assert_eq!((&other["visible"], &other["kind"], &other["pixelSize"]), (&json!(false), &json!("pixel"), &layer(&doc, "Pip")["pixelSize"]));
    let kept = other["cels"][0]["drawingId"].as_str().unwrap();
    assert_eq!(other["cels"][0]["start"], 2);
    assert_eq!(l.blobs.get(&format!("drawing:{kept}")), theirs_open.blobs.get(&format!("drawing:{one}")));
    assert_eq!(notes_from_the_join(&l.doc).len(), 1);
}

#[test]
fn a_layer_moved_and_a_layer_renamed_join() {
    let base = golden("template-hero-sprites");
    let doc = load_file(&base).unwrap().doc;
    let mut want = layer_names(&doc);
    want.reverse();
    want.iter_mut().for_each(|n| {
        if n == "Pip" {
            *n = "Hero".into()
        }
    });
    let ours = edited(&base, |d, _| {
        let at = layer_names(d).iter().position(|n| n == "Pip").unwrap();
        d["layers"][at]["name"] = json!("Hero");
    });
    let theirs = edited(&base, |d, _| d["layers"].as_array_mut().unwrap().reverse());
    for (a, b) in [(&ours, &theirs), (&theirs, &ours)] {
        let (l, clashes) = joined(&base, a, b);
        assert!(clashes.is_empty(), "{clashes:?}");
        assert_eq!(layer_names(&l.doc), want);
    }
}

#[test]
fn deleted_on_one_side_and_changed_on_the_other_is_kept() {
    let base = golden("template-walk-cycle");
    let doc = load_file(&base).unwrap().doc;
    let one = drawing_id(&doc, "Walker", 2);
    let deleted = |d: &mut Value, _: &mut Blobs| {
        let at = layer_names(d).iter().position(|n| n == "Walker").unwrap();
        d["layers"][at]["cels"].as_array_mut().unwrap().remove(2);
        d["drawings"].as_object_mut().unwrap().shift_remove(&one);
    };
    let (gone, drawn) = (edited(&base, deleted), edited(&base, |d, _| add_shape(d, &one, "more")));
    for (a, b) in [(&gone, &drawn), (&drawn, &gone)] {
        let (l, clashes) = joined(&base, a, b);
        assert_eq!(clashes.len(), 1, "{clashes:?}");
        assert!(clashes[0].contains("deleted") && clashes[0].contains("Walker") && clashes[0].contains("frame 5"), "{clashes:?}");
        assert_eq!(drawing_id(&l.doc, "Walker", 2), one);
        assert_eq!(shape_ids(&l.doc, &one).last().unwrap(), "more");
        assert_eq!(layer_names(&l.doc), layer_names(&doc));
    }
    // Deleted on one side and left alone on the other: gone.
    let (l, clashes) = joined(&base, &gone, &base);
    assert!(clashes.is_empty() && l.doc["drawings"].get(&one).is_none());
    assert_eq!(layer(&l.doc, "Walker")["cels"].as_array().unwrap().len(), layer(&doc, "Walker")["cels"].as_array().unwrap().len() - 1);
}

#[test]
fn two_frames_put_in_the_same_place_keep_both() {
    let base = golden("template-walk-cycle");
    let doc = load_file(&base).unwrap().doc;
    let one = drawing_id(&doc, "Walker", 0);
    // Each side swaps the first frame for a new one of its own.
    let swap = |tag: &'static str| {
        let one = one.clone();
        move |d: &mut Value, _: &mut Blobs| {
            let at = layer_names(d).iter().position(|n| n == "Walker").unwrap();
            let mut drawing = d["drawings"][&one].clone();
            drawing["id"] = json!(format!("v{tag}"));
            drawing["shapes"][0]["id"] = json!(format!("s{tag}"));
            d["drawings"][format!("v{tag}")] = drawing;
            d["drawings"].as_object_mut().unwrap().shift_remove(&one);
            let cel = &mut d["layers"][at]["cels"][0];
            cel["id"] = json!(format!("c{tag}"));
            cel["drawingId"] = json!(format!("v{tag}"));
        }
    };
    let (ours, theirs) = (edited(&base, swap("mine")), edited(&base, swap("theirs")));
    let (l, clashes) = joined(&base, &ours, &theirs);
    assert_eq!(clashes.len(), 1, "{clashes:?}");
    assert_eq!(layer(&l.doc, "Walker")["cels"], layer(&load_file(&ours).unwrap().doc, "Walker")["cels"]);
    let other = layer(&l.doc, "Walker (other version)");
    assert_eq!(other["cels"].as_array().unwrap().len(), 1);
    let kept = other["cels"][0]["drawingId"].as_str().unwrap();
    assert_eq!(l.doc["drawings"][kept]["shapes"][0]["id"], "stheirs");
    // Theirs is there once, not twice, and the frame both replaced is gone.
    assert!(l.doc["drawings"].get("vtheirs").is_none() && l.doc["drawings"].get(&one).is_none() && l.doc["drawings"].get("vmine").is_some());
}

#[test]
fn a_tile_map_joins_cell_by_cell_and_a_symbol_is_looked_inside() {
    let base = golden("kitchen-sink");
    let doc = load_file(&base).unwrap().doc;
    let map = drawing_id(&doc, "Ground tiles", 0);
    let inside = doc["symbols"]["ball"]["layers"][1]["cels"][0]["drawingId"].as_str().unwrap().to_string();
    let ours = edited(&base, |d, _| d["drawings"][&map]["cells"][0] = json!(1));
    let theirs = edited(&base, |d, _| {
        d["drawings"][&map]["cells"][5] = json!(2);
        add_shape(d, &inside, "theirs");
    });
    let (l, clashes) = joined(&base, &ours, &theirs);
    assert!(clashes.is_empty(), "{clashes:?}");
    assert_eq!((&l.doc["drawings"][&map]["cells"][0], &l.doc["drawings"][&map]["cells"][5]), (&json!(1), &json!(2)));
    assert_eq!(shape_ids(&l.doc, &inside).last().unwrap(), "theirs");
    // The same cell set two ways: both maps are kept.
    let theirs = edited(&base, |d, _| d["drawings"][&map]["cells"][0] = json!(2));
    let (l, clashes) = joined(&base, &ours, &theirs);
    assert_eq!(clashes.len(), 1, "{clashes:?}");
    assert_eq!(l.doc["drawings"][&map]["cells"][0], 1);
    let other = layer(&l.doc, "Ground tiles (other version)");
    assert_eq!(l.doc["drawings"][other["cels"][0]["drawingId"].as_str().unwrap()]["cells"][0], 2);
}

#[test]
fn a_setting_both_changed_keeps_ours_and_says_so() {
    let base = golden("template-walk-cycle");
    let ours = edited(&base, |d, _| d["fps"] = json!(8));
    let theirs = edited(&base, |d, _| {
        d["fps"] = json!(30);
        d["background"] = json!("#123456");
    });
    let (l, clashes) = joined(&base, &ours, &theirs);
    assert_eq!(clashes, ["Both versions changed fps. Yours was kept."]);
    assert_eq!((&l.doc["fps"], &l.doc["background"]), (&json!(8), &json!("#123456")));
    let notes = notes_from_the_join(&l.doc);
    assert_eq!(notes.len(), 1);
    assert!(notes[0].get("pin").is_none() && notes[0]["text"].as_str().unwrap().contains("fps"));
}

#[test]
fn one_side_changing_nothing_gives_the_other_side() {
    for name in ["template-walk-cycle", "template-hero-sprites", "kitchen-sink"] {
        let base = golden(name);
        let changed = edited(&base, |d, _| d["name"] = json!("Renamed"));
        let want = load_file(&changed).unwrap().to_plain();
        for (a, b) in [(&changed, &base), (&base, &changed), (&changed, &changed)] {
            let (l, clashes) = joined(&base, a, b);
            assert!(clashes.is_empty(), "{name}: {clashes:?}");
            assert_eq!(l.to_plain()["doc"], want["doc"], "{name}");
        }
        // With no base at all (each side made the file afresh), the same two files still join.
        let j = join_files(None, &changed, &changed, "test").unwrap();
        assert!(j.clashes.is_empty() && j.warnings.is_empty(), "{name}: {:?} {:?}", j.clashes, j.warnings);
        assert_eq!(load_file(&j.file).unwrap().to_plain()["doc"], want["doc"], "{name}");
    }
}

#[test]
fn the_text_view_shows_a_new_stroke_as_one_line() {
    let base = golden("template-walk-cycle");
    let doc = load_file(&base).unwrap().doc;
    let one = drawing_id(&doc, "Walker", 0);
    let (before, after) = (text_view(&edited(&base, |_, _| {})), text_view(&edited(&base, |d, _| add_shape(d, &one, "mine"))));
    assert!(before.starts_with("Frameling drawing: Walk cycle (file version 5, saved by Frameling test)\n"), "{}", &before[..120]);
    let new: Vec<&str> = after.lines().filter(|l| !before.lines().any(|x| x == *l)).collect();
    assert_eq!(new.len(), 1, "{new:?}");
    assert!(new[0].contains("\"id\":\"mine\""));
    assert_eq!(before.lines().filter(|l| !after.lines().any(|x| x == *l)).count(), 0);
    // A picture is its name, its size and a fingerprint.
    let pixels = text_view(&golden("template-hero-sprites"));
    assert!(pixels.lines().any(|l| l.starts_with("pixels/") && l.contains(".png: ") && l.contains(" x ") && l.contains(" bytes, ")), "{}", &pixels[pixels.len().saturating_sub(400)..]);
    assert!(!pixels.contains("preview.png") && !pixels.contains("created"));
}

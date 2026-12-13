//! The timeline's pure parts, held to the goldens today's TypeScript wrote.

use super::clip_layout::{chip_box, chip_mode};
use super::fit_height::fitted_size;
use super::geometry as geo;
use super::header_fold as hf;
use super::layer_extras::is_solo;
use super::layout::{build_layout, row_at_y, row_of_layer_in, row_window, RowKind, Style};
use super::matters;
use super::range::{with_end, End};
use super::rows::{fold_pairs, row_of_layer, timeline_rows, TimelineRow};
use super::shared::{shared_drawings, shared_words, DrawingUse};
use super::slots::{Part, Slot, Slots};
use super::state as st;
use super::testutil::*;
use super::tracks::*;
use fl_doc::jv::{list, s_or_empty};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

fn strs(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()
}

fn set(v: &Value) -> BTreeSet<String> {
    strs(v).into_iter().collect()
}

fn describe_row(doc: &Value, r: &TimelineRow) -> Value {
    let layers = list(doc, "layers");
    match r {
        TimelineRow::Folder { folder, layer_ids, collapsed, depth, parent } => json!({ "type": "folder", "id": s_or_empty(folder, "id"), "layerIds": layer_ids, "collapsed": collapsed, "depth": depth, "parent": parent }),
        TimelineRow::Layer { layer, in_folder, depth, half } => json!({ "type": "layer", "id": s_or_empty(&layers[*layer], "id"), "half": half.map(|h| s_or_empty(&layers[h], "id")), "inFolder": in_folder, "depth": depth }),
    }
}

#[test]
fn rows_match_the_goldens() {
    let g = golden("rows");
    let mut docs: HashMap<String, Value> = HashMap::new();
    let mut count = 0;
    for c in g["cases"].as_array().unwrap() {
        let name = c["doc"].as_str().unwrap();
        let d = docs.entry(name.to_string()).or_insert_with(|| doc(name)).clone();
        let shut = set(&c["shut"]);
        let rows = timeline_rows(&d, &shut);
        if c.get("rows").is_some() {
            let got = Value::Array(rows.iter().map(|r| describe_row(&d, r)).collect());
            assert_same(&format!("{name} rows, shut {shut:?}"), &got, &c["rows"]);
            let folded = Value::Array(fold_pairs(&d, &rows).iter().map(|r| describe_row(&d, r)).collect());
            assert_same(&format!("{name} folded pairs"), &folded, &c["folded"]);
        } else {
            for pair in c["of"].as_array().unwrap() {
                let id = pair[0].as_str().unwrap();
                let want = pair[1].as_i64();
                let got = row_of_layer(&d, &rows, if id == "none" { None } else { Some(id) });
                assert_eq!(got.map(|i| i as i64), want.filter(|w| *w >= 0), "{name} row of {id}");
            }
        }
        count += 1;
    }
    assert!(count > 60, "the rows goldens are there ({count})");
    let session = &g["session"];
    let mut t = st::TlState::default();
    t.toggle_folder("fa", None);
    t.toggle_folder("fx", Some(true));
    t.toggle_folder("fa", None);
    assert_eq!(t.shut.iter().cloned().collect::<Vec<_>>(), strs(&session["shut"]));
    t.toggle_folder("fx", Some(false));
    assert_eq!(t.shut.iter().cloned().collect::<Vec<_>>(), strs(&session["after"]));
}

fn describe_layout(doc: &Value, l: &super::layout::Layout) -> Value {
    let layers = list(doc, "layers");
    let id = |i: usize| s_or_empty(&layers[i], "id").to_string();
    json!({
        "height": num(l.height),
        "rows": l.rows.iter().map(|r| match &r.kind {
            RowKind::Folder { folder, .. } => json!({ "kind": "folder", "key": r.key, "y": num(r.y), "h": num(r.h), "id": s_or_empty(folder, "id") }),
            RowKind::Layer { layer, half, in_folder, depth, tracks, open } => json!({ "kind": "layer", "key": r.key, "y": num(r.y), "h": num(r.h), "id": id(*layer), "half": half.map(id), "inFolder": in_folder, "depth": depth, "tracks": tracks.iter().map(|t| t.id.clone()).collect::<Vec<_>>(), "open": open }),
            RowKind::Prop { layer, depth, track, last } => json!({ "kind": "prop", "key": r.key, "y": num(r.y), "h": num(r.h), "id": id(*layer), "depth": depth, "track": track.id, "last": last }),
        }).collect::<Vec<_>>(),
    })
}

#[test]
fn layout_matches_the_goldens() {
    let g = golden("layout");
    let mut docs: HashMap<String, Value> = HashMap::new();
    let mut count = 0;
    for c in g["cases"].as_array().unwrap() {
        let name = c["doc"].as_str().unwrap();
        let d = docs.entry(name.to_string()).or_insert_with(|| doc(name)).clone();
        let style = if c["style"] == "clean" { Style::Clean } else { Style::Detailed };
        let rows = timeline_rows(&d, &BTreeSet::new());
        let layers = list(&d, "layers");
        let layout = build_layout(&d, &rows, style, &set(&c["open"]), &mut |i| layer_tracks(&d, &layers[i]));
        assert_same(&format!("{name} layout"), &describe_layout(&d, &layout), &c["layout"]);
        for at in c["at"].as_array().unwrap() {
            let y = n(&at[0]);
            let got = row_at_y(&layout, y).map(|i| layout.rows[i].key.clone());
            assert_eq!(got.as_deref(), at[1].as_str(), "{name} row at {y}");
        }
        for w in c["windows"].as_array().unwrap() {
            let got = row_window(&layout, n(&w[0]), n(&w[1]));
            assert_eq!((got.lo, got.hi), (w[2]["lo"].as_i64().unwrap(), w[2]["hi"].as_i64().unwrap()), "{name} window {} {}", w[0], w[1]);
        }
        for pair in c["of"].as_array().unwrap() {
            let id = pair[0].as_str().unwrap();
            let got = row_of_layer_in(&d, &layout, Some(id)).map(|i| layout.rows[i].key.clone());
            assert_eq!(got.as_deref(), pair[1].as_str(), "{name} layer {id} shows on");
        }
        count += 1;
    }
    assert!(count > 50, "the layout goldens are there ({count})");
}

fn describe_track(t: &Track) -> Value {
    json!({
        "id": t.id, "label": t.label, "icon": t.icon,
        "keys": t.keys.iter().map(|k| json!({ "frame": num(k.frame), "ref": k.r#ref, "value": k.value })).collect::<Vec<_>>(),
        "spans": t.spans.iter().map(|s| json!({ "from": num(s.from), "to": num(s.to), "kind": s.kind.name(), "ease": s.ease, "slice": s.slice })).collect::<Vec<_>>(),
    })
}

#[test]
fn tracks_match_the_goldens() {
    let g = golden("tracks");
    let mut tracks = 0;
    for c in g["cases"].as_array().unwrap() {
        let name = c["doc"].as_str().unwrap();
        let d = doc(name);
        let layers = list(&d, "layers");
        let want = c["layers"].as_array().unwrap();
        assert_eq!(layers.len(), want.len(), "{name} layers");
        for (layer, w) in layers.iter().zip(want) {
            let got: Vec<Value> = layer_tracks(&d, layer).iter().map(describe_track).collect();
            tracks += got.len();
            assert_same(&format!("{name} {} tracks", w["id"]), &Value::Array(got), &w["tracks"]);
            assert_eq!(layer_key_refs(layer), strs(&w["refs"]), "{name} key refs");
            assert_eq!(layer_row_ids(layer), strs(&w["kinds"]), "{name} editable rows");
        }
        for r in c["refs"].as_array().unwrap() {
            let key = r[0].as_str().unwrap();
            assert_eq!(key_frame(&d, key), if r[1].is_null() { None } else { Some(n(&r[1])) }, "{name} frame of {key}");
        }
    }
    assert!(tracks > 40, "the tracks goldens are there ({tracks})");
}

/// Rows read off a document whose drawings are packed come out the same as off the open one, whether the stubs carry their facts or
/// are older ones without (those fall back to opening the drawing).
#[test]
fn packed_drawings_give_the_same_tracks_with_or_without_facts() {
    let g = golden("tracks");
    let (mut with_facts, mut without) = (0, 0);
    for c in g["cases"].as_array().unwrap() {
        let name = c["doc"].as_str().unwrap();
        let open = doc(name);
        let mut packed = open.clone();
        fl_format::packed::pack_all(&mut packed, 0);
        let mut old = packed.clone();
        for (_, v) in old["drawings"].as_object_mut().into_iter().flatten() {
            if fl_format::packed::is_stub(v) {
                v.as_object_mut().unwrap().remove("$f");
                without += 1;
            }
        }
        for (_, v) in packed["drawings"].as_object().into_iter().flatten() {
            if fl_format::packed::facts(v).is_some() {
                with_facts += 1;
            }
        }
        for (i, layer) in list(&open, "layers").iter().enumerate() {
            let want: Vec<Value> = layer_tracks(&open, layer).iter().map(describe_track).collect();
            for (label, d) in [("with facts", &packed), ("without facts", &old)] {
                let got: Vec<Value> = layer_tracks(d, &list(d, "layers")[i]).iter().map(describe_track).collect();
                assert_same(&format!("{name} layer {i} packed {label}"), &Value::Array(got), &Value::Array(want.clone()));
            }
        }
    }
    assert!(with_facts > 5 && without == with_facts, "the goldens' drawings were packed ({with_facts} with facts, {without} without)");
}

/// A packed drawing the facts call empty is never opened to build the rows (the point of the facts): a layer with no trim, symbol
/// copy or pose opens none of its drawings, and one pose opens just that drawing.
#[test]
fn rows_do_not_open_drawings_that_hold_nothing_for_them() {
    // Drawings of their own (the cache is shared by every test), so the check is about these.
    let shapes = |n: usize| (0..n).map(|i| json!({"id": format!("s{i}"), "type": "stroke", "points": [{"x": i, "y": 0, "p": 0.5}], "color": "#4a7", "size": 4})).collect::<Vec<_>>();
    let mut drawings = serde_json::Map::new();
    let mut cels = Vec::new();
    for i in 0..6 {
        drawings.insert(format!("d{i}"), json!({"id": format!("d{i}"), "kind": "vector", "note": "rows-do-not-open", "shapes": shapes(30 + i)}));
        cels.push(json!({"id": format!("c{i}"), "drawingId": format!("d{i}"), "start": i * 2, "length": 2}));
    }
    let mut d = json!({"width": 100, "height": 100, "fps": 12, "length": 12, "layers": [{"id": "l1", "kind": "vector", "name": "L", "cels": cels, "rig": {"bones": [{"id": "b1", "name": "Bone"}]}}], "drawings": drawings});
    assert_eq!(fl_format::packed::pack_all(&mut d, 0), 6);
    let layer = list(&d, "layers")[0].clone();
    let cached = |d: &Value| (0..6).filter(|i| fl_format::packed::is_cached(&d["drawings"][format!("d{i}")])).count();
    let _ = instance_lists(&d, &layer);
    let _ = trim_lists(&d, &layer);
    assert_eq!(cached(&d), 0, "nothing was opened for symbol copies or trims");
    let posed = doc_with_pose(&d, "d3");
    let _ = layer_tracks(&posed, &list(&posed, "layers")[0].clone());
    assert_eq!(cached(&posed), 1, "only the drawing with a pose was opened");
}

/// The document with one drawing given a pose, repacked.
fn doc_with_pose(d: &Value, id: &str) -> Value {
    let mut open = fl_format::packed::expanded_owned(d);
    open["drawings"][id]["pose"] = json!({"b1": {"r": 10.0}});
    fl_format::packed::pack_all(&mut open, 0);
    open
}

/// Working the layers out side by side gives what one after another gives, in the same order (also for just some of them).
#[test]
fn layers_worked_out_side_by_side_match_one_after_another() {
    let g = golden("tracks");
    let mut layers_seen = 0;
    for c in g["cases"].as_array().unwrap() {
        let d = doc(c["doc"].as_str().unwrap());
        let layers = list(&d, "layers");
        // Enough copies of the layers to go to the threads.
        let many: Vec<Value> = layers.iter().cycle().take(layers.len().max(1) * 6).cloned().collect();
        let all: Vec<usize> = (0..many.len()).collect();
        let some: Vec<usize> = all.iter().copied().filter(|i| i % 3 == 1).collect();
        for which in [&all, &some] {
            let one_by_one: Vec<Vec<Value>> = which.iter().map(|&i| layer_tracks(&d, &many[i]).iter().map(describe_track).collect()).collect();
            let together: Vec<Vec<Value>> = tracks_of_layers(&d, &many, which).iter().map(|t| t.iter().map(describe_track).collect()).collect();
            assert_eq!(together, one_by_one, "{} layers worked out together", which.len());
            layers_seen += which.len();
        }
    }
    assert!(layers_seen > 40);
}

#[test]
fn refs_round_trip() {
    assert_eq!(parse_ref(&cel_ref("l1", "c2")), Some(ParsedRef::Cel { layer_id: "l1".into(), cel_id: "c2".into() }));
    assert_eq!(parse_ref(&fx_ref("l1", "fx", 12.0)), Some(ParsedRef::Fx { layer_id: "l1".into(), effect_id: "fx".into(), frame: 12.0 }));
    assert_eq!(parse_ref(&prop_ref("l1", "position", "c2")), Some(ParsedRef::Prop { layer_id: "l1".into(), prop_id: "position".into(), cel_id: "c2".into() }));
    assert_eq!(parse_ref("e:a:b:x"), None);
    assert_eq!(parse_ref("zzz"), None);
}

#[test]
fn shared_drawings_match_the_goldens() {
    let g = golden("shared");
    let mut any = 0;
    for c in g["cases"].as_array().unwrap() {
        let name = c["doc"].as_str().unwrap();
        let mut d = doc(name.trim_end_matches("-editing"));
        if name.ends_with("-editing") {
            d["editing"] = json!(["x"]);
        }
        let got = shared_drawings(&d);
        let want = c["shared"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{name} shared count");
        for w in want {
            let id = w[0].as_str().unwrap();
            let u = got.get(id).unwrap_or_else(|| panic!("{name}: {id} is shared"));
            assert_eq!((u.total as f64, u.here as f64, u.symbols as f64), (n(&w[1]["total"]), n(&w[1]["here"]), n(&w[1]["symbols"])), "{name} {id}");
            assert_eq!(u.boards, strs(&w[1]["boards"]), "{name} {id} boards");
            assert_eq!(shared_words(Some(u)).as_deref(), w[2].as_str(), "{name} {id} words");
            any += 1;
        }
    }
    assert!(any >= 8, "something is shared in the goldens ({any})");
    for w in g["words"].as_array().unwrap() {
        let u = (!w[0].is_null()).then(|| DrawingUse { total: n(&w[0]["total"]) as usize, here: n(&w[0]["here"]) as usize, boards: strs(&w[0]["boards"]), symbols: n(&w[0]["symbols"]) as usize });
        assert_eq!(shared_words(u.as_ref()).as_deref(), w[1].as_str());
    }
}

fn pure(g: &Value, f: &str) -> Vec<Value> {
    g["cases"].as_array().unwrap().iter().filter(|c| c["fn"] == f).cloned().collect()
}

#[test]
fn geometry_matches_the_goldens() {
    let g = golden("pure");
    let mut count = 0;
    for c in pure(&g, "labelStep") {
        assert_eq!(geo::label_step(n(&c["args"]["cw"])), n(&c["out"]));
        count += 1;
    }
    for c in pure(&g, "celGap") {
        assert_eq!(geo::cel_gap(n(&c["args"]["cw"])), n(&c["out"]));
    }
    for c in pure(&g, "frameAtX") {
        let a = &c["args"];
        assert_eq!(geo::frame_at_x(n(&a["x"]), n(&a["cw"]), n(&a["max"])), n(&c["out"]), "frameAtX {a}");
        count += 1;
    }
    for c in pure(&g, "visibleFrames") {
        let a = &c["args"];
        let (from, to) = geo::visible_frames(n(&a["scrollLeft"]), n(&a["viewWidth"]), n(&a["cw"]), 6.0);
        assert_eq!((from, to), (n(&c["out"]["from"]), n(&c["out"]["to"])), "visibleFrames {a}");
        count += 1;
    }
    for c in pure(&g, "visibleFramesSpare") {
        let a = &c["args"];
        let (from, to) = geo::visible_frames(n(&a["scrollLeft"]), n(&a["viewWidth"]), n(&a["cw"]), n(&a["spare"]));
        assert_eq!((from, to), (n(&c["out"]["from"]), n(&c["out"]["to"])));
    }
    for c in pure(&g, "zoomScroll") {
        let a = &c["args"];
        assert_eq!(geo::zoom_scroll(n(&a["scrollLeft"]), n(&a["anchorX"]), n(&a["oldCw"]), n(&a["newCw"])), n(&c["out"]), "zoomScroll {a}");
        count += 1;
    }
    for c in pure(&g, "seconds") {
        let a = &c["args"];
        assert_eq!(geo::seconds(n(&a["frame"]), n(&a["fps"])), c["out"].as_str().unwrap(), "seconds {a}");
        count += 1;
    }
    for c in pure(&g, "frameText") {
        let a = &c["args"];
        assert_eq!(geo::frame_text(n(&a["frame"]), n(&a["length"])), c["out"].as_str().unwrap());
    }
    for c in pure(&g, "celParts") {
        let (k, h) = geo::cel_parts(n(&c["args"]["length"]));
        assert_eq!((k, h), (n(&c["out"]["key"]), n(&c["out"]["hold"])));
    }
    for c in pure(&g, "holdWords") {
        assert_eq!(geo::hold_words(n(&c["args"]["frames"])), c["out"].as_str().unwrap(), "holdWords {}", c["args"]);
    }
    for c in pure(&g, "movedWords") {
        let o = &c["args"]["o"];
        assert_eq!(geo::moved_words(n(&o["x"]), n(&o["y"])), c["out"].as_str().unwrap());
    }
    for c in pure(&g, "celLabelBox") {
        let a = &c["args"];
        let next = (!a["next"].is_null()).then(|| n(&a["next"]));
        let (left, width) = geo::cel_label_box(n(&a["cel"]["start"]), n(&a["cel"]["length"]), next, n(&a["cw"]));
        assert_eq!((left, width), (n(&c["out"]["left"]), n(&c["out"]["width"])), "celLabelBox {a}");
        count += 1;
    }
    for c in pure(&g, "thinCels") {
        let a = &c["args"];
        let cels: Vec<(f64, f64)> = a["cels"].as_array().unwrap().iter().map(|x| (n(&x["start"]), n(&x["length"]))).collect();
        let got: Vec<Value> = geo::thin_cels(&cels, n(&a["cw"])).iter().map(|p| json!({ "idx": p.idx, "left": num(p.left), "right": num(p.right), "count": p.count, "dense": p.dense })).collect();
        assert_same("thinCels", &Value::Array(got), &c["out"]);
        count += 1;
    }
    assert!(count > 500, "the geometry goldens are there ({count})");
}

#[test]
fn zoom_and_state_match_the_goldens() {
    let g = golden("pure");
    // sin, cos and exp differ in the last digit between engines; logs and powers are held to 1e-12 for the same reason.
    for c in pure(&g, "cwToSlider") {
        assert_close("cwToSlider", st::cw_to_slider(n(&c["args"]["cw"])), n(&c["out"]), 1e-12);
    }
    for c in pure(&g, "sliderToCw") {
        assert_close("sliderToCw", st::slider_to_cw(n(&c["args"]["v"])), n(&c["out"]), 1e-12);
    }
    for c in pure(&g, "setCw") {
        let mut t = st::TlState::default();
        t.set_cw(n(&c["args"]["cw"]));
        assert_eq!(t.cw, n(&c["out"]), "setCw {}", c["args"]);
    }
    let d = &pure(&g, "defaults")[0]["out"];
    assert_eq!((st::DEFAULT_CW, st::MIN_CW, st::MAX_CW), (n(&d["cw"]), n(&d["min"]), n(&d["max"])));
}

#[test]
fn header_folding_matches_the_goldens() {
    let g = golden("pure");
    let words = |v: &Value| strs(v);
    for pair in pure(&g, "droppedAt")[0]["out"].as_array().unwrap() {
        assert_eq!(hf::dropped_at(pair[0].as_i64().unwrap() as i32).iter().map(|s| s.to_string()).collect::<Vec<_>>(), words(&pair[1]));
    }
    for pair in pure(&g, "foldedAt")[0]["out"].as_array().unwrap() {
        assert_eq!(hf::folded_at(pair[0].as_i64().unwrap() as i32).iter().map(|s| s.to_string()).collect::<Vec<_>>(), words(&pair[1]));
    }
    for pair in pure(&g, "foldedAtLevel")[0]["out"].as_array().unwrap() {
        assert_eq!(hf::folded_at_level(pair[0].as_i64().unwrap() as i32).iter().map(|s| s.to_string()).collect::<Vec<_>>(), words(&pair[1]));
    }
    let lv = &pure(&g, "levels")[0]["out"];
    assert_eq!((hf::LEVELS as i64, hf::FOLD_SLACK), (lv["levels"].as_i64().unwrap(), n(&lv["slack"])));
    assert_eq!(hf::FOLD_STEPS.map(String::from).to_vec(), words(&lv["steps"]));
    assert_eq!(hf::WORD_STEPS.map(String::from).to_vec(), words(&lv["words"]));
    let mut count = 0;
    for c in pure(&g, "chooseFold") {
        let a = &c["args"];
        let widths: Vec<f64> = a["widths"].as_array().unwrap().iter().map(n).collect();
        let got = hf::choose_fold(a["current"].as_i64().unwrap() as i32, a["max"].as_i64().unwrap() as i32, &|l| widths[(l as usize).min(widths.len() - 1)], n(&a["available"]), n(&a["slack"]), a["probeDown"].as_bool().unwrap());
        assert_eq!(got as i64, c["out"].as_i64().unwrap(), "chooseFold {a}");
        count += 1;
    }
    assert_eq!(count, 400);
    for c in pure(&g, "switchLabel") {
        assert_eq!(hf::switch_label(c["args"]["on"].as_u64().unwrap() as usize), c["out"].as_str().unwrap());
    }
    for c in pure(&g, "headerChange") {
        let a = &c["args"]["records"][0];
        let nodes = |v: &Value| v.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u8).collect::<Vec<u8>>();
        let (added, removed) = (nodes(&a["added"]), nodes(&a["removed"]));
        let got = hf::header_change(&[hf::Mutation { kind: a["type"].as_str().unwrap(), added: &added, removed: &removed }], c["args"]["grew"].as_bool().unwrap());
        let want = match c["out"].as_str().unwrap() {
            "structure" => hf::HeaderChange::Structure,
            "grow" => hf::HeaderChange::Grow,
            _ => hf::HeaderChange::None,
        };
        assert_eq!(got, want, "headerChange {}", c["args"]);
    }
}

#[test]
fn fit_height_and_range_match_the_goldens() {
    let g = golden("pure");
    let cases = pure(&g, "fittedSize");
    assert_eq!(cases.len(), 200);
    for c in cases {
        let a = &c["args"];
        assert_eq!(fitted_size(n(&a["current"]), n(&a["overflow"]), n(&a["windowH"])), n(&c["out"]), "fittedSize {a}");
    }
    let cases = pure(&g, "withEnd");
    assert!(cases.len() > 400);
    for c in cases {
        let a = &c["args"];
        let cur = (!a["cur"].is_null()).then(|| (n(&a["cur"]["start"]), n(&a["cur"]["end"])));
        let got = with_end(cur, n(&a["length"]), if a["end"] == "in" { End::In } else { End::Out }, n(&a["frame"]));
        let want = (!c["out"].is_null()).then(|| (n(&c["out"]["start"]), n(&c["out"]["end"])));
        assert_eq!(got, want, "withEnd {a}");
    }
}

#[test]
fn chips_solo_and_matters_match_the_goldens() {
    let g = golden("pure");
    for c in pure(&g, "chipBox") {
        let a = &c["args"];
        let b = chip_box(n(&a["c"]["start"]), n(&a["c"]["end"]), n(&a["cw"]));
        assert_eq!((b.left, b.width, b.mode.name(), b.edge), (n(&c["out"]["left"]), n(&c["out"]["width"]), c["out"]["mode"].as_str().unwrap(), n(&c["out"]["edge"])), "chipBox {a}");
    }
    for c in pure(&g, "chipMode") {
        assert_eq!(chip_mode(n(&c["args"]["w"])).name(), c["out"].as_str().unwrap());
    }
    for c in pure(&g, "isSolo") {
        let name = c["args"]["doc"].as_str().unwrap();
        let d = doc(name);
        let got: Vec<bool> = list(&d, "layers").iter().map(|l| is_solo(&d, s_or_empty(l, "id"))).collect();
        let want: Vec<bool> = c["out"].as_array().unwrap().iter().map(|x| x.as_bool().unwrap()).collect();
        assert_eq!(got, want, "{name} solo");
    }
    let made = &pure(&g, "isSoloMade")[0];
    let d = json!({ "layers": made["args"]["layers"] });
    let got: Vec<bool> = list(&d, "layers").iter().map(|l| is_solo(&d, s_or_empty(l, "id"))).collect();
    assert_eq!(got, made["out"].as_array().unwrap().iter().map(|x| x.as_bool().unwrap()).collect::<Vec<_>>());
    // blank drawings
    let blobs = Default::default();
    let blank = &pure(&g, "drawingIsBlank")[0];
    for c in blank["cases"].as_array().unwrap() {
        let d = (!c["d"].is_null()).then(|| c["d"].clone());
        assert_eq!(matters::drawing_is_blank(d.as_ref(), &blobs), c["out"].as_bool().unwrap(), "blank {}", c["d"]);
    }
    for c in pure(&g, "frameScopeMatters")[0]["out"].as_array().unwrap() {
        let layers: Vec<Value> = (0..c[0].as_u64().unwrap()).map(|_| json!({})).collect();
        assert_eq!(matters::frame_scope_matters(&json!({ "layers": layers })), c[1].as_bool().unwrap());
    }
    for c in pure(&g, "holdLongerMatters") {
        let a = &c["args"];
        let cels = a["cels"].as_array().unwrap();
        assert_eq!(matters::hold_longer_matters(cels, a["placed"].as_str().unwrap(), n(&a["start"]), n(&a["length"])), c["out"].as_bool().unwrap(), "holdLongerMatters {a}");
    }
    for c in pure(&g, "newKeyMatters")[0]["cases"].as_array().unwrap() {
        assert_eq!(matters::new_key_matters(&c["doc"], c["layerId"].as_str().unwrap(), n(&c["frame"]), &blobs), c["out"].as_bool().unwrap(), "newKeyMatters {c}");
    }
}

#[test]
fn slots_keep_their_order() {
    let g = golden("pure");
    let c = &pure(&g, "slots")[0];
    let mut slots = Slots::default();
    for p in c["args"]["parts"].as_array().unwrap() {
        slots.register(Part { id: p["id"].as_str().unwrap().into(), slot: Slot::from_name(p["slot"].as_str().unwrap()).unwrap(), order: (!p["order"].is_null()).then(|| n(&p["order"])), step: p["step"].as_str().map(String::from) });
    }
    for pair in c["out"].as_array().unwrap() {
        let slot = Slot::from_name(pair[0].as_str().unwrap()).unwrap();
        let got: Vec<String> = slots.parts(slot).iter().map(|p| p.id.clone()).collect();
        assert_eq!(got, strs(&pair[1]), "{}", pair[0]);
    }
    slots.remove("c");
    assert!(slots.parts(Slot::Header).iter().all(|p| p.id != "c"));
}

// ---------------------------------------------------------------- the widget, run headless

mod widget {
    use super::super::{style::Env, TimelinePanel};
    use super::doc;
    use crate::app::canvas::perf_doc::perf_doc;
    use crate::app::shell::icons::Icons;
    use crate::app::shell::theme::{Look, Mode, Palette, Themes};
    use crate::app::shell::{data, fonts};
    use fl_doc::store::Store;
    use serde_json::Value;

    struct Rig {
        ctx: egui::Context,
        pal: Palette,
        icons: Icons,
        time: f64,
    }

    impl Rig {
        fn new(mode: Mode) -> Rig {
            let ctx = egui::Context::default();
            fonts::install(&ctx);
            let themes = Themes::from_json(&serde_json::from_str(data::THEMES).unwrap());
            let pal = Palette::from_theme(themes.pick(mode, "midnight-sketchbook"));
            let icons = Icons::from_json(&serde_json::from_str(data::ICONS).unwrap());
            Rig { ctx, pal, icons, time: 0.0 }
        }

        /// One frame of the panel in a window of this size, with these events.
        fn frame(&mut self, panel: &mut TimelinePanel, store: &mut Store, w: f32, h: f32, events: Vec<egui::Event>) -> Vec<String> {
            let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))), events, ..Default::default() };
            self.time += 0.016;
            input.time = Some(self.time);
            let mut requests = Vec::new();
            let (pal, icons) = (&self.pal, &mut self.icons);
            let mut out = self.ctx.run_ui(input, |ui| {
                let mut env = Env { pal, look: Look::Cosy, icons, requests: &mut requests };
                panel.ui(ui, store, &mut env);
            });
            out.textures_delta.clear();
            requests
        }
    }

    fn press(x: f32, y: f32) -> Vec<egui::Event> {
        let p = egui::pos2(x, y);
        vec![egui::Event::PointerMoved(p), egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]
    }

    fn release(x: f32, y: f32) -> Vec<egui::Event> {
        let p = egui::pos2(x, y);
        vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]
    }

    #[test]
    fn draws_every_document_in_both_looks_without_trouble() {
        for mode in [Mode::Dark, Mode::Light] {
            let mut rig = Rig::new(mode);
            for name in ["kitchen-sink", "tweens", "nested", "camera", "morph", "extras", "template-puppet"] {
                for clean in [false, true] {
                    let mut store = Store::new(doc(name));
                    let mut panel = TimelinePanel::new();
                    panel.clean = clean;
                    for w in [500.0, 854.0, 1400.0] {
                        rig.frame(&mut panel, &mut store, w, 400.0, vec![]);
                    }
                    assert!(panel.layout().is_some_and(|l| !l.rows.is_empty()), "{name} has rows");
                }
            }
        }
    }

    #[test]
    fn a_press_on_the_ruler_picks_the_frame_and_a_press_on_a_row_picks_the_layer() {
        let mut rig = Rig::new(Mode::Dark);
        let mut store = Store::new(doc("kitchen-sink"));
        let mut panel = TimelinePanel::new();
        rig.frame(&mut panel, &mut store, 1400.0, 500.0, vec![]);
        // The grid starts after the 236 px layer column; the ruler is 32 px tall under the 39 px header; frames are 22 px.
        rig.frame(&mut panel, &mut store, 1400.0, 500.0, press(236.0 + 5.0 * 22.0 + 11.0, 39.0 + 16.0));
        assert_eq!(store.ui().frame, 5.0);
        rig.frame(&mut panel, &mut store, 1400.0, 500.0, release(0.0, 0.0));
        // The second row of the grid: the layer named there becomes the picked one, on the frame pressed.
        let head = 32.0 + 18.0 + 18.0;
        let y = 39.0 + head + 28.0 + 14.0;
        rig.frame(&mut panel, &mut store, 1400.0, 500.0, press(236.0 + 2.0 * 22.0 + 11.0, y));
        rig.frame(&mut panel, &mut store, 1400.0, 500.0, release(0.0, 0.0));
        let layer = panel.layout().unwrap().rows.get(1).map(|r| r.key.clone()).unwrap();
        assert_eq!(store.ui().active_layer_id.as_deref(), Some(layer.as_str()));
        assert_eq!(store.ui().frame, 2.0);
    }

    #[test]
    fn a_header_button_asks_the_shell_for_its_command() {
        let mut rig = Rig::new(Mode::Dark);
        let mut store = Store::new(doc("kitchen-sink"));
        let mut panel = TimelinePanel::new();
        rig.frame(&mut panel, &mut store, 1400.0, 500.0, vec![]);
        // The play button is the third in the header: 10 px padding, two 34 px buttons 2 px apart, then 38 px wide.
        let x = 10.0 + 34.0 + 2.0 + 34.0 + 2.0 + 19.0;
        rig.frame(&mut panel, &mut store, 1400.0, 500.0, press(x, 20.0));
        let asked = rig.frame(&mut panel, &mut store, 1400.0, 500.0, release(x, 20.0));
        assert_eq!(asked, vec!["timeline.play".to_string()]);
    }

    #[test]
    fn scrubbing_a_long_drawing_with_many_layers_stays_quick() {
        let mut rig = Rig::new(Mode::Dark);
        let doc: Value = perf_doc(600, 40);
        let mut store = Store::new(doc);
        let mut panel = TimelinePanel::new();
        for k in 0..600 {
            store.set_ui(fl_doc::store::UiPatch { frame: Some(k as f64), ..Default::default() });
            rig.frame(&mut panel, &mut store, 1400.0, 640.0, vec![]);
        }
        // What the whole drawing costs to work out happens once; every frame after that only draws what is in view.
        assert_eq!(panel.stats.rebuilds, 1, "scrubbing never works the drawing out again");
        assert!(panel.stats.worst_ms < 50.0, "the slowest frame took {:.1} ms", panel.stats.worst_ms);
    }

    #[test]
    fn the_view_commands_leave_a_note_the_panel_follows() {
        use crate::app::shell::commands::CommandTable;
        let mut rig = Rig::new(Mode::Dark);
        let mut store = Store::new(doc("tweens"));
        let mut panel = TimelinePanel::new();
        let mut table = CommandTable::with_builtins();
        panel.register(&mut table);
        rig.frame(&mut panel, &mut store, 1000.0, 400.0, vec![]);
        assert!(!panel.clean);
        let run = |id: &str, table: &CommandTable| match table.get(id) {
            Some(crate::app::shell::commands::Action::Handler(h)) => (h.run)(),
            _ => panic!("{id} has no handler"),
        };
        run("view.cleanTimeline", &table);
        rig.frame(&mut panel, &mut store, 1000.0, 400.0, vec![]);
        assert!(panel.clean);
        let before = panel.tl.cw;
        run("timeline.zoomFit", &table);
        rig.frame(&mut panel, &mut store, 1000.0, 400.0, vec![]);
        assert_ne!(panel.tl.cw, before);
    }
}

/// Lily's crash: a timeline dragged nearly shut left the scroll bar a track shorter than its smallest thumb, and working the thumb out
/// panicked. Any track, however short, gets a thumb that fits inside it.
#[test]
fn a_scroll_bar_thumb_fits_a_track_of_any_size() {
    for track in [-10.0, 0.0, 1.0, 10.0, 23.9, 24.0, 25.0, 300.0] {
        for (max_scroll, view, content, scroll) in [(500.0, 100.0, 600.0, 0.0), (500.0, 100.0, 600.0, 500.0), (10.0, 590.0, 600.0, 5.0), (0.0, 600.0, 600.0, 0.0)] {
            let (a, b) = super::thumb(max_scroll, view, content, scroll, track);
            assert!(a.is_finite() && b.is_finite(), "track {track}: ({a}, {b})");
            assert!(a >= 0.0 && a <= b && b <= track.max(0.0) + 0.001, "track {track}, scroll {scroll}: ({a}, {b})");
        }
    }
    assert_eq!(super::thumb(500.0, 100.0, 600.0, 0.0, 300.0), (0.0, 50.0), "a roomy track is unchanged");
}

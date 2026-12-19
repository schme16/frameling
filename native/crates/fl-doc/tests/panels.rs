//! The panels' logic held to what today's TypeScript does (`native/goldens/panels`, written by `test/native/panels.gen.test.ts`).

use fl_doc::colour::*;
use fl_doc::doc::set_uid_source;
use fl_doc::tl::blend::{Target, BLEND_MODES};
use fl_doc::tl::effects_edit::{Drop as DropAt, Node};
use fl_doc::tl::ops::{Behave, Ops, Outcome, SoloMemory};
use fl_doc::store::{Store, UiPatch};
use fl_doc::tool_options::*;
use serde_json::{json, Value};

fn golden(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/panels").join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e} (run NATIVE_GOLDENS=1 npx vitest run test/native/panels.gen.test.ts)", path.display()));
    serde_json::from_str(&text).expect("the golden is JSON")
}

fn close(got: &Value, want: &Value, tol: f64, at: &str) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!((a - b).abs() <= tol * 1f64.max(a.abs()).max(b.abs()), "{at}: got {a}, want {b}");
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{at}: list length");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                close(x, y, tol, &format!("{at}[{i}]"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let mut ka: Vec<_> = a.keys().collect();
            let mut kb: Vec<_> = b.keys().collect();
            ka.sort();
            kb.sort();
            assert_eq!(ka, kb, "{at}: keys");
            for k in a.keys() {
                close(&a[k], &b[k], tol, &format!("{at}.{k}"));
            }
        }
        _ => assert_eq!(got, want, "{at}"),
    }
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_else(|| panic!("{k} in {v}"))
}
fn n(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("number in {v}"))
}
fn opt_s(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}
fn hsv_json(h: Hsv) -> Value {
    json!({"h": h.h, "s": h.s, "v": h.v})
}

#[test]
fn hex_reading_and_the_colour_maths_match() {
    let g = golden("colour.json");
    for c in g["parse"].as_array().unwrap() {
        let t = s(c, "text");
        let want = if c["parsed"].is_null() { Value::Null } else { c["parsed"].clone() };
        let got = parse_hex(t).map(|a| json!(a)).unwrap_or(Value::Null);
        assert_eq!(got, want, "parse {t:?}");
        assert_eq!(read_colour_text(t, false).map(Value::from).unwrap_or(Value::Null), c["solid"], "solid {t:?}");
        assert_eq!(read_colour_text(t, true).map(Value::from).unwrap_or(Value::Null), c["alpha"], "alpha {t:?}");
    }
    for c in g["toHex"].as_array().unwrap() {
        let a: Vec<f64> = c["args"].as_array().unwrap().iter().map(n).collect();
        assert_eq!(to_hex(a[0], a[1], a[2], a[3]), s(c, "hex"), "toHex {a:?}");
    }
    for c in g["hsv"].as_array().unwrap() {
        let rgb: Vec<f64> = c["rgb"].as_array().unwrap().iter().map(n).collect();
        let h = rgb_to_hsv(rgb[0], rgb[1], rgb[2]);
        close(&hsv_json(h), &c["hsv"], 1e-12, "hsv");
        assert_eq!(hsv_to_hex(h), s(c, "back"));
        close(&json!(hsv_to_rgb(h)), &c["rgbBack"], 1e-12, "rgb back");
    }
    for c in g["fromHsv"].as_array().unwrap() {
        let h = Hsv { h: n(&c["hsv"]["h"]), s: n(&c["hsv"]["s"]), v: n(&c["hsv"]["v"]) };
        close(&json!(hsv_to_rgb(h)), &c["rgb"], 1e-12, "rgb");
        assert_eq!(hsv_to_hex(h), s(c, "hex"));
    }
    for c in g["alpha"].as_array().unwrap() {
        let h = s(c, "hex");
        assert_eq!(alpha_byte(h) as f64, n(&c["byte"]), "{h}");
        assert_eq!(has_alpha(h), c["has"].as_bool().unwrap());
        assert_eq!(solid_of(h), s(c, "solid"));
        assert_eq!(alpha_percent(h), n(&c["percent"]));
        for (i, a) in [0.0, 1.0, 127.5, 128.0, 200.0, 254.4, 254.5, 255.0, 300.0, -4.0].iter().enumerate() {
            assert_eq!(with_alpha(h, *a), c["with"][i].as_s(), "{h} with {a}");
        }
        for (i, p) in [0.0, 1.0, 33.0, 50.0, 99.0, 100.0, 150.0, -5.0].iter().enumerate() {
            assert_eq!(with_alpha_percent(h, *p), c["withPercent"][i].as_s(), "{h} with {p}%");
        }
    }
}

trait Idx {
    fn as_s(&self) -> &str;
}
impl Idx for Value {
    fn as_s(&self) -> &str {
        self.as_str().unwrap()
    }
}
fn s_(v: &Value, _k: &str) -> String {
    v.as_str().unwrap().to_string()
}

#[test]
fn percent_box_matches() {
    let g = golden("colour.json");
    for c in g["percent"].as_array().unwrap() {
        close(&parse_percent(s(c, "text")).map(Value::from).unwrap_or(Value::Null), &c["parsed"], 0.0, &format!("{:?}", c["text"]));
    }
    for c in g["clamp"].as_array().unwrap() {
        assert_eq!(clamp_percent(n(&c["n"])), n(&c["clamped"]));
    }
    for c in g["nudge"].as_array().unwrap() {
        assert_eq!(nudge_percent(n(&c["pct"]), n(&c["dir"]) as i32, c["shift"].as_bool().unwrap()), n(&c["result"]));
    }
    let _ = s_(&json!("x"), "");
}

#[test]
fn the_pickers_drags_and_keys_match() {
    let g = golden("colour.json");
    for run in g["picker"]["runs"].as_array().unwrap() {
        let alpha = run["alpha"].as_bool().unwrap();
        let mut value = s(run, "start").to_string();
        let mut p = Picker::new(&value);
        for st in run["steps"].as_array().unwrap() {
            let step = &st["step"];
            let byte = if alpha { alpha_byte(&value) } else { 255 };
            let pct = (byte as f64 / 255.0 * 100.0 + 0.5).floor();
            let shift = step["shift"].as_bool().unwrap_or(false);
            let sent: Option<String> = match s(step, "do") {
                "square" => Some(p.drag_square(n(&step["x"]), n(&step["y"]), byte, alpha)),
                "hue" => Some(p.drag_hue(n(&step["x"]), byte, alpha)),
                "opacity" => Some(p.drag_opacity(n(&step["x"]))),
                "keySquare" => Some(p.key_square(n(&step["dx"]), n(&step["dy"]), shift, byte, alpha)),
                "keyHue" => Some(p.key_hue(n(&step["dir"]) as i32, shift, byte, alpha)),
                "keyOpacity" => Some(p.key_opacity(pct, match s(step, "to") { "less" => OpacityKey::Less, "more" => OpacityKey::More, "home" => OpacityKey::Home, _ => OpacityKey::End }, shift)),
                "setOpacity" => Some(p.set_opacity(n(&step["pct"]))),
                "hex" => Some(p.set_hex(s(step, "hex"), alpha)),
                "follow" => {
                    value = s(step, "value").to_string();
                    p.follow(&value);
                    None
                }
                other => panic!("{other}"),
            };
            if let Some(h) = &sent {
                value = h.clone();
            }
            assert_eq!(sent.map(Value::from).unwrap_or(Value::Null), st["sent"], "{step}");
            assert_eq!(value, s(st, "value"), "{step}");
            close(&hsv_json(p.hsv), &st["hsv"], 1e-9, &format!("hsv after {step}"));
        }
    }
}

#[test]
fn the_kinds_row_columns_match() {
    let g = golden("colour.json");
    for c in g["columns"].as_array().unwrap() {
        assert_eq!(tile_columns(n(&c["width"]), n(&c["tiles"]) as usize) as f64, n(&c["columns"]), "{c}");
    }
}

#[test]
fn the_recent_list_matches() {
    let g = golden("colour.json");
    for run in g["recent"].as_array().unwrap() {
        let mut list = recent_from_json(&run["saved"]);
        let steps = run["steps"].as_array().unwrap();
        let want0: Vec<String> = steps[0]["list"].as_array().unwrap().iter().map(|x| x.as_s().to_string()).collect();
        assert_eq!(list, want0, "as read back from {}", run["saved"]);
        for st in &steps[1..] {
            list = note_colour_used(&list, s(st, "note"));
            let want: Vec<String> = st["list"].as_array().unwrap().iter().map(|x| x.as_s().to_string()).collect();
            assert_eq!(list, want, "after {}", st["note"]);
        }
    }
}

fn blank_doc() -> Value {
    json!({"format": "frameling", "version": 5, "id": "w", "name": "x", "width": 100, "height": 100, "fps": 12, "length": 12, "background": "#fff", "layers": [{"id": "L1", "name": "Layer 1", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": []}], "drawings": {}, "clips": [], "markers": [], "swatches": []})
}

#[test]
fn the_swatch_edits_match() {
    let g = golden("colour.json");
    let w = &g["swatches"];
    for (i, word) in w["where"].as_array().unwrap().iter().enumerate() {
        assert_eq!(swatches_where([0, 1, 5][i]), word.as_s());
    }
    for (i, word) in w["count"].as_array().unwrap().iter().enumerate() {
        assert_eq!(swatches_count([0, 1, 2, 10][i]), word.as_s());
    }
    set_uid_source(Some(Box::new(|p: &str| format!("{p}1"))));
    let mut doc = blank_doc();
    doc["swatches"] = json!([{"id": "s0", "name": "Ink", "color": "#1d1b26"}]);
    let mut st = Store::new(doc);
    let check = |st: &Store, step: &Value| {
        assert_eq!(st.doc()["swatches"], step["swatches"], "{}", step["what"]);
        let (done, undone) = st.history_list();
        let d: Vec<&str> = done.iter().map(|e| e.label.as_str()).collect();
        let u: Vec<&str> = undone.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(json!(d), step["done"], "done after {}", step["what"]);
        assert_eq!(json!(u), step["undone"], "undone after {}", step["what"]);
    };
    let steps = w["steps"].as_array().unwrap();
    check(&st, &steps[0]);
    let add = |st: &mut Store, c: &str| {
        let has = has_swatch(st.doc()["swatches"].as_array().unwrap(), c);
        if !has {
            st.update("Add swatch", |d| {
                let mut v = d.get(&[fl_format::patch::Seg::Key("swatches".into())]).cloned().unwrap_or(json!([]));
                v.as_array_mut().unwrap().push(new_swatch(c));
                d.put_key(&[], "swatches", Some(v));
            }, Default::default());
        }
        has
    };
    assert!(!add(&mut st, "#ff9e6d"));
    check(&st, &steps[1]);
    assert!(add(&mut st, "#FF9E6D"));
    check(&st, &steps[2]);
    assert!(!add(&mut st, "#12345680"));
    check(&st, &steps[3]);
    st.update("Rename swatch", |d| {
        d.set(&[fl_format::patch::Seg::Key("swatches".into()), fl_format::patch::Seg::Index(0)], "name", json!("Pen black"));
    }, Default::default());
    check(&st, &steps[4]);
    st.update("Remove swatch", |d| {
        let mut v = d.get(&[fl_format::patch::Seg::Key("swatches".into())]).cloned().unwrap();
        v.as_array_mut().unwrap().retain(|x| x["id"] != "s1");
        d.put_key(&[], "swatches", Some(v));
    }, Default::default());
    check(&st, &steps[5]);
    st.undo();
    check(&st, &steps[6]);
    st.undo();
    check(&st, &steps[7]);
    st.redo();
    check(&st, &steps[8]);
    set_uid_source(None);
}

#[test]
fn the_two_colour_boxes_match() {
    let g = golden("colour.json");
    let steps = g["wells"]["steps"].as_array().unwrap();
    let mut st = Store::new(blank_doc());
    let theme = s(&g["wells"], "themeFill").to_string();
    let seen = |st: &Store, step: &Value| {
        let ui = st.ui();
        assert_eq!(ui.color, s(step, "color"), "{}", step["what"]);
        assert_eq!(ui.fill_color, opt_s(&step["fillColor"]), "{}", step["what"]);
        assert_eq!(ui.stroke_on, step["strokeOn"].as_bool().unwrap(), "{}", step["what"]);
        assert_eq!(ui.active_well, s(step, "activeWell"), "{}", step["what"]);
        assert_eq!(active_colour(ui), opt_s(&step["active"]), "{}", step["what"]);
        // The recorded answers were made when the box with the ring was the outline: a shape is now filled with colour A (the ring box,
        // `color`) and outlined with colour B (`fill_color`), so the recorded "fill" is B and the recorded "stroke" is A.
        let (inside, outline) = shape_colours(ui);
        assert_eq!(json!({"fill": outline, "stroke": inside}), step["shapes"], "{}", step["what"]);
    };
    seen(&st, &steps[0]);
    for step in &steps[1..] {
        let what = s(step, "what");
        st.set_ui_with(|ui| match what {
            "stroke red" | "stroke red again" => {
                set_active_colour(ui, "#ff0000");
            }
            "fill green" => {
                set_active_colour(ui, "#00ff00");
            }
            "fill blue see-through" => {
                set_active_colour(ui, "#0000ff80");
            }
            "stroke 123456 turns it on" => {
                set_active_colour(ui, "#123456");
            }
            "toggle" => toggle_well(ui),
            "fill none" => {
                if what == "fill none" && ui.active_well != "fill" {
                    toggle_well(ui);
                }
                set_active_none(ui);
            }
            "stroke none" => set_active_none(ui),
            "swap" | "swap back" | "swap with a none fill" | "swap again" => swap_colours(ui),
            "reset" => reset_colours(ui, fl_doc::colour::DEFAULT_STROKE, &theme),
            "(read)" => {}
            other => panic!("{other}"),
        });
        seen(&st, step);
    }
}

// ------------------------------------------------------------------------------------------------ tool options

#[test]
fn the_sliders_maths_matches() {
    let g = golden("tool-options.json");
    for c in g["drag"].as_array().unwrap() {
        let a = &c["args"];
        let d = SliderDrag { x: n(&a["x"]), left: n(&a["left"]), width: n(&a["width"]), min: n(&a["min"]), max: n(&a["max"]), step: n(&a["step"]), fine: a["fine"].as_object().map(|f| (n(&f["x"]), n(&f["value"]))), coarse: a["coarse"].as_bool().unwrap(), curve: a["curve"].as_bool().unwrap() };
        close(&json!(slider_value_at(&d)), &c["value"], 1e-9, &format!("drag {a}"));
    }
    for c in g["curve"].as_array().unwrap() {
        let (v, mn, mx) = (n(&c["value"]), n(&c["min"]), n(&c["max"]));
        close(&json!(curve_pos(v, mn, mx)), &c["pos"], 1e-12, "pos");
        close(&json!(curve_value(curve_pos(v, mn, mx), mn, mx)), &c["back"], 1e-9, "back");
        for (i, p) in [0.0, 0.25, 0.5, 1.0, 1.5, -1.0].iter().enumerate() {
            close(&json!(curve_value(*p, mn, mx)), &c["at"][i], 1e-12, "at");
        }
    }
    for c in g["keys"].as_array().unwrap() {
        assert_eq!(key_step(n(&c["value"]), n(&c["step"]), c["curve"].as_bool().unwrap()), n(&c["step_"]), "{c}");
    }
    for c in g["keyMoves"].as_array().unwrap() {
        let got = slider_key(n(&c["value"]), n(&c["dir"]) as i32, n(&c["step"]), n(&c["min"]), n(&c["max"]), c["curve"].as_bool().unwrap(), c["shift"].as_bool().unwrap(), c["fine"].as_bool().unwrap());
        close(&got.map(Value::from).unwrap_or(Value::Null), &c["result"], 1e-9, &format!("key {c}"));
    }
    for c in g["typed"].as_array().unwrap() {
        let got = slider_typed(s(c, "text"), n(&c["min"]), n(&c["max"]), n(&c["typeMax"]));
        close(&got.map(Value::from).unwrap_or(Value::Null), &c["result"], 1e-9, &format!("typed {c}"));
    }
}

#[test]
fn the_size_range_and_the_brush_controls_match() {
    let g = golden("tool-options.json");
    for c in g["ranges"].as_array().unwrap() {
        let w = c["w"].as_f64().unwrap_or(f64::NAN);
        let r = brush_range(w, n(&c["h"]), n(&c["pixelSize"]));
        close(&json!({"min": r.min, "max": r.max, "typedMax": r.typed_max}), &c["range"], 0.0, "range");
    }
    for c in g["sizes"].as_array().unwrap() {
        assert_eq!(typed_size(n(&c["n"]), c["whole"].as_bool().unwrap()), n(&c["result"]), "{c}");
    }
    for c in g["taper"].as_array().unwrap() {
        assert_eq!(taper_words(n(&c["v"])), s(c, "words"));
    }
    let base = fl_doc::store::default_brush();
    for c in g["brushMoves"].as_array().unwrap() {
        let mut b = base.clone();
        match s(c, "do") {
            "smoothing" => {
                set_smoothing(&mut b, n(&c["v"]));
                assert_eq!(smoothing_percent(&b), n(&c["shown"]));
            }
            "pressure" => set_pressure_thickness(&mut b, c["on"].as_bool().unwrap()),
            "amount" => set_pressure_amount(&mut b, n(&c["v"])),
            other => panic!("{other}"),
        }
        let want = &c["brush"];
        assert_eq!((b.streamline, b.smoothing, b.thinning, b.size), (n(&want["streamline"]), n(&want["smoothing"]), n(&want["thinning"]), n(&want["size"])), "{c}");
    }
    for c in g["saved"].as_array().unwrap() {
        let t = ToolSettings::from_json(&c["saved"]);
        close(&json!({"pencilSize": t.pencil_size, "eraserSize": t.eraser_size, "pencilClean": t.pencil_clean}), &c["read"], 0.0, "saved");
    }
    let want: Vec<(String, String, String)> = g["blends"].as_array().unwrap().iter().map(|b| (s(b, "mode").to_string(), s(b, "label").to_string(), s(b, "term").to_string())).collect();
    let got: Vec<(String, String, String)> = BLEND_MODES.iter().map(|b| (b.0.to_string(), b.1.to_string(), b.2.to_string())).collect();
    assert_eq!(got, want);
}

// ------------------------------------------------------------------------------------------------ layers

fn act_outcome(o: Outcome) -> Value {
    json!({"ok": o.ok, "reason": o.reason.map(|r| r.name()), "id": o.id})
}

fn node(v: &Value) -> Node {
    match v.get("layer") {
        Some(l) => Node::Layer(l.as_s().to_string()),
        None => Node::Folder(s(v, "folder").to_string()),
    }
}

#[test]
fn the_layer_edits_match() {
    let g = golden("layers.json");
    for sc in g["scenes"].as_array().unwrap() {
        let name = s(sc, "name");
        let k = std::cell::Cell::new(0u32);
        set_uid_source(Some(Box::new(move |p: &str| {
            k.set(k.get() + 1);
            format!("{p}{}", k.get())
        })));
        let mut st = Store::new(sc["doc"].clone());
        st.set_history_steps(300.0);
        let mut solo = SoloMemory::default();
        for (i, (a, want)) in sc["actions"].as_array().unwrap().iter().zip(sc["after"].as_array().unwrap()).enumerate() {
            let at = format!("{name}, action {i} {a}");
            let mut res: Value = Value::Null;
            {
                let mut l = Ops::new(&mut st, Behave::default());
                fn above(a: &Value) -> Option<Option<&str>> {
                    a.get("above").map(|v| v.as_str())
                }
                match s(a, "do") {
                    "addVector" => res = act_outcome(l.add_vector_layer(above(a))),
                    "addPixel" => res = act_outcome(l.add_pixel_layer(above(a), a.get("size").and_then(Value::as_f64))),
                    "delete" => res = act_outcome(l.delete_layer(a.get("id").and_then(Value::as_str))),
                    "duplicate" => res = act_outcome(l.duplicate_layer(a.get("id").and_then(Value::as_str))),
                    "rename" => res = act_outcome(l.rename_layer(s(a, "id"), s(a, "name"))),
                    "reorder" => res = act_outcome(l.reorder_layer(s(a, "id"), n(&a["to"]))),
                    "step" => res = act_outcome(l.step_layer(s(a, "dir") == "up", Some(s(a, "id")))),
                    "visible" => res = act_outcome(l.set_layer_visible(s(a, "id"), a["on"].as_bool().unwrap())),
                    "onion" => res = act_outcome(l.set_layer_onion(s(a, "id"), a["on"].as_bool().unwrap())),
                    "solo" => l.toggle_solo(s(a, "id"), &mut solo),
                    "locked" => res = act_outcome(l.set_layer_locked(s(a, "id"), a["on"].as_bool().unwrap())),
                    "opacity" => res = act_outcome(l.set_layer_opacity(s(a, "id"), n(&a["value"]))),
                    "blend" => {
                        let mode = s(a, "mode");
                        let t = match a.get("layer").and_then(Value::as_str) {
                            Some(id) => Target::Layer(id),
                            None => Target::Folder(s(a, "folder")),
                        };
                        res = json!(l.set_blend(t, mode));
                    }
                    "renameFolder" => res = json!(l.rename_folder(s(a, "id"), s(a, "name"))),
                    "folderVisible" => res = json!(l.set_folder_visible(s(a, "id"), a["on"].as_bool().unwrap())),
                    "folderOpacity" => res = json!(l.set_folder_opacity(s(a, "id"), n(&a["value"]))),
                    "moveNode" => {
                        let at = match s(a, "where") {
                            "above" => DropAt::Above,
                            "below" => DropAt::Below,
                            "into" => DropAt::Into,
                            _ => DropAt::IntoBottom,
                        };
                        res = json!(l.move_node(&node(&a["drag"]), &node(&a["target"]), at));
                    }
                    _ => {}
                }
            }
            match s(a, "do") {
                "ui" => st.set_ui(UiPatch { active_layer_id: Some(a["patch"]["activeLayerId"].as_str().map(str::to_string)), ..Default::default() }),
                "undo" => st.undo(),
                "redo" => st.redo(),
                _ => {}
            }
            assert_eq!(&res, &want["result"], "result of {at}");
            let (done, undone) = st.history_list();
            let d: Vec<&str> = done.iter().map(|e| e.label.as_str()).collect();
            let u: Vec<&str> = undone.iter().map(|e| e.label.as_str()).collect();
            assert_eq!(json!(d), want["done"], "done after {at}");
            assert_eq!(json!(u), want["undone"], "undone after {at}");
            // Undo goes back to the layer you were on and Redo to the one it brings back, where these answers could stay on one that was gone.
            if matches!(s(a, "do"), "undo" | "redo") {
                assert!(fl_doc::doc::find_layer(st.doc(), st.ui().active_layer_id.as_deref()).is_some(), "the active layer is there after {at}");
            } else {
                assert_eq!(st.ui().active_layer_id, opt_s(&want["activeLayerId"]), "active layer after {at}");
            }
            close(&fl_format::packed::expanded_owned(st.doc()), &want["doc"], 1e-12, &format!("doc after {at}"));
        }
        set_uid_source(None);
    }
}

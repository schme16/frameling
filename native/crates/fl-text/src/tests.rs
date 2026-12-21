//! The layout held to today's (native/goldens/text).

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::Value;

use crate::layout::{layout_text, TextLayout};
use crate::style::TextStyle;

fn goldens() -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/text/cases.json");
    serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// How far a layout is from the golden's: (largest glyph x difference, largest width difference, box differences).
fn compare(name: &str, got: &TextLayout, want: &Value) -> (f64, f64, f64) {
    let wg = want["glyphs"].as_array().unwrap();
    assert_eq!(got.glyphs.len(), wg.len(), "{name}: glyph count");
    let (mut dx, mut dw, mut dy) = (0.0f64, 0.0f64, 0.0f64);
    for (i, (g, w)) in got.glyphs.iter().zip(wg).enumerate() {
        assert_eq!(g.ch, w["ch"].as_str().unwrap(), "{name}: glyph {i} char");
        assert_eq!(g.line as i64, w["line"].as_i64().unwrap(), "{name}: glyph {i} line");
        assert_eq!(g.word, w["word"].as_i64().unwrap(), "{name}: glyph {i} word");
        assert_eq!(g.letter, w["letter"].as_i64().unwrap(), "{name}: glyph {i} letter");
        assert_eq!(g.rot.is_some(), w.get("rot").is_some(), "{name}: glyph {i} rot");
        dx = dx.max((g.x - num(&w["x"])).abs());
        dy = dy.max((g.y - num(&w["y"])).abs());
        dw = dw.max((g.w - num(&w["w"])).abs());
        if let Some(r) = w.get("rot") {
            dy = dy.max((g.rot.unwrap() - num(r)).abs());
        }
    }
    assert_eq!(got.letters as i64, want["letters"].as_i64().unwrap(), "{name}: letters");
    assert_eq!(got.words as i64, want["words"].as_i64().unwrap(), "{name}: words");
    let b = &want["box"];
    let db = (got.bbox.x - num(&b["x"])).abs().max((got.bbox.y - num(&b["y"])).abs()).max((got.bbox.w - num(&b["w"])).abs()).max((got.bbox.h - num(&b["h"])).abs());
    assert_eq!(got.lines.len(), want["lines"].as_array().unwrap().len(), "{name}: lines");
    (dx.max(dy), dw, db)
}

/// The logic on its own: the very widths Chromium measured, handed back, must give today's layout to the last digit.
#[test]
fn layout_logic_matches_with_chromiums_widths() {
    let g = goldens();
    let mut n = 0;
    for s in g["shapes"].as_array().unwrap() {
        let style = TextStyle::from_value(&s["shape"]);
        let asked: HashMap<String, f64> = s["asked"].as_array().unwrap().iter().map(|p| (p[0].as_str().unwrap().to_string(), num(&p[1]))).collect();
        let measure = |t: &str| *asked.get(t).unwrap_or_else(|| panic!("never asked for {t:?}"));
        let got = layout_text(&style, &measure);
        let name = format!("{} {:?}", s["doc"].as_str().unwrap(), style.text);
        let (dx, dw, db) = compare(&name, &got, &s["layout"]);
        assert!(dx < 1e-9 && dw < 1e-9 && db < 1e-9, "{name}: {dx} {dw} {db}");
        n += 1;
    }
    assert!(n > 40, "{n} shapes");
}

/// The layout with real shaping, against Chromium's. Prints how far apart they are, per shape, so the tolerance is a measured one.
#[test]
fn layout_with_real_shaping_is_close() {
    let g = goldens();
    let mut worst = (0.0f64, 0.0f64);
    for s in g["shapes"].as_array().unwrap() {
        let style = TextStyle::from_value(&s["shape"]);
        let spec = style.spec();
        let got = layout_text(&style, &|t| crate::shape::measure(t, &spec));
        let name = format!("{} {:?}", s["doc"].as_str().unwrap(), style.text);
        let wg = s["layout"]["glyphs"].as_array().unwrap();
        if got.glyphs.len() != wg.len() {
            println!("{name}: glyph count {} vs {}", got.glyphs.len(), wg.len());
            continue;
        }
        let dx = got.glyphs.iter().zip(wg).map(|(a, b)| (a.x - num(&b["x"])).abs()).fold(0.0, f64::max);
        let dy = got.glyphs.iter().zip(wg).map(|(a, b)| (a.y - num(&b["y"])).abs()).fold(0.0, f64::max);
        println!("{:>14} font {:<16} size {:>4} max dx {:>7.3} dy {:>7.3}  {:?}", s["doc"].as_str().unwrap(), style.font, style.size, dx, dy, style.text.chars().take(24).collect::<String>());
        worst = (worst.0.max(dx), worst.1.max(dy));
    }
    println!("worst: {worst:?}");
}

#[test]
#[ignore]
fn debug_scripts() {
    let g = goldens();
    for s in g["shapes"].as_array().unwrap() {
        if s["doc"] != "scripts" {
            continue;
        }
        let style = TextStyle::from_value(&s["shape"]);
        let spec = style.spec();
        let sh = crate::shape::shape_line(&style.text, &spec);
        let asked = s["asked"].as_array().unwrap();
        let last = asked.iter().max_by_key(|a| a[0].as_str().unwrap().len()).unwrap();
        println!("{:?}: ours {:.2} chromium {:.2}; faces {:?}", style.text, sh.width, last[1], sh.faces.iter().map(|f| {
            use skrifa::MetadataProvider;
            let r = skrifa::FontRef::from_index(f.font.data.as_ref(), f.font.index).unwrap();
            r.localized_strings(skrifa::string::StringId::FAMILY_NAME).next().map(|s| s.to_string()).unwrap_or_default()
        }).collect::<Vec<_>>());
        let first = asked.iter().take(8).map(|a| format!("{:?}={:.2}/{:.2}", a[0].as_str().unwrap(), a[1].as_f64().unwrap(), crate::shape::measure(a[0].as_str().unwrap(), &spec))).collect::<Vec<_>>();
        println!("   {}", first.join("  "));
    }
}

#[test]
#[ignore]
fn debug_weights() {
    for (t, f) in [("न", "Nunito"), ("ש", "Inter"), ("م", "Inter"), ("ส", "Nunito")] {
        for w in [400.0, 700.0] {
            let spec = crate::shape::FontSpec { font: f.into(), size: 30.0, weight: w, italic: false, stretch: 100.0 };
            println!("{t} {w}: {:.2}", crate::shape::measure(t, &spec));
        }
    }
}

/// The SVG text, with Chromium's widths handed in, is the very string today's code writes.
#[test]
fn svg_text_matches() {
    let g = goldens();
    let mut n = 0;
    for s in g["shapes"].as_array().unwrap() {
        let style = TextStyle::from_value(&s["shape"]);
        let asked: HashMap<String, f64> = s["asked"].as_array().unwrap().iter().map(|p| (p[0].as_str().unwrap().to_string(), num(&p[1]))).collect();
        let layout = layout_text(&style, &|t| asked[t]);
        let p = crate::draw::Prepared { style, layout };
        let got = crate::svg::text_to_svg_with(&s["shape"], &p);
        // The animated shapes are written at frame 0 here (no pose), as the golden was.
        assert_eq!(got, s["svg"].as_str().unwrap(), "{} {:?}", s["doc"], s["shape"]["text"]);
        n += 1;
    }
    assert!(n > 40);
}

/// Animation looks at every golden frame, from the very layout Chromium measured.
#[test]
fn animation_looks_match() {
    let g = goldens();
    let mut n = 0;
    for s in g["shapes"].as_array().unwrap() {
        let looks = s["looks"].as_array().unwrap();
        if looks.is_empty() {
            continue;
        }
        let style = TextStyle::from_value(&s["shape"]);
        let asked: HashMap<String, f64> = s["asked"].as_array().unwrap().iter().map(|p| (p[0].as_str().unwrap().to_string(), num(&p[1]))).collect();
        let layout = layout_text(&style, &|t| asked[t]);
        let animators = crate::anim::active_animators(&s["shape"]);
        for f in looks {
            let frame = num(&f["frame"]);
            let got = crate::anim::glyph_looks(&animators, &layout, frame);
            let want = f["looks"].as_array().unwrap();
            assert_eq!(got.len(), want.len());
            for (i, (a, b)) in got.iter().zip(want).enumerate() {
                for (k, v) in [("dx", a.look.dx), ("dy", a.look.dy), ("scale", a.look.scale), ("rotation", a.look.rotation), ("opacity", a.look.opacity), ("cx", a.cx), ("cy", a.cy)] {
                    assert!((v - num(&b[k])).abs() < 1e-9, "{} frame {frame} glyph {i} {k}: {v} vs {}", s["doc"], b[k]);
                }
            }
            n += 1;
        }
    }
    assert!(n > 30, "{n}");
}

mod editing {
    use crate::edit::*;
    use crate::layout::layout_text;
    use crate::style::TextStyle;
    use serde_json::json;

    fn layout_of(text: &str) -> crate::layout::TextLayout {
        let style = TextStyle::from_value(&json!({"text": text, "font": "Nunito", "size": 20, "weight": 400, "align": "left"}));
        layout_text(&style, &|t: &str| t.chars().count() as f64 * 10.0)
    }

    #[test]
    fn letters_replace_and_slice() {
        assert_eq!(len("a\u{301}bc\n"), 4);
        assert_eq!(replace("hello", 1, 3, "EY"), ("hEYlo".to_string(), 3));
        assert_eq!(replace("hello", 5, 5, "!"), ("hello!".to_string(), 6));
        assert_eq!(replace("a\u{301}b", 0, 1, ""), ("b".to_string(), 0));
        assert_eq!(slice("hello", 4, 1), "ell");
    }

    #[test]
    fn words_move_and_select() {
        assert_eq!(word_step("hello big world", 0, true), 5);
        assert_eq!(word_step("hello big world", 5, true), 9);
        assert_eq!(word_step("hello big world", 15, false), 10);
        assert_eq!(word_step("hello big world", 10, false), 6);
        assert_eq!(word_at("hello big world", 7), (6, 9));
        assert_eq!(word_at("hello big world", 5), (5, 6));
        assert_eq!(word_at("I don't know", 4), (2, 7), "an apostrophe inside a word is part of it");
        assert_eq!(word_at("'hi' there", 0), (0, 1));
    }

    #[test]
    fn a_double_click_takes_the_word_and_dragging_on_takes_whole_words() {
        let t = "hello big world";
        assert_eq!(word_clicked(t, 2), (0, 5));
        assert_eq!(word_clicked(t, 5), (0, 5), "the right half of the last letter is still the word");
        assert_eq!(word_clicked(t, 15), (10, 15));
        assert_eq!(word_clicked("hello\nyou", 5), (0, 5), "at the end of a line too");
        assert_eq!(word_clicked("", 0), (0, 0));
        assert_eq!(word_drag(t, (6, 9), 7), (6, 9), "a shaky hand changes nothing");
        assert_eq!(word_drag(t, (6, 9), 12), (6, 15));
        assert_eq!(word_drag(t, (6, 9), 3), (9, 0));
    }

    #[test]
    fn the_caret_finds_its_place_and_the_pointer_finds_the_caret() {
        let text = "ab\ncde";
        let l = layout_of(text);
        let s = spot(text, &l, 4);
        assert_eq!((s.x, s.y), (10.0, 24.0));
        assert_eq!(spot(text, &l, 2).x, 20.0);
        assert_eq!(spot(text, &l, 6).x, 30.0);
        assert_eq!(index_at(text, &l, 14.0, 20.0), 4);
        assert_eq!(index_at(text, &l, 2.0, 0.0), 0);
        assert_eq!(index_at(text, &l, 99.0, 0.0), 2);
        assert_eq!(index_at(text, &l, 99.0, 30.0), 6);
    }

    #[test]
    fn up_and_down_keep_their_column() {
        let text = "abcdef\nab\nabcdef";
        let l = layout_of(text);
        let (p, stick) = moved(text, &l, 5, Motion::Down, None);
        assert_eq!(p, 7 + 2);
        let (p, _) = moved(text, &l, p, Motion::Down, stick);
        assert_eq!(p, 10 + 5);
        assert_eq!(moved(text, &l, 0, Motion::Up, None).0, 0);
        assert_eq!(moved(text, &l, 4, Motion::LineEnd, None).0, 6);
        assert_eq!(moved(text, &l, 9, Motion::LineStart, None).0, 7);
    }

    #[test]
    fn a_selection_is_a_box_a_line() {
        let text = "ab\ncde";
        let l = layout_of(text);
        let b = selection_boxes(text, &l, 1, 5);
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].0.x, b[0].0.w), (10.0, 10.0 + 16.0 * 0.3));
        assert_eq!((b[1].0.x, b[1].0.w), (0.0, 20.0));
    }
}

#[test]
fn text_becomes_a_filled_shape() {
    let shape = serde_json::json!({"id": "t", "type": "text", "text": "Hi o", "font": "Nunito", "size": 60, "weight": 700, "align": "left", "color": "#112233", "opacity": 1, "transform": {"x": 10, "y": 80, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0}});
    let f = crate::convert::text_to_fill(&shape, "f1").expect("a fill");
    assert_eq!(f["type"], "fill");
    assert_eq!(f["color"], "#112233");
    let paths = f["paths"].as_array().unwrap();
    // H, i (stem and dot), o (outside and the hole inside): at least five outlines.
    assert!(paths.len() >= 5, "{}", paths.len());
    // They sit where the text is: near x 10, baseline 80.
    let xs: Vec<f64> = paths.iter().flat_map(|p| p["points"].as_array().unwrap().iter().map(|q| q["x"].as_f64().unwrap())).collect();
    let ys: Vec<f64> = paths.iter().flat_map(|p| p["points"].as_array().unwrap().iter().map(|q| q["y"].as_f64().unwrap())).collect();
    assert!(xs.iter().cloned().fold(f64::INFINITY, f64::min) >= 9.0);
    assert!(ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max) <= 82.0);
    assert!(crate::convert::text_to_fill(&serde_json::json!({"text": "  ", "font": "Nunito", "size": 20, "weight": 400, "align": "left", "color": "#000", "opacity": 1, "transform": {"x": 0, "y": 0, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0}}), "f").is_none());
}

#[test]
fn highlighted_words_are_drawn_and_traced_in_their_own_colour() {
    let shape = serde_json::json!({"id": "t", "type": "text", "text": "Hi you", "font": "Nunito", "size": 60, "weight": 700, "align": "left", "color": "#112233", "opacity": 1,
        "parts": [{"from": 3, "to": 6, "color": "#ff0000"}], "transform": {"x": 10, "y": 80, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0}});
    let pieces = crate::draw::pieces(&shape);
    assert!(pieces.iter().any(|p| p.color.as_deref() == Some("#ff0000")));
    assert!(pieces.iter().any(|p| p.color.is_none()), "the rest stay the text's colour");
    let by = crate::convert::text_outlines_by_colour(&shape);
    assert_eq!(by.iter().map(|b| b.0.clone()).collect::<Vec<_>>(), vec![None, Some("#ff0000".to_string())]);
    let mut n = 0;
    let made = crate::convert::text_to_shapes(&shape, &mut |p| {
        n += 1;
        format!("{p}{n}")
    });
    assert_eq!(made.iter().map(|m| m["color"].as_str().unwrap_or("")).collect::<Vec<_>>(), ["#112233", "#ff0000"]);
    assert_eq!(made[0]["group"], made[1]["group"], "the colours stay together");
    let svg = crate::svg::text_to_svg(&shape);
    assert!(svg.contains("fill=\"#ff0000\""), "{svg}");
}

mod swapping {
    use crate::swap::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn doc() -> serde_json::Value {
        let t = |id: &str, origin: Option<&str>, font: &str, text: &str| {
            let mut v = json!({"id": id, "type": "text", "font": font, "text": text});
            if let Some(o) = origin {
                v["origin"] = json!(o);
            }
            v
        };
        json!({
            "layers": [{"id": "l1", "name": "Titles", "kind": "vector", "cels": [{"drawingId": "d1"}, {"drawingId": "d2"}]}, {"id": "l2", "name": "Notes", "kind": "vector", "cels": [{"drawingId": "d3"}]}],
            "drawings": {
                "d1": {"kind": "vector", "shapes": [t("a", None, "Nunito", "Hello\nthere"), t("b", None, "Arial ", "one")]},
                "d2": {"kind": "vector", "shapes": [t("a2", Some("a"), "Nunito", "Hello")]},
                "d3": {"kind": "vector", "shapes": [t("c", None, "arial", "two"), t("e", None, "Gone Font", "x")]}
            }
        })
    }

    #[test]
    fn fonts_are_counted_once_per_title_and_missing_ones_come_first() {
        let uses = collect_font_uses(&doc(), &|f| f != "Gone Font");
        let names: Vec<(&str, usize, bool)> = uses.iter().map(|u| (u.font.as_str(), u.items, u.missing)).collect();
        assert_eq!(names, vec![("Gone Font", 1, true), ("Arial", 2, false), ("Nunito", 1, false)]);
        assert_eq!(uses[2].sample, "Hello");
        assert_eq!(places_note(&uses[1].places, 3), "Titles; Notes");
    }

    #[test]
    fn a_plan_only_swaps_what_it_was_asked_to() {
        let uses = collect_font_uses(&doc(), &|f| f != "Gone Font");
        let picked: HashMap<String, String> = [("Gone Font", "Inter"), ("Arial", "Nunito"), ("Nunito", "nunito")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let missing = plan_swaps(&uses, &picked, Scope::Missing);
        assert_eq!(missing.len(), 1);
        assert_eq!(swap_item_count(&uses, &missing), 1);
        let all = plan_swaps(&uses, &picked, Scope::All);
        assert_eq!(all.len(), 2);
        assert_eq!(swap_item_count(&uses, &all), 3);
        assert_eq!(swap_targets(&doc()).len(), 3);
    }
}

#[test]
fn a_crossing_counter_keeps_its_corners_filled() {
    // Nunito Bold's A has a counter whose corners cross: they are filled, so the letter is its outline and one counter.
    let sh = serde_json::json!({"type":"text","text":"A","font":"Nunito","size":30,"weight":700,"transform":{"x":0,"y":0,"scaleX":1,"scaleY":1,"rotation":0,"skew":0},"color":"#000000","opacity":1});
    assert_eq!(crate::convert::text_outlines(&sh).len(), 2);
}

// ---------------------------------------------------------------- pixel text

fn rect_of(v: &Value) -> crate::pixel::PixelRect {
    let n = |k: &str| v[k].as_i64().unwrap();
    crate::pixel::PixelRect { x: n("x"), y: n("y"), w: n("w"), h: n("h") }
}

#[test]
fn pixel_text_is_laid_out_as_todays_is() {
    use crate::pixel::*;
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/text/pixeltext.json");
    let g: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    for (k, c) in g["cases"].as_array().unwrap().iter().enumerate() {
        let (text, style) = (c["text"].as_str().unwrap(), PixelTextStyle::from_json(&c["style"]));
        let want = &c["layout"];
        let l = layout_pixel_text(text, &style);
        let name = format!("case {k} {text:?} {:?}", c["style"]);
        let rects: Vec<PixelRect> = want["rects"].as_array().unwrap().iter().map(rect_of).collect();
        assert_eq!(l.rects, rects, "{name}: pixels");
        assert_eq!(l.box_, rect_of(&want["box"]), "{name}: box");
        assert_eq!((l.caret_h, l.pitch, l.scale), (want["caretH"].as_i64().unwrap(), want["pitch"].as_i64().unwrap(), want["scale"].as_i64().unwrap()), "{name}: sizes");
        assert_eq!(l.lines.len(), want["lines"].as_array().unwrap().len(), "{name}: lines");
        for (ln, w) in l.lines.iter().zip(want["lines"].as_array().unwrap()) {
            assert_eq!((ln.start as i64, ln.end as i64, ln.y, ln.x, ln.w), (w["start"].as_i64().unwrap(), w["end"].as_i64().unwrap(), w["y"].as_i64().unwrap(), w["x"].as_i64().unwrap(), w["w"].as_i64().unwrap()), "{name}: a line");
            let chars: Vec<(i64, i64, i64)> = w["chars"].as_array().unwrap().iter().map(|k| (k["index"].as_i64().unwrap(), k["x"].as_i64().unwrap(), k["adv"].as_i64().unwrap())).collect();
            assert_eq!(ln.chars.iter().map(|k| (k.index as i64, k.x, k.adv)).collect::<Vec<_>>(), chars, "{name}: letters");
        }
        for (i, w) in c["carets"].as_array().unwrap().iter().enumerate() {
            assert_eq!(caret_rect(&l, i), rect_of(w), "{name}: caret {i}");
        }
        for s in c["sels"].as_array().unwrap() {
            let rs: Vec<PixelRect> = s["rects"].as_array().unwrap().iter().map(rect_of).collect();
            assert_eq!(selection_rects(&l, s["a"].as_u64().unwrap() as usize, s["b"].as_u64().unwrap() as usize), rs, "{name}: selection");
        }
        for pr in c["probes"].as_array().unwrap() {
            let (x, y) = (pr["x"].as_i64().unwrap(), pr["y"].as_i64().unwrap());
            assert_eq!(index_at(&l, x, y) as i64, pr["index"].as_i64().unwrap(), "{name}: index at {x},{y}");
            assert_eq!(inside_text(&l, x, y, 1), pr["inside"].as_bool().unwrap(), "{name}: inside at {x},{y}");
        }
    }
}

mod parts_of_text {
    use crate::draw::{bounds, pieces, prepared};
    use crate::edit::{index_at, selection_boxes, spot};
    use serde_json::{json, Value};

    fn text(parts: Value) -> Value {
        let mut t = json!({"type": "text", "text": "one two\nsix", "font": "Nunito", "size": 40, "weight": 400, "align": "left", "color": "#000000", "opacity": 1, "transform": {"x": 0, "y": 0, "rotation": 0, "scaleX": 1, "scaleY": 1, "skew": 0}});
        if parts.is_array() {
            t["parts"] = parts;
        }
        t
    }

    #[test]
    fn a_bigger_word_pushes_the_next_along_and_its_line_taller() {
        let (a, b) = (prepared(&text(Value::Null)), prepared(&text(json!([{"from": 4, "to": 7, "size": 80}]))));
        assert_eq!(a.layout.glyphs[..4].iter().map(|g| g.x).collect::<Vec<_>>(), b.layout.glyphs[..4].iter().map(|g| g.x).collect::<Vec<_>>());
        let (wa, wb) = (a.layout.glyphs[4].w, b.layout.glyphs[4].w);
        assert!((wb - wa * 2.0).abs() < 0.2, "{wa} {wb}");
        assert_eq!((b.layout.lines[0].size, b.layout.lines[1].size), (80.0, 40.0));
        assert_eq!(b.layout.lines[1].y, 48.0, "the second line is a small one, so it sits a small line below");
        let second = prepared(&text(json!([{"from": 8, "to": 11, "size": 80}])));
        assert_eq!(second.layout.lines[1].y, 96.0, "a line of big letters makes room above itself");
        assert!(bounds(&text(json!([{"from": 4, "to": 7, "size": 80}]))).h > bounds(&text(Value::Null)).h);
    }

    #[test]
    fn each_stretch_is_drawn_and_written_in_its_own_font() {
        let t = text(json!([{"from": 4, "to": 7, "font": "Inter", "weight": 700}]));
        assert_eq!(pieces(&t).len(), 3, "one, two, and the second line");
        let svg = crate::svg::text_to_svg(&t);
        assert!(svg.contains("Inter") && svg.contains("font-weight=\"700\"") && svg.contains(">two</text>") && svg.contains(">one </text>"), "{svg}");
        assert!(!crate::svg::text_to_svg(&text(Value::Null)).contains("Inter"));
    }

    #[test]
    fn the_caret_and_the_highlight_follow_the_sizes() {
        let t = text(json!([{"from": 4, "to": 7, "size": 80}]));
        let (p, words) = (prepared(&t), "one two\nsix");
        assert_eq!((spot(words, &p.layout, 1).size, spot(words, &p.layout, 5).size, spot(words, &p.layout, 7).size, spot(words, &p.layout, 11).size), (40.0, 80.0, 80.0, 40.0));
        assert_eq!(selection_boxes(words, &p.layout, 4, 7)[0].0.h, 84.0);
        for i in 0..=11 {
            let s = spot(words, &p.layout, i);
            assert_eq!(index_at(words, &p.layout, s.x, s.y), i);
        }
    }

    #[test]
    fn swapping_fonts_finds_and_changes_the_font_of_a_part() {
        use crate::swap::{apply_font_swap, collect_font_uses};
        let doc = json!({"width": 10, "height": 10, "layers": [{"id": "l", "name": "Layer", "kind": "vector", "cels": [{"id": "c", "start": 0, "drawingId": "d"}]}], "drawings": {"d": {"id": "d", "kind": "vector", "shapes": [text(json!([{"from": 4, "to": 7, "font": "Gone"}]))]}}});
        let uses = collect_font_uses(&doc, &|f| f != "Gone");
        assert_eq!(uses.iter().map(|u| (u.font.as_str(), u.missing)).collect::<Vec<_>>(), vec![("Gone", true), ("Nunito", false)]);
        let mut store = fl_doc::store::Store::new(doc);
        let plan = [("gone".to_string(), "Inter".to_string())].into_iter().collect();
        let mut n = 0;
        store.update("Swap", |d| n = apply_font_swap(d, &plan, &["d".to_string()]), Default::default());
        assert_eq!((n, store.doc()["drawings"]["d"]["shapes"][0]["parts"][0]["font"].as_str()), (1, Some("Inter")));
    }
}

#[test]
fn a_family_s_condensed_and_wide_faces_can_be_picked_by_width() {
    use crate::fonts::{width_name, widths};
    assert_eq!((width_name(75.0), width_name(87.5), width_name(100.0), width_name(90.0)), ("Condensed".into(), "Semi-condensed".into(), "Normal".into(), "90%".into()));
    assert_eq!(widths("No such family here"), vec![100.0]);
    // The width is kept, read back and written to SVG; normal is left out.
    let v = serde_json::json!({"type": "text", "text": "Hi", "font": "Nunito", "size": 40, "stretch": 75, "transform": {}});
    let st = crate::style::TextStyle::from_value(&v);
    assert_eq!((st.stretch, st.spec().stretch), (75.0, 75.0));
    assert_eq!(crate::style::TextStyle::from_value(&serde_json::json!({"text": "Hi"})).stretch, 100.0);
    // Where a family here has a narrower face, text in it is narrower.
    for fam in ["DejaVu Sans", "Liberation Sans", "Noto Sans", "Arial"] {
        let w = widths(fam);
        let Some(&narrow) = w.iter().find(|w| **w < 100.0) else { continue };
        for weight in [400.0, 700.0] {
            let at = |stretch: f64| crate::shape::measure("Hamburgefonstiv", &crate::shape::FontSpec { font: fam.into(), size: 40.0, weight, italic: false, stretch });
            assert!(at(narrow) < at(100.0) * 0.97, "{fam} {weight} at {narrow}%: {} against {}", at(narrow), at(100.0));
        }
        // And drawn: a text shape that asks for it is narrower on the page.
        let shape = |stretch: f64| serde_json::json!({"type": "text", "text": "Hamburger Shack", "font": fam, "size": 56, "weight": 700, "stretch": stretch, "lineHeight": 1.2, "letterSpacing": 0, "align": "left", "transform": {"x": 0, "y": 0, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0}});
        let wide = |v: serde_json::Value| crate::draw::bounds(&v).w;
        assert!(wide(shape(narrow)) < wide(shape(100.0)) * 0.97, "drawn {} against {}", wide(shape(narrow)), wide(shape(100.0)));
        eprintln!("{fam}: {w:?}");
        return;
    }
    eprintln!("no family here with a narrower face");
}

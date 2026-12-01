//! The pixel maths held to what today's TypeScript does (`test/native/pixel.gen.test.ts` writes `native/goldens/pixel/units.json.gz`).

use fl_pixel::dither::*;
use fl_pixel::ink::*;
use fl_pixel::palette::*;
use fl_pixel::px::*;
use fl_pixel::raster::*;
use fl_pixel::spray::*;
use fl_pixel::thick::*;
use serde_json::{json, Value};
use std::io::Read;

fn golden() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixel/units.json.gz");
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()
}

fn ints(v: &Value) -> Vec<i64> {
    nums(v).iter().map(|x| *x as i64).collect()
}

fn flat(pts: &[Px]) -> Vec<i64> {
    pts.iter().flat_map(|p| [p.x, p.y]).collect()
}

fn rec(f: impl FnOnce(Plot)) -> Vec<i64> {
    let mut out = Vec::new();
    f(&mut |x, y| out.extend([x, y]));
    out
}

fn pts(v: &Value) -> Vec<Pt> {
    nums(v).chunks(2).map(|c| Pt { x: c[0], y: c[1] }).collect()
}

fn thick(v: &Value) -> Option<Thickness> {
    v.as_object().map(|o| Thickness { size: o["size"].as_i64().unwrap(), shape: BrushShape::of(o["shape"].as_str().unwrap()) })
}

fn b(v: &Value) -> bool {
    v.as_bool().unwrap()
}

#[test]
fn lines_and_clean_lines() {
    let g = golden();
    for c in g["bresenham"].as_array().unwrap() {
        let i = ints(&c["in"]);
        assert_eq!(flat(&bresenham(i[0], i[1], i[2], i[3])), ints(&c["out"]), "bresenham {i:?}");
    }
    for c in g["plotLine"].as_array().unwrap() {
        let i = ints(&c["in"]);
        assert_eq!(rec(|p| plot_line(i[0], i[1], i[2], i[3], p)), ints(&c["out"]));
    }
    for c in g["pixelLine"].as_array().unwrap() {
        let i = ints(&c["in"]);
        assert_eq!(flat(&pixel_line(i[0], i[1], i[2], i[3], true)), ints(&c["out"]), "pixelLine {i:?}");
    }
    for c in g["cleanLine"].as_array().unwrap() {
        let (a, bb) = (ints(&c["a"]), ints(&c["b"]));
        let r = snap_clean_line(px(a[0], a[1]), px(bb[0], bb[1]));
        assert_eq!(vec![r.x, r.y], ints(&c["out"]), "clean {a:?} {bb:?}");
    }
}

#[test]
fn rectangles_ellipses_and_polygons() {
    let g = golden();
    for c in g["rect"].as_array().unwrap() {
        let i = &c["in"];
        let n = ints(&json!(i.as_array().unwrap()[..4]));
        assert_eq!(rec(|p| plot_rect(n[0], n[1], n[2], n[3], b(&i[4]), p)), ints(&c["out"]), "rect {i}");
    }
    for c in g["rectInside"].as_array().unwrap() {
        let i = ints(&c["in"]);
        assert_eq!(rec(|p| plot_rect_inside(i[0], i[1], i[2], i[3], p)), ints(&c["out"]));
    }
    for c in g["ellipse"].as_array().unwrap() {
        let i = ints(&c["in"]);
        let (mut edge, mut fill) = (Vec::new(), Vec::new());
        plot_ellipse(i[0], i[1], i[2], i[3], &mut |x, y| edge.extend([x, y]), Some(&mut |x, y| fill.extend([x, y])));
        assert_eq!(edge, ints(&c["edge"]), "ellipse edge {i:?}");
        assert_eq!(fill, ints(&c["fill"]), "ellipse fill {i:?}");
    }
    for c in g["dragBox"].as_array().unwrap() {
        let i = c["in"].as_array().unwrap();
        let n: Vec<i64> = i[..4].iter().map(|v| v.as_i64().unwrap()).collect();
        let (p, q) = drag_box(px(n[0], n[1]), px(n[2], n[3]), b(&i[4]), b(&i[5]));
        assert_eq!(vec![p.x, p.y, q.x, q.y], ints(&c["out"]));
    }
    for c in g["polygon"].as_array().unwrap() {
        let p = pts(&c["pts"]);
        let closed = b(&c["closed"]);
        let (mut edge, mut fill) = (Vec::new(), Vec::new());
        plot_polygon(&p, closed, Some(&mut |x, y| edge.extend([x, y])), Some(&mut |x, y| fill.extend([x, y])));
        assert_eq!(edge, ints(&c["edge"]), "polygon edge");
        assert_eq!(fill, ints(&c["fill"]), "polygon fill");
        if closed {
            assert_eq!(flat(&covered_cells(&p)), ints(&c["covered"]));
        }
    }
    for c in g["edgeRing"].as_array().unwrap() {
        let cells = covered_cells(&pts(&c["pts"]));
        assert_eq!(flat(&edge_ring(&cells, c["depth"].as_i64().unwrap())), ints(&c["out"]), "ring");
    }
}

#[test]
fn thick_outlines() {
    let g = golden();
    for c in g["thickLine"].as_array().unwrap() {
        let i = ints(&c["in"]);
        assert_eq!(rec(|p| plot_thick_line(i[0], i[1], i[2], i[3], thick(&c["t"]), p)), ints(&c["out"]), "thick line {i:?} {}", c["t"]);
    }
    for c in g["thickRect"].as_array().unwrap() {
        let i = ints(&c["in"]);
        let (mut edge, mut fill) = (Vec::new(), Vec::new());
        plot_thick_rect(i[0], i[1], i[2], i[3], thick(&c["t"]), &mut |x, y| edge.extend([x, y]), Some(&mut |x, y| fill.extend([x, y])));
        assert_eq!(edge, ints(&c["edge"]), "thick rect edge {i:?} {}", c["t"]);
        assert_eq!(fill, ints(&c["fill"]), "thick rect fill {i:?} {}", c["t"]);
    }
    for c in g["thickEllipse"].as_array().unwrap() {
        let i = ints(&c["in"]);
        let (mut edge, mut fill) = (Vec::new(), Vec::new());
        plot_thick_ellipse(i[0], i[1], i[2], i[3], thick(&c["t"]), &mut |x, y| edge.extend([x, y]), Some(&mut |x, y| fill.extend([x, y])));
        assert_eq!(edge, ints(&c["edge"]), "thick ellipse edge {i:?} {}", c["t"]);
        assert_eq!(fill, ints(&c["fill"]), "thick ellipse fill {i:?} {}", c["t"]);
    }
    for c in g["thickPolygon"].as_array().unwrap() {
        let p = pts(&c["pts"]);
        let closed = b(&c["closed"]);
        let (mut edge, mut fill) = (Vec::new(), Vec::new());
        let mut fill_fn = |x, y| fill.extend([x, y]);
        plot_thick_polygon(&p, closed, thick(&c["t"]), &mut |x, y| edge.extend([x, y]), if closed { Some(&mut fill_fn) } else { None });
        assert_eq!(edge, ints(&c["edge"]), "thick polygon edge {} {}", c["pts"], c["t"]);
        assert_eq!(fill, ints(&c["fill"]), "thick polygon fill");
    }
    for c in g["cornerStroke"].as_array().unwrap() {
        let p = pts(&c["pts"]);
        let got = rec(|pl| plot_corner_stroke(&p, b(&c["closed"]), c["size"].as_f64().unwrap(), pl, MITER_LIMIT));
        assert_eq!(got, ints(&c["out"]), "corner stroke {} {}", c["pts"], c["size"]);
    }
    for c in g["insetBox"].as_array().unwrap() {
        let i = ints(&c["in"]);
        let want = if c["out"].is_null() { None } else { Some(ints(&c["out"])) };
        assert_eq!(inset_box(i[0], i[1], i[2], i[3], i[4]).map(|t| vec![t.0, t.1, t.2, t.3]), want);
    }
    for c in g["reach"].as_array().unwrap() {
        let (before, after) = brush_reach(c["size"].as_i64().unwrap());
        assert_eq!((before, after), (c["out"]["before"].as_i64().unwrap(), c["out"]["after"].as_i64().unwrap()));
    }
    for c in g["clampOutline"].as_array().unwrap() {
        assert_eq!(clamp_outline(c["in"].as_f64()), c["out"].as_i64().unwrap(), "clamp {}", c["in"]);
    }
    for c in g["outlineThickness"].as_array().unwrap() {
        let i = c["in"].as_array().unwrap();
        let got = outline_thickness(b(&i[0]), i[1].as_f64().unwrap(), BrushShape::Round);
        assert_eq!(got, thick(&c["out"]));
    }
}

#[test]
fn brushes_perfect_lines_mirrors_and_the_camera() {
    let g = golden();
    for c in g["brushSpans"].as_array().unwrap() {
        let got: Vec<i64> = brush_spans(c["size"].as_f64().unwrap(), BrushShape::of(c["shape"].as_str().unwrap())).iter().flat_map(|s| [s.y, s.x0, s.x1]).collect();
        assert_eq!(got, ints(&c["out"]), "spans {} {}", c["size"], c["shape"]);
    }
    for c in g["throughCamera"].as_array().unwrap() {
        let i = nums(&c["in"]);
        assert_eq!(pixel_size_through_camera(i[0], i[1]), c["out"].as_i64().unwrap(), "camera {i:?}");
    }
    for c in g["pixelPerfect"].as_array().unwrap() {
        let p: Vec<Px> = ints(&c["in"]).chunks(2).map(|c| px(c[0], c[1])).collect();
        assert_eq!(flat(&pixel_perfect(&p)), ints(&c["out"]));
    }
    for c in g["mirror"].as_array().unwrap() {
        let m = make_mirror(Symmetry::of(c["mode"].as_str().unwrap()), c["w"].as_u64().unwrap() as usize, c["h"].as_u64().unwrap() as usize, c["ax"].as_f64(), c["ay"].as_f64());
        let at = ints(&c["at"]);
        let got: Vec<i64> = mirror_points(&m, at[0], at[1]).iter().flat_map(|p| [p.0, p.1]).collect();
        assert_eq!(got, ints(&c["out"]), "mirror {c}");
    }
}

#[test]
fn dither_and_spray() {
    let g = golden();
    for c in g["ditherOn"].as_array().unwrap() {
        let p = DitherPattern::of(c["id"].as_str().unwrap()).unwrap();
        for (j, row) in c["rows"].as_array().unwrap().iter().enumerate() {
            let got: String = (0..17).map(|i| if dither_on(p, i - 4, j as i64 - 4) { '1' } else { '0' }).collect();
            assert_eq!(got, row.as_str().unwrap(), "dither {}", c["id"]);
        }
    }
    for c in g["gradientThreshold"].as_array().unwrap() {
        let s = GradientDither::of(c["id"].as_str().unwrap()).unwrap();
        for (k, want) in nums(&c["out"]).iter().enumerate() {
            let got = gradient_threshold(s, (k % 12) as i64 - 3, (k / 12) as i64 - 3);
            assert!((got - want).abs() < 1e-12, "threshold {} {k}: {got} vs {want}", c["id"]);
        }
    }
    for c in g["spray"].as_array().unwrap() {
        let i = nums(&c["in"]);
        let got = flat(&spray_cells(i[0] as i64, i[1] as i64, i[2], i[3], &mut seeded(i[4] as u32)));
        assert_eq!(got, ints(&c["out"]), "spray {i:?}");
    }
}

fn pal(v: &Value) -> Palette {
    Palette::from_json(v).unwrap()
}

#[test]
fn palette_sums() {
    let g = golden();
    let p = &g["palette"];
    let (pa, pb) = (pal(&p["pal"]), pal(&p["palA"]));
    let rgb = pa.rgb();
    assert_eq!(rgb.iter().map(|v| *v as i64).collect::<Vec<_>>(), ints(&p["rgb"]));
    assert_eq!(pb.alpha().iter().map(|v| *v as i64).collect::<Vec<_>>(), ints(&p["alpha"]));
    for c in p["distance"].as_array().unwrap() {
        let i = ints(&c["in"]);
        assert_eq!(colour_distance(i[0] as i32, i[1] as i32, i[2] as i32, 90, 40, 200) as i64, c["d"].as_i64().unwrap());
        assert_eq!(nearest_index(&rgb, i[0] as u8, i[1] as u8, i[2] as u8), c["near"].as_i64().unwrap(), "near {i:?}");
        assert_eq!(exact_index(&rgb, i[0] as u8, i[1] as u8, i[2] as u8), c["exact"].as_i64().unwrap());
    }
    for c in p["rampOf"].as_array().unwrap() {
        let (s, e) = ramp_of(&pa, c["i"].as_u64().unwrap() as usize);
        assert_eq!(vec![s as i64, e as i64], ints(&c["out"]));
    }
    let r: Vec<i64> = ramps(&pa).iter().flat_map(|(s, e)| [*s as i64, *e as i64]).collect();
    let want: Vec<i64> = p["ramps"].as_array().unwrap().iter().flat_map(|x| ints(x)).collect();
    assert_eq!(r, want);
    for c in p["shade"].as_array().unwrap() {
        assert_eq!(shade_step(&pa, &rgb, c["i"].as_u64().unwrap() as usize, b(&c["lighter"])) as i64, c["out"].as_i64().unwrap());
    }
    for c in p["luma"].as_array().unwrap() {
        let i = nums(&c["in"]);
        assert!((luma(i[0], i[1], i[2]) - c["out"].as_f64().unwrap()).abs() < 1e-9);
    }
    let rd = &p["reduce"];
    let src: Vec<u8> = ints(&rd["src"]).iter().map(|v| *v as u8).collect();
    let (out, ch) = reduce_to_palette(&src, &rgb, None);
    assert_eq!((out.iter().map(|v| *v as i64).collect::<Vec<_>>(), ch as i64), (ints(&rd["a"]["pixels"]), rd["a"]["changed"].as_i64().unwrap()));
    let (out, ch) = reduce_to_palette(&src, &pb.rgb(), Some(&pb.alpha()));
    assert_eq!((out.iter().map(|v| *v as i64).collect::<Vec<_>>(), ch as i64), (ints(&rd["b"]["pixels"]), rd["b"]["changed"].as_i64().unwrap()));
    for c in p["snap"].as_array().unwrap() {
        let i: Vec<u8> = ints(&c["in"]).iter().map(|v| *v as u8).collect();
        let i = [i[0], i[1], i[2], i[3]];
        let o = |v: &Value| ints(v).iter().map(|x| *x as u8).collect::<Vec<_>>();
        assert_eq!(snap_to_palette(i, &pa).to_vec(), o(&c["out"]));
        assert_eq!(snap_to_palette(i, &pb).to_vec(), o(&c["outA"]));
    }
    for c in p["insert"].as_array().unwrap() {
        assert_eq!(insert_colour(&pal(&c["p"]), c["c"].as_str().unwrap(), c["at"].as_i64().unwrap()).to_json(), c["out"], "insert {c}");
    }
    for c in p["remove"].as_array().unwrap() {
        assert_eq!(remove_colour(&pal(&c["p"]), c["i"].as_u64().unwrap() as usize).to_json(), c["out"], "remove {c}");
    }
    for c in p["move"].as_array().unwrap() {
        assert_eq!(move_colour(&pal(&c["p"]), c["from"].as_u64().unwrap() as usize, c["to"].as_i64().unwrap()).to_json(), c["out"], "move {c}");
    }
    for c in p["toggle"].as_array().unwrap() {
        assert_eq!(toggle_ramp_start(&pal(&c["p"]), c["i"].as_u64().unwrap() as usize).to_json(), c["out"], "toggle {c}");
    }
    for c in p["makeRamp"].as_array().unwrap() {
        let got = make_ramp(c["c"].as_str().unwrap(), c["n"].as_u64().unwrap() as usize);
        let want: Vec<String> = c["out"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        assert_eq!(got, want, "ramp {c}");
    }
}

#[test]
fn inks() {
    let g = golden();
    let (pa, pb) = (pal(&g["palette"]["pal"]), pal(&g["palette"]["palA"]));
    let px_: [[u8; 4]; 10] = [[0, 0, 0, 0], [0, 0, 0, 255], [68, 68, 68, 255], [136, 136, 136, 255], [204, 204, 204, 255], [255, 0, 0, 255], [170, 0, 0, 128], [1, 2, 3, 255], [85, 0, 0, 255], [17, 34, 51, 0]];
    let make = |name: &str| -> (Ink, i64) {
        let solid = [200, 30, 40, 255];
        match name {
            "solid" => (Ink::solid(solid), 8),
            "shade-light" => (Ink::shade(&pa, true), 8),
            "shade-dark" => (Ink::shade(&pa, false), 8),
            "dither-nofill" => (Ink::dither(DitherPattern::Checker, [10, 20, 30, 255], None), 11),
            "locked-solid" => (Ink::locked(Ink::solid(solid), &pa), 8),
            "locked-clear" => (Ink::locked(Ink::solid([0, 0, 0, 0]), &pa), 8),
            "locked-alpha" => (Ink::locked(Ink::solid([30, 60, 200, 255]), &pb), 8),
            n => (Ink::dither(DitherPattern::of(n.strip_prefix("dither-").unwrap()).unwrap(), [10, 20, 30, 255], Some([250, 240, 230, 255])), 11),
        }
    };
    for c in g["inks"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let (mut ink, w) = make(name);
        for (i, want) in c["out"].as_array().unwrap().iter().enumerate() {
            let x = (i as i64 * 3) % w;
            let y = if i % 4 == 0 { -(i as i64) } else { i as i64 };
            let got = ink.colour(x, y, px_[i]).map(|c| json!(c.to_vec())).unwrap_or(Value::Null);
            assert_eq!(&got, want, "ink {name} pixel {i}");
        }
    }
}

#[test]
fn palette_files() {
    use fl_pixel::palette_io::*;
    let g = golden();
    let f = &g["paletteFiles"];
    let said = |r: Result<Palette, String>| match r {
        Ok(p) => json!({"ok": {"name": p.name, "colors": p.colors}}),
        Err(e) => json!({"error": e}),
    };
    for c in f["parse"].as_array().unwrap() {
        let got = said(parse_palette_file(c["name"].as_str().unwrap(), c["text"].as_str().unwrap()));
        assert_eq!(got, c["out"], "parse {}", c["name"]);
    }
    assert_eq!(said(parse_gpl("GIMP Palette\n1 2 3", "F")), f["gpl"]);
    assert_eq!(said(parse_hex_list("ff00ff", "H")), f["hexList"]);
    assert_eq!(said(parse_jasc_pal("JASC-PAL\n0100\n2\n1 2 3\n4 5 6", "J")), f["jasc"]);
    let w = &f["write"];
    let p = pal(&w["p"]);
    assert_eq!(to_gpl(&p), w["gpl"].as_str().unwrap());
    assert_eq!(to_hex_list(&p), w["hex"].as_str().unwrap());
    assert_eq!(to_jasc_pal(&p), w["pal"].as_str().unwrap());
    assert_eq!(to_gpl(&Palette::new("One", &["#010203"], &[])), w["gplOne"].as_str().unwrap());
    for c in f["sort"].as_array().unwrap() {
        let keys: Vec<u32> = ints(&c["in"]).iter().map(|v| *v as u32).collect();
        assert_eq!(sort_for_ramps(&keys).iter().map(|v| *v as i64).collect::<Vec<_>>(), ints(&c["out"]));
    }
}

fn b64(v: &Value) -> Vec<u8> {
    // The generator writes base64; a tiny decoder keeps this crate free of one.
    let t = v.as_str().unwrap();
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let mut out = Vec::new();
    let bytes: Vec<u8> = t.bytes().filter(|c| *c != b'=').collect();
    for ch in bytes.chunks(4) {
        let n = ch.iter().fold(0u32, |a, &c| (a << 6) | val(c) as u32) << (6 * (4 - ch.len()));
        out.push((n >> 16) as u8);
        if ch.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if ch.len() > 3 {
            out.push(n as u8);
        }
    }
    out
}

fn mask_of(v: &Value) -> fl_pixel::mask::Mask {
    fl_pixel::mask::Mask { width: v["w"].as_u64().unwrap() as usize, height: v["h"].as_u64().unwrap() as usize, bits: b64(&v["bits"]), soft: if v["soft"].is_null() { None } else { Some(b64(&v["soft"])) } }
}

#[test]
fn selections() {
    use fl_pixel::mask::*;
    use fl_pixel::transform::*;
    let g = golden();
    let m = &g["masks"];
    let (w, h) = (m["W"].as_u64().unwrap() as usize, m["H"].as_u64().unwrap() as usize);
    for c in m["rects"].as_array().unwrap() {
        let i = ints(&c["in"]);
        assert_eq!(rect_mask(w, h, i[0], i[1], i[2], i[3]), mask_of(&c["out"]), "rect {i:?}");
    }
    for c in m["polys"].as_array().unwrap() {
        let pts: Vec<(f64, f64)> = c["pts"].as_array().unwrap().iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect();
        assert_eq!(polygon_mask(w, h, &pts), mask_of(&c["out"]), "polygon {}", c["pts"]);
    }
    let flat = b64(&m["pix"]["flat"]);
    let pic = b64(&m["pix"]["pic"]);
    for (key, px) in [("wands", &flat), ("wandPic", &pic)] {
        for c in m[key].as_array().unwrap() {
            let i = c["in"].as_array().unwrap();
            let got = wand_mask(px, w, h, i[0].as_i64().unwrap(), i[1].as_i64().unwrap(), i[2].as_f64().unwrap(), i[3].as_bool().unwrap());
            assert_eq!(got, mask_of(&c["out"]), "wand {i:?}");
        }
    }
    let op = |s: &str| match s {
        "add" => SelectOp::Add,
        "subtract" => SelectOp::Subtract,
        "intersect" => SelectOp::Intersect,
        _ => SelectOp::Replace,
    };
    for c in m["combos"].as_array().unwrap() {
        let a = if c["a"].is_null() { None } else { Some(mask_of(&c["a"])) };
        assert_eq!(combine_masks(a.as_ref(), mask_of(&c["b"]), op(c["op"].as_str().unwrap())), mask_of(&c["out"]), "combine {}", c["op"]);
    }
    let b = mask_of(&m["combos"][0]["b"]);
    for c in m["shifts"].as_array().unwrap() {
        let i = ints(&c["in"]);
        assert_eq!(shift_mask(&b, i[0], i[1]), mask_of(&c["out"]), "shift {i:?}");
    }
    let p = &m["pix"];
    let sel = mask_of(&p["mask"]);
    assert_eq!(mask_count(&sel) as i64, p["count"].as_i64().unwrap());
    let bd = mask_bounds(&sel).unwrap();
    assert_eq!(vec![bd.x0, bd.y0, bd.x1, bd.y1], vec![p["bounds"]["x0"].as_i64().unwrap(), p["bounds"]["y0"].as_i64().unwrap(), p["bounds"]["x1"].as_i64().unwrap(), p["bounds"]["y1"].as_i64().unwrap()]);
    assert_eq!(invert_mask(&sel), mask_of(&p["invert"]));
    let edges: Vec<f64> = mask_edges(&sel).iter().flat_map(|e| [e.0, e.1, e.2, e.3]).collect();
    assert_eq!(edges, nums(&p["edges"]));
    assert_eq!(extract_pixels(&pic, &sel), b64(&p["extract"]));
    assert_eq!(clear_pixels(&pic, &sel), b64(&p["clear"]));
    assert_eq!(clip_to_mask(&flat, &pic, &sel), b64(&p["clip"]));
    for c in p["overlay"].as_array().unwrap() {
        let i = ints(&c["in"]);
        assert_eq!(overlay_pixels(&pic, &extract_pixels(&pic, &sel), w, h, i[0], i[1]), b64(&c["out"]), "overlay {i:?}");
    }
    assert_eq!(flip_h(&pic, w, h, Around::Content), b64(&p["flipsAround"][0]));
    assert_eq!(flip_v(&pic, w, h, Around::Content), b64(&p["flipsAround"][1]));
    for c in p["flipSel"].as_array().unwrap() {
        let (px, mk) = flip_in_selection(&pic, &sel, c["d"] == "h").unwrap();
        assert_eq!(px, b64(&c["pixels"]), "flip {}", c["d"]);
        assert_eq!(mk, mask_of(&c["mask"]));
    }
}

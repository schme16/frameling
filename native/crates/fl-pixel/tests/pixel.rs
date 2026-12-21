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
    // The golden's pixelPerfect walks were the old rule, which dropped every elbow at once; pixel_perfect_* below hold today's.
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

fn rgba(v: &Value) -> [u8; 4] {
    let n = ints(v);
    [n[0] as u8, n[1] as u8, n[2] as u8, n[3] as u8]
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn gradients_work_out_the_same_positions_ramps_and_colours() {
    use fl_pixel::gradient::*;
    let g = &golden()["gradient"];
    for c in g["position"].as_array().unwrap() {
        let shape = GradientShape::of(c["shape"].as_str().unwrap());
        let l = nums(&c["line"]);
        let line = GradientLine { x0: l[0], y0: l[1], x1: l[2], y1: l[3] };
        for (i, want) in nums(&c["out"]).iter().enumerate() {
            let (x, y) = ((i % 12) as i64 * 2 - 2, (i / 12) as i64 * 2 - 2);
            let got = gradient_position(shape, &line, x, y);
            assert!(close(got, *want), "position {shape:?} {l:?} at {x},{y}: {got} vs {want}");
        }
    }
    for c in g["ramps"].as_array().unwrap() {
        let r = palette_ramp(rgba(&c["a"]), rgba(&c["b"]), &strs(&c["colors"]));
        let want = &c["out"];
        let wc: Vec<[u8; 4]> = want["colors"].as_array().unwrap().iter().map(rgba).collect();
        assert_eq!(r.colors, wc, "ramp colours {c}");
        let wa = nums(&want["at"]);
        assert_eq!(r.at.len(), wa.len());
        for (a, b) in r.at.iter().zip(&wa) {
            assert!(close(*a, *b), "ramp stops {c}");
        }
    }
    for c in g["mixes"].as_array().unwrap() {
        assert_eq!(mix_colors(rgba(&c["a"]), rgba(&c["b"]), c["t"].as_f64().unwrap()).to_vec(), ints(&c["out"]).iter().map(|x| *x as u8).collect::<Vec<_>>(), "mix {c}");
    }
    for c in g["rampFors"].as_array().unwrap() {
        let spec = GradientSpec {
            shape: GradientShape::Linear,
            line: GradientLine { x0: 0.0, y0: 0.0, x1: 1.0, y1: 0.0 },
            from: [255, 0, 0, 255],
            to: [0, 0, 0, 255],
            colours: GradientColours::of(c["colours"].as_str().unwrap()),
            dither: fl_pixel::dither::GradientDither::Classic,
            palette: strs(&c["palette"]),
            painted_only: false,
            keep_under: false,
        };
        let r = spec.ramp();
        let wc: Vec<[u8; 4]> = c["out"]["colors"].as_array().unwrap().iter().map(rgba).collect();
        assert_eq!(r.colors, wc, "ramp for {c}");
    }
    for c in g["ramp"].as_array().unwrap() {
        let r = palette_ramp([255, 0, 0, 255], [0, 0, 0, 255], &strs(&json!(["#000000", "#444444", "#888888", "#cccccc", "#ff0000", "#aa0000", "#550000", "#ffcc00", "#00aa44", "#2255ff", "#ffffff"])));
        for (k, thr) in [0.1, 0.5, 0.9].iter().enumerate() {
            assert_eq!(ramp_colour(&r, c["t"].as_f64().unwrap(), *thr), rgba(&c["out"][k]), "ramp colour {c}");
        }
    }
    let px: [[u8; 4]; 4] = [[0, 0, 0, 0], [10, 20, 30, 255], [255, 255, 255, 128], [200, 40, 40, 255]];
    for c in g["inks"].as_array().unwrap() {
        let s = &c["spec"];
        let l = nums(&s["line"]);
        let spec = GradientSpec {
            shape: GradientShape::of(s["shape"].as_str().unwrap()),
            line: GradientLine { x0: l[0], y0: l[1], x1: l[2], y1: l[3] },
            from: rgba(&s["from"]),
            to: rgba(&s["to"]),
            colours: GradientColours::of(s["colours"].as_str().unwrap()),
            dither: fl_pixel::dither::GradientDither::of(s["dither"].as_str().unwrap()).unwrap(),
            palette: strs(&s["palette"]),
            painted_only: s["paintedOnly"].as_bool().unwrap(),
            keep_under: false,
        };
        let mut ink = Ink::gradient(spec);
        let mut i = 0;
        let want = c["out"].as_array().unwrap();
        let mut y = -2;
        while y < 14 {
            let mut x = -2;
            while x < 20 {
                let base = px[((x + y + 40) as usize) % px.len()];
                let got = ink.colour(x, y, base);
                let w = &want[i];
                match (got, w.is_null()) {
                    (None, true) => {}
                    (Some(g), false) => assert_eq!(g, rgba(w), "ink {s} at {x},{y}"),
                    (g, _) => panic!("ink {s} at {x},{y}: {g:?} vs {w}"),
                }
                i += 1;
                x += 3;
            }
            y += 3;
        }
        assert_eq!(i, want.len());
    }
}

#[test]
fn the_pixel_zoom_keys_make_each_art_pixel_the_size_they_say() {
    let g = &golden()["artZoom"];
    assert_eq!(ART_ZOOM_PRESETS.iter().map(|p| *p as i64).collect::<Vec<_>>(), [100, 200, 400, 800, 1600, 3200]);
    for c in g.as_array().unwrap() {
        assert!(close(zoom_for_art_percent(c["percent"].as_f64().unwrap(), c["pixel"].as_f64().unwrap()), c["out"].as_f64().unwrap()), "{c}");
    }
}

#[test]
fn picture_colours_are_picked_the_same_way() {
    use fl_pixel::palette_io::palette_from_pixels;
    use fl_pixel::quantise::*;
    let g = &golden()["quantise"];
    // The same steady run of numbers the generator makes pictures from.
    fn lcg(seed: u32) -> impl FnMut() -> u32 {
        let mut x = seed;
        move || {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            x
        }
    }
    let centres: [[i32; 3]; 8] = [[200, 40, 40], [40, 200, 60], [40, 60, 220], [240, 220, 40], [20, 20, 20], [250, 250, 250], [120, 70, 30], [200, 100, 220]];
    let make = |kind: &str, n: usize, seed: u32| -> Vec<u8> {
        let mut r = lcg(seed);
        let mut out = Vec::with_capacity(n * 4);
        for i in 0..n {
            let (rgb, a): ([i32; 3], u8) = match kind {
                "noise" => {
                    let x = r();
                    ([((x >> 24) & 255) as i32, ((x >> 16) & 255) as i32, ((x >> 8) & 255) as i32], 255)
                }
                "clusters" => {
                    let x = r();
                    let c = centres[(x >> 29) as usize];
                    let v = |k: usize| (c[k] + ((x >> (k * 5)) & 31) as i32 - 16).clamp(0, 255);
                    ([v(0), v(1), v(2)], 255)
                }
                "steps" => {
                    let k = ((i * 239) & 0xffffff) as i32;
                    ([(k >> 16) & 255, (k >> 8) & 255, k & 255], 255)
                }
                "few" => (centres[(r() >> 29) as usize], 255),
                "see-through" => {
                    let x = r();
                    ([((x >> 24) & 255) as i32, ((x >> 16) & 255) as i32, ((x >> 8) & 255) as i32], [0, 127, 128][i % 3])
                }
                _ => ([1, 2, 3], 0),
            };
            out.extend([rgb[0] as u8, rgb[1] as u8, rgb[2] as u8, a]);
        }
        out
    };
    for c in g["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let px = make(c["kind"].as_str().unwrap(), c["n"].as_u64().unwrap() as usize, c["seed"].as_u64().unwrap() as u32);
        let t = table_of(&px);
        assert_eq!((t.exact, t.solid, t.keys.len() as u64), (b(&c["exact"]), c["solid"].as_u64().unwrap(), c["distinct"].as_u64().unwrap()), "{name} table");
        let head: Vec<u32> = t.keys.iter().take(60).copied().collect();
        assert_eq!(head.iter().map(|k| *k as i64).collect::<Vec<_>>(), ints(&c["head"]), "{name} most used colours");
        assert_eq!(t.weights.iter().take(60).copied().collect::<Vec<_>>(), nums(&c["headWeights"]), "{name} weights");
        assert_eq!(t.weights.iter().sum::<f64>(), c["weightSum"].as_f64().unwrap(), "{name} weight sum");
        assert_eq!(t.keys.iter().map(|k| (*k % 1000003) as f64).sum::<f64>(), c["keySum"].as_f64().unwrap(), "{name} key sum");
        for p in c["picks"].as_array().unwrap() {
            let got = pick_colours(&t, p["max"].as_u64().unwrap() as usize);
            assert_eq!(got.iter().map(|k| *k as i64).collect::<Vec<_>>(), ints(&p["out"]), "{name} pick {}", p["max"]);
        }
        for p in c["palette"].as_array().unwrap() {
            let max = p["max"].as_u64().unwrap() as usize;
            match palette_from_pixels(&px, "From image", max) {
                Ok(q) => assert_eq!(q.to_json(), p["out"], "{name} palette {max}"),
                Err(e) => assert_eq!(e, p["error"].as_str().unwrap()),
            }
        }
    }
    let mut h = Histogram::new();
    let px = make("clusters", 6000, 21);
    for chunk in px.chunks(4096) {
        h.add(chunk);
    }
    assert_eq!(h.table().keys.iter().map(|k| *k as i64).collect::<Vec<_>>(), ints(&g["chunks"]["keys"]), "counting in chunks is counting in one go");
    for c in g["clamp"].as_array().unwrap() {
        let v = if c["in"] == "nan" { f64::NAN } else { c["in"].as_f64().unwrap() };
        assert_eq!(clamp_colours(v, DEFAULT_COLOURS) as i64, c["out"].as_i64().unwrap(), "{c}");
    }
}

#[test]
fn adobe_swatch_files_read_the_same() {
    use fl_pixel::ase::*;
    let g = &golden()["swatches"];
    let b64 = |s: &str| {
        let mut out = Vec::new();
        let (mut acc, mut bits) = (0u32, 0);
        for c in s.bytes().filter(|c| *c != b'=') {
            let v = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                _ => 63,
            } as u32;
            acc = (acc << 6) | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push(((acc >> bits) & 255) as u8);
            }
        }
        out
    };
    for c in g.as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let bytes = b64(c["bytes"].as_str().unwrap());
        match parse_adobe_swatches(&bytes, "File") {
            Ok(r) => {
                let w = &c["ok"];
                assert_eq!(r.palette.to_json(), w["palette"], "{name} palette");
                assert_eq!((r.total as i64, r.cut as i64, r.skipped as i64, r.groups as i64), (w["total"].as_i64().unwrap(), w["cut"].as_i64().unwrap(), w["skipped"].as_i64().unwrap(), w["groups"].as_i64().unwrap()), "{name} counts");
            }
            Err(e) => assert_eq!(e, c["error"].as_str().unwrap(), "{name}"),
        }
    }
    assert!(is_adobe_swatches(b"ASEF\0\x01\0\0\0\0\0\0"));
    assert!(!is_adobe_swatches(b"ASEF"));
}

#[test]
fn selection_edges_grow_shrink_and_feather_the_same() {
    use fl_pixel::mask::*;
    let g = &golden()["masks"];
    let (bw, bh) = (g["BW"].as_u64().unwrap() as usize, g["BH"].as_u64().unwrap() as usize);
    let bases: Vec<(&str, Mask)> = vec![
        ("box", rect_mask(bw, bh, 5, 4, 20, 14)),
        ("lasso", polygon_mask(bw, bh, &[(3.0, 3.0), (22.5, 2.2), (27.0, 18.0), (10.0, 20.0), (8.0, 9.0)])),
        ("edge-touching", rect_mask(bw, bh, 0, 0, 12, bh as i64 - 1)),
        ("two", combine_masks(Some(&rect_mask(bw, bh, 2, 2, 8, 8)), rect_mask(bw, bh, 12, 6, 24, 16), SelectOp::Add)),
        ("soft", feather_mask(&rect_mask(bw, bh, 6, 5, 22, 15), 6.0)),
    ];
    let cases = g["edges"].as_array().unwrap();
    assert_eq!(cases.len(), 5 * 11 * 3);
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let m = &bases.iter().find(|b| b.0 == name).unwrap().1;
        let r = c["r"].as_f64().unwrap();
        let way = c["way"].as_str().unwrap();
        let got = match way {
            "grow" => grow_mask(m, r),
            "shrink" => grow_mask(m, -r),
            _ => feather_mask(m, r),
        };
        let want = &c["out"];
        assert_eq!(got.bits, b64(&want["bits"]), "{name} {way} {r} bits");
        match (&got.soft, want["soft"].as_str()) {
            (None, None) => {}
            (Some(s), Some(w)) => assert_eq!(*s, b64(&json!(w)), "{name} {way} {r} cover"),
            (g, w) => panic!("{name} {way} {r}: soft {:?} vs {w:?}", g.as_ref().map(|s| s.len())),
        }
    }
}

#[test]
fn saved_pixel_selections_are_written_and_read_as_todays() {
    use fl_pixel::saved::*;
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixel/saved.json");
    let all: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for c in all["covers"].as_array().unwrap() {
        let (w, h) = (c["w"].as_u64().unwrap() as usize, c["h"].as_u64().unwrap() as usize);
        let cover: Vec<u8> = c["cover"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u8).collect();
        let text = c["text"].as_str().unwrap();
        assert_eq!(encode_cover(&cover), text, "{w}x{h}: the text");
        assert_eq!(decode_cover(text, w * h).as_deref(), Some(&cover[..]), "{w}x{h}: read back");
        assert_eq!(decode_cover(text, w * h + 1), None, "{w}x{h}: wrong size");
        let mask = mask_of(&json!({"kind": "pixels", "width": w, "height": h, "cover": text})).unwrap();
        let entry = save_pixels("sel1", "  My   hair  ", &mask);
        assert_eq!(entry, c["entry"], "{w}x{h}: the entry in the file");
        assert_eq!(describe_pixels(&entry), c["described"].as_str().unwrap(), "{w}x{h}: described");
        let want = &c["mask"];
        assert_eq!(base64_of(&mask.bits), want["bits"].as_str().unwrap(), "{w}x{h}: bits");
        assert_eq!(mask.soft.as_ref().map(|s| base64_of(s)), want["soft"].as_str().map(String::from), "{w}x{h}: soft");
    }
    for b in all["bad"].as_array().unwrap() {
        assert_eq!(decode_cover(b["t"].as_str().unwrap(), 3).is_some(), b["ok"].as_bool().unwrap(), "{}", b["t"]);
    }
}

fn base64_of(b: &[u8]) -> String {
    // The same encoder, through a run-free path: bytes as a cover would not do, so spell it out.
    const D: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(D[(n >> 18) as usize & 63] as char);
        out.push(D[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { D[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { D[n as usize & 63] as char } else { '=' });
    }
    out
}

#[test]
fn the_magnetic_lassos_pixel_edges_are_todays() {
    use fl_pixel::edges::*;
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixel/magnetic.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap()).read_to_string(&mut text).unwrap();
    let all: Value = serde_json::from_str(&text).unwrap();
    let pt = |v: &Value| (v["x"].as_f64().unwrap(), v["y"].as_f64().unwrap());
    let opt = |v: &Value| if v.is_null() { None } else { Some(pt(v)) };
    for p in all["pics"].as_array().unwrap() {
        let (w, h) = (p["w"].as_u64().unwrap() as usize, p["h"].as_u64().unwrap() as usize);
        let raw = base64_decode(p["pixels"].as_str().unwrap());
        let e = PixelEdges::new(raw, w, h);
        for (n, v) in p["strengths"].as_array().unwrap().iter().enumerate() {
            let (i, j) = ((n % (w + 1)) as i64, (n / (w + 1)) as i64);
            assert_eq!(e.strength(i, j), v.as_f64().unwrap(), "strength at {i},{j}");
        }
        for s in p["snaps"].as_array().unwrap() {
            assert_eq!(snap_to_vertex(&e, pt(&s["p"]), s["reach"].as_f64().unwrap()), opt(&s["got"]), "snap {s}");
        }
        for wv in p["wires"].as_array().unwrap() {
            let want: Option<Vec<(f64, f64)>> = wv["got"].as_array().map(|a| a.iter().map(pt).collect());
            assert_eq!(wire_along(&e, pt(&wv["a"]), pt(&wv["b"])), want, "wire {} to {}", wv["a"], wv["b"]);
        }
    }
    for s in all["straight"].as_array().unwrap() {
        let pts: Vec<(f64, f64)> = s["pts"].as_array().unwrap().iter().map(pt).collect();
        let want: Vec<(f64, f64)> = s["got"].as_array().unwrap().iter().map(pt).collect();
        assert_eq!(straighten(pts), want);
    }
}

fn base64_decode(t: &str) -> Vec<u8> {
    const D: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let vals: Vec<u8> = t.bytes().filter(|b| *b != b'=').map(|b| D.iter().position(|d| *d == b).unwrap() as u8).collect();
    let mut out = Vec::new();
    for c in vals.chunks(4) {
        let n = c.iter().enumerate().fold(0u32, |a, (i, v)| a | (*v as u32) << (18 - 6 * i));
        out.push((n >> 16) as u8);
        if c.len() > 2 { out.push((n >> 8) as u8); }
        if c.len() > 3 { out.push(n as u8); }
    }
    out
}

#[test]
fn a_brush_picture_from_a_selection_is_todays() {
    use fl_pixel::mask::Mask;
    use fl_pixel::stamp_from::*;
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixel/stamps.json");
    let all: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for c in all["cases"].as_array().unwrap() {
        let (w, h) = (c["w"].as_u64().unwrap() as usize, c["h"].as_u64().unwrap() as usize);
        let pixels = base64_decode(c["pixels"].as_str().unwrap());
        let bits = base64_decode(c["bits"].as_str().unwrap());
        let m = Mask { width: w, height: h, bits, soft: None };
        let got = pixel_stamp_from(&pixels, w, &m, c["keep"].as_bool().unwrap());
        let want = &c["got"];
        match got {
            Ok((st, n)) => {
                assert_eq!(want["ok"], true, "{}", c["name"]);
                assert_eq!(stamp_json(&st), want["stamp"], "{} keep {}", c["name"], c["keep"]);
                assert_eq!(n, want["colourCount"].as_u64().unwrap() as usize, "{}: colours", c["name"]);
                assert_eq!(st.colours.len() > 1, c["hasColours"].as_bool().unwrap(), "{}: hasColours", c["name"]);
                assert_eq!(st.w.max(st.h) as u64, c["size"].as_u64().unwrap(), "{}: brush size", c["name"]);
            }
            Err(why) => {
                assert_eq!(want["ok"], false, "{}", c["name"]);
                assert_eq!(if why == NoStamp::Big { "big" } else { "empty" }, want["why"].as_str().unwrap(), "{}", c["name"]);
            }
        }
    }
}

// fb-brush-anchor: an even brush puts the pointer's pixel in its lower right quarter, as Aseprite and Piskel do; odd ones stay centred.
#[test]
fn an_even_brush_reaches_up_and_left_of_the_pointer() {
    use fl_pixel::px::{brush_spans, brush_spans_at, EvenAnchor};
    let cells = |sp: &[fl_pixel::px::Span]| -> Vec<(i64, i64)> { sp.iter().flat_map(|s| (s.x0..=s.x1).map(move |x| (x, s.y))).collect() };
    let two = cells(&brush_spans_at(2.0, BrushShape::Square, EvenAnchor::LowerRight));
    assert_eq!(two, vec![(-1, -1), (0, -1), (-1, 0), (0, 0)], "2x2: the pointer's pixel (0, 0) is the lower right one");
    let four = cells(&brush_spans_at(4.0, BrushShape::Square, EvenAnchor::LowerRight));
    assert_eq!((four.iter().map(|c| c.0).min(), four.iter().map(|c| c.0).max()), (Some(-2), Some(1)), "4x4 reaches two up and left, one down and right");
    // The old way is still there, and odd sizes and a brush of 1 don't move.
    assert_eq!(brush_spans_at(2.0, BrushShape::Square, EvenAnchor::UpperLeft), brush_spans(2.0, BrushShape::Square));
    for n in [1.0, 3.0, 5.0, 9.0] {
        assert_eq!(brush_spans_at(n, BrushShape::Round, EvenAnchor::LowerRight), brush_spans(n, BrushShape::Round), "size {n}");
    }
    // A round brush keeps its shape, only moved.
    let r = brush_spans_at(6.0, BrushShape::Round, EvenAnchor::LowerRight);
    let o = brush_spans(6.0, BrushShape::Round);
    assert!(r.iter().zip(&o).all(|(a, b)| a.y == b.y - 1 && a.x0 == b.x0 - 1 && a.x1 == b.x1 - 1));
}

// fb-gradient-keep-under: a see-through step of the gradient leaves the pixel under it alone, unless it is told to replace.
#[test]
fn a_see_through_gradient_step_keeps_what_is_underneath() {
    use fl_pixel::gradient::*;
    let spec = |keep: bool| GradientSpec {
        shape: GradientShape::Linear,
        line: GradientLine { x0: 0.0, y0: 0.0, x1: 10.0, y1: 0.0 },
        from: [200, 0, 0, 255],
        to: [0, 0, 200, 0],
        colours: GradientColours::of("blend"),
        dither: fl_pixel::dither::GradientDither::Classic,
        palette: vec![],
        painted_only: false,
        keep_under: keep,
    };
    let under = [10, 20, 30, 255];
    let (kept, replaced) = (spec(true), spec(false));
    let ramp = kept.ramp();
    // At the far end the colour is the see-through one: kept leaves the pixel, replace writes it clear.
    assert_eq!(kept.colour(&ramp, 10, 0, under), None);
    assert_eq!(replaced.colour(&replaced.ramp(), 10, 0, under).map(|c| c[3]), Some(0));
    // Where it is coloured both paint.
    assert!(kept.colour(&ramp, 0, 0, under).is_some());
}

/// Writes the raw pixels of the keep-under picture (`FRAMELING_PICTURE_DIR=dir cargo test -p fl-pixel make_the_gradient_picture -- --ignored`):
/// 64 x 24, RGBA, a striped base with a gradient to a see-through colour over it, kept and replaced.
#[test]
#[ignore]
fn make_the_gradient_picture() {
    use fl_pixel::gradient::*;
    let Ok(dir) = std::env::var("FRAMELING_PICTURE_DIR") else { return };
    let (w, h) = (64usize, 24usize);
    let mut base = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let c: [u8; 4] = if (x / 8 + y / 8) % 2 == 0 { [120, 90, 190, 255] } else { [236, 112, 99, 255] };
            base[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&c);
        }
    }
    for (name, keep) in [("kept", true), ("replaced", false)] {
        let spec = GradientSpec {
            shape: GradientShape::Linear,
            line: GradientLine { x0: 0.0, y0: 0.0, x1: w as f64, y1: 0.0 },
            from: [255, 201, 74, 255],
            to: [255, 201, 74, 0],
            colours: GradientColours::of("two"),
            dither: fl_pixel::dither::GradientDither::Classic,
            palette: vec![],
            painted_only: false,
            keep_under: keep,
        };
        let ramp = spec.ramp();
        let mut out = base.clone();
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                if let Some(c) = spec.colour(&ramp, x as i64, y as i64, [out[i], out[i + 1], out[i + 2], out[i + 3]]) {
                    out[i..i + 4].copy_from_slice(&c);
                }
            }
        }
        std::fs::write(std::path::Path::new(&dir).join(format!("grad-{name}.rgba")), out).unwrap();
    }
}

fn walk(p: &[(i64, i64)]) -> Vec<Px> {
    p.iter().map(|&(x, y)| px(x, y)).collect()
}

/// Steps in a staircase lose their elbows, so a sloping line stays one pixel thick.
#[test]
fn pixel_perfect_drops_the_elbows_of_a_staircase() {
    let got = pixel_perfect(&walk(&[(0, 0), (1, 0), (1, 1), (2, 1), (2, 2), (3, 2)]));
    assert_eq!(got, walk(&[(0, 0), (1, 1), (2, 2), (3, 2)]));
    let got = pixel_perfect(&walk(&[(0, 0), (1, 0), (2, 0), (2, 1), (3, 1), (4, 1)]));
    assert_eq!(got, walk(&[(0, 0), (1, 0), (2, 1), (3, 1), (4, 1)]));
}

/// A line that turns a corner and keeps going keeps its corner pixel, and so does one that ends on the turn or comes back over it.
#[test]
fn pixel_perfect_keeps_a_real_corner() {
    let corner = walk(&[(0, 0), (1, 0), (2, 0), (2, 1), (2, 2)]);
    assert_eq!(pixel_perfect(&corner), corner);
    let ends = walk(&[(0, 0), (1, 0), (1, 1)]);
    assert_eq!(pixel_perfect(&ends), ends);
    let back = walk(&[(0, 0), (1, 0), (1, 1), (1, 0)]);
    assert_eq!(pixel_perfect(&back), back);
}

/// The elbow waits for the next pixel, and is handed back then for a live drawing to take off.
#[test]
fn pixel_perfect_says_which_pixel_it_dropped_once_it_knows() {
    let mut pp = fl_pixel::px::PixelPerfect::new();
    assert_eq!(pp.add(px(0, 0)), None);
    assert_eq!(pp.add(px(1, 0)), None);
    assert_eq!(pp.add(px(1, 1)), None);
    assert_eq!(pp.add(px(2, 1)), Some(px(1, 0)));
}

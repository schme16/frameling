//! raster.rs, flood.rs, trace.rs and pixel_fill.rs held to what today's TypeScript produces
//! (native/goldens/geom/raster, /flood, /trace, /pixel-fill). Masks and pixels are compared exactly; the traced
//! loop vertices within 1e-9 (the soft ones go through f32 on both sides).

mod common;
use common::*;
use fl_geom::flood::flood_spans;
use fl_geom::pixel_fill::*;
use fl_geom::raster::*;
use fl_geom::trace::*;
use serde_json::{Value, json};

const TOL: f64 = 1e-9;

fn bytes(j: &Value) -> Vec<u8> {
    j.as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect()
}
fn num(j: &Value, k: &str) -> usize {
    j[k].as_u64().unwrap() as usize
}
fn rgba(j: &Value) -> Rgba {
    let b = bytes(j);
    [b[0], b[1], b[2], b[3]]
}

#[test]
fn fill_rings_matches() {
    let cs = cases("raster", "fill_rings");
    assert!(cs.len() > 30);
    for (i, c) in cs.iter().enumerate() {
        let (w, h) = (num(c, "w"), num(c, "h"));
        let rings: Vec<Vec<f64>> = c["rings"].as_array().unwrap().iter().map(|r| r.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()).collect();
        let rule = if c["rule"] == "evenodd" { FillRule::EvenOdd } else { FillRule::NonZero };
        let mut mask = vec![0u8; w * h];
        fill_rings(&mut mask, w, h, &rings, rule, c["value"].as_u64().unwrap() as u8);
        assert_eq!(json!(mask), c["out"], "fill_rings case {i}");
    }
}

#[test]
fn ring_area2_matches() {
    for (i, c) in cases("raster", "ring_area2").iter().enumerate() {
        let ring: Vec<f64> = c["ring"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert_close(&json!(ring_area2(&ring)), &c["out"], TOL, &format!("ring_area2 case {i}"));
    }
}

#[test]
fn flood_spans_matches() {
    let cs = cases("flood", "flood_spans");
    assert!(cs.len() > 100);
    for (i, c) in cs.iter().enumerate() {
        let r = flood_spans(&bytes(&c["mask"]), num(c, "w"), num(c, "h"), c["sx"].as_i64().unwrap(), c["sy"].as_i64().unwrap());
        let got = json!({ "mark": r.mark, "spans": r.spans, "spanCount": r.span_count, "count": r.count, "touchesEdge": r.touches_edge });
        assert_eq!(got, c["out"], "flood case {i}");
    }
}

#[test]
fn trace_mask_matches() {
    let cs = cases("trace", "trace_mask");
    assert!(cs.len() > 40);
    let mut loops = 0;
    for (i, c) in cs.iter().enumerate() {
        let b = &c["box"];
        let bx = MaskBox { x0: b["x0"].as_i64().unwrap(), y0: b["y0"].as_i64().unwrap(), x1: b["x1"].as_i64().unwrap(), y1: b["y1"].as_i64().unwrap() };
        let field: Vec<f32> = if c["soft"].is_null() { vec![] } else { c["soft"]["field"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect() };
        let soft = if c["soft"].is_null() { None } else { Some(SoftEdge { field: &field, level: c["soft"]["level"].as_f64().unwrap() }) };
        let got = trace_mask(&bytes(&c["mask"]), num(c, "w"), num(c, "h"), bx, soft);
        loops += got.len();
        assert_close(&json!(got), &c["out"], TOL, &format!("trace case {i}"));
    }
    assert!(loops > 50);
}

#[test]
fn parse_color_matches() {
    for (i, c) in cases("pixel-fill", "parse_color").iter().enumerate() {
        assert_eq!(json!(parse_color(c["c"].as_str().unwrap())), c["out"], "parse_color case {i}");
    }
}

#[test]
fn flood_fill_pixels_matches() {
    let cs = cases("pixel-fill", "flood_fill_pixels");
    assert!(cs.len() > 200);
    let mut changed_some = 0;
    for (i, c) in cs.iter().enumerate() {
        let o = &c["opts"];
        let walls = if c["walls"].is_null() { None } else { Some(bytes(&c["walls"])) };
        let opts = PixelFillOptions {
            mode: if o["mode"] == "all" { FillMode::All } else { FillMode::Contiguous },
            wrap: o["wrap"].as_bool().unwrap_or(false),
            tolerance: o["tolerance"].as_f64(),
            walls: walls.as_deref(),
        };
        let r = flood_fill_pixels(&bytes(&c["px"]), num(c, "w"), num(c, "h"), c["x"].as_i64().unwrap(), c["y"].as_i64().unwrap(), rgba(&c["color"]), &opts);
        changed_some += (r.changed > 0) as usize;
        assert_eq!(json!({ "pixels": r.pixels, "changed": r.changed }), c["out"], "flood_fill_pixels case {i}");
    }
    assert!(changed_some > 50);
}

#[test]
fn flood_fill_points_and_walls_match() {
    for (i, c) in cases("pixel-fill", "flood_fill_points").iter().enumerate() {
        let points: Vec<(i64, i64)> = c["points"].as_array().unwrap().iter().map(|p| (p[0].as_i64().unwrap(), p[1].as_i64().unwrap())).collect();
        let opts = PixelFillOptions { tolerance: Some(3.0), ..Default::default() };
        let r = flood_fill_points(&bytes(&c["px"]), num(c, "w"), num(c, "h"), &points, rgba(&c["color"]), &opts);
        assert_eq!(json!({ "pixels": r.pixels, "changed": r.changed }), c["out"], "points case {i}");
    }
    for (i, c) in cases("pixel-fill", "walls_from_layers").iter().enumerate() {
        let layers: Vec<Vec<u8>> = c["layers"].as_array().unwrap().iter().map(bytes).collect();
        let refs: Vec<&[u8]> = layers.iter().map(|l| l.as_slice()).collect();
        assert_eq!(json!(walls_from_layers(&refs, num(c, "w"), num(c, "h"))), c["out"], "walls case {i}");
    }
}

// fb-recolour-bucket: recolouring by a colour read elsewhere gives what a fill of every pixel of that colour gives, here.
#[test]
fn recolour_like_is_a_fill_of_every_pixel_of_the_colour() {
    use fl_geom::pixel_fill::{flood_fill_pixels, recolour_like, FillMode, PixelFillOptions};
    // 4 x 2: red, red, clear, blue / clear, red, near-red, blue
    let px: Vec<u8> = [[255, 0, 0, 255], [255, 0, 0, 255], [0, 0, 0, 0], [0, 0, 255, 255], [9, 9, 9, 0], [255, 0, 0, 255], [250, 5, 0, 255], [0, 0, 255, 255]].concat();
    let green = [0, 255, 0, 255];
    for tol in [0.0, 10.0] {
        let want = flood_fill_pixels(&px, 4, 2, 0, 0, green, &PixelFillOptions { mode: FillMode::All, tolerance: Some(tol), ..Default::default() });
        let got = recolour_like(&px, [255, 0, 0, 255], green, tol);
        assert_eq!((got.pixels, got.changed), (want.pixels, want.changed), "tolerance {tol}");
    }
    // Clear counts as one colour whatever its hidden RGB, and a colour that isn't there changes nothing.
    assert_eq!(recolour_like(&px, [0, 0, 0, 0], green, 0.0).changed, 2);
    assert_eq!(recolour_like(&px, [1, 2, 3, 255], green, 0.0).changed, 0);
}

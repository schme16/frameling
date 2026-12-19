//! A plain stroke laid straight from its outline (`plain_stroke_op`, what the canvas does for a line still being drawn) must be the
//! very fill the builder makes from the stroke's shape.
use fl_geom::outline::{compute_outline, LiveOutline, StrokeOptions};
use fl_render::{build_scene_blobs, plain_stroke_op, RenderOptions, View};
use serde_json::{json, Value};

fn line(n: usize, seed: f64) -> Vec<[f64; 3]> {
    (0..n).map(|i| {
        let t = i as f64;
        [200.0 + 150.0 * (t / 41.0 + seed).sin() + 25.0 * (t / 5.0).sin(), 150.0 + 90.0 * (t / 27.0).cos() + 12.0 * (t / 3.0).cos(), if seed > 1.0 { 0.2 + 0.7 * (t / 19.0).sin().abs() } else { 0.5 }]
    }).collect()
}

fn doc_with(shape: Value) -> Value {
    json!({
        "format": "frameling", "version": 5, "id": "live", "name": "live", "width": 400.0, "height": 300.0, "fps": 12, "length": 1,
        "background": "", "layers": [{"id": "live", "name": "live", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "live"}]}],
        "drawings": {"live": {"id": "live", "kind": "vector", "shapes": [shape]}}, "clips": [], "markers": [], "swatches": []
    })
}

#[test]
fn a_lone_plain_stroke_is_its_outline_filled() {
    let blobs = Default::default();
    // What the canvas builds its live picture with.
    let opts = RenderOptions { background: false, include_hidden: false, camera: false, dither: false, ..RenderOptions::default() };
    let views = [
        View { width: 500, height: 400, transform: [1.0, 0.0, 0.0, 1.0, 40.0, 30.0] },
        View { width: 320, height: 240, transform: [1.7, 0.0, 0.0, 1.7, -120.0, -30.5] },
        View { width: 256, height: 256, transform: [0.55, 0.0, 0.0, 0.55, 12.25, 9.0] },
        // Turned.
        View { width: 500, height: 500, transform: [0.8, 0.6, -0.6, 0.8, 120.0, 10.0] },
        // Nowhere near the view.
        View { width: 100, height: 100, transform: [1.0, 0.0, 0.0, 1.0, 5000.0, 5000.0] },
    ];
    for (k, (n, seed)) in [(2usize, 0.0), (3, 0.0), (40, 0.0), (700, 0.5), (900, 2.0)].into_iter().enumerate() {
        let pts = line(n, seed);
        let (size, taper_end, opacity) = ([4.0, 9.5, 14.0][k % 3], [0.0, 20.0][k % 2], [1.0, 0.4][k % 2]);
        let brush = json!({"size": size, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": taper_end, "capStart": true, "capEnd": true});
        let shape = json!({
            "id": "live", "type": "stroke", "points": pts.iter().map(|p| json!({"x": p[0], "y": p[1], "p": p[2]})).collect::<Vec<_>>(),
            "brush": brush, "color": "#336699", "opacity": opacity,
        });
        let doc = doc_with(shape.clone());
        let stroke: fl_format::types::StrokeShape = serde_json::from_value(shape.clone()).unwrap();
        let all_half = pts.iter().all(|p| p[2] == 0.5);
        let o = StrokeOptions::from_brush(&stroke.brush, stroke.real_pressure != Some(true) && all_half);
        // Both ways to the outline: all at once, and grown a point at a time.
        let input: Vec<[f64; 3]> = if pts.len() == 2 { vec![pts[0], pts[1]] } else { pts.clone() };
        let mut grown = LiveOutline::new();
        let mut outline = Vec::new();
        for i in 1..=input.len() {
            outline = grown.outline(&input[..i], &o);
        }
        assert_eq!(outline, compute_outline(&stroke, false), "outline of case {k}");
        for (v, view) in views.iter().enumerate() {
            let scene = build_scene_blobs(&doc, &blobs, 0.0, &opts, view);
            let fast = plain_stroke_op(&outline, "#336699", opacity, view, opts.flatten);
            let want: Vec<String> = scene.ops.iter().map(|o| format!("{o:?}")).collect();
            let got: Vec<String> = fast.iter().map(|o| format!("{o:?}")).collect();
            assert_eq!(got, want, "case {k} ({n} points), view {v}");
        }
    }
}

/// The kept pieces of a growing line's settled sides give the very path that cutting the whole polygon does, at every length, in every
/// view, and when the view changes under the kept pieces.
#[test]
fn a_growing_line_with_kept_pieces_is_the_whole_one() {
    use fl_render::{plain_stroke_op_grown, LiveFlat};
    let opts = RenderOptions { background: false, include_hidden: false, camera: false, dither: false, ..RenderOptions::default() };
    let views = [
        View { width: 500, height: 400, transform: [1.0, 0.0, 0.0, 1.0, 40.0, 30.0] },
        View { width: 320, height: 240, transform: [1.7, 0.0, 0.0, 1.7, -120.0, -30.5] },
        View { width: 500, height: 500, transform: [0.8, 0.6, -0.6, 0.8, 120.0, 10.0] },
        View { width: 100, height: 100, transform: [1.0, 0.0, 0.0, 1.0, 5000.0, 5000.0] },
    ];
    for (k, seed) in [0.0, 2.0, 5.0].into_iter().enumerate() {
        let pts = line(900, seed);
        let (size, taper_end, cap_end) = ([5.0, 11.0, 3.0][k], [0.0, 25.0, 0.0][k], k != 2);
        let brush = json!({"size": size, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": taper_end, "capStart": true, "capEnd": cap_end});
        let shape = json!({"id": "live", "type": "stroke", "points": [], "brush": brush, "color": "#223344", "opacity": 0.7});
        let stroke: fl_format::types::StrokeShape = serde_json::from_value(shape).unwrap();
        let o = StrokeOptions::from_brush(&stroke.brush, pts.iter().all(|p| p[2] == 0.5));
        let mut grown = LiveOutline::new();
        // One cache for each view, as a canvas has one: the views are tried in turn on the same line, so it has to start over each time.
        let mut caches: Vec<LiveFlat> = views.iter().map(|_| LiveFlat::default()).collect();
        let mut used_kept = 0;
        for i in 1..=pts.len() {
            let outline = grown.outline(&pts[..i], &o);
            let layout = grown.layout();
            if layout.is_some() {
                used_kept += 1;
            }
            // Every few points keep the checks quick, but the first ones and a run of consecutive ones are all looked at.
            if i % 7 != 0 && !(300..330).contains(&i) {
                for (v, view) in views.iter().enumerate() {
                    let _ = plain_stroke_op_grown(&outline, layout.as_ref(), &mut caches[v], "#223344", 0.7, view, opts.flatten);
                }
                continue;
            }
            for (v, view) in views.iter().enumerate() {
                let want = plain_stroke_op(&outline, "#223344", 0.7, view, opts.flatten);
                let got = plain_stroke_op_grown(&outline, layout.as_ref(), &mut caches[v], "#223344", 0.7, view, opts.flatten);
                match (want, got) {
                    (None, None) => {}
                    (Some(fl_render::Op::Fill { path: a, paint: pa, .. }), Some(fl_render::Op::Fill { path: b, paint: pb, .. })) => {
                        assert_eq!(a.elements(), b.elements(), "case {k}, {i} points, view {v}");
                        assert_eq!(format!("{pa:?}"), format!("{pb:?}"));
                    }
                    (w, g) => panic!("case {k}, {i} points, view {v}: {w:?} against {g:?}"),
                }
            }
        }
        assert!(used_kept > 500, "the kept pieces were used for most of the line ({used_kept})");
    }
    // The view's zoom changes while the line goes on: the kept pieces are cut again for it.
    let pts = line(400, 1.0);
    let o = StrokeOptions { size: 8.0, thinning: 0.5, smoothing: 0.5, streamline: 0.5, simulate_pressure: true, start: fl_geom::outline::EndOptions { taper: 0.0, cap: true }, end: fl_geom::outline::EndOptions { taper: 0.0, cap: true }, last: true };
    let (mut grown, mut cache) = (LiveOutline::new(), LiveFlat::default());
    for i in 1..=pts.len() {
        let outline = grown.outline(&pts[..i], &o);
        let s = 1.0 + (i as f64 / 80.0).floor() * 0.37;
        let view = View { width: 600, height: 600, transform: [s, 0.0, 0.0, s, 10.0, 10.0] };
        let want = plain_stroke_op(&outline, "#000000", 1.0, &view, opts.flatten);
        let got = plain_stroke_op_grown(&outline, grown.layout().as_ref(), &mut cache, "#000000", 1.0, &view, opts.flatten);
        match (want, got) {
            (Some(fl_render::Op::Fill { path: a, .. }), Some(fl_render::Op::Fill { path: b, .. })) => assert_eq!(a.elements(), b.elements(), "{i} points at {s}"),
            (None, None) => {}
            _ => panic!("{i} points: one of them is nothing"),
        }
    }
}

/// What a finished line hands the renderer's caches is the outline, and the straight pieces, the page would have made from the shape.
#[test]
fn a_line_handed_to_the_caches_is_what_the_page_would_make() {
    use fl_render::cache::kept_outline;
    use fl_render::{plain_stroke_op_grown, seed_plain_stroke, stroke_flat_key, stroke_local_key, LiveFlat};
    let opts = RenderOptions { background: false, include_hidden: false, camera: false, dither: false, ..RenderOptions::default() };
    // Scale 1, so the pieces are cut as finely as the options say.
    let view = View { width: 500, height: 400, transform: [1.0, 0.0, 0.0, 1.0, 40.0, 30.0] };
    for (k, (n, seed)) in [(5usize, 0.1), (30, 0.2), (850, 0.3), (1200, 2.5)].into_iter().enumerate() {
        let pts = line(n, seed + 7.0 * k as f64);
        let brush = json!({"size": 6.5 + k as f64, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 12.0 * (k % 2) as f64, "capStart": true, "capEnd": true});
        let shape = json!({
            "id": "sh_made", "type": "stroke", "points": pts.iter().map(|p| json!({"x": p[0], "y": p[1], "p": p[2]})).collect::<Vec<_>>(),
            "brush": brush, "color": "#336699", "opacity": 1.0,
        });
        let stroke: fl_format::types::StrokeShape = serde_json::from_value(shape.clone()).unwrap();
        let o = StrokeOptions::from_brush(&stroke.brush, stroke.real_pressure != Some(true) && pts.iter().all(|p| p[2] == 0.5));
        let (mut grown, mut flat) = (LiveOutline::new(), LiveFlat::default());
        let mut outline = Vec::new();
        let mut layout = None;
        for i in 1..=pts.len() {
            outline = grown.outline(&pts[..i], &o);
            layout = grown.layout();
            let _ = plain_stroke_op_grown(&outline, layout.as_ref(), &mut flat, "#336699", 1.0, &view, opts.flatten);
        }
        // The pen lifts: the outline is asked for once more, as the same points.
        outline = grown.outline(&pts, &o);
        layout = grown.layout().or(layout);
        let _ = plain_stroke_op_grown(&outline, layout.as_ref(), &mut flat, "#336699", 1.0, &view, opts.flatten);
        seed_plain_stroke(&shape, &outline, grown.layout().as_ref(), &mut flat);
        let local_key = stroke_local_key(&shape);
        let want = fl_render::build::outline_path(&compute_outline(&stroke, false));
        let got = kept_outline(local_key).unwrap_or_else(|| panic!("case {k}: the outline is kept"));
        assert_eq!(got.elements(), want.elements(), "case {k}: outline");
        let mut cut = kurbo::BezPath::new();
        kurbo::flatten(want.iter(), opts.flatten, |el| cut.push(el));
        match kept_outline(stroke_flat_key(local_key, opts.flatten)) {
            Some(f) => assert_eq!(f.elements(), cut.elements(), "case {k}: pieces"),
            None => assert!(n < 100, "case {k}: a long line leaves its pieces too"),
        }
    }
}

/// What handing a 5,000 point line to the caches costs, step by step (`cargo test --release -p fl-render --test live_stroke lift_costs -- --ignored --nocapture`).
#[test]
#[ignore]
fn lift_costs() {
    use fl_render::{plain_stroke_op_grown, seed_plain_stroke, stroke_local_key, LiveFlat};
    use std::time::Instant;
    let pts = line(5000, 0.7);
    let brush = json!({"size": 8, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true});
    let shape = json!({"id": "s", "type": "stroke", "points": pts.iter().map(|p| json!({"x": p[0], "y": p[1], "p": p[2]})).collect::<Vec<_>>(), "brush": brush, "color": "#336699", "opacity": 1.0});
    let stroke: fl_format::types::StrokeShape = serde_json::from_value(shape.clone()).unwrap();
    let o = StrokeOptions::from_brush(&stroke.brush, true);
    let view = View { width: 768, height: 502, transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
    let flatten = RenderOptions::default().flatten;
    let (mut grown, mut flat) = (LiveOutline::new(), LiveFlat::default());
    for i in 1..=pts.len() {
        let outline = grown.outline(&pts[..i], &o);
        let _ = plain_stroke_op_grown(&outline, grown.layout().as_ref(), &mut flat, "#336699", 1.0, &view, flatten);
    }
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let outline = grown.outline(&pts, &o);
    println!("last outline call {:.3} ms", ms(t));
    let t = Instant::now();
    let _ = stroke_local_key(&shape);
    println!("hash of the shape {:.3} ms", ms(t));
    let t = Instant::now();
    let _ = fl_render::build::outline_path(&outline);
    println!("outline_path {:.3} ms", ms(t));
    let t = Instant::now();
    seed_plain_stroke(&shape, &outline, grown.layout().as_ref(), &mut flat);
    println!("seed in all {:.3} ms", ms(t));
    let t = Instant::now();
    let _ = compute_outline(&stroke, false);
    println!("compute_outline from the shape {:.3} ms", ms(t));
    let t = Instant::now();
    let local = fl_render::build::outline_path(&outline);
    let mut cut = kurbo::BezPath::new();
    kurbo::flatten(local.iter(), flatten, |el| cut.push(el));
    println!("outline_path + flatten whole {:.3} ms", ms(t));
    let t = Instant::now();
    let doc = doc_with(shape.clone());
    let opts = RenderOptions { background: false, include_hidden: false, camera: false, dither: false, ..RenderOptions::default() };
    let _ = build_scene_blobs(&doc, &Default::default(), 0.0, &opts, &view);
    println!("page scene after seeding {:.3} ms", ms(t));
}

/// A stamp line grown a point at a time and laid from its stamps (`stamp_ops`) is the picture the finished line has: the very fills, shape for
/// shape. Only see-through stamps of one ring come as one fill, as the finished line joins them: the same region, to the pixel apart from the
/// edge pixels the join's own rounding touches.
#[test]
fn a_growing_stamp_line_is_the_picture_the_finished_line_has() {
    use fl_geom::stamp_live::LiveStamps;
    use fl_render::{render_cpu, stamp_ops, CpuOptions, LiveStampFlat};
    let opts = RenderOptions { background: false, include_hidden: false, camera: false, dither: false, ..RenderOptions::default() };
    let views = [
        View { width: 500, height: 400, transform: [1.0, 0.0, 0.0, 1.0, 40.0, 30.0] },
        View { width: 320, height: 240, transform: [1.7, 0.0, 0.0, 1.7, -120.0, -30.5] },
        View { width: 500, height: 500, transform: [0.8, 0.6, -0.6, 0.8, 120.0, 10.0] },
        View { width: 100, height: 100, transform: [1.0, 0.0, 0.0, 1.0, 5000.0, 5000.0] },
    ];
    for (k, (shape_name, opacity, n)) in [("leaf", 1.0, 400usize), ("dot", 0.5, 300), ("star", 1.0, 250), ("paw", 1.0, 300), ("paw", 0.5, 200), ("heart", 0.6, 200), ("diamond", 1.0, 2500)].into_iter().enumerate() {
        let pts = line(n, 0.3 * k as f64);
        // The last case is long and small enough for its stamps to be spread (3,000 of them over the whole line).
        let size = if n > 2000 { 1.5 } else { 9.0 };
        let brush = json!({"size": size, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": {"kind": "stamp", "shape": shape_name, "seed": 5}});
        let meta = json!({"id": "live", "type": "stroke", "points": [], "brush": brush, "color": "#336699", "opacity": opacity});
        let typed: fl_format::types::StrokeShape = serde_json::from_value(meta.clone()).unwrap();
        let (mut stamps, mut flat) = (LiveStamps::new(), LiveStampFlat::default());
        let mut view_checks = Vec::new();
        for i in 2..=pts.len() {
            let now = stamps.update(&typed, &pts[..i]).expect("laid out");
            flat.take(&now);
            // The ops are asked for as the line grows, in a view now and then (the kept fills must follow the view and the line).
            if i % 53 == 0 {
                view_checks.push((i, stamp_ops(&mut flat, "#336699", opacity, &views[i / 53 % 2]).len()));
            }
        }
        let mut shape = meta.clone();
        shape["points"] = json!(pts.iter().map(|p| json!({"x": p[0], "y": p[1], "p": p[2]})).collect::<Vec<_>>());
        let doc = doc_with(shape);
        let joined = opacity < 1.0 && shape_name != "paw";
        for (v, view) in views.iter().enumerate() {
            let scene = build_scene_blobs(&doc, &Default::default(), 0.0, &opts, view);
            let got = stamp_ops(&mut flat, "#336699", opacity, view);
            if !joined {
                let (g, w): (Vec<String>, Vec<String>) = (got.iter().map(|o| format!("{o:?}")).collect(), scene.ops.iter().map(|o| format!("{o:?}")).collect());
                assert_eq!(g.len(), w.len(), "{shape_name} {opacity}, view {v}: how many fills");
                assert_eq!(g, w, "{shape_name} {opacity}, view {v}: the fills");
                continue;
            }
            assert_eq!(got.is_empty(), scene.ops.is_empty(), "{shape_name}, view {v}: it shows or it does not");
            if got.is_empty() {
                continue;
            }
            let (a, b) = (render_cpu(&fl_render::Scene { ops: got, width: view.width, height: view.height, ..Default::default() }, CpuOptions::default()).unwrap(), render_cpu(&scene, CpuOptions::default()).unwrap());
            let (mut worst, mut off) = (0i32, 0usize);
            for (x, y) in a.rgba.iter().zip(&b.rgba) {
                let d = (*x as i32 - *y as i32).abs();
                worst = worst.max(d);
                off += (d > 2) as usize;
            }
            eprintln!("{shape_name} opacity {opacity}, view {v}: worst channel difference {worst}, {off} values over 2 of {}", a.rgba.len());
            assert!(off * 500 < a.rgba.len(), "{shape_name}, view {v}: {off} values differ");
        }
        assert!(!view_checks.is_empty() || n < 53);
    }
}

/// What one frame of a 5,000 point stamp line costs, step by step (`cargo test --release -p fl-render --test live_stroke stamp_costs -- --ignored --nocapture`).
#[test]
#[ignore]
fn stamp_costs() {
    use fl_geom::stamp_live::LiveStamps;
    use fl_render::{stamp_ops, LiveStampFlat};
    use std::time::Instant;
    let pts = line(5000, 0.7);
    let view = View { width: 768, height: 502, transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
    for (name, size, spacing) in [("spread over the cap (size 8, spacing 0.5)", 8.0, 0.5), ("under the cap (size 8, spacing 3)", 8.0, 3.0)] {
        let brush = json!({"size": size, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": {"kind": "stamp", "shape": "leaf", "seed": 5, "spacing": spacing}});
        let meta = json!({"id": "live", "type": "stroke", "points": [], "brush": brush, "color": "#336699", "opacity": 1.0});
        let typed: fl_format::types::StrokeShape = serde_json::from_value(meta).unwrap();
        let (mut stamps, mut flat) = (LiveStamps::new(), LiveStampFlat::default());
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let (mut u, mut k, mut o) = (0.0, 0.0, 0.0);
        let mut n = 0;
        for i in (2..=pts.len()).step_by(1) {
            let t = Instant::now();
            let now = stamps.update(&typed, &pts[..i]).unwrap();
            u += ms(t);
            let t = Instant::now();
            flat.take(&now);
            k += ms(t);
            let t = Instant::now();
            let _ = stamp_ops(&mut flat, "#336699", 1.0, &view);
            o += ms(t);
            n += 1;
        }
        println!("{name}: per frame over {n} frames, update {:.3} ms, take {:.3} ms, stamp_ops {:.3} ms, {} stamps at the end", u / n as f64, k / n as f64, o / n as f64, flat.len());
        let t = Instant::now();
        let now = stamps.update(&typed, &pts).unwrap();
        println!("   last frame: update {:.3} ms", ms(t));
        let t = Instant::now();
        flat.take(&now);
        println!("   take {:.3} ms", ms(t));
        let t = Instant::now();
        let _ = stamp_ops(&mut flat, "#336699", 1.0, &view);
        println!("   stamp_ops {:.3} ms", ms(t));
    }
}

/// A bristle line grown a point at a time and laid from its hairs (`bristle_ops`) is the picture the finished line has: the same hairs, each
/// colour and width one fill (a layer of them where the line is see-through), the same to the pixel but for the edge pixels where two lengths
/// of one hair meet.
#[test]
fn a_growing_bristle_line_is_the_picture_the_finished_line_has() {
    use fl_geom::bristle_live::LiveBristles;
    use fl_render::{bristle_ops, render_cpu, CpuOptions, LiveBristleFlat};
    let opts = RenderOptions { background: false, include_hidden: false, camera: false, dither: false, ..RenderOptions::default() };
    let views = [
        View { width: 500, height: 400, transform: [1.0, 0.0, 0.0, 1.0, 40.0, 30.0] },
        View { width: 320, height: 240, transform: [1.7, 0.0, 0.0, 1.7, -120.0, -30.5] },
        View { width: 500, height: 500, transform: [0.8, 0.6, -0.6, 0.8, 120.0, 10.0] },
        View { width: 100, height: 100, transform: [1.0, 0.0, 0.0, 1.0, 5000.0, 5000.0] },
    ];
    for (k, (tip, size, opacity, n)) in [(json!({}), 9.0, 1.0, 220usize), (json!({"tone": 0.8, "amount": 0.5, "stiffness": 0.3}), 14.0, 1.0, 260), (json!({"tone": 0.6, "body": 0.5}), 12.0, 0.5, 200), (json!({"count": 8}), 5.0, 0.8, 220)].into_iter().enumerate() {
        let pts = line(n, 0.3 * k as f64);
        let mut t = json!({"kind": "bristle", "seed": 5});
        for (kk, v) in tip.as_object().unwrap() {
            t[kk] = v.clone();
        }
        let brush = json!({"size": size, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": t});
        let meta = json!({"id": "live", "type": "stroke", "points": [], "brush": brush, "color": "#336699", "opacity": opacity});
        let typed: fl_format::types::StrokeShape = serde_json::from_value(meta.clone()).unwrap();
        let (mut hairs, mut flat) = (LiveBristles::new(), LiveBristleFlat::default());
        let mut view_checks = 0;
        for i in 2..=pts.len() {
            let now = hairs.update(&typed, &pts[..i]).expect("laid out");
            assert!(!now.past_cap, "case {k} stays under the finished line's cap");
            flat.take(now);
            // The ops are asked for as the line grows, in a view now and then (the kept outlines must follow the view and the line).
            if i % 37 == 0 {
                let _ = bristle_ops(&mut flat, opacity, &views[i / 37 % 3], opts.flatten);
                view_checks += 1;
            }
        }
        let mut shape = meta.clone();
        shape["points"] = json!(pts.iter().map(|p| json!({"x": p[0], "y": p[1], "p": p[2]})).collect::<Vec<_>>());
        let doc = doc_with(shape);
        for (v, view) in views.iter().enumerate() {
            let scene = build_scene_blobs(&doc, &Default::default(), 0.0, &opts, view);
            let got = bristle_ops(&mut flat, opacity, view, opts.flatten);
            // Whether it shows at all (layers aside).
            let shows = |ops: &[fl_render::Op]| ops.iter().any(|o| matches!(o, fl_render::Op::Fill { .. }));
            assert_eq!(shows(&got), shows(&scene.ops), "case {k}, view {v}: it shows or it does not");
            if !shows(&got) {
                continue;
            }
            let (a, b) = (render_cpu(&fl_render::Scene { ops: got, width: view.width, height: view.height, ..Default::default() }, CpuOptions::default()).unwrap(), render_cpu(&scene, CpuOptions::default()).unwrap());
            let (mut worst, mut off, mut inked) = (0i32, 0usize, 0usize);
            for (x, y) in a.rgba.iter().zip(&b.rgba) {
                let d = (*x as i32 - *y as i32).abs();
                worst = worst.max(d);
                off += (d > 3) as usize;
                inked += (*y > 0) as usize;
            }
            eprintln!("bristle case {k} view {v}: worst channel difference {worst}, {off} values over 3 of {} ({inked} inked)", a.rgba.len());
            assert!(off * 400 < a.rgba.len().max(1) + inked, "case {k}, view {v}: {off} values differ");
        }
        assert!(view_checks > 0);
    }
}

/// What one frame of a 5,000 point bristle line costs, step by step (`cargo test --release -p fl-render --test live_stroke bristle_costs -- --ignored --nocapture`).
#[test]
#[ignore]
fn bristle_costs() {
    use fl_geom::bristle_live::LiveBristles;
    use fl_render::{bristle_ops, LiveBristleFlat};
    use std::time::Instant;
    let pts: Vec<[f64; 3]> = (0..5000).map(|i| {
        let i = i as f64;
        [(300.0 + 250.0 * (i / 37.0).sin() + 60.0 * (i / 5.0).sin()).floor(), (330.0 + 120.0 * (i / 23.0).cos() + 40.0 * (i / 3.0).cos()).floor(), 0.5]
    }).collect();
    let view = View { width: 768, height: 502, transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
    for (name, size, opacity) in [("size 8", 8.0, 1.0), ("size 8, see-through", 8.0, 0.6)] {
        let brush = json!({"size": size, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": {"kind": "bristle", "seed": 5}});
        let meta = json!({"id": "live", "type": "stroke", "points": [], "brush": brush, "color": "#336699", "opacity": opacity});
        let typed: fl_format::types::StrokeShape = serde_json::from_value(meta).unwrap();
        let (mut hairs, mut flat) = (LiveBristles::new(), LiveBristleFlat::default());
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let (mut u, mut k, mut o) = (0.0, 0.0, 0.0);
        let mut n = 0;
        for i in 2..=pts.len() {
            let t = Instant::now();
            let now = hairs.update(&typed, &pts[..i]).unwrap();
            u += ms(t);
            let t = Instant::now();
            flat.take(now);
            k += ms(t);
            let t = Instant::now();
            let _ = bristle_ops(&mut flat, opacity, &view, 0.03);
            o += ms(t);
            n += 1;
        }
        let ops = bristle_ops(&mut flat, opacity, &view, 0.03);
        let els: usize = ops.iter().map(|o| if let fl_render::Op::Fill { path, .. } = o { path.elements().len() } else { 0 }).sum();
        println!("{name}: per frame over {n} frames, update {:.3} ms, take {:.3} ms, bristle_ops {:.3} ms, {} pieces at the end, {} fills of {} path pieces in all", u / n as f64, k / n as f64, o / n as f64, flat.len(), ops.len(), els);
    }
}

/// What the page costs the first time it is drawn with a 5,000 point stamp line in it, step by step (`cargo test --release -p fl-render --test
/// live_stroke stamp_lift_costs -- --ignored --nocapture`).
#[test]
#[ignore]
fn stamp_lift_costs() {
    use std::time::Instant;
    let pts = line(5000, 0.7);
    let view = View { width: 768, height: 502, transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
    let opts = RenderOptions { background: false, include_hidden: false, camera: false, dither: false, ..RenderOptions::default() };
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    for (name, spacing, opacity) in [("default stamps (2,880 of them)", None, 1.0), ("spacing 3", Some(3.0), 1.0), ("see-through", Some(3.0), 0.5)] {
        let mut tip = json!({"kind": "stamp", "shape": "leaf", "seed": 5});
        if let Some(s) = spacing {
            tip["spacing"] = json!(s);
        }
        let brush = json!({"size": 8, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": tip});
        let shape = json!({"id": format!("s{}", name.len()), "type": "stroke", "points": pts.iter().map(|p| json!({"x": p[0], "y": p[1], "p": p[2]})).collect::<Vec<_>>(), "brush": brush, "color": "#336699", "opacity": opacity});
        let typed: fl_format::types::StrokeShape = serde_json::from_value(shape.clone()).unwrap();
        println!("{name}:");
        let t = Instant::now();
        let tipr = fl_geom::tip::resolve_tip(typed.brush.tip.as_ref().unwrap());
        let list = fl_geom::tip_shapes::stamp_list(&typed, &tipr);
        println!("   stamp_list ({} stamps) {:.3} ms", list.len(), ms(t));
        let t = Instant::now();
        let vals: Vec<Value> = list.iter().map(|f| serde_json::to_value(fl_format::types::Shape::Fill(f.clone())).unwrap()).collect();
        println!("   to_value of each {:.3} ms ({} values)", ms(t), vals.len());
        let doc = doc_with(shape.clone());
        let t = Instant::now();
        let scene = build_scene_blobs(&doc, &Default::default(), 0.0, &opts, &view);
        println!("   page scene, first time {:.3} ms ({} ops)", ms(t), scene.ops.len());
        let t = Instant::now();
        let _ = build_scene_blobs(&doc, &Default::default(), 0.0, &opts, &view);
        println!("   page scene, again {:.3} ms", ms(t));
        let mut other = shape.clone();
        other["id"] = json!("other");
        let t = Instant::now();
        let _ = build_scene_blobs(&doc_with(other), &Default::default(), 0.0, &opts, &view);
        println!("   page scene, same line under another name {:.3} ms", ms(t));
    }
}

//! Pixels into shapes (`src/convert/shapes.ts`). The contour maths is the tracer the app already has (`fl_geom::trace`, marching squares with
//! holes and 4-way connectivity) and the curve fitting is the one text and the paint bucket use (`fl_geom::bezier`). What is added here is the
//! colour separation, the stacking of colours, keeping stair steps exactly, and turning loops into fill shapes. Pixels in, shapes out.

use super::separate::{hex_of, separate_colours, Separated};
use fl_geom::bezier::{fit_closed_loop, LoopOptions, DEFAULT_LOOP, V};
use fl_geom::raster::ring_area2;
use fl_geom::trace::{trace_mask, MaskBox};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edges {
    /// Keep every stair step exactly.
    Hug,
    /// Round them into curves.
    Smooth,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layering {
    /// Each colour's shape also covers the colours above it, so there are no hairline gaps.
    Stacked,
    /// Each shape is only its own colour.
    Pieces,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    Colour,
    Blob,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceOptions {
    /// The most colours (so the most shapes with `Split::Colour`) to make.
    pub colours: usize,
    pub edges: Edges,
    pub layering: Layering,
    pub split: Split,
    /// 0 to 1, for smooth edges: how much to round and simplify.
    pub smooth: f64,
    /// Bits smaller than this many art pixels are left out.
    pub speck: f64,
}

pub const DEFAULT_TRACE: TraceOptions = TraceOptions { colours: 32, edges: Edges::Hug, layering: Layering::Stacked, split: Split::Colour, smooth: 0.5, speck: 1.0 };

/// Most colours the dialog offers.
pub const MAX_TRACE_COLOURS: usize = 64;
pub const MIN_TRACE_COLOURS: usize = 2;

pub struct TraceResult {
    /// Fill shapes as the file holds them, bottom first.
    pub shapes: Vec<Value>,
    /// Colours used.
    pub colours: usize,
    /// Colours the picture really had (a rough figure when there were very many).
    pub distinct: usize,
    /// Every colour was kept exactly.
    pub exact: bool,
    /// Corners and curve points over every shape.
    pub points: usize,
    /// Painted pixels looked at.
    pub solid: usize,
}

/// The tracer's loops cut every corner (its points sit half way along pixel edges). For a loop that should keep its stair steps, each cut is put
/// back: the cut joins a point on a vertical pixel edge to one on a horizontal pixel edge, and the corner it cut off is the two whole-number
/// coordinates of that pair. Returns a flat list of corners.
pub fn exact_corners(lp: &[f64]) -> Vec<f64> {
    let n = lp.len() >> 1;
    let mut out = Vec::new();
    // A point is on a vertical edge when its x is a whole number (the other kind has a whole y).
    let on_vertical = |i: usize| (lp[i * 2] - fl_geom::js::round(lp[i * 2])).abs() < 1e-6;
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, b) = (on_vertical(i), on_vertical(j));
        if a == b {
            continue;
        }
        let (v, h) = if a { (i, j) } else { (j, i) };
        out.push(fl_geom::js::round(lp[v * 2]));
        out.push(fl_geom::js::round(lp[h * 2 + 1]));
    }
    out
}

/// Drops corners that sit on a straight line between their neighbours, and doubled-up points.
pub fn drop_straight(flat: &[f64]) -> Vec<f64> {
    let mut n = flat.len() >> 1;
    let mut p = flat.to_vec();
    let mut changed = true;
    while changed && n >= 3 {
        changed = false;
        let mut keep = Vec::new();
        for i in 0..n {
            let (a, b) = ((i + n - 1) % n, (i + 1) % n);
            let cross = (p[i * 2] - p[a * 2]) * (p[b * 2 + 1] - p[i * 2 + 1]) - (p[i * 2 + 1] - p[a * 2 + 1]) * (p[b * 2] - p[i * 2]);
            if cross.abs() < 1e-9 {
                changed = true;
                continue;
            }
            keep.push(p[i * 2]);
            keep.push(p[i * 2 + 1]);
        }
        p = keep;
        n = p.len() >> 1;
    }
    p
}

/// Cuts every corner of a closed loop a quarter of the way in, `rounds` times, so square steps turn into smooth curves.
pub fn round_corners(flat: &[f64], rounds: usize) -> Vec<f64> {
    let mut p = flat.to_vec();
    for _ in 0..rounds {
        let n = p.len() >> 1;
        let mut out = Vec::with_capacity(n * 4);
        for i in 0..n {
            let j = (i + 1) % n;
            out.push(0.75 * p[i * 2] + 0.25 * p[j * 2]);
            out.push(0.75 * p[i * 2 + 1] + 0.25 * p[j * 2 + 1]);
            out.push(0.25 * p[i * 2] + 0.75 * p[j * 2]);
            out.push(0.25 * p[i * 2 + 1] + 0.75 * p[j * 2 + 1]);
        }
        p = out;
    }
    p
}

fn in_ring(x: f64, y: f64, ring: &[f64]) -> bool {
    let mut inside = false;
    let n = ring.len() >> 1;
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (xi, yi, xj, yj) = (ring[i * 2], ring[i * 2 + 1], ring[j * 2], ring[j * 2 + 1]);
        if (yi > y) != (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Groups loops into blobs, as indexes: each outer loop with the holes inside it (a hole goes with the smallest outer loop around it).
pub fn blobs_of(loops: &[Vec<f64>]) -> Vec<Vec<usize>> {
    let areas: Vec<f64> = loops.iter().map(|l| ring_area2(l)).collect();
    let outers: Vec<usize> = (0..loops.len()).filter(|&i| areas[i] > 0.0).collect();
    let mut groups: Vec<(usize, Vec<usize>)> = outers.iter().map(|&o| (o, vec![o])).collect();
    for (i, l) in loops.iter().enumerate() {
        if areas[i] > 0.0 {
            continue;
        }
        let mut home: Option<usize> = None;
        for &o in &outers {
            if in_ring(l[0], l[1], &loops[o]) && home.is_none_or(|h| areas[o] < areas[h]) {
                home = Some(o);
            }
        }
        if let Some(h) = home {
            groups.iter_mut().find(|g| g.0 == h).expect("an outer loop has a group").1.push(i);
        }
    }
    groups.into_iter().map(|g| g.1).collect()
}

/// How the smooth slider (0 to 1) sets the curve fit, in art pixels.
pub fn curve_fit(smooth: f64) -> LoopOptions {
    let s = smooth.clamp(0.0, 1.0);
    LoopOptions { simplify: 0.05 + s * 0.4, tolerance: 0.06 + s * 0.5, corner_angle: 100.0, ..DEFAULT_LOOP }
}

fn to_path(flat: &[f64], scale: f64, curves: Option<&LoopOptions>) -> Option<Value> {
    let Some(curves) = curves else {
        let c = drop_straight(flat);
        if c.len() < 6 {
            return None;
        }
        let points: Vec<Value> = c.chunks_exact(2).map(|p| json!({"x": p[0] * scale, "y": p[1] * scale})).collect();
        return Some(json!({"points": points, "closed": true}));
    };
    // The pixel outline with its corners cut, then fitted with curves (a few points where there were many steps).
    let round = round_corners(&drop_straight(flat), 2);
    let pts: Vec<V> = round.chunks_exact(2).map(|p| V { x: p[0], y: p[1] }).collect();
    let sp = fit_closed_loop(&pts, curves)?;
    let f = |p: V| json!({"x": p.x * scale, "y": p.y * scale});
    let points: Vec<Value> = fl_geom::bezier::sp_points(&sp)
        .iter()
        .map(|p| {
            let mut q = f(V { x: p.x, y: p.y });
            if let (Some(c1), Some(c2)) = (&p.c1, &p.c2) {
                q["c1"] = f(V { x: c1.x, y: c1.y });
                q["c2"] = f(V { x: c2.x, y: c2.y });
            }
            q
        })
        .collect();
    Some(json!({"points": points, "closed": true}))
}

/// Traces a grid of pixels (`w` x `h` RGBA) into flat colour shapes. `scale` is page pixels per art pixel, so the shapes land where the pixels are
/// drawn. With `mask` only the pixels it marks are traced. Shapes come back bottom first.
pub fn pixels_to_shapes(pixels: &[u8], w: usize, h: usize, scale: f64, opts: &TraceOptions, new_id: &mut dyn FnMut() -> String, mask: Option<&[u8]>, sep: Option<Separated>) -> TraceResult {
    let s = sep.unwrap_or_else(|| separate_colours(pixels, w, h, opts.colours.clamp(MIN_TRACE_COLOURS, MAX_TRACE_COLOURS), mask));
    let mut shapes = Vec::new();
    let mut points = 0;
    let curves = (opts.edges == Edges::Smooth).then(|| curve_fit(opts.smooth));
    let mut m = vec![0u8; w * h];
    for c in 0..s.colours.len() {
        m.fill(0);
        let (mut x0, mut y0, mut x1, mut y1) = (w as i64, h as i64, -1i64, -1i64);
        for y in 0..h {
            for x in 0..w {
                let v = s.index[y * w + x];
                // Stacked: this colour and every colour that sits above it. Pieces: only this colour.
                let skip = v < 0 || if opts.layering == Layering::Stacked { (v as usize) < c } else { v as usize != c };
                if skip {
                    continue;
                }
                m[y * w + x] = 1;
                x0 = x0.min(x as i64);
                x1 = x1.max(x as i64);
                y0 = y0.min(y as i64);
                y1 = y1.max(y as i64);
            }
        }
        if x1 < 0 {
            continue;
        }
        let raw = trace_mask(&m, w, h, MaskBox { x0, y0, x1, y1 }, None);
        // Size is judged on the exact pixel outline, since the tracer's loops cut every corner (a single pixel is half its area).
        let exact: Vec<Vec<f64>> = raw.iter().map(|l| exact_corners(l)).collect();
        let keep: Vec<bool> = raw.iter().zip(&exact).map(|(l, e)| l.len() >= 6 && ring_area2(e).abs() >= opts.speck * 2.0).collect();
        let loops: Vec<Vec<f64>> = raw.iter().zip(&keep).filter(|(_, k)| **k).map(|(l, _)| l.clone()).collect();
        if loops.is_empty() {
            continue;
        }
        let fixed: Vec<Vec<f64>> = exact.into_iter().zip(&keep).filter(|(_, k)| **k).map(|(e, _)| e).collect();
        let groups: Vec<Vec<Vec<f64>>> = if opts.split == Split::Blob { blobs_of(&loops).into_iter().map(|g| g.into_iter().map(|i| fixed[i].clone()).collect()).collect() } else { vec![fixed] };
        for g in groups {
            let paths: Vec<Value> = g.iter().filter_map(|l| to_path(l, scale, curves.as_ref())).collect();
            if paths.is_empty() {
                continue;
            }
            points += paths.iter().map(|p| p["points"].as_array().map_or(0, Vec::len)).sum::<usize>();
            shapes.push(json!({"id": new_id(), "type": "fill", "paths": paths, "color": hex_of(s.colours[c]), "opacity": 1}));
        }
    }
    TraceResult { shapes, colours: s.colours.len(), distinct: s.distinct, exact: s.exact, points, solid: s.solid }
}

/// What a trace will cost, in plain words: its level and the words, or none when it is nothing to worry about. A photo has thousands of colours
/// and tracing it makes a mess.
pub fn trace_advice(distinct: usize, exact: bool, points: usize, shapes: usize) -> Option<(&'static str, String)> {
    let grouped = |n: usize| {
        let s = n.to_string();
        let mut out = String::new();
        for (i, c) in s.chars().enumerate() {
            if i > 0 && (s.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        out
    };
    if distinct > 1024 {
        return Some(("mess", "This picture has thousands of colours, so it looks like a photo. Tracing a photo makes a heap of small shapes that look like a mosaic and are slow to edit. Frameling works best on flat colours: pixel art, logos, drawings.".to_string()));
    }
    if shapes > 400 || points > 30000 {
        return Some(("heavy", format!("This makes {} shapes with {} points, which will be slow to edit. Fewer colours, a bigger \"ignore bits smaller than\", or smoother edges will make fewer.", grouped(shapes), grouped(points))));
    }
    if !exact && distinct > 64 {
        return Some(("many", format!("This picture has about {} colours, so some shades are merged. Soft shading and gradients turn into flat steps.", grouped(distinct))));
    }
    None
}

pub struct Suggested {
    pub colours: usize,
    pub edges: Edges,
    pub speck: f64,
    pub photo: bool,
    pub smooth: f64,
}

/// What a trace should start on for this picture: exact colours for flat art, 16 for the rest, and steps or curves by what the picture is.
/// `pref` is "follow", "hug" or "smooth".
pub fn suggest_trace(pixel_size: f64, width: f64, height: f64, distinct: usize, pref: &str) -> Suggested {
    let photo = distinct > 1024;
    let flat = distinct <= MAX_TRACE_COLOURS;
    let colours = if flat { distinct.max(MIN_TRACE_COLOURS) } else { 16 };
    let chunky = pixel_size >= 2.0 || (flat && width * height <= 256.0 * 256.0);
    let edges = match pref {
        "hug" => Edges::Hug,
        "smooth" => Edges::Smooth,
        _ => if chunky { Edges::Hug } else { Edges::Smooth },
    };
    // Small pictures have little to spare: every pixel is a feature, so they start with the lightest rounding.
    let smooth = if width.max(height) <= 64.0 { 0.1 } else { 0.5 };
    Suggested { colours, edges, speck: if photo { 6.0 } else { 1.0 }, photo, smooth }
}

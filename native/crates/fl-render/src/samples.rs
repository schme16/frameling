//! Small documents that show one thing each, for the tests and the sheets: the seam between shapes that share an edge, and a
//! shallow gradient that bands. Built as plain JSON documents (point objects, no file), drawn like any other.

use serde_json::{json, Value};

fn doc(width: u32, height: u32, background: Value, shapes: Vec<Value>) -> Value {
    json!({
        "format": "frameling", "version": 5, "id": "sample", "name": "sample", "width": width, "height": height, "fps": 12, "length": 1,
        "background": background, "clips": [], "markers": [], "swatches": [],
        "layers": [{ "id": "l", "name": "art", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": "c", "start": 0, "length": 1, "drawingId": "d" }] }],
        "drawings": { "d": { "id": "d", "kind": "vector", "shapes": shapes } }
    })
}

fn poly(id: usize, pts: &[(f64, f64)], fill: &str) -> Value {
    let points: Vec<Value> = pts.iter().map(|(x, y)| json!({ "x": x, "y": y })).collect();
    json!({ "id": format!("s{id}"), "type": "path", "paths": [{ "closed": true, "points": points }], "fill": fill, "stroke": null, "opacity": 1 })
}

const COLOURS: [&str; 6] = ["#203060", "#e5484d", "#f5c542", "#30a46c", "#3e63dd", "#6e56cf"];

/// Where the seam sample's grid of rectangles sits and how big its cells are (x, y, cell width, cell height, columns, rows).
pub const SEAM_GRID: (f64, f64, f64, f64, usize, usize) = (8.0, 8.0, 17.37, 13.61, 7, 5);

/// Rectangles in a grid, each its own shape in its own colour, sharing edges at positions between pixels, on a see-through page;
/// below it two triangles that make a square and a fan of wedges, off the pixel grid too.
pub fn seams(background: Value) -> Value {
    let (x0, y0, cw, ch, cols, rows) = SEAM_GRID;
    let mut shapes = Vec::new();
    for j in 0..rows {
        for i in 0..cols {
            let (x, y) = (x0 + i as f64 * cw, y0 + j as f64 * ch);
            shapes.push(poly(shapes.len(), &[(x, y), (x + cw, y), (x + cw, y + ch), (x, y + ch)], COLOURS[(i + j) % COLOURS.len()]));
        }
    }
    for k in 0..2 {
        let (ox, oy, s) = (10.3 + k as f64 * 40.7, 86.4, 33.3);
        shapes.push(poly(shapes.len(), &[(ox, oy), (ox + s, oy), (ox, oy + s)], COLOURS[k]));
        shapes.push(poly(shapes.len(), &[(ox + s, oy), (ox + s, oy + s), (ox, oy + s)], COLOURS[k + 2]));
    }
    for k in 0..12 {
        let a0 = k as f64 * std::f64::consts::TAU / 12.0 + 0.1;
        let a1 = (k + 1) as f64 * std::f64::consts::TAU / 12.0 + 0.1;
        let (cx, cy, r) = (110.37, 104.41, 24.0);
        shapes.push(poly(shapes.len(), &[(cx, cy), (cx + r * a0.cos(), cy + r * a0.sin()), (cx + r * a1.cos(), cy + r * a1.sin())], COLOURS[k % COLOURS.len()]));
    }
    doc(144, 136, background, shapes)
}

/// A grey that climbs 5 levels of 255 over 512 pixels, as a linear gradient on a rectangle: plain rounding makes five wide bands.
pub fn shallow_ramp() -> Value {
    let shape = json!({
        "id": "g", "type": "fill", "paths": [{ "closed": true, "points": [{ "x": 0, "y": 0 }, { "x": 512, "y": 0 }, { "x": 512, "y": 48 }, { "x": 0, "y": 48 }] }],
        "color": "#000000", "opacity": 1,
        "gradient": { "kind": "linear", "stops": [{ "at": 0, "color": "#666666" }, { "at": 1, "color": "#6b6b6b" }], "from": { "x": 0, "y": 0 }, "to": { "x": 512, "y": 0 } }
    });
    doc(512, 48, Value::Null, vec![shape])
}

// ---------------------------------------------------------------- joins of every kind, for measuring the seam fix

/// The kinds of join the seam fix is measured on: each is a page covered edge to edge by shapes that meet off the pixel grid, so any
/// light left inside it is the page's white showing through a join.
pub const JOINS: [&str; 9] = ["grid", "bricks", "columns", "translucent", "gradient", "nested", "amounts", "triangles", "fades"];

/// The size of a join sample's page.
pub const JOINS_SIZE: (u32, u32) = (96, 80);

const DARK: [&str; 4] = ["#101828", "#3b1018", "#10301c", "#2a1a40"];
const LIGHT: [&str; 4] = ["#dfe8f5", "#f5dde0", "#dcf3e4", "#e6dff7"];

fn tile(id: usize, x: f64, y: f64, w: f64, h: f64, i: usize, kind: &str, ink: &[&str; 4]) -> Value {
    let pts = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
    match kind {
        "translucent" => {
            let mut s = poly(id, &pts, ink[i % 4]);
            s["opacity"] = json!(0.5);
            s
        }
        // The grid with a different see-through amount on each tile, so no two that meet are alike.
        "amounts" => {
            let mut s = poly(id, &pts, ink[i % 4]);
            s["opacity"] = json!([0.9, 0.7, 0.55, 0.8][i % 4]);
            s
        }
        "gradient" | "fades" => {
            let points: Vec<Value> = pts.iter().map(|(x, y)| json!({ "x": x, "y": y })).collect();
            json!({
                "id": format!("s{id}"), "type": "fill", "paths": [{ "closed": true, "points": points }], "color": "#000000", "opacity": if kind == "fades" { 0.7 } else { 1.0 },
                "gradient": { "kind": "linear", "stops": [{ "at": 0, "color": ink[i % 4] }, { "at": 1, "color": ink[(i + 1) % 4] }], "from": { "x": x, "y": y }, "to": { "x": x + w, "y": y + h } }
            })
        }
        _ => poly(id, &pts, ink[i % 4]),
    }
}

/// A page covered by shapes of one kind of join: `grid` (rectangles that match end to end), `bricks` (rows shifted by half a brick,
/// so the edges of one row end in the middle of the next row's), `columns` (two columns of rectangles of different heights, so
/// their shared edge is partly matched), `translucent` and `gradient` (the grid again, half see-through, or each with a gradient)
/// and `nested` (the grid inside a symbol whose layer is faded to half), then three kinds of see-through join: `amounts` (the grid again,
/// each tile its own amount of see-through), `triangles` (every tile cut into two along its diagonal, half see-through) and `fades` (a
/// gradient on each tile, seventy in a hundred opaque).
pub fn joins(kind: &str) -> Value {
    joins_in(kind, false)
}

/// `joins`, in the dark theme's colours when `dark`: light shapes on a dark page, so what shows through is dark.
pub fn joins_in(kind: &str, dark: bool) -> Value {
    let ink = if dark { &LIGHT } else { &DARK };
    let (w, h) = JOINS_SIZE;
    let mut shapes = Vec::new();
    let (bw, bh) = (17.37, 13.61);
    match kind {
        "bricks" => {
            for j in -1i32..8 {
                for i in -2i32..8 {
                    let off = if j % 2 == 0 { 0.0 } else { bw / 2.0 };
                    shapes.push(tile(shapes.len(), i as f64 * bw + off, j as f64 * bh, bw, bh, (i + j).unsigned_abs() as usize, kind, ink));
                }
            }
        }
        "columns" => {
            for (c, (cw, ch)) in [(31.3, bh), (31.3, 9.43), (31.3, 11.77), (31.3, 15.19)].into_iter().enumerate() {
                for j in -1i32..10 {
                    shapes.push(tile(shapes.len(), -10.0 + c as f64 * cw, j as f64 * ch - 3.1, cw, ch, c + j.unsigned_abs() as usize, kind, ink));
                }
            }
        }
        // Each tile of the grid cut along its diagonal into two triangles, half see-through: the boxes of the pieces overlap, the pieces do not.
        "triangles" => {
            for j in -1i32..7 {
                for i in -1i32..7 {
                    let (x, y) = (i as f64 * bw, j as f64 * bh);
                    let n = (i + j).unsigned_abs() as usize;
                    for (k, pts) in [[(x, y), (x + bw, y), (x, y + bh)], [(x + bw, y), (x + bw, y + bh), (x, y + bh)]].into_iter().enumerate() {
                        let mut s = poly(shapes.len(), &pts, ink[(n + k) % 4]);
                        s["opacity"] = json!(0.5);
                        shapes.push(s);
                    }
                }
            }
        }
        _ => {
            for j in -1i32..7 {
                for i in -1i32..7 {
                    shapes.push(tile(shapes.len(), i as f64 * bw, j as f64 * bh, bw, bh, (i + j).unsigned_abs() as usize, kind, ink));
                }
            }
        }
    }
    let mut d = doc(w, h, json!(if dark { "#0b0d14" } else { "#ffffff" }), shapes);
    if kind == "nested" {
        let shapes = std::mem::take(&mut d["drawings"]["d"]["shapes"]);
        d["drawings"] = json!({
            "sd": { "id": "sd", "kind": "vector", "shapes": shapes },
            "d": { "id": "d", "kind": "vector", "shapes": [{ "id": "i1", "type": "instance", "symbolId": "sym", "transform": { "x": 0, "y": 0, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0 }, "opacity": 1, "play": "loop", "firstFrame": 0 }] }
        });
        d["symbols"] = json!({ "sym": { "id": "sym", "name": "Tiles", "length": 1, "origin": { "x": 0, "y": 0 }, "layers": [
            { "id": "sl", "name": "tiles", "kind": "vector", "visible": true, "locked": false, "opacity": 0.5, "cels": [{ "id": "sc", "start": 0, "length": 1, "drawingId": "sd" }] }
        ] } });
    }
    d
}

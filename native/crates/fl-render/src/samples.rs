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

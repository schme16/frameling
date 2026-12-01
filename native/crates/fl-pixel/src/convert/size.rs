//! Size maths for turning shapes into pixels (`src/convert/size.ts`): how many page pixels one art pixel covers, and what grid that makes.

use fl_doc::jv::{f_or, list, s};
use serde_json::Value;

/// The biggest block an art pixel can be, in page pixels.
pub const MAX_PIXEL_SIZE: f64 = 64.0;

/// A pixel size as a whole number from 1 up to the biggest allowed (anything else is made to fit).
pub fn clamp_pixel_size(n: Option<f64>, fallback: f64) -> f64 {
    let v = match n {
        Some(n) if n.is_finite() => fl_geom::js::round(n),
        _ => fl_geom::js::round(fallback),
    };
    v.clamp(1.0, MAX_PIXEL_SIZE)
}

/// The art grid a page makes at a pixel size (the same rounding as a pixel layer uses).
pub fn grid_of(doc_w: f64, doc_h: f64, pixel_size: f64) -> (f64, f64) {
    let ps = clamp_pixel_size(Some(pixel_size), 1.0);
    ((doc_w / ps).ceil().max(1.0), (doc_h / ps).ceil().max(1.0))
}

/// The ready-made sizes in the dialog: only ones that leave a grid worth having (at least 8 pixels each way).
pub fn size_choices(doc_w: f64, doc_h: f64) -> Vec<f64> {
    [1.0, 2.0, 4.0, 8.0, 16.0, 32.0]
        .into_iter()
        .filter(|&ps| {
            let (w, h) = grid_of(doc_w, doc_h, ps);
            ps == 1.0 || (w >= 8.0 && h >= 8.0)
        })
        .collect()
}

/// The pixel size to start on: the one the drawing's pixel layers already use, else the page's own pixels.
pub fn usual_pixel_size(doc: &Value) -> f64 {
    // In the order each size is first met, as a `Map` keeps it.
    let mut count: Vec<(f64, usize)> = Vec::new();
    for l in list(doc, "layers") {
        if s(l, "kind") == Some("pixel") {
            let ps = f_or(l, "pixelSize", 1.0);
            match count.iter_mut().find(|(p, _)| *p == ps) {
                Some(c) => c.1 += 1,
                None => count.push((ps, 1)),
            }
        }
    }
    let (mut best, mut n) = (1.0, 0usize);
    for (ps, c) in count {
        if c > n || (c == n && ps > best) {
            best = ps;
            n = c;
        }
    }
    clamp_pixel_size(Some(best), 1.0)
}

/// Hard or smooth edges when turning shapes into pixels, from what the drawing is: chunky pixels and pixel art docs want hard. `pref` is
/// "follow", "hard" or "smooth".
pub fn edges_for_pixels(doc: &Value, pixel_size: f64, pref: &str) -> &'static str {
    match pref {
        "hard" => return "hard",
        "smooth" => return "smooth",
        _ => {}
    }
    let pixelly = list(doc, "layers").iter().any(|l| s(l, "kind") == Some("pixel"));
    if pixel_size >= 2.0 || pixelly { "hard" } else { "smooth" }
}

/// Bytes one grid takes as pixels (four a pixel), for the "this will use" warning.
pub fn grid_bytes(gw: f64, gh: f64, drawings: f64) -> f64 {
    gw * gh * 4.0 * drawings
}

/// A size in plain words ("24 MB").
pub fn bytes_words(n: f64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if n < MB {
        format!("{} KB", fl_geom::js::round(n / 1024.0).max(1.0))
    } else if n < MB * 1024.0 {
        format!("{} MB", fl_geom::js::round(n / MB))
    } else {
        format!("{:.1} GB", n / (MB * 1024.0))
    }
}

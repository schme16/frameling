//! What "Show me how" does for the steps that paint pixels, build tiles or change an effect (`src/quests/actions.ts`, `src/pixel/quest.ts`,
//! `src/tiles/quest.ts`, `src/effects/quest.ts`). Each goes through the same doors a person would use, so Undo takes it back and nothing is
//! special-cased: the pixel ones through the edit helper the pixel tools use, the fill by clicking the real bucket, the effect ones through the
//! layer look's own edits.

use super::predicates::drawing_at;
use super::runtime::QState;
use crate::app::draw::edit::{edit_active_drawing, EditCx, EditOpts, EditResult};
use crate::app::shell::Shell;
use fl_doc::doc::layers;
use fl_doc::tl::blend::Target;
use fl_doc::tl::ops::Ops;
use fl_doc::tl::pixels::{block_of, place_on_grid, trim};
use serde_json::{json, Value};

/// A `#rrggbb` as three bytes, or this colour when it isn't one.
pub fn rgb_of(hex: Option<&str>, fallback: [u8; 3]) -> [u8; 3] {
    let h = hex.unwrap_or("").trim_start_matches('#');
    if h.len() < 6 || !h.is_char_boundary(6) {
        return fallback;
    }
    let n = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    match (n(0), n(2), n(4)) {
        (Some(r), Some(g), Some(b)) => [r, g, b],
        _ => fallback,
    }
}

/// The ring of chunky pixels near the middle of a pixel page (`drawDemoPixelRing`): its pixels, as grid positions.
pub fn ring_points(gw: usize, gh: usize) -> Vec<(usize, usize)> {
    let (cx, cy) = ((gw / 2) as f64, (gh / 2) as f64);
    let r = ((gw.min(gh) / 5) as f64).clamp(2.0, 6.0);
    let mut out = Vec::new();
    for a in 0..64 {
        let t = a as f64 / 64.0 * std::f64::consts::TAU;
        let (x, y) = ((cx + t.cos() * r).round(), (cy + t.sin() * r).round());
        if x < 0.0 || y < 0.0 || x >= gw as f64 || y >= gh as f64 {
            continue;
        }
        out.push((x as usize, y as usize));
    }
    out
}

/// A little round blob outline (`drawDemoBlob`): where its pixels go, for a page of this size.
pub fn blob_points(gw: usize, gh: usize) -> Vec<(usize, usize)> {
    const ROWS: [&str; 7] = ["..####..", ".#....#.", "#......#", "#......#", "#......#", ".#....#.", "..####.."];
    let (cx, cy) = (gw as f64 / 2.0, gh as f64 / 2.0);
    let mut out = Vec::new();
    for (y, row) in ROWS.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            if ch != '#' {
                continue;
            }
            let (px, py) = (cx.floor() as i64 - 4 + x as i64, cy.floor() as i64 - 3 + y as i64);
            if px >= 0 && py >= 0 && (px as usize) < gw && (py as usize) < gh {
                out.push((px as usize, py as usize));
            }
        }
    }
    out
}

/// The row the sine wave across a tile is on, for each column (`drawDemoWave`): it lines up with itself where the tile wraps.
pub fn wave_rows(gw: usize, gh: usize) -> Vec<usize> {
    let amp = ((gh / 8).max(1)) as f64;
    (0..gw).map(|x| ((gh / 2) as f64 + (((std::f64::consts::TAU * x as f64) / gw as f64).sin() * amp).round()).clamp(0.0, (gh - 1) as f64) as usize).collect()
}

impl QState {
    /// `paintActiveGrid`: changes the pixels of the drawing under the playhead on the layer being drawn on, as one undo step, with the whole grid
    /// laid out to change and trimmed again after. False when there is no pixel layer to paint on.
    pub fn paint_grid(&mut self, shell: &mut Shell, label: &str, f: impl FnOnce(&mut Vec<u8>, usize, usize, &Value)) -> bool {
        let store = self.store.clone();
        {
            let s = store.borrow();
            let doc = s.doc();
            let active = fl_doc::doc::find_layer(doc, s.ui().active_layer_id.as_deref()).or_else(|| layers(doc).last());
            if !active.is_some_and(|l| l.get("kind").and_then(Value::as_str) == Some("pixel")) {
                return false;
            }
        }
        let mut blobs = store.borrow().blobs.clone();
        let kinds = fl_doc::shape_kinds::ShapeKinds::new();
        let mut tracing = None;
        let mut cx = EditCx { choices: &shell.prefs_win.choices, tracing: &mut tracing, answers: None };
        let mut f = Some(f);
        let r = edit_active_drawing(&mut store.borrow_mut(), &mut cx, label, EditOpts { coalesce: None, adds: true, pixel: true, tilemap: false }, |d, t| {
            let did = t.drawing_id.as_str();
            let doc = d.doc();
            let Some(layer) = layers(doc).iter().find(|l| l.get("kind").and_then(Value::as_str) == Some("pixel") && l.get("cels").and_then(Value::as_array).is_some_and(|cs| cs.iter().any(|c| c.get("drawingId").and_then(Value::as_str) == Some(did)))).cloned() else { return };
            let (gw, gh) = fl_doc::tl::frame_clip::pixel_grid(doc, &layer);
            let (gw, gh) = (gw as usize, gh as usize);
            let dr = doc.get("drawings").and_then(|ds| ds.get(did)).cloned().unwrap_or(Value::Null);
            let block = block_of(&dr, &blobs);
            let mut px = place_on_grid(&block, gw, gh);
            if let Some(f) = f.take() {
                f(&mut px, gw, gh, doc);
            }
            let placed = trim(&px, gw, gh, 0, 0);
            let base = fl_doc::tl::pixels::pixels_key(&dr).map(str::to_string).unwrap_or_else(|| format!("drawing:{did}"));
            let mut ocx = fl_plugins::ops::OpsCx { blobs: &mut blobs, kinds: &kinds };
            fl_plugins::ops::set_placed(d, &mut ocx, did, &base, &placed);
        });
        if r == EditResult::Ok {
            store.borrow_mut().blobs = blobs;
            true
        } else {
            false
        }
    }

    fn colour_rgb(&self, back: bool) -> [u8; 3] {
        let s = self.store.borrow();
        let hex = if back { s.ui().fill_color.clone() } else { Some(s.ui().color.clone()) };
        rgb_of(hex.as_deref(), [29, 27, 38])
    }

    /// A ring of chunky pixels in the middle of the page.
    pub fn demo_pixel_ring(&mut self, shell: &mut Shell) {
        let c = self.colour_rgb(false);
        self.paint_grid(shell, "Draw pixels", |px, gw, gh, _| {
            for (x, y) in ring_points(gw, gh) {
                px[(y * gw + x) * 4..(y * gw + x) * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        });
    }

    /// A little round blob outline.
    pub fn demo_pixel_blob(&mut self, shell: &mut Shell) {
        let c = self.colour_rgb(false);
        self.paint_grid(shell, "Draw pixels", |px, gw, gh, _| {
            for (x, y) in blob_points(gw, gh) {
                px[(y * gw + x) * 4..(y * gw + x) * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        });
    }

    /// A few pixels of the Back colour near the top left.
    pub fn demo_pixel_back(&mut self, shell: &mut Shell) {
        if self.store.borrow().ui().fill_color.is_none() {
            return;
        }
        let c = self.colour_rgb(true);
        self.paint_grid(shell, "Draw pixels", |px, gw, gh, _| {
            for (x, y) in [(3usize, 3usize), (4, 3), (3, 4)] {
                if x < gw && y < gh {
                    px[(y * gw + x) * 4..(y * gw + x) * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
        });
    }

    /// Rubs out a few painted pixels, so the drawing differs from its copy.
    pub fn demo_pixel_tweak(&mut self, shell: &mut Shell) {
        self.paint_grid(shell, "Erase pixels", |px, _, _, _| {
            let mut n = 0;
            let mut i = 3;
            while i < px.len() && n < 3 {
                if px[i] > 0 {
                    px[i] = 0;
                    n += 1;
                }
                i += 4;
            }
        });
    }

    /// Shades the lower half of the drawing one step darker.
    pub fn demo_pixel_shade(&mut self, shell: &mut Shell) {
        self.paint_grid(shell, "Shade pixels", |px, gw, gh, doc| {
            let mut ink = fl_pixel::ink::Ink::shade(&crate::app::draw::pixel::edit::doc_palette(doc), false);
            let from = px.clone();
            for y in (gh / 2 + 1)..gh {
                for x in 0..gw {
                    let i = (y * gw + x) * 4;
                    if let Some(c) = ink.colour(x as i64, y as i64, [from[i], from[i + 1], from[i + 2], from[i + 3]]) {
                        px[i..i + 4].copy_from_slice(&c);
                    }
                }
            }
        });
    }

    /// A wave right across the tile, in the drawing colour, that lines up with itself where it wraps.
    pub fn demo_tile_wave(&mut self, shell: &mut Shell) {
        let c = self.colour_rgb(false);
        let c = if self.store.borrow().ui().color.is_empty() { [0x2f, 0x7d, 0x4a] } else { c };
        self.paint_grid(shell, "Draw pixels", |px, gw, gh, _| {
            for (x, y) in wave_rows(gw, gh).into_iter().enumerate() {
                px[(y * gw + x) * 4..(y * gw + x) * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        });
    }

    /// Where the bucket's click lands: the middle of the first closed outline, or the middle of the page.
    pub fn bucket_spot(&self) -> (f64, f64) {
        let s = self.store.borrow();
        let doc = s.doc();
        let frame = s.ui().frame;
        for l in layers(doc) {
            let Some(d) = drawing_at(doc, l, frame).filter(|d| d.get("kind").and_then(Value::as_str) == Some("vector")) else { continue };
            for sh in d.get("shapes").and_then(Value::as_array).into_iter().flatten() {
                let pts: Vec<(f64, f64)> = match sh.get("type").and_then(Value::as_str) {
                    Some("stroke") => sh.get("points").and_then(Value::as_array).into_iter().flatten().map(|p| (p["x"].as_f64().unwrap_or(0.0), p["y"].as_f64().unwrap_or(0.0))).collect(),
                    Some("path") if sh.get("paths").and_then(Value::as_array).is_some_and(|ps| ps.iter().any(|p| p.get("closed").and_then(Value::as_bool) == Some(true))) => sh["paths"].as_array().into_iter().flatten().flat_map(|p| p.get("points").and_then(Value::as_array).into_iter().flatten().map(|q| (q["x"].as_f64().unwrap_or(0.0), q["y"].as_f64().unwrap_or(0.0)))).collect(),
                    _ => vec![],
                };
                if pts.len() < 3 {
                    continue;
                }
                let (x0, x1) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(p.0), a.1.max(p.0)));
                let (y0, y1) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(p.1), a.1.max(p.1)));
                return ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            }
        }
        (fl_doc::doc::num(doc, "width") / 2.0, fl_doc::doc::num(doc, "height") / 2.0)
    }

    // ------------------------------------------------------------ the look of a layer (effects and blend)

    fn layer_named(&self, name: &str) -> Option<String> {
        let s = self.store.borrow();
        layers(s.doc()).iter().find(|l| l.get("name").and_then(Value::as_str) == Some(name)).and_then(|l| l.get("id")).and_then(Value::as_str).map(str::to_string)
    }

    /// The lantern's glow, or any glow when the lantern was renamed: the layer it is on, and its id.
    fn glow(&self) -> Option<(String, String)> {
        let s = self.store.borrow();
        let find = |l: &Value| l.get("effects").and_then(Value::as_array).and_then(|es| es.iter().find(|e| e.get("kind").and_then(Value::as_str) == Some("glow"))).and_then(|e| e.get("id")).and_then(Value::as_str).map(str::to_string);
        let ls = layers(s.doc());
        let lantern = ls.iter().find(|l| l.get("name").and_then(Value::as_str) == Some("Lantern"));
        let pick = lantern.and_then(|l| find(l).map(|e| (l, e))).or_else(|| ls.iter().find_map(|l| find(l).map(|e| (l, e))));
        let _ = lantern;
        pick.and_then(|(l, e)| l.get("id").and_then(Value::as_str).map(|i| (i.to_string(), e)))
    }

    fn with_ops<R>(&mut self, shell: &Shell, f: impl FnOnce(&mut Ops) -> R) -> R {
        let store = self.store.clone();
        let behave = fl_doc::tl::ops::Behave::from_choices(&shell.prefs_win.choices);
        let mut s = store.borrow_mut();
        let mut ops = Ops::new(&mut s, behave);
        f(&mut ops)
    }

    /// Makes the lantern's glow big.
    pub fn demo_glow_size(&mut self, shell: &Shell) {
        if let Some((l, e)) = self.glow() {
            self.with_ops(shell, |o| o.set_effect_value(Target::Layer(&l), &e, "size", &json!(32)));
        }
    }

    /// Lets the light layer add to what is under it.
    pub fn demo_light_add(&mut self, shell: &Shell) {
        let l = self.layer_named("Light").or_else(|| layers(self.store.borrow().doc()).first().and_then(|l| l.get("id")).and_then(Value::as_str).map(str::to_string));
        if let Some(l) = l {
            self.with_ops(shell, |o| o.set_blend(Target::Layer(&l), "add"));
        }
    }

    /// Animates the glow, and makes it stronger half way along, so it flickers.
    pub fn demo_glow_flicker(&mut self, shell: &Shell) {
        let Some((l, e)) = self.glow() else { return };
        let store = self.store.clone();
        store.borrow_mut().set_ui_with(|u| u.frame = 0.0);
        self.with_ops(shell, |o| o.set_effect_animated(Target::Layer(&l), &e, true));
        store.borrow_mut().set_ui_with(|u| u.frame = 6.0);
        self.with_ops(shell, |o| o.set_effect_value(Target::Layer(&l), &e, "strength", &json!(2.4)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_is_a_whole_loop_inside_the_page() {
        let pts = ring_points(32, 32);
        assert!(pts.len() > 20);
        assert!(pts.iter().all(|(x, y)| *x < 32 && *y < 32));
        // Radius is a fifth of the page, between 2 and 6 pixels.
        assert!(pts.iter().all(|(x, y)| ((*x as f64 - 16.0).hypot(*y as f64 - 16.0) - 6.0).abs() < 1.0));
        let small = ring_points(8, 8);
        assert!(small.iter().all(|(x, y)| ((*x as f64 - 4.0).hypot(*y as f64 - 4.0) - 2.0).abs() < 1.0));
        // Never off the grid, whatever its size.
        assert!(ring_points(3, 3).iter().all(|(x, y)| *x < 3 && *y < 3));
    }

    #[test]
    fn the_blob_is_seven_rows_of_eight_and_stays_on_the_page() {
        assert_eq!(blob_points(32, 32).len(), 18);
        assert!(blob_points(4, 4).iter().all(|(x, y)| *x < 4 && *y < 4));
    }

    #[test]
    fn the_wave_meets_itself_at_the_edges() {
        let rows = wave_rows(16, 16);
        assert_eq!(rows.len(), 16);
        assert_eq!(rows[0], 8);
        assert!(rows.iter().all(|r| (6..=10).contains(r)));
        // One step from the last column to the first is no more than a pixel: the line carries on across the edge.
        assert!((rows[15] as i64 - rows[0] as i64).abs() <= 1);
    }

    #[test]
    fn colours_are_read_with_or_without_the_hash_and_fall_back() {
        assert_eq!(rgb_of(Some("#ff6f91"), [0, 0, 0]), [255, 111, 145]);
        assert_eq!(rgb_of(Some("ff6f91aa"), [0, 0, 0]), [255, 111, 145]);
        assert_eq!(rgb_of(Some("nope"), [1, 2, 3]), [1, 2, 3]);
        assert_eq!(rgb_of(None, [1, 2, 3]), [1, 2, 3]);
    }
}

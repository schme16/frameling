//! What the Palette panel does to the document (`src/pixel/commands.ts`, `palette-files.ts`): replace the palette, change one colour (and,
//! asked once, the pixels painted in it), the palette lock, and reducing a frame to the palette. Each is one undo step.

use crate::app::draw::dab::session::trim_pixels;
use crate::app::draw::edit::active_drawing;
use crate::app::draw::pixel::{block_placed, fill::place_on_grid};
use fl_doc::colour::parse_hex;
use fl_doc::doc::uid;
use fl_doc::jv::{list, s};
use fl_doc::path;
use fl_doc::store::{Store, UpdateOpts};
use fl_pixel::palette::{palette_alpha, palette_rgb, reduce_to_palette, remap_colour, uses_colour, Palette};
use serde_json::{json, Value};

/// The palette the document uses: its own, or the first starter palette when it has none yet.
pub fn doc_palette(doc: &Value) -> Palette {
    crate::app::draw::pixel::edit::doc_palette(doc)
}

/// Replaces the document palette (one undo step; `coalesce` merges a burst of edits).
pub fn set_doc_palette(store: &mut Store, p: &Palette, label: &str, coalesce: Option<&str>) {
    let v = p.to_json();
    store.update(label, move |d| void(d.put_key(&path![], "palette", Some(v))), UpdateOpts { coalesce: coalesce.map(String::from), ..Default::default() });
}

fn void(_: bool) {}

/// The pixel drawings that use a colour, with what they would be with it remapped.
fn remapped(store: &Store, from: [u8; 3], to: [u8; 3]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for (id, d) in store.doc().get("drawings").and_then(Value::as_object).into_iter().flatten() {
        if s(d, "kind") != Some("pixel") {
            continue;
        }
        let p = block_placed(d, &store.blobs);
        if let Some(px) = remap_colour(&p.pixels, from, to) {
            out.push((id.clone(), px));
        }
    }
    out
}

/// Whether any pixel drawing uses this colour.
pub fn doc_uses(store: &Store, c: [u8; 3]) -> bool {
    store.doc().get("drawings").and_then(Value::as_object).into_iter().flatten().any(|(_, d)| s(d, "kind") == Some("pixel") && uses_colour(&block_placed(d, &store.blobs).pixels, c[0], c[1], c[2]))
}

/// Changes one palette colour in one step, and when `recolour`, every pixel painted in the old one.
pub fn apply_colour_change(store: &mut Store, index: usize, colour: &str, recolour: bool) {
    let p = doc_palette(store.doc());
    let Some(old) = p.colors.get(index).cloned() else { return };
    let mut next = p.clone();
    next.colors[index] = colour.to_string();
    let swaps = match (recolour, parse_hex(&old), parse_hex(colour)) {
        (true, Some(a), Some(b)) => remapped(store, [a[0], a[1], a[2]], [b[0], b[1], b[2]]),
        _ => Vec::new(),
    };
    let mut keyed = Vec::new();
    for (id, px) in swaps {
        let key = format!("recolour:{}", uid("s"));
        store.blobs.insert(key.clone(), px);
        keyed.push((id, key));
    }
    let v = next.to_json();
    store.update(
        "Change palette colour",
        move |d| {
            d.put_key(&path![], "palette", Some(v));
            for (id, key) in keyed {
                if let Some(Value::Object(o)) = d.at(&path!["drawings", &id]) {
                    o.insert("pixels".into(), json!({"$blob": key}));
                }
            }
        },
        UpdateOpts::default(),
    );
}

/// Turns the palette lock on or off for a pixel layer. Says what it did.
pub fn toggle_lock(store: &mut Store, layer_id: &str) -> Option<&'static str> {
    let i = list(store.doc(), "layers").iter().position(|l| s(l, "id") == Some(layer_id) && s(l, "kind") == Some("pixel"))?;
    let on = !fl_doc::jv::has(&list(store.doc(), "layers")[i], "paletteLock");
    store.update(
        if on { "Lock layer to palette" } else { "Unlock layer from palette" },
        move |d| void(d.put_key(&path!["layers", i], "paletteLock", on.then(|| json!(true)))),
        UpdateOpts::default(),
    );
    Some(if on { "Palette lock on: everything you paint on this layer snaps to the palette." } else { "Palette lock off: paint with any colour." })
}

/// Changes every pixel on the active frame to its nearest palette colour. What to say, or none when nothing was changed.
pub fn reduce_frame(store: &mut Store) -> Result<(), &'static str> {
    let p = doc_palette(store.doc());
    if p.colors.is_empty() {
        return Err("The palette is empty. Add some colours to it first.");
    }
    let ui = store.ui().clone();
    let Some(d) = active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")).cloned() else { return Err("Pick a pixel layer with a drawing on this frame first.") };
    let block = block_placed(&d, &store.blobs);
    let (rgb, alpha) = (palette_rgb(&p.colors), palette_alpha(&p.colors));
    let (px, changed) = reduce_to_palette(&block.pixels, &rgb, Some(&alpha));
    if changed == 0 {
        return Err("Every pixel already uses a palette colour.");
    }
    let (w, h) = (block.width, block.height);
    let placed = trim_pixels(px, w, h, block.x, block.y);
    let id = s(&d, "id").unwrap_or("").to_string();
    let key = format!("reduce:{}", uid("s"));
    let (x, y, nw, nh) = (placed.x, placed.y, placed.width, placed.height);
    store.blobs.insert(key.clone(), placed.pixels);
    store.update(
        "Reduce to palette",
        move |dr| {
            if let Some(Value::Object(o)) = dr.at(&path!["drawings", &id]) {
                o.insert("width".into(), json!(nw));
                o.insert("height".into(), json!(nh));
                o.insert("pixels".into(), json!({"$blob": key}));
                for (k, v) in [("x", x), ("y", y)] {
                    if v != 0 {
                        o.insert(k.into(), json!(v));
                    } else {
                        o.shift_remove(k);
                    }
                }
            }
        },
        UpdateOpts::default(),
    );
    let _ = place_on_grid;
    Ok(())
}

/// A palette from the colours on the active frame: every distinct colour when there are 64 or fewer. More than that needs the
/// picture import's colour picking, which is not here yet.
pub fn palette_from_drawing(store: &Store) -> Result<Palette, String> {
    let ui = store.ui();
    let Some(d) = active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")) else { return Err("Pick a pixel layer with a drawing on this frame first.".into()) };
    let block = block_placed(d, &store.blobs);
    let mut keys: Vec<u32> = Vec::new();
    for c in block.pixels.chunks_exact(4) {
        if c[3] < 128 {
            continue;
        }
        let k = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32;
        if !keys.contains(&k) {
            keys.push(k);
            if keys.len() > 64 {
                return Err("That drawing has more than 64 colours. Picking the best 64 comes with the picture import.".into());
            }
        }
    }
    if keys.is_empty() {
        return Err("That picture has no solid colours to take.".into());
    }
    let name = format!("{} colours", s(store.doc(), "name").unwrap_or("Document"));
    let colors = fl_pixel::palette_io::sort_for_ramps(&keys).into_iter().map(|k| format!("#{:06x}", k)).collect();
    Ok(Palette { name, colors, ..Default::default() })
}

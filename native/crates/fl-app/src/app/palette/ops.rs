//! What the Palette panel does to the document (`src/pixel/commands.ts`, `palette-files.ts`): replace the palette, change one colour (and,
//! asked once, the pixels painted in it), the palette lock, and reducing a frame to the palette. Each is one undo step.

use crate::app::draw::dab::session::trim_pixels;
use crate::app::draw::edit::active_drawing_plain;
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

/// Puts a whole new palette in place of the drawing's (one undo step), noting both in the recent palettes: the old one as it was, so it is
/// a click away again, and the new one.
pub fn switch_palette(store: &mut Store, p: &Palette, label: &str) {
    if let Some(old) = store.doc().get("palette").and_then(Palette::from_json) {
        super::recent::note(&old);
    }
    set_doc_palette(store, p, label, None);
    super::recent::note(p);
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
    let Some(d) = active_drawing_plain(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")).cloned() else { return Err("Pick a pixel layer with a drawing on this frame first.") };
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

/// A palette from the colours on the active frame, at most 64: a drawing with more has its best 64 picked (`paletteFromDrawing`).
pub fn palette_from_drawing(store: &Store) -> Result<Palette, String> {
    let ui = store.ui();
    let Some(d) = active_drawing_plain(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")) else { return Err("Pick a pixel layer with a drawing on this frame first.".into()) };
    let block = block_placed(d, &store.blobs);
    let name = format!("{} colours", s(store.doc(), "name").unwrap_or("Document"));
    fl_pixel::palette_io::palette_from_pixels(&block.pixels, &name, 64)
}

/// A swatch file (.ase) read as a palette named for the file, and the words after "Loaded" that say what became of the odd parts of it.
pub fn swatches_to_palette(bytes: &[u8], file: &str) -> Result<(Palette, String), String> {
    if !fl_pixel::ase::is_adobe_swatches(bytes) {
        return Err("That .ase file is an Aseprite drawing, not swatches. Use File > Open, or Use palette from an Aseprite file.".into());
    }
    let stem = std::path::Path::new(file).file_stem().map(|n| n.to_string_lossy().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Swatches".into());
    let r = fl_pixel::ase::parse_adobe_swatches(bytes, &stem)?;
    let mut extra: Vec<String> = Vec::new();
    if r.groups > 1 {
        extra.push(format!("{} groups became ramps", r.groups));
    }
    if r.cut > 0 {
        extra.push(format!("the first 256 of {} colours were kept", r.total));
    }
    if r.skipped > 0 {
        extra.push(format!("{} colour{} in a kind this can't read {} left out", r.skipped, if r.skipped == 1 { "" } else { "s" }, if r.skipped == 1 { "was" } else { "were" }));
    }
    let words = if extra.is_empty() { String::new() } else { format!(" ({})", extra.join("; ")) };
    Ok((r.palette, words))
}

/// A picture file ready for "how many colours?": its solid pixels and how many different colours they hold.
pub fn picture_to_ask(path: &std::path::Path) -> Result<super::Picture, String> {
    let bytes = std::fs::read(path).map_err(|_| "That picture couldn't be read.".to_string())?;
    // Any kind of picture Frameling reads (PNG, GIF, WebP, JPEG, BMP): the first frame's colours.
    let pic = fl_import::picture::decode_picture(&bytes).map_err(|e| e.0)?;
    let rgba: Vec<u8> = pic.frames.into_iter().next().map(|f| f.pixels).unwrap_or_default();
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "That picture".into());
    let distinct = fl_pixel::quantise::table_of(&rgba).keys.len();
    if distinct == 0 {
        return Err("That picture has no solid colours to take.".into());
    }
    let max = distinct.clamp(fl_pixel::quantise::MIN_COLOURS, fl_pixel::quantise::DEFAULT_COLOURS);
    Ok(super::Picture::new(name, rgba, distinct, max))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_drawing_with_more_than_64_colours_gets_its_best_64() {
        // A pixel drawing of 100 different colours: it used to say no, now it picks.
        let mut px = Vec::new();
        for i in 0..100u32 {
            px.extend([(i * 2) as u8, (255 - i * 2) as u8, (i * 7 % 256) as u8, 255]);
        }
        let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "Art", "width": 10, "height": 10, "fps": 12, "length": 1, "background": "#ffffff",
            "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "d1"}]}],
            "drawings": {"d1": {"id": "d1", "kind": "pixel", "width": 10, "height": 10, "pixels": {"$blob": "drawing:d1"}}}, "clips": [], "markers": [], "swatches": []});
        let mut store = Store::new(doc);
        store.blobs.insert("drawing:d1".into(), px);
        store.set_ui_with(|ui| ui.active_layer_id = Some("l1".into()));
        let p = palette_from_drawing(&store).expect("a palette");
        assert_eq!(p.colors.len(), 64);
        assert_eq!(p.name, "Art colours");
    }

    #[test]
    fn swatches_say_what_became_of_the_odd_parts() {
        assert!(swatches_to_palette(b"not swatches at all", "x.ase").unwrap_err().contains("Aseprite"));
        // One red colour in an Adobe swatch file.
        let mut f = b"ASEF\0\x01\0\0\0\0\0\x01".to_vec();
        let body: Vec<u8> = [&[0u8, 2, 0, b'R', 0, 0][..], b"RGB ", &1f32.to_be_bytes(), &0f32.to_be_bytes(), &0f32.to_be_bytes(), &[0, 2]].concat();
        f.extend([0, 1]);
        f.extend((body.len() as u32).to_be_bytes());
        f.extend(body);
        let (p, extra) = swatches_to_palette(&f, "Sunset.ase").unwrap();
        assert_eq!((p.name.as_str(), p.colors.as_slice(), extra.as_str()), ("Sunset", &["#ff0000".to_string()][..], ""));
    }
}

/// A palette made from the file's own named swatches, in the order they are listed, one ramp, each keeping its name (`paletteFromSwatches`).
/// None when there is nothing of the file's own to use: no swatches, or only the ten every new file starts with.
pub fn palette_from_swatches(doc: &Value) -> Option<Palette> {
    let swatches = list(doc, "swatches");
    if swatches.is_empty() {
        return None;
    }
    let key = |n: &str, c: &str| format!("{}={}", n.to_lowercase(), c.to_lowercase());
    let have: Vec<String> = swatches.iter().map(|w| key(s(w, "name").unwrap_or(""), s(w, "color").unwrap_or(""))).collect();
    let starter: Vec<String> = fl_doc::new_doc::DEFAULT_SWATCHES.iter().map(|(n, c)| key(n, c)).collect();
    if have == starter {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let (mut colors, mut names) = (Vec::new(), Vec::new());
    for w in swatches {
        let c = s(w, "color").unwrap_or("");
        if !seen.insert(c.to_lowercase()) || parse_hex(c).is_none() {
            continue;
        }
        colors.push(c.to_string());
        names.push(s(w, "name").unwrap_or("").to_string());
        if colors.len() >= fl_pixel::palette::MAX_PALETTE {
            break;
        }
    }
    if colors.is_empty() {
        return None;
    }
    let doc_name = s(doc, "name").filter(|n| !n.is_empty()).unwrap_or("Document");
    Some(Palette { name: format!("{doc_name} swatches"), names: names.iter().any(|n| !n.is_empty()).then_some(names), colors, ..Default::default() })
}

/// Asks where to save the palette as a file in this format and writes it. What to say, whether it worked or not.
pub fn save_palette(p: &Palette, f: fl_pixel::palette_io::Format) -> String {
    let stem: String = p.name.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect::<String>().trim().to_string();
    let file = format!("{}.{}", if stem.is_empty() { "palette" } else { &stem }, f.extension());
    let Some(path) = crate::app::files::picker::Picker::new().set_file_name(&file).add_filter("Palette", &[f.extension()]).set_title("Save palette").save_file() else { return String::new() };
    match std::fs::write(&path, fl_pixel::palette_io::write_palette(p, f)) {
        Ok(()) => format!("Saved the palette to {}.", path.display()),
        Err(_) => "That palette couldn't be saved there.".into(),
    }
}

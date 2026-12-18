//! "Trim to what's visible" end to end: a small drawing with empty margins goes out with it off and on, as one picture, a picture a frame,
//! a GIF and a sprite sheet, and the sizes (and the offsets the sheet files carry) are what they should be.

use fl_export::pngio::decode_png;
use fl_export::run::{run_export, Made, Output, RunCtx};
use fl_export::settings::{ExportSettings, RangeKind, SheetSettings};
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;

fn rect(id: &str, x: f64, y: f64, w: f64, h: f64) -> Value {
    let points: Vec<Value> = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].iter().map(|p| json!({"x": p.0, "y": p.1})).collect();
    json!({"id": id, "type": "path", "paths": [{"closed": true, "points": points}], "fill": "#ff0000", "stroke": null, "opacity": 1})
}

/// 40 x 30 with three frames: a 4 x 4 box at (5, 4), a 6 x 6 box at (20, 10), and nothing at all.
fn doc(background: Option<&str>) -> Value {
    let cel = |i: usize| json!({"id": format!("c{i}"), "start": i, "length": 1, "drawingId": format!("d{i}")});
    let drawing = |i: usize, shapes: Vec<Value>| json!({"id": format!("d{i}"), "kind": "vector", "shapes": shapes});
    json!({"id": "doc", "name": "Hero", "width": 40, "height": 30, "fps": 12, "length": 3, "background": background, "clips": [], "markers": [], "symbols": {},
        "layers": [{"id": "a", "name": "Body", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [cel(0), cel(1), cel(2)]}],
        "drawings": {"d0": drawing(0, vec![rect("s0", 5.0, 4.0, 4.0, 4.0)]), "d1": drawing(1, vec![rect("s1", 20.0, 10.0, 6.0, 6.0)]), "d2": drawing(2, vec![])}})
}

fn st(format: &str, trim: bool) -> ExportSettings {
    ExportSettings { format: format.into(), transparent: true, trim, ..Default::default() }
}

fn run(d: &Value, s: &ExportSettings, frame: usize) -> Made {
    let (cancel, progress) = (AtomicBool::new(false), |_p: fl_export::run::Progress| {});
    run_export(&RunCtx { doc: d, blobs: &Default::default(), settings: s, current_frame: frame, cancel: &cancel, progress: &progress, threads: 0 }).unwrap_or_else(|e| panic!("{e:?}"))
}

fn size_of_png(m: &Made) -> (u32, u32) {
    let Output::File { bytes, .. } = &m.output else { panic!("one file") };
    let i = decode_png(bytes).unwrap();
    (i.width, i.height)
}

fn only(s: ExportSettings, _frame: usize) -> ExportSettings {
    ExportSettings { range: RangeKind::Frame, clip_id: None, ..s }
}

#[test]
fn a_picture_is_cut_to_what_is_visible_only_when_asked() {
    let d = doc(None);
    assert_eq!(size_of_png(&run(&d, &only(st("png", false), 0), 0)), (40, 30));
    assert_eq!(size_of_png(&run(&d, &only(st("png", true), 0), 0)), (4, 4));
    assert_eq!(size_of_png(&run(&d, &only(st("png", true), 1), 1)), (6, 6));
}

#[test]
fn a_painted_page_does_not_count_as_something_to_keep() {
    let d = doc(Some("#ffffff"));
    let s = ExportSettings { transparent: false, ..only(st("png", true), 0) };
    let m = run(&d, &s, 0);
    assert_eq!(size_of_png(&m), (4, 4));
    let Output::File { bytes, .. } = &m.output else { panic!() };
    assert_eq!(&decode_png(bytes).unwrap().rgba[..4], &[255, 0, 0, 255]);
}

#[test]
fn an_empty_picture_is_one_see_through_pixel_and_says_so() {
    let d = doc(None);
    let m = run(&d, &only(st("png", true), 2), 2);
    assert_eq!(size_of_png(&m), (1, 1));
    let Output::File { bytes, .. } = &m.output else { panic!() };
    assert_eq!(decode_png(bytes).unwrap().rgba[3], 0);
    assert!(m.notes.iter().any(|n| n.contains("nothing visible")), "{:?}", m.notes);
}

#[test]
fn a_png_sequence_cuts_each_picture_to_its_own_art() {
    let d = doc(None);
    let m = run(&d, &st("pngseq", true), 0);
    let Output::File { bytes, .. } = &m.output else { panic!() };
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.as_slice())).unwrap();
    let mut sizes = Vec::new();
    for i in 0..z.len() {
        let mut v = Vec::new();
        std::io::Read::read_to_end(&mut z.by_index(i).unwrap(), &mut v).unwrap();
        let p = decode_png(&v).unwrap();
        sizes.push((p.width, p.height));
    }
    assert_eq!(sizes, [(4, 4), (6, 6), (1, 1)]);
}

#[test]
fn a_gif_gets_one_box_that_fits_every_frame() {
    let d = doc(None);
    let gif_size = |m: &Made| {
        let Output::File { bytes, .. } = &m.output else { panic!() };
        (u16::from_le_bytes([bytes[6], bytes[7]]) as u32, u16::from_le_bytes([bytes[8], bytes[9]]) as u32)
    };
    assert_eq!(gif_size(&run(&d, &st("gif", false), 0)), (40, 30));
    // The boxes are x 5..9, y 4..8 and x 20..26, y 10..16, so one box is x 5..26, y 4..16.
    assert_eq!(gif_size(&run(&d, &st("gif", true), 0)), (21, 12));
}

fn sheet(engine: &str, trim: bool, d: &Value, transparent: bool) -> Vec<(String, String)> {
    let s = ExportSettings { sheet: SheetSettings { engine: Some(engine.into()), dedupe: false, ..Default::default() }, transparent, ..st("sheet", trim) };
    let Output::Files { files, .. } = run(d, &s, 0).output else { panic!("files") };
    files.into_iter().map(|(n, b)| (n, if n_is_text(&b) { String::from_utf8_lossy(&b).into_owned() } else { String::new() })).collect()
}

fn n_is_text(b: &[u8]) -> bool {
    !b.starts_with(&[0x89, b'P'])
}

#[test]
fn a_sheet_cuts_each_cell_and_the_json_says_where_it_sat() {
    let d = doc(None);
    let files = sheet("json", true, &d, true);
    let json: Value = serde_json::from_str(&files.iter().find(|f| f.0.ends_with(".json")).unwrap().1).unwrap();
    let frames = json["frames"].as_array().unwrap();
    assert_eq!((frames[0]["frame"]["w"].as_u64(), frames[0]["frame"]["h"].as_u64()), (Some(4), Some(4)));
    assert_eq!(frames[0]["spriteSourceSize"], json!({"x": 5, "y": 4, "w": 4, "h": 4}));
    assert_eq!(frames[0]["sourceSize"], json!({"w": 40, "h": 30}));
    assert_eq!(frames[1]["spriteSourceSize"], json!({"x": 20, "y": 10, "w": 6, "h": 6}));
    assert_eq!(frames[0]["trimmed"], json!(true));
    // Off, the cells are the whole frames.
    let whole: Value = serde_json::from_str(&sheet("json", false, &d, true).iter().find(|f| f.0.ends_with(".json")).unwrap().1).unwrap();
    assert_eq!(whole["frames"][0]["frame"]["w"], json!(40));
}

#[test]
fn a_sheet_on_a_painted_page_is_still_cut_to_the_art() {
    let d = doc(Some("#ffffff"));
    let files = sheet("json", true, &d, false);
    let json: Value = serde_json::from_str(&files.iter().find(|f| f.0.ends_with(".json")).unwrap().1).unwrap();
    assert_eq!(json["frames"][0]["spriteSourceSize"], json!({"x": 5, "y": 4, "w": 4, "h": 4}));
}

#[test]
fn godot_is_told_how_much_was_cut_off_so_sprites_still_line_up() {
    let d = doc(None);
    let files = sheet("godot", true, &d, true);
    let tres = files.iter().find(|f| f.0.ends_with(".tres")).map(|f| f.1.clone()).unwrap_or_default();
    // 5 across and 4 down on the left and top, and the rest (40 - 4, 30 - 4) taken off the right and bottom.
    assert!(tres.contains("margin = Rect2(5, 4, 36, 26)"), "{tres}");
    assert!(tres.contains("margin = Rect2(20, 10, 34, 24)"), "{tres}");
}

#[test]
fn unity_keeps_a_cut_sprite_in_place_with_its_pivot() {
    let d = doc(None);
    let files = sheet("unity", true, &d, true);
    let meta = files.iter().map(|f| f.1.as_str()).collect::<Vec<_>>().join("\n");
    // The middle of the 40 x 30 frame is 15 pixels right of the first cell's left edge (5), which is 3.75 cells across.
    assert!(meta.contains("3.75"), "{meta}");
}

#[test]
fn the_choice_is_kept_with_the_other_settings_and_old_ones_still_read() {
    let on = ExportSettings { trim: true, ..st("gif", false) };
    let v = serde_json::to_value(&on).unwrap();
    assert_eq!(v["trim"], json!(true));
    let off = serde_json::to_value(st("gif", false)).unwrap();
    assert!(off.get("trim").is_none(), "left out when off, so older files and ways stay as they were");
    let old: ExportSettings = serde_json::from_value(json!({"format": "gif", "scale": 2.0})).unwrap();
    assert!(!old.trim && !old.trims());
    let back: ExportSettings = serde_json::from_value(v).unwrap();
    assert!(back.trims());
}

#[test]
fn the_sheets_older_trim_tick_is_the_same_option_and_leaves_other_formats_alone() {
    let mut s = st("sheet", false);
    s.sheet.trim = true;
    assert!(s.trims());
    let mut png = st("png", false);
    png.sheet.trim = true;
    assert!(!png.trims(), "a leftover sheet tick must not trim a PNG");
    png.set_trim(true);
    assert!(png.trims() && png.sheet.trim);
    assert!(!ExportSettings { trim: true, ..st("svg", false) }.trims(), "vector files have no empty edges to cut");
}

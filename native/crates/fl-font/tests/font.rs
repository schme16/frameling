//! A whole font, from artboards to files and back: the files are read by a font reader that isn't the code that wrote them.

use fl_doc::new_doc::{new_doc, NewDoc};
use fl_font::chars::{ascii, name_of};
use fl_font::glyphs::{boards, problems, Reader};
use fl_font::layout::{place, Fit};
use fl_font::{bmfont, start, ttf, FontInfo, Letter, Letters};
use fl_format::load::Blobs;
use serde_json::{json, Value};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::string::StringId;
use skrifa::{FontRef, MetadataProvider};

const PS: f64 = 32.0;

/// A 12 x 12 font with Frameling's own pixel letters drawn on its artboards.
fn font() -> (Value, Blobs) {
    let mut doc = new_doc(&NewDoc { name: Some("Test".into()), width: Some(12.0 * PS), height: Some(12.0 * PS), fps: Some(12.0), length: Some(1.0), background: Some(None), pixel_size: Some(PS), ..Default::default() });
    doc["layers"][0]["cels"] = json!([]);
    start::make_font(&mut doc, &ascii());
    let mut blobs = Blobs::new();
    let layer = doc["layers"][0]["id"].as_str().unwrap().to_string();
    for (i, b) in boards(&doc).into_iter().enumerate() {
        let Some((_, art)) = fl_text::pixel_font::CLASSIC.iter().find(|(n, _)| b.ch.is_some_and(|c| *n == c.to_string())) else { continue };
        let (top, rows) = art.split_once('|').unwrap();
        let top: usize = top.parse().unwrap();
        let mut px = vec![0u8; 12 * 12 * 4];
        for (y, r) in rows.split('/').enumerate() {
            for (x, _) in r.bytes().enumerate().filter(|(_, c)| *c == b'#') {
                px[((y + top + 2) * 12 + x + 1) * 4..][..4].copy_from_slice(&[200, 40, 90, 255]);
            }
        }
        let id = format!("p{i}");
        blobs.insert(format!("drawing:{id}"), px);
        doc["drawings"][&id] = json!({"id": id, "kind": "pixel", "width": 12, "height": 12, "pixels": {"$blob": format!("drawing:{id}")}});
        let cel = json!([{"id": format!("c{i}"), "start": 0, "length": 1, "drawingId": id}]);
        if doc["artboards"][i].get("content").is_some() {
            doc["artboards"][i]["content"]["cels"][&layer] = cel;
        } else {
            doc["layers"][0]["cels"] = cel;
        }
    }
    (doc, blobs)
}

#[derive(Default)]
struct Pen(Vec<Vec<(f64, f64)>>);
impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(vec![(x as f64, y as f64)]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.last_mut().unwrap().push((x as f64, y as f64));
    }
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        panic!("a pixel letter has no curves");
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        panic!("a pixel letter has no curves");
    }
    fn close(&mut self) {}
}

fn inside(loops: &[Vec<(f64, f64)>], x: f64, y: f64) -> bool {
    let mut n = 0;
    for l in loops {
        for (i, a) in l.iter().enumerate() {
            let b = l[(i + 1) % l.len()];
            if a.0 == b.0 && a.0 > x && a.1.min(b.1) < y && a.1.max(b.1) > y {
                n += if b.1 > a.1 { 1 } else { -1 };
            }
        }
    }
    n != 0
}

#[test]
fn a_new_font_has_an_artboard_for_each_character() {
    let (doc, blobs) = font();
    let b = boards(&doc);
    assert_eq!(b.len(), 95);
    assert_eq!(b.iter().map(|b| b.name.clone()).collect::<Vec<_>>(), ascii().into_iter().map(name_of).collect::<Vec<_>>());
    assert_eq!((b[0].name.as_str(), b[65].name.as_str()), ("space", "a"));
    // It saves and opens again as it was, font details and all.
    let bytes = fl_format::save::save_file(&doc, &blobs, "test", "2026-12-19T00:00:00.000Z", &Default::default()).unwrap_or_else(|e| panic!("{}", e.message));
    if let Some(dir) = std::env::var_os("FL_FONT_OUT") {
        std::fs::write(std::path::Path::new(&dir).join("letters.frameling"), &bytes).unwrap();
    }
    let back = fl_format::load::load_file(&bytes).unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(FontInfo::read(&back.doc), FontInfo::read(&doc));
    assert_eq!(boards(&back.doc), b);
    assert_eq!(Letters::read(&back.doc, &back.blobs).by_char, Letters::read(&doc, &blobs).by_char);
}

#[test]
fn the_letters_can_be_made_bigger_or_smaller_after_the_font_is_started() {
    let (doc, blobs) = font();
    let before = Letters::read(&doc, &blobs);
    let base = FontInfo::read(&doc).unwrap().baseline;
    for (room, down) in [(start::Room::Above, 4), (start::Room::Below, 0)] {
        let r = start::resize_letters(&doc, &blobs, 14, 16, room);
        let mut after_blobs = blobs.clone();
        for c in r.copies {
            c.apply(&mut after_blobs);
        }
        // Every artboard is the new size, none of the letters stretched: they move down by the rows added above, or not at all.
        assert!(fl_doc::boards::boxes(&r.doc).iter().all(|b| (b.w, b.h) == (14.0 * PS, 16.0 * PS)), "{room:?}");
        let after = Letters::read(&r.doc, &after_blobs);
        assert_eq!(after.by_char.len(), before.by_char.len());
        for (c, g) in &before.by_char {
            let n = &after.by_char[c];
            assert_eq!((n.w, n.h), (14, 16));
            for y in 0..12 {
                for x in 0..12 {
                    assert_eq!(n.at(x, y + down), g.at(x, y), "{c} at {x},{y} with room {room:?}");
                }
            }
        }
        assert_eq!(FontInfo::read(&r.doc).unwrap().baseline, base + down as i32);
        // Rows are laid out again for the new size, with room between them.
        let bx = fl_doc::boards::boxes(&r.doc);
        assert!(bx[16].y >= bx[0].y + bx[0].h, "the second row sits below the first");
    }
    // Smaller crops what no longer fits, and the baseline stays inside.
    let r = start::resize_letters(&doc, &blobs, 6, 6, start::Room::Below);
    assert!(r.cropped);
    assert!(FontInfo::read(&r.doc).unwrap().baseline <= 6);
}

#[test]
fn more_characters_go_under_the_rest_once_each() {
    let (mut doc, _) = font();
    let (n, first) = start::add_characters(&mut doc, "éa€é".chars());
    assert_eq!(n, 2);
    let b = boards(&doc);
    assert_eq!((b.len(), b[95].id.clone(), b[96].ch), (97, first.unwrap(), Some('€')));
    let boxes = fl_doc::boards::boxes(&doc);
    assert!(boxes[95].y > boxes[94].y && boxes[95].x == boxes[0].x);
}

#[test]
fn the_font_file_has_the_very_same_pixels() {
    let (doc, blobs) = font();
    let letters = Letters::read(&doc, &blobs);
    assert!(letters.drawn() >= 90, "{}", letters.drawn());
    let mut info = FontInfo::read(&doc).unwrap();
    (info.family, info.designer, info.licence) = ("Chunky Test".into(), "Somebody".into(), "ofl".into());
    info.set_pair('A', 'V', -1);
    info.set_letter('j', Letter { before: 1, after: 2 });
    for mono in [false, true] {
        info.mono = mono;
        let bytes = ttf::write_ttf(&info, &letters, 1_797_000_000).unwrap();
        let font = FontRef::new(&bytes).unwrap();
        let u = ttf::units_per_pixel(12) as f64;
        let size = Size::unscaled();
        let m = font.metrics(size, LocationRef::default());
        assert_eq!((m.units_per_em as f64, m.ascent as f64, m.descent as f64), (12.0 * u, info.baseline as f64 * u, (info.baseline - 12) as f64 * u));
        assert_eq!(m.is_monospace, mono);
        let widths = font.glyph_metrics(size, LocationRef::default());
        let fit = Fit::of(&info, &letters);
        for (c, g) in &letters.by_char {
            let id = font.charmap().map(*c).unwrap_or_else(|| panic!("{c:?} isn't in the font"));
            let p = place(&info, fit, *c, g);
            assert_eq!(widths.advance_width(id).unwrap() as f64, p.advance as f64 * u, "{c:?}");
            let mut pen = Pen::default();
            font.outline_glyphs().get(id).unwrap().draw(DrawSettings::unhinted(size, LocationRef::default()), &mut pen).unwrap();
            for y in 0..g.h as i32 {
                for x in -2..14 {
                    // Where this pixel of the artboard went in the font.
                    let (fx, fy) = ((x - p.ink.0 + p.left) as f64 + 0.5, (info.baseline - y) as f64 - 0.5);
                    assert_eq!(inside(&pen.0, fx * u, fy * u), g.at(x, y), "{c:?} at {x},{y}");
                }
            }
        }
        assert_eq!(font.charmap().map('\u{a0}'), font.charmap().map(' '));
        assert_eq!(font.charmap().map('é'), None);
        let said = |id: StringId| font.localized_strings(id).english_or_first().map(|s| s.to_string()).unwrap_or_default();
        assert_eq!((said(StringId::FAMILY_NAME).as_str(), said(StringId::SUBFAMILY_NAME).as_str(), said(StringId::POSTSCRIPT_NAME).as_str()), ("Chunky Test", "Regular", "ChunkyTest-Regular"));
        assert!(said(StringId::LICENSE_DESCRIPTION).contains("SIL Open Font License"));
        // Leave one for a font checker that isn't Rust.
        if let Some(dir) = std::env::var_os("FL_FONT_OUT") {
            std::fs::write(std::path::Path::new(&dir).join(format!("test{}.ttf", if mono { "-mono" } else { "" })), &bytes).unwrap();
        }
    }
}

#[test]
fn the_bitmap_font_says_where_every_letter_is() {
    let (doc, blobs) = font();
    let letters = Letters::read(&doc, &blobs);
    let mut info = FontInfo::read(&doc).unwrap();
    info.family = "A \"b\" & c".into();
    info.set_pair('T', 'o', -1);
    for (scale, xml, colours) in [(1, false, false), (3, true, true)] {
        let name = if xml { "xml" } else { "text" };
        let (list, png) = bmfont::write_bmfont(&info, &letters, bmfont::Options { scale, xml, colours }, &format!("{name}.png")).unwrap();
        let img = fl_export::pngio::decode_png(&png).unwrap();
        let fact = |line: &str, k: &str| -> i32 { line.split([' ', '/']).find_map(|w| w.strip_prefix(&format!("{k}="))).unwrap().trim_matches('"').parse().unwrap() };
        let rows: Vec<&str> = list.lines().filter(|l| l.contains("char id=")).collect();
        assert_eq!(rows.len(), letters.by_char.len());
        let s = scale as i32;
        let fit = Fit::of(&info, &letters);
        for (row, (c, g)) in rows.iter().zip(&letters.by_char) {
            let p = place(&info, fit, *c, g);
            assert_eq!((fact(row, "id"), fact(row, "xadvance"), fact(row, "width")), (*c as i32, p.advance * s, p.ink.2 * s));
            for y in 0..p.ink.3 * s {
                for x in 0..p.ink.2 * s {
                    let at = (((fact(row, "y") + y) * img.width as i32 + fact(row, "x") + x) * 4) as usize;
                    let want = if !g.at(p.ink.0 + x / s, p.ink.1 + y / s) { [0; 4] } else if colours { [200, 40, 90, 255] } else { [255; 4] };
                    assert_eq!(img.rgba[at..at + 4], want, "{c:?} at {x},{y}");
                }
            }
        }
        assert_eq!(list.contains("<font>"), xml);
        assert!(list.contains(if xml { "face=\"A &quot;b&quot; &amp; c\"" } else { "face=\"A 'b' & c\"" }), "{}", &list[..200]);
        assert!(list.contains(if xml { "<kernings count=\"1\">" } else { "kernings count=1\nkerning first=84 second=111 amount=-1" }));
        // Leave the list and its picture for a game engine to open (native/scripts/font-godot-check.sh).
        if let Some(dir) = std::env::var_os("FL_FONT_OUT") {
            std::fs::write(std::path::Path::new(&dir).join(format!("{name}.fnt")), &list).unwrap();
            std::fs::write(std::path::Path::new(&dir).join(format!("{name}.png")), &png).unwrap();
        }
    }
}

#[test]
fn an_empty_font_and_odd_names_are_told_in_plain_words() {
    let (mut doc, blobs) = font();
    doc["artboards"][3]["name"] = json!("scribbles");
    doc["artboards"][33]["name"] = json!("B");
    let letters = Letters::read(&doc, &blobs);
    let said = problems(&doc, &letters);
    assert!(said.iter().any(|s| s.contains("Two artboards are named B")), "{said:?}");
    assert!(said.iter().any(|s| s.starts_with("\"scribbles\" isn't a character")), "{said:?}");
    assert!(ttf::write_ttf(&FontInfo::for_height(8), &Letters::default(), 0).unwrap_err().contains("Nothing is drawn"));
}

#[test]
fn only_the_letters_that_changed_are_read_again() {
    let (mut doc, mut blobs) = font();
    let mut reader = Reader::default();
    assert_eq!(reader.read(&doc, &blobs).by_char, Letters::read(&doc, &blobs).by_char);
    assert_eq!(reader.drew, 95);
    reader.read(&doc, &blobs);
    assert_eq!(reader.drew, 0, "nothing changed");
    // A new drawing on the artboard for a, as a pencil stroke leaves one.
    blobs.insert("drawing:new".into(), [[9u8, 9, 9, 255]; 4].concat());
    doc["drawings"]["new"] = json!({"id": "new", "kind": "pixel", "width": 2, "height": 2, "pixels": {"$blob": "drawing:new"}});
    let layer = doc["layers"][0]["id"].as_str().unwrap().to_string();
    doc["artboards"][65]["content"]["cels"][&layer][0]["drawingId"] = json!("new");
    assert_eq!(reader.read(&doc, &blobs).by_char[&'a'].ink_box(), Some((0, 0, 2, 2)));
    assert_eq!(reader.drew, 1);
    // Hiding the layer changes every letter.
    doc["layers"][0]["visible"] = json!(false);
    assert_eq!(reader.read(&doc, &blobs).drawn(), 0);
    assert_eq!(reader.drew, 95);
}

//! The letters, read off the artboards: each is its artboard as it looks, at one picture pixel to an art pixel. Anything more than half solid
//! counts as ink.

use crate::chars;
use fl_doc::boards::{artboard_doc, artboards_of};
use fl_doc::jv::{f, has, list, s, s_or_empty};
use fl_format::load::Blobs;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};

/// One drawn character, whole artboard and all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glyph {
    pub w: u32,
    pub h: u32,
    /// Row by row: true where there is ink.
    pub ink: Vec<bool>,
    /// The colours, straight (not premultiplied).
    pub rgba: Vec<u8>,
}

impl Glyph {
    pub fn at(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w as i32 && y < self.h as i32 && self.ink[y as usize * self.w as usize + x as usize]
    }

    /// The box round the ink, `(x, y, w, h)`; None when nothing is drawn.
    pub fn ink_box(&self) -> Option<(i32, i32, i32, i32)> {
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, -1, -1);
        for (i, _) in self.ink.iter().enumerate().filter(|(_, on)| **on) {
            let (x, y) = ((i % self.w as usize) as i32, (i / self.w as usize) as i32);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        (x1 >= 0).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
    }

    /// A glyph from rows of text, `#` for ink (the tests and the built-in pictures).
    pub fn from_rows(rows: &[&str]) -> Glyph {
        let w = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let ink: Vec<bool> = rows.iter().flat_map(|r| (0..w).map(move |x| r.as_bytes().get(x) == Some(&b'#'))).collect();
        let rgba = ink.iter().flat_map(|on| if *on { [0, 0, 0, 255] } else { [0; 4] }).collect();
        Glyph { w: w as u32, h: rows.len() as u32, ink, rgba }
    }
}

/// How many document pixels make one art pixel.
pub fn pixel_size(doc: &Value) -> f64 {
    list(doc, "layers").iter().find(|l| s(l, "kind") == Some("pixel")).map(|l| f(l, "pixelSize")).filter(|p| *p >= 1.0).unwrap_or(1.0)
}

/// The open artboard's size in art pixels.
pub fn board_pixels(doc: &Value) -> (u32, u32) {
    let ps = pixel_size(doc);
    ((f(doc, "width") / ps).round().max(1.0) as u32, (f(doc, "height") / ps).round().max(1.0) as u32)
}

/// Draws one artboard at one picture pixel to an art pixel.
pub fn draw_board(doc: &Value, blobs: &Blobs, id: &str) -> Option<Glyph> {
    let ad = artboard_doc(doc, id);
    let opts = fl_render::RenderOptions { background: false, dither: false, ..Default::default() };
    let view = fl_render::View::export(f(&ad, "width").max(1.0), f(&ad, "height").max(1.0), 1.0 / pixel_size(doc));
    let img = fl_render::render_cpu(&fl_render::build_scene_blobs(&ad, blobs, 0.0, &opts, &view), fl_render::CpuOptions::default()).ok()?;
    let mut rgba = img.rgba;
    for p in rgba.chunks_exact_mut(4).filter(|p| p[3] > 0 && p[3] < 255) {
        for k in 0..3 {
            p[k] = (p[k] as u32 * 255 / p[3] as u32).min(255) as u8;
        }
    }
    Some(Glyph { w: img.width, h: img.height, ink: rgba.chunks_exact(4).map(|p| p[3] >= 128).collect(), rgba })
}

/// An artboard that is a character: its id, and which one.
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub id: String,
    pub name: String,
    /// None for an artboard whose name isn't a character.
    pub ch: Option<char>,
}

/// Every artboard, in the list's order, with the character it stands for.
pub fn boards(doc: &Value) -> Vec<Board> {
    artboards_of(doc).iter().map(|a| Board { id: s_or_empty(a, "id").to_string(), name: s_or_empty(a, "name").to_string(), ch: chars::char_of(s_or_empty(a, "name")) }).collect()
}

/// Every character that has something to it: what is drawn, and the space.
#[derive(Clone, Debug, Default)]
pub struct Letters {
    pub by_char: BTreeMap<char, Glyph>,
    /// What shows for a character the font doesn't have, when somebody drew one.
    pub missing: Option<Glyph>,
}

/// Reads the letters again after a change, drawing only the artboards that changed.
#[derive(Default)]
pub struct Reader {
    kept: HashMap<String, (u64, Glyph)>,
    /// How many artboards the last reading drew.
    pub drew: usize,
}

/// Writes down everything a closed artboard is made of: a drawing that changes gets new pixels under a new name, so equal words mean an
/// equal picture.
fn mark(doc: &Value, content: &Value, shared: u64) -> u64 {
    fn drawings<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
        match v {
            Value::Object(o) => {
                out.extend(o.get("drawingId").and_then(Value::as_str));
                o.values().for_each(|x| drawings(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| drawings(x, out)),
            _ => {}
        }
    }
    let mut h = DefaultHasher::new();
    (shared, content.to_string()).hash(&mut h);
    let mut ids = Vec::new();
    drawings(content, &mut ids);
    for id in ids {
        fl_format::packed::drawing(doc, id).map(|d| d.to_string()).hash(&mut h);
    }
    h.finish()
}

impl Reader {
    /// Every character on the artboards. The first artboard wins when two have the same name.
    pub fn read(&mut self, doc: &Value, blobs: &Blobs) -> Letters {
        self.drew = 0;
        let mut h = DefaultHasher::new();
        if has(doc, "sharedLayers") {
            // The layers without their drawings on the open artboard: those are its own.
            for l in list(doc, "layers") {
                for (k, v) in l.as_object().into_iter().flatten().filter(|(k, _)| *k != "cels") {
                    (k, v.to_string()).hash(&mut h);
                }
            }
            doc.get("folders").map(Value::to_string).hash(&mut h);
        }
        doc.get("symbols").map(Value::to_string).hash(&mut h);
        let shared = h.finish();
        let mut out = Letters::default();
        let mut was = std::mem::take(&mut self.kept);
        for (b, a) in boards(doc).into_iter().zip(artboards_of(doc).iter()) {
            let missing = b.name == chars::MISSING && out.missing.is_none();
            if !missing && b.ch.is_none_or(|c| out.by_char.contains_key(&c)) {
                continue;
            }
            let open = serde_json::json!([doc.get("layers"), doc.get("width"), doc.get("height")]);
            let now = mark(doc, a.get("content").filter(|c| c.is_object()).unwrap_or(&open), shared);
            let (_, g) = match was.remove(&b.id).filter(|(m, _)| *m == now) {
                Some(k) => k,
                None => {
                    self.drew += 1;
                    let Some(g) = draw_board(doc, blobs, &b.id) else { continue };
                    (now, g)
                }
            };
            self.kept.insert(b.id, (now, g.clone()));
            match b.ch {
                Some(c) => out.put(c, g),
                None => out.missing = Some(g).filter(|g| g.ink_box().is_some()),
            }
        }
        out
    }
}

impl Letters {
    /// Reads the lot, once.
    pub fn read(doc: &Value, blobs: &Blobs) -> Letters {
        Reader::default().read(doc, blobs)
    }

    /// A character with nothing drawn isn't in the font, so a program shows its "missing" box rather than nothing. A space is meant to be empty.
    pub fn put(&mut self, c: char, g: Glyph) {
        if g.ink_box().is_some() || c.is_whitespace() {
            self.by_char.insert(c, g);
        }
    }

    /// How many characters have ink.
    pub fn drawn(&self) -> usize {
        self.by_char.values().filter(|g| g.ink_box().is_some()).count()
    }
}

/// What to put right before (or after) an export, in plain words.
pub fn problems(doc: &Value, letters: &Letters) -> Vec<String> {
    let all = boards(doc);
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut twice: Vec<String> = all.iter().filter(|b| b.ch.is_some_and(|c| !seen.insert(c))).map(|b| b.name.clone()).collect();
    twice.dedup();
    if !twice.is_empty() {
        out.push(format!("Two artboards are named {}. The first one in the list is used.", twice.join(" and ")));
    }
    let other: Vec<&str> = all.iter().filter(|b| b.ch.is_none() && b.name != chars::MISSING).map(|b| b.name.as_str()).collect();
    match other.len() {
        0 => {}
        1 => out.push(format!("\"{}\" isn't a character, so it's left out. Name an artboard after the character it is for.", other[0])),
        n => out.push(format!("{n} artboards aren't named after a character, so they're left out (\"{}\" is one).", other[0])),
    }
    let empty = all.iter().filter_map(|b| b.ch).filter(|c| !letters.by_char.contains_key(c)).count();
    if empty > 0 && letters.drawn() > 0 {
        out.push(format!("{empty} {} nothing drawn yet, so {} left out.", if empty == 1 { "character has" } else { "characters have" }, if empty == 1 { "it's" } else { "they're" }));
    }
    out
}

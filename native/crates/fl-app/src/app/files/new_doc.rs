//! The drawings the New drawing screen makes: today's presets, the Custom form's settings and the documents they build
//! (`src/ui/presets.ts`, `newDoc` in `src/core/doc.ts`, and `newSpriteDoc` in `src/pixel/way.ts` for the ways that need no
//! artboards). Held to `goldens/save/new-docs.json`, with the same ids in the same order.

use fl_format::load::Blobs;
use fl_format::load::js::n;
use serde_json::{Map, Value, json};

use fl_doc::doc::uid;
pub use fl_doc::new_doc::{NewDoc, new_doc};

/// How many frames a pixel picture or animation starts with (`START_FRAMES`).
pub const START_PICTURE: f64 = 1.0;
pub const START_ANIMATION: f64 = 4.0;

/// `Math.round`: halves go up.
fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// `clampInt`: a whole number between `lo` and `hi`, or `fallback` for anything that is not a number.
pub fn clamp_int(v: f64, lo: f64, hi: f64, fallback: f64) -> f64 {
    if v.is_finite() { lo.max(hi.min(round(v))) } else { fallback }
}

// ---------------------------------------------------------------- presets

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub id: &'static str,
    pub title: &'static str,
    pub blurb: &'static str,
    pub icon: &'static str,
    pub width: f64,
    pub height: f64,
    pub fps: f64,
    /// Pixel art: the size of one art pixel in document units. Always 1 here, so a tool's size is the size it draws.
    pub pixel_size: Option<f64>,
    pub length: Option<f64>,
    /// Pixel art: the art grid, for the card's label.
    pub grid: Option<(f64, f64)>,
}

pub const PRESETS: [Preset; 4] = [
    Preset { id: "doodle", title: "Doodle", blurb: "A roomy wide page for sketching and cartoons.", icon: "brush", width: 1280.0, height: 720.0, fps: 12.0, pixel_size: None, length: None, grid: None },
    Preset { id: "square", title: "Square", blurb: "Good for icons, stickers and posts.", icon: "rect", width: 1080.0, height: 1080.0, fps: 12.0, pixel_size: None, length: None, grid: None },
    Preset { id: "game-sprite", title: "Game sprite", blurb: "Pixel art on a 64 by 64 grid, for characters and tiles.", icon: "pixel", width: 64.0, height: 64.0, fps: 12.0, pixel_size: Some(1.0), length: Some(START_PICTURE), grid: Some((64.0, 64.0)) },
    Preset { id: "tiny-sprite", title: "Tiny sprite", blurb: "Pixel art on a 32 by 32 grid. Chunky and charming.", icon: "heart", width: 32.0, height: 32.0, fps: 12.0, pixel_size: Some(1.0), length: Some(START_PICTURE), grid: Some((32.0, 32.0)) },
];

/// Builds the document for a preset.
pub fn doc_from_preset(p: &Preset) -> Value {
    new_doc(&NewDoc { name: Some("Untitled".into()), width: Some(p.width), height: Some(p.height), fps: Some(p.fps), animated: Some(false), length: p.length, pixel_size: p.pixel_size, ..Default::default() })
}

// ---------------------------------------------------------------- the Custom form

pub const FIRST_VECTOR: (f64, f64) = (800.0, 600.0);
pub const FIRST_PIXEL: (f64, f64) = (64.0, 64.0);
pub const DEFAULT_FPS: f64 = 12.0;
pub const NAME_START: &str = "Untitled";
pub const DEFAULT_DPI: f64 = 96.0;

#[derive(Clone, Debug, PartialEq)]
pub struct CustomSpec {
    pub name: String,
    /// Pixels for vector art, or the grid size for pixel art.
    pub width: f64,
    pub height: f64,
    pub fps: f64,
    pub pixel: bool,
    /// Dots per inch, for sizes in mm, cm, in or pt (None is 96). Not used for pixel art.
    pub dpi: Option<f64>,
    /// Whether the drawing starts as an animation. None is how Custom worked before the tickbox: vector drawings animate, pixel
    /// ones are one picture.
    pub animate: Option<bool>,
    /// The size you had in the other mode, kept so ticking Pixel art and unticking it puts your numbers back.
    pub away: Option<(f64, f64)>,
}

impl Default for CustomSpec {
    fn default() -> CustomSpec {
        CustomSpec { name: NAME_START.into(), width: FIRST_VECTOR.0, height: FIRST_VECTOR.1, fps: DEFAULT_FPS, pixel: false, dpi: None, animate: Some(false), away: None }
    }
}

fn size_limit(pixel: bool) -> f64 {
    if pixel { 512.0 } else { 8192.0 }
}

pub fn clean_dpi(dpi: Option<f64>) -> f64 {
    match dpi {
        Some(d) if d.is_finite() && (1.0..=10000.0).contains(&d) => d,
        _ => DEFAULT_DPI,
    }
}

impl CustomSpec {
    /// The spec as the JSON the Electron app writes (`rememberable` and the saved form).
    pub fn to_json(&self, with_name: bool) -> Value {
        let mut m = Map::new();
        if with_name {
            m.insert("name".into(), json!(self.name));
        }
        m.insert("width".into(), n(self.width));
        m.insert("height".into(), n(self.height));
        m.insert("fps".into(), n(self.fps));
        m.insert("pixel".into(), json!(self.pixel));
        if let Some(a) = self.animate {
            m.insert("animate".into(), json!(a));
        }
        if let Some(d) = self.dpi {
            m.insert("dpi".into(), n(d));
        }
        if let Some((w, h)) = self.away {
            m.insert("away".into(), json!({"width": n(w), "height": n(h)}));
        }
        Value::Object(m)
    }

    /// A saved spec read back: anything odd falls back to the first-time values, sizes are held to their limits (`cleanSpec`).
    pub fn clean(raw: &Value) -> CustomSpec {
        let num = |k: &str| raw.get(k).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(f64::NAN);
        let pixel = raw.get("pixel") == Some(&json!(true));
        let side = |v: f64, which: usize, is_pixel: bool| clamp_int(v, 1.0, size_limit(is_pixel), if which == 0 { if is_pixel { FIRST_PIXEL.0 } else { FIRST_VECTOR.0 } } else if is_pixel { FIRST_PIXEL.1 } else { FIRST_VECTOR.1 });
        let mut out = CustomSpec {
            name: NAME_START.into(),
            width: side(num("width"), 0, pixel),
            height: side(num("height"), 1, pixel),
            fps: clamp_int(num("fps"), 1.0, 60.0, DEFAULT_FPS),
            pixel,
            dpi: None,
            animate: Some(raw.get("animate") == Some(&json!(true))),
            away: None,
        };
        let dpi = num("dpi");
        if dpi.is_finite() && clean_dpi(Some(dpi)) != DEFAULT_DPI {
            out.dpi = Some(clean_dpi(Some(dpi)));
        }
        if let Some(a) = raw.get("away").filter(|a| a.is_object()) {
            let g = |k: &str| a.get(k).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(f64::NAN);
            out.away = Some((side(g("width"), 0, !pixel), side(g("height"), 1, !pixel)));
        }
        out
    }

    /// What the form starts from: your last settings, with the name back at Untitled (`startingSpec`).
    pub fn starting(last: &Value) -> CustomSpec {
        CustomSpec::clean(last)
    }

    /// What to keep for next time: everything but the name.
    pub fn rememberable(&self) -> CustomSpec {
        CustomSpec::clean(&self.to_json(false))
    }

    /// Ticks or unticks Pixel art. Each mode keeps its own size: the one you leave is set aside and the other comes back.
    pub fn set_pixel_mode(&self, pixel: bool) -> CustomSpec {
        if self.pixel == pixel {
            return self.clone();
        }
        let back = self.away.unwrap_or(if pixel { FIRST_PIXEL } else { FIRST_VECTOR });
        CustomSpec { pixel, width: back.0, height: back.1, away: Some((self.width, self.height)), ..self.clone() }
    }

    /// How many frames it starts with. None is the usual, which `new_doc` picks.
    pub fn start_length(&self) -> Option<f64> {
        match (self.animate, self.pixel) {
            (None, true) => Some(START_PICTURE),
            (None, false) => None,
            (Some(a), true) => Some(if a { START_ANIMATION } else { START_PICTURE }),
            (Some(a), false) => if a { None } else { Some(START_PICTURE) },
        }
    }

    /// The size the drawing will be, in pixels, as the card says it.
    pub fn size(&self) -> (f64, f64) {
        if self.pixel {
            (clamp_int(self.width, 1.0, 512.0, 64.0), clamp_int(self.height, 1.0, 512.0, 64.0))
        } else {
            (clamp_int(self.width, 1.0, 8192.0, 1280.0), clamp_int(self.height, 1.0, 8192.0, 720.0))
        }
    }
}

/// Builds the document for the Custom card, keeping every number sensible. A picture (no animation) ignores the frame rate.
pub fn doc_from_custom(c: &CustomSpec) -> Value {
    let fps = if c.animate == Some(false) { DEFAULT_FPS } else { clamp_int(c.fps, 1.0, 60.0, DEFAULT_FPS) };
    let name = if c.name.trim().is_empty() { NAME_START.to_string() } else { c.name.trim().to_string() };
    let length = c.start_length();
    // Ticking Animation starts it as one. An old saved spec with no tickbox answer animated vector drawings and not pixel ones.
    let animated = c.animate.unwrap_or(!c.pixel);
    let (w, h) = c.size();
    let mut doc = new_doc(&NewDoc { name: Some(name), width: Some(w), height: Some(h), fps: Some(fps), animated: Some(animated), length, pixel_size: c.pixel.then_some(1.0), ..Default::default() });
    let dpi = clean_dpi(c.dpi);
    if !c.pixel && dpi != DEFAULT_DPI {
        doc["dpi"] = n(dpi);
    }
    doc
}

// ---------------------------------------------------------------- pixel art starters

/// The four ways to make a sprite (`WAYS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Picture,
    Animation,
    Boards,
    Sheet,
}

#[cfg_attr(not(test), allow(dead_code))]
pub struct WayInfo {
    pub way: Way,
    pub id: &'static str,
    pub name: &'static str,
    pub term: &'static str,
    pub blurb: &'static str,
    pub tag: Option<&'static str>,
}

pub const WAYS: [WayInfo; 4] = [
    WayInfo { way: Way::Picture, id: "picture", name: "One picture", term: "single-image sprite", blurb: "An icon, an item, a single tile.", tag: None },
    WayInfo { way: Way::Animation, id: "animation", name: "An animation", term: "timeline frames", blurb: "One sprite that moves. Its frames sit on the timeline, one after another (the way Aseprite does it).", tag: Some("A good place to start") },
    WayInfo { way: Way::Boards, id: "boards", name: "Frames on boards", term: "artboards as frames", blurb: "Draw each frame on its own board, side by side. They play as one animation.", tag: None },
    WayInfo { way: Way::Sheet, id: "sheet", name: "Sprites on a sheet", term: "artboards as sprites", blurb: "Every board is its own sprite (hero, bat, coin) and they pack onto one sheet.", tag: None },
];

/// The sizes the chips offer.
pub const SIZE_CHOICES: [(f64, f64); 5] = [(16.0, 16.0), (24.0, 24.0), (32.0, 32.0), (48.0, 48.0), (64.0, 64.0)];

/// The tool a new drawing starts with: the pencil when it is pixel art (it has a pixel layer, and its page is sprite sized or its pixels
/// are chunky), else the brush, for drawing and painting alike.
pub fn fresh_tool(doc: &Value) -> &'static str {
    let layers = doc.get("layers").and_then(Value::as_array).cloned().unwrap_or_default();
    let side = |k: &str| doc.get(k).and_then(Value::as_f64).unwrap_or(f64::INFINITY);
    let sprite_sized = side("width").max(side("height")) <= size_limit(true);
    let pixel_art = layers.iter().find(|l| l.get("kind").and_then(Value::as_str) == Some("pixel")).is_some_and(|l| sprite_sized || l.get("pixelSize").and_then(Value::as_f64).unwrap_or(1.0) > 1.0);
    if pixel_art { "pencil" } else { "brush" }
}

/// The boards a sprite sheet starts with (`SHEET_BOARDS`), and how many boards frames on boards start with (`FRAME_BOARDS`).
pub const SHEET_BOARDS: [&str; 3] = ["Hero", "Enemy", "Item"];
pub const FRAME_BOARDS: usize = START_ANIMATION as usize;

/// `blankCels`: `n` one frame cels, each on a drawing with no pixels painted yet. The drawings go into `drawings`.
fn blank_cels(drawings: &mut Map<String, Value>, blobs: &mut Blobs, n: usize) -> Vec<Value> {
    let mut cels = Vec::new();
    for i in 0..n {
        let id = uid("p");
        blobs.insert(format!("drawing:{id}"), Vec::new());
        drawings.insert(id.clone(), json!({"id": id, "kind": "pixel", "width": 0, "height": 0, "pixels": {"$blob": format!("drawing:{id}")}}));
        cels.push(json!({"id": uid("c"), "start": i, "length": 1, "drawingId": id}));
    }
    cels
}

fn idle_clip(end: f64) -> Value {
    json!({"id": uid("q"), "name": "idle", "start": 0, "end": n(end), "loop": true})
}

/// `newSpriteDoc`: a picture, an animation, frames on boards (one shared stack of layers, a board for each frame) or sprites on a sheet
/// (a board for each sprite, each with its own layers and an idle clip).
pub fn new_sprite_doc(way: Way, width: f64, height: f64, blobs: &mut Blobs) -> Option<Value> {
    let (w, h) = (1f64.max(round(width)), 1f64.max(round(height)));
    let frames = if matches!(way, Way::Picture | Way::Boards) { START_PICTURE } else { START_ANIMATION };
    let mut doc = new_doc(&NewDoc { name: Some("Untitled pixel art".into()), width: Some(w), height: Some(h), fps: Some(12.0), length: Some(frames), background: Some(None), pixel_size: Some(1.0), ..Default::default() });
    let mut drawings = Map::new();
    let cels = blank_cels(&mut drawings, blobs, frames as usize);
    doc["layers"][0]["cels"] = Value::Array(cels);
    doc["layers"][0]["name"] = json!("Sprite");
    if way == Way::Animation {
        doc["clips"] = json!([idle_clip(frames - 1.0)]);
    }
    if matches!(way, Way::Boards | Way::Sheet) {
        use fl_doc::boards::{add_artboard, artboards_of, ensure_artboards, NewBoard};
        let names: Vec<String> = if way == Way::Boards { (1..=FRAME_BOARDS).map(|i| format!("Frame {i}")).collect() } else { SHEET_BOARDS.iter().map(|s| s.to_string()).collect() };
        ensure_artboards(&mut doc);
        doc["artboards"][0]["name"] = json!(names[0]);
        // Frames on boards share one stack of layers (Sprite, and whatever you add); sprites on a sheet keep their own.
        if way == Way::Boards {
            doc["sharedLayers"] = json!(true);
        }
        let layer_id = doc["layers"][0]["id"].clone();
        let (bw, bh) = (doc["width"].as_f64(), doc["height"].as_f64());
        for name in &names[1..] {
            let id = add_artboard(&mut doc, &NewBoard { name: Some(name.clone()), width: bw, height: bh, length: Some(frames), ..Default::default() });
            let at = artboards_of(&doc).iter().position(|b| b["id"] == json!(id)).expect("the board was just added");
            let cels = blank_cels(&mut drawings, blobs, frames as usize);
            let content = &mut doc["artboards"][at]["content"];
            if way == Way::Boards {
                content["cels"] = json!({ layer_id.as_str().unwrap_or(""): cels });
                continue;
            }
            content["layers"][0]["name"] = json!("Sprite");
            content["layers"][0]["cels"] = Value::Array(cels);
            let clip = idle_clip(frames - 1.0);
            content["clips"].as_array_mut().expect("a board has clips").push(clip);
        }
        if way == Way::Sheet {
            let clip = idle_clip(frames - 1.0);
            doc["clips"].as_array_mut().expect("a drawing has clips").push(clip);
        }
    }
    doc["drawings"] = Value::Object(drawings);
    doc["sprite"] = json!({"way": match way { Way::Picture => "picture", Way::Animation => "animation", Way::Boards => "boards", Way::Sheet => "sheet" }});
    Some(doc)
}

/// A font to draw: an artboard for each printable ASCII character, named after it, all on one pixel layer. It opens on the capital A.
pub fn new_font_doc(name: &str, width: f64, height: f64) -> (Value, Blobs) {
    let mut blobs = Blobs::new();
    let mut doc = new_sprite_doc(Way::Picture, width, height, &mut blobs).expect("a picture is always made");
    let list = fl_font::chars::ascii();
    fl_font::start::make_font(&mut doc, &list);
    doc["name"] = json!(name);
    doc["layers"][0]["name"] = json!("Letters");
    doc["ext"][fl_font::info::KEY]["family"] = json!(name);
    if let Some(b) = fl_font::glyphs::boards(&doc).iter().find(|b| b.ch == Some('A')) {
        fl_doc::boards::switch_artboard(&mut doc, &b.id);
    }
    (doc, blobs)
}

// ---------------------------------------------------------------- small facts about a made drawing

/// True when nothing is drawn yet: no shapes and no coloured pixels in any drawing. Blank starters show as sizes.
pub fn is_blank_doc(doc: &Value, blobs: &Blobs) -> bool {
    let Some(ds) = doc.get("drawings").and_then(Value::as_object) else { return true };
    for d in ds.values() {
        // A drawing kept squeezed is one somebody drew.
        if fl_format::packed::is_stub(d) {
            return false;
        }
        let has = match d.get("kind").and_then(Value::as_str) {
            Some("vector") => d.get("shapes").and_then(Value::as_array).is_some_and(|s| !s.is_empty()),
            Some("tilemap") => d.get("cells").and_then(Value::as_array).is_some_and(|c| c.iter().any(|v| v.as_f64() != Some(0.0))),
            Some("camera") => false,
            _ => d.get("pixels").and_then(fl_doc::doc::blob_key).and_then(|k| blobs.get(k)).is_some_and(|p| p.chunks(4).any(|px| px.get(3).is_some_and(|a| *a != 0))),
        };
        if has {
            return false;
        }
    }
    true
}

#[cfg(test)]
/// A starter's size the way the cards say it: "1280 x 720", or "32 x 32 pixels" for pixel art.
pub fn size_label(doc: &Value) -> String {
    let layers = doc.get("layers").and_then(Value::as_array).cloned().unwrap_or_default();
    let kind = |l: &Value| l.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
    let f = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let (w, h) = (f(doc, "width"), f(doc, "height"));
    if let Some(px) = layers.iter().find(|l| kind(l) == "pixel") {
        if layers.iter().all(|l| kind(l) == "pixel") {
            let ps = f(px, "pixelSize");
            return format!("{} x {} pixels", (w / ps).ceil(), (h / ps).ceil());
        }
    }
    if let (Some(map), Some(ts)) = (layers.iter().find(|l| kind(l) == "tilemap"), doc.get("tileset").filter(|t| t.is_object())) {
        if layers.iter().all(|l| kind(l) == "tilemap") {
            let ps = f(map, "pixelSize");
            return format!("{} x {} tiles", (w / (f(ts, "tileWidth") * ps)).ceil(), (h / (f(ts, "tileHeight") * ps)).ceil());
        }
    }
    format!("{w} x {h}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::files::b64;
    use fl_doc::doc::set_uid_source;

    fn golden() -> Value {
        serde_json::from_str(include_str!("../../../../../goldens/save/new-docs.json")).unwrap()
    }

    /// Ids that come in the steady order the golden used.
    fn steady() {
        let k = std::cell::Cell::new(0u32);
        set_uid_source(Some(Box::new(move |prefix| {
            k.set(k.get() + 1);
            let mut digits = String::new();
            let mut x = k.get();
            while x > 0 {
                digits.insert(0, char::from_digit(x % 36, 36).unwrap());
                x /= 36;
            }
            format!("{prefix}{digits:0>4}")
        })));
    }

    /// A made document with its pixels put back inline the way the golden writes them.
    fn plain(mut doc: Value, blobs: &Blobs) -> Value {
        fn walk(v: &mut Value, blobs: &Blobs) {
            match v {
                Value::Object(m) => {
                    if let Some(k) = m.get("$blob").and_then(Value::as_str).filter(|_| m.len() == 1) {
                        let bytes = blobs.get(k).cloned().unwrap_or_default();
                        *v = json!({"$bytes": b64::encode(&bytes)});
                    } else {
                        m.values_mut().for_each(|x| walk(x, blobs));
                    }
                }
                Value::Array(a) => a.iter_mut().for_each(|x| walk(x, blobs)),
                _ => {}
            }
        }
        walk(&mut doc, blobs);
        doc
    }

    fn spec_of(v: &Value) -> CustomSpec {
        let mut s = CustomSpec::clean(v);
        s.name = v["name"].as_str().unwrap_or(NAME_START).to_string();
        // `clean` repairs; the golden's specs are meant to be taken as they are, so the raw numbers go back in.
        let f = |k: &str| v[k].as_f64();
        s.width = f("width").unwrap();
        s.height = f("height").unwrap();
        s.fps = f("fps").unwrap();
        s.animate = v["animate"].as_bool();
        s.dpi = f("dpi");
        s
    }

    #[test]
    fn presets_match_today() {
        let g = golden();
        for (p, w) in PRESETS.iter().zip(g["presets"].as_array().unwrap()) {
            assert_eq!(p.id, w["id"].as_str().unwrap());
            assert_eq!((p.title, p.blurb, p.icon), (w["title"].as_str().unwrap(), w["blurb"].as_str().unwrap(), w["icon"].as_str().unwrap()));
            assert_eq!((p.width, p.height, p.fps), (w["width"].as_f64().unwrap(), w["height"].as_f64().unwrap(), w["fps"].as_f64().unwrap()));
            assert_eq!(p.pixel_size, w["pixelSize"].as_f64());
            assert_eq!(p.length, w["length"].as_f64());
            assert_eq!(p.grid, w.get("grid").map(|g| (g["width"].as_f64().unwrap(), g["height"].as_f64().unwrap())));
        }
        assert_eq!(g["presets"].as_array().unwrap().len(), PRESETS.len());
        let d = &g["defaultCustom"];
        let s = CustomSpec::default();
        assert_eq!(s.to_json(true), *d);
    }

    #[test]
    fn preset_and_custom_documents_match_today() {
        let g = golden();
        for (p, want) in PRESETS.iter().zip(g["presetDocs"].as_array().unwrap()) {
            steady();
            assert_eq!(plain(doc_from_preset(p), &Blobs::new()), *want, "the {} preset", p.id);
        }
        for c in g["customDocs"].as_array().unwrap() {
            steady();
            let spec = spec_of(&c["spec"]);
            assert_eq!(plain(doc_from_custom(&spec), &Blobs::new()), c["doc"], "the document for {}", c["spec"]);
            assert_eq!(spec.start_length(), c["startLength"].as_f64(), "start length for {}", c["spec"]);
        }
        set_uid_source(None);
    }

    #[test]
    fn specs_are_repaired_the_same_way() {
        let g = golden();
        let raws = [json!(null), json!("undefined"), json!(5), json!({}), json!({"pixel": true}), json!({"width": "x", "height": -3, "fps": 500, "pixelSize": 0, "animate": "yes"}), json!({"width": 1000, "height": 1000, "pixel": true, "away": {"width": 5000, "height": 7}}), json!({"dpi": 300}), json!({"dpi": 96}), json!({"dpi": 99999}), json!({"dpi": 0})];
        for (raw, c) in raws.iter().zip(g["cleanSpec"].as_array().unwrap()) {
            let raw = if raw == &json!("undefined") { &Value::Null } else { raw };
            assert_eq!(CustomSpec::clean(raw).to_json(false), c["out"], "cleanSpec of {raw}");
            assert_eq!(CustomSpec::starting(raw).to_json(true), c["starting"], "startingSpec of {raw}");
        }
        for c in g["pixelMode"].as_array().unwrap() {
            let s = spec_of(&c["in"]);
            let mut s = CustomSpec { away: c["in"].get("away").map(|a| (a["width"].as_f64().unwrap(), a["height"].as_f64().unwrap())), ..s };
            s.name = "Untitled".into();
            assert_eq!(s.set_pixel_mode(true).to_json(true), c["toPixel"]);
            assert_eq!(s.set_pixel_mode(false).to_json(true), c["toVector"]);
            assert_eq!(s.set_pixel_mode(!s.pixel).set_pixel_mode(s.pixel).to_json(true), c["back"]);
        }
        for c in g["rememberable"].as_array().unwrap() {
            assert_eq!(spec_of(&c["in"]).rememberable().to_json(false), c["out"], "rememberable {}", c["in"]);
        }
        for c in g["clampInt"].as_array().unwrap() {
            let num = |v: &Value| match v.as_str() {
                Some("NaN") => f64::NAN,
                Some("Infinity") => f64::INFINITY,
                _ => v.as_f64().unwrap(),
            };
            assert_eq!(clamp_int(num(&c["n"]), c["lo"].as_f64().unwrap(), c["hi"].as_f64().unwrap(), c["fb"].as_f64().unwrap()), c["out"].as_f64().unwrap(), "clampInt {}", c["n"]);
        }
    }

    #[test]
    fn sprites_match_today() {
        let g = golden();
        for (w, want) in WAYS.iter().zip(g["ways"].as_array().unwrap()) {
            assert_eq!((w.id, w.name, w.term, w.blurb), (want["id"].as_str().unwrap(), want["name"].as_str().unwrap(), want["term"].as_str().unwrap(), want["blurb"].as_str().unwrap()));
            assert_eq!(w.tag, want["tag"].as_str());
        }
        for (s, want) in SIZE_CHOICES.iter().zip(g["sizeChoices"].as_array().unwrap()) {
            assert_eq!(*s, (want["w"].as_f64().unwrap(), want["h"].as_f64().unwrap()));
        }
        for c in g["sprites"].as_array().unwrap() {
            steady();
            let way = match c["way"].as_str().unwrap() {
                "picture" => Way::Picture,
                "animation" => Way::Animation,
                "boards" => Way::Boards,
                _ => Way::Sheet,
            };
            let mut blobs = Blobs::new();
            let doc = new_sprite_doc(way, c["width"].as_f64().unwrap(), c["height"].as_f64().unwrap(), &mut blobs).unwrap();
            assert_eq!(plain(doc, &blobs), c["doc"], "the {} sprite {}x{}", c["way"], c["width"], c["height"]);
        }
        set_uid_source(None);
    }

    #[test]
    fn blank_and_labels_match_today() {
        for (p, c) in PRESETS.iter().zip(golden()["blank"].as_array().unwrap()) {
            let doc = doc_from_preset(p);
            assert_eq!(is_blank_doc(&doc, &Blobs::new()), c["blank"].as_bool().unwrap());
            assert_eq!(size_label(&doc), c["label"].as_str().unwrap());
        }
    }

    /// Writes the pixel sprites the task-eval pictures open (`cargo test -p fl-app make_the_picture_sprites -- --ignored`), into the folder in
    /// `FRAMELING_PICTURE_DIR`. Not a check, a way to get a drawing with some pixels painted on it.
    #[test]
    #[ignore]
    fn make_the_picture_sprites() {
        let Ok(dir) = std::env::var("FRAMELING_PICTURE_DIR") else { return };
        for (name, way) in [("sprite", Way::Animation), ("boards", Way::Boards)] {
            let mut blobs = Blobs::new();
            let mut doc = new_sprite_doc(way, 32.0, 32.0, &mut blobs).unwrap();
            // A round blob of a few colours on the first frame.
            let mut px = vec![0u8; 32 * 32 * 4];
            for y in 0..32usize {
                for x in 0..32usize {
                    let (dx, dy) = (x as f64 - 15.5, y as f64 - 15.5);
                    let r = (dx * dx + dy * dy).sqrt();
                    if r < 11.0 {
                        let c: [u8; 4] = if r < 5.0 { [255, 201, 74, 255] } else if dy < 0.0 { [236, 112, 99, 255] } else { [120, 90, 190, 255] };
                        px[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4].copy_from_slice(&c);
                    }
                }
            }
            let id = doc["layers"][0]["cels"][0]["drawingId"].as_str().unwrap().to_string();
            blobs.insert(format!("drawing:{id}"), px);
            doc["drawings"][&id]["width"] = json!(32);
            doc["drawings"][&id]["height"] = json!(32);
            let bytes = fl_format::save::save_file(&doc, &blobs, "t", "2026-12-01T00:00:00.000Z", &Default::default()).unwrap();
            std::fs::write(std::path::Path::new(&dir).join(format!("{name}.frameling")), bytes).unwrap();
        }
    }

    #[test]
    fn a_new_drawing_starts_with_the_pencil_for_pixel_art_and_the_brush_for_the_rest() {
        let mut blobs = Blobs::new();
        let sprite = new_sprite_doc(Way::Sheet, 16.0, 16.0, &mut blobs).unwrap();
        assert_eq!(fresh_tool(&sprite), "pencil");
        for p in PRESETS.iter() {
            let d = doc_from_preset(p);
            assert_eq!(fresh_tool(&d), if p.pixel_size.is_some() { "pencil" } else { "brush" }, "{}", p.title);
        }
        assert_eq!(fresh_tool(&json!({"layers": [{"kind": "vector"}]})), "brush");
        assert_eq!(fresh_tool(&json!({"width": 1280, "height": 720, "layers": [{"kind": "pixel", "pixelSize": 1}]})), "brush", "a painting");
    }

    /// A tool's size is the size it draws: nothing you can start has one art pixel stand for several page pixels.
    #[test]
    fn every_way_to_start_pixel_art_is_one_to_one() {
        fn sizes(v: &Value, out: &mut Vec<f64>) {
            match v {
                Value::Object(m) => {
                    out.extend(m.get("pixelSize").and_then(Value::as_f64));
                    m.values().for_each(|x| sizes(x, out));
                }
                Value::Array(a) => a.iter().for_each(|x| sizes(x, out)),
                _ => {}
            }
        }
        let one_to_one = |doc: &Value, what: &str, pixel: bool| {
            let mut all = Vec::new();
            sizes(doc, &mut all);
            assert!(all.iter().all(|s| *s == 1.0), "{what}: {all:?}");
            assert_eq!(!all.is_empty(), pixel, "{what}");
        };
        for p in PRESETS.iter() {
            one_to_one(&doc_from_preset(p), p.title, p.pixel_size.is_some());
        }
        for w in WAYS.iter() {
            one_to_one(&new_sprite_doc(w.way, 32.0, 32.0, &mut Blobs::new()).unwrap(), w.name, true);
        }
        for t in crate::app::files::templates::all() {
            one_to_one(&t.make().0, &t.name, t.kind == crate::app::files::templates::Kind::Pixel);
        }
        // A form remembered from before, when it asked for the size of one pixel.
        let old = CustomSpec::clean(&json!({"width": 32, "height": 32, "pixel": true, "pixelSize": 8}));
        assert_eq!(old.size(), (32.0, 32.0));
        one_to_one(&doc_from_custom(&old), "Custom", true);
    }
}

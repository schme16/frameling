//! The drawings the New drawing screen makes: today's presets, the Custom form's settings and the documents they build
//! (`src/ui/presets.ts`, `newDoc` in `src/core/doc.ts`, and `newSpriteDoc` in `src/pixel/way.ts` for the ways that need no
//! artboards). Held to `goldens/save/new-docs.json`, with the same ids in the same order.

use fl_doc::doc::{new_pixel_layer, new_vector_layer, uid};
use fl_format::load::Blobs;
use fl_format::load::js::n;
use serde_json::{Map, Value, json};

/// The format version a new drawing is made at (`FORMAT_VERSION` in `src/core/format.ts`).
pub const NEW_DOC_VERSION: i64 = 3;

pub const DEFAULT_SWATCHES: [(&str, &str); 10] = [("Ink", "#1d1b26"), ("Paper", "#fffaf0"), ("Sunny", "#ffc94a"), ("Peach", "#ff9e6d"), ("Rose", "#ff6f91"), ("Grape", "#9b7bff"), ("Sky", "#5ab8ff"), ("Mint", "#4fd1a5"), ("Leaf", "#6abf4b"), ("Stone", "#8a8598")];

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

// ---------------------------------------------------------------- the documents

/// What `newDoc` takes.
#[derive(Clone, Debug, Default)]
pub struct NewDoc {
    pub name: Option<String>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub fps: Option<f64>,
    pub length: Option<f64>,
    /// None is the white page; Some(None) is see-through.
    pub background: Option<Option<String>>,
    pub animated: Option<bool>,
    pub pixel_size: Option<f64>,
}

/// `newDoc`: an empty drawing with one layer and the usual swatches.
pub fn new_doc(o: &NewDoc) -> Value {
    let mut m = Map::new();
    m.insert("format".into(), json!("frameling"));
    m.insert("version".into(), json!(NEW_DOC_VERSION));
    m.insert("lineage".into(), json!(true));
    m.insert("id".into(), json!(uid("d")));
    m.insert("name".into(), json!(o.name.clone().unwrap_or_else(|| "Untitled".into())));
    m.insert("width".into(), n(o.width.unwrap_or(1280.0)));
    m.insert("height".into(), n(o.height.unwrap_or(720.0)));
    m.insert("fps".into(), n(o.fps.unwrap_or(12.0)));
    // A still picture is one frame; asking for no animation without a length gives that.
    m.insert("length".into(), n(o.length.unwrap_or(if o.animated == Some(false) { 1.0 } else { 24.0 })));
    if let Some(a) = o.animated {
        m.insert("animated".into(), json!(a));
    }
    m.insert("background".into(), match &o.background {
        None => json!("#ffffff"),
        Some(b) => json!(b),
    });
    // The swatches take their ids before the layer does (`doc.swatches` is built first in `newDoc`).
    let swatches: Vec<Value> = DEFAULT_SWATCHES.iter().map(|(name, color)| json!({"id": uid("s"), "name": name, "color": color})).collect();
    let layer = match o.pixel_size {
        Some(ps) => new_pixel_layer("Layer 1", ps),
        None => new_vector_layer("Layer 1"),
    };
    m.insert("layers".into(), json!([layer]));
    m.insert("drawings".into(), json!({}));
    m.insert("clips".into(), json!([]));
    m.insert("markers".into(), json!([]));
    m.insert("swatches".into(), Value::Array(swatches));
    Value::Object(m)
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
    /// Pixel art: the size of one art pixel in document units.
    pub pixel_size: Option<f64>,
    pub length: Option<f64>,
    /// Pixel art: the art grid, for the card's label.
    pub grid: Option<(f64, f64)>,
}

pub const PRESETS: [Preset; 4] = [
    Preset { id: "doodle", title: "Doodle", blurb: "A roomy wide page for sketching and cartoons.", icon: "brush", width: 1280.0, height: 720.0, fps: 12.0, pixel_size: None, length: None, grid: None },
    Preset { id: "square", title: "Square", blurb: "Good for icons, stickers and posts.", icon: "rect", width: 1080.0, height: 1080.0, fps: 12.0, pixel_size: None, length: None, grid: None },
    Preset { id: "game-sprite", title: "Game sprite", blurb: "Pixel art on a 64 by 64 grid, for characters and tiles.", icon: "pixel", width: 512.0, height: 512.0, fps: 12.0, pixel_size: Some(8.0), length: Some(START_PICTURE), grid: Some((64.0, 64.0)) },
    Preset { id: "tiny-sprite", title: "Tiny sprite", blurb: "Pixel art on a 32 by 32 grid. Chunky and charming.", icon: "heart", width: 512.0, height: 512.0, fps: 12.0, pixel_size: Some(16.0), length: Some(START_PICTURE), grid: Some((32.0, 32.0)) },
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
    pub pixel_size: f64,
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
        CustomSpec { name: NAME_START.into(), width: FIRST_VECTOR.0, height: FIRST_VECTOR.1, fps: DEFAULT_FPS, pixel: false, pixel_size: 8.0, dpi: None, animate: Some(false), away: None }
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
        m.insert("pixelSize".into(), n(self.pixel_size));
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
            pixel_size: clamp_int(num("pixelSize"), 1.0, 64.0, 8.0),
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
            let ps = clamp_int(self.pixel_size, 1.0, 64.0, 8.0);
            (clamp_int(self.width, 1.0, 512.0, 64.0) * ps, clamp_int(self.height, 1.0, 512.0, 64.0) * ps)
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
    let mut doc = new_doc(&NewDoc { name: Some(name), width: Some(w), height: Some(h), fps: Some(fps), animated: Some(animated), length, pixel_size: c.pixel.then(|| clamp_int(c.pixel_size, 1.0, 64.0, 8.0)), ..Default::default() });
    let dpi = clean_dpi(c.dpi);
    if !c.pixel && dpi != DEFAULT_DPI {
        doc["dpi"] = n(dpi);
    }
    doc
}

// ---------------------------------------------------------------- pixel art starters

/// The four ways to make a sprite (`WAYS`). The two that put the frames on artboards need the artboards the native app does not
/// have yet.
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

/// Document pixels in one art pixel, so a sprite fills about 512 document pixels whatever its size.
pub fn pixel_size_for(width: f64, height: f64) -> f64 {
    1f64.max((512.0 / 1f64.max(width).max(height)).floor())
}

/// `newSpriteDoc` for a picture or an animation. The two ways with artboards are None.
pub fn new_sprite_doc(way: Way, width: f64, height: f64, blobs: &mut Blobs) -> Option<Value> {
    if matches!(way, Way::Boards | Way::Sheet) {
        return None;
    }
    let (w, h) = (1f64.max(round(width)), 1f64.max(round(height)));
    let ps = pixel_size_for(w, h);
    let frames = if way == Way::Picture { START_PICTURE } else { START_ANIMATION };
    let mut doc = new_doc(&NewDoc { name: Some("Untitled pixel art".into()), width: Some(w * ps), height: Some(h * ps), fps: Some(12.0), length: Some(frames), background: Some(None), pixel_size: Some(ps), ..Default::default() });
    let mut cels = Vec::new();
    let mut drawings = Map::new();
    for i in 0..frames as i64 {
        // A new picture has nothing painted yet, so it holds no pixels.
        let id = uid("p");
        blobs.insert(format!("drawing:{id}"), Vec::new());
        drawings.insert(id.clone(), json!({"id": id, "kind": "pixel", "width": 0, "height": 0, "pixels": {"$blob": format!("drawing:{id}")}}));
        cels.push(json!({"id": uid("c"), "start": i, "length": 1, "drawingId": id}));
    }
    doc["layers"][0]["cels"] = Value::Array(cels);
    doc["layers"][0]["name"] = json!("Sprite");
    doc["drawings"] = Value::Object(drawings);
    if way == Way::Animation {
        doc["clips"] = json!([{"id": uid("q"), "name": "idle", "start": 0, "end": n(frames - 1.0), "loop": true}]);
    }
    doc["sprite"] = json!({"way": if way == Way::Picture { "picture" } else { "animation" }});
    Some(doc)
}

// ---------------------------------------------------------------- small facts about a made drawing

#[cfg(test)]
/// True when nothing is drawn yet: no shapes and no coloured pixels in any drawing. Blank starters show as sizes.
pub fn is_blank_doc(doc: &Value, blobs: &Blobs) -> bool {
    let Some(ds) = doc.get("drawings").and_then(Value::as_object) else { return true };
    for d in ds.values() {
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
        s.pixel_size = f("pixelSize").unwrap();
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
        for c in g["pixelSizeFor"].as_array().unwrap() {
            assert_eq!(pixel_size_for(c["w"].as_f64().unwrap(), c["h"].as_f64().unwrap()), c["ps"].as_f64().unwrap());
        }
        for c in g["sprites"].as_array().unwrap() {
            steady();
            let way = if c["way"] == "picture" { Way::Picture } else { Way::Animation };
            let mut blobs = Blobs::new();
            let doc = new_sprite_doc(way, c["width"].as_f64().unwrap(), c["height"].as_f64().unwrap(), &mut blobs).unwrap();
            assert_eq!(plain(doc, &blobs), c["doc"], "the {} sprite {}x{}", c["way"], c["width"], c["height"]);
        }
        set_uid_source(None);
        assert!(new_sprite_doc(Way::Boards, 16.0, 16.0, &mut Blobs::new()).is_none());
    }

    #[test]
    fn blank_and_labels_match_today() {
        for (p, c) in PRESETS.iter().zip(golden()["blank"].as_array().unwrap()) {
            let doc = doc_from_preset(p);
            assert_eq!(is_blank_doc(&doc, &Blobs::new()), c["blank"].as_bool().unwrap());
            assert_eq!(size_label(&doc), c["label"].as_str().unwrap());
        }
    }
}

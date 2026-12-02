//! "Recolour the whole drawing" (`src/tools/recolour.ts`): one colour swapped for another on every frame and layer, in vector
//! shapes (fills, lines, gradients, text, particles, symbol washes) and pixel drawings, plus the swatches, the stage colour and the
//! colours in layer, folder and symbol effects. With "close colours too", colours near the one picked shift by the same amount, so
//! shading made from nearby colours comes along. Pure: works on a document and gives a new one, held to goldens from today's
//! TypeScript (`test/native/recolour.gen.test.ts`, `native/goldens/recolour`).
//!
//! Left out: a variation that is open (its colours change as a whole, as its colourway). The window says so and does not run.

use crate::mask::{mask_count, Mask};
use fl_doc::draft::Draft;
use fl_doc::jv::{list, s};
use fl_doc::path;
use fl_format::blobs::Blobs;
use fl_format::variations::recolour_shape;
use fl_pen::js_round;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

type Rgb = [u8; 3];

/// A colour string as its red, green and blue and whatever follows them (the see-through part, kept as written).
fn parse(c: &str) -> Option<(Rgb, String)> {
    let t = c.trim_matches(fl_format::load::js::is_ws);
    let t = t.strip_prefix('#').unwrap_or(t);
    let n = t.chars().count();
    if !t.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    let t: String = if n == 3 || n == 4 { t.chars().flat_map(|ch| [ch, ch]).collect() } else { t.to_string() };
    if t.len() != 6 && t.len() != 8 {
        return None;
    }
    let h = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).unwrap();
    Some(([h(0), h(2), h(4)], t[6..].to_string()))
}

fn hex(rgb: Rgb, alpha: &str) -> String {
    format!("#{:02x}{:02x}{:02x}{alpha}", rgb[0], rgb[1], rgb[2])
}

/// Largest RGB distance that counts as close at closeness 100.
const MAX_DIST: f64 = 160.0;

/// Maps one colour to its new colour (or None to leave it). See-through stays as it was.
pub fn colour_mapper(from: &str, to: &str, closeness: f64) -> impl Fn(Rgb) -> Option<Rgb> {
    let (f, t) = (parse(from).map(|p| p.0), parse(to).map(|p| p.0));
    let reach = (closeness.clamp(0.0, 100.0) / 100.0) * MAX_DIST;
    move |c: Rgb| {
        let (f, t) = (f?, t?);
        if c == f {
            return Some(t);
        }
        if reach <= 0.0 {
            return None;
        }
        let (dr, dg, db) = (c[0] as f64 - f[0] as f64, c[1] as f64 - f[1] as f64, c[2] as f64 - f[2] as f64);
        let dist = (dr * dr + dg * dg + db * db).sqrt();
        if dist > reach {
            return None;
        }
        let one = |i: usize| js_round(c[i] as f64 + (t[i] as f64 - f[i] as f64)).clamp(0.0, 255.0) as u8;
        Some([one(0), one(1), one(2)])
    }
}

/// Where a recolour reaches. Everything is the default; the others are this layer, this frame and the selection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Where {
    All,
    Layer,
    Frame,
    Selection,
}

impl Where {
    pub fn from_word(w: &str) -> Where {
        match w {
            "layer" => Where::Layer,
            "frame" => Where::Frame,
            "selection" => Where::Selection,
            _ => Where::All,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Where::All => "all",
            Where::Layer => "layer",
            Where::Frame => "frame",
            Where::Selection => "selection",
        }
    }
}

/// What a scope narrows a drawing to: some shapes, some pixels, or (both None) all of it.
#[derive(Clone, Debug, Default)]
pub struct Part {
    pub shapes: Option<HashSet<String>>,
    pub mask: Option<Mask>,
}

/// A part of the animation to recolour: the drawings to visit and the layers whose effect colours change too. Swatches, the
/// stage colour, folders and symbols are the whole animation's, so a scope leaves them alone.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    pub drawings: HashMap<String, Option<Part>>,
    pub layers: HashSet<String>,
}

/// What the window knows about where the person is.
#[derive(Clone, Debug, Default)]
pub struct Place {
    pub frame: i64,
    pub layer_id: Option<String>,
    /// Selected shapes (ids).
    pub selection: Vec<String>,
    /// The pixel selection on the active pixel layer.
    pub pixel_mask: Option<Mask>,
}

fn mask_has(m: &Mask, x: i64, y: i64) -> bool {
    x >= 0 && y >= 0 && (x as usize) < m.width && (y as usize) < m.height && m.bits[y as usize * m.width + x as usize] == 1
}

/// True when something is selected that a recolour can be limited to.
pub fn has_selection(place: &Place) -> bool {
    !place.selection.is_empty() || place.pixel_mask.as_ref().is_some_and(|m| mask_count(m) > 0)
}

/// The cel showing on a layer at a frame.
fn cel_at(layer: &Value, frame: i64) -> Option<&Value> {
    for c in list(layer, "cels") {
        let (start, len) = (c.get("start").and_then(Value::as_f64).unwrap_or(0.0), c.get("length").and_then(Value::as_f64).unwrap_or(0.0));
        let fr = frame as f64;
        if fr >= start && fr < start + len {
            return Some(c);
        }
        if start > fr {
            break;
        }
    }
    None
}

fn recolourable(doc: &Value, id: &str) -> bool {
    matches!(fl_format::packed::drawing(doc, id).as_deref().and_then(|d| s(d, "kind")), Some("vector" | "pixel"))
}

/// The part of the animation for `which`, or None for all of it. This layer: every drawing the layer has, and its effects. This
/// frame: the drawing showing on each layer at this frame (a drawing held for several frames changes on all of them). The
/// selection: the selected shapes, and the selected pixels on the active pixel layer.
pub fn scope_of(doc: &Value, which: Where, place: &Place) -> Option<Scope> {
    if which == Where::All {
        return None;
    }
    let mut scope = Scope::default();
    let layers = list(doc, "layers");
    let layer = place.layer_id.as_deref().and_then(|id| layers.iter().find(|l| s(l, "id") == Some(id))).or_else(|| layers.last());
    match which {
        Where::Layer => {
            if let Some(layer) = layer {
                scope.layers.insert(s(layer, "id").unwrap_or("").to_string());
                for c in list(layer, "cels") {
                    if let Some(id) = s(c, "drawingId").filter(|id| recolourable(doc, id)) {
                        scope.drawings.insert(id.to_string(), None);
                    }
                }
            }
        }
        Where::Frame => {
            for l in layers {
                if let Some(id) = cel_at(l, place.frame).and_then(|c| s(c, "drawingId")).filter(|id| recolourable(doc, id)) {
                    scope.drawings.insert(id.to_string(), None);
                }
            }
        }
        _ => {
            // Shapes are looked for in the drawings showing at this frame; pixels in the active pixel layer's.
            let ids: HashSet<&str> = place.selection.iter().map(String::as_str).collect();
            if !ids.is_empty() {
                for l in layers {
                    let Some(d) = cel_at(l, place.frame).and_then(|c| s(c, "drawingId")).and_then(|id| fl_format::packed::drawing(doc, id)) else { continue };
                    let d = &*d;
                    if s(d, "kind") != Some("vector") {
                        continue;
                    }
                    let mine: HashSet<String> = list(d, "shapes").iter().filter_map(|sh| s(sh, "id")).filter(|id| ids.contains(id)).map(String::from).collect();
                    if !mine.is_empty() {
                        scope.drawings.insert(s(d, "id").unwrap_or("").to_string(), Some(Part { shapes: Some(mine), mask: None }));
                    }
                }
            }
            if let (Some(layer), Some(mask)) = (layer.filter(|l| s(l, "kind") == Some("pixel")), place.pixel_mask.as_ref().filter(|m| mask_count(m) > 0)) {
                if let Some(id) = cel_at(layer, place.frame).and_then(|c| s(c, "drawingId")).filter(|id| doc.get("drawings").and_then(|d| d.get(*id)).and_then(|d| s(d, "kind")) == Some("pixel")) {
                    scope.drawings.insert(id.to_string(), Some(Part { shapes: None, mask: Some(mask.clone()) }));
                }
            }
        }
    }
    Some(scope)
}

/// How a recolour was asked for.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// 0 = exactly this colour only, up to 100 = very loosely.
    pub closeness: f64,
    /// Also change the stage colour when it matches.
    pub background: bool,
    /// Only this part of the animation (None = all of it).
    pub scope: Option<Scope>,
}

/// What a recolour made.
#[derive(Clone, Debug)]
pub struct Recoloured {
    /// The document with the colours swapped. A pixel drawing that changed points at a new blob named in `blobs`.
    pub doc: Value,
    /// The new pixel arrays, by the key the document names them with.
    pub blobs: Vec<(String, Vec<u8>)>,
    /// Colours changed in shapes, swatches, the stage and effects.
    pub colours: usize,
    pub pixels: usize,
    /// The drawings that changed.
    pub drawings: Vec<String>,
    /// The colours that were swapped in drawings, and what each became.
    pub swaps: Vec<(String, String)>,
}

impl Recoloured {
    pub fn nothing(&self) -> bool {
        self.colours == 0 && self.pixels == 0
    }
}

/// The key a changed pixel drawing's new bytes go by in [`Recoloured::blobs`].
pub fn blob_key(drawing: &str) -> String {
    format!("recolour:{drawing}")
}

struct Mapper<'a> {
    map: &'a dyn Fn(Rgb) -> Option<Rgb>,
    count: std::cell::Cell<usize>,
    swaps: std::cell::RefCell<Vec<(String, String)>>,
    note_swaps: bool,
}

impl Mapper<'_> {
    fn note(&self, from: String, to: String) {
        let mut sw = self.swaps.borrow_mut();
        match sw.iter_mut().find(|(a, _)| *a == from) {
            Some(slot) => slot.1 = to,
            None => sw.push((from, to)),
        }
    }

    /// A colour string with the swap made (the same string when it is no colour or nothing changes it), counting what it changes.
    fn colour(&self, c: &str) -> String {
        let Some((rgb, alpha)) = parse(c) else { return c.to_string() };
        let Some(m) = (self.map)(rgb) else { return c.to_string() };
        let out = hex(m, &alpha);
        if out.to_lowercase() != c.to_lowercase() {
            self.count.set(self.count.get() + 1);
            if self.note_swaps {
                self.note(hex(rgb, ""), hex(m, ""));
            }
        }
        out
    }
}

fn recolour_effects(fx: Option<&Value>, f: &Mapper) -> Option<Value> {
    let Value::Array(list) = fx? else { return None };
    let mut changed = false;
    let out: Vec<Value> = list
        .iter()
        .map(|e| {
            let Some(Value::Object(values)) = e.get("values") else { return e.clone() };
            let mut next: Option<Map<String, Value>> = None;
            for (k, v) in values {
                let Some(text) = v.as_str().filter(|t| t.starts_with('#')) else { continue };
                let n = f.colour(text);
                if n == text {
                    continue;
                }
                next.get_or_insert_with(|| values.clone()).insert(k.clone(), json!(n));
            }
            match next {
                None => e.clone(),
                Some(values) => {
                    changed = true;
                    let mut o = e.as_object().cloned().unwrap_or_default();
                    o.insert("values".into(), Value::Object(values));
                    Value::Object(o)
                }
            }
        })
        .collect();
    changed.then(|| Value::Array(out))
}

fn recolour_layers(layers: &[Value], f: &Mapper, only: Option<&HashSet<String>>) -> Vec<Value> {
    layers
        .iter()
        .map(|l| {
            if only.is_some_and(|o| !o.contains(s(l, "id").unwrap_or(""))) {
                return l.clone();
            }
            match recolour_effects(l.get("effects"), f) {
                None => l.clone(),
                Some(effects) => {
                    let mut o = l.as_object().cloned().unwrap_or_default();
                    o.insert("effects".into(), effects);
                    Value::Object(o)
                }
            }
        })
        .collect()
}

/// A pixel drawing with the colour swapped: the new bytes and how many pixels changed, or None when nothing did.
fn recolour_pixels(d: &Value, bytes: &[u8], map: &dyn Fn(Rgb) -> Option<Rgb>, f: &Mapper, only: Option<&Part>) -> Option<(Vec<u8>, usize)> {
    let width = d.get("width").and_then(Value::as_f64).unwrap_or(0.0).max(1.0) as usize;
    let (ox, oy) = (d.get("x").and_then(Value::as_f64).unwrap_or(0.0) as i64, d.get("y").and_then(Value::as_f64).unwrap_or(0.0) as i64);
    let mask = only.and_then(|p| p.mask.as_ref());
    let mut out: Option<Vec<u8>> = None;
    let mut pixels = 0;
    // Most pixel art uses few colours, so each colour is looked up once.
    let mut memo: HashMap<[u8; 3], Option<Rgb>> = HashMap::new();
    for i in (0..bytes.len().saturating_sub(3)).step_by(4) {
        if bytes[i + 3] == 0 {
            continue;
        }
        // A pixel selection is on the whole art grid; the drawing is a block at (x, y) on it.
        if let Some(mask) = mask {
            let n = i >> 2;
            if !mask_has(mask, ox + (n % width) as i64, oy + (n / width) as i64) {
                continue;
            }
        }
        let c = [bytes[i], bytes[i + 1], bytes[i + 2]];
        let m = *memo.entry(c).or_insert_with(|| map(c).filter(|m| *m != c));
        let Some(m) = m else { continue };
        if f.note_swaps {
            f.note(hex(c, ""), hex(m, ""));
        }
        let o = out.get_or_insert_with(|| bytes.to_vec());
        o[i..i + 3].copy_from_slice(&m);
        pixels += 1;
    }
    out.map(|o| (o, pixels))
}

/// The document with `from` swapped for `to` everywhere (or only in `opts.scope`). Unchanged parts stay as they were.
pub fn recolour_doc(doc: &Value, blobs: &Blobs, from: &str, to: &str, opts: &Options) -> Recoloured {
    let map = colour_mapper(from, to, opts.closeness);
    let only = opts.scope.as_ref();
    // Colours in drawings are noted as swaps; the rest are only counted.
    let f = Mapper { map: &map, count: Default::default(), swaps: Default::default(), note_swaps: true };
    let fx = Mapper { map: &map, count: Default::default(), swaps: Default::default(), note_swaps: false };
    let mut pixels = 0;
    let mut changed: Vec<String> = Vec::new();
    let mut new_drawings: Vec<(String, Value)> = Vec::new();
    let mut new_blobs: Vec<(String, Vec<u8>)> = Vec::new();
    if let Some(Value::Object(all)) = doc.get("drawings") {
        for (id, d) in all {
            if only.is_some_and(|o| !o.drawings.contains_key(id)) {
                continue;
            }
            // A packed drawing is read in the open, one at a time.
            let d = fl_format::packed::resolve(d);
            let d = &*d;
            let part = only.and_then(|o| o.drawings.get(id)).and_then(|p| p.as_ref());
            match s(d, "kind") {
                Some("vector") => {
                    let Value::Array(shapes) = d.get("shapes").unwrap_or(&Value::Null) else { continue };
                    let mut any = false;
                    let next: Vec<Value> = shapes
                        .iter()
                        .map(|sh| {
                            if part.and_then(|p| p.shapes.as_ref()).is_some_and(|keep| !keep.contains(s(sh, "id").unwrap_or(""))) {
                                return sh.clone();
                            }
                            match sh.as_object().and_then(|so| recolour_shape(so, &|c: &str| f.colour(c))) {
                                Some(n) => {
                                    any = true;
                                    Value::Object(n)
                                }
                                None => sh.clone(),
                            }
                        })
                        .collect();
                    if any {
                        let mut o = d.as_object().cloned().unwrap_or_default();
                        o.insert("shapes".into(), Value::Array(next));
                        changed.push(id.clone());
                        new_drawings.push((id.clone(), Value::Object(o)));
                    }
                }
                Some("pixel") => {
                    let Some(bytes) = fl_format::variations::pixels_of(d.as_object().unwrap_or(&Map::new()), blobs) else { continue };
                    if let Some((px, n)) = recolour_pixels(d, bytes, &map, &f, part) {
                        pixels += n;
                        let key = blob_key(id);
                        let mut o = d.as_object().cloned().unwrap_or_default();
                        o.insert("pixels".into(), json!({"$blob": key}));
                        new_blobs.push((key, px));
                        changed.push(id.clone());
                        new_drawings.push((id.clone(), Value::Object(o)));
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = doc.clone();
    if let Some(Value::Object(all)) = out.get_mut("drawings") {
        for (id, d) in new_drawings {
            all.insert(id, d);
        }
    }
    // Swatches belong to the whole animation: a scope leaves them.
    if only.is_none() {
        if let Some(Value::Array(sw)) = out.get_mut("swatches") {
            for sw in sw.iter_mut() {
                if let Some(c) = sw.get("color").and_then(Value::as_str) {
                    let n = fx.colour(c);
                    if n != c {
                        sw["color"] = json!(n);
                    }
                }
            }
        }
        if opts.background {
            if let Some(bg) = doc.get("background").and_then(Value::as_str).filter(|b| !b.is_empty()) {
                out["background"] = json!(fx.colour(bg));
            }
        }
    }
    // Effects on layers, folders and the layers inside symbols.
    let layers = recolour_layers(list(doc, "layers"), &fx, only.map(|o| &o.layers));
    if out.get("layers").is_some() {
        out["layers"] = Value::Array(layers);
    }
    if only.is_none() {
        if let Some(Value::Object(folders)) = out.get_mut("folders") {
            for fo in folders.values_mut() {
                if let Some(effects) = recolour_effects(fo.get("effects"), &fx) {
                    fo["effects"] = effects;
                }
            }
        }
        if let Some(Value::Object(symbols)) = out.get_mut("symbols") {
            for sy in symbols.values_mut() {
                let layers = recolour_layers(list(sy, "layers"), &fx, None);
                if sy.get("layers").is_some() {
                    sy["layers"] = Value::Array(layers);
                }
            }
        }
    }
    let colours = f.count.get() + fx.count.get();
    let swaps = f.swaps.into_inner();
    Recoloured { doc: out, blobs: new_blobs, colours, pixels, drawings: changed, swaps }
}

/// The colours a drawing uses, most used first (shapes count once each, pixels by how many there are, scaled down).
pub fn used_colours(doc: &Value, blobs: &Blobs, limit: usize, only: Option<&Scope>) -> Vec<String> {
    let mut counts: Vec<(String, f64)> = Vec::new();
    let mut note = |c: Option<&str>, n: f64| {
        let Some((rgb, _)) = c.and_then(parse) else { return };
        let k = hex(rgb, "");
        match counts.iter_mut().find(|(a, _)| *a == k) {
            Some(slot) => slot.1 += n,
            None => counts.push((k, n)),
        }
    };
    if let Some(Value::Object(all)) = doc.get("drawings") {
        for (id, d) in all {
            if only.is_some_and(|o| !o.drawings.contains_key(id)) {
                continue;
            }
            // A packed drawing is read in the open, one at a time.
            let d = fl_format::packed::resolve(d);
            let d = &*d;
            let part = only.and_then(|o| o.drawings.get(id)).and_then(|p| p.as_ref());
            match s(d, "kind") {
                Some("vector") => {
                    for sh in list(d, "shapes") {
                        if part.and_then(|p| p.shapes.as_ref()).is_some_and(|keep| !keep.contains(s(sh, "id").unwrap_or(""))) {
                            continue;
                        }
                        for c in shape_colours(sh) {
                            note(Some(&c), 1.0);
                        }
                    }
                }
                Some("pixel") => {
                    let Some(bytes) = fl_format::variations::pixels_of(d.as_object().unwrap_or(&Map::new()), blobs) else { continue };
                    let width = d.get("width").and_then(Value::as_f64).unwrap_or(0.0).max(1.0) as usize;
                    let (ox, oy) = (d.get("x").and_then(Value::as_f64).unwrap_or(0.0) as i64, d.get("y").and_then(Value::as_f64).unwrap_or(0.0) as i64);
                    let mask = part.and_then(|p| p.mask.as_ref());
                    let mut local: Vec<(u32, usize)> = Vec::new();
                    for i in (0..bytes.len().saturating_sub(3)).step_by(4) {
                        if bytes[i + 3] == 0 {
                            continue;
                        }
                        if let Some(mask) = mask {
                            let n = i >> 2;
                            if !mask_has(mask, ox + (n % width) as i64, oy + (n / width) as i64) {
                                continue;
                            }
                        }
                        let k = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | bytes[i + 2] as u32;
                        match local.iter_mut().find(|(a, _)| *a == k) {
                            Some(slot) => slot.1 += 1,
                            None => local.push((k, 1)),
                        }
                    }
                    for (k, n) in local {
                        note(Some(&format!("#{k:06x}")), js_round(n as f64 / 16.0).max(1.0));
                    }
                }
                _ => {}
            }
        }
    }
    let note_fx = |fx: Option<&Value>, note: &mut dyn FnMut(Option<&str>, f64)| {
        for e in fx.and_then(Value::as_array).into_iter().flatten() {
            for v in e.get("values").and_then(Value::as_object).into_iter().flat_map(|o| o.values()) {
                if let Some(t) = v.as_str().filter(|t| t.starts_with('#')) {
                    note(Some(t), 1.0);
                }
            }
        }
    };
    for l in list(doc, "layers") {
        if only.is_none_or(|o| o.layers.contains(s(l, "id").unwrap_or(""))) {
            note_fx(l.get("effects"), &mut note);
        }
    }
    if only.is_none() {
        for fo in doc.get("folders").and_then(Value::as_object).into_iter().flat_map(|o| o.values()) {
            note_fx(fo.get("effects"), &mut note);
        }
        for sy in doc.get("symbols").and_then(Value::as_object).into_iter().flat_map(|o| o.values()) {
            for l in list(sy, "layers") {
                note_fx(l.get("effects"), &mut note);
            }
        }
    }
    // A stable sort, most used first: ties keep the order they were first seen in (as an array sort does).
    let mut sorted: Vec<(usize, &(String, f64))> = counts.iter().enumerate().collect();
    sorted.sort_by(|a, b| b.1 .1.partial_cmp(&a.1 .1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    sorted.into_iter().take(limit).map(|(_, (c, _))| c.clone()).collect()
}

/// Every colour a shape is made of (fills, lines, text, particles, gradient stops, a symbol wash).
pub fn shape_colours(sh: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |c: Option<&Value>| {
        if let Some(t) = c.and_then(Value::as_str).filter(|t| !t.is_empty()) {
            out.push(t.to_string());
        }
    };
    let stops = |g: Option<&Value>| -> Vec<Value> { g.map(|g| list(g, "stops").to_vec()).unwrap_or_default() };
    match s(sh, "type") {
        Some("stroke" | "text") => add(sh.get("color")),
        Some("fill") => {
            add(sh.get("color"));
            for st in stops(sh.get("gradient")) {
                add(st.get("color"));
            }
        }
        Some("path") => {
            add(sh.get("fill"));
            add(sh.get("stroke").and_then(|st| st.get("color")));
            for st in stops(sh.get("fillGradient")).into_iter().chain(stops(sh.get("strokeGradient"))) {
                add(st.get("color"));
            }
        }
        Some("particles") => {
            add(sh.get("colorStart"));
            add(sh.get("colorEnd"));
        }
        Some("instance") => add(sh.get("tint").and_then(|t| t.get("color"))),
        _ => {}
    }
    out
}

/// What the window writes into the open document, the same edits today's `applyRecolour` makes: the changed drawings, the swatches
/// that really changed, the stage colour, and the effects on layers, folders and symbols. `keys` says where each changed pixel
/// drawing's new bytes are stored now (the keys in [`Recoloured::blobs`] are only names until the store has given them a place).
pub fn apply_to(d: &mut Draft, r: &Recoloured, keys: &HashMap<String, String>) {
    let doc = r.doc.clone();
    for id in &r.drawings {
        let Some(mut nd) = fl_format::packed::drawing_cloned(&doc, id) else { continue };
        if let Some(key) = nd.get("pixels").and_then(|p| p.get("$blob")).and_then(Value::as_str).and_then(|k| keys.get(k)) {
            nd["pixels"] = json!({"$blob": key});
        }
        d.put_key(&path!["drawings"], id, Some(nd));
    }
    let same = |a: Option<&Value>, b: Option<&Value>| a == b;
    let swatches_differ = list(&doc, "swatches").iter().enumerate().any(|(i, sw)| s(sw, "color") != d.get(&path!["swatches", i]).and_then(|x| s(x, "color")));
    if swatches_differ {
        d.put_key(&path![], "swatches", doc.get("swatches").cloned());
    }
    if !same(doc.get("background"), d.doc().get("background")) {
        d.put_key(&path![], "background", doc.get("background").cloned());
    }
    for (i, l) in list(&doc, "layers").iter().enumerate() {
        let (Some(fx), Some(have)) = (l.get("effects"), d.get(&path!["layers", i])) else { continue };
        if s(have, "id") == s(l, "id") && have.get("effects") != Some(fx) {
            d.put_key(&path!["layers", i], "effects", Some(fx.clone()));
        }
    }
    if let Some(Value::Object(folders)) = doc.get("folders") {
        for (id, fo) in folders {
            let Some(fx) = fo.get("effects") else { continue };
            if d.get(&path!["folders", id]).is_some_and(|h| h.get("effects") != Some(fx)) {
                d.put_key(&path!["folders", id], "effects", Some(fx.clone()));
            }
        }
    }
    if let Some(Value::Object(symbols)) = doc.get("symbols") {
        for (id, sy) in symbols {
            for (i, l) in list(sy, "layers").iter().enumerate() {
                let Some(fx) = l.get("effects") else { continue };
                if d.get(&path!["symbols", id, "layers", i]).is_some_and(|h| s(h, "id") == s(l, "id") && h.get("effects") != Some(fx)) {
                    d.put_key(&path!["symbols", id, "layers", i], "effects", Some(fx.clone()));
                }
            }
        }
    }
}

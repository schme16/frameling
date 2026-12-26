//! `buildDoc` and the readers that need the drawings and layers: the raw `doc.json` Value in, the repaired Doc Value out.

use super::img::{decode_png, trim_pixels};
use super::js::*;
use super::read::*;
use super::shapes::*;
use super::variations::{read_overrides, resolve_after_load, Diffs};
use super::{Blobs, Entries, FileProblem};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

type R<T> = Result<T, FileProblem>;

const LAYER_LABELS: [&str; 8] = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"];
pub const FORMAT_VERSION: f64 = 3.0;

fn damaged() -> FileProblem {
    FileProblem::damaged()
}

/// The placeholder a byte array has in the document Value; the bytes are in `Blobs` under the key.
pub fn blob(key: &str) -> Value {
    Value::Object(make(vec![("$blob", Value::String(key.to_string()))]))
}

fn ids_ok(name: &str, prefix: &str, suffix_ok: impl Fn(&str) -> bool) -> bool {
    // /^<prefix>[A-Za-z0-9_-]+\.<suffix>$/
    let Some(rest) = name.strip_prefix(prefix) else { return false };
    let Some(dot) = rest.rfind('.') else { return false };
    let (stem, ext) = (&rest[..dot], &rest[dot + 1..]);
    !stem.is_empty() && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') && suffix_ok(ext)
}

fn to_u32(f: f64) -> u32 {
    if !f.is_finite() {
        return 0;
    }
    f.trunc().rem_euclid(4294967296.0) as u32
}

pub struct Ctx<'a> {
    pub entries: &'a Entries,
    pub warnings: Vec<String>,
    pub blobs: Blobs,
    drawing_kinds: HashMap<String, String>,
    picture_ids: HashSet<String>,
    /// Redrawn drawings' stored changes, read with the variations and used once the originals are known.
    diffs: Diffs,
    /// The document's own fields in the order the file has them (set by whoever reads the text; `build_doc_with` fills it in otherwise).
    pub top_keys: Vec<String>,
}

impl<'a> Ctx<'a> {
    pub fn new(entries: &'a Entries) -> Self {
        Ctx { entries, warnings: Vec::new(), blobs: Blobs::new(), drawing_kinds: HashMap::new(), picture_ids: HashSet::new(), diffs: Diffs::new(), top_keys: Vec::new() }
    }

    fn warn(&mut self, s: &str) {
        self.warnings.push(s.to_string());
    }

    /// A pixel drawing's text kept as words (`texts`): each needs an id of its own, its words, a colour and a place; its look is kept
    /// as plain settings, each checked again where it is used. Ones that are not well formed are left out, with a warning.
    pub fn read_pixel_texts(&mut self, raw: Option<&Value>) -> Option<Value> {
        let list = arr(raw)?;
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut lost = false;
        for t in list.iter().take(MAX_PIXEL_TEXTS) {
            match read_pixel_text(t) {
                Some(v) if seen.insert(v["id"].as_str().unwrap_or("").to_string()) => out.push(v),
                _ => lost = true,
            }
        }
        if lost || list.len() > MAX_PIXEL_TEXTS {
            self.warn("Some pixel text could not be read and was left out.");
        }
        (!out.is_empty()).then_some(Value::Array(out))
    }

    // ------------------------------------------------------------ audio and pictures

    pub fn unpack_audio(&mut self, raw: Option<&Value>) -> Option<Vec<Value>> {
        let entries = self.entries;
        let list = arr(raw)?;
        let mut out = Vec::new();
        let mut ids: HashSet<String> = HashSet::new();
        for c in list {
            let co = obj(Some(c));
            let id = co.and_then(|c| string(c.get("id")));
            let (Some(c), Some(id)) = (co, id) else {
                self.warn("A sound could not be read and was left out.");
                continue;
            };
            if ids.contains(id) {
                self.warn("A sound could not be read and was left out.");
                continue;
            }
            let name = match string(c.get("name")) {
                Some(nm) if !nm.is_empty() => nm.to_string(),
                _ => "Sound".to_string(),
            };
            let entry_name = string(c.get("data")).filter(|d| ids_ok(d, "audio/", |e| (1..=5).contains(&e.len()) && e.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())));
            let entry = entry_name.and_then(|n| entries.get(n).map(|b| (n, b))).filter(|(_, b)| !b.is_empty());
            let Some((entry_name, bytes)) = entry else {
                self.warn(&format!("The sound \"{name}\" is missing from the file and was left out."));
                continue;
            };
            ids.insert(id.to_string());
            self.blobs.insert(entry_name.to_string(), bytes.clone());
            let mut clip = make(vec![("id", id.into()), ("name", Value::String(name)), ("start", n(round(num(c.get("start"), 0.0)))), ("data", blob(entry_name))]);
            clip.insert("mime".into(), match string(c.get("mime")) { Some(m) if !m.is_empty() => m.into(), _ => "audio/wav".into() });
            if let Some(v) = fin(c.get("volume")) {
                clip.insert("volume".into(), n(v.max(0.0).min(1.0)));
            }
            if is_true(c.get("muted")) {
                clip.insert("muted".into(), Value::Bool(true));
            }
            if let Some(d) = fin(c.get("duration")).filter(|d| *d > 0.0) {
                clip.insert("duration".into(), n(d));
            }
            out.push(Value::Object(clip));
        }
        if out.is_empty() { None } else { Some(out) }
    }

    fn unpack_pictures(&mut self, raw: Option<&Value>) -> Option<Vec<Value>> {
        let entries = self.entries;
        let list = arr(raw)?;
        let mut out = Vec::new();
        let mut ids: HashSet<String> = HashSet::new();
        for c in list {
            let co = obj(Some(c));
            let id = co.and_then(|c| string(c.get("id")));
            let (Some(c), Some(id)) = (co, id) else {
                self.warn("A reference picture could not be read and was left out.");
                continue;
            };
            if ids.contains(id) {
                self.warn("A reference picture could not be read and was left out.");
                continue;
            }
            let name = match string(c.get("name")) {
                Some(nm) if !nm.is_empty() => nm.to_string(),
                _ => "Picture".to_string(),
            };
            let entry_name = string(c.get("data")).filter(|d| ids_ok(d, "pictures/", |e| e == "jpg" || e == "png"));
            let entry = entry_name.and_then(|n| entries.get(n).map(|b| (n, b))).filter(|(_, b)| !b.is_empty());
            let (width, height) = (round(num(c.get("width"), 0.0)), round(num(c.get("height"), 0.0)));
            let Some((entry_name, bytes)) = entry.filter(|_| width >= 1.0 && height >= 1.0) else {
                self.warn(&format!("The reference picture \"{name}\" is missing from the file and was left out."));
                continue;
            };
            ids.insert(id.to_string());
            self.blobs.insert(entry_name.to_string(), bytes.clone());
            out.push(Value::Object(make(vec![
                ("id", id.into()),
                ("name", Value::String(name)),
                ("data", blob(entry_name)),
                ("mime", if string(c.get("mime")) == Some("image/png") { "image/png" } else { "image/jpeg" }.into()),
                ("width", n(width)),
                ("height", n(height)),
            ])));
        }
        if out.is_empty() { None } else { Some(out) }
    }

    fn read_layer_picture(&self, raw: Option<&Value>) -> Option<Value> {
        let raw = obj(raw)?;
        let shots_raw = arr(raw.get("shots"))?;
        let mut shots: Vec<(f64, Obj)> = Vec::new();
        for s in shots_raw {
            let Some(s) = obj(Some(s)) else { continue };
            let Some(pic) = string(s.get("picture")).filter(|p| self.picture_ids.contains(*p)) else { continue };
            let start = 0.0f64.max(round(num(s.get("start"), 0.0)));
            let mut shot = make(vec![("picture", pic.into()), ("start", n(start))]);
            if let Some(l) = fin(s.get("length")).filter(|l| *l >= 1.0) {
                shot.insert("length".into(), n(round(l)));
            }
            shots.push((start, shot));
        }
        if shots.is_empty() {
            return None;
        }
        shots.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let starts: Vec<f64> = shots.iter().map(|s| s.0).collect();
        let unique: Vec<Value> = shots.into_iter().enumerate().filter(|(i, s)| *i == 0 || s.0 != starts[i - 1]).map(|(_, s)| Value::Object(s.1)).collect();
        let sc = num(raw.get("scale"), 1.0);
        let scale = 100.0f64.min(0.01f64.max(if sc > 0.0 { sc } else { 1.0 }));
        let t = num(raw.get("turn"), 0.0);
        let mut r = ((((t + 180.0) % 360.0) + 360.0) % 360.0) - 180.0;
        if r == -180.0 && t > 0.0 {
            r = 180.0;
        }
        let turn = if r == 0.0 { 0.0 } else { round(r * 1000.0) / 1000.0 };
        let mut pic = make(vec![("x", n(num(raw.get("x"), 0.0))), ("y", n(num(raw.get("y"), 0.0))), ("scale", n(scale))]);
        if turn != 0.0 {
            pic.insert("turn".into(), n(turn));
        }
        pic.insert("shots".into(), Value::Array(unique));
        Some(Value::Object(pic))
    }

    // ------------------------------------------------------------ layers

    /// The same reader does the stage's layers and every symbol's. Err means a layer of an unknown kind (a damaged file).
    pub fn read_layers(&mut self, raw_layers: &[Value]) -> R<Vec<Obj>> {
        let mut layers: Vec<Obj> = Vec::new();
        for l in raw_layers {
            let l = match obj(Some(l)) {
                Some(l) if matches!(string(l.get("kind")), Some("vector" | "pixel" | "tilemap" | "camera")) => l,
                _ => return Err(damaged()),
            };
            let kind = string(l.get("kind")).unwrap();
            let mut cels: Vec<Obj> = Vec::new();
            for c in arr(l.get("cels")).map(|a| a.as_slice()).unwrap_or(&[]) {
                let c = match obj(Some(c)) {
                    Some(c) if string(c.get("drawingId")).map(|d| self.drawing_kinds.contains_key(d)).unwrap_or(false) => c,
                    _ => {
                        self.warn("Some frames pointed at a missing drawing and were left empty.");
                        continue;
                    }
                };
                let did = string(c.get("drawingId")).unwrap();
                if self.drawing_kinds[did] != kind {
                    self.warn("A frame held the wrong kind of drawing for its layer and was left empty.");
                    continue;
                }
                let mut cel = make(vec![
                    ("id", Value::String(str_or(c.get("id"), &format!("{did}-cel")))),
                    ("start", n(0.0f64.max(round(num(c.get("start"), 0.0))))),
                    ("length", n(1.0f64.max(round(num(c.get("length"), 1.0))))),
                    ("drawingId", did.into()),
                ]);
                if let Some(t) = read_tween(c.get("tween")) {
                    cel.insert("tween".into(), t);
                }
                if is_true(c.get("autoHold")) {
                    cel.insert("autoHold".into(), Value::Bool(true));
                }
                if let Some(nm) = clean_cel_name(c.get("name")) {
                    cel.insert("name".into(), Value::String(nm));
                }
                if let Some(o) = clean_offset(c.get("offset")) {
                    cel.insert("offset".into(), o);
                }
                if let Some(r) = c.get("runFrom").and_then(Value::as_f64).filter(|r| r.is_finite() && *r > 0.0) {
                    cel.insert("runFrom".into(), n(r.min(1.0e6)));
                }
                cels.push(cel);
            }
            cels.sort_by(|a, b| num(a.get("start"), 0.0).partial_cmp(&num(b.get("start"), 0.0)).unwrap_or(std::cmp::Ordering::Equal));
            let mut base = make(vec![
                ("id", Value::String(str_or(l.get("id"), &format!("layer{}", layers.len())))),
                ("name", Value::String(str_or(l.get("name"), &format!("Layer {}", layers.len() + 1)))),
                ("visible", Value::Bool(bool_or(l.get("visible"), true))),
                ("locked", Value::Bool(bool_or(l.get("locked"), false))),
                ("opacity", n(1.0f64.min(0.0f64.max(num(l.get("opacity"), 1.0))))),
            ]);
            if is_false(l.get("onion")) {
                base.insert("onion".into(), Value::Bool(false));
            }
            if is_true(l.get("reference")) {
                base.insert("reference".into(), Value::Bool(true));
            }
            if let Some(p) = self.read_layer_picture(l.get("picture")) {
                base.insert("picture".into(), p);
            }
            if let Some(lb) = string(l.get("label")).filter(|x| LAYER_LABELS.contains(x)) {
                base.insert("label".into(), lb.into());
            }
            if let Some(d) = fin(l.get("depth")).filter(|d| *d != 0.0) {
                base.insert("depth".into(), n((-0.9f64).max(100.0f64.min(d))));
            }
            if let Some(b) = read_bind(l.get("bind")) {
                base.insert("bind".into(), b);
            }
            read_layer_look(l, &mut base);
            if let Some(p) = string(l.get("pair")).filter(|p| !p.is_empty()) {
                base.insert("pair".into(), p.into());
            }
            if let Some(e) = read_ext(l.get("ext"), &mut self.warnings) {
                base.insert("ext".into(), e);
            }
            base.insert("cels".into(), Value::Array(cels.into_iter().map(Value::Object).collect()));
            base.insert("kind".into(), kind.into());
            let pixel_size = || n(1.0f64.max(round(num(l.get("pixelSize"), 1.0))));
            match kind {
                "pixel" => {
                    base.insert("pixelSize".into(), pixel_size());
                    if is_true(l.get("paletteLock")) {
                        base.insert("paletteLock".into(), Value::Bool(true));
                    }
                    if let Some(s) = read_slices(l.get("slices")) {
                        base.insert("slices".into(), s);
                    }
                }
                "tilemap" => {
                    base.insert("pixelSize".into(), pixel_size());
                }
                "camera" => {}
                _ => {
                    if string(l.get("drawMode")) == Some("merge") {
                        base.insert("drawMode".into(), "merge".into());
                    }
                    if let Some(r) = read_rig(l.get("rig")) {
                        base.insert("rig".into(), r);
                    }
                }
            }
            layers.push(base);
        }
        sanitise_pairs(&mut layers);
        Ok(layers)
    }

    // ------------------------------------------------------------ drawings

    /// Every drawing, repaired, in the file's order.
    fn read_drawings(&mut self, raw_drawings: &mut Obj, width: f64, height: f64) -> R<Obj> {
        let mut drawings = Obj::new();
        for (id, d) in raw_drawings.iter_mut() {
            if let Some(out) = self.read_drawing(id, d, width, height)? {
                drawings.insert(id.clone(), out);
            }
        }
        Ok(drawings)
    }

    /// One drawing repaired (`None` when it is left out). Nothing about it is kept but what the later readers look up: its
    /// kind, and the pictures a pixel drawing decodes to.
    pub fn read_drawing(&mut self, id: &str, d: &mut Value, width: f64, height: f64) -> R<Option<Value>> {
        let mut out = self.read_drawing_as_built(id, d, width, height)?;
        // Its fields go back in the file's order, so saving it again writes the same text (see `order`).
        if let Some(o) = &mut out {
            super::order::follow(o, d);
        }
        Ok(out)
    }

    fn read_drawing_as_built(&mut self, id: &str, d: &mut Value, width: f64, height: f64) -> R<Option<Value>> {
        let kind = match &*d {
            Value::Object(o) => string(o.get("kind")).map(|s| s.to_string()),
            _ => {
                self.warn("One drawing could not be read and was left out.");
                return Ok(None);
            }
        };
        let Value::Object(d) = d else { unreachable!() };
        let did = str_or(d.get("id"), id);
        match kind.as_deref() {
            Some("vector") => {
                let mut shapes: Vec<Value> = Vec::new();
                let mut kept: Vec<Value> = Vec::new();
                let is_list = matches!(d.get("shapes"), Some(Value::Array(_)));
                let mut lost = !is_list;
                if let Some(Value::Array(list)) = d.get_mut("shapes") {
                    for s in list.iter_mut() {
                        let known = obj(Some(&*s)).map(|o| matches!(string(o.get("type")), Some("stroke" | "fill" | "path" | "instance" | "text" | "particles"))).unwrap_or(false);
                        if known {
                            let Value::Object(so) = s else { unreachable!() };
                            unpack_raw_shape(so);
                            let ty = string(so.get("type")).unwrap().to_string();
                            let read: Option<Obj> = match ty.as_str() {
                                "instance" => read_instance(so),
                                "text" => read_text_shape(so),
                                "particles" => read_particles_shape(so),
                                _ => {
                                    // Moved out, not copied: only the fields the later readers look at stay behind.
                                    let mut side = Obj::new();
                                    for k in ["ext", "effects", "repeat"] {
                                        if let Some(v) = so.get(k) {
                                            side.insert(k.to_string(), v.clone());
                                        }
                                    }
                                    let mut c = std::mem::take(so);
                                    *so = side;
                                    clean_gradients(&mut c);
                                    clean_origin(&mut c);
                                    clean_line_style(&mut c);
                                    clean_axes(&mut c);
                                    Some(c)
                                }
                            };
                            match read {
                                Some(mut r) => {
                                    with_ext(&mut r, so, &mut self.warnings);
                                    with_shape_effects(&mut r, so);
                                    with_repeat(&mut r, so);
                                    shapes.push(Value::Object(r));
                                }
                                None => lost = true,
                            }
                        } else {
                            match keep_unknown_shape(s, shapes.len(), &mut self.warnings) {
                                Some(k) => kept.push(k),
                                None => lost = true,
                            }
                        }
                    }
                }
                if lost {
                    self.warn("Some shapes could not be read and were left out.");
                }
                let mut out = make(vec![("id", Value::String(did)), ("kind", "vector".into()), ("shapes", Value::Array(shapes))]);
                if !kept.is_empty() {
                    out.insert("kept".into(), Value::Array(kept));
                }
                if let Some(p) = read_pose(d.get("pose")) {
                    out.insert("pose".into(), p);
                }
                if let Some(e) = read_ext(d.get("ext"), &mut self.warnings) {
                    out.insert("ext".into(), e);
                }
                self.drawing_kinds.insert(id.to_string(), "vector".into());
                return Ok(Some(Value::Object(out)));
            }
            Some("pixel") => {
                let key = format!("drawing:{id}");
                let blank = matches!(d.get("pixels"), Some(Value::String(s)) if s.is_empty()) && num_is(d.get("width"), 0.0) && num_is(d.get("height"), 0.0);
                if blank {
                    // A drawing with nothing painted has no picture.
                    self.blobs.insert(key.clone(), Vec::new());
                    let mut out = make(vec![("id", Value::String(did)), ("kind", "pixel".into()), ("width", n(0.0)), ("height", n(0.0)), ("pixels", blob(&key))]);
                    if let Some(t) = self.read_pixel_texts(d.get("texts")) {
                        out.insert("texts".into(), t);
                    }
                    if let Some(e) = read_ext(d.get("ext"), &mut self.warnings) {
                        out.insert("ext".into(), e);
                    }
                    self.drawing_kinds.insert(id.to_string(), "pixel".into());
                    return Ok(Some(Value::Object(out)));
                }
                let name = match string(d.get("pixels")) {
                    Some(nm) if ids_ok(nm, "pixels/", |e| e == "png") && self.entries.contains_key(nm) => nm,
                    _ => return Err(damaged()),
                };
                let img = decode_png(&self.entries[name]).map_err(|_| damaged())?;
                if !num_is(d.get("width"), img.width as f64) || !num_is(d.get("height"), img.height as f64) {
                    return Err(damaged());
                }
                let gx = 0.0f64.max(1048576.0f64.min(round(num(d.get("x"), 0.0))));
                let gy = 0.0f64.max(1048576.0f64.min(round(num(d.get("y"), 0.0))));
                let mut out = make(vec![("id", Value::String(did)), ("kind", "pixel".into())]);
                if gx != 0.0 {
                    out.insert("x".into(), n(gx));
                }
                if gy != 0.0 {
                    out.insert("y".into(), n(gy));
                }
                out.insert("width".into(), n(img.width as f64));
                out.insert("height".into(), n(img.height as f64));
                out.insert("pixels".into(), blob(&key));
                self.blobs.insert(key, img.pixels);
                if let Some(t) = self.read_pixel_texts(d.get("texts")) {
                    out.insert("texts".into(), t);
                }
                if let Some(e) = read_ext(d.get("ext"), &mut self.warnings) {
                    out.insert("ext".into(), e);
                }
                self.drawing_kinds.insert(id.to_string(), "pixel".into());
                return Ok(Some(Value::Object(out)));
            }
            Some("tilemap") => {
                let columns = round(num(d.get("columns"), 0.0));
                let rows = round(num(d.get("rows"), 0.0));
                let list = arr(d.get("cells"));
                if columns < 1.0 || rows < 1.0 || columns * rows > 4_000_000.0 || list.map(|l| l.len() as f64 != columns * rows).unwrap_or(true) {
                    return Err(damaged());
                }
                let cells: Vec<Value> = list.unwrap().iter().map(|c| n(to_u32(num(Some(c), 0.0)) as f64)).collect();
                let mut out = make(vec![("id", Value::String(did)), ("kind", "tilemap".into()), ("columns", n(columns)), ("rows", n(rows)), ("cells", Value::Array(cells))]);
                if let Some(e) = read_ext(d.get("ext"), &mut self.warnings) {
                    out.insert("ext".into(), e);
                }
                self.drawing_kinds.insert(id.to_string(), "tilemap".into());
                return Ok(Some(Value::Object(out)));
            }
            Some("camera") => {
                let empty = Obj::new();
                let v = obj(d.get("view")).unwrap_or(&empty);
                let zoom = num(v.get("zoom"), 1.0);
                let mut view = make(vec![
                    ("x", n(num(v.get("x"), width / 2.0))),
                    ("y", n(num(v.get("y"), height / 2.0))),
                    ("zoom", n(if zoom > 0.0 { zoom } else { 1.0 })),
                    ("rotation", n(num(v.get("rotation"), 0.0))),
                ]);
                if let Some(f) = obj(v.get("fit")) {
                    if num(f.get("k"), 0.0) > 0.0 && num(f.get("w"), 0.0) > 0.0 && num(f.get("h"), 0.0) > 0.0 {
                        view.insert("fit".into(), Value::Object(make(vec![("k", n(num(f.get("k"), 1.0))), ("w", n(num(f.get("w"), 1.0))), ("h", n(num(f.get("h"), 1.0)))])));
                    }
                }
                let mut out = make(vec![("id", Value::String(did)), ("kind", "camera".into()), ("view", Value::Object(view))]);
                if let Some(e) = read_ext(d.get("ext"), &mut self.warnings) {
                    out.insert("ext".into(), e);
                }
                self.drawing_kinds.insert(id.to_string(), "camera".into());
                return Ok(Some(Value::Object(out)));
            }
            _ => {
                self.warn("One drawing could not be read and was left out.");
                Ok(None)
            }
        }
    }

    // ------------------------------------------------------------ symbols

    fn read_symbols(&mut self, raw: Option<&Value>) -> Option<Value> {
        let raw = obj(raw)?;
        let mut symbols = Obj::new();
        for (id, s) in raw {
            let so = obj(Some(s)).filter(|s| matches!(s.get("layers"), Some(Value::Array(_))));
            let Some(s) = so else {
                self.warn("A symbol could not be read and was left out.");
                continue;
            };
            let layers = match self.read_layers(arr(s.get("layers")).unwrap()) {
                Ok(l) => l,
                Err(_) => {
                    self.warn("A symbol could not be read and was left out.");
                    continue;
                }
            };
            let empty = Obj::new();
            let o = obj(s.get("origin")).unwrap_or(&empty);
            let mut sym = make(vec![
                ("id", id.as_str().into()),
                ("name", Value::String(str_or(s.get("name"), "Symbol"))),
                ("layers", Value::Array(layers.into_iter().map(Value::Object).collect())),
                ("length", n(1.0f64.max(round(num(s.get("length"), 1.0))))),
                ("origin", Value::Object(make(vec![("x", n(num(o.get("x"), 0.0))), ("y", n(num(o.get("y"), 0.0)))]))),
            ]);
            if let Some(fl) = arr(s.get("frameLabels")).filter(|f| !f.is_empty()) {
                sym.insert("frameLabels".into(), Value::Array(fl.iter().map(|x| Value::String(str_or(Some(x), ""))).collect()));
            }
            symbols.insert(id.clone(), Value::Object(sym));
        }
        if symbols.is_empty() { None } else { Some(Value::Object(symbols)) }
    }

    // ------------------------------------------------------------ artboards

    fn read_cels(&mut self, raw: Option<&Value>, stack: &[Value]) -> Obj {
        let mut out = Obj::new();
        let Some(raw) = obj(raw) else { return out };
        for l in stack {
            let l = l.as_object().unwrap();
            let id = string(l.get("id")).unwrap_or("");
            let Some(mine) = arr(raw.get(id)).filter(|m| !m.is_empty()) else { continue };
            let probe = Value::Object(make(vec![("id", id.into()), ("kind", l["kind"].clone()), ("cels", Value::Array(mine.clone()))]));
            if let Ok(read) = self.read_layers(&[probe]) {
                if let Some(Value::Array(c)) = read[0].get("cels") {
                    if !c.is_empty() {
                        out.insert(id.to_string(), Value::Array(c.clone()));
                    }
                }
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn read_content(&mut self, c: Option<&Value>, doc_rate: f64, shared: bool, top: &[Value]) -> Option<Value> {
        let c = obj(c)?;
        let layers_raw = arr(c.get("layers"))?;
        let (width, height) = (num(c.get("width"), 0.0), num(c.get("height"), 0.0));
        if width < 1.0 || height < 1.0 {
            return None;
        }
        let (layers, cels): (Vec<Value>, Option<Obj>) = if shared {
            (vec![], Some(self.read_cels(c.get("cels"), top)))
        } else {
            match self.read_layers(layers_raw) {
                Ok(l) => (l.into_iter().map(Value::Object).collect(), None),
                Err(_) => return None,
            }
        };
        let clips: Vec<Value> = arr(c.get("clips")).map(|a| a.iter().filter_map(|x| obj(Some(x)).filter(|o| string(o.get("id")).is_some()).map(|o| Value::Object(read_clip(o)))).collect()).unwrap_or_default();
        let length = 1.0f64.max(round(num(c.get("length"), 1.0)));
        let mut out = make(vec![
            ("width", n(width)),
            ("height", n(height)),
            ("background", match string(c.get("background")) { Some(b) => b.into(), None => Value::Null }),
            ("length", n(length)),
            ("layers", Value::Array(layers)),
        ]);
        match cels {
            Some(cels) => {
                out.insert("cels".into(), Value::Object(cels));
            }
            None => {
                out.insert("fps".into(), n(read_rate(c.get("fps"), doc_rate)));
            }
        }
        let clip_ids: HashSet<String> = clips.iter().filter_map(|c| string(c.get("id")).map(|s| s.to_string())).collect();
        out.insert("clips".into(), Value::Array(clips));
        out.insert("markers".into(), Value::Array(arr(c.get("markers")).map(|a| a.iter().filter(|x| obj(Some(x)).map(|o| string(o.get("id")).is_some()).unwrap_or(false)).cloned().collect()).unwrap_or_default()));
        if let Some(f) = read_flow(c.get("flow"), &clip_ids) {
            out.insert("flow".into(), f);
        }
        if let Some(a) = self.unpack_audio(c.get("audio")) {
            out.insert("audio".into(), Value::Array(a));
        }
        if let Some(g) = read_guides(c.get("guides")) {
            out.insert("guides".into(), g);
        }
        if let Some(io) = in_out(c.get("inOut"), length) {
            out.insert("inOut".into(), io);
        }
        if let Some(p) = perspective(c.get("perspective")) {
            out.insert("perspective".into(), p);
        }
        Some(Value::Object(out))
    }

    /// The artboards, the open one's id, and the folders they are in.
    #[allow(clippy::type_complexity)]
    fn read_artboards(&mut self, raw: &Obj, shared: bool, top: &[Value]) -> R<Option<(Vec<Value>, String, Option<Value>)>> {
        let Some(list) = arr(raw.get("artboards")).filter(|a| !a.is_empty()) else { return Ok(None) };
        let mut out: Vec<Obj> = Vec::new();
        let mut ids: HashSet<String> = HashSet::new();
        let mut active: Option<String> = None;
        let wanted = string(raw.get("activeArtboard")).map(|s| s.to_string());
        let mut pending: Vec<(String, String, Option<Value>)> = Vec::new();
        for a in list {
            let ao = obj(Some(a));
            let aid = ao.and_then(|a| string(a.get("id"))).filter(|i| !i.is_empty());
            let (Some(a), Some(aid)) = (ao, aid) else {
                self.warn("An artboard could not be read and was left out.");
                continue;
            };
            if ids.contains(aid) {
                self.warn("An artboard could not be read and was left out.");
                continue;
            }
            let nm = slice(&str_or(a.get("name"), "Artboard"), 120);
            let mut base = make(vec![("id", aid.into()), ("name", Value::String(if nm.is_empty() { "Artboard".to_string() } else { nm })), ("x", n(round(num(a.get("x"), 0.0)))), ("y", n(round(num(a.get("y"), 0.0))))]);
            if let Some(en) = string(a.get("exportName")).map(trim).filter(|e| !e.is_empty()) {
                base.insert("exportName".into(), Value::String(slice(en, 120)));
            }
            if let Some(f) = string(a.get("folder")).filter(|f| !f.is_empty()) {
                base.insert("folder".into(), f.into());
            }
            if let Some(of) = string(a.get("variationOf")).filter(|v| !v.is_empty() && *v != aid) {
                // A variation: only its changes are stored. They are read once every original has been.
                ids.insert(aid.to_string());
                base.insert("variationOf".into(), of.into());
                base.insert("overrides".into(), Value::Object(Obj::new()));
                if let Some(fr) = obj(a.get("framing")) {
                    if let (Some(mode @ ("bars" | "fill")), Some(sig)) = (string(fr.get("mode")), string(fr.get("sig"))) {
                        if utf16_len(sig) < 20000 {
                            base.insert("framing".into(), Value::Object(make(vec![("mode", mode.into()), ("sig", sig.into())])));
                        }
                    }
                }
                pending.push((aid.to_string(), of.to_string(), a.get("overrides").cloned()));
                out.push(base);
                continue;
            }
            let is_active = !matches!(a.get("content"), Some(Value::Object(_))) && active.is_none() && wanted.as_deref().map(|w| w == aid).unwrap_or(true);
            if is_active {
                active = Some(aid.to_string());
                ids.insert(aid.to_string());
                out.push(base);
                continue;
            }
            let doc_rate = read_rate(raw.get("fps"), 12.0);
            let Some(content) = self.read_content(a.get("content"), doc_rate, shared, top) else {
                let name = string(base.get("name")).unwrap().to_string();
                self.warn(&format!("The artboard \"{name}\" could not be read and was left out."));
                continue;
            };
            ids.insert(aid.to_string());
            base.insert("content".into(), content);
            out.push(base);
        }
        let active = match active {
            Some(a) => a,
            None => {
                // Nothing named the open one: the document's own content is still there, so it gets an artboard.
                let mut id = "artboard-open".to_string();
                while ids.contains(&id) {
                    id.push('_');
                }
                out.insert(0, make(vec![("id", Value::String(id.clone())), ("name", "Artboard".into()), ("x", n(0.0)), ("y", n(0.0))]));
                id
            }
        };
        let mut diffs = Diffs::new();
        for (vid, of, raw_ov) in pending {
            let src = out.iter().find(|x| string(x.get("id")) == Some(of.as_str()) && !x.contains_key("variationOf"));
            let layers: Vec<Value> = match src {
                Some(s) => obj(s.get("content")).and_then(|c| arr(c.get("layers"))).cloned().unwrap_or_else(|| top.to_vec()),
                None => Vec::new(),
            };
            let kind = |id: &str| layers.iter().find(|l| string(l.get("id")) == Some(id)).and_then(|l| string(l.get("kind"))).map(|k| k.to_string());
            let ov = read_overrides(raw_ov.as_ref(), self, &kind, &vid, &mut diffs);
            if let Some(v) = out.iter_mut().find(|x| string(x.get("id")) == Some(vid.as_str())) {
                v.insert("overrides".into(), Value::Object(ov));
            }
        }
        self.diffs = diffs;
        let folders = read_board_folders(raw.get("boardFolders"), &mut out);
        Ok(Some((out.into_iter().map(Value::Object).collect(), active, folders)))
    }

    // ------------------------------------------------------------ the document

    pub fn build_doc(&mut self, raw: Obj) -> R<Obj> {
        self.build_doc_with(raw, None)
    }

    /// [`build_doc`](Self::build_doc), with the drawings already read (and some of them packed) while the file's text was parsed:
    /// `raw` then holds no `drawings`.
    pub fn build_doc_with(&mut self, mut raw: Obj, read: Option<Obj>) -> R<Obj> {
        if string(raw.get("format")) != Some("frameling") {
            return Err(damaged());
        }
        let width = num(raw.get("width"), 0.0);
        let height = num(raw.get("height"), 0.0);
        let fps = num(raw.get("fps"), 0.0);
        if width < 1.0 || height < 1.0 || fps <= 0.0 || !matches!(raw.get("layers"), Some(Value::Array(_))) || (read.is_none() && !matches!(raw.get("drawings"), Some(Value::Object(_)))) {
            return Err(damaged());
        }
        let length = 1.0f64.max(round(num(raw.get("length"), 1.0)));
        if self.top_keys.is_empty() {
            self.top_keys = raw.keys().cloned().collect();
        }

        // Drawings first, so cels can be checked against them.
        let streamed = read.is_some();
        let mut drawings = match read {
            Some(done) => done,
            None => {
                let mut raw_drawings = match raw.shift_remove("drawings") {
                    Some(Value::Object(o)) => o,
                    _ => unreachable!(),
                };
                self.read_drawings(&mut raw_drawings, width, height)?
            }
        };

        // The rest of the file as it was, for the order of its fields (the drawings are out of it by now).
        let as_filed = raw.clone();

        // Reference pictures first, so a layer's shots can be checked against them.
        let pictures = self.unpack_pictures(raw.get("pictures"));
        self.picture_ids = pictures.iter().flatten().filter_map(|p| string(p.get("id")).map(|s| s.to_string())).collect();
        let layers_raw = arr(raw.get("layers")).unwrap().clone();
        let mut layers = self.read_layers(&layers_raw)?;
        let unique: HashSet<&str> = layers.iter().filter_map(|l| string(l.get("id"))).collect();
        if unique.len() != layers.len() {
            return Err(damaged());
        }

        let tileset = read_tileset(raw.get("tileset"), &drawings, &mut self.warnings);
        // Older files hold whole-grid drawings: keep only the painted part of each (tile frames stay whole tiles).
        let frames = tile_frame_ids(&tileset);
        for (id, d) in drawings.iter_mut() {
            let Value::Object(d) = d else { continue };
            if string(d.get("kind")) != Some("pixel") || frames.contains(id) {
                continue;
            }
            let key = format!("drawing:{id}");
            let (w, h) = (num(d.get("width"), 0.0) as usize, num(d.get("height"), 0.0) as usize);
            let (dx, dy) = (num(d.get("x"), 0.0), num(d.get("y"), 0.0));
            let Some(px) = self.blobs.get(&key) else { continue };
            if px.len() != w * h * 4 {
                continue;
            }
            let (tx, ty, tw, th, pixels) = trim_pixels(px, w, h, dx as i64, dy as i64);
            if tw == w && th == h && tx as f64 == dx && ty as f64 == dy {
                continue;
            }
            d.insert("width".into(), n(tw as f64));
            d.insert("height".into(), n(th as f64));
            if tx != 0 { d.insert("x".into(), n(tx as f64)); } else { d.shift_remove("x"); }
            if ty != 0 { d.insert("y".into(), n(ty as f64)); } else { d.shift_remove("y"); }
            self.blobs.insert(key, pixels);
        }

        let mut doc = make(vec![("format", "frameling".into()), ("version", n(FORMAT_VERSION))]);
        if is_true(raw.get("lineage")) {
            doc.insert("lineage".into(), Value::Bool(true));
        }
        doc.insert("id".into(), Value::String(str_or(raw.get("id"), &format!("d{}", now36()))));
        doc.insert("name".into(), Value::String(str_or(raw.get("name"), "Untitled")));
        doc.insert("width".into(), n(width));
        doc.insert("height".into(), n(height));
        doc.insert("fps".into(), n(fps));
        let dpi = num(raw.get("dpi"), 0.0);
        if (1.0..=10000.0).contains(&dpi) {
            doc.insert("dpi".into(), n(dpi));
        }
        doc.insert("length".into(), n(length));
        if let Some(Value::Bool(a)) = raw.get("animated") {
            doc.insert("animated".into(), Value::Bool(*a));
        }
        doc.insert("background".into(), match string(raw.get("background")) { Some(b) => b.into(), None => Value::Null });
        // The layers and drawings are read further down, but sit here in the TypeScript's key order, so a saved
        // doc.json comes out as the same text.
        doc.insert("layers".into(), Value::Null);
        doc.insert("drawings".into(), Value::Null);
        let clips: Vec<Value> = arr(raw.get("clips")).map(|a| a.iter().filter_map(|c| obj(Some(c)).filter(|o| string(o.get("id")).is_some()).map(|o| Value::Object(read_clip(o)))).collect()).unwrap_or_default();
        let clip_ids: HashSet<String> = clips.iter().filter_map(|c| string(c.get("id")).map(|s| s.to_string())).collect();
        doc.insert("clips".into(), Value::Array(clips));
        let filtered = |key: &str, extra: &dyn Fn(&Obj) -> bool| -> Value {
            Value::Array(arr(raw.get(key)).map(|a| a.iter().filter(|x| obj(Some(x)).map(|o| string(o.get("id")).is_some() && extra(o)).unwrap_or(false)).cloned().collect()).unwrap_or_default())
        };
        doc.insert("markers".into(), filtered("markers", &|_| true));
        doc.insert("swatches".into(), filtered("swatches", &|o| string(o.get("color")).is_some()));
        if let Some(p) = read_palette(raw.get("palette")) {
            doc.insert("palette".into(), p);
        }
        if let Some(f) = read_folders(raw.get("folders"), &mut layers) {
            doc.insert("folders".into(), f);
        }
        if let Some(s) = self.read_symbols(raw.get("symbols")) {
            doc.insert("symbols".into(), s);
        }
        if let Some(e) = read_ext(raw.get("ext"), &mut self.warnings) {
            doc.insert("ext".into(), e);
        }
        if let Some(f) = read_flow(raw.get("flow"), &clip_ids) {
            doc.insert("flow".into(), f);
        }
        if let Some(t) = &tileset {
            doc.insert("tileset".into(), t.clone());
        }
        if let Some(a) = self.unpack_audio(raw.get("audio")) {
            doc.insert("audio".into(), Value::Array(a));
        }
        if let Some(p) = pictures {
            doc.insert("pictures".into(), Value::Array(p));
        }
        if let Some(g) = read_guides(raw.get("guides")) {
            doc.insert("guides".into(), g);
        }
        if let Some(x) = read_notes(raw.get("notes")) {
            doc.insert("notes".into(), x);
        }
        if let Some(x) = read_marks(raw.get("marks")) {
            doc.insert("marks".into(), x);
        }
        if let Some(x) = read_saved_selections(raw.get("selections")) {
            doc.insert("selections".into(), x);
        }
        if let Some(io) = in_out(raw.get("inOut"), length) {
            doc.insert("inOut".into(), io);
        }
        if let Some(p) = perspective(raw.get("perspective")) {
            doc.insert("perspective".into(), p);
        }
        if let Some(x) = read_exports(raw.get("exports")) {
            doc.insert("exports".into(), x);
        }
        if let Some(sp) = obj(raw.get("sprite")) {
            if let Some(w @ ("picture" | "animation" | "boards" | "sheet")) = string(sp.get("way")) {
                doc.insert("sprite".into(), Value::Object(make(vec![("way", w.into())])));
            }
        }
        if let Some(w @ ("replace" | "keep" | "ask")) = string(raw.get("tileOverwrite")) {
            doc.insert("tileOverwrite".into(), w.into());
        }
        if let Some(x) = read_tile_slots(raw.get("tileSlots")) {
            doc.insert("tileSlots".into(), x);
        }
        // One layer stack for every artboard (frames on boards), never together with variations.
        let boards = arr(raw.get("artboards"));
        let shared = is_true(raw.get("sharedLayers")) && boards.map(|b| !b.is_empty() && !b.iter().any(|a| obj(Some(a)).and_then(|a| string(a.get("variationOf"))).map(|v| !v.is_empty()).unwrap_or(false))).unwrap_or(false);
        let layer_values: Vec<Value> = layers.iter().cloned().map(Value::Object).collect();
        if let Some((boards, active, board_folders)) = self.read_artboards(&raw, shared, &layer_values)? {
            doc.insert("artboards".into(), Value::Array(boards));
            doc.insert("activeArtboard".into(), Value::String(active));
            if let Some(f) = board_folders {
                doc.insert("boardFolders".into(), f);
            }
        }
        if shared {
            doc.insert("sharedLayers".into(), Value::Bool(true));
        }
        doc.insert("layers".into(), Value::Array(layer_values));
        doc.insert("drawings".into(), Value::Object(drawings));
        super::order::follow_top(&mut doc, &as_filed, &self.top_keys);
        drop(as_filed);
        let mut diffs = std::mem::take(&mut self.diffs);
        if streamed && (raw.get("variationOpen").is_some() || doc.get("artboards").is_some_and(|b| arr(Some(b)).is_some_and(|l| l.iter().any(|a| string(a.get("variationOf")).is_some_and(|v| !v.is_empty()))))) {
            // Redrawn drawings are made from the originals: those must be open.
            crate::packed::expand_drawings(&mut doc);
        }
        resolve_after_load(&mut doc, &mut self.warnings, &mut self.blobs, &mut diffs);
        upgrade_lineage(&mut doc);
        if let Some(open) = string(raw.get("variationOpen")) {
            crate::variations::switch_open_variation(&mut doc, open, &mut self.blobs);
        }
        Ok(doc)
    }
}

/// The most texts one pixel drawing keeps as words.
const MAX_PIXEL_TEXTS: usize = 2_000;

fn hex_colour_ok(c: &str) -> bool {
    let t = c.strip_prefix('#').unwrap_or(c);
    matches!(t.len(), 3 | 4 | 6 | 8) && t.chars().all(|c| c.is_ascii_hexdigit())
}

/// One kept pixel text: `{ id, text, x, y, color, style }`.
fn read_pixel_text(v: &Value) -> Option<Value> {
    let o = obj(Some(v))?;
    let id = string(o.get("id")).filter(|s| !s.is_empty() && s.len() <= 200)?;
    let text: String = string(o.get("text"))?.chars().take(10_000).collect();
    let color = string(o.get("color")).filter(|c| hex_colour_ok(c))?;
    let place = |k: &str| 1_048_576f64.min((-1_048_576f64).max(round(num(o.get(k), 0.0))));
    let mut style = Obj::new();
    if let Some(st) = obj(o.get("style")) {
        if let Some(f) = string(st.get("font")) {
            style.insert("font".into(), Value::String(f.chars().take(200).collect()));
        }
        for k in ["scale", "size", "spacing", "lineGap"] {
            if let Some(x) = st.get(k).and_then(Value::as_f64).filter(|x| x.is_finite()) {
                style.insert(k.into(), n(round(x)));
            }
        }
        for k in ["bold", "italic"] {
            if let Some(b) = st.get(k).and_then(Value::as_bool) {
                style.insert(k.into(), Value::Bool(b));
            }
        }
        if let Some(a) = string(st.get("align")).filter(|a| matches!(*a, "left" | "center" | "right")) {
            style.insert("align".into(), Value::String(a.into()));
        }
    }
    let mut out = make(vec![("id", Value::String(id.into())), ("text", Value::String(text)), ("x", n(place("x"))), ("y", n(place("y"))), ("color", Value::String(color.into())), ("style", Value::Object(style))]);
    if let Some(p) = super::shapes::read_text_parts(o.get("parts")) {
        out.insert("parts".into(), p);
    }
    Some(Value::Object(out))
}

fn num_is(v: Option<&Value>, want: f64) -> bool {
    matches!(v, Some(Value::Number(x)) if x.as_f64() == Some(want))
}

fn read_rate(v: Option<&Value>, fallback: f64) -> f64 {
    match fin(v) {
        Some(f) if f >= 1.0 => 120.0f64.min(round(f)),
        _ => fallback,
    }
}

fn in_out(v: Option<&Value>, length: f64) -> Option<Value> {
    let o = obj(v)?;
    let (s, e) = (fin(o.get("start"))?, fin(o.get("end"))?);
    let a = 0.0f64.max((length - 1.0).min(round(s)));
    let b = 0.0f64.max((length - 1.0).min(round(e)));
    Some(Value::Object(make(vec![("start", n(a.min(b))), ("end", n(a.max(b)))])))
}

fn perspective(v: Option<&Value>) -> Option<Value> {
    let o = obj(v)?;
    let pts = arr(o.get("points"))?;
    let points: Vec<Value> = pts
        .iter()
        .filter_map(|p| {
            let p = obj(Some(p))?;
            Some((fin(p.get("x"))?, fin(p.get("y"))?))
        })
        .take(2)
        .map(|(x, y)| Value::Object(make(vec![("x", n(x)), ("y", n(y))])))
        .collect();
    if points.is_empty() { None } else { Some(Value::Object(make(vec![("points", Value::Array(points))]))) }
}

/// An instance shape with every field present and sane, or None.
fn read_instance(s: &Obj) -> Option<Obj> {
    let symbol = string(s.get("symbolId"))?;
    let id = string(s.get("id"))?;
    let empty = Obj::new();
    let t = obj(s.get("transform")).unwrap_or(&empty);
    let mut out = make(vec![("id", id.into())]);
    if let Some(o) = read_origin(s) {
        out.insert("origin".into(), o);
    }
    if let Some(g) = string(s.get("group")) {
        out.insert("group".into(), g.into());
    }
    out.insert("type".into(), "instance".into());
    out.insert("symbolId".into(), symbol.into());
    out.insert(
        "transform".into(),
        Value::Object(make(vec![
            ("x", n(num(t.get("x"), 0.0))),
            ("y", n(num(t.get("y"), 0.0))),
            ("scaleX", n(num(t.get("scaleX"), 1.0))),
            ("scaleY", n(num(t.get("scaleY"), 1.0))),
            ("rotation", n(num(t.get("rotation"), 0.0))),
            ("skew", n(num(t.get("skew"), 0.0))),
        ])),
    );
    out.insert("opacity".into(), n(1.0f64.min(0.0f64.max(num(s.get("opacity"), 1.0)))));
    if let Some(tint) = obj(s.get("tint")) {
        if let Some(c) = string(tint.get("color")) {
            out.insert("tint".into(), Value::Object(make(vec![("color", c.into()), ("amount", n(1.0f64.min(0.0f64.max(num(tint.get("amount"), 0.0)))))])));
        }
    }
    out.insert("play".into(), match string(s.get("play")) { Some(p @ ("once" | "single")) => p.into(), _ => "loop".into() });
    out.insert("firstFrame".into(), n(0.0f64.max(round(num(s.get("firstFrame"), 0.0)))));
    Some(out)
}

/// A link to a layer that is not there, or that does not link back, is no pair.
fn sanitise_pairs(layers: &mut [Obj]) {
    let is_draw = |k: Option<&str>| matches!(k, Some("vector" | "pixel"));
    let drop: Vec<bool> = layers
        .iter()
        .map(|l| {
            let Some(pair) = string(l.get("pair")).filter(|p| !p.is_empty()) else { return false };
            let id = string(l.get("id"));
            let ok = layers.iter().find(|o| string(o.get("id")) == Some(pair)).map(|o| {
                string(o.get("pair")) == id && string(o.get("id")) != id && is_draw(string(o.get("kind"))) && is_draw(string(l.get("kind"))) && string(o.get("kind")) != string(l.get("kind"))
            });
            !ok.unwrap_or(false)
        })
        .collect();
    for (l, d) in layers.iter_mut().zip(drop) {
        if d {
            l.shift_remove("pair");
        }
    }
}

// ---------------------------------------------------------------- lineage

fn upgrade_lineage(doc: &mut Obj) {
    if is_true(doc.get("lineage")) {
        return;
    }
    // Every layer's cels as (start, drawing id), in the order the TypeScript visits them.
    let cels_of = |l: &Value| -> Vec<(f64, String)> { arr(l.get("cels")).map(|a| a.iter().filter_map(|c| Some((num(c.get("start"), 0.0), string(c.get("drawingId"))?.to_string()))).collect()).unwrap_or_default() };
    let mut layers_cels: Vec<Vec<(f64, String)>> = Vec::new();
    let top = arr(doc.get("layers")).cloned().unwrap_or_default();
    layers_cels.extend(top.iter().map(cels_of));
    if let Some(Value::Object(syms)) = doc.get("symbols") {
        for s in syms.values() {
            layers_cels.extend(arr(s.get("layers")).into_iter().flatten().map(cels_of));
        }
    }
    if let Some(Value::Array(boards)) = doc.get("artboards") {
        for a in boards {
            let Some(c) = obj(a.get("content")) else { continue };
            if let Some(Value::Object(cels)) = c.get("cels") {
                // Shared layers: the stack, each holding what this board drew on it.
                for l in &top {
                    let id = string(l.get("id")).unwrap_or("");
                    let list = arr(cels.get(id));
                    layers_cels.push(list.map(|a| a.iter().filter_map(|c| Some((num(c.get("start"), 0.0), string(c.get("drawingId"))?.to_string()))).collect()).unwrap_or_default());
                }
            } else {
                layers_cels.extend(arr(c.get("layers")).into_iter().flatten().map(cels_of));
            }
        }
    }
    let Some(Value::Object(drawings)) = doc.get_mut("drawings") else { return };
    let mut done: HashSet<String> = HashSet::new();
    let mut moved: HashMap<String, String> = HashMap::new();
    let root = |moved: &HashMap<String, String>, mut id: String| -> String {
        for _ in 0..10000 {
            match moved.get(&id) {
                Some(next) => id = next.clone(),
                None => break,
            }
        }
        id
    };
    for mut cels in layers_cels {
        cels.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut prev: Option<String> = None;
        for (_, did) in cels {
            let is_vector = drawings.get(&did).and_then(|d| string(d.get("kind"))) == Some("vector");
            if !is_vector {
                prev = None;
                continue;
            }
            if prev.as_deref() == Some(did.as_str()) {
                continue;
            }
            let own_id = string(drawings[&did].get("id")).unwrap_or("").to_string();
            let prev_shapes: Option<Vec<Value>> = prev.as_ref().and_then(|p| drawings.get(p)).and_then(|d| arr(d.get("shapes")).cloned());
            let d_shapes_len = arr(drawings[&did].get("shapes")).map(|s| s.len()).unwrap_or(0);
            let none_have_origin = arr(drawings[&did].get("shapes")).map(|s| !s.iter().any(|x| string(x.get("origin")).map(|o| !o.is_empty()).unwrap_or(false))).unwrap_or(true);
            if let Some(ps) = prev_shapes {
                if !done.contains(&own_id) && ps.len() == d_shapes_len && none_have_origin {
                    if let Some(Value::Array(shapes)) = drawings.get_mut(&did).and_then(|d| d.get_mut("shapes")) {
                        for (i, s) in shapes.iter_mut().enumerate() {
                            if ps[i].get("type") != s.get("type") {
                                continue;
                            }
                            let lineage = string(ps[i].get("origin")).or_else(|| string(ps[i].get("id"))).map(|x| x.to_string());
                            let (Some(lineage), Some(sid)) = (lineage, string(s.get("id")).map(|x| x.to_string())) else { continue };
                            let line = root(&moved, lineage);
                            if let Value::Object(so) = s {
                                so.insert("origin".into(), Value::String(line.clone()));
                            }
                            moved.insert(sid, line);
                        }
                    }
                }
            }
            done.insert(own_id);
            prev = Some(did);
        }
    }
    // A key that had lineage of its own pointed at ids that now belong to an older line: follow them there.
    if !moved.is_empty() {
        for d in drawings.values_mut() {
            if string(d.get("kind")) != Some("vector") {
                continue;
            }
            let Some(Value::Array(shapes)) = d.get_mut("shapes") else { continue };
            for s in shapes.iter_mut() {
                let Some(start) = string(s.get("origin")).filter(|o| !o.is_empty()).map(|o| o.to_string()) else { continue };
                let mut o = start.clone();
                for _ in 0..10000 {
                    match moved.get(&o) {
                        Some(next) => o = next.clone(),
                        None => break,
                    }
                }
                if o != start {
                    if let Value::Object(so) = s {
                        so.insert("origin".into(), Value::String(o));
                    }
                }
            }
        }
    }
    doc.insert("lineage".into(), Value::Bool(true));
}

/// `tileSlots`: per artboard, which tile shows in each neighbour slot of tile mode. Only slots 1 to 9 except 5 are kept, a slot keeps a
/// board id that is a non-empty string and the flips that are true, and anything that says nothing is dropped, so an odd or empty answer
/// reads as no field at all. (Whether a named board still exists is for the app to check; a board that is gone just shows the open one.)
fn read_tile_slots(v: Option<&Value>) -> Option<Value> {
    let mut all = Obj::new();
    for (board, layout) in obj(v)? {
        if let Some(slots) = read_slot_layout(Some(layout)) {
            all.insert(board.clone(), slots);
        }
    }
    (!all.is_empty()).then_some(Value::Object(all))
}

/// One layout of neighbour slots (`{"2": {"board": "b", "flipX": true}}`), cleaned the same way as `tileSlots`. Also a tileset tile's
/// optional `slots`, where `board` names another tile as `tile:<key>`.
pub(crate) fn read_slot_layout(layout: Option<&Value>) -> Option<Value> {
    let mut slots = Obj::new();
    for (n, slot) in obj(layout)? {
        if !matches!(n.as_str(), "1" | "2" | "3" | "4" | "6" | "7" | "8" | "9") {
            continue;
        }
        let Some(slot) = obj(Some(slot)) else { continue };
        let mut one = Obj::new();
        if let Some(b) = string(slot.get("board")).filter(|b| !b.is_empty()) {
            one.insert("board".into(), b.into());
        }
        for k in ["flipX", "flipY"] {
            if is_true(slot.get(k)) {
                one.insert(k.into(), Value::Bool(true));
            }
        }
        if !one.is_empty() {
            slots.insert(n.clone(), Value::Object(one));
        }
    }
    (!slots.is_empty()).then_some(Value::Object(slots))
}

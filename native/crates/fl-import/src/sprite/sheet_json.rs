//! The data that can come with a sprite sheet (`src/pixel/import/sheetJson.ts`): Frameling's own sprite sheet JSON, TexturePacker (hash or
//! array), Phaser and Pixi atlases and Aseprite's "Export Sprite Sheet" JSON all share one shape, so one reader does them. It says where each
//! frame is, how long it shows, which frames make an animation, and (Aseprite) the slices.

use super::build::SheetTag;
use super::slicing::Cell;
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: i64,
    pub y: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SliceKeyIn {
    pub frame: i64,
    pub r: Rect,
    pub center: Option<Rect>,
    pub pivot: Option<Pt>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SheetSlice {
    pub name: String,
    pub r: Rect,
    pub center: Option<Rect>,
    pub pivot: Option<Pt>,
    pub color: Option<String>,
    /// Where it moves between frames (Aseprite keys): the place from each frame of the sheet on. None = it stays put.
    pub keys: Option<Vec<SliceKeyIn>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SheetData {
    /// Which tool wrote it, when it says.
    pub app: String,
    pub cells: Vec<Cell>,
    pub tags: Vec<SheetTag>,
    pub slices: Vec<SheetSlice>,
    /// The picture's file name the JSON names, if any.
    pub image: Option<String>,
    /// The size it says the picture is.
    pub size: Option<(i64, i64)>,
    pub notes: Vec<String>,
}

type Obj = Map<String, Value>;

fn obj(v: Option<&Value>) -> Option<&Obj> {
    v.and_then(Value::as_object)
}

/// A whole number from a JSON number (`Math.round`), else the default.
fn int_or(v: Option<&Value>, d: i64) -> i64 {
    match v.and_then(Value::as_f64) {
        Some(n) if n.is_finite() => fl_geom::js::round(n) as i64,
        _ => d,
    }
}

fn is_num(v: Option<&Value>) -> bool {
    v.and_then(Value::as_f64).is_some_and(f64::is_finite)
}

fn rect(v: Option<&Value>) -> Option<Rect> {
    let o = obj(v)?;
    let w = int_or(o.get("w").filter(|x| !x.is_null()).or(o.get("width")), 0);
    let h = int_or(o.get("h").filter(|x| !x.is_null()).or(o.get("height")), 0);
    if w < 1 || h < 1 {
        return None;
    }
    Some(Rect { x: int_or(o.get("x"), 0), y: int_or(o.get("y"), 0), w, h })
}

fn direction(v: Option<&Value>) -> Option<String> {
    let s = match v {
        None | Some(Value::Null) => "forward".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(o) => o.to_string(),
    };
    Some(match s.as_str() {
        "forward" => "forward",
        "reverse" => "reverse",
        "pingpong" => "pingpong",
        "pingpong_reverse" | "pingpong-reverse" => "pingpong-reverse",
        _ => "forward",
    })
    .filter(|d| *d != "forward")
    .map(String::from)
}

fn pivot_of(v: Option<&Value>) -> Option<(f64, f64)> {
    let o = obj(v)?;
    let (x, y) = (o.get("x"), o.get("y"));
    (is_num(x) && is_num(y)).then(|| (x.and_then(Value::as_f64).unwrap(), y.and_then(Value::as_f64).unwrap()))
}

/// Reads the JSON text. None when it is not a sprite sheet description at all.
pub fn read_sheet_json(text: &str) -> Option<SheetData> {
    let raw: Value = serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text)).ok()?;
    let raw = raw.as_object()?;
    // Phaser's multi-atlas keeps its pictures in `textures`; the first one is read.
    let mut root = raw.clone();
    if let Some(first) = raw.get("textures").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_object) {
        for (k, v) in first {
            root.insert(k.clone(), v.clone());
        }
    }
    let mut list: Vec<(String, &Obj)> = Vec::new();
    match root.get("frames") {
        Some(Value::Array(a)) => {
            for (i, f) in a.iter().enumerate() {
                if let Some(f) = f.as_object() {
                    list.push((f.get("filename").and_then(Value::as_str).map(String::from).unwrap_or_else(|| i.to_string()), f));
                }
            }
        }
        Some(Value::Object(m)) => {
            for (k, f) in m {
                if let Some(f) = f.as_object() {
                    list.push((k.clone(), f));
                }
            }
        }
        _ => {}
    }
    if list.is_empty() {
        return None;
    }
    let empty = Obj::new();
    let meta = obj(root.get("meta")).unwrap_or(&empty);
    let mut notes: Vec<String> = Vec::new();
    let mut cells: Vec<Cell> = Vec::new();
    let mut name_index: Vec<(String, usize)> = Vec::new();
    for (i, (key, f)) in list.iter().enumerate() {
        let fv = Value::Object((*f).clone());
        let Some(r) = rect(f.get("frame").filter(|x| !x.is_null()).or(Some(&fv))) else { continue };
        let rotated = f.get("rotated") == Some(&Value::Bool(true));
        let mut cell = Cell { x: r.x, y: r.y, w: r.w, h: r.h, row: i as i64, col: 0, name: Some(key.clone()), delay: None, source: None, offset: None, rotated: false };
        if rotated {
            cell.rotated = true;
        }
        let src = obj(f.get("sourceSize")).map(|s| (int_or(s.get("w"), 0), int_or(s.get("h"), 0)));
        let at = rect(f.get("spriteSourceSize"));
        if let (Some(src), Some(at)) = (src, at) {
            if src.0 > 0 && src.1 > 0 {
                cell.source = Some(src);
                cell.offset = Some((at.x, at.y));
            }
        }
        if let Some(d) = f.get("duration").and_then(Value::as_f64).filter(|d| *d > 0.0) {
            cell.delay = Some(fl_geom::js::round(d));
        }
        match name_index.iter_mut().find(|n| &n.0 == key) {
            Some(n) => n.1 = cells.len(),
            None => name_index.push((key.clone(), cells.len())),
        }
        cells.push(cell);
    }
    if cells.is_empty() {
        return None;
    }

    let mut tags: Vec<SheetTag> = Vec::new();
    for t in meta.get("frameTags").and_then(Value::as_array).map(|a| a.as_slice()).unwrap_or(&[]) {
        let Some(t) = t.as_object() else { continue };
        let Some(name) = t.get("name").and_then(Value::as_str) else { continue };
        let from = int_or(t.get("from"), 0).max(0);
        let to = (cells.len() as i64 - 1).min(int_or(t.get("to"), from));
        if to < from {
            continue;
        }
        tags.push(SheetTag { name: name.into(), from: from as usize, to: to as usize, lp: true, direction: direction(t.get("direction")), repeat: None });
    }
    // Frameling's own `animations`: a list of frames (numbers or names) that is a clip when the frames are side by side.
    if let Some(anims) = obj(root.get("animations")) {
        for (name, a) in anims {
            let Some(a) = a.as_object() else { continue };
            let Some(frames) = a.get("frames").and_then(Value::as_array) else { continue };
            let idx: Vec<i64> = frames
                .iter()
                .map(|x| match x {
                    Value::Number(n) => n.as_f64().map(|v| v as i64).unwrap_or(-1),
                    other => {
                        let k = match other { Value::String(s) => s.clone(), v => v.to_string() };
                        name_index.iter().find(|n| n.0 == k).map(|n| n.1 as i64).unwrap_or(-1)
                    }
                })
                .collect();
            if idx.is_empty() || idx.iter().any(|n| *n < 0 || *n >= cells.len() as i64) {
                continue;
            }
            let mut set = idx.clone();
            set.sort();
            set.dedup();
            if set[set.len() - 1] - set[0] + 1 != set.len() as i64 {
                notes.push(format!("The animation \"{name}\" uses frames that are not side by side, so it was left out."));
                continue;
            }
            let rep = int_or(a.get("repeat"), 0);
            tags.push(SheetTag { name: name.clone(), from: set[0] as usize, to: set[set.len() - 1] as usize, lp: a.get("loop") != Some(&Value::Bool(false)), direction: direction(a.get("direction")), repeat: (rep > 1).then_some(rep as u32) });
        }
    }

    let mut slices: Vec<SheetSlice> = Vec::new();
    for s in meta.get("slices").and_then(Value::as_array).map(|a| a.as_slice()).unwrap_or(&[]) {
        let Some(s) = s.as_object() else { continue };
        let Some(name) = s.get("name").and_then(Value::as_str) else { continue };
        let Some(keys) = s.get("keys").and_then(Value::as_array).filter(|k| !k.is_empty()) else { continue };
        let key = keys.iter().find(|k| obj(Some(k)).is_some_and(|k| int_or(k.get("frame"), 0) == 0)).or(keys.first()).unwrap();
        let key = obj(Some(key));
        let Some(b) = rect(key.and_then(|k| k.get("bounds"))) else { continue };
        let c = rect(key.and_then(|k| k.get("center")));
        let mut slice = SheetSlice { name: name.into(), r: b, center: None, pivot: None, color: None, keys: None };
        // Aseprite measures the middle and the pivot from the slice's own corner.
        if let Some(c) = c {
            slice.center = Some(Rect { x: b.x + c.x, y: b.y + c.y, w: c.w, h: c.h });
        }
        if let Some((px, py)) = pivot_of(key.and_then(|k| k.get("pivot"))) {
            slice.pivot = Some(Pt { x: b.x + fl_geom::js::round(px) as i64, y: b.y + fl_geom::js::round(py) as i64 });
        }
        if let Some(c) = s.get("color").and_then(Value::as_str) {
            slice.color = Some(c.into());
        }
        // Keys that put it somewhere else on other frames.
        let mut ks: Vec<SliceKeyIn> = Vec::new();
        for k in keys {
            let ko = obj(Some(k));
            let Some(kb) = rect(ko.and_then(|k| k.get("bounds"))) else { continue };
            let kc = rect(ko.and_then(|k| k.get("center")));
            let pivot = pivot_of(ko.and_then(|k| k.get("pivot"))).map(|(px, py)| Pt { x: kb.x + fl_geom::js::round(px) as i64, y: kb.y + fl_geom::js::round(py) as i64 });
            ks.push(SliceKeyIn { frame: int_or(ko.and_then(|k| k.get("frame")), 0).max(0), r: kb, center: kc.map(|c| Rect { x: kb.x + c.x, y: kb.y + c.y, w: c.w, h: c.h }), pivot });
        }
        ks.sort_by_key(|k| k.frame);
        let look = |k: &SliceKeyIn| (k.r, k.center, k.pivot);
        if ks.len() > 1 && ks.iter().any(|k| look(k) != look(&ks[0])) {
            slice.r = ks[0].r;
            slice.center = ks[0].center;
            slice.pivot = ks[0].pivot;
            slice.keys = Some(ks);
        }
        slices.push(slice);
    }

    let size = rect(Some(&serde_json::json!({"x": 0, "y": 0, "w": meta.get("size").and_then(|s| s.get("w")), "h": meta.get("size").and_then(|s| s.get("h"))}))).map(|r| (r.w, r.h));
    Some(SheetData {
        app: meta.get("app").and_then(Value::as_str).unwrap_or("").to_string(),
        cells,
        tags,
        slices,
        image: meta.get("image").and_then(Value::as_str).map(String::from),
        size,
        notes,
    })
}

//! Variations in the file, read back (`readOverrides`, `readDiff`, `applyDiffs`, `resolveAfterLoad` in
//! `src/artboards/variationsIo.ts`). Every part of an override is checked: a file can be hand-edited or damaged, and an
//! override ends up drawn.

use super::build::Ctx;
use super::img::{decode_png, trim_pixels};
use super::js::*;
use super::read::{read_clip, read_guides, read_palette};
use super::Blobs;
use crate::variations::*;
use serde_json::Value;
use std::collections::HashMap;

const BAD: [&str; 3] = ["__proto__", "constructor", "prototype"];
fn bad(k: &str) -> bool {
    BAD.contains(&k)
}
const LAYER_LABELS: [&str; 8] = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"];
const SHAPE_TYPES: [&str; 6] = ["stroke", "fill", "path", "instance", "text", "particles"];
const BIG: f64 = (1u32 << 24) as f64;
/// The most art pixels a grid can have a side.
const MAX_GRID: f64 = 16384.0;
/// Most rectangles one stored change can have.
const MAX_READ_RECTS: usize = 64;

fn is_num(v: &Value) -> bool {
    fin(Some(v)).is_some()
}
fn is_int_min(v: &Value, min: f64) -> bool {
    fin(Some(v)).is_some_and(|f| is_int(f) && f >= min)
}
fn is_obj_or_arr(v: &Value) -> bool {
    v.is_object() || v.is_array()
}
/// `strs`: the strings of a list, none of them a bad key.
fn strs(v: Option<&Value>) -> Vec<Value> {
    arr(v).into_iter().flatten().filter(|x| x.as_str().is_some_and(|s| !bad(s))).cloned().collect()
}

/// A key's check: None when the key is not allowed at all, else whether the value passes.
type Checks = fn(&str, &Value) -> Option<bool>;

fn layer_keys(k: &str, v: &Value) -> Option<bool> {
    Some(match k {
        "name" | "blend" | "folder" => v.is_string(),
        "visible" | "locked" | "onion" | "reference" | "clipToBelow" | "paletteLock" => v.is_boolean(),
        "opacity" => fin(Some(v)).is_some_and(|f| (0.0..=1.0).contains(&f)),
        "label" => v.as_str().is_some_and(|s| LAYER_LABELS.contains(&s)),
        "depth" => fin(Some(v)).is_some_and(|f| (-0.9..=100.0).contains(&f)),
        "effects" => v.is_array(),
        "mask" => matches!(v.as_str(), Some("show" | "hide")),
        "bind" | "rig" | "ext" => is_obj_or_arr(v),
        "pixelSize" => is_int_min(v, 1.0),
        "drawMode" => matches!(v.as_str(), Some("object" | "merge")),
        _ => return None,
    })
}
fn sound_keys(k: &str, v: &Value) -> Option<bool> {
    Some(match k {
        "name" => v.is_string(),
        "start" => is_num(v),
        "volume" => fin(Some(v)).is_some_and(|f| (0.0..=1.0).contains(&f)),
        "muted" => v.is_boolean(),
        _ => return None,
    })
}
fn cel_keys(k: &str, v: &Value) -> Option<bool> {
    Some(match k {
        "start" => is_int_min(v, 0.0),
        "length" => is_int_min(v, 1.0),
        "tween" => is_obj_or_arr(v),
        "autoHold" => v.is_boolean(),
        "runFrom" => is_num(v),
        "drawingId" => v.is_string(),
        "offset" => obj(Some(v)).is_some_and(|o| o.get("x").is_some_and(is_num) && o.get("y").is_some_and(is_num)),
        _ => return None,
    })
}
fn view_keys(k: &str, v: &Value) -> Option<bool> {
    Some(match k {
        "x" | "y" | "rotation" => is_num(v),
        "zoom" => fin(Some(v)).is_some_and(|f| f > 0.0),
        _ => return None,
    })
}
fn stage_keys(k: &str, v: &Value) -> Option<bool> {
    let all_with_id = |v: &Value| v.as_array().is_some_and(|a| a.iter().all(|c| obj(Some(c)).is_some_and(|o| o.get("id").is_some_and(|i| i.is_string()))));
    Some(match k {
        "width" | "height" => is_int_min(v, 1.0) && num(Some(v), 0.0) <= 16384.0,
        "background" => v.is_null() || v.is_string(),
        "length" => is_int_min(v, 1.0) && num(Some(v), 0.0) <= 1_000_000.0,
        "fps" => is_int_min(v, 1.0) && num(Some(v), 0.0) <= 120.0,
        "clips" | "markers" => all_with_id(v),
        "flow" => is_obj_or_arr(v),
        "guides" => v.is_array(),
        "inOut" => obj(Some(v)).is_some_and(|o| o.get("start").is_some_and(is_num) && o.get("end").is_some_and(is_num)),
        "perspective" => obj(Some(v)).is_some_and(|o| o.get("points").is_some_and(|p| p.is_array())),
        _ => return None,
    })
}

/// `readPatch`: only the allowed keys whose values pass their check (`checks` None allows any key but id and kind).
fn read_patch(raw: Option<&Value>, checks: Option<Checks>, skip: &[&str]) -> Option<Obj> {
    let raw = obj(raw)?;
    let ok = |k: &str| !bad(k) && !skip.contains(&k) && match checks { Some(c) => c(k, &Value::Null).is_some(), None => k != "id" && k != "kind" };
    let mut set = Obj::new();
    for (k, v) in obj(raw.get("set")).into_iter().flatten() {
        if ok(k) && checks.is_none_or(|c| c(k, v) == Some(true)) {
            set.insert(k.clone(), v.clone());
        }
    }
    let del: Vec<Value> = strs(raw.get("del")).into_iter().filter(|k| ok(k.as_str().unwrap())).collect();
    if set.is_empty() && del.is_empty() {
        return None;
    }
    let mut out = Obj::new();
    if !set.is_empty() {
        out.insert("set".into(), Value::Object(set));
    }
    if !del.is_empty() {
        out.insert("del".into(), Value::Array(del));
    }
    Some(out)
}

fn patch_item(p: Option<Obj>) -> Option<Obj> {
    p.map(|p| make(vec![("patch", Value::Object(p))]))
}

/// `readList`: an override of a list, its parts checked.
fn read_list(raw: Option<&Value>, mut item: Option<&mut dyn FnMut(&Obj) -> Option<Obj>>, added: Option<&mut dyn FnMut(&[Value]) -> Vec<Value>>) -> Option<Obj> {
    let raw = obj(raw)?;
    let mut out = Obj::new();
    if let (Some(items), Some(f)) = (obj(raw.get("items")), item.as_mut()) {
        let mut got = Obj::new();
        for (k, v) in items {
            let Some(v) = v.as_object() else { continue };
            if bad(k) {
                continue;
            }
            if let Some(it) = f(v) {
                got.insert(k.clone(), Value::Object(it));
            }
        }
        if !got.is_empty() {
            out.insert("items".into(), Value::Object(got));
        }
    }
    let removed = strs(raw.get("removed"));
    if !removed.is_empty() {
        out.insert("removed".into(), Value::Array(removed));
    }
    if let (Some(list), Some(f)) = (arr(raw.get("added")), added) {
        let a = f(list);
        if !a.is_empty() {
            out.insert("added".into(), Value::Array(a));
        }
    }
    let order = strs(raw.get("order"));
    if raw.get("order").is_some_and(|o| o.is_array()) && !order.is_empty() {
        out.insert("order".into(), Value::Array(order));
    }
    (!out.is_empty()).then_some(out)
}

/// One stored rectangle of a redrawn picture.
pub struct DiffRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub pixels: Vec<u8>,
}

/// A redrawn drawing's stored changes, read: rectangles of pixels, or tile slots as (slot, tile) pairs.
#[derive(Default)]
pub struct Diff {
    pub rects: Vec<DiffRect>,
    pub cells: Option<Vec<f64>>,
}

/// Stored changes by (variation id, original drawing id). Used once the originals are known, then dropped.
pub type Diffs = HashMap<(String, String), Diff>;

const UNREADABLE: &str = "A variation has a changed picture that could not be read, so it shows the original there.";

/// `readRect`: one stored rectangle, its PNG decoded. None when it cannot be read.
fn read_rect(r: Option<&Value>, ctx: &Ctx) -> Option<DiffRect> {
    let o = obj(r)?;
    let ok = |k: &str| o.get(k).is_some_and(|v| is_int_min(v, 0.0) && num(Some(v), 0.0) < BIG);
    if !(ok("x") && ok("y") && ok("w") && ok("h")) {
        return None;
    }
    let (x, y, w, h) = (num(o.get("x"), 0.0), num(o.get("y"), 0.0), num(o.get("w"), 0.0), num(o.get("h"), 0.0));
    if w == 0.0 || h == 0.0 {
        return Some(DiffRect { x, y, w: 0.0, h: 0.0, pixels: Vec::new() });
    }
    let name = string(o.get("pixels"))?;
    let stem = name.strip_prefix("pixels/").and_then(|s| s.strip_suffix(".png"))?;
    if stem.is_empty() || !stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return None;
    }
    let img = decode_png(ctx.entries.get(name)?).ok()?;
    (img.width as f64 == w && img.height as f64 == h).then_some(DiffRect { x, y, w, h, pixels: img.pixels })
}

/// `readDiff`.
fn read_diff(raw: Option<&Value>, ctx: &mut Ctx) -> Option<Diff> {
    let raw = obj(raw)?;
    let mut out = Diff::default();
    let mut any = false;
    if raw.contains_key("rect") {
        match read_rect(raw.get("rect"), ctx) {
            Some(r) => {
                out.rects.push(r);
                any = true;
            }
            None => ctx.warnings.push(UNREADABLE.into()),
        }
    }
    if let Some(list) = arr(raw.get("rects")) {
        let good: Vec<DiffRect> = list.iter().take(MAX_READ_RECTS).filter_map(|r| read_rect(Some(r), ctx)).collect();
        if good.len() < list.len() {
            ctx.warnings.push(UNREADABLE.into());
        }
        if !good.is_empty() {
            any = true;
        }
        out.rects.extend(good);
    }
    if let Some(cells) = arr(raw.get("cells")) {
        if cells.len() % 2 == 0 && cells.iter().all(|n| is_int_min(n, 0.0)) {
            out.cells = Some(cells.iter().map(|n| num(Some(n), 0.0)).collect());
            any = true;
        }
    }
    any.then_some(out)
}

/// `readOverrides`: the overrides in a file, checked. `layer_kind` says what kind an original layer is (to read the
/// keys added to it). Redrawn drawings' stored changes go in `diffs` under `vid`.
pub fn read_overrides(raw: Option<&Value>, ctx: &mut Ctx, layer_kind: &dyn Fn(&str) -> Option<String>, vid: &str, diffs: &mut Diffs) -> Obj {
    let Some(raw) = obj(raw) else { return Obj::new() };
    let mut out = Obj::new();
    if let Some(mut stage) = read_patch(raw.get("stage"), Some(stage_keys), &[]) {
        if let Some(Value::Object(set)) = stage.get_mut("set") {
            if let Some(Value::Array(clips)) = set.get_mut("clips") {
                for c in clips.iter_mut() {
                    *c = Value::Object(read_clip(c.as_object().unwrap()));
                }
            }
            if set.contains_key("guides") {
                match read_guides(set.get("guides")) {
                    Some(g) => {
                        set.insert("guides".into(), g);
                    }
                    None => {
                        set.shift_remove("guides");
                    }
                }
            }
        }
        out.insert("stage".into(), Value::Object(stage));
    }

    let mut layer_item = |v: &Obj| -> Option<Obj> {
        let patch = read_patch(v.get("patch"), Some(layer_keys), &[]);
        let mut cel_item = |c: &Obj| -> Option<Obj> { Some(read_patch(c.get("patch"), Some(cel_keys), &[]).map(|p| make(vec![("patch", Value::Object(p))])).unwrap_or_default()) };
        let mut no_added = |_: &[Value]| -> Vec<Value> { Vec::new() };
        let sub = read_list(v.get("sub"), Some(&mut cel_item), Some(&mut no_added));
        // Keys only added (no key of the original changed) have no sub yet: keep the entry, the keys are read below.
        let adds_keys = obj(v.get("sub")).and_then(|s| arr(s.get("added"))).is_some_and(|a| !a.is_empty());
        if patch.is_none() && sub.is_none() && !adds_keys {
            return None;
        }
        let mut it = Obj::new();
        if let Some(p) = patch {
            it.insert("patch".into(), Value::Object(p));
        }
        match sub {
            Some(s) => {
                it.insert("sub".into(), Value::Object(s));
            }
            None if adds_keys => {
                it.insert("sub".into(), Value::Object(Obj::new()));
            }
            None => {}
        }
        Some(it)
    };
    let layers = {
        let mut added_layers = |list: &[Value]| -> Vec<Value> {
            let ok: Vec<Value> = list.iter().filter(|l| obj(Some(l)).and_then(|o| string(o.get("id"))).is_some_and(|i| !bad(i))).cloned().collect();
            ctx.read_layers(&ok).map(|l| l.into_iter().map(Value::Object).collect()).unwrap_or_default()
        };
        read_list(raw.get("layers"), Some(&mut layer_item), Some(&mut added_layers))
    };
    if let Some(mut layers) = layers {
        // Keys added to an original layer need that layer's kind to be read.
        if let Some(Value::Object(items)) = layers.get_mut("items") {
            for (lid, it) in items.iter_mut() {
                let raw_added = obj(raw.get("layers")).and_then(|l| obj(l.get("items"))).and_then(|i| obj(i.get(lid))).and_then(|r| obj(r.get("sub"))).and_then(|s| arr(s.get("added")));
                let (Some(list), Some(kind)) = (raw_added, layer_kind(lid)) else { continue };
                let probe = Value::Object(make(vec![("id", "tmp".into()), ("name", "tmp".into()), ("kind", kind.into()), ("cels", Value::Array(list.clone()))]));
                let added = ctx.read_layers(&[probe]).ok().and_then(|mut l| l.pop()).and_then(|mut l| l.shift_remove("cels")).and_then(|c| c.as_array().cloned()).unwrap_or_default();
                if added.is_empty() {
                    continue;
                }
                let it = it.as_object_mut().unwrap();
                let mut sub = obj(it.get("sub")).cloned().unwrap_or_default();
                sub.insert("added".into(), Value::Array(added));
                it.insert("sub".into(), Value::Object(sub));
            }
        }
        out.insert("layers".into(), Value::Object(layers));
    }

    if let Some(raw_drawings) = obj(raw.get("drawings")) {
        let mut drawings = Obj::new();
        for (k, v) in raw_drawings {
            let Some(v) = v.as_object() else { continue };
            if bad(k) {
                continue;
            }
            let mut d = Obj::new();
            if v.get("replaced") == Some(&Value::Bool(true)) {
                d.insert("replaced".into(), Value::Bool(true));
                if let Some(diff) = read_diff(v.get("diff"), ctx) {
                    diffs.insert((vid.to_string(), k.clone()), diff);
                }
            }
            if let Some(p) = read_patch(v.get("patch"), None, &["shapes", "view"]) {
                d.insert("patch".into(), Value::Object(p));
            }
            if let Some(p) = read_patch(v.get("view"), Some(view_keys), &[]) {
                d.insert("view".into(), Value::Object(p));
            }
            let mut shape_item = |s: &Obj| patch_item(read_patch(s.get("patch"), None, &["type"]));
            let mut shape_added = |list: &[Value]| -> Vec<Value> {
                list.iter().filter(|s| obj(Some(s)).is_some_and(|o| string(o.get("id")).is_some_and(|i| !bad(i)) && string(o.get("type")).is_some_and(|t| SHAPE_TYPES.contains(&t)))).cloned().collect()
            };
            if let Some(s) = read_list(v.get("shapes"), Some(&mut shape_item), Some(&mut shape_added)) {
                d.insert("shapes".into(), Value::Object(s));
            }
            if !d.is_empty() {
                drawings.insert(k.clone(), Value::Object(d));
            }
        }
        if !drawings.is_empty() {
            out.insert("drawings".into(), Value::Object(drawings));
        }
    }

    if obj(raw.get("audio")).is_some() {
        let mut sound_item = |c: &Obj| patch_item(read_patch(c.get("patch"), Some(sound_keys), &[]));
        let mut sound_added = |list: &[Value]| -> Vec<Value> { ctx.unpack_audio(Some(&Value::Array(list.to_vec()))).unwrap_or_default() };
        if let Some(a) = read_list(raw.get("audio"), Some(&mut sound_item), Some(&mut sound_added)) {
            out.insert("audio".into(), Value::Object(a));
        }
    }

    if let Some(p) = obj(raw.get("palette")) {
        if let Some(list) = arr(p.get("changes")) {
            let pairs: Vec<Change> = list.iter().filter_map(|c| Some((string(c.get("from"))?.to_string(), string(c.get("to"))?.to_string()))).filter(|(f, t)| rgb_key(f) >= 0 && rgb_key(t) >= 0).collect();
            let changes = tidy_changes(&pairs);
            if !changes.is_empty() {
                out.insert("palette".into(), Value::Object(make(vec![("changes", changes_value(&changes))])));
            }
        } else if let Some(legacy) = read_palette(raw.get("palette")) {
            // A file from before colourways were per colour: the whole palette, turned into changes once the original's is known.
            if arr(legacy.get("colors")).is_some_and(|c| !c.is_empty()) {
                out.insert("palette".into(), Value::Object(make(vec![("changes", Value::Array(vec![])), ("legacy", legacy)])));
            }
        }
    }
    normalize(out)
}

fn non_empty(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
        _ => false,
    }
}

/// `normalize`: the overrides with empty parts left out.
pub fn normalize(ov: Obj) -> Obj {
    let mut out = Obj::new();
    if let Some(stage) = obj(ov.get("stage")) {
        if stage.get("set").is_some_and(|s| !s.is_null()) || non_empty(stage.get("del")) {
            out.insert("stage".into(), Value::Object(stage.clone()));
        }
    }
    if let Some(l) = obj(ov.get("layers")) {
        let mut lo = Obj::new();
        let mut items = Obj::new();
        for (k, it) in obj(l.get("items")).into_iter().flatten() {
            let sub = obj(it.get("sub")).filter(|s| non_empty(s.get("items")) || non_empty(s.get("removed")) || non_empty(s.get("added")));
            let patch = obj(it.get("patch")).filter(|p| p.get("set").is_some() || non_empty(p.get("del")));
            if patch.is_some() || sub.is_some() {
                let mut o = Obj::new();
                if let Some(p) = patch {
                    o.insert("patch".into(), Value::Object(p.clone()));
                }
                if let Some(s) = sub {
                    o.insert("sub".into(), Value::Object(s.clone()));
                }
                items.insert(k.clone(), Value::Object(o));
            }
        }
        if !items.is_empty() {
            lo.insert("items".into(), Value::Object(items));
        }
        for k in ["removed", "added"] {
            if non_empty(l.get(k)) {
                lo.insert(k.into(), l[k].clone());
            }
        }
        if let Some(o) = l.get("order") {
            lo.insert("order".into(), o.clone());
        }
        if !lo.is_empty() {
            out.insert("layers".into(), Value::Object(lo));
        }
    }
    if non_empty(ov.get("drawings")) {
        out.insert("drawings".into(), ov["drawings"].clone());
    }
    if let Some(au) = obj(ov.get("audio")) {
        if non_empty(au.get("items")) || non_empty(au.get("removed")) || non_empty(au.get("added")) || au.get("order").is_some() {
            out.insert("audio".into(), Value::Object(au.clone()));
        }
    }
    if let Some(pal) = obj(ov.get("palette")) {
        let changes = changes_of(ov.get("palette"));
        let t = tidy_changes(&changes);
        let legacy = pal.get("legacy");
        if !t.is_empty() || legacy.is_some() {
            if t == changes {
                out.insert("palette".into(), Value::Object(pal.clone()));
            } else {
                let mut p = make(vec![("changes", changes_value(&t))]);
                if let Some(l) = legacy {
                    p.insert("legacy".into(), l.clone());
                }
                out.insert("palette".into(), Value::Object(p));
            }
        }
    }
    out
}

/// `pixelsOver`: a drawing's pixels (a w x h block at x, y) over the rectangle, see-through where it holds nothing.
pub fn pixels_over(px: &[u8], dx: i64, dy: i64, dw: usize, dh: usize, rx: i64, ry: i64, rw: usize, rh: usize) -> Vec<u8> {
    let mut out = vec![0u8; rw * rh * 4];
    if px.len() < dw * dh * 4 {
        return out;
    }
    for y in 0..dh {
        let ty = dy + y as i64 - ry;
        if ty < 0 || ty >= rh as i64 {
            continue;
        }
        let x0 = (rx - dx).max(0);
        let x1 = (rx + rw as i64 - dx).min(dw as i64);
        if x1 <= x0 {
            continue;
        }
        let src = (y * dw + x0 as usize) * 4;
        let dst = (ty as usize * rw + (dx + x0 - rx) as usize) * 4;
        let len = (x1 - x0) as usize * 4;
        out[dst..dst + len].copy_from_slice(&px[src..src + len]);
    }
    out
}

/// `applyDiffs`: the whole redrawn drawings made from the original's and each stored change.
fn apply_diffs(doc: &mut Obj, vid: &str, ov: &Obj, changes: &[Change], blobs: &mut Blobs, diffs: &mut Diffs) {
    let origs: Vec<String> = obj(ov.get("drawings")).map(|d| d.keys().cloned().collect()).unwrap_or_default();
    for orig in origs {
        let Some(diff) = diffs.remove(&(vid.to_string(), orig.clone())) else { continue };
        let Some(base) = obj(doc.get("drawings")).and_then(|d| obj(d.get(&orig))).cloned() else { continue };
        let alias = alias_id(&orig, vid);
        let made: Option<Obj> = match string(base.get("kind")) {
            Some("pixel") if !diff.rects.is_empty() => (|| {
                let (bx, by) = (num(base.get("x"), 0.0) as i64, num(base.get("y"), 0.0) as i64);
                let (bw, bh) = (num(base.get("width"), 0.0) as usize, num(base.get("height"), 0.0) as usize);
                let own = pixels_of(&base, blobs).unwrap_or(&[]).to_vec();
                let own = recolour_pixels(&own, changes).unwrap_or(own);
                // The original's block and every stored rectangle, laid over one area.
                let mut u: Option<(i64, i64, i64, i64)> = (bw > 0 && bh > 0).then_some((bx, by, bw as i64, bh as i64));
                let good: Vec<&DiffRect> = diff.rects.iter().filter(|r| r.w > 0.0 && r.h > 0.0 && r.x + r.w <= MAX_GRID && r.y + r.h <= MAX_GRID).collect();
                for r in &good {
                    let (rx, ry, rw, rh) = (r.x as i64, r.y as i64, r.w as i64, r.h as i64);
                    let (ux, uy, uw, uh) = u.unwrap_or((rx, ry, rw, rh));
                    let x = ux.min(rx);
                    let y = uy.min(ry);
                    u = Some((x, y, (ux + uw).max(rx + rw) - x, (uy + uh).max(ry + rh) - y));
                }
                let (ux, uy, uw, uh) = u?;
                if (uw * uh) as f64 > MAX_GRID * MAX_GRID / 4.0 {
                    return None;
                }
                let mut px = if own.len() == bw * bh * 4 { pixels_over(&own, bx, by, bw, bh, ux, uy, uw as usize, uh as usize) } else { vec![0u8; (uw * uh * 4) as usize] };
                for r in &good {
                    let (rw, rh) = (r.w as usize, r.h as usize);
                    for row in 0..rh {
                        let at = (((r.y as i64 - uy) as usize + row) * uw as usize + (r.x as i64 - ux) as usize) * 4;
                        px[at..at + rw * 4].copy_from_slice(&r.pixels[row * rw * 4..(row + 1) * rw * 4]);
                    }
                }
                let mut d = base.clone();
                d.shift_remove("x");
                d.shift_remove("y");
                d.insert("id".into(), alias.as_str().into());
                if ux != 0 {
                    d.insert("x".into(), n(ux as f64));
                }
                if uy != 0 {
                    d.insert("y".into(), n(uy as f64));
                }
                // `trimmedDrawing`
                let (tx, ty, tw, th, tp) = trim_pixels(&px, uw as usize, uh as usize, ux, uy);
                let key = format!("drawing:{alias}");
                if tw == uw as usize && th == uh as usize && tx == ux && ty == uy {
                    d.insert("width".into(), n(uw as f64));
                    d.insert("height".into(), n(uh as f64));
                    blobs.insert(key.clone(), px);
                } else {
                    d.insert("width".into(), n(tw as f64));
                    d.insert("height".into(), n(th as f64));
                    blobs.insert(key.clone(), tp);
                    if tx != 0 { d.insert("x".into(), n(tx as f64)); } else { d.shift_remove("x"); }
                    if ty != 0 { d.insert("y".into(), n(ty as f64)); } else { d.shift_remove("y"); }
                }
                d.insert("pixels".into(), Value::Object(make(vec![("$blob", key.into())])));
                Some(d)
            })(),
            Some("tilemap") if diff.cells.is_some() => {
                let mut cells: Vec<Value> = arr(base.get("cells")).cloned().unwrap_or_default();
                let dc = diff.cells.as_ref().unwrap();
                let mut i = 0;
                while i + 1 < dc.len() {
                    if (dc[i] as usize) < cells.len() && dc[i] < cells.len() as f64 {
                        cells[dc[i] as usize] = n(to_u32(dc[i + 1]) as f64);
                    }
                    i += 2;
                }
                let mut d = base.clone();
                d.insert("id".into(), alias.as_str().into());
                d.insert("cells".into(), Value::Array(cells));
                Some(d)
            }
            _ => None,
        };
        if let (Some(d), Some(Value::Object(all))) = (made, doc.get_mut("drawings")) {
            all.insert(alias, Value::Object(d));
        }
    }
}

/// `x >>> 0`.
fn to_u32(f: f64) -> u32 {
    if !f.is_finite() {
        return 0;
    }
    f.trunc().rem_euclid(4294967296.0) as u32
}

/// `resolveAfterLoad`: each variation gets its content worked out from its original. A variation whose original is
/// missing is dropped (with a warning), since it has no content of its own to fall back on.
pub fn resolve_after_load(doc: &mut Obj, warnings: &mut Vec<String>, blobs: &mut Blobs, diffs: &mut Diffs) {
    let has = arr(doc.get("artboards")).is_some_and(|l| l.iter().any(|a| string(a.get("variationOf")).is_some_and(|v| !v.is_empty())));
    if !has {
        return;
    }
    let open = active_id(doc);
    let len = arr(doc.get("artboards")).map(|l| l.len()).unwrap_or(0);
    for i in (0..len).rev() {
        let a = doc["artboards"][i].as_object().unwrap().clone();
        let Some(of) = string(a.get("variationOf")).filter(|v| !v.is_empty()) else { continue };
        let vid = string(a.get("id")).unwrap_or("").to_string();
        let src = arr(doc.get("artboards")).unwrap().iter().find(|b| string(b.get("id")) == Some(of)).filter(|b| string(b.get("variationOf")).is_none_or(|v| v.is_empty())).cloned();
        let base: Option<Obj> = src.as_ref().and_then(|s| if string(s.get("id")).map(|x| x.to_string()) == open { Some(take_content(doc)) } else { obj(s.get("content")).cloned() });
        let Some(base) = base else {
            warnings.push(format!("The variation \"{}\" lost the artboard it followed and was left out.", string(a.get("name")).unwrap_or("")));
            if let Some(Value::Array(l)) = doc.get_mut("artboards") {
                l.remove(i);
            }
            continue;
        };
        let mut ov = obj(a.get("overrides")).cloned().unwrap_or_default();
        // Stored changes of a drawing are on top of the original's, with the colourway on (an older file: without it).
        let legacy = obj(ov.get("palette")).and_then(|p| p.get("legacy")).cloned();
        let changes = if legacy.is_some() { Vec::new() } else { changes_of(ov.get("palette")) };
        apply_diffs(doc, &vid, &ov, &changes, blobs, diffs);
        if let Some(legacy) = legacy {
            let ch = migrate_legacy(doc, &legacy);
            if ch.is_empty() {
                ov.shift_remove("palette");
            } else {
                ov.insert("palette".into(), Value::Object(make(vec![("changes", changes_value(&ch))])));
            }
        }
        let drawings = obj(doc.get("drawings")).cloned().unwrap_or_default();
        let (content, own) = resolve_content(&base, &drawings, &ov, &vid, &drawings, blobs);
        if let Some(Value::Object(all)) = doc.get_mut("drawings") {
            for (k, v) in own {
                all.insert(k, v);
            }
        }
        let board = doc["artboards"][i].as_object_mut().unwrap();
        board.insert("overrides".into(), Value::Object(ov));
        board.insert("content".into(), Value::Object(content));
    }
}

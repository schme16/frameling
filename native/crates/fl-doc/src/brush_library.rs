//! Saved brushes: the rules for the brushes you keep, as pure functions on their JSON (`src/brushes/model.ts`, `library.ts`). A preset is
//! `{id, name, tool, brush | pixel, group?, pair?}`: `tool` is `brush` for a vector brush and `pixel` for a pixel brush. The starters that
//! come with Frameling are never in the list you keep, so they can't be changed or deleted; they only decide which names are taken.

use crate::store::default_brush;
use crate::ui_memory::brush_from;
use fl_format::types::BrushSettings;
use serde_json::{json, Map, Value};

/// How many brushes of your own you can keep.
pub const MAX_PRESETS: usize = 1000;
pub const MAX_NAME: usize = 40;
pub const MAX_GROUP: usize = 40;
pub const MY_GROUP: &str = "My brushes";
pub const STARTERS_GROUP: &str = "Starters";
const RESERVED: [&str; 3] = ["favourites", "recent", "all brushes"];
pub const BRUSHES_FORMAT: &str = "frameling-brushes";
pub const BRUSHES_VERSION: i64 = 1;
pub const BRUSHES_EXT: &str = ".frameling-brushes.json";

fn tidy(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(s: &str, n: usize) -> String {
    // JavaScript counts UTF-16 units; for names a character count is the same except for rare emoji.
    s.chars().take(n).collect::<String>().trim().to_string()
}

/// A brush name as it is kept: spaces tidied, cut to length.
pub fn clean_name(raw: &str) -> String {
    cut(&tidy(raw), MAX_NAME)
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// `name`, or the first "name 2", "name 3"... that nothing else has.
pub fn unique_name(name: &str, taken: &[String]) -> String {
    let cleaned = clean_name(name);
    let base = if cleaned.is_empty() { "My brush".to_string() } else { cleaned };
    if !taken.iter().any(|t| same(t, &base)) {
        return base;
    }
    for n in 2.. {
        let tail = format!(" {n}");
        let cand = format!("{}{}", cut(&base, MAX_NAME - tail.len()), tail);
        if !taken.iter().any(|t| same(t, &cand)) {
            return cand;
        }
    }
    unreachable!()
}

/// A group name as it is kept: spaces tidied, cut to length. None when it is nothing, or is "My brushes" or a section name.
pub fn clean_group(raw: Option<&str>) -> Option<String> {
    let g = cut(&tidy(raw?), MAX_GROUP);
    if g.is_empty() {
        return None;
    }
    let low = g.to_lowercase();
    (low != MY_GROUP.to_lowercase() && low != STARTERS_GROUP.to_lowercase() && !RESERVED.contains(&low.as_str())).then_some(g)
}

/// True when two brushes are the same brush (numbers within a hair, since a slider can leave rounding behind).
pub fn same_brush(a: &BrushSettings, b: &BrushSettings) -> bool {
    let close = |x: f64, y: f64| (x - y).abs() < 1e-6;
    close(a.size, b.size) && close(a.thinning, b.thinning) && close(a.smoothing, b.smoothing) && close(a.streamline, b.streamline) && close(a.taper_start, b.taper_start) && close(a.taper_end, b.taper_end) && a.cap_start == b.cap_start && a.cap_end == b.cap_end && fl_geom::tip::same_tip(a.tip.as_ref(), b.tip.as_ref())
}

fn set_group(p: &mut Value, raw: Option<&str>) {
    let Some(o) = p.as_object_mut() else { return };
    match clean_group(raw) {
        Some(g) => o.insert("group".into(), json!(g)),
        None => o.shift_remove("group"),
    };
}

pub fn name_of(p: &Value) -> &str {
    p.get("name").and_then(Value::as_str).unwrap_or("")
}

pub fn id_of(p: &Value) -> &str {
    p.get("id").and_then(Value::as_str).unwrap_or("")
}

/// One saved brush as it is read from storage or a shared file, or none when it is not one. Nothing in it is trusted.
pub fn sanitize_preset(raw: &Value, id: &str) -> Option<Value> {
    let r = raw.as_object()?;
    let name = clean_name(r.get("name").and_then(Value::as_str).unwrap_or(""));
    if name.is_empty() {
        return None;
    }
    let tool = match r.get("tool").and_then(Value::as_str) {
        None | Some("brush") => "brush",
        Some("pixel") => "pixel",
        Some(_) => return None,
    };
    if r.get("tool").is_some_and(|t| !t.is_string()) {
        return None;
    }
    let group = clean_group(r.get("group").and_then(Value::as_str));
    let mut one = Map::new();
    one.insert("id".into(), json!(id));
    one.insert("name".into(), json!(name));
    one.insert("tool".into(), json!(tool));
    if tool == "pixel" {
        let spec = r.get("pixel").filter(|s| s.get("kind").and_then(Value::as_str).is_some_and(|k| ["dab", "soft", "dry"].contains(&k)))?;
        one.insert("brush".into(), serde_json::to_value(default_brush()).ok()?);
        one.insert("pixel".into(), spec.clone());
        if let Some(mate) = r.get("pair").and_then(|p| brush_from(p, &default_brush())) {
            one.insert("pair".into(), mate);
        }
    } else {
        one.insert("brush".into(), brush_from(r.get("brush")?, &default_brush())?);
        if let Some(mate) = r.get("pair").filter(|s| s.get("kind").and_then(Value::as_str).is_some_and(|k| ["dab", "soft", "dry"].contains(&k))) {
            one.insert("pair".into(), mate.clone());
        }
    }
    let mut v = Value::Object(one);
    set_group(&mut v, group.as_deref());
    Some(v)
}

/// A list read from storage: only brushes that read, none with a starter's id or one used twice, names kept apart. `starters` are the names the
/// built-in brushes have.
pub fn sanitize_list(raw: &Value, starters: &[String]) -> Vec<Value> {
    let Some(items) = raw.as_array() else { return Vec::new() };
    let mut out: Vec<Value> = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for item in items {
        if out.len() >= MAX_PRESETS {
            break;
        }
        let id_in = item.get("id").and_then(Value::as_str).unwrap_or("");
        let id = if !id_in.is_empty() && !id_in.starts_with("starter:") && !ids.contains(id_in) { id_in.to_string() } else { format!("b{}x{}", out.len(), ids.len()) };
        let Some(mut p) = sanitize_preset(item, &id) else { continue };
        let taken: Vec<String> = starters.iter().cloned().chain(out.iter().map(|x| name_of(x).to_string())).collect();
        let unique = unique_name(name_of(&p), &taken);
        p["name"] = json!(unique);
        ids.insert(id);
        out.push(p);
    }
    out
}

/// What saving did: the new list, the brush saved, and whether it took the place of one with the same name.
pub struct Saved {
    pub list: Vec<Value>,
    pub preset: Value,
    pub replaced: bool,
}

fn save_any(list: &[Value], starters: &[String], name: &str, new_id: &str, group: Option<&str>, tool: &str, fields: &[(&str, Value)]) -> Option<Saved> {
    let clean = clean_name(name);
    if clean.is_empty() {
        return None;
    }
    let tool_of = |p: &Value| p.get("tool").and_then(Value::as_str).unwrap_or("brush").to_string();
    if let Some(at) = list.iter().position(|p| same(name_of(p), &clean) && tool_of(p) == tool) {
        let mut preset = list[at].clone();
        for (k, v) in fields {
            preset[*k] = v.clone();
        }
        if group.is_some() {
            set_group(&mut preset, group);
        }
        let mut out = list.to_vec();
        out[at] = preset.clone();
        return Some(Saved { list: out, preset, replaced: true });
    }
    if list.len() >= MAX_PRESETS {
        return None;
    }
    let taken: Vec<String> = starters.iter().cloned().chain(list.iter().filter(|p| tool_of(p) != tool).map(|p| name_of(p).to_string())).collect();
    let mut preset = json!({"id": new_id, "name": unique_name(&clean, &taken), "tool": tool});
    for (k, v) in fields {
        preset[*k] = v.clone();
    }
    set_group(&mut preset, group);
    let mut out = list.to_vec();
    out.push(preset.clone());
    Some(Saved { list: out, preset, replaced: false })
}

/// Saves a vector brush under a name: the same name again takes the place of that brush, a name a starter has gets a number.
pub fn save_preset(list: &[Value], starters: &[String], name: &str, brush: &Value, new_id: &str, group: Option<&str>) -> Option<Saved> {
    save_any(list, starters, name, new_id, group, "brush", &[("brush", brush.clone())])
}

/// Saves a pixel brush under a name, with the same rules as `save_preset`.
pub fn save_pixel_preset(list: &[Value], starters: &[String], name: &str, spec: &Value, new_id: &str, group: Option<&str>) -> Option<Saved> {
    save_any(list, starters, name, new_id, group, "pixel", &[("brush", serde_json::to_value(default_brush()).unwrap_or(Value::Null)), ("pixel", spec.clone())])
}

/// Moves a brush of yours into a group (empty: back to "My brushes").
pub fn move_preset(list: &[Value], id: &str, group: &str) -> Vec<Value> {
    list.iter()
        .map(|p| {
            if id_of(p) != id {
                return p.clone();
            }
            let mut n = p.clone();
            set_group(&mut n, Some(group));
            n
        })
        .collect()
}

/// A saved brush with the brush in use put into it. On a brush made for the other kind of layer it is that kind's half that changes.
pub fn update_preset(list: &[Value], id: &str, brush: &Value) -> Vec<Value> {
    list.iter()
        .map(|p| {
            if id_of(p) != id {
                return p.clone();
            }
            let mut n = p.clone();
            n[if p.get("tool").and_then(Value::as_str).unwrap_or("brush") == "brush" { "brush" } else { "pair" }] = brush.clone();
            n
        })
        .collect()
}

pub fn update_pixel_preset(list: &[Value], id: &str, spec: &Value) -> Vec<Value> {
    list.iter()
        .map(|p| {
            if id_of(p) != id {
                return p.clone();
            }
            let mut n = p.clone();
            n[if p.get("tool").and_then(Value::as_str) == Some("pixel") { "pixel" } else { "pair" }] = spec.clone();
            n
        })
        .collect()
}

pub fn rename_preset(list: &[Value], starters: &[String], id: &str, name: &str) -> Vec<Value> {
    let clean = clean_name(name);
    if clean.is_empty() || !list.iter().any(|p| id_of(p) == id) {
        return list.to_vec();
    }
    let taken: Vec<String> = starters.iter().cloned().chain(list.iter().filter(|p| id_of(p) != id).map(|p| name_of(p).to_string())).collect();
    let unique = unique_name(&clean, &taken);
    list.iter()
        .map(|p| {
            if id_of(p) != id {
                return p.clone();
            }
            let mut n = p.clone();
            n["name"] = json!(unique);
            n
        })
        .collect()
}

pub fn delete_preset(list: &[Value], id: &str) -> Vec<Value> {
    list.iter().filter(|p| id_of(p) != id).cloned().collect()
}

/// The next (or previous) brush after the lit one, wrapping round; none when there are none. With none lit it starts at the first (or last).
pub fn step_index(ids: &[String], active: Option<&str>, by: i64) -> Option<usize> {
    if ids.is_empty() {
        return None;
    }
    let n = ids.len() as i64;
    match active.and_then(|a| ids.iter().position(|i| i == a)) {
        None => Some(if by == 1 { 0 } else { ids.len() - 1 }),
        Some(at) => Some(((at as i64 + by + n) % n) as usize),
    }
}

/// How one brush is written when it is shared: no id, only what it needs.
pub fn preset_body(p: &Value) -> Value {
    let tool = p.get("tool").and_then(Value::as_str).unwrap_or("brush");
    let mut o = Map::new();
    o.insert("name".into(), p["name"].clone());
    o.insert("tool".into(), json!(tool));
    if tool == "pixel" {
        o.insert("pixel".into(), p["pixel"].clone());
    } else {
        o.insert("brush".into(), p["brush"].clone());
    }
    if let Some(pair) = p.get("pair").filter(|v| !v.is_null()) {
        o.insert("pair".into(), pair.clone());
    }
    if let Some(g) = p.get("group").filter(|v| !v.is_null()) {
        o.insert("group".into(), g.clone());
    }
    Value::Object(o)
}

/// The text to save or copy for these brushes (the starters are never in it: everyone has them).
pub fn brushes_to_text(list: &[Value]) -> String {
    let presets: Vec<Value> = list.iter().filter(|p| p.get("builtin").and_then(Value::as_bool) != Some(true)).map(preset_body).collect();
    serde_json::to_string_pretty(&json!({"format": BRUSHES_FORMAT, "version": BRUSHES_VERSION, "presets": presets})).unwrap_or_default()
}

/// A file name for a shared set: "my-brushes.frameling-brushes.json".
pub fn brushes_file_name() -> String {
    format!("my-brushes{BRUSHES_EXT}")
}

// ---------------------------------------------------------------- what is changed on a brush, part by part (`src/brushes/parts.ts`)

/// What differs between a brush as it was saved and as it is now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub changed: bool,
    pub tip: bool,
    pub stick: bool,
    pub other: bool,
    pub paper: bool,
}

fn tip_of(b: &Value) -> Option<&Value> {
    b.get("tip").filter(|t| t.is_object())
}

fn tip_kind(b: &Value) -> Option<&str> {
    tip_of(b)?.get("kind")?.as_str()
}

/// The stick (the dry medium) that lives inside a chalk or charcoal tip.
pub fn stick_of(b: &Value) -> Option<&str> {
    let t = tip_of(b)?;
    matches!(tip_kind(b), Some("chalk" | "charcoal")).then(|| t.get("dry")?.as_str()).flatten()
}

fn paper_of(b: &Value) -> Option<&Value> {
    tip_of(b)?.get("paper")
}

fn no_paper(b: &Value) -> Value {
    let mut b = b.clone();
    if let Some(t) = b.get_mut("tip").and_then(Value::as_object_mut) {
        t.shift_remove("paper");
    }
    b
}

fn typed(v: &Value) -> BrushSettings {
    serde_json::from_value(v.clone()).unwrap_or_else(|_| default_brush())
}

fn with_tip(b: &Value, tip: Option<&Value>) -> Value {
    let mut o = b.clone();
    match (o.as_object_mut(), tip) {
        (Some(m), Some(t)) => m.insert("tip".into(), t.clone()),
        (Some(m), None) => m.shift_remove("tip"),
        _ => None,
    };
    o
}

/// `partsOf`: which parts of `live` differ from `was`, the brush as it came.
pub fn parts_of(was: &Value, live: &Value) -> Parts {
    let kind = tip_kind(was) != tip_kind(live);
    let stick = stick_of(was) != stick_of(live);
    let other = !same_brush(&typed(&with_tip(live, tip_of(was))), &typed(was));
    let was_np = no_paper(was);
    let tweaked = !kind && !stick && !same_brush(&typed(&with_tip(&was_np, tip_of(&no_paper(live)))), &typed(&with_tip(&was_np, tip_of(&was_np))));
    let paper = !kind && paper_of(was) != paper_of(live);
    Parts { changed: kind || stick || other || tweaked || paper, tip: kind || tweaked, stick, other, paper }
}

/// The brush with its tip put back as it came (the paper it has now stays).
pub fn with_tip_of(live: &Value, was: &Value) -> Value {
    let mut out = live.clone();
    if let Some(m) = out.as_object_mut() {
        m.shift_remove("tip");
    }
    let Some(_) = tip_of(was) else { return out };
    let mut tip = no_paper(was)["tip"].clone();
    if let (Some(own), true) = (paper_of(live), tip.get("dry").is_some_and(|d| !d.is_null())) {
        tip["paper"] = own.clone();
    }
    with_tip(&out, Some(&tip))
}

/// The brush with its paper put back as it came (only a chalk or charcoal tip has one of its own).
pub fn with_paper_of(live: &Value, was: &Value) -> Value {
    if !matches!(tip_kind(live), Some("chalk" | "charcoal")) {
        return live.clone();
    }
    let mut t = no_paper(live)["tip"].clone();
    if let Some(own) = paper_of(was) {
        t["paper"] = own.clone();
    }
    with_tip(live, Some(&t))
}

/// The brush with its stick put back as it came.
pub fn with_stick_of(live: &Value, was: &Value) -> Value {
    if !matches!(tip_kind(live), Some("chalk" | "charcoal")) {
        return live.clone();
    }
    let mut t = live["tip"].clone();
    if let Some(m) = t.as_object_mut() {
        m.shift_remove("dry");
    }
    if let Some(d) = tip_of(was).and_then(|t| t.get("dry")).filter(|d| !d.is_null()) {
        t["dry"] = d.clone();
    }
    with_tip(live, Some(&t))
}

/// The most a shared brushes file may hold, in characters (`MAX_BRUSHES_BYTES`).
pub const MAX_BRUSHES_BYTES: usize = 1024 * 1024;

/// What reading shared text gave: the brushes in it, and how many could not be read.
#[derive(Clone, Debug, PartialEq)]
pub enum Parsed {
    Ok { presets: Vec<Value>, skipped: usize },
    Bad(String),
}

/// `parseBrushesText`: the brushes in a shared file or pasted text, each read safely (nothing in it is trusted), or the reason it is not one.
pub fn parse_brushes_text(text: &str) -> Parsed {
    let bad = |m: &str| Parsed::Bad(m.to_string());
    if text.encode_utf16().count() > MAX_BRUSHES_BYTES {
        return bad("That is too big to be a set of brushes.");
    }
    let Ok(raw) = serde_json::from_str::<Value>(text.strip_prefix('\u{feff}').unwrap_or(text)) else {
        return bad("That is not a set of brushes. It should be a file or text copied from Frameling.");
    };
    if !raw.is_object() || raw.get("format").and_then(Value::as_str) != Some(BRUSHES_FORMAT) {
        return bad("That is not a set of Frameling brushes.");
    }
    if raw.get("version").and_then(Value::as_f64).is_some_and(|v| v > BRUSHES_VERSION as f64) {
        return bad("Those brushes are from a newer Frameling. Update Frameling to use them.");
    }
    let Some(items) = raw.get("presets").and_then(Value::as_array) else { return bad("There are no brushes in that.") };
    let mut presets: Vec<Value> = Vec::new();
    let mut skipped = 0;
    for item in items {
        let one = if presets.len() < MAX_PRESETS { sanitize_preset(item, "in") } else { None };
        match one {
            Some(p) => {
                let mut out = Map::new();
                for k in ["name", "brush", "pixel", "pair", "group"] {
                    if let Some(v) = p.get(k) {
                        out.insert(k.into(), v.clone());
                    }
                }
                presets.push(Value::Object(out));
            }
            None => skipped += 1,
        }
    }
    if presets.is_empty() {
        return bad("There are no brushes in that.");
    }
    Parsed::Ok { presets, skipped }
}

/// `addShared`: adds shared brushes to your list under fresh ids, with names that don't clash with the starters' or yours. Stops at the limit.
pub fn add_shared(list: &[Value], starters: &[String], incoming: &[Value], mut new_id: impl FnMut() -> String) -> (Vec<Value>, usize) {
    let mut out = list.to_vec();
    let mut added = 0;
    for it in incoming {
        if out.len() >= MAX_PRESETS {
            break;
        }
        let taken: Vec<String> = starters.iter().cloned().chain(out.iter().map(|p| name_of(p).to_string())).collect();
        let pixel = it.get("pixel").filter(|v| !v.is_null());
        let mut p = json!({"id": new_id(), "name": unique_name(name_of(it), &taken), "tool": if pixel.is_some() { "pixel" } else { "brush" }, "brush": it.get("brush").cloned().unwrap_or(Value::Null)});
        if let Some(px) = pixel {
            p["pixel"] = px.clone();
        }
        if let Some(pair) = it.get("pair").filter(|v| !v.is_null()) {
            p["pair"] = pair.clone();
        }
        set_group(&mut p, it.get("group").and_then(Value::as_str));
        out.push(p);
        added += 1;
    }
    (out, added)
}

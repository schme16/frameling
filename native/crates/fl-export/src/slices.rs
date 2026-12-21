//! What the sprite sheet export writes for pixel art slices (`src/export/slices.ts`, and `slicesForExport` from
//! `src/pixel/slices/model.ts`): regions, 9-patch borders and pivots in the shapes each engine reads. Pure text and numbers,
//! held to today's (`test/native/export.gen.test.ts`).
//!
//! Slices are measured on whole frames of the export, so the sheet picture must hold those frames whole (the export keeps the
//! first frame, and every frame where a moving slice has a key, untrimmed when there are slices). `at` is where an exported
//! frame sits on the sheet.

use crate::pack::At;
use fl_format::load::js::n as jn;
use fl_geom::js::num_to_string as num;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct R4 {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct P2 {
    pub x: f64,
    pub y: f64,
}

/// One place a slice has (a slice that stays put has one, at frame 0).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Key {
    #[serde(default)]
    pub frame: f64,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<R4>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot: Option<P2>,
}

/// A slice in pixels of the exported picture.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSlice {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<R4>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot: Option<P2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<Key>>,
    /// The layer it sits on, for naming a clash.
    #[serde(default)]
    pub layer_name: String,
    /// The exported frame its first key is measured on: 0, except on packed artboards, where each artboard's frames start further on.
    #[serde(skip)]
    pub home: usize,
    /// The exported frames it belongs to (None: all of them). On packed artboards, its own artboard's.
    #[serde(skip)]
    pub span: Option<(usize, usize)>,
}

/// Where an exported frame sits on the sheet.
pub type AtFn<'a> = &'a dyn Fn(usize) -> At;

fn round4(n: f64) -> f64 {
    (n * 10000.0 + 0.5).floor() / 10000.0
}

fn clean0(n: f64) -> f64 {
    if n == 0.0 { 0.0 } else { n }
}

/// A key with the slice's own place, for a slice with no keys.
fn own_key(s: &ExportSlice) -> Key {
    Key { frame: 0.0, x: s.x, y: s.y, w: s.w, h: s.h, center: s.center, pivot: s.pivot }
}

/// The places a slice has, one per key.
pub fn slice_keys(s: &ExportSlice) -> Vec<Key> {
    match &s.keys {
        Some(k) if !k.is_empty() => k.clone(),
        _ => vec![own_key(s)],
    }
}

/// True when every frame of an animation belongs to the slice, so the slice gets a track for it.
pub fn belongs(s: &ExportSlice, frames: &[usize]) -> bool {
    s.span.is_none_or(|(a, b)| frames.iter().all(|f| (a..=b).contains(f)))
}

/// Moves a slice of one artboard onto packed artboards: its keys counted from `first`, the artboard's first frame on the sheet,
/// `count` frames long, and its name after the artboard's.
pub fn onto_artboard(s: &ExportSlice, board: &str, first: usize, count: usize) -> ExportSlice {
    let keys: Vec<Key> = slice_keys(s).into_iter().map(|k| Key { frame: k.frame + first as f64, ..k }).collect();
    ExportSlice { name: format!("{board} {}", s.name), keys: Some(keys), home: first, span: Some((first, first + count.max(1) - 1)), ..s.clone() }
}

/// True for a slice that goes somewhere else on a later frame.
pub fn moves(s: &ExportSlice) -> bool {
    s.keys.as_ref().is_some_and(|k| k.len() > 1)
}

fn place_at(at: AtFn, frame: usize) -> At {
    at(frame)
}

/// Names each slice can be given in an engine: no clash with `taken` (the frame names), and the same name twice gets a number.
pub fn slice_names(slices: &[ExportSlice], taken: &[String], clean: &dyn Fn(&str) -> String) -> Vec<String> {
    let mut used: HashSet<String> = taken.iter().cloned().collect();
    slices
        .iter()
        .map(|s| {
            let c = clean(&s.name);
            let base = if c.is_empty() { "slice".to_string() } else { c };
            let mut n = base.clone();
            let mut k = 2;
            while used.contains(&n) {
                n = format!("{base}_{k}");
                k += 1;
            }
            used.insert(n.clone());
            n
        })
        .collect()
}

/// A name for each key of each slice: the first key keeps the slice's name, the later ones are `Name_f4` (the frame the key
/// starts on, counted from 1 like the timeline).
pub fn slice_key_names(slices: &[ExportSlice], names: &[String], taken: &[String]) -> Vec<Vec<String>> {
    let mut used: HashSet<String> = taken.iter().cloned().collect();
    used.extend(names.iter().cloned());
    slices
        .iter()
        .enumerate()
        .map(|(i, s)| {
            slice_keys(s)
                .iter()
                .enumerate()
                .map(|(j, k)| {
                    if j == 0 {
                        return names[i].clone();
                    }
                    let base = format!("{}_f{}", names[i], num(k.frame - s.home as f64 + 1.0));
                    let mut n = base.clone();
                    let mut m = 2;
                    while used.contains(&n) {
                        n = format!("{base}_{m}");
                        m += 1;
                    }
                    used.insert(n.clone());
                    n
                })
                .collect()
        })
        .collect()
}

/// Which key is in force on each of `count` exported frames (an index into `slice_keys`).
pub fn key_index_per_frame(s: &ExportSlice, count: usize) -> Vec<usize> {
    let keys = slice_keys(s);
    let mut out = Vec::with_capacity(count);
    let mut j = 0;
    for f in 0..count {
        while j + 1 < keys.len() && keys[j + 1].frame <= f as f64 {
            j += 1;
        }
        out.push(j);
    }
    out
}

/// The four borders of a 9-patch, in pixels in from each side.
pub fn nine_borders(k: &Key) -> Option<[f64; 4]> {
    k.center.map(|c| [c.x - k.x, c.y - k.y, k.x + k.w - (c.x + c.w), k.y + k.h - (c.y + c.h)])
}

fn borders_json(b: [f64; 4]) -> Value {
    json!({"left": jn(b[0]), "top": jn(b[1]), "right": jn(b[2]), "bottom": jn(b[3])})
}

fn hex_color(s: &ExportSlice) -> String {
    let ok = |c: &str| {
        let b = c.as_bytes();
        b.len() >= 7 && b[0] == b'#' && b[1..7].iter().all(|x| x.is_ascii_hexdigit())
    };
    match &s.color {
        Some(c) if ok(c) => format!("{}ff", &c[..7]),
        _ => "#0000ffff".to_string(),
    }
}

/// Aseprite's own shape (`meta.slices`): the middle and the pivot measured from the slice's corner, one key per change.
pub fn slice_meta(slices: &[ExportSlice], names: &[String]) -> Value {
    Value::Array(
        slices
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let keys: Vec<Value> = slice_keys(s)
                    .iter()
                    .map(|k| {
                        let mut m = Map::new();
                        m.insert("frame".into(), jn(k.frame));
                        m.insert("bounds".into(), json!({"x": jn(k.x), "y": jn(k.y), "w": jn(k.w), "h": jn(k.h)}));
                        if let Some(c) = k.center {
                            m.insert("center".into(), json!({"x": jn(c.x - k.x), "y": jn(c.y - k.y), "w": jn(c.w), "h": jn(c.h)}));
                        }
                        if let Some(p) = k.pivot {
                            m.insert("pivot".into(), json!({"x": jn(p.x - k.x), "y": jn(p.y - k.y)}));
                        }
                        Value::Object(m)
                    })
                    .collect();
                json!({"name": names[i], "color": hex_color(s), "keys": keys})
            })
            .collect(),
    )
}

/// Atlas frames for slices (the shape Phaser and PixiJS read): the region on the sheet, with a pivot (Phaser) or anchor (Pixi).
/// A slice that moves has one more frame for each later key, named by `key_names`, cut from the sheet frame the key starts on.
pub fn slice_frames(slices: &[ExportSlice], names: &[String], at: AtFn, key: &str, key_names: &[Vec<String>]) -> Map<String, Value> {
    let mut out = Map::new();
    for (i, s) in slices.iter().enumerate() {
        for (j, k) in slice_keys(s).iter().enumerate() {
            let p = place_at(at, if j == 0 { s.home } else { k.frame as usize });
            let mut m = Map::new();
            m.insert("frame".into(), json!({"x": jn(p.x as f64 + k.x), "y": jn(p.y as f64 + k.y), "w": jn(k.w), "h": jn(k.h)}));
            m.insert("rotated".into(), json!(false));
            m.insert("trimmed".into(), json!(false));
            m.insert("spriteSourceSize".into(), json!({"x": 0, "y": 0, "w": jn(k.w), "h": jn(k.h)}));
            m.insert("sourceSize".into(), json!({"w": jn(k.w), "h": jn(k.h)}));
            if let Some(pv) = k.pivot {
                m.insert(key.into(), json!({"x": jn(round4((pv.x - k.x) / k.w)), "y": jn(round4((pv.y - k.y) / k.h))}));
            }
            if let Some(b) = nine_borders(k) {
                m.insert("frameling".into(), json!({"nineSlice": borders_json(b)}));
            }
            let name = if j == 0 { names[i].clone() } else { key_names.get(i).and_then(|v| v.get(j)).cloned().unwrap_or_else(|| format!("{}_f{}", names[i], num(k.frame + 1.0))) };
            out.insert(name, Value::Object(m));
        }
    }
    out
}

/// For a slice that moves: the name of its sprite on each step of an animation. `frames` are the exported frames in the order
/// the animation plays them; missing, every exported frame in order. Empty for a slice that stays put.
pub fn slice_track(s: &ExportSlice, key_names: &[String], count: usize, frames: Option<&[usize]>) -> Vec<String> {
    if !moves(s) {
        return Vec::new();
    }
    let idx = key_index_per_frame(s, count);
    let all: Vec<usize>;
    let order: &[usize] = match frames {
        Some(f) => f,
        None => {
            all = (0..idx.len()).collect();
            &all
        }
    };
    order.iter().map(|f| key_names[idx[(*f).min(count.saturating_sub(1))]].clone()).collect()
}

/// The same motion as runs, for players that hold a frame by time (Unity): each sprite and how many steps it stays.
pub fn slice_runs(s: &ExportSlice, key_names: &[String], count: usize, frames: Option<&[usize]>) -> (Vec<String>, Vec<usize>) {
    let mut names: Vec<String> = Vec::new();
    let mut holds: Vec<usize> = Vec::new();
    for n in slice_track(s, key_names, count, frames) {
        if names.last() == Some(&n) {
            *holds.last_mut().unwrap() += 1;
        } else {
            names.push(n);
            holds.push(1);
        }
    }
    (names, holds)
}

/// A name for the animation that plays a slice along a clip: `slice_hand_run`.
pub fn slice_animation_name(slice: &str, clip: &str) -> String {
    format!("slice_{slice}_{clip}")
}

/// Unity: sprites counted from the sheet's bottom, a normalised pivot, and the border as left, bottom, right, top.
pub fn unity_slices(slices: &[ExportSlice], names: &[String], at: AtFn, sheet_height: f64, key_names: &[Vec<String>]) -> Vec<Value> {
    let mut out = Vec::new();
    for (i, s) in slices.iter().enumerate() {
        for (j, k) in slice_keys(s).iter().enumerate() {
            let p = place_at(at, if j == 0 { s.home } else { k.frame as usize });
            let mut m = Map::new();
            let name = if j == 0 { names[i].clone() } else { key_names.get(i).and_then(|v| v.get(j)).cloned().unwrap_or_else(|| format!("{}_f{}", names[i], num(k.frame + 1.0))) };
            m.insert("name".into(), json!(name));
            m.insert("x".into(), jn(p.x as f64 + k.x));
            m.insert("y".into(), jn(sheet_height - (p.y as f64 + k.y) - k.h));
            m.insert("w".into(), jn(k.w));
            m.insert("h".into(), jn(k.h));
            // Unity's pivot starts at the bottom left. A slice with no pivot of its own sits on its middle.
            m.insert("pivotX".into(), jn(round4(k.pivot.map_or(0.5, |pv| (pv.x - k.x) / k.w))));
            m.insert("pivotY".into(), jn(round4(k.pivot.map_or(0.5, |pv| 1.0 - (pv.y - k.y) / k.h))));
            if let Some(b) = nine_borders(k) {
                m.insert("borderL".into(), jn(b[0]));
                m.insert("borderB".into(), jn(b[3]));
                m.insert("borderR".into(), jn(b[2]));
                m.insert("borderT".into(), jn(b[1]));
            }
            out.push(Value::Object(m));
        }
    }
    out
}

fn gd(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn gd_node(s: &str) -> String {
    s.chars().map(|c| if matches!(c, '.' | ':' | '@' | '/' | '"' | '%') { '_' } else { c }).collect()
}

fn gd_num(n: f64) -> String {
    if n == n.trunc() { num(clean0(n)) } else { num(round4(n)) }
}

fn gd_float(n: f64) -> String {
    if n == n.trunc() { format!("{:.1}", clean0(n)) } else { num(round4(n)) }
}

/// The motion of the slices that move, for the Godot scene: how fast the exported frames play, and how many there are.
pub struct SliceTrack {
    pub fps: f64,
    pub frames: usize,
    /// One animation per clip: the exported frames in the order the clip plays them, and whether it loops.
    pub clips: Vec<(String, Vec<usize>, bool)>,
}

fn sec(frame: usize, fps: f64) -> String {
    num(((frame as f64 / fps.max(1.0)) * 1e6 + 0.5).floor() / 1e6)
}

/// A name an AnimationPlayer accepts (no / : , [ ]), and unique among `used`.
fn gd_anim_name(name: &str, used: &mut HashSet<String>) -> String {
    let t: String = name.chars().map(|c| if matches!(c, '/' | ':' | ',' | '[' | ']') { '_' } else { c }).collect();
    let t = t.trim().to_string();
    let base = if t.is_empty() { "clip".to_string() } else { t };
    let mut n = base.clone();
    let mut k = 2;
    while used.contains(&n) {
        n = format!("{base}_{k}");
        k += 1;
    }
    used.insert(n.clone());
    n
}

/// One value track of an Animation resource: a property changing at the times of the keys, with no blending between them.
fn gd_track(n: usize, path: &str, times: &[String], values: &[String]) -> Vec<String> {
    vec![
        format!("tracks/{n}/type = \"value\""),
        format!("tracks/{n}/imported = false"),
        format!("tracks/{n}/enabled = true"),
        format!("tracks/{n}/path = NodePath({})", gd(path)),
        format!("tracks/{n}/interp = 1"),
        format!("tracks/{n}/loop_wrap = true"),
        format!("tracks/{n}/keys = {{"),
        format!("\"times\": PackedFloat32Array({}),", times.join(", ")),
        format!("\"transitions\": PackedFloat32Array({}),", times.iter().map(|_| "1").collect::<Vec<_>>().join(", ")),
        "\"update\": 1,".to_string(),
        format!("\"values\": [{}]", values.join(", ")),
        "}".to_string(),
    ]
}

struct Prop {
    path: String,
    values: Vec<String>,
}

/// A Godot scene with one node per slice: a NinePatchRect (borders set) for a 9-patch, and a Sprite2D showing an AtlasTexture of the
/// region for any other, positioned so the node's origin is the slice's pivot (its top left when there is none). A slice that moves
/// between frames gets an AnimationPlayer ("SlicePlayer") with one animation per clip.
pub fn godot_slices_scene(texture_path: &str, slices: &[ExportSlice], names: &[String], at: AtFn, pixel_art: bool, track: Option<&SliceTrack>) -> String {
    let nine = |s: &ExportSlice| s.center.is_some() || slice_keys(s).iter().any(|k| k.center.is_some());
    let plain: Vec<usize> = (0..slices.len()).filter(|&i| !nine(&slices[i]) && !moves(&slices[i])).collect();
    let moving: Vec<usize> = (0..slices.len()).filter(|&i| moves(&slices[i])).collect();
    let fps = track.map_or(12.0, |t| t.fps);
    let last_frame = slices.iter().flat_map(|s| slice_keys(s).into_iter().map(|k| k.frame)).fold(0.0f64, f64::max) as usize;
    let count = track.map_or(0, |t| t.frames).max(last_frame + 1);
    let clips: Vec<(String, Vec<usize>, bool)> = match track {
        Some(t) if !t.clips.is_empty() => t.clips.clone(),
        _ => vec![("slices".to_string(), (0..count).collect(), true)],
    };
    let mut body: Vec<String> = Vec::new();
    let mut subs: Vec<String> = Vec::new();
    for (k, &i) in plain.iter().enumerate() {
        let s = &slices[i];
        let first = place_at(at, s.home);
        subs.push(format!("[sub_resource type=\"AtlasTexture\" id=\"Atlas_{}\"]", k + 1));
        subs.push("atlas = ExtResource(\"1_sheet\")".into());
        subs.push(format!("region = Rect2({}, {}, {}, {})", num(first.x as f64 + s.x), num(first.y as f64 + s.y), num(s.w), num(s.h)));
        subs.push(String::new());
    }
    body.push("[node name=\"Slices\" type=\"Node2D\"]".into());
    if pixel_art {
        body.push("texture_filter = 1".into());
    }
    body.push(String::new());
    let mut k = 0;
    let mut props: Vec<Prop> = Vec::new();
    let add_prop = |props: &mut Vec<Prop>, path: String, values: Vec<String>| {
        // A property that is the same on every key needs no track.
        if values.iter().all(|v| *v == values[0]) {
            return;
        }
        props.push(Prop { path, values });
    };
    for (i, s) in slices.iter().enumerate() {
        let node = gd_node(&names[i]);
        let ks = slice_keys(s);
        let region_of = |key: &Key| -> String {
            let p = place_at(at, key.frame as usize);
            format!("Rect2({}, {}, {}, {})", num(p.x as f64 + key.x), num(p.y as f64 + key.y), num(key.w), num(key.h))
        };
        if nine(s) {
            // Any key with a middle makes it a NinePatchRect; the others have borders of 0, said outright.
            let bord = |key: &Key| nine_borders(key).unwrap_or([0.0; 4]);
            let off = |key: &Key| (key.pivot.map_or(0.0, |p| -(p.x - key.x)), key.pivot.map_or(0.0, |p| -(p.y - key.y)));
            let k0 = &ks[0];
            let first = place_at(at, s.home);
            let b = bord(k0);
            let o = off(k0);
            body.push(format!("[node name={} type=\"NinePatchRect\" parent=\".\"]", gd(&node)));
            body.push(format!("offset_left = {}", num(clean0(o.0))));
            body.push(format!("offset_top = {}", num(clean0(o.1))));
            body.push(format!("offset_right = {}", num(clean0(o.0 + k0.w))));
            body.push(format!("offset_bottom = {}", num(clean0(o.1 + k0.h))));
            body.push("texture = ExtResource(\"1_sheet\")".into());
            body.push(format!("region_rect = Rect2({}, {}, {}, {})", num(first.x as f64 + k0.x), num(first.y as f64 + k0.y), num(k0.w), num(k0.h)));
            body.push(format!("patch_margin_left = {}", num(b[0])));
            body.push(format!("patch_margin_top = {}", num(b[1])));
            body.push(format!("patch_margin_right = {}", num(b[2])));
            body.push(format!("patch_margin_bottom = {}", num(b[3])));
            body.push(String::new());
            if moves(s) {
                add_prop(&mut props, format!("{node}:region_rect"), ks.iter().map(&region_of).collect());
                add_prop(&mut props, format!("{node}:offset_left"), ks.iter().map(|key| gd_float(off(key).0)).collect());
                add_prop(&mut props, format!("{node}:offset_top"), ks.iter().map(|key| gd_float(off(key).1)).collect());
                add_prop(&mut props, format!("{node}:offset_right"), ks.iter().map(|key| gd_float(off(key).0 + key.w)).collect());
                add_prop(&mut props, format!("{node}:offset_bottom"), ks.iter().map(|key| gd_float(off(key).1 + key.h)).collect());
                add_prop(&mut props, format!("{node}:patch_margin_left"), ks.iter().map(|key| num(bord(key)[0])).collect());
                add_prop(&mut props, format!("{node}:patch_margin_top"), ks.iter().map(|key| num(bord(key)[1])).collect());
                add_prop(&mut props, format!("{node}:patch_margin_right"), ks.iter().map(|key| num(bord(key)[2])).collect());
                add_prop(&mut props, format!("{node}:patch_margin_bottom"), ks.iter().map(|key| num(bord(key)[3])).collect());
            }
        } else if moves(s) {
            // The sheet itself with a region, so the region can change from key to key.
            let off = |key: &Key| format!("Vector2({}, {})", gd_float(key.pivot.map_or(0.0, |p| -(p.x - key.x))), gd_float(key.pivot.map_or(0.0, |p| -(p.y - key.y))));
            body.push(format!("[node name={} type=\"Sprite2D\" parent=\".\"]", gd(&node)));
            body.push("texture = ExtResource(\"1_sheet\")".into());
            body.push("centered = false".into());
            body.push("region_enabled = true".into());
            body.push(format!("region_rect = {}", region_of(&ks[0])));
            if ks[0].pivot.is_some() {
                body.push(format!("offset = {}", off(&ks[0])));
            }
            body.push(String::new());
            add_prop(&mut props, format!("{node}:region_rect"), ks.iter().map(&region_of).collect());
            add_prop(&mut props, format!("{node}:offset"), ks.iter().map(&off).collect());
        } else {
            k += 1;
            body.push(format!("[node name={} type=\"Sprite2D\" parent=\".\"]", gd(&node)));
            body.push(format!("texture = SubResource(\"Atlas_{k}\")"));
            body.push("centered = false".into());
            if let Some(p) = s.pivot {
                body.push(format!("offset = Vector2({}, {})", gd_num(-(p.x - s.x)), gd_num(-(p.y - s.y))));
            }
            body.push(String::new());
        }
    }
    let mut steps = 2 + plain.len();
    if !moving.is_empty() {
        // One animation per clip on one player. Every property that changes gets a track in each, set from the first step, so
        // switching clips never leaves a slice where the last clip put it.
        let key_at: Vec<(String, Vec<usize>)> = moving.iter().map(|&i| (names[i].clone(), key_index_per_frame(&slices[i], count))).collect();
        let mut used: HashSet<String> = HashSet::new();
        let mut lib: Vec<String> = Vec::new();
        let mut anim_names: Vec<String> = Vec::new();
        for (n, (cname, cframes, cloop)) in clips.iter().enumerate() {
            let name = gd_anim_name(cname, &mut used);
            let mut tracks: Vec<String> = Vec::new();
            let mut n_tracks = 0;
            for p in &props {
                let owner = key_at.iter().find(|(nm, _)| p.path.starts_with(&format!("{}:", gd_node(nm)))).expect("a track belongs to a moving slice");
                // The key in force on each step of the clip, kept only where it changes.
                let mut times: Vec<String> = Vec::new();
                let mut values: Vec<String> = Vec::new();
                let mut prev: i64 = -1;
                for (step, f) in cframes.iter().enumerate() {
                    let j = owner.1[(*f).min(count - 1)] as i64;
                    if j == prev {
                        continue;
                    }
                    prev = j;
                    times.push(sec(step, fps));
                    values.push(p.values[j as usize].clone());
                }
                tracks.extend(gd_track(n_tracks, &p.path, &times, &values));
                n_tracks += 1;
            }
            let length = sec(cframes.len().max(1), fps);
            subs.push(format!("[sub_resource type=\"Animation\" id=\"Animation_{}\"]", n + 1));
            subs.push(format!("resource_name = {}", gd(&name)));
            subs.push(format!("length = {length}"));
            subs.push(format!("loop_mode = {}", if *cloop { 1 } else { 0 }));
            subs.push(format!("step = {}", sec(1, fps)));
            subs.extend(tracks);
            subs.push(String::new());
            lib.push(format!("&{}: SubResource(\"Animation_{}\")", gd(&name), n + 1));
            anim_names.push(name);
        }
        subs.push("[sub_resource type=\"AnimationLibrary\" id=\"AnimationLibrary_slices\"]".into());
        subs.push("_data = {".into());
        subs.push(lib.join(",\n"));
        subs.push("}".into());
        subs.push(String::new());
        body.push("[node name=\"SlicePlayer\" type=\"AnimationPlayer\" parent=\".\"]".into());
        body.push("libraries = {".into());
        body.push("&\"\": SubResource(\"AnimationLibrary_slices\")".into());
        body.push("}".into());
        body.push(format!("autoplay = {}", gd(&anim_names[0])));
        body.push(String::new());
        steps += 1 + clips.len();
    }
    let mut out: Vec<String> = vec![format!("[gd_scene load_steps={steps} format=3]"), String::new(), format!("[ext_resource type=\"Texture2D\" path={} id=\"1_sheet\"]", gd(texture_path)), String::new()];
    out.extend(subs);
    out.extend(body);
    out.join("\n")
}

/// The file name a 9-patch picture gets for CSS: the slice name after the sheet name.
pub fn css_nine_file(base: &str, name: &str) -> String {
    let mut id = String::new();
    let mut gap = false;
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap && !id.is_empty() {
                id.push('-');
            }
            gap = false;
            id.push(c);
        } else {
            gap = true;
        }
    }
    let id = if id.is_empty() { "slice".to_string() } else { id };
    format!("{base}-{id}.png")
}

/// CSS for slices. A plain slice is a box showing its region of the sheet. A 9-patch is its own small picture (the file the caller
/// writes, named by `css_nine_file`) used as a border-image that stretches the middle and keeps the borders. CSS has no way to
/// follow a slice from frame to frame, so one that moves is written where it is on the first frame, with a comment saying so.
pub fn css_slice_rules(prefix: &str, image: &str, base: &str, slices: &[ExportSlice], names: &[String], at_frame: AtFn, pixel_art: bool, class_of: &dyn Fn(&str) -> String) -> String {
    let mut out: Vec<String> = vec![String::new(), "/* Slices */".into()];
    for (i, s) in slices.iter().enumerate() {
        let cls = format!(".{prefix}-slice-{}", class_of(&names[i]));
        let at = at_frame(s.home);
        let b = nine_borders(&own_key(s));
        if moves(s) {
            out.push(format!("/* \"{}\" moves between frames; CSS can only show where it is on the first one. */", names[i]));
        }
        if let Some(b) = b {
            let (top, right, bottom, left) = (num(b[1]), num(b[2]), num(b[3]), num(b[0]));
            let px = format!("{top}px {right}px {bottom}px {left}px");
            let file = css_nine_file(base, &names[i]);
            out.push(format!("{cls} {{"));
            out.push("  box-sizing: border-box;".into());
            out.push(format!("  width: {}px;", num(s.w)));
            out.push(format!("  height: {}px;", num(s.h)));
            out.push("  border: solid transparent;".into());
            out.push(format!("  border-width: {px};"));
            out.push(format!("  border-image: url(\"{file}\") {top} {right} {bottom} {left} fill / {px} stretch;"));
            if pixel_art {
                out.push("image-rendering: pixelated;".into());
            }
            out.push("}".into());
        } else {
            out.push(format!("{cls} {{"));
            out.push("  display: inline-block;".into());
            out.push(format!("  width: {}px;", num(s.w)));
            out.push(format!("  height: {}px;", num(s.h)));
            out.push(format!("  background: url(\"{image}\") {}px {}px no-repeat;", num(clean0(-(at.x as f64 + s.x))), num(clean0(-(at.y as f64 + s.y)))));
            if pixel_art {
                out.push("image-rendering: pixelated;".into());
            }
            out.push("}".into());
        }
    }
    out.join("\n") + "\n"
}

// ---------------------------------------------------------------- finding them on the layers

fn num_of(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64)
}

fn key_from(v: &Value, frame: f64) -> Option<Key> {
    let (x, y, w, h) = (num_of(v.get("x"))?, num_of(v.get("y"))?, num_of(v.get("w"))?, num_of(v.get("h"))?);
    let center = v.get("center").and_then(|c| Some(R4 { x: num_of(c.get("x"))?, y: num_of(c.get("y"))?, w: num_of(c.get("w"))?, h: num_of(c.get("h"))? }));
    let pivot = v.get("pivot").and_then(|c| Some(P2 { x: num_of(c.get("x"))?, y: num_of(c.get("y"))? }));
    Some(Key { frame, x, y, w, h, center, pivot })
}

/// The key in force at a frame: the last one at or before it, or the first when the frame is before them all.
fn key_at(keys: &[Key], frame: f64) -> Key {
    let mut k = keys[0].clone();
    for o in keys {
        if o.frame <= frame {
            k = o.clone();
        }
    }
    k
}

/// Every slice of the shown pixel layers, in pixels of the exported picture: art pixels times the layer's pixel size times the
/// export scale. A name two layers share gets a number after it, so names stay unique. With the frames exported (`range`,
/// timeline frames), a slice that changes between frames is measured on the first exported frame and keeps its later keys,
/// counted from that frame. `layers` are the document's layers as written in the file.
pub fn slices_for_export(layers: &[Value], scale: f64, range: Option<(usize, usize)>) -> Vec<ExportSlice> {
    let mut out: Vec<ExportSlice> = Vec::new();
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for l in layers {
        let is_pixel = l.get("kind").and_then(Value::as_str) == Some("pixel");
        let hidden = l.get("visible").and_then(Value::as_bool) == Some(false);
        let reference = l.get("reference").and_then(Value::as_bool) == Some(true);
        let Some(list) = l.get("slices").and_then(Value::as_array).filter(|a| !a.is_empty()) else { continue };
        if !is_pixel || hidden || reference {
            continue;
        }
        let k = num_of(l.get("pixelSize")).unwrap_or(1.0) * scale;
        let r = |n: f64| (n * k + 0.5).floor();
        let place = |g: &Key| Key {
            frame: g.frame,
            x: r(g.x),
            y: r(g.y),
            w: r(g.w).max(1.0),
            h: r(g.h).max(1.0),
            center: g.center.map(|c| R4 { x: r(c.x), y: r(c.y), w: r(c.w).max(1.0), h: r(c.h).max(1.0) }),
            pivot: g.pivot.map(|p| P2 { x: r(p.x), y: r(p.y) }),
        };
        let layer_name = l.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        for s in list {
            let Some(base) = key_from(s, 0.0) else { continue };
            let mut name = s.get("name").and_then(Value::as_str).unwrap_or("").to_string();
            let n = seen.entry(name.to_lowercase()).or_insert(0);
            *n += 1;
            if *n > 1 {
                name = format!("{name} {n}");
            }
            let own: Vec<Key> = s.get("keys").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| key_from(v, num_of(v.get("frame")).unwrap_or(0.0))).collect()).unwrap_or_default();
            let keys: Vec<Key> = match range {
                Some((start, end)) if !own.is_empty() => {
                    let mut v = vec![Key { frame: 0.0, ..key_at(&own, start as f64) }];
                    for k in &own {
                        if k.frame > start as f64 && k.frame <= end as f64 {
                            v.push(Key { frame: k.frame - start as f64, ..k.clone() });
                        }
                    }
                    v
                }
                _ => Vec::new(),
            };
            let first = keys.first().cloned().unwrap_or(base);
            let mut p = place(&first);
            p.frame = 0.0;
            let colour = s.get("color").and_then(Value::as_str).map(str::to_string);
            out.push(ExportSlice {
                name,
                x: p.x,
                y: p.y,
                w: p.w,
                h: p.h,
                center: p.center,
                pivot: p.pivot,
                color: colour,
                keys: if keys.len() > 1 { Some(keys.iter().map(&place).collect()) } else { None },
                layer_name: layer_name.clone(),
                home: 0,
                span: None,
            });
        }
    }
    out
}

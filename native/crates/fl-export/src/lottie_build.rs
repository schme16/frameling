//! Lottie JSON (`src/export/lottie.ts`), the second half: the layers (shapes, symbol copies as precomps, pixel layers as pictures),
//! the stage (blend modes, opacity, clipping, masks, folders, Soften and Shadow as Lottie's own effects), the camera, markers and
//! the order a clip plays in. Held to the text today's writes.
//!
//! Left for later, and said in the notes that come back: effects that Lottie has no word for baked into pictures (they need the
//! renderer's pictures, so they are left out), Shadow's room (an invisible shape that stops a player cutting the shadow off),
//! text (its own export), and layers on bones (the rig).

use crate::lottie::*;
use fl_doc::camera::{active_camera, camera_view_at, camera_view_on, clamp_zoom, depth_anchor, depth_scale, parallax_factor};
use fl_doc::folders::{folder_chain, layer_tree};
use fl_doc::jv::{self, f, f_or, list, num, s, truthy, with};
use fl_doc::pose::{cel_offset_at, pose_at};
use fl_doc::symbols::{decompose, is_instance, is_posed, layers_have_look, pair_instances, symbol_content, symbol_frame, tween_instance};
use fl_doc::pose::Kinds;
use fl_format::load::Blobs;
use fl_geom::jsmath::atan2;
use fl_geom::outline::stroke_outline;
use fl_geom::line_style::{expand_stroke, has_line_style, ExpandOptions};
use crate::trim_native::{native_trim, trim_shows, NativeOptions};
use fl_format::types::PathShape;
use fl_render::composite::{build_plan_with, PNode, PStep};
use serde_json::{json, Value};
use std::collections::HashMap;

/// How pictures made from effects are stored (`PICTURE_LOOKS`): pixels per stage pixel, the file type and the lossy quality.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PictureLook {
    #[default]
    Balanced,
    Sharp,
    Small,
}

/// One way of storing a baked picture (`BakeSpec`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BakeSpec {
    pub scale: f64,
    pub webp: bool,
    /// The lossy quality, 0 to 1.
    pub quality: f64,
}

impl PictureLook {
    pub fn spec(self) -> BakeSpec {
        match self {
            PictureLook::Sharp => BakeSpec { scale: 2.0, webp: false, quality: 1.0 },
            PictureLook::Balanced => BakeSpec { scale: 2.0, webp: true, quality: 0.9 },
            PictureLook::Small => BakeSpec { scale: 1.0, webp: true, quality: 0.8 },
        }
    }
}

/// Pixels this close (in every channel) count as the same picture, so a slow wobble reuses one image.
const NEAR: i32 = 3;

fn hash_pixels(px: &[u8]) -> u32 {
    let mut h: u32 = 2166136261;
    for b in px {
        h = (h ^ *b as u32).wrapping_mul(16777619);
    }
    h
}

fn nearly_same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (*x as i32 - *y as i32).abs() <= NEAR)
}

/// The box of pixels that show (alpha above 2 of 255: a fainter tail of a soft effect isn't worth the bytes), or None when none do.
pub fn visible_box(px: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, usize::MAX, usize::MAX);
    let mut any = false;
    for y in 0..h {
        for x in 0..w {
            if px[(y * w + x) * 4 + 3] > 2 {
                any = true;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = if x1 == usize::MAX { x } else { x1.max(x) };
                y1 = if y1 == usize::MAX { y } else { y1.max(y) };
            }
        }
    }
    any.then_some((x0, y0, x1, y1))
}

/// Hands out one image id per different picture: the same pixels (or nearly) anywhere come back as the same id (`PictureBank`).
#[derive(Default)]
pub struct PictureBank {
    exact: HashMap<String, String>,
    recent: HashMap<String, Vec<(Vec<u8>, String)>>,
}

impl PictureBank {
    /// The id for these pixels (the next one when it is new), and whether it is new (so the caller stores the picture).
    fn id_for(&mut self, w: usize, h: usize, px: &[u8], next: impl FnOnce() -> String) -> (String, bool) {
        let key = format!("{}:{w}x{h}", hash_pixels(px));
        if let Some(k) = self.exact.get(&key) {
            return (k.clone(), false);
        }
        let size = format!("{w}x{h}");
        if let Some((_, id)) = self.recent.get(&size).and_then(|l| l.iter().find(|p| nearly_same(&p.0, px))) {
            let id = id.clone();
            self.exact.insert(key, id.clone());
            return (id, false);
        }
        let id = next();
        self.exact.insert(key, id.clone());
        let list = self.recent.entry(size).or_default();
        if list.len() > 11 {
            list.remove(0);
        }
        list.push((px.to_vec(), id.clone()));
        (id, true)
    }
}

#[derive(Clone, Debug, Default)]
pub struct LottieOptions {
    /// Frames to include (inclusive).
    pub range: Option<(f64, f64)>,
    pub transparent: bool,
    pub pictures: PictureLook,
    /// Soften and Shadow as pictures (true) or Lottie's own (false, the default).
    pub soft_as_pictures: bool,
    /// For each moment, which frame of the range (counted from its first) shows.
    pub order: Option<Vec<usize>>,
}

pub struct LottieOut {
    pub data: Json,
    pub notes: Vec<String>,
}

// ---------------------------------------------------------------- the small effects model Lottie needs

const KIND_LABELS: &[(&str, &str)] = &[("blur", "Soften"), ("glow", "Glow"), ("shadow", "Shadow"), ("adjust", "Colour adjust"), ("outline", "Outline"), ("pixelate", "Pixelate"), ("grain", "Film grain"), ("wave", "Wave"), ("fringe", "Colour fringe"), ("vignette", "Dark corners"), ("motionblur", "Motion blur"), ("tooth", "Paper tooth")];

fn kind_label(k: &str) -> String {
    KIND_LABELS.iter().find(|x| x.0 == k).map(|x| x.1.to_lowercase()).unwrap_or_else(|| k.to_string())
}

fn defaults_of(kind: &str) -> Vec<(&'static str, Value)> {
    let n = |k: &'static str, v: f64| (k, num(v));
    let c = |k: &'static str, v: &str| (k, Value::String(v.to_string()));
    match kind {
        "blur" => vec![n("radius", 4.0)],
        "glow" => vec![c("color", "#ffd76a"), n("size", 12.0), n("strength", 1.0)],
        "shadow" => vec![c("color", "#000000"), n("opacity", 0.45), n("x", 6.0), n("y", 6.0), n("softness", 6.0)],
        "adjust" => vec![n("hue", 0.0), n("saturation", 100.0), n("brightness", 100.0), n("contrast", 100.0)],
        "outline" => vec![c("color", "#1d1b26"), n("width", 3.0)],
        "pixelate" => vec![n("size", 8.0)],
        "grain" => vec![n("amount", 20.0), n("size", 1.5), n("colour", 0.0), n("change", 1.0), n("seed", 0.0)],
        "wave" => vec![n("amount", 6.0), n("length", 60.0), n("phase", 0.0), n("angle", 0.0), n("ripple", 35.0)],
        "fringe" => vec![n("distance", 4.0), n("angle", 0.0)],
        "vignette" => vec![n("amount", 45.0), n("size", 65.0), n("softness", 60.0), c("color", "#000000")],
        "motionblur" => vec![n("length", 16.0), n("angle", 0.0), n("trail", 0.0)],
        _ => vec![],
    }
}

fn value_at(keys: &[Value], name: &str, frame: f64) -> Option<f64> {
    let mut prev: Option<&Value> = None;
    for k in keys {
        let vals = k.get("values");
        let Some(here) = vals.and_then(|v| v.get(name)).and_then(Value::as_f64) else { continue };
        let kf = f(k, "frame");
        if kf == frame {
            return Some(here);
        }
        if kf > frame {
            let Some(p) = prev else { return Some(here) };
            let pv = p["values"][name].as_f64().unwrap_or(f64::NAN);
            let t = (frame - f(p, "frame")) / (kf - f(p, "frame"));
            return Some(pv + (here - pv) * t);
        }
        prev = Some(k);
    }
    prev.and_then(|p| p["values"][name].as_f64())
}

/// An effect's settings at a frame.
fn values_at(e: &Value, frame: f64) -> serde_json::Map<String, Value> {
    let kind = s(e, "kind").unwrap_or("");
    let mut out = serde_json::Map::new();
    for (k, v) in defaults_of(kind) {
        out.insert(k.to_string(), v);
    }
    if let Some(vs) = e.get("values").and_then(Value::as_object) {
        for (k, v) in vs {
            out.insert(k.clone(), v.clone());
        }
    }
    let keys = list(e, "keys");
    if keys.is_empty() {
        return out;
    }
    let mut names: Vec<String> = Vec::new();
    for k in keys {
        if let Some(vs) = k.get("values").and_then(Value::as_object) {
            for n in vs.keys() {
                if !names.contains(n) {
                    names.push(n.clone());
                }
            }
        }
    }
    for n in names {
        if let Some(v) = value_at(keys, &n, frame) {
            out.insert(n, num(v));
        }
    }
    out
}

fn is_noop(kind: &str, v: &serde_json::Map<String, Value>) -> bool {
    let n = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
    match kind {
        "blur" => !(n("radius") > 0.0),
        "glow" => !(n("strength") > 0.0),
        "shadow" => !(n("opacity") > 0.0),
        "adjust" => n("hue") == 0.0 && n("saturation") == 100.0 && n("brightness") == 100.0 && n("contrast") == 100.0,
        "outline" => !(n("width") > 0.0),
        "pixelate" => !(n("size") > 1.0),
        "grain" | "wave" | "vignette" => !(n("amount") > 0.0),
        "fringe" => !(n("distance") > 0.0),
        "motionblur" => !(n("length") > 0.0),
        _ => false,
    }
}

fn effect_on(e: &Value) -> bool {
    e.get("on") != Some(&Value::Bool(false))
}

// ---------------------------------------------------------------- context

struct Ctx<'a> {
    doc: &'a Value,
    blobs: &'a Blobs,
    kinds: Kinds,
    assets: Vec<Json>,
    symbol_assets: HashMap<String, String>,
    shared: HashMap<String, String>,
    images: HashMap<String, String>,
    pad: f64,
    tints: Vec<Tint>,
    notes: Vec<String>,
    comps: usize,
    symbol_layers: Option<Vec<Value>>,
    bake_soft: bool,
    /// How the pictures made from effects are stored, and one bank for the whole file so a layer baked twice stores its pictures once.
    pictures: PictureLook,
    bank: PictureBank,
}

#[derive(Clone, Copy)]
struct Range {
    from: f64,
    to: f64,
    offset: f64,
}

impl Ctx<'_> {
    fn note(&mut self, t: String) {
        if !self.notes.contains(&t) {
            self.notes.push(t);
        }
    }
}

fn tint_key(t: &[Tint]) -> String {
    t.iter().map(|x| format!("{}:{}", x.color, num_to_js(r3(x.amount)))).collect::<Vec<_>>().join("|")
}

fn num_to_js(x: f64) -> String {
    fl_geom::js::num_to_string(x)
}

fn range_frames(a: f64, b: f64) -> Vec<f64> {
    let mut v = Vec::new();
    let mut x = a;
    while x <= b {
        v.push(x);
        x += 1.0;
    }
    v
}

fn del(v: &mut Json, key: &str) {
    if let Value::Object(m) = v {
        m.shift_remove(key);
    }
}

fn layer_ks() -> Json {
    json!({"a": stat_n(&[0.0, 0.0]), "p": stat_n(&[0.0, 0.0]), "s": stat_n(&[100.0, 100.0]), "r": stat_1(0.0), "o": stat_1(100.0)})
}

// ---------------------------------------------------------------- numbering and pictures

/// Gives layers their index (top first, the way Lottie lists them) and an optional parent.
fn numbered(bottom_first: Vec<Json>, first_ind: usize, parent: &dyn Fn(&Json) -> Option<usize>) -> Vec<Json> {
    let mut top: Vec<Json> = bottom_first.into_iter().rev().collect();
    for (k, l) in top.iter_mut().enumerate() {
        set(l, "ind", num((first_ind + k) as f64));
        if let Some(p) = parent(l) {
            set(l, "parent", num(p as f64));
        }
    }
    top
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

pub fn base64_decode(t: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for ch in t.bytes() {
        let Some(v) = B64.iter().position(|b| *b == ch) else { continue };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

fn png_data_url(w: u32, h: u32, rgba: Vec<u8>) -> String {
    let img = fl_render::golden::Image::new(w, h, rgba).expect("a picture of the size it says");
    let png = crate::pngio::encode_png(&img).unwrap_or_default();
    format!("data:image/png;base64,{}", base64_encode(&png))
}

/// Uint8ClampedArray's rounding: to nearest, ties to even.
fn clamped(v: f64) -> u8 {
    if !(v > 0.0) {
        return 0;
    }
    if v >= 255.0 {
        return 255;
    }
    let f = v.floor();
    let d = v - f;
    let r = if d < 0.5 { f } else if d > 0.5 { f + 1.0 } else if f % 2.0 == 0.0 { f } else { f + 1.0 };
    r as u8
}

/// A pixel drawing as RGBA bytes (padded with see-through pixels if the file held fewer).
fn pixel_bytes(blobs: &Blobs, d: &Value) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h) = (f_or(d, "width", 0.0), f_or(d, "height", 0.0));
    if !(w >= 1.0 && h >= 1.0) {
        return None;
    }
    let key = d.get("pixels")?.get("$blob")?.as_str()?;
    let mut v = blobs.get(key)?.clone();
    v.resize(w as usize * h as usize * 4, 0);
    Some((w as u32, h as u32, v))
}

pub(crate) struct Px {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// The pixels a pixel or tile map layer shows at a key (a tile map flattened from the stage's corner).
fn flat_pixels(ctx: &Ctx, d: &Value, frame: f64) -> Option<Px> {
    flat_pixels_in(ctx.doc, ctx.blobs, d, frame)
}

/// The same for any document and its blobs (the PDF's symbols hold tile maps too).
pub(crate) fn flat_pixels_in(doc: &Value, blobs: &Blobs, d: &Value, frame: f64) -> Option<Px> {
    match s(d, "kind") {
        Some("pixel") => {
            let (w, h, rgba) = pixel_bytes(blobs, d)?;
            Some(Px { id: s(d, "id").unwrap_or("").to_string(), x: f_or(d, "x", 0.0), y: f_or(d, "y", 0.0), w, h, rgba })
        }
        Some("tilemap") => {
            let placed = fl_render::pixels::tilemap(doc, blobs, d, frame, 1.0, &kurbo::Affine::IDENTITY, (1.0e9, 1.0e9));
            let [(bmp, t)] = placed.as_slice() else { return None };
            let c = t.as_coeffs();
            let (ox, oy) = (c[4].max(0.0) as u32, c[5].max(0.0) as u32);
            let (w, h) = (bmp.width + ox, bmp.height + oy);
            let mut rgba = vec![0u8; w as usize * h as usize * 4];
            for y in 0..bmp.height as usize {
                let from = y * bmp.width as usize * 4;
                let to = ((y + oy as usize) * w as usize + ox as usize) * 4;
                rgba[to..to + bmp.width as usize * 4].copy_from_slice(&bmp.rgba[from..from + bmp.width as usize * 4]);
            }
            Some(Px { id: format!("{}-flat", s(d, "id").unwrap_or("")), x: 0.0, y: 0.0, w, h, rgba })
        }
        _ => None,
    }
}

fn image_asset(ctx: &mut Ctx, key: &str, px: &Px, pixel_size: f64) -> String {
    let full_key = format!("{key}#{}", tint_key(&ctx.tints));
    if let Some(k) = ctx.images.get(&full_key) {
        return k.clone();
    }
    let ps = pixel_size.max(1.0) as usize;
    let (w, h) = (px.w as usize * ps, px.h as usize * ps);
    let mut big = vec![0u8; w * h * 4];
    for y in 0..h {
        let sy = y / ps;
        for x in 0..w {
            let si = (sy * px.w as usize + x / ps) * 4;
            let di = (y * w + x) * 4;
            big[di..di + 4].copy_from_slice(&px.rgba[si..si + 4]);
        }
    }
    for t in &ctx.tints {
        let (a, rgb) = tint_strength(t);
        if a <= 0.0 {
            continue;
        }
        let c = [rgb[0] * 255.0, rgb[1] * 255.0, rgb[2] * 255.0];
        for i in (0..big.len()).step_by(4) {
            for j in 0..3 {
                big[i + j] = clamped(big[i + j] as f64 * (1.0 - a) + c[j] * a);
            }
        }
    }
    let id = format!("image_{}", ctx.images.len());
    ctx.images.insert(full_key, id.clone());
    ctx.assets.push(json!({"id": id, "w": w, "h": h, "u": "", "p": png_data_url(w as u32, h as u32, big), "e": 1}));
    id
}

// ---------------------------------------------------------------- symbols and copies

fn instance_ks(insts: &[Value], times: &[f64], origin: (f64, f64), pad: f64, tween: Option<(&Value, f64, f64, &Value, &Value, &Value)>) -> Json {
    // tween: (tw, t0, t1, a, b, _)
    let mut ks = o(vec![("a", stat_n(&[r3(origin.0 + pad), r3(origin.1 + pad)]))]);
    let exact = tween.and_then(|(tw, ..)| if truthy(tw.get("path")) || truthy(tw.get("slice")) { None } else { exact_ease(tw.get("ease")) });
    if let (Some((tw, t0, t1, a, b, _)), Some(exact)) = (tween, exact.as_ref()) {
        let end = tween_instance(a, Some(b), tw, 1.0);
        let lin = with(tw, "ease", json!("linear"));
        let keyed = |get: &dyn Fn(&Value) -> Vec<f64>| {
            let mut k: Vec<Json> = exact.iter().map(|(u, e)| {
                let at = tween_instance(a, Some(b), &lin, *u);
                let mut key = o(vec![("t", num(r3(t0 + (t1 - t0) * u))), ("s", nums(&get(&at)))]);
                merge(&mut key, e.clone());
                key
            }).collect();
            k.push(o(vec![("t", num(t1)), ("s", nums(&get(&end)))]));
            json!({"a": 1, "k": k})
        };
        let tf = |sh: &Value, k: &str| f(&sh["transform"], k);
        set(&mut ks, "p", keyed(&|x| vec![r3(tf(x, "x")), r3(tf(x, "y"))]));
        set(&mut ks, "s", keyed(&|x| vec![r3(tf(x, "scaleX") * 100.0), r3(tf(x, "scaleY") * 100.0)]));
        set(&mut ks, "r", keyed(&|x| vec![r3(tf(x, "rotation"))]));
        set(&mut ks, "sk", keyed(&|x| vec![r3(-tf(x, "skew"))]));
        set(&mut ks, "sa", stat_1(0.0));
        set(&mut ks, "o", keyed(&|x| vec![r3(f(x, "opacity") * 100.0)]));
        return ks;
    }
    let tf = |sh: &Value, k: &str| f(&sh["transform"], k);
    set(&mut ks, "p", position_track(&insts.iter().map(|x| vec![r3(tf(x, "x")), r3(tf(x, "y"))]).collect::<Vec<_>>(), times, COPY_POS_TOL));
    set(&mut ks, "s", smooth_n(&insts.iter().map(|x| vec![r3(tf(x, "scaleX") * 100.0), r3(tf(x, "scaleY") * 100.0)]).collect::<Vec<_>>(), times, COPY_SCALE_TOL));
    set(&mut ks, "r", smooth_1(&insts.iter().map(|x| r3(tf(x, "rotation"))).collect::<Vec<_>>(), times, COPY_ANGLE_TOL));
    set(&mut ks, "sk", smooth_1(&insts.iter().map(|x| r3(-tf(x, "skew"))).collect::<Vec<_>>(), times, COPY_ANGLE_TOL));
    set(&mut ks, "sa", stat_1(0.0));
    set(&mut ks, "o", smooth_1(&insts.iter().map(|x| r3(f(x, "opacity") * 100.0)).collect::<Vec<_>>(), times, 0.2));
    ks
}

/// The precomp asset for a symbol (one per colour wash it's shown with), made once.
fn symbol_asset(ctx: &mut Ctx, symbol_id: &str, tints: &[Tint]) -> Option<String> {
    let map_key = format!("{symbol_id}#{}", tint_key(tints));
    if let Some(k) = ctx.symbol_assets.get(&map_key) {
        return Some(k.clone());
    }
    let doc = ctx.doc;
    let c = symbol_content(doc, symbol_id)?;
    let id = format!("symbol_{}", ctx.symbol_assets.len());
    ctx.symbol_assets.insert(map_key, id.clone());
    let slot = ctx.assets.len();
    ctx.assets.push(json!({"id": id, "nm": s(c.def, "name").unwrap_or(""), "fr": f(doc, "fps"), "layers": []}));
    let outer = std::mem::replace(&mut ctx.tints, tints.to_vec());
    let outer_layers = ctx.symbol_layers.take();
    let layers: Vec<Json> = if layers_have_look(c.layers) {
        ctx.symbol_layers = Some(c.layers.to_vec());
        let sym_doc = with(doc, "layers", Value::Array(c.layers.to_vec()));
        let tree = layer_tree(&sym_doc);
        let include = |l: &Value| truthy(l.get("visible")) && !truthy(l.get("reference")) && s(l, "kind") != Some("camera");
        let steps = build_plan_with(&tree, &include, false);
        let r = Range { from: 0.0, to: c.length - 1.0, offset: 0.0 };
        let out = level_content(ctx, &steps, r);
        ctx.symbol_layers = outer_layers;
        out
    } else {
        ctx.symbol_layers = outer_layers;
        build_layers(ctx, c.layers, 0.0, c.length - 1.0, 0.0)
    };
    ctx.tints = outer;
    let pad = ctx.pad;
    let shift = json!({"ty": 3, "ind": 1, "nm": "Offset", "ip": 0, "op": c.length, "st": 0, "sr": 1, "ks": {"a": stat_n(&[0.0, 0.0]), "p": stat_n(&[pad, pad]), "s": stat_n(&[100.0, 100.0]), "r": stat_1(0.0), "o": stat_1(100.0)}});
    let faded = fade_as_whole(ctx, layers);
    let mut all = numbered(faded, 2, &|_| Some(1));
    all.push(shift);
    set(&mut ctx.assets[slot], "layers", Value::Array(all));
    Some(id)
}

// ---------------------------------------------------------------- layers

fn build_layers(ctx: &mut Ctx, layers: &[Value], from: f64, to: f64, offset: f64) -> Vec<Json> {
    let mut out = Vec::new();
    let doc = ctx.doc;
    for layer in layers {
        let hidden_folder = layer.get("folder").and_then(Value::as_str).is_some_and(|fid| folder_chain(doc.get("folders"), Some(fid)).iter().any(|fl| !truthy(fl.get("visible"))));
        if !truthy(layer.get("visible")) || truthy(layer.get("reference")) || s(layer, "kind") == Some("camera") || truthy(layer.get("mask")) || hidden_folder {
            continue;
        }
        out.extend(layer_pieces(ctx, layer, from, to, offset, true));
    }
    out
}

fn scale_o(o_: &Json, by: f64) -> Json {
    if o_.get("a") == Some(&json!(1)) {
        let k: Vec<Json> = o_["k"].as_array().unwrap().iter().map(|key| {
            let mut key = key.clone();
            let sv: Vec<f64> = key["s"].as_array().unwrap().iter().map(|v| r3(v.as_f64().unwrap_or(0.0) * by)).collect();
            set(&mut key, "s", nums(&sv));
            key
        }).collect();
        return json!({"a": 1, "k": k});
    }
    let k = o_.get("k").and_then(Value::as_f64).unwrap_or(100.0);
    stat_1(r3(k * by))
}

fn plain_key(ctx: &Ctx, layer: &Value, cel: &Value) -> bool {
    if truthy(layer.get("bind")) || truthy(cel.get("tween")) || (s(layer, "kind").is_some() && s(layer, "kind") != Some("vector")) {
        return false;
    }
    let Some(d) = fl_format::packed::drawing(ctx.doc, s(cel, "drawingId").unwrap_or("")) else { return false };
    let d = &*d;
    if s(d, "kind") != Some("vector") || !list(d, "shapes").iter().all(|x| matches!(s(x, "type"), Some("path" | "fill" | "stroke"))) {
        return false;
    }
    match pose_at(&ctx.kinds, ctx.doc, layer, f(cel, "start"), 0) {
        Some(p) => !matches!(p, fl_format::packed::Drawing::Owned(_)),
        None => false,
    }
}

fn drawing_uses(ctx: &Ctx, layer: &Value, from: f64, to: f64) -> HashMap<String, usize> {
    let mut uses = HashMap::new();
    for cel in list(layer, "cels") {
        let (st, len) = (f(cel, "start"), f(cel, "length"));
        if st > to || st + len - 1.0 < from || !plain_key(ctx, layer, cel) {
            continue;
        }
        *uses.entry(s(cel, "drawingId").unwrap_or("").to_string()).or_insert(0) += 1;
    }
    uses
}

fn pad_wh(ctx: &Ctx) -> (f64, f64) {
    (f(ctx.doc, "width") + ctx.pad * 2.0, f(ctx.doc, "height") + ctx.pad * 2.0)
}

fn shared_drawing(ctx: &mut Ctx, layer: &Value, cel: &Value, uses: usize) -> Option<String> {
    let did = s(cel, "drawingId").unwrap_or("");
    let map_key = format!("{did}#{}", tint_key(&ctx.tints));
    if let Some(k) = ctx.shared.get(&map_key) {
        return Some(k.clone());
    }
    let d = fl_format::packed::drawing(ctx.doc, did)?;
    let d = &*d;
    if s(d, "kind") != Some("vector") {
        return None;
    }
    let start = f(cel, "start");
    let mut pieces = vector_runs(ctx, layer, cel, &[start], vec![list(d, "shapes").to_vec()], start, true);
    if pieces.is_empty() || pieces.iter().any(|l| l["ty"] != json!(4)) {
        return None;
    }
    if (uses as f64 - 1.0) * (js(&Value::Array(pieces.clone())).len() as f64 - 330.0) < 300.0 {
        return None;
    }
    let id = format!("drawing_{}", ctx.shared.len());
    ctx.shared.insert(map_key, id.clone());
    let len = f(ctx.doc, "length");
    for l in pieces.iter_mut() {
        set(l, "ip", num(0.0));
        set(l, "op", num(len + 1.0));
    }
    let pad = ctx.pad;
    let shift = json!({"ty": 3, "ind": 1, "nm": "Offset", "ip": 0, "op": len + 1.0, "st": 0, "sr": 1, "ks": {"a": stat_n(&[0.0, 0.0]), "p": stat_n(&[pad, pad]), "s": stat_n(&[100.0, 100.0]), "r": stat_1(0.0), "o": stat_1(100.0)}});
    let mut all = numbered(pieces, 2, &|_| Some(1));
    all.push(shift);
    ctx.assets.push(json!({"id": id, "nm": "Drawing", "fr": f(ctx.doc, "fps"), "layers": all}));
    Some(id)
}


// ---------------------------------------------------------------- layers on bones, and moved keys

type XY = (f64, f64);

/// Where a rest-space point goes on a bent mesh: through the triangle holding it (or the nearest one).
fn mesh_point(mesh: &Value, x: f64, y: f64) -> XY {
    let arr = |k: &str| -> Vec<f64> { list(mesh, k).iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect() };
    let (src, dst, tri) = (arr("src"), arr("dst"), arr("triangles"));
    let mut best: Option<(usize, f64, f64, f64, f64)> = None;
    let mut t = 0;
    while t + 2 < tri.len() {
        let (a, b, c) = (tri[t] as usize, tri[t + 1] as usize, tri[t + 2] as usize);
        let (ax, ay, bx, by, cx, cy) = (src[a * 2], src[a * 2 + 1], src[b * 2], src[b * 2 + 1], src[c * 2], src[c * 2 + 1]);
        let det = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
        if det == 0.0 || det.is_nan() {
            t += 3;
            continue;
        }
        let u = ((by - cy) * (x - cx) + (cx - bx) * (y - cy)) / det;
        let v = ((cy - ay) * (x - cx) + (ax - cx) * (y - cy)) / det;
        let w = 1.0 - u - v;
        let out = (-u).max(0.0) + (-v).max(0.0) + (-w).max(0.0);
        if best.is_none_or(|b| out < b.4) {
            best = Some((t, u, v, w, out));
        }
        if out == 0.0 {
            break;
        }
        t += 3;
    }
    let Some((i, u, v, w, _)) = best else { return (x, y) };
    let (a, b, c) = (tri[i] as usize, tri[i + 1] as usize, tri[i + 2] as usize);
    (u * dst[a * 2] + v * dst[b * 2] + w * dst[c * 2], u * dst[a * 2 + 1] + v * dst[b * 2 + 1] + w * dst[c * 2 + 1])
}

fn map_shape(sh: &Value, fm: &dyn Fn(XY) -> XY, alpha: f64) -> Value {
    let ty = s(sh, "type").unwrap_or("");
    if !matches!(ty, "stroke" | "fill" | "path") {
        return sh.clone();
    }
    let pt = |p: XY| fl_doc::jv::xy(p.0, p.1);
    let sub = |paths: &[Value]| -> Value {
        Value::Array(paths.iter().map(|sp| {
            let pts: Vec<Value> = list(sp, "points").iter().map(|q| {
                let mut m = pt(fm((f(q, "x"), f(q, "y"))));
                if let (Some(c1), Some(c2)) = (pt_xy(q.get("c1")), pt_xy(q.get("c2"))) {
                    set(&mut m, "c1", pt(fm(c1)));
                    set(&mut m, "c2", pt(fm(c2)));
                }
                m
            }).collect();
            json!({"closed": truthy(sp.get("closed")), "points": pts})
        }).collect())
    };
    if ty == "stroke" {
        let Some(typed) = fl_doc::shape_geom::typed_stroke(sh) else { return sh.clone() };
        let outline = stroke_outline(&typed);
        let pts: Vec<Value> = outline.iter().map(|p| pt(fm((p[0], p[1])))).collect();
        return json!({"id": sh["id"], "type": "fill", "paths": [{"closed": true, "points": pts}], "color": sh["color"], "opacity": f(sh, "opacity") * alpha});
    }
    let mut out = sh.clone();
    set(&mut out, "paths", sub(list(sh, "paths")));
    set(&mut out, "opacity", num(f(sh, "opacity") * alpha));
    out
}

fn pt_xy(p: Option<&Value>) -> Option<XY> {
    p.filter(|v| v.is_object()).map(|v| (f(v, "x"), f(v, "y")))
}

/// Posed bone groups (no symbol) turned into plain shapes in stage space.
fn flatten_bound(shapes: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for sh in shapes {
        if !(is_posed(sh) && s(sh, "symbolId").is_none_or(str::is_empty)) {
            out.push(sh.clone());
            continue;
        }
        let m: Vec<f64> = list(&sh["posed"], "matrix").iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect();
        for l in list(&sh["posed"], "layers") {
            let Some(drawing) = l.get("drawing").filter(|d| s(d, "kind") == Some("vector")) else { continue };
            let mesh = l.get("mesh").filter(|m| truthy(Some(m)));
            let fm = |p: XY| -> XY {
                let q = match mesh {
                    Some(mesh) => mesh_point(mesh, p.0, p.1),
                    None => p,
                };
                (m[0] * q.0 + m[2] * q.1 + m[4], m[1] * q.0 + m[3] * q.1 + m[5])
            };
            let alpha = f(l, "opacity") * f(sh, "opacity");
            for t in flatten_bound(list(drawing, "shapes")) {
                out.push(if is_instance(&t) { t } else { map_shape(&t, &fm, alpha) });
            }
        }
    }
    out
}

/// One layer's Lottie layers, bottom first.
fn layer_pieces(ctx: &mut Ctx, layer: &Value, from: f64, to: f64, offset: f64, with_opacity: bool) -> Vec<Json> {
    let mut out = Vec::new();
    let doc = ctx.doc;
    let op = if with_opacity { f_or(layer, "opacity", 1.0) } else { 1.0 };
    let uses = drawing_uses(ctx, layer, from, to);
    let cels = list(layer, "cels");
    let lname = s(layer, "name").unwrap_or("").to_string();
    let lid = s(layer, "id").unwrap_or("").to_string();
    let tag = |mut l: Json, start: f64| {
        set(&mut l, "nm", json!(format!("{}{}", lname, if cels.len() > 1 { format!(" (frame {})", num_to_js(start + 1.0)) } else { String::new() })));
        set(&mut l, "frameling", json!({"layer": lid}));
        if op < 1.0 {
            let o2 = scale_o(&l["ks"]["o"], op);
            set(&mut l["ks"], "o", o2);
        }
        l
    };
    for cel in cels {
        let (start, len) = (f(cel, "start"), f(cel, "length"));
        let a = from.max(start);
        let b = to.min(start + len - 1.0);
        if a > b {
            continue;
        }
        let kind = s(layer, "kind");
        if kind == Some("pixel") || kind == Some("tilemap") {
            let Some(d) = fl_format::packed::drawing(doc, s(cel, "drawingId").unwrap_or("")) else { continue };
            let d = &*d;
            let want = if kind == Some("pixel") { "pixel" } else { "tilemap" };
            if s(d, "kind") != Some(want) {
                continue;
            }
            let Some(px) = flat_pixels(ctx, d, start) else { continue };
            if px.w < 1 || px.h < 1 {
                continue;
            }
            let moving = s(d, "kind") == Some("tilemap") && list(&doc["tileset"], "tiles").iter().any(|t| list(t, "frames").len() > 1);
            let ps = f_or(layer, "pixelSize", 1.0);
            let key = format!("{}:{}{}", px.id, num_to_js(ps), if moving { format!(":f{}", num_to_js(start)) } else { String::new() });
            let id = image_asset(ctx, &key, &px, ps);
            let moved = cel_offset_at(layer, start);
            let at = [px.x * ps + moved.map_or(0.0, |m| m.x), px.y * ps + moved.map_or(0.0, |m| m.y)];
            out.push(tag(json!({"ty": 2, "refId": id, "ip": a - offset, "op": b + 1.0 - offset, "st": 0, "sr": 1, "ks": {"a": stat_n(&[0.0, 0.0]), "p": stat_n(&at), "s": stat_n(&[100.0, 100.0]), "r": stat_1(0.0), "o": stat_1(100.0)}}), start));
            continue;
        }
        let did = s(cel, "drawingId").unwrap_or("");
        let n_uses = uses.get(did).copied().unwrap_or(0);
        let shared = if n_uses > 1 { shared_drawing(ctx, layer, cel, n_uses) } else { None };
        if let Some(shared) = shared {
            let (w, h) = pad_wh(ctx);
            let pad = ctx.pad;
            out.push(tag(json!({"ty": 0, "refId": shared, "w": w, "h": h, "ip": a - offset, "op": b + 1.0 - offset, "st": a - offset, "sr": 1, "ks": {"a": stat_n(&[pad, pad]), "p": stat_n(&[0.0, 0.0]), "s": stat_n(&[100.0, 100.0]), "r": stat_1(0.0), "o": stat_1(100.0)}}), start));
            continue;
        }
        let frames = range_frames(a, b);
        let raw: Vec<Option<fl_format::packed::Drawing>> = frames.iter().map(|fr| pose_at(&ctx.kinds, doc, layer, *fr, 0)).collect();
        // A layer on a bone, or one moved by its key's offset, comes back as one posed group: its shapes are moved into place.
        let posed: Vec<Option<fl_format::packed::Drawing>> = raw.iter().zip(&frames).map(|(d, fr)| match d {
            Some(d) if (truthy(layer.get("bind")) || cel_offset_at(layer, *fr).is_some()) && s(d, "kind") == Some("vector") => Some(fl_format::packed::Drawing::Owned(with(d, "shapes", Value::Array(flatten_bound(list(d, "shapes")))))),
            other => other.clone(),
        }).collect();
        let Some(Some(first)) = posed.first() else { continue };
        if s(first, "kind") != Some("vector") {
            continue;
        }
        let shapes_of = |d: &Option<fl_format::packed::Drawing>| -> Option<Vec<Value>> { d.as_ref().filter(|d| s(d, "kind") == Some("vector")).map(|d| list(d, "shapes").to_vec()) };
        let sig = |sh: &[Value]| sh.iter().map(|x| if s(x, "type") == Some("instance") { format!("i:{}", s(x, "symbolId").unwrap_or("")) } else { "p".to_string() }).collect::<Vec<_>>().join(",");
        let s0 = sig(list(first, "shapes"));
        let uniform = posed.iter().all(|d| shapes_of(d).is_some_and(|sh| sig(&sh) == s0));
        if !uniform {
            for (k, fr) in frames.iter().enumerate() {
                let shapes = shapes_of(&posed[k]).unwrap_or_default();
                out.extend(vector_runs(ctx, layer, cel, &[*fr], vec![shapes], offset, true).into_iter().map(|l| tag(l, start)));
            }
            continue;
        }
        let still = posed.iter().all(|d| d.as_deref() == Some(&**first));
        let all_shapes: Vec<Vec<Value>> = posed.iter().map(|d| shapes_of(d).unwrap_or_default()).collect();
        out.extend(vector_runs(ctx, layer, cel, &frames, all_shapes, offset, still).into_iter().map(|l| tag(l, start)));
    }
    out
}

// ---------------------------------------------------------------- sprites: a line that only draws itself, a line with a style

mod particles;
mod text;

#[derive(Clone)]
enum Item {
    Shape(Value),
    Look(ShapeLook),
    /// A symbol used as a particle sprite, on one frame.
    Sym(SymSprite),
}

#[derive(Clone)]
struct SymSprite {
    symbol_id: String,
    m: [f64; 6],
    alpha: f64,
    /// The symbol's own frame.
    inner: f64,
}

fn expand_line(tints: &[Tint], frames: &[&Value]) -> Vec<Vec<Vec<Item>>> {
    let per: Vec<Vec<fl_geom::line_style::StrokePart>> = frames.iter().map(|sh| match serde_json::from_value::<PathShape>((*sh).clone()) {
        Ok(t) => expand_stroke(&t, ExpandOptions { split: true, ..Default::default() }),
        Err(_) => vec![],
    }).collect();
    let mut roles: Vec<String> = Vec::new();
    for parts in &per {
        for p in parts {
            if !roles.contains(&p.role) {
                roles.push(p.role.clone());
            }
        }
    }
    let order = |r: &str| if r == "fill" { 0 } else if r == "line" { 1 } else { 2 };
    roles.sort_by_key(|r| order(r));
    let mut out = Vec::new();
    for role in roles {
        let col: Vec<Option<ShapeLook>> = per.iter().map(|parts| parts.iter().find(|x| x.role == role).map(|p| look_of(&with(&serde_json::to_value(&p.shape).unwrap_or(Value::Null), "type", json!("path")), tints, false))).collect();
        let Some(first_shown) = col.iter().position(|x| x.is_some()) else { continue };
        let mut last = col[first_shown].clone().unwrap();
        let mut filled = Vec::new();
        for (i, x) in col.iter().enumerate() {
            let hide = |l: &ShapeLook| {
                let mut l = l.clone();
                if let Some(fl) = l.fill.as_mut() {
                    fl.o = 0.0;
                }
                if let Some(st) = l.stroke.as_mut() {
                    st.o = 0.0;
                }
                l
            };
            match x {
                Some(l) => {
                    last = l.clone();
                    filled.push(vec![Item::Look(l.clone())]);
                }
                None => filled.push(vec![Item::Look(hide(&if i < first_shown { col[first_shown].clone().unwrap() } else { last.clone() }))]),
            }
        }
        out.push(filled);
    }
    out
}

/// The same number of items on every frame: a trimmed line stays one line, a styled line is a few plain shapes.
fn expand_sprites(ctx: &mut Ctx, shapes: &[Vec<Value>]) -> Vec<Vec<Item>> {
    let n = shapes[0].len();
    let frames = shapes.len();
    let mut cols: Vec<Vec<Vec<Item>>> = Vec::new();
    for k in 0..n {
        let col: Vec<&Value> = shapes.iter().map(|l| &l[k]).collect();
        let ty = s(col[0], "type").unwrap_or("");
        if ty == "particles" {
            cols.push(particles::particles_to_lottie(&ctx.tints, &col));
            continue;
        }
        if ty == "text" {
            cols.push(text::text_to_lottie(&ctx.tints, &col));
            continue;
        }
        if !matches!(ty, "stroke" | "fill" | "path" | "instance") {
            ctx.note(format!("{} shapes were left out of the Lottie file for now.", ty));
        }
        if let Some(run) = native_trim(&col, NativeOptions { dash: true, no_fill: true, no_open_slide: true }) {
            let base = look_of(&run.base, &ctx.tints, false);
            let p0 = &list(&run.base, "paths")[0];
            let closed = truthy(p0.get("closed")) && list(p0, "points").len() > 2;
            cols.push(run.trims.iter().map(|t| {
                let shows = trim_shows(t.as_ref(), closed);
                let lo = t.as_ref().map_or(0.0, |t| t.start.min(t.end));
                let hi = t.as_ref().map_or(100.0, |t| t.start.max(t.end));
                let mut look = base.clone();
                look.trim = Some((r3(lo), r3(hi), r3(t.as_ref().map_or(0.0, |t| t.offset) * 3.6)));
                if !shows && base.stroke.is_some() {
                    if let Some(st) = look.stroke.as_mut() {
                        st.o = 0.0;
                    }
                }
                vec![Item::Look(look)]
            }).collect());
            continue;
        }
        if col.iter().any(|sh| s(sh, "type") == Some("path") && serde_json::from_value::<PathShape>((*sh).clone()).is_ok_and(|t| has_line_style(t.stroke.as_ref()))) {
            cols.extend(expand_line(&ctx.tints, &col));
            continue;
        }
        cols.push(col.iter().map(|sh| vec![Item::Shape((*sh).clone())]).collect());
    }
    (0..frames).map(|f| cols.iter().flat_map(|c| c[f].clone()).collect()).collect()
}

// ---------------------------------------------------------------- vector runs

fn precomp_layer(ctx: &Ctx, rf: &str, tm: Json, ks: Json, from: f64, until: f64) -> Json {
    let (w, h) = pad_wh(ctx);
    json!({"ty": 0, "refId": rf, "w": w, "h": h, "ip": from, "op": until, "st": 0, "sr": 1, "tm": tm, "ks": ks})
}

/// A key's shapes over its frames: runs of plain shapes become shape layers, symbol copies become precomp layers.
fn vector_runs(ctx: &mut Ctx, layer: &Value, cel: &Value, frames: &[f64], raw_shapes: Vec<Vec<Value>>, offset: f64, still: bool) -> Vec<Json> {
    let doc = ctx.doc;
    let times: Vec<f64> = frames.iter().map(|f| f - offset).collect();
    let ip = frames[0] - offset;
    let op_end = frames[frames.len() - 1] + 1.0 - offset;
    let mut out: Vec<Json> = Vec::new();
    let items = expand_sprites(ctx, &raw_shapes);
    let n = items[0].len();
    let mut run: Vec<usize> = Vec::new();
    let flush = |ctx: &Ctx, run: &mut Vec<usize>, out: &mut Vec<Json>| {
        if run.is_empty() {
            return;
        }
        let mut groups: Vec<Json> = run.iter().filter_map(|k| {
            let looks: Vec<ShapeLook> = items.iter().map(|list| match &list[*k] {
                Item::Look(l) => l.clone(),
                Item::Shape(sh) => look_of(sh, &ctx.tints, still),
                Item::Sym(_) => ShapeLook::default(),
            }).collect();
            shape_group(&looks, &times, &format!("Shape {}", k + 1))
        }).collect();
        groups.reverse();
        if !groups.is_empty() {
            out.push(json!({"ty": 4, "ip": ip, "op": op_end, "st": 0, "sr": 1, "ks": layer_ks(), "shapes": groups}));
        }
        run.clear();
    };
    let tw = cel.get("tween").filter(|t| truthy(Some(t)));
    let classic = tw.is_some_and(|t| !truthy(t.get("kind")) || s(t, "kind") == Some("classic"));
    let next_cel = if classic { list(layer, "cels").iter().find(|c| f(c, "start") == f(cel, "start") + f(cel, "length")) } else { None };
    let from_d = fl_format::packed::drawing(doc, s(cel, "drawingId").unwrap_or(""));
    let to_d = next_cel.and_then(|c| fl_format::packed::drawing(doc, s(c, "drawingId").unwrap_or("")));
    let from_inst: Vec<&Value> = from_d.as_deref().filter(|d| s(d, "kind") == Some("vector")).map(|d| list(d, "shapes").iter().filter(|x| is_instance(x)).collect()).unwrap_or_default();
    let to_inst: Vec<&Value> = to_d.as_deref().filter(|d| s(d, "kind") == Some("vector")).map(|d| list(d, "shapes").iter().filter(|x| is_instance(x)).collect()).unwrap_or_default();
    let pairs: Vec<Option<usize>> = if to_d.as_deref().is_some_and(|d| s(d, "kind") == Some("vector")) { pair_instances(&from_inst, &to_inst) } else { vec![] };
    let mut inst_index = 0;
    for k in 0..n {
        if let Item::Sym(s0) = &items[0][k] {
            // A particle that is a symbol: a precomp layer of the symbol, moved, turned and faded by the particle.
            flush(ctx, &mut run, &mut out);
            let sps: Vec<&SymSprite> = items.iter().filter_map(|l| match &l[k] { Item::Sym(x) => Some(x), _ => None }).collect();
            let Some(c) = symbol_content(doc, &s0.symbol_id) else { continue };
            let tints = ctx.tints.clone();
            let Some(rf) = symbol_asset(ctx, &s0.symbol_id, &tints) else { continue };
            let origin = fl_doc::symbols::origin_of(c.def);
            let ts: Vec<Value> = sps.iter().map(|x| decompose(&x.m, origin)).collect();
            let g = |t: &Value, k: &str| f(t, k);
            let mut ks = o(vec![("a", stat_n(&[r3(origin.0 + ctx.pad), r3(origin.1 + ctx.pad)]))]);
            set(&mut ks, "p", position_track(&ts.iter().map(|t| vec![r3(g(t, "x")), r3(g(t, "y"))]).collect::<Vec<_>>(), &times, POS_TOL));
            set(&mut ks, "s", smooth_n(&ts.iter().map(|t| vec![r3(g(t, "scaleX") * 100.0), r3(g(t, "scaleY") * 100.0)]).collect::<Vec<_>>(), &times, SCALE_TOL));
            set(&mut ks, "r", smooth_1(&unwrapped(&ts.iter().map(|t| r3(g(t, "rotation"))).collect::<Vec<_>>()), &times, ANGLE_TOL));
            set(&mut ks, "sk", smooth_1(&ts.iter().map(|t| r3(-g(t, "skew"))).collect::<Vec<_>>(), &times, ANGLE_TOL));
            set(&mut ks, "sa", stat_1(0.0));
            set(&mut ks, "o", smooth_1(&sps.iter().map(|x| r3(x.alpha * 100.0)).collect::<Vec<_>>(), &times, OPACITY_TOL));
            let vals: Vec<Json> = sps.iter().map(|x| num(r3((x.inner + 0.001) / f(doc, "fps")))).collect();
            out.push(precomp_layer(ctx, &rf, track(&vals, &times, false), ks, ip, op_end));
            continue;
        }
        let is_inst = matches!(&items[0][k], Item::Shape(sh) if is_instance(sh));
        if !is_inst {
            run.push(k);
            continue;
        }
        flush(ctx, &mut run, &mut out);
        let which = inst_index;
        inst_index += 1;
        let insts: Vec<Value> = items.iter().map(|l| match &l[k] {
            Item::Shape(sh) => sh.clone(),
            Item::Look(_) | Item::Sym(_) => Value::Null,
        }).collect();
        let first = &insts[0];
        let symbol_id = s(first, "symbolId").unwrap_or("").to_string();
        let Some(c) = symbol_content(doc, &symbol_id) else { continue };
        let key = from_inst.get(which).copied();
        let b = pairs.get(which).copied().flatten().and_then(|i| to_inst.get(i).copied());
        let eased = match (next_cel, key, b, tw) {
            (Some(nc), Some(a), Some(b), Some(tw)) => Some((tw, f(cel, "start") - offset, f(nc, "start") - offset, a, b, tw)),
            _ => None,
        };
        let inner: Vec<f64> = frames.iter().enumerate().map(|(i, fr)| symbol_frame(&insts[i], fr - f(cel, "start"), c.length)).collect();
        let tints_at: Vec<Vec<Tint>> = insts.iter().map(|sh| {
            let tint = sh.get("tint").filter(|t| t.is_object() && f(t, "amount") > 0.0);
            match tint {
                Some(t) => {
                    let mut v = vec![Tint { color: s(t, "color").unwrap_or("").to_string(), amount: f(t, "amount") }];
                    v.extend(ctx.tints.iter().cloned());
                    v
                }
                None => ctx.tints.clone(),
            }
        }).collect();
        let tm = || {
            let vals: Vec<Json> = inner.iter().map(|v| num(r3((v + 0.001) / f(doc, "fps")))).collect();
            track(&vals, &times, false)
        };
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for (i, t) in tints_at.iter().enumerate() {
            match runs.last_mut() {
                Some(last) if tint_key(&tints_at[last.0]) == tint_key(t) => last.1 = i + 1,
                _ => runs.push((i, i + 1)),
            }
        }
        let origin = fl_doc::symbols::origin_of(c.def);
        let pad = ctx.pad;
        for (i0, i1) in runs {
            let Some(rf) = symbol_asset(ctx, &symbol_id, &tints_at[i0]) else { continue };
            let until = if i1 >= times.len() { op_end } else { times[i1] };
            let ks = instance_ks(&insts, &times, origin, pad, eased);
            out.push(precomp_layer(ctx, &rf, tm(), ks, times[i0], until));
        }
    }
    flush(ctx, &mut run, &mut out);
    out
}

// ---------------------------------------------------------------- the stage

fn blend_number(b: &str) -> f64 {
    match b {
        "multiply" => 1.0,
        "screen" => 2.0,
        "overlay" => 3.0,
        "darken" => 4.0,
        "lighten" => 5.0,
        "color-dodge" => 6.0,
        "color-burn" => 7.0,
        "hard-light" => 8.0,
        "soft-light" => 9.0,
        "difference" => 10.0,
        "exclusion" => 11.0,
        "hue" => 12.0,
        "saturation" => 13.0,
        "color" => 14.0,
        "luminosity" => 15.0,
        "add" | "linear-dodge" => 2.0,
        _ => 0.0,
    }
}

fn effect_slider(nm: &str, ix: f64, v: Json, mn: &str) -> Json {
    json!({"ty": 0, "nm": nm, "mn": mn, "ix": ix, "v": v})
}

/// Soften and Shadow as Lottie's own Gaussian Blur and Drop Shadow, or None when the stack has something Lottie can't do.
fn native_effects(effects: &[&Value], frames: &[f64], times: &[f64]) -> Option<Vec<Json>> {
    let mut out: Vec<Json> = Vec::new();
    for e in effects {
        if !effect_on(e) {
            continue;
        }
        let kind = s(e, "kind").unwrap_or("");
        let vs: Vec<_> = frames.iter().map(|fr| values_at(e, *fr)).collect();
        let numk = |k: &str| -> Vec<f64> { vs.iter().map(|v| v.get(k).map_or(f64::NAN, |x| x.as_f64().unwrap_or(f64::NAN))).collect() };
        if kind == "blur" {
            let vals: Vec<Json> = numk("radius").iter().map(|r| num(r3(r / 0.3))).collect();
            out.push(json!({
                "ty": 29, "nm": "Gaussian Blur", "mn": "ADBE Gaussian Blur 2", "np": 5, "ix": out.len() + 1, "en": 1,
                "ef": [effect_slider("Blurriness", 1.0, track(&vals, times, true), "ADBE Gaussian Blur 2-0001"), {"ty": 7, "nm": "Blur Dimensions", "mn": "ADBE Gaussian Blur 2-0002", "ix": 2, "v": stat_1(1.0)}, {"ty": 7, "nm": "Repeat Edge Pixels", "mn": "ADBE Gaussian Blur 2-0003", "ix": 3, "v": stat_1(0.0)}],
            }));
            continue;
        }
        if kind == "shadow" {
            let (rgb, alpha) = lottie_color(vs[0].get("color").and_then(Value::as_str).unwrap_or(""));
            let (x, y) = (numk("x"), numk("y"));
            let t = |vals: Vec<f64>| track(&vals.into_iter().map(num).collect::<Vec<_>>(), times, true);
            out.push(json!({
                "ty": 25, "nm": "Drop Shadow", "mn": "ADBE Drop Shadow", "np": 8, "ix": out.len() + 1, "en": 1,
                "ef": [
                    {"ty": 2, "nm": "Shadow Color", "mn": "ADBE Drop Shadow-0001", "ix": 1, "v": stat_n(&[rgb[0], rgb[1], rgb[2], 1.0])},
                    effect_slider("Opacity", 2.0, t(numk("opacity").iter().map(|o| r3(o * alpha * 255.0)).collect()), "ADBE Drop Shadow-0002"),
                    effect_slider("Direction", 3.0, t(x.iter().enumerate().map(|(i, v)| r3(atan2(y[i], *v) * 180.0 / std::f64::consts::PI + 90.0)).collect()), "ADBE Drop Shadow-0003"),
                    effect_slider("Distance", 4.0, t(x.iter().enumerate().map(|(i, v)| r3(fl_geom::js::hypot(*v, y[i]))).collect()), "ADBE Drop Shadow-0004"),
                    effect_slider("Softness", 5.0, t(numk("softness").iter().map(|s| r3(s * 4.0)).collect()), "ADBE Drop Shadow-0005"),
                    {"ty": 7, "nm": "Shadow Only", "mn": "ADBE Drop Shadow-0006", "ix": 6, "v": stat_1(0.0)},
                ],
            }));
            continue;
        }
        if frames.iter().all(|fr| is_noop(kind, &values_at(e, *fr))) {
            continue;
        }
        return None;
    }
    Some(out)
}

fn wrap(ctx: &mut Ctx, content: Vec<Json>, name: &str, r: Range) -> Json {
    let id = format!("comp_{}", ctx.comps);
    ctx.comps += 1;
    let layers = assemble(ctx, content, r, true);
    ctx.assets.push(json!({"id": id, "nm": name, "fr": f(ctx.doc, "fps"), "layers": layers}));
    let (w, h) = pad_wh(ctx);
    let pad = ctx.pad;
    json!({"ty": 0, "refId": id, "nm": name, "w": w, "h": h, "ip": 0, "op": r.to - r.from + 1.0, "st": 0, "sr": 1, "ks": {"a": stat_n(&[pad, pad]), "p": stat_n(&[0.0, 0.0]), "s": stat_n(&[100.0, 100.0]), "r": stat_1(0.0), "o": stat_1(100.0)}, "frameling": {"noCam": true}})
}

const MAX_FADE_MATTES: usize = 16;
const ROOM: &str = "Shadow room";

fn paint_count(ctx: &Ctx, l: &Json, seen: &mut Vec<String>) -> usize {
    let ty = l["ty"].as_f64().unwrap_or(-1.0);
    if ty == 2.0 {
        return 1;
    }
    if ty == 0.0 {
        let rf = l["refId"].as_str().unwrap_or("").to_string();
        if seen.contains(&rf) {
            return 0;
        }
        let asset = ctx.assets.iter().find(|a| a["id"].as_str() == Some(&rf));
        let mut inner = seen.clone();
        inner.push(rf);
        return asset.and_then(|a| a["layers"].as_array()).map_or(0, |ls| ls.iter().map(|x| if x.get("td").is_some_and(|t| truthy(Some(t))) { 0 } else { paint_count(ctx, x, &mut inner) }).sum());
    }
    if ty != 4.0 {
        return 0;
    }
    fn walk(items: &[Json]) -> usize {
        items.iter().map(|it| {
            let t = it["ty"].as_str().unwrap_or("");
            if t == "gr" && it["nm"].as_str() == Some(ROOM) {
                0
            } else if t == "gr" {
                walk(it["it"].as_array().map_or(&[], |v| v.as_slice()))
            } else if matches!(t, "fl" | "st" | "gf" | "gs") {
                1
            } else {
                0
            }
        }).sum()
    }
    walk(l["shapes"].as_array().map_or(&[], |v| v.as_slice()))
}

/// Fades a layer as a whole in every player (a see-through matte carries the fade), for layers that paint two or more things.
fn fade_as_whole(ctx: &mut Ctx, content: Vec<Json>) -> Vec<Json> {
    let size = ctx.pad * 3.0 + f(ctx.doc, "width").max(f(ctx.doc, "height"));
    let (dw, dh) = (f(ctx.doc, "width"), f(ctx.doc, "height"));
    let wants = |ctx: &Ctx, l: &Json| -> bool {
        let Some(o_) = l["ks"].get("o") else { return false };
        let fading = o_["a"] == json!(1) || o_["k"].as_f64().is_some_and(|k| k < 100.0);
        fading && !truthy(l.get("tt")) && !truthy(l.get("td")) && !truthy(l.get("bm")) && l.get("ef").and_then(Value::as_array).is_none_or(|e| e.is_empty()) && matches!(l["ty"].as_f64(), Some(0.0 | 2.0 | 4.0)) && paint_count(ctx, l, &mut Vec::new()) >= 2
    };
    let some = content.iter().filter(|l| wants(ctx, l)).count() <= MAX_FADE_MATTES;
    let mut out = Vec::new();
    for mut l in content {
        if !some || !wants(ctx, &l) {
            out.push(l);
            continue;
        }
        let o_ = l["ks"]["o"].clone();
        let nm = l.get("nm").and_then(Value::as_str).unwrap_or("Layer").to_string();
        let matte = json!({
            "ty": 4, "nm": format!("{nm} (fade)"), "td": 1, "ip": l["ip"], "op": l["op"], "st": 0, "sr": 1,
            "ks": {"a": stat_n(&[0.0, 0.0]), "p": stat_n(&[0.0, 0.0]), "s": stat_n(&[100.0, 100.0]), "r": stat_1(0.0), "o": o_},
            "shapes": [{"ty": "gr", "nm": "Stage", "it": [{"ty": "rc", "p": stat_n(&[dw / 2.0, dh / 2.0]), "s": stat_n(&[size * 2.0, size * 2.0]), "r": stat_1(0.0)}, {"ty": "fl", "c": stat_n(&[1.0, 1.0, 1.0, 1.0]), "o": stat_1(100.0)}, no_tr()]}],
            "frameling": {"noCam": true},
        });
        set(&mut l["ks"], "o", stat_1(100.0));
        set(&mut l, "tt", num(1.0));
        out.push(l);
        out.push(matte);
    }
    out
}

fn depth_of(ctx: &Ctx, l: &Json) -> f64 {
    let id = l.get("frameling").and_then(|x| x.get("layer")).and_then(Value::as_str);
    list(ctx.doc, "layers").iter().find(|x| id.is_some() && s(x, "id") == id).map_or(0.0, |x| f_or(x, "depth", 0.0))
}

fn unwrapped(v: &[f64]) -> Vec<f64> {
    unwrap_angles(v)
}

/// The camera as null layers (one per depth), one value per frame.
fn camera_nulls(ctx: &Ctx, from: f64, to: f64, depths: &[f64], first_ind: usize) -> (Vec<Json>, Vec<(f64, usize)>) {
    let doc = ctx.doc;
    let Some(cam) = active_camera(doc) else { return (vec![], vec![]) };
    let frames = range_frames(from, to);
    let views: Vec<Value> = frames.iter().map(|fr| camera_view_on(doc, cam, *fr).or_else(|| camera_view_at(doc, *fr)).unwrap_or_else(|| json!({"x": f(doc, "width") / 2.0, "y": f(doc, "height") / 2.0, "zoom": 1, "rotation": 0}))).collect();
    let times: Vec<f64> = frames.iter().map(|fr| fr - from).collect();
    let (cx, cy) = (f(doc, "width") / 2.0, f(doc, "height") / 2.0);
    let reach = fl_geom::js::hypot(f(doc, "width"), f(doc, "height")) / 2.0;
    let mut uniq: Vec<f64> = Vec::new();
    for d in depths {
        if !uniq.contains(d) {
            uniq.push(*d);
        }
    }
    let mut nulls = Vec::new();
    let mut parent_of = Vec::new();
    for depth in uniq {
        let fac = parallax_factor(Some(depth));
        let ind = first_ind + nulls.len();
        let top_scale = views.iter().fold(1.0f64, |m, v| m.max(depth_scale(v, fac)));
        let anchors: Vec<Vec<f64>> = views.iter().map(|v| { let an = depth_anchor(doc, v, fac); vec![r3(an.0), r3(an.1)] }).collect();
        let scales: Vec<Vec<f64>> = views.iter().map(|v| { let z = r3(depth_scale(v, fac) * 100.0); vec![z, z] }).collect();
        let rots = unwrapped(&views.iter().map(|v| -f(v, "rotation")).collect::<Vec<_>>());
        nulls.push(json!({
            "ty": 3, "ind": ind, "nm": if depth != 0.0 { format!("Camera (depth {})", num_to_js(depth)) } else { "Camera".to_string() }, "ip": 0, "op": to - from + 1.0, "st": 0, "sr": 1,
            "ks": {
                "a": smooth_n(&anchors, &times, CAMERA_PX / top_scale),
                "p": stat_n(&[r3(cx), r3(cy)]),
                "s": smooth_n(&scales, &times, (CAMERA_PX / reach) * 100.0),
                "r": smooth_1(&rots, &times, (CAMERA_PX / reach) * (180.0 / std::f64::consts::PI)),
                "o": stat_1(100.0),
            },
        }));
        parent_of.push((depth, ind));
    }
    (nulls, parent_of)
}

/// Numbers layers and hangs them off the camera (and, in a precomp, the null that moves them into its box).
fn assemble(ctx: &mut Ctx, content: Vec<Json>, r: Range, shifted: bool) -> Vec<Json> {
    let first = if shifted { 2 } else { 1 };
    let no_cam = |l: &Json| l.get("frameling").and_then(|x| x.get("noCam")).is_some_and(|v| truthy(Some(v)));
    let (mut nulls, parent_of) = if ctx.symbol_layers.is_some() {
        (vec![], vec![])
    } else {
        let depths: Vec<f64> = content.iter().filter(|l| !no_cam(l)).map(|l| depth_of(ctx, l)).collect();
        camera_nulls(ctx, r.from, r.to, &depths, first)
    };
    let shift_ind = if shifted { Some(1) } else { None };
    if shifted {
        for nl in nulls.iter_mut() {
            set(nl, "parent", num(1.0));
        }
    }
    let faded = fade_as_whole(ctx, content);
    let ctx_ref: &Ctx = ctx;
    let mut layers = numbered(faded, first + nulls.len(), &|l| if no_cam(l) { shift_ind } else { parent_of.iter().find(|(d, _)| *d == depth_of(ctx_ref, l)).map(|x| x.1).or(shift_ind) });
    for l in layers.iter_mut() {
        del(l, "frameling");
    }
    layers.extend(nulls);
    if shifted {
        let pad = ctx.pad;
        layers.push(json!({"ty": 3, "ind": 1, "nm": "Offset", "ip": 0, "op": r.to - r.from + 1.0, "st": 0, "sr": 1, "ks": {"a": stat_n(&[0.0, 0.0]), "p": stat_n(&[pad, pad]), "s": stat_n(&[100.0, 100.0]), "r": stat_1(0.0), "o": stat_1(100.0)}}));
    }
    layers
}

fn one_at_a_time(pieces: &[Json]) -> bool {
    let mut spans: Vec<(f64, f64)> = pieces.iter().map(|p| (get_f(p, "ip"), get_f(p, "op"))).collect();
    spans.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    spans.iter().enumerate().all(|(i, s)| i == 0 || s.0 >= spans[i - 1].1)
}

fn camera_bends_effects(ctx: &Ctx, r: Range) -> bool {
    if ctx.symbol_layers.is_some() {
        return false;
    }
    let doc = ctx.doc;
    let Some(cam) = active_camera(doc) else { return false };
    let mut fr = r.from;
    while fr <= r.to {
        if let Some(v) = camera_view_on(doc, cam, fr).or_else(|| camera_view_at(doc, fr)) {
            if f(&v, "rotation") != 0.0 && !f(&v, "rotation").is_nan() || truthy(v.get("fit")) || (clamp_zoom(f(&v, "zoom")) - 1.0).abs() > 1e-6 {
                return true;
            }
        }
        fr += 1.0;
    }
    false
}

struct Look<'a> {
    bm: f64,
    o: f64,
    ef: &'a [Json],
    /// The box a Drop Shadow needs room for (x, y, w, h), when the effects hold one.
    room: Option<Room>,
}

/// A box in stage (or symbol) pixels.
type Room = (f64, f64, f64, f64);

/// Puts a blend mode, opacity and effects on pieces: straight on them when that's the same, else on a precomp.
fn with_look(ctx: &mut Ctx, pieces: Vec<Json>, look: Look, name: &str, r: Range) -> Vec<Json> {
    if pieces.is_empty() || (look.bm == 0.0 && look.o >= 1.0 && look.ef.is_empty()) {
        return pieces;
    }
    // Effects on a shape layer act on all of it, so one piece at a time can take everything directly. A shadow needs room in the layer: shape
    // layers get it in themselves, anything else goes in a precomp with a layer that has it.
    let room = if look.ef.iter().any(|e| e["ty"].as_f64() == Some(25.0)) { look.room } else { None };
    let bent = !look.ef.is_empty() && camera_bends_effects(ctx, r);
    let direct = !bent && one_at_a_time(&pieces) && pieces.iter().all(|p| !truthy(p.get("tt")) && !truthy(p.get("td")) && (room.is_none() || plain_shape_layer(p)));
    let mut targets = if direct {
        pieces
    } else {
        let content = match room {
            Some(rm) => {
                let mut all = pieces.clone();
                all.extend(room_layers(ctx, &pieces, rm, r));
                all
            }
            None => pieces,
        };
        vec![wrap(ctx, content, name, r)]
    };
    for t in targets.iter_mut() {
        if look.bm != 0.0 {
            set(t, "bm", num(look.bm));
        }
        if look.o < 1.0 {
            let o2 = scale_o(&t["ks"]["o"], look.o);
            set(&mut t["ks"], "o", o2);
        }
        if !look.ef.is_empty() {
            set(t, "ef", Value::Array(look.ef.to_vec()));
        }
        if let (Some(rm), true) = (room, direct) {
            if let Some(sh) = t.get_mut("shapes").and_then(Value::as_array_mut) {
                sh.push(room_shape(rm));
            }
        }
    }
    targets
}

/// The invisible shape that gives a Drop Shadow room (lottie-web's SVG player cuts a shadow off at the layer's own box, so a shadow thrown past
/// a small drawing vanishes; a rectangle the size of the drawing's box plus the shadow's reach, painting nothing, makes the layer that big).
fn room_shape(a: Room) -> Json {
    json!({"ty": "gr", "nm": ROOM, "it": [{"ty": "rc", "p": stat_n(&[a.0 + a.2 / 2.0, a.1 + a.3 / 2.0]), "s": stat_n(&[a.2, a.3]), "r": stat_1(0.0)}, {"ty": "fl", "c": stat_n(&[0.0, 0.0, 0.0, 1.0]), "o": stat_1(0.0)}, no_tr()]})
}

/// Is this a shape layer with no transform of its own (so a shape in it sits in stage or symbol space)?
fn plain_shape_layer(l: &Json) -> bool {
    l["ty"].as_f64() == Some(4.0) && same(&l["ks"]["p"], &stat_n(&[0.0, 0.0])) && same(&l["ks"]["a"], &stat_n(&[0.0, 0.0])) && same(&l["ks"]["s"], &stat_n(&[100.0, 100.0])) && same(&l["ks"]["r"], &stat_1(0.0)) && l["ks"].get("sk").is_none_or(|v| !truthy(Some(v)))
}

/// The invisible shape layers that give a precomp's shadow room, one for each camera depth the pieces hang off (so they move with them).
fn room_layers(ctx: &Ctx, pieces: &[Json], room: Room, r: Range) -> Vec<Json> {
    let mut kinds: Vec<(String, &Json)> = Vec::new();
    for p in pieces {
        let key = if truthy(p["frameling"].get("noCam")) { "fixed".to_string() } else { num_to_js(depth_of(ctx, p)) };
        match kinds.iter_mut().find(|k| k.0 == key) {
            Some(k) => k.1 = p,
            None => kinds.push((key, p)),
        }
    }
    kinds
        .iter()
        .map(|(_, p)| json!({"ty": 4, "nm": ROOM, "ip": r.from - r.offset, "op": r.to + 1.0 - r.offset, "st": 0, "sr": 1, "ks": {"a": stat_n(&[0.0, 0.0]), "p": stat_n(&[0.0, 0.0]), "s": stat_n(&[100.0, 100.0]), "r": stat_1(0.0), "o": stat_1(100.0)}, "shapes": [room_shape(room)], "frameling": p["frameling"].clone()}))
        .collect()
}

fn look_of_node<'a>(node: &PNode<'a>) -> &'a Value {
    match node {
        PNode::Layer(l) => l,
        PNode::Folder { folder, .. } => folder,
    }
}

fn node_name(node: &PNode) -> String {
    s(look_of_node(node), "name").unwrap_or("").to_string()
}

fn node_content(ctx: &mut Ctx, node: &PNode, r: Range) -> Vec<Json> {
    match node {
        PNode::Layer(l) => layer_pieces(ctx, l, r.from, r.to, r.offset, false),
        PNode::Folder { steps, .. } => level_content(ctx, steps, r),
    }
}

/// What the shapes of a layer carry for effects (the ones that do something), kinds in order of appearance.
pub(crate) fn layer_shape_fx_kinds_of(doc: &Value, layer: &Value, frames: &[f64]) -> Vec<String> {
    let mut kinds: Vec<String> = Vec::new();
    if s(layer, "kind") != Some("vector") {
        return kinds;
    }
    fn walk(doc: &Value, layer: &Value, frames: Option<&[f64]>, depth: u32, seen: &mut Vec<String>, kinds: &mut Vec<String>) {
        if s(layer, "kind") != Some("vector") || depth > 8 {
            return;
        }
        for c in list(layer, "cels") {
            if let Some(fr) = frames {
                if !fr.iter().any(|x| *x >= f(c, "start") && *x < f(c, "start") + f(c, "length")) {
                    continue;
                }
            }
            let Some(d) = fl_format::packed::drawing(doc, s(c, "drawingId").unwrap_or("")) else { continue };
            let d = &*d;
            let id = s(d, "id").unwrap_or("").to_string();
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            if s(d, "kind") != Some("vector") {
                continue;
            }
            for sh in list(d, "shapes") {
                for e in list(sh, "effects") {
                    let kind = s(e, "kind").unwrap_or("");
                    let mut v = serde_json::Map::new();
                    for (k, x) in defaults_of(kind) {
                        v.insert(k.to_string(), x);
                    }
                    if let Some(vs) = e.get("values").and_then(Value::as_object) {
                        for (k, x) in vs {
                            v.insert(k.clone(), x.clone());
                        }
                    }
                    if effect_on(e) && !is_noop(kind, &v) && !kinds.iter().any(|k| k == kind) {
                        kinds.push(kind.to_string());
                    }
                }
                if s(sh, "type") == Some("instance") {
                    for l in list(&doc["symbols"][s(sh, "symbolId").unwrap_or("")], "layers") {
                        walk(doc, l, None, depth + 1, seen, kinds);
                    }
                }
            }
        }
    }
    walk(doc, layer, Some(frames), 0, &mut Vec::new(), &mut kinds);
    kinds
}

fn layer_shape_fx_kinds(ctx: &Ctx, layer: &Value, frames: &[f64]) -> Vec<String> {
    layer_shape_fx_kinds_of(ctx.doc, layer, frames)
}

/// Does a layer hold a shape with an effect on any of these frames?
pub fn layer_has_shape_fx(doc: &Value, layer: &Value, frames: &[f64]) -> bool {
    !layer_shape_fx_kinds_of(doc, layer, frames).is_empty()
}

/// An effect that is on and does something at this frame (`activeEffects`).
pub fn effect_active(e: &Value, frame: f64) -> bool {
    effect_on(e) && matches!(s(e, "kind"), Some("blur" | "glow" | "shadow" | "adjust" | "outline" | "pixelate" | "grain" | "wave" | "fringe" | "vignette" | "motionblur" | "tooth")) && !is_noop(s(e, "kind").unwrap_or(""), &values_at(e, frame))
}

/// A layer or folder with its effects: native ones as Lottie effects, the rest baked into pictures.
fn node_picture(ctx: &mut Ctx, node: &PNode, r: Range) -> (Vec<Json>, Vec<Json>, Option<Room>) {
    let look = look_of_node(node);
    let frames = range_frames(r.from, r.to);
    let times: Vec<f64> = frames.iter().map(|fr| fr - r.offset).collect();
    let active: Vec<&Value> = list(look, "effects").iter().filter(|e| effect_on(e)).collect();
    // An effect on one shape can't be a Lottie effect (those belong to a whole layer), so a layer holding one is a picture.
    if let PNode::Layer(l) = node {
        let kinds: Vec<String> = layer_shape_fx_kinds(ctx, l, &frames).iter().map(|k| kind_label(k)).collect();
        if !kinds.is_empty() {
            if let Some(pic) = bake_node(ctx, node, &frames, r) {
                ctx.note(format!("\"{}\" became pictures, since a shape on it has {} and Lottie only puts effects on a whole layer.", s(l, "name").unwrap_or(""), kinds.join(" or ")));
                return (pic, vec![], None);
            }
            ctx.note(format!("The {} on shapes of \"{}\" {} left out (they need the app to draw them).", kinds.join(" and "), s(l, "name").unwrap_or(""), if kinds.len() > 1 { "were" } else { "was" }));
        }
    }
    let native = native_effects(&active, &frames, &times);
    let chosen = native.is_some() && ctx.bake_soft && !active.is_empty();
    if let (Some(native), false) = (&native, chosen) {
        let room = shadow_room(ctx, node, native, &frames);
        return (node_content(ctx, node, r), native.clone(), room);
    }
    let name = node_name(node);
    if let Some(baked) = bake_node(ctx, node, &frames, r) {
        if chosen {
            ctx.note(format!("\"{name}\" became pictures, as chosen, so players without Lottie's blur and shadow show it too."));
        } else {
            let mut kinds: Vec<String> = Vec::new();
            for e in &active {
                let k = kind_label(s(e, "kind").unwrap_or(""));
                if !kinds.contains(&k) {
                    kinds.push(k);
                }
            }
            ctx.note(format!("\"{name}\" became pictures, since Lottie has no {} effect.", kinds.join(" or ")));
        }
        return (baked, vec![], None);
    }
    if let Some(native) = native {
        let room = shadow_room(ctx, node, &native, &frames);
        return (node_content(ctx, node, r), native, room);
    }
    ctx.note(format!("The effects on \"{name}\" were left out (they need the app to draw them)."));
    let kept: Vec<&Value> = active.iter().copied().filter(|e| matches!(s(e, "kind"), Some("blur" | "shadow"))).collect();
    let left = native_effects(&kept, &frames, &times).unwrap_or_default();
    let room = shadow_room(ctx, node, &left, &frames);
    (node_content(ctx, node, r), left, room)
}

/// The box a layer or folder's shadow needs room for (what it draws over these frames, and the shadow's reach), or none.
fn shadow_room(ctx: &Ctx, node: &PNode, ef: &[Json], frames: &[f64]) -> Option<Room> {
    if !ef.iter().any(|e| e["ty"].as_f64() == Some(25.0)) {
        return None;
    }
    let ids: Vec<String> = match node {
        PNode::Layer(l) => vec![s(l, "id").unwrap_or("").to_string()],
        PNode::Folder { steps, .. } => plan_layers(steps).iter().map(|l| s(l, "id").unwrap_or("").to_string()).collect(),
    };
    layers_box(ctx, &ids, frames)
}

/// The layers a plan draws, in order (`planLayers`).
fn plan_layers<'a>(steps: &[PStep<'a>]) -> Vec<&'a Value> {
    let mut out: Vec<&Value> = Vec::new();
    for st in steps {
        match st {
            PStep::Mask(l) => out.push(l),
            PStep::Draw { node, clips } => {
                match node {
                    PNode::Layer(l) => out.push(l),
                    PNode::Folder { steps, .. } => out.extend(plan_layers(steps)),
                }
                out.extend(clips.iter().copied());
            }
        }
    }
    out
}

type Box4 = (f64, f64, f64, f64);

fn grow(b: &mut Box4, x: f64, y: f64, r: f64) {
    b.0 = b.0.min(x - r);
    b.1 = b.1.min(y - r);
    b.2 = b.2.max(x + r);
    b.3 = b.3.max(y + r);
}

const EMPTY_BOX: Box4 = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);

/// How far past the drawing an effect can paint, in document pixels (`effectReach`).
fn effect_reach(kind: &str, v: &serde_json::Map<String, Value>) -> f64 {
    let n = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0).abs();
    match kind {
        "blur" => n("radius") * 3.0,
        "glow" => n("size") * 1.5,
        "shadow" => n("x").max(n("y")) + n("softness") * 3.0,
        "outline" => n("width") + 1.0,
        "pixelate" => n("size"),
        "wave" => n("amount") * 1.0f64.hypot(n("ripple") / 100.0) + 1.0,
        "fringe" => n("distance") + 1.0,
        "motionblur" => n("length") + 1.0,
        _ => 0.0,
    }
}

fn reach_of(effects: &[Value], frame: f64) -> f64 {
    fl_doc::effects::active_effects(effects, frame, true).iter().map(|e| effect_reach(&e.kind, &e.v)).sum()
}

/// The box a posed drawing covers, in its own space (a little generous: curve handles count) (`drawingBox`).
fn drawing_box(ctx: &Ctx, d: &Value, pixel_size: f64) -> Box4 {
    let mut b = EMPTY_BOX;
    match s(d, "kind") {
        Some("pixel") => {
            let (w, h) = (f(d, "width"), f(d, "height"));
            if w > 0.0 && h > 0.0 {
                let (x, y) = (f_or(d, "x", 0.0) * pixel_size, f_or(d, "y", 0.0) * pixel_size);
                grow(&mut b, x, y, 0.0);
                grow(&mut b, x + w * pixel_size, y + h * pixel_size, 0.0);
            }
        }
        Some("vector") => {
            let mut fx_pad = 0.0f64;
            for sh in list(d, "shapes") {
                let fx = list(sh, "effects");
                if !fx.is_empty() {
                    fx_pad = fx_pad.max(reach_of(fx, 0.0));
                }
                match s(sh, "type") {
                    Some("stroke") => {
                        if let Some(t) = fl_doc::shape_geom::typed_stroke(sh) {
                            let reach = fl_geom::tip::tip_reach(&t.brush);
                            for p in stroke_outline(&t) {
                                grow(&mut b, p[0], p[1], reach);
                            }
                        }
                    }
                    Some("fill" | "path") => {
                        let r = if s(sh, "type") == Some("path") { sh.get("stroke").filter(|v| v.is_object()).map_or(0.0, |st| f(st, "width")) } else { 0.0 };
                        for sp in list(sh, "paths") {
                            for p in list(sp, "points") {
                                grow(&mut b, f(p, "x"), f(p, "y"), r);
                                for h in ["c1", "c2"] {
                                    if let Some(c) = p.get(h).filter(|c| c.is_object()) {
                                        grow(&mut b, f(c, "x"), f(c, "y"), r);
                                    }
                                }
                            }
                        }
                    }
                    Some("instance") => {
                        if is_posed(sh) {
                            let ib = instance_box(ctx, sh);
                            if ib.2 >= ib.0 {
                                let m: Vec<f64> = list(&sh["posed"], "matrix").iter().map(|v| v.as_f64().unwrap_or(0.0)).collect();
                                if m.len() >= 6 {
                                    for (x, y) in [(ib.0, ib.1), (ib.2, ib.1), (ib.0, ib.3), (ib.2, ib.3)] {
                                        grow(&mut b, m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5], 0.0);
                                    }
                                }
                            }
                        }
                    }
                    _ => {
                        let sb = fl_doc::shape_geom::shape_bounds(ctx.doc, &fl_doc::shape_kinds::ShapeKinds::new(), sh);
                        grow(&mut b, sb.x, sb.y, 0.0);
                        grow(&mut b, sb.x + sb.w, sb.y + sb.h, 0.0);
                    }
                }
            }
            if fx_pad > 0.0 && b.2 >= b.0 {
                b = (b.0 - fx_pad, b.1 - fx_pad, b.2 + fx_pad, b.3 + fx_pad);
            }
        }
        _ => {}
    }
    b
}

/// What a posed instance's layers cover in symbol space, its effects' reach included (`instanceBox`).
fn instance_box(ctx: &Ctx, inst: &Value) -> Box4 {
    let posed = &inst["posed"];
    let mut b = EMPTY_BOX;
    for l in list(posed, "layers") {
        if let Some(mesh) = l.get("mesh").filter(|m| m.is_object()) {
            let dst: Vec<f64> = list(mesh, "dst").iter().map(|v| v.as_f64().unwrap_or(0.0)).collect();
            for p in dst.chunks(2) {
                if p.len() == 2 {
                    grow(&mut b, p[0], p[1], 2.0);
                }
            }
        } else {
            let d = drawing_box(ctx, &l["drawing"], f_or(l, "pixelSize", 1.0));
            if d.2 >= d.0 {
                b = (b.0.min(d.0), b.1.min(d.1), b.2.max(d.2), b.3.max(d.3));
            }
        }
    }
    let pad = posed.get("look").filter(|l| l.is_object()).map_or(0.0, look_reach);
    if b.2 < b.0 { b } else { (b.0 - pad, b.1 - pad, b.2 + pad, b.3 + pad) }
}

/// The furthest any effect inside the symbol paints past its drawing (a layer's, plus its folder's) (`lookReach`).
fn look_reach(look: &Value) -> f64 {
    let frame = f(look, "frame");
    let (mut layer, mut folder) = (0.0f64, 0.0f64);
    for l in list(look, "layers") {
        layer = layer.max(reach_of(list(l, "effects"), frame));
        let chain: f64 = folder_chain(look.get("folders"), s(l, "folder")).iter().map(|fo| reach_of(list(fo, "effects"), frame)).sum();
        folder = folder.max(chain);
    }
    layer + folder + 1.0
}

/// The box some layers cover over these frames, effects' reach included, in whole pixels (None when empty) (`layersBox`).
fn layers_box(ctx: &Ctx, ids: &[String], frames: &[f64]) -> Option<Room> {
    layers_box_in(ctx, ids, frames, ctx.doc.get("folders"))
}

/// The same, with these folders around the layers (a baked picture leaves out the effects of the folders around what is baked).
fn layers_box_in(ctx: &Ctx, ids: &[String], frames: &[f64], folders: Option<&Value>) -> Option<Room> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut reach = 0.0f64;
    let layers: Vec<Value> = ctx.symbol_layers.clone().unwrap_or_else(|| list(ctx.doc, "layers").to_vec());
    for l in &layers {
        if !ids.iter().any(|i| Some(i.as_str()) == s(l, "id")) {
            continue;
        }
        let around = folder_chain(folders, s(l, "folder"));
        for fr in frames {
            let mut r = reach_of(list(l, "effects"), *fr);
            for fo in &around {
                r += reach_of(list(fo, "effects"), *fr);
            }
            reach = reach.max(r);
            let Some(d) = pose_at(&ctx.kinds, ctx.doc, l, *fr, 0) else { continue };
            let b = drawing_box(ctx, &d, if s(l, "kind") == Some("pixel") { f_or(l, "pixelSize", 1.0) } else { 1.0 });
            x0 = x0.min(b.0);
            y0 = y0.min(b.1);
            x1 = x1.max(b.2);
            y1 = y1.max(b.3);
        }
    }
    if !(x1 > x0 && y1 > y0) {
        return None;
    }
    let x = (x0 - reach - 2.0).floor();
    let y = (y0 - reach - 2.0).floor();
    Some((x, y, (x1 + reach + 2.0 - x).ceil(), (y1 + reach + 2.0 - y).ceil()))
}

// ---------------------------------------------------------------- baked pictures

/// A picture as a data URL: WebP when asked for (and it is smaller), else PNG (`pictureUrl`).
fn picture_url(w: u32, h: u32, rgba: Vec<u8>, spec: BakeSpec) -> String {
    let img = fl_render::golden::Image::new(w, h, rgba).expect("a picture of the size it says");
    let png = crate::pngio::encode_png(&img).unwrap_or_default();
    let png_url = format!("data:image/png;base64,{}", base64_encode(&png));
    if !spec.webp {
        return png_url;
    }
    match crate::stills::encode_webp_still(&img, fl_geom::js::round(spec.quality * 100.0) as u32, false) {
        Ok(webp) => {
            let url = format!("data:image/webp;base64,{}", base64_encode(&webp));
            if url.len() < png_url.len() { url } else { png_url }
        }
        Err(_) => png_url,
    }
}

/// A layer or folder drawn by the renderer (with its effects, masks and clipping inside, but without its own blend mode and opacity, which
/// stay on the Lottie layer), a picture per different frame, cropped to what's drawn. Frames that come out the same (or nearly) share one
/// picture, and a picture held across frames is one layer (`bakeNode`).
fn bake_node(ctx: &mut Ctx, node: &PNode, frames: &[f64], r: Range) -> Option<Vec<Json>> {
    let doc = ctx.doc;
    let spec = ctx.pictures.spec();
    let sc = spec.scale;
    let ids: Vec<String> = match node {
        PNode::Layer(l) => vec![s(l, "id").unwrap_or("").to_string()],
        PNode::Folder { steps, .. } => plan_layers(steps).iter().map(|l| s(l, "id").unwrap_or("").to_string()).collect(),
    };
    let layers: Vec<Value> = ctx.symbol_layers.clone().unwrap_or_else(|| list(doc, "layers").to_vec());
    // The folders around what is baked fade, blend and take effects on their own Lottie layers, so the picture leaves them out. A baked
    // folder keeps its own effects, but not its blend or opacity.
    let mut folders = doc.get("folders").cloned();
    if let Some(Value::Object(fm)) = &mut folders {
        let home: Option<String> = match node {
            PNode::Layer(l) => layers.iter().find(|x| s(x, "id") == s(l, "id")).and_then(|x| s(x, "folder")).map(str::to_string),
            PNode::Folder { folder, .. } => s(folder, "parent").map(str::to_string),
        };
        for f in folder_chain(doc.get("folders"), home.as_deref()) {
            let mut m = f.clone();
            if let Value::Object(o) = &mut m {
                o.insert("visible".into(), Value::Bool(true));
                o.insert("opacity".into(), num(1.0));
                o.shift_remove("blend");
                o.shift_remove("effects");
            }
            fm.insert(s(f, "id").unwrap_or("").to_string(), m);
        }
        if let PNode::Folder { folder, .. } = node {
            let mut m = (*folder).clone();
            if let Value::Object(o) = &mut m {
                o.shift_remove("blend");
                o.insert("opacity".into(), num(1.0));
            }
            fm.insert(s(folder, "id").unwrap_or("").to_string(), m);
        }
    }
    let solo_layers: Vec<Value> = layers
        .iter()
        .map(|l| {
            let mut m = l.clone();
            if let (PNode::Layer(n), Value::Object(o)) = (node, &mut m) {
                if s(l, "id") == s(n, "id") {
                    o.shift_remove("blend");
                    o.insert("opacity".into(), num(1.0));
                    o.insert("clipToBelow".into(), Value::Bool(false));
                }
            }
            m
        })
        .collect();
    // Only the layers being baked are drawn (and the camera, which moves them).
    let drawn: Vec<Value> = solo_layers
        .iter()
        .map(|l| {
            let mut m = l.clone();
            if let Value::Object(o) = &mut m {
                let keep = ids.iter().any(|i| Some(i.as_str()) == s(l, "id"));
                if s(l, "kind") != Some("camera") {
                    o.insert("visible".into(), Value::Bool(keep && truthy(l.get("visible"))));
                }
            }
            m
        })
        .collect();
    let mut solo = with(doc, "layers", Value::Array(drawn));
    if let Some(f) = &folders {
        solo = with(&solo, "folders", f.clone());
    }
    // On the stage the picture is the stage. Inside a symbol it's the box the drawings (and effects) cover, in symbol space.
    let area: Room = if ctx.symbol_layers.is_some() {
        // Kept under 4096 pixels a side at the bake scale.
        let a = layers_box_in(ctx, &ids, frames, folders.as_ref())?;
        (a.0, a.1, a.2.min(2048.0), a.3.min(2048.0))
    } else {
        (0.0, 0.0, f(doc, "width"), f(doc, "height"))
    };
    let (w_px, h_px) = (fl_geom::js::round(area.2 * sc).max(1.0) as u32, fl_geom::js::round(area.3 * sc).max(1.0) as u32);
    let view = fl_render::View { width: w_px, height: h_px, transform: [sc, 0.0, 0.0, sc, -area.0 * sc, -area.1 * sc] };
    let opts = fl_render::RenderOptions { background: false, ..fl_render::RenderOptions::default() };
    let mut out: Vec<Json> = Vec::new();
    let mut prev: Option<(String, f64, f64, usize)> = None;
    for &fr in frames {
        let scene = fl_render::build_scene_blobs(&solo, ctx.blobs, fr, &opts, &view);
        let img = fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: true }).ok()?;
        let (pw, ph) = (img.width as usize, img.height as usize);
        let Some((x0, y0, x1, y1)) = visible_box(&img.rgba, pw, ph) else {
            prev = None;
            continue;
        };
        let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
        let mut crop = Vec::with_capacity(w * h * 4);
        for y in y0..=y1 {
            crop.extend_from_slice(&img.rgba[(y * pw + x0) * 4..(y * pw + x1 + 1) * 4]);
        }
        // The same picture anywhere on the stage is one image, shown at each place.
        let next = ctx.images.len();
        let mut fresh_id = None;
        let (id, fresh) = ctx.bank.id_for(w, h, &crop, || {
            let id = format!("image_{next}");
            fresh_id = Some(id.clone());
            id
        });
        if fresh_id.is_some() {
            ctx.images.insert(format!("bake:{id}"), id.clone());
        }
        if fresh {
            ctx.assets.push(json!({"id": id, "w": w, "h": h, "u": "", "p": picture_url(w as u32, h as u32, crop, spec), "e": 1}));
        }
        let (x, y) = (r3(area.0 + x0 as f64 / sc), r3(area.1 + y0 as f64 / sc));
        if let Some((pid, px, py, at)) = &prev {
            if *pid == id && *px == x && *py == y {
                let op = fr + 1.0 - r.offset;
                set(&mut out[*at], "op", num(op));
                continue;
            }
        }
        let layer = json!({"ty": 2, "refId": id, "nm": "Baked", "ip": fr - r.offset, "op": fr + 1.0 - r.offset, "st": 0, "sr": 1, "ks": {"a": stat_n(&[0.0, 0.0]), "p": stat_n(&[x, y]), "s": stat_n(&[100.0 / sc, 100.0 / sc]), "r": stat_1(0.0), "o": stat_1(100.0)}, "frameling": {"noCam": true}});
        out.push(layer);
        prev = Some((id, x, y, out.len() - 1));
    }
    Some(out)
}

/// One draw step: the layer or folder, its clipped layers kept inside it, then its blend mode and opacity.
fn draw_step(ctx: &mut Ctx, node: &PNode, clips: &[&Value], r: Range) -> Vec<Json> {
    let look = look_of_node(node);
    let opacity = f_or(look, "opacity", 1.0);
    if opacity <= 0.0 {
        return vec![];
    }
    let blend = s(look, "blend").unwrap_or("normal");
    let bm = blend_number(blend);
    if blend == "add" {
        ctx.note("Add (lighter) blend mode became Screen, its nearest in Lottie.".into());
    }
    if blend == "subtract" || blend == "divide" {
        ctx.note("Subtract and Divide blend modes became Normal: Lottie has neither.".into());
    }
    let name = node_name(node);
    if let PNode::Folder { steps, isolate: false, .. } = node {
        if clips.is_empty() {
            return level_content(ctx, steps, r);
        }
    }
    let (pieces, ef, room) = node_picture(ctx, node, r);
    if clips.is_empty() {
        return with_look(ctx, pieces, Look { bm, o: opacity, ef: &ef, room }, &name, r);
    }
    let mut group = with_look(ctx, pieces, Look { bm: 0.0, o: 1.0, ef: &ef, room }, &name, r);
    for cl in clips {
        if f_or(cl, "opacity", 1.0) <= 0.0 {
            continue;
        }
        let clip_pic = draw_step(ctx, &PNode::Layer(cl), &[], r);
        if clip_pic.is_empty() {
            continue;
        }
        let mut clipped = wrap(ctx, clip_pic, s(cl, "name").unwrap_or(""), r);
        let (again, ef2, room2) = node_picture(ctx, node, r);
        let looked = with_look(ctx, again, Look { bm: 0.0, o: 1.0, ef: &ef2, room: room2 }, &name, r);
        let mut matte = wrap(ctx, looked, &format!("{name} (clip shape)"), r);
        set(&mut matte, "td", num(1.0));
        set(&mut clipped, "tt", num(1.0));
        group.push(clipped);
        group.push(matte);
    }
    with_look(ctx, group, Look { bm, o: opacity, ef: &[], room: None }, &name, r)
}

/// A level (the stage or a folder): its steps bottom first, masks cutting everything under them.
fn level_content(ctx: &mut Ctx, steps: &[PStep], r: Range) -> Vec<Json> {
    let mut acc: Vec<Json> = Vec::new();
    for st in steps {
        match st {
            PStep::Mask(l) => {
                let hide = s(l, "mask") == Some("hide");
                let (pieces, ef, room) = node_picture(ctx, &PNode::Layer(l), r);
                if acc.is_empty() {
                    continue;
                }
                if pieces.is_empty() {
                    if !hide {
                        acc.clear();
                    }
                    continue;
                }
                let name = s(l, "name").unwrap_or("").to_string();
                let mut under = wrap(ctx, std::mem::take(&mut acc), &format!("Under {name}"), r);
                let looked = with_look(ctx, pieces, Look { bm: 0.0, o: 1.0, ef: &ef, room }, &name, r);
                let mut matte = wrap(ctx, looked, &name, r);
                set(&mut matte, "td", num(1.0));
                set(&mut under, "tt", num(if hide { 2.0 } else { 1.0 }));
                acc = vec![under, matte];
            }
            PStep::Draw { node, clips } => {
                let more = draw_step(ctx, node, clips, r);
                acc.extend(more);
            }
        }
    }
    acc
}

/// The order to play in when it is not just the range once, forward (and fits the range).
pub fn play_order(order: Option<&[usize]>, count: usize) -> Option<Vec<usize>> {
    let order = order?;
    if order.is_empty() || !order.iter().all(|p| *p < count) {
        return None;
    }
    if order.len() == count && order.iter().enumerate().all(|(i, p)| *p == i) {
        return None;
    }
    Some(order.to_vec())
}

fn passes(ctx: &mut Ctx, content: Vec<Json>, order: &[usize], r: Range) -> Json {
    let mut layer = wrap(ctx, content, "Clip", r);
    let fps = f(ctx.doc, "fps");
    let secs = |p: usize| jr(((p as f64 + 0.01) / fps) * 1e5) / 1e5;
    set(&mut layer, "ip", num(0.0));
    set(&mut layer, "op", num(order.len() as f64));
    let k: Vec<Json> = order.iter().enumerate().map(|(i, p)| {
        let mut key = o(vec![("t", num(i as f64)), ("s", json!([secs(*p)]))]);
        if i + 1 < order.len() {
            set(&mut key, "h", num(1.0));
        }
        key
    }).collect();
    set(&mut layer, "tm", json!({"a": 1, "k": k}));
    layer
}

/// The whole Lottie animation, and plain words about anything that didn't come across exactly.
pub fn lottie_export(doc: &Value, blobs: &Blobs, opts: &LottieOptions) -> LottieOut {
    let length = f(doc, "length");
    let from = opts.range.map_or(0.0, |r| r.0).max(0.0);
    let to = opts.range.map_or(length - 1.0, |r| r.1).min(length - 1.0);
    let count = (to - from + 1.0) as usize;
    let pad = f(doc, "width").max(f(doc, "height")) * 2.0;
    let mut ctx = Ctx { doc, blobs, kinds: fl_particles::kind::kinds(), assets: vec![], symbol_assets: HashMap::new(), shared: HashMap::new(), images: HashMap::new(), pad, tints: vec![], notes: vec![], comps: 0, symbol_layers: None, bake_soft: opts.soft_as_pictures, pictures: opts.pictures, bank: PictureBank::default() };
    let tree = layer_tree(doc);
    let include = |l: &Value| truthy(l.get("visible")) && !truthy(l.get("reference")) && s(l, "kind") != Some("camera");
    let steps = build_plan_with(&tree, &include, false);
    let r = Range { from, to, offset: from };
    let content = level_content(&mut ctx, &steps, r);
    let order = play_order(opts.order.as_deref(), count);
    let moments = order.as_ref().map_or(count, |o| o.len());
    let mut all = match &order {
        Some(ord) => {
            let p = passes(&mut ctx, content, ord, r);
            assemble(&mut ctx, vec![p], Range { from: 0.0, to: moments as f64 - 1.0, offset: 0.0 }, false)
        }
        None => assemble(&mut ctx, content, r, false),
    };
    if let Some(bg) = doc.get("background").and_then(Value::as_str).filter(|b| !b.is_empty()) {
        if !opts.transparent {
            let (rgb, _) = lottie_color(bg);
            let hex = format!("#{}", rgb.iter().map(|v| format!("{:02x}", jr(v * 255.0) as u32)).collect::<String>());
            let ind = all.iter().map(|l| get_f(l, "ind")).fold(0.0, f64::max) + 1.0;
            all.push(json!({"ty": 1, "ind": ind, "nm": "Stage colour", "sc": hex, "sw": f(doc, "width"), "sh": f(doc, "height"), "ip": 0, "op": moments, "st": 0, "sr": 1, "ks": layer_ks()}));
        }
    }
    for a in ctx.assets.iter_mut() {
        if let Some(ls) = a.get_mut("layers").and_then(Value::as_array_mut) {
            for l in ls {
                del(l, "frameling");
            }
        }
    }
    let mut markers: Vec<Json> = Vec::new();
    for c in list(doc, "clips") {
        let (cs, ce) = (f(c, "start"), f(c, "end"));
        let a = from.max(cs.min(ce));
        let b = to.min(cs.max(ce));
        if a > b {
            continue;
        }
        let name = s(c, "name").unwrap_or("");
        match &order {
            None => markers.push(json!({"tm": a - from, "cm": name, "dr": b - a + 1.0})),
            Some(_) if a == from && b == to => markers.push(json!({"tm": 0, "cm": name, "dr": moments})),
            _ => {}
        }
    }
    for m in list(doc, "markers") {
        let fr = f(m, "frame");
        if fr < from || fr > to {
            continue;
        }
        let at: Option<f64> = match &order {
            Some(ord) => ord.iter().position(|p| *p as f64 == fr - from).map(|p| p as f64),
            None => Some(fr - from),
        };
        if let Some(at) = at {
            markers.push(json!({"tm": at, "cm": s(m, "name").unwrap_or(""), "dr": 0}));
        }
    }
    let data = json!({
        "v": "5.7.4", "nm": s(doc, "name").unwrap_or(""), "fr": f(doc, "fps"), "ip": 0, "op": moments, "w": f(doc, "width"), "h": f(doc, "height"), "ddd": 0,
        "assets": ctx.assets, "layers": all, "markers": markers, "meta": {"g": "Frameling"},
    });
    LottieOut { data, notes: ctx.notes }
}

pub fn lottie_json(doc: &Value, blobs: &Blobs, opts: &LottieOptions) -> String {
    js(&lottie_export(doc, blobs, opts).data)
}

#[allow(dead_code)]
fn _unused(_: &Value) {
    let _ = (decompose, is_posed, jv::num);
}

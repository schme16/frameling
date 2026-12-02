//! Every dare the audience can ask for (`src/dares/catalogue.ts`, `draw.ts`) and the shapes the drawing dares make. Two families:
//! VIEW dares only change how the screen looks, and are put back when they end. DRAWING dares reach the drawing, so the gate runs them
//! only while the streamer has switched on "Let the audience interrupt your drawing"; they only ADD, on a new layer of their own, and
//! each is one undo step. The two exceptions move what is already drawn, a little and never losing anything: "Jelly wobble" ripples
//! the lines on the current layer and "Budge the drawing" slides it (the user asked for them back, `native-dares-budge-jelly`).

use crate::text::{is_js_space, slice_utf16};
use fl_doc::doc::uid;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    View,
    Drawing,
}

pub struct DareDef {
    pub id: &'static str,
    pub label: &'static str,
    pub family: Family,
    pub about: &'static str,
    pub kind: &'static str,
    pub cooldown: f64,
    pub keywords: &'static [&'static str],
}

pub const DARES: [DareDef; 12] = [
    DareDef { id: "dare.flip", label: "Flip the view", family: Family::View, about: "Mirrors the screen left to right for a while, then puts it back.", kind: "dare-view", cooldown: 45_000.0, keywords: &["mirror", "flip", "reverse", "backwards", "view"] },
    DareDef { id: "dare.spin", label: "Slowly spin the view", family: Family::View, about: "Turns the page one slow full circle, then puts it straight again.", kind: "dare-view", cooldown: 45_000.0, keywords: &["rotate", "turn", "spin", "twirl", "view"] },
    DareDef { id: "dare.shake", label: "Shake the screen", family: Family::View, about: "The drawing area shakes a little, for a short while. Skipped when Reduce motion is on.", kind: "dare-view", cooldown: 45_000.0, keywords: &["shake", "earthquake", "wobble", "rumble", "view"] },
    DareDef { id: "dare.grey", label: "Go greyscale", family: Family::View, about: "Drains the colour from the drawing area for a while, so you draw in greys. Your colours are not touched.", kind: "dare-view", cooldown: 45_000.0, keywords: &["grey", "gray", "greyscale", "grayscale", "black and white", "colour", "value", "view"] },
    DareDef { id: "dare.zoom", label: "Zoom in somewhere", family: Family::View, about: "Zooms in close on a spot, then zooms back out to exactly where you were.", kind: "dare-view", cooldown: 45_000.0, keywords: &["zoom", "closer", "magnify", "close up", "view"] },
    DareDef { id: "dare.challenge", label: "Show a challenge banner", family: Family::View, about: "A banner across the top with a small challenge to take on, like drawing with your other hand. Honour system: Frameling cannot make you.", kind: "dare-banner", cooldown: 20_000.0, keywords: &["challenge", "banner", "prompt", "honour", "words"] },
    DareDef { id: "dare.countdown", label: "Start a countdown", family: Family::View, about: "A big countdown on screen. When it hits zero it says Time!", kind: "dare-banner", cooldown: 20_000.0, keywords: &["countdown", "timer", "clock", "time", "beat the clock"] },
    DareDef { id: "dare.googly", label: "Googly eyes", family: Family::Drawing, about: "Drops a pair of googly eyes onto the drawing, on a new layer of their own.", kind: "dare-draw", cooldown: 25_000.0, keywords: &["googly", "eyes", "sticker", "silly", "add"] },
    DareDef { id: "dare.shape", label: "Drop in a shape", family: Family::Drawing, about: "A star, a heart, a blob or a triangle lands somewhere on the drawing, on a new layer of its own.", kind: "dare-draw", cooldown: 25_000.0, keywords: &["shape", "star", "heart", "blob", "triangle", "sticker", "add", "drop"] },
    DareDef { id: "dare.splat", label: "Paint splat", family: Family::Drawing, about: "A splat of bright paint, a little see-through, on a new layer of its own.", kind: "dare-draw", cooldown: 25_000.0, keywords: &["splat", "splash", "paint", "splatter", "blob", "add", "drop"] },
    DareDef { id: "dare.jelly", label: "Jelly wobble", family: Family::Drawing, about: "Ripples the lines on your current layer a tiny bit, like jelly. Nothing is removed, and the lines stay smooth.", kind: "dare-draw", cooldown: 25_000.0, keywords: &["wobble", "jelly", "wiggle", "ripple", "wavy", "shake"] },
    DareDef { id: "dare.budge", label: "Budge the drawing", family: Family::Drawing, about: "Slides the drawing on your current layer a little way in a random direction. It is only moved, and Undo moves it back.", kind: "dare-draw", cooldown: 25_000.0, keywords: &["nudge", "budge", "shove", "move", "slide", "offset"] },
];

/// Colour roulette changes the colour in your hand, nothing in the drawing, so it has no edit.
pub const COLOUR_ROULETTE: DareDef = DareDef { id: "dare.colour", label: "Colour roulette", family: Family::Drawing, about: "Changes the colour you draw with to a random one for a while. Then it goes back to yours, unless you picked another colour meanwhile.", kind: "dare-draw", cooldown: 25_000.0, keywords: &["colour", "color", "roulette", "random colour", "pen colour", "brush colour", "swap"] };

pub fn all_dares() -> Vec<&'static DareDef> {
    let mut v: Vec<&DareDef> = DARES.iter().collect();
    v.push(&COLOUR_ROULETTE);
    v
}

pub fn dare_by_id(id: &str) -> Option<&'static DareDef> {
    all_dares().into_iter().find(|d| d.id == id)
}

/// `dare.flip` becomes `flip`, for command ids.
pub fn short_id(id: &str) -> &str {
    id.strip_prefix("dare.").unwrap_or(id)
}

/// How long a lasting dare lasts, in milliseconds. `factor` shortens or stretches one dare against the streamer's choice.
pub fn dare_ms(factor: f64, length: Option<&str>) -> f64 {
    let base = match length {
        Some("short") => 15.0,
        Some("long") => 60.0,
        _ => 30.0,
    };
    ((base * factor).round() * 1000.0).max(2000.0)
}

pub const CHALLENGES: [&str; 10] = [
    "Draw the next thing with your eyes closed.",
    "Draw with your other hand.",
    "Only straight lines for a bit.",
    "Whatever you draw next, it is a cat.",
    "One colour only, until this goes.",
    "Draw the next line without lifting the pen.",
    "Give it a silly name and say it out loud.",
    "Add a hat to whatever is there.",
    "Draw something that is not looking at you.",
    "Make it spooky. Then make it cute.",
];

pub const MESSAGE_MAX: usize = 80;

/// What a viewer's words become: the text of a `{ text }` body or a plain string, on one line, with nothing odd in it.
pub fn clean_message(raw: &Value) -> Option<String> {
    let v = match raw {
        Value::String(s) => s.as_str(),
        Value::Object(o) => o.get("text").and_then(Value::as_str)?,
        _ => return None,
    };
    let odd = crate::text::tidy_str(v, usize::MAX);
    // `tidy_str` trims and cuts by code points; the message is cut by UTF-16 units.
    let text = odd;
    (!text.is_empty()).then(|| slice_utf16(&text, MESSAGE_MAX))
}

/// What a challenge or countdown may be given: nothing, or words. `Err(())` for anything else.
pub fn clean_challenge(raw: &Value) -> Result<Option<String>, ()> {
    match raw {
        Value::Null => Ok(None),
        Value::Object(o) if !o.contains_key("text") => Ok(None),
        // An array is an object that has no `text`.
        Value::Array(_) => Ok(None),
        _ => clean_message(raw).map(Some).ok_or(()),
    }
}

pub const COUNTDOWN_MIN: f64 = 5.0;
pub const COUNTDOWN_MAX: f64 = 120.0;

/// `{ "seconds": 30, "text": "Draw a face" }`, both optional. Seconds are held to 5 up to 120.
pub fn clean_countdown(raw: &Value) -> Result<(Option<String>, Option<u32>), ()> {
    match raw {
        Value::Null => Ok((None, None)),
        Value::String(_) => clean_challenge(raw).map(|t| (t, None)),
        Value::Object(o) => {
            let mut text = None;
            if let Some(t) = o.get("text") {
                text = Some(clean_message(&json!({"text": t})).ok_or(())?);
            }
            let mut seconds = None;
            if let Some(s) = o.get("seconds") {
                let s = s.as_f64().filter(|f| f.is_finite()).ok_or(())?;
                seconds = Some(COUNTDOWN_MAX.min(COUNTDOWN_MIN.max((s + 0.5).floor())) as u32);
            }
            Ok((text, seconds))
        }
        _ => Err(()),
    }
}

// ---------------------------------------------------------------- shapes

pub type Rng<'a> = &'a mut dyn FnMut() -> f64;

/// A small seedable random source (mulberry32), so tests get the same shapes every time.
pub fn seeded(seed: u32) -> impl FnMut() -> f64 {
    let mut a = seed;
    move || {
        a = a.wrapping_add(0x6d2b_79f5);
        let mut t = a;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}

/// Bright, friendly colours for what a dare drops in.
pub const GIFT_COLOURS: [&str; 8] = ["#ff5d73", "#ffb627", "#3ddc97", "#4cc9f0", "#b980f0", "#ff8fab", "#ffd23f", "#2ec4b6"];
pub const EXT_KEY: &str = "stream-dares";
/// The most gift layers a drawing may hold at once.
pub const MAX_GIFTS: usize = 6;
const KAPPA: f64 = 0.5522847498;

fn between(rng: Rng, lo: f64, hi: f64) -> f64 {
    lo + rng() * (hi - lo)
}

fn pick<'a, T>(rng: Rng, list: &'a [T]) -> &'a T {
    &list[(rng() * list.len() as f64).floor() as usize % list.len()]
}

fn pt(x: f64, y: f64) -> Value {
    json!({"x": x, "y": y})
}

fn point(x: f64, y: f64, c1: (f64, f64), c2: (f64, f64)) -> Value {
    json!({"x": x, "y": y, "c1": pt(c1.0, c1.1), "c2": pt(c2.0, c2.1)})
}

/// A circle or ellipse as four curves.
pub fn ellipse_path(cx: f64, cy: f64, rx: f64, ry: f64) -> Value {
    let kx = KAPPA * rx;
    let ky = KAPPA * ry;
    json!({"closed": true, "points": [
        point(cx + rx, cy, (cx + kx, cy - ry), (cx + rx, cy - ky)),
        point(cx, cy + ry, (cx + rx, cy + ky), (cx + kx, cy + ry)),
        point(cx - rx, cy, (cx - kx, cy + ry), (cx - rx, cy + ky)),
        point(cx, cy - ry, (cx - rx, cy - ky), (cx - kx, cy - ry)),
    ]})
}

/// A smooth closed curve through the points (Catmull-Rom turned into curves).
pub fn smooth_closed(pts: &[(f64, f64)]) -> Value {
    let n = pts.len() as i64;
    let at = |i: i64| pts[(((i % n) + n) % n) as usize];
    let out: Vec<Value> = pts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let i = i as i64;
            let (prev, next, pp) = (at(i - 1), at(i + 1), at(i - 2));
            point(p.0, p.1, (prev.0 + (p.0 - pp.0) / 6.0, prev.1 + (p.1 - pp.1) / 6.0), (p.0 - (next.0 - prev.0) / 6.0, p.1 - (next.1 - prev.1) / 6.0))
        })
        .collect();
    json!({"closed": true, "points": out})
}

/// A lumpy round blob: `lumps` points round a circle, each pushed in or out a little.
pub fn blob_path(cx: f64, cy: f64, r: f64, rng: Rng, lumps: usize, wobble: f64) -> Value {
    let mut pts = vec![];
    let turn = rng() * std::f64::consts::PI * 2.0;
    for i in 0..lumps {
        let a = turn + (i as f64 * std::f64::consts::PI * 2.0) / lumps as f64;
        let rr = r * (1.0 + (rng() - 0.5) * 2.0 * wobble);
        pts.push((cx + a.cos() * rr, cy + a.sin() * rr));
    }
    smooth_closed(&pts)
}

fn plain_points(pts: Vec<(f64, f64)>) -> Value {
    json!({"closed": true, "points": pts.into_iter().map(|p| pt(p.0, p.1)).collect::<Vec<_>>()})
}

/// A star with straight points.
pub fn star_path(cx: f64, cy: f64, r: f64, points: usize, inner: f64, turn: f64) -> Value {
    let pts = (0..points * 2)
        .map(|i| {
            let a = turn + (i as f64 * std::f64::consts::PI) / points as f64;
            let rr = if i % 2 == 1 { r * inner } else { r };
            (cx + a.cos() * rr, cy + a.sin() * rr)
        })
        .collect();
    plain_points(pts)
}

/// A heart, sampled finely enough to look smooth at any size a dare uses.
pub fn heart_path(cx: f64, cy: f64, r: f64) -> Value {
    let steps = 36;
    let pts = (0..steps)
        .map(|i| {
            let t = (i as f64 / steps as f64) * std::f64::consts::PI * 2.0;
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            (cx + (x / 17.0) * r, cy - (y / 17.0) * r)
        })
        .collect();
    plain_points(pts)
}

pub fn triangle_path(cx: f64, cy: f64, r: f64, turn: f64) -> Value {
    let pts = (0..3).map(|i| (cx + (turn + (i as f64 * 2.0 * std::f64::consts::PI) / 3.0).cos() * r, cy + (turn + (i as f64 * 2.0 * std::f64::consts::PI) / 3.0).sin() * r)).collect();
    plain_points(pts)
}

fn solid(paths: Vec<Value>, fill: &str, opacity: f64, stroke: Option<(&str, f64)>, group: Option<&str>) -> Value {
    let mut o = serde_json::Map::new();
    o.insert("id".into(), json!(uid("s")));
    o.insert("type".into(), json!("path"));
    o.insert("paths".into(), Value::Array(paths));
    o.insert("fill".into(), json!(fill));
    o.insert("stroke".into(), match stroke {
        Some((c, w)) => json!({"color": c, "width": w, "join": "round", "cap": "round"}),
        None => Value::Null,
    });
    o.insert("opacity".into(), json!(opacity));
    if let Some(g) = group {
        o.insert("group".into(), json!(g));
    }
    Value::Object(o)
}

fn spot(w: f64, h: f64, rng: Rng, margin: f64) -> (f64, f64) {
    (between(rng, margin, margin.max(w - margin)), between(rng, margin, margin.max(h - margin)))
}

/// Googly eyes: two white eyes with black outlines and a pupil each, looking somewhere.
pub fn googly_shapes(w: f64, h: f64, rng: Rng) -> Vec<Value> {
    let u = w.min(h);
    let r = u * between(rng, 0.045, 0.075);
    let gap = r * 2.5;
    let c = spot(w, h, rng, r * 3.0);
    let group = uid("g");
    let ink = 1f64.max(r * 0.14);
    let mut out = vec![];
    let look = rng() * std::f64::consts::PI * 2.0;
    for dx in [-gap / 2.0, gap / 2.0] {
        out.push(solid(vec![ellipse_path(c.0 + dx, c.1, r, r)], "#ffffff", 1.0, Some(("#1b1b1b", ink)), Some(&group)));
        let pr = r * 0.45;
        let off = r * 0.4;
        out.push(solid(vec![ellipse_path(c.0 + dx + look.cos() * off, c.1 + look.sin() * off, pr, pr)], "#1b1b1b", 1.0, None, Some(&group)));
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropKind {
    Star,
    Heart,
    Blob,
    Triangle,
}

pub const DROP_KINDS: [DropKind; 4] = [DropKind::Star, DropKind::Heart, DropKind::Blob, DropKind::Triangle];

/// One friendly shape in a bright colour, with a soft outline.
pub fn drop_shape(w: f64, h: f64, rng: Rng, kind: Option<DropKind>) -> Vec<Value> {
    let kind = kind.unwrap_or_else(|| *pick(rng, &DROP_KINDS));
    let u = w.min(h);
    let r = u * between(rng, 0.07, 0.12);
    let c = spot(w, h, rng, r * 1.4);
    let colour = *pick(rng, &GIFT_COLOURS);
    let path = match kind {
        DropKind::Star => star_path(c.0, c.1, r, 5, 0.45, -std::f64::consts::FRAC_PI_2 + between(rng, -0.4, 0.4)),
        DropKind::Heart => heart_path(c.0, c.1, r),
        DropKind::Triangle => triangle_path(c.0, c.1, r, between(rng, 0.0, std::f64::consts::PI * 2.0)),
        DropKind::Blob => blob_path(c.0, c.1, r, rng, 8, 0.28),
    };
    vec![solid(vec![path], colour, 1.0, Some(("#1b1b1b", 1f64.max(r * 0.08))), None)]
}

/// A paint splat: one big lumpy blob and a spray of drops round it, a little see-through.
pub fn splat_shapes(w: f64, h: f64, rng: Rng) -> Vec<Value> {
    let u = w.min(h);
    let r = u * between(rng, 0.06, 0.1);
    let c = spot(w, h, rng, r * 2.2);
    let colour = *pick(rng, &GIFT_COLOURS);
    let group = uid("g");
    let mut out = vec![solid(vec![blob_path(c.0, c.1, r, rng, 9, 0.22)], colour, 0.85, None, Some(&group))];
    let drops = 7 + (rng() * 6.0).floor() as usize;
    for _ in 0..drops {
        let a = rng() * std::f64::consts::PI * 2.0;
        let d = r * between(rng, 1.2, 2.1);
        let dr = r * between(rng, 0.08, 0.25);
        out.push(solid(vec![blob_path(c.0 + a.cos() * d, c.1 + a.sin() * d, dr, rng, 6, 0.2)], colour, 0.85, None, Some(&group)));
    }
    out
}

// ---------------------------------------------------------------- gift layers

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiftRefusal {
    InsideSymbol,
    SharedLayers,
    TooMany,
}

impl GiftRefusal {
    pub fn words(self) -> &'static str {
        match self {
            GiftRefusal::InsideSymbol => "A dare waited: you are editing a symbol, so nothing was dropped in.",
            GiftRefusal::SharedLayers => "A dare waited: this drawing shares its layers between boards, so nothing was dropped in.",
            GiftRefusal::TooMany => "A dare waited: there are already plenty of audience gifts. Delete a few layers first.",
        }
    }
}

pub fn is_gift(layer: &Value) -> bool {
    layer.get("ext").and_then(|e| e.get(EXT_KEY)).is_some_and(|v| !v.is_null() && *v != json!(false))
}

pub fn gift_count(doc: &Value) -> usize {
    doc.get("layers").and_then(Value::as_array).map_or(0, |l| l.iter().filter(|l| is_gift(l)).count())
}

/// Whether a gift layer can be added right now, and why not.
pub fn gift_problem(doc: &Value) -> Option<GiftRefusal> {
    if doc.get("editing").and_then(Value::as_array).is_some_and(|e| !e.is_empty()) {
        return Some(GiftRefusal::InsideSymbol);
    }
    if doc.get("sharedLayers").is_some_and(|s| !s.is_null() && *s != json!(false)) {
        return Some(GiftRefusal::SharedLayers);
    }
    (gift_count(doc) >= MAX_GIFTS).then_some(GiftRefusal::TooMany)
}

/// A new layer on top holding `shapes`, and the drawing it uses, as `(layer, drawing)`. Nothing existing is changed.
pub fn gift_layer(doc: &Value, name: &str, shapes: Vec<Value>) -> (Value, Value) {
    let mut layer = fl_doc::doc::new_vector_layer(name);
    layer["ext"] = json!({ EXT_KEY: {"gift": true} });
    let drawing = json!({"id": uid("v"), "kind": "vector", "shapes": shapes});
    let length = doc.get("length").and_then(Value::as_f64).unwrap_or(1.0).max(1.0);
    layer["cels"] = json!([{"id": uid("c"), "start": 0, "length": length, "drawingId": drawing["id"]}]);
    (layer, drawing)
}

/// Whitespace-only text is nothing to show.
pub fn is_blank(s: &str) -> bool {
    s.chars().all(is_js_space)
}

// ---------------------------------------------------------------- wobble and nudge

/// How far a wobble may move any point, as a share of the shorter side of the stage. Kept small so the line stays itself.
pub const WOBBLE_SHARE: f64 = 0.015;
/// How far a nudge moves a drawing, as a share of the shorter side of the stage.
pub const NUDGE_SHARE: f64 = 0.03;

fn unit(w: f64, h: f64) -> f64 {
    w.min(h)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WobbleSetup {
    pub amp: f64,
    /// Radians per document pixel.
    pub freq: f64,
    pub phase_x: f64,
    pub phase_y: f64,
}

pub fn wobble_setup(w: f64, h: f64, rng: Rng) -> WobbleSetup {
    let u = unit(w, h);
    let amp = u * WOBBLE_SHARE;
    let freq = (std::f64::consts::PI * 2.0) / (u * between(rng, 0.18, 0.3));
    let phase_x = rng() * std::f64::consts::PI * 2.0;
    let phase_y = rng() * std::f64::consts::PI * 2.0;
    WobbleSetup { amp, freq, phase_x, phase_y }
}

/// Where a point goes. A smooth ripple: neighbours move together, so lines stay smooth and nothing tears.
pub fn wobble_point(x: f64, y: f64, s: &WobbleSetup) -> (f64, f64) {
    (x + (y * s.freq + s.phase_x).sin() * s.amp, y + (x * s.freq + s.phase_y).sin() * s.amp)
}

fn move_xy(p: Option<&mut Value>, s: &WobbleSetup) {
    let Some(o) = p.and_then(Value::as_object_mut) else { return };
    let (Some(x), Some(y)) = (o.get("x").and_then(Value::as_f64), o.get("y").and_then(Value::as_f64)) else { return };
    let (nx, ny) = wobble_point(x, y, s);
    o.insert("x".into(), json!(nx));
    o.insert("y".into(), json!(ny));
}

/// Ripples every stroke and path in a vector drawing. Text, symbols and particles are left as they are. Returns how many shapes moved.
pub fn wobble_shapes(shapes: &mut [Value], s: &WobbleSetup) -> usize {
    let mut moved = 0;
    for sh in shapes {
        match sh.get("type").and_then(Value::as_str) {
            Some("stroke") => {
                if let Some(pts) = sh.get_mut("points").and_then(Value::as_array_mut) {
                    for p in pts {
                        move_xy(Some(p), s);
                    }
                }
                moved += 1;
            }
            Some("path") | Some("fill") => {
                if let Some(paths) = sh.get_mut("paths").and_then(Value::as_array_mut) {
                    for sp in paths {
                        let Some(pts) = sp.get_mut("points").and_then(Value::as_array_mut) else { continue };
                        for p in pts {
                            move_xy(Some(p), s);
                            move_xy(p.get_mut("c1"), s);
                            move_xy(p.get_mut("c2"), s);
                        }
                    }
                }
                moved += 1;
            }
            _ => {}
        }
        // (An odd shape with no list to walk would throw in today's; a document never has one.)
    }
    moved
}

fn layer_by_id<'a>(doc: &'a Value, id: Option<&str>) -> Option<&'a Value> {
    let id = id?;
    doc.get("layers")?.as_array()?.iter().find(|l| l.get("id").and_then(Value::as_str) == Some(id))
}

fn truthy(v: Option<&Value>) -> bool {
    fl_doc::jv::truthy(v)
}

/// Whether a wobble has something it may move: a visible, unlocked, ordinary drawing layer holding a vector drawing with shapes at this
/// frame. The drawing's id, or none.
pub fn wobble_target(doc: &Value, layer_id: Option<&str>, frame: f64) -> Option<String> {
    let layer = layer_by_id(doc, layer_id)?;
    if layer.get("kind").and_then(Value::as_str) != Some("vector") || truthy(layer.get("locked")) || !truthy(layer.get("visible")) || truthy(layer.get("rig")) {
        return None;
    }
    let cel = &layer["cels"].as_array()?[fl_doc::doc::cel_at(layer, frame)?];
    let drawing_id = cel.get("drawingId")?.as_str()?;
    let d = fl_format::packed::drawing(doc, drawing_id)?;
    if d.get("kind").and_then(Value::as_str) != Some("vector") {
        return None;
    }
    let has = d.get("shapes")?.as_array()?.iter().any(|s| matches!(s.get("type").and_then(Value::as_str), Some("stroke") | Some("path") | Some("fill")));
    has.then(|| drawing_id.to_string())
}

/// What a nudge moves: a layer and its key.
#[derive(Clone, Debug, PartialEq)]
pub struct NudgeTarget {
    pub layer_id: String,
    pub cel_id: String,
}

/// Whether a nudge has something to move: a visible, unlocked layer whose kind can carry an offset, with a drawing at this frame.
pub fn nudge_target(doc: &Value, layer_id: Option<&str>, frame: f64) -> Option<NudgeTarget> {
    let layer = layer_by_id(doc, layer_id)?;
    if truthy(layer.get("locked")) || !truthy(layer.get("visible")) || !fl_doc::offset::can_offset(layer) {
        return None;
    }
    let cel = &layer["cels"].as_array()?[fl_doc::doc::cel_at(layer, frame)?];
    Some(NudgeTarget { layer_id: layer.get("id")?.as_str()?.to_string(), cel_id: cel.get("id").and_then(Value::as_str).unwrap_or_default().to_string() })
}

/// A nudge, in document pixels: a small step in a random direction.
pub fn nudge_step(w: f64, h: f64, rng: Rng) -> (f64, f64) {
    let a = rng() * std::f64::consts::PI * 2.0;
    let d = unit(w, h) * NUDGE_SHARE;
    // `Math.round`: halves go up.
    let round = |v: f64| (v + 0.5).floor();
    (round(a.cos() * d), round(a.sin() * d))
}

/// Moves the drawing on a key by `step`, as a key offset (the drawing itself is not redrawn or changed). Changes the layer in place.
pub fn apply_nudge(layer: &mut Value, cel_id: &str, step: (f64, f64)) -> bool {
    use fl_doc::offset::{Offset, add_offsets, can_offset, offset_of, snap_offset};
    if !can_offset(layer) {
        return false;
    }
    let px = if layer.get("kind").and_then(Value::as_str) == Some("pixel") { layer.get("pixelSize").and_then(Value::as_f64).unwrap_or(1.0) } else { 1.0 };
    let Some(cel) = layer.get_mut("cels").and_then(Value::as_array_mut).and_then(|c| c.iter_mut().find(|c| c.get("id").and_then(Value::as_str) == Some(cel_id))) else { return false };
    let next = snap_offset(add_offsets(offset_of(Some(cel)), Some(Offset { x: step.0, y: step.1 })), px);
    let Some(o) = cel.as_object_mut() else { return false };
    match next {
        Some(n) => {
            o.insert("offset".into(), json!({"x": n.x, "y": n.y}));
        }
        None => {
            o.remove("offset");
        }
    }
    true
}

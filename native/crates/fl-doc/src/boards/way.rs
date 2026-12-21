//! The four ways to build a sprite, and moving between them (`src/pixel/way.ts`): picture, animation, frames on boards, sprites on a
//! sheet. The way is kept in `sprite.way`; when it is missing, or no longer matches the file, it is worked out from the document, so old
//! files open unchanged. Held to goldens from today's TypeScript (`goldens/pixelrest2/ways.json.gz`).

use super::{content_of, del_key, ensure_artboards, gap_for, plural, prune_drawings, set_key, shared, size_of};
use crate::doc::{uid, BlobCopy};
use crate::jv::{f, f_or, has, list, num, s, s_or_empty};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// Frames a one-picture sprite gets when it is made to move (`START_FRAMES.animation`).
pub const ANIMATION_FRAMES: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Picture,
    Animation,
    Boards,
    Sheet,
}

impl Way {
    pub const ALL: [Way; 4] = [Way::Picture, Way::Animation, Way::Boards, Way::Sheet];

    pub fn id(self) -> &'static str {
        match self {
            Way::Picture => "picture",
            Way::Animation => "animation",
            Way::Boards => "boards",
            Way::Sheet => "sheet",
        }
    }

    pub fn of(s: &str) -> Option<Way> {
        Way::ALL.into_iter().find(|w| w.id() == s)
    }

    /// The plain name first, then the industry term, then a sentence.
    pub fn name(self) -> &'static str {
        match self {
            Way::Picture => "One picture",
            Way::Animation => "An animation",
            Way::Boards => "Frames on boards",
            Way::Sheet => "Sprites on a sheet",
        }
    }

    pub fn term(self) -> &'static str {
        match self {
            Way::Picture => "single-image sprite",
            Way::Animation => "timeline frames",
            Way::Boards => "artboards as frames",
            Way::Sheet => "artboards as sprites",
        }
    }
}

/// What a conversion did: a sentence to say, or the reason it could not.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Ok(String),
    Problem(String),
}

fn fail(m: impl Into<String>) -> Change {
    Change::Problem(m.into())
}

fn ok(m: impl Into<String>) -> Change {
    Change::Ok(m.into())
}

/// `isPixelDoc`: there is pixel art, and nothing on the layers that is a drawing of shapes.
pub fn is_pixel_doc(doc: &Value) -> bool {
    let mut pixel = 0;
    for l in list(doc, "layers") {
        match s(l, "kind") {
            Some("pixel") => pixel += 1,
            Some("vector") if !has(l, "reference") && !has(l, "rig") => return false,
            _ => {}
        }
    }
    pixel > 0
}

/// `boardCount`: how many boards the file has (a file with none has one).
pub fn board_count(doc: &Value) -> usize {
    list(doc, "artboards").len().max(1)
}

/// The length of every board, in order.
pub fn board_lengths(doc: &Value) -> Vec<f64> {
    let boards = list(doc, "artboards");
    if boards.is_empty() {
        return vec![f(doc, "length")];
    }
    boards.iter().map(|a| a.get("content").filter(|c| c.is_object()).map(|c| f(c, "length")).unwrap_or_else(|| f(doc, "length"))).collect()
}

/// The length of the timeline in all: the whole timeline of every board added up.
pub fn total_frames(doc: &Value) -> f64 {
    board_lengths(doc).iter().sum()
}

fn generic_name(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    ["frame", "board", "artboard"].iter().any(|p| n.strip_prefix(p).is_some_and(|rest| {
        let digits = rest.trim_start();
        !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
    }))
}

/// What a document looks like it is: one board is a picture (one frame) or an animation (more); several boards are frames on boards when
/// every one is a single frame with a plain name (Frame 3, Board 2), else sprites on a sheet.
pub fn infer_way(doc: &Value) -> Way {
    if board_count(doc) <= 1 {
        return if f(doc, "length") > 1.0 { Way::Animation } else { Way::Picture };
    }
    let generic = list(doc, "artboards").iter().all(|a| generic_name(s_or_empty(a, "name")));
    if generic && board_lengths(doc).iter().all(|l| *l <= 1.0) { Way::Boards } else { Way::Sheet }
}

fn holds(doc: &Value, way: Way) -> bool {
    let boards = board_count(doc);
    match way {
        Way::Picture => boards <= 1 && f(doc, "length") <= 1.0,
        Way::Animation => boards <= 1,
        _ => true,
    }
}

/// The way this sprite is built: what the file says while it is true, else worked out from what is in it.
pub fn way_of(doc: &Value) -> Way {
    match doc.get("sprite").and_then(|s| s.get("way")).and_then(Value::as_str).and_then(Way::of) {
        Some(w) if holds(doc, w) => w,
        _ => infer_way(doc),
    }
}

/// What the mode chip says: "One picture", "Animation, 23 frames", "Frames on boards", "Sprites on a sheet".
pub fn chip_label(doc: &Value) -> String {
    let way = way_of(doc);
    if way == Way::Animation {
        let n = f(doc, "length");
        return format!("Animation, {} frame{}", n, if n == 1.0 { "" } else { "s" });
    }
    way.name().to_string()
}

fn only_pixel_layers(layers: &[Value]) -> bool {
    layers.iter().all(|l| s(l, "kind") == Some("pixel"))
}

fn cel_at(l: &Value, frame: f64) -> Option<&Value> {
    list(l, "cels").iter().find(|c| frame >= f(c, "start") && frame < f(c, "start") + f(c, "length"))
}

fn set_way(d: &mut Value, way: Way) {
    set_key(d, "sprite", json!({"way": way.id()}));
}

fn idle_clip(end: f64) -> Value {
    json!({"id": uid("q"), "name": "idle", "start": num(0.0), "end": num(end), "loop": true})
}

/// Timeline frames to boards: each frame becomes a board, side by side, named Frame 1, Frame 2 and so on.
pub fn frames_to_boards(d: &mut Value, copies: &mut Vec<BlobCopy>) -> Change {
    if !list(d, "editing").is_empty() {
        return fail("Leave the symbol you are editing first.");
    }
    if board_count(d) > 1 {
        return fail("This sprite already has boards.");
    }
    if !only_pixel_layers(list(d, "layers")) {
        return fail("Only pixel layers can be split into boards. This sprite has other kinds of layer.");
    }
    let n = f(d, "length").max(1.0) as usize;
    set_way(d, Way::Boards);
    set_key(d, "sharedLayers", Value::Bool(true));
    if n < 2 {
        ensure_artboards(d);
        d["artboards"][0]["name"] = json!("Frame 1");
        return ok("It has one frame, so it is one board for now. Add boards for more frames.");
    }
    ensure_artboards(d);
    let first = list(d, "artboards")[0].clone();
    let w = f(d, "width");
    let gap = gap_for(w);
    // One stack of layers for every board: each board keeps only the picture it has on each layer.
    let layers = list(d, "layers").to_vec();
    let mut made: Vec<Value> = Vec::new();
    for fr in 1..n {
        let mut cels = Map::new();
        for l in &layers {
            let Some(c) = cel_at(l, fr as f64) else { continue };
            let Some(src) = fl_format::packed::drawing_cloned(d, s_or_empty(c, "drawingId")) else { continue };
            let nid = uid(&s_or_empty(&src, "id").chars().next().map(String::from).unwrap_or_else(|| "p".into()));
            let copy = super::copy_drawing_as(&src, &nid, copies);
            d["drawings"][&nid] = copy;
            cels.insert(s_or_empty(l, "id").to_string(), json!([{"id": uid("c"), "start": num(0.0), "length": num(1.0), "drawingId": nid}]));
        }
        made.push(json!({"width": d["width"], "height": d["height"], "background": d["background"], "length": num(1.0), "layers": [], "cels": Value::Object(cels), "clips": [], "markers": []}));
    }
    // The open board keeps frame 1: its cels are cut down to the one that shows then.
    let cut: Vec<Value> = layers
        .iter()
        .map(|l| {
            let cels = match cel_at(l, 0.0) {
                Some(c) => json!([{"id": c["id"], "start": num(0.0), "length": num(1.0), "drawingId": c["drawingId"]}]),
                None => json!([]),
            };
            let mut l = l.clone();
            set_key(&mut l, "cels", cels);
            l
        })
        .collect();
    set_key(d, "layers", Value::Array(cut));
    set_key(d, "length", num(1.0));
    set_key(d, "clips", json!([]));
    set_key(d, "markers", json!([]));
    for k in ["inOut", "flow"] {
        del_key(d, k);
    }
    d["artboards"][0]["name"] = json!("Frame 1");
    let (fx, fy) = (f(&first, "x"), f(&first, "y"));
    for (i, content) in made.into_iter().enumerate() {
        let b = json!({"id": uid("ab"), "name": format!("Frame {}", i + 2), "x": num(fx + (i + 1) as f64 * (w + gap)), "y": num(fy), "content": content});
        d["artboards"].as_array_mut().expect("boards").push(b);
    }
    prune_drawings(d);
    ok(format!("{} became {}.", plural(n, "frame"), plural(n, "board")))
}

/// Boards to timeline frames: each board becomes frames on one timeline, in order. Layers are matched by name.
pub fn boards_to_frames(d: &mut Value) -> Change {
    if !list(d, "editing").is_empty() {
        return fail("Leave the symbol you are editing first.");
    }
    let boards = list(d, "artboards").to_vec();
    let from_sheet = way_of(d) == Way::Sheet;
    if boards.len() < 2 {
        for k in ["artboards", "activeArtboard", "boardFolders", "sharedLayers"] {
            del_key(d, k);
        }
        set_way(d, Way::Animation);
        return ok("It is one board, so it is one animation already.");
    }
    if boards.iter().any(|a| has(a, "variationOf")) {
        return fail("Some boards are variations (linked copies). Detach them first, then try again.");
    }
    let items: Vec<(Value, Value)> = boards.iter().map(|a| (a.clone(), content_of(d, s_or_empty(a, "id")).unwrap_or(Value::Null))).collect();
    let base = &items[0];
    for (a, c) in &items {
        if !only_pixel_layers(list(c, "layers")) {
            return fail(format!("{} has layers that are not pixel layers, so its frames cannot go on a timeline.", s_or_empty(a, "name")));
        }
        if f(c, "width") != f(&base.1, "width") || f(c, "height") != f(&base.1, "height") {
            let (bw, bh) = size_of(d, &base.0);
            return fail(format!("{} is a different size ({} x {}) from {} ({} x {}). Frames on one timeline must all be the same size.", s_or_empty(a, "name"), crate::jv::to_fixed(f(c, "width"), 0), crate::jv::to_fixed(f(c, "height"), 0), s_or_empty(&base.0, "name"), crate::jv::to_fixed(bw, 0), crate::jv::to_fixed(bh, 0)));
        }
    }
    let shared = has(d, "sharedLayers");
    let mut merged: Vec<Value> = Vec::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    let mut clips: Vec<Value> = Vec::new();
    let mut markers: Vec<Value> = Vec::new();
    let mut offset = 0.0;
    for (a, c) in &items {
        let mut used: HashMap<String, usize> = HashMap::new();
        for l in list(c, "layers") {
            let k0 = s_or_empty(l, "name").trim().to_lowercase();
            let nth = used.entry(k0.clone()).or_insert(0);
            *nth += 1;
            // On one shared stack the same layer has the same id on every board.
            let key = if shared { s_or_empty(l, "id").to_string() } else { format!("{k0}#{nth}") };
            let ti = match by_name.get(&key) {
                Some(&i) => {
                    if f_or(&merged[i], "pixelSize", 1.0) != f_or(l, "pixelSize", 1.0) {
                        return fail(format!("The layer \"{}\" has a different pixel size on {}, so the frames would not line up.", s_or_empty(l, "name"), s_or_empty(a, "name")));
                    }
                    i
                }
                None => {
                    let mut t = l.clone();
                    set_key(&mut t, "cels", json!([]));
                    merged.push(t);
                    by_name.insert(key, merged.len() - 1);
                    merged.len() - 1
                }
            };
            for cel in list(l, "cels") {
                let mut cel = cel.clone();
                let v = f(&cel, "start") + offset;
                set_key(&mut cel, "start", num(v));
                merged[ti]["cels"].as_array_mut().expect("cels").push(cel);
            }
        }
        // Clips and markers come along; a board of several frames with no clip of its own gets one named after it.
        for cl in list(c, "clips") {
            let mut cl = cl.clone();
            let (a0, a1) = (f(&cl, "start") + offset, f(&cl, "end") + offset);
            set_key(&mut cl, "start", num(a0));
            set_key(&mut cl, "end", num(a1));
            clips.push(cl);
        }
        let len = f(c, "length");
        if list(c, "clips").is_empty() && (from_sheet || len > 1.0) {
            clips.push(json!({"id": uid("q"), "name": s_or_empty(a, "name"), "start": num(offset), "end": num(offset + len - 1.0), "loop": true}));
        }
        for m in list(c, "markers") {
            let mut m = m.clone();
            let v = f(&m, "frame") + offset;
            set_key(&mut m, "frame", num(v));
            markers.push(m);
        }
        offset += len;
    }
    for l in &mut merged {
        if let Some(cels) = l["cels"].as_array_mut() {
            cels.sort_by(|x, y| f(x, "start").partial_cmp(&f(y, "start")).unwrap_or(std::cmp::Ordering::Equal));
        }
    }
    let base_c = &base.1;
    set_key(d, "width", base_c["width"].clone());
    set_key(d, "height", base_c["height"].clone());
    set_key(d, "background", base_c["background"].clone());
    set_key(d, "layers", Value::Array(merged));
    set_key(d, "length", num(offset.max(1.0)));
    set_key(d, "clips", Value::Array(clips));
    set_key(d, "markers", Value::Array(markers));
    for k in ["flow", "audio", "inOut"] {
        del_key(d, k);
    }
    for k in ["guides", "perspective"] {
        match base_c.get(k).filter(|v| !v.is_null()) {
            Some(v) => set_key(d, k, v.clone()),
            None => del_key(d, k),
        }
    }
    for k in ["artboards", "activeArtboard", "boardFolders", "sharedLayers"] {
        del_key(d, k);
    }
    set_way(d, Way::Animation);
    prune_drawings(d);
    ok(format!("{} became {} on the timeline.", plural(boards.len(), "board"), plural(f(d, "length") as usize, "frame")))
}

/// Moves a sprite to another way. Changes the document it is given; says what happened or why it cannot.
pub fn convert_way(d: &mut Value, to: Way, copies: &mut Vec<BlobCopy>) -> Change {
    let from = way_of(d);
    if from == to {
        set_way(d, to);
        return ok("It was already built that way.");
    }
    let boards = board_count(d);
    // A lone board has nothing to share its layers with.
    if boards == 1 && to != Way::Boards {
        del_key(d, "sharedLayers");
    }
    let length = f(d, "length");
    match to {
        Way::Picture => {
            if boards > 1 {
                return fail(format!("This sprite has {boards} boards. A single picture is one board with one frame, so take the boards away first, or pick Frames on boards or Sprites on a sheet."));
            }
            if length > 1.0 {
                return fail(format!("This sprite has {length} frames. A single picture has just one, so pick An animation, or delete the extra frames first."));
            }
            set_way(d, Way::Picture);
            ok("One picture.")
        }
        Way::Animation => {
            if boards > 1 {
                return boards_to_frames(d);
            }
            if length < ANIMATION_FRAMES && from == Way::Picture {
                // Make it move: room for a few frames, and the first move named.
                set_key(d, "length", num(ANIMATION_FRAMES));
                if list(d, "clips").is_empty() {
                    let clip = idle_clip(ANIMATION_FRAMES - 1.0);
                    d["clips"].as_array_mut().expect("clips").push(clip);
                }
            }
            set_way(d, Way::Animation);
            ok(format!("Now it has {} on the timeline.", plural(f(d, "length") as usize, "frame")))
        }
        Way::Boards => {
            if boards == 1 && length > 1.0 {
                return frames_to_boards(d, copies);
            }
            set_way(d, Way::Boards);
            if boards == 1 {
                // Boards added from here on share these layers.
                set_key(d, "sharedLayers", Value::Bool(true));
                return ok("Add a board for each frame.");
            }
            // Sprites on a sheet to frames on boards: the boards stay as they are and now play in order.
            ok("The boards now play in order as frames of one sprite.")
        }
        Way::Sheet => {
            // Sprites on a sheet each have layers of their own.
            if has(d, "sharedLayers") {
                shared::unshare_layers(d);
            }
            set_way(d, Way::Sheet);
            ok(if boards == 1 { "Add a board for each sprite." } else { "Each board is now a sprite of its own." })
        }
    }
}

/// What choosing a way does to this sprite, for the "Change how this sprite is built" window.
#[derive(Clone, Debug, PartialEq)]
pub struct WayChoice {
    pub way: Way,
    pub detail: String,
    /// Why it cannot be chosen now, when it cannot.
    pub off: Option<String>,
    /// This is how the sprite is built now.
    pub current: bool,
}

pub fn way_choices(doc: &Value) -> Vec<WayChoice> {
    let from = way_of(doc);
    let boards = board_count(doc);
    let length = f(doc, "length");
    Way::ALL
        .into_iter()
        .map(|w| {
            let detail = if w == from {
                "How it is built now.".to_string()
            } else {
                match w {
                    Way::Picture => "One board, one frame. Nothing else changes.".to_string(),
                    Way::Animation if boards > 1 => format!("The {boards} boards become frames on one timeline, in order. Layers are matched by name."),
                    Way::Animation => "Frames live on the timeline. A picture gets room for four frames.".to_string(),
                    Way::Boards if boards == 1 && length > 1.0 => format!("Each of the {length} frames becomes its own board, side by side. Clips are not kept."),
                    Way::Boards => "Each frame has its own board. They play in order.".to_string(),
                    Way::Sheet => "Each board is a sprite of its own, and they pack onto one sheet.".to_string(),
                }
            };
            let off = (w != from).then(|| {
                let mut dry = doc.clone();
                match convert_way(&mut dry, w, &mut Vec::new()) {
                    Change::Problem(p) => Some(p),
                    Change::Ok(_) => None,
                }
            });
            WayChoice { way: w, detail, off: off.flatten(), current: w == from }
        })
        .collect()
}


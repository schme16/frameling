//! Slices: named rectangles on a pixel layer, with an optional 9-patch middle and a pivot (`src/pixel/slices/model.ts`). Plain functions
//! on one slice, so they are held to today's TypeScript (`goldens/pixelrest2/slices.json.gz`). All numbers are the layer's art pixels.
//! Unknown fields on a slice are kept as they were, so a file from a newer build comes back whole.

use crate::jv::{f_or, list, num, s};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Where a slice is: its rectangle, the stretchy middle of a 9-patch, and the pivot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub r: Rect,
    pub center: Option<Rect>,
    pub pivot: Option<(f64, f64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub frame: f64,
    pub g: Geometry,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Slice {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub g: Geometry,
    pub keys: Option<Vec<Key>>,
    extra: Map<String, Value>,
}

pub const SLICE_COLORS: [&str; 8] = ["#ff5d73", "#ffb020", "#7bd36b", "#35c2d6", "#6f8cff", "#b57bff", "#ff7bd0", "#c9d34f"];

/// `Math.round`: halves go up.
pub fn whole(n: f64) -> f64 {
    if n.is_finite() { (n + 0.5).floor() } else { 0.0 }
}

fn rect_of(v: Option<&Value>) -> Option<Rect> {
    let v = v?;
    v.is_object().then(|| Rect { x: f_or(v, "x", 0.0), y: f_or(v, "y", 0.0), w: f_or(v, "w", 0.0), h: f_or(v, "h", 0.0) })
}

fn rect_value(r: &Rect) -> Value {
    let mut m = Map::new();
    for (k, v) in [("x", r.x), ("y", r.y), ("w", r.w), ("h", r.h)] {
        m.insert(k.into(), num(v));
    }
    Value::Object(m)
}

fn geometry_of(v: &Value) -> Geometry {
    Geometry {
        r: Rect { x: f_or(v, "x", 0.0), y: f_or(v, "y", 0.0), w: f_or(v, "w", 1.0), h: f_or(v, "h", 1.0) },
        center: rect_of(v.get("center")),
        pivot: v.get("pivot").filter(|p| p.is_object()).map(|p| (f_or(p, "x", 0.0), f_or(p, "y", 0.0))),
    }
}

fn put_geometry(m: &mut Map<String, Value>, g: &Geometry) {
    for (k, v) in [("x", g.r.x), ("y", g.r.y), ("w", g.r.w), ("h", g.r.h)] {
        m.insert(k.into(), num(v));
    }
    match &g.center {
        Some(c) => m.insert("center".into(), rect_value(c)),
        None => m.shift_remove("center"),
    };
    match g.pivot {
        Some((x, y)) => m.insert("pivot".into(), serde_json::json!({"x": num(x), "y": num(y)})),
        None => m.shift_remove("pivot"),
    };
}

impl Slice {
    pub fn from_value(v: &Value) -> Slice {
        let keys = v.get("keys").and_then(Value::as_array).map(|a| a.iter().map(|k| Key { frame: f_or(k, "frame", 0.0), g: geometry_of(k) }).collect());
        let mut extra = v.as_object().cloned().unwrap_or_default();
        for k in ["id", "name", "color", "x", "y", "w", "h", "center", "pivot", "keys"] {
            extra.shift_remove(k);
        }
        Slice { id: s(v, "id").unwrap_or("").into(), name: s(v, "name").unwrap_or("").into(), color: s(v, "color").map(String::from), g: geometry_of(v), keys, extra }
    }

    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), self.id.clone().into());
        m.insert("name".into(), self.name.clone().into());
        if let Some(c) = &self.color {
            m.insert("color".into(), c.clone().into());
        }
        put_geometry(&mut m, &self.g);
        if let Some(keys) = &self.keys {
            let arr = keys
                .iter()
                .map(|k| {
                    let mut km = Map::new();
                    km.insert("frame".into(), num(k.frame));
                    put_geometry(&mut km, &k.g);
                    Value::Object(km)
                })
                .collect();
            m.insert("keys".into(), Value::Array(arr));
        }
        for (k, v) in &self.extra {
            m.insert(k.clone(), v.clone());
        }
        Value::Object(m)
    }

    /// A new slice from a rectangle and a name, tidied.
    pub fn made(id: String, name: String, r: Rect) -> Slice {
        let mut sl = Slice { id, name, color: None, g: Geometry { r, center: None, pivot: None }, keys: None, extra: Map::new() };
        sl.tidy();
        sl
    }

    /// Keeps the numbers sensible: whole, at least 1 x 1, the middle inside it (and the same for each key).
    pub fn tidy(&mut self) {
        tidy_geometry(&mut self.g);
        for k in self.keys.iter_mut().flatten() {
            tidy_geometry(&mut k.g);
        }
    }
}

fn tidy_geometry(g: &mut Geometry) {
    let r = &mut g.r;
    r.x = whole(r.x);
    r.y = whole(r.y);
    r.w = whole(r.w).max(1.0);
    r.h = whole(r.h).max(1.0);
    let r = *r;
    if let Some(c) = g.center {
        let x0 = r.x.max((r.x + r.w - 1.0).min(whole(c.x)));
        let y0 = r.y.max((r.y + r.h - 1.0).min(whole(c.y)));
        let x1 = (x0 + 1.0).max((r.x + r.w).min(whole(c.x) + whole(c.w).max(1.0)));
        let y1 = (y0 + 1.0).max((r.y + r.h).min(whole(c.y) + whole(c.h).max(1.0)));
        g.center = Some(Rect { x: x0, y: y0, w: x1.min(r.x + r.w) - x0, h: y1.min(r.y + r.h) - y0 });
    }
    if let Some((x, y)) = g.pivot {
        g.pivot = Some((whole(x), whole(y)));
    }
}

/// The colour a slice is drawn in: its own, else one picked from its name so the same name keeps its colour.
pub fn slice_color(name: &str, color: Option<&str>) -> String {
    if let Some(c) = color {
        let hex = c.strip_prefix('#').unwrap_or("");
        if (hex.len() == 6 || hex.len() == 8) && hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return c[..7].to_string();
        }
    }
    let mut h: u32 = 0;
    for u in name.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(u as u32);
    }
    SLICE_COLORS[h as usize % SLICE_COLORS.len()].to_string()
}

/// A name not used on the layer yet: "Slice 1", "Slice 2"...
pub fn fresh_slice_name(slices: &[Slice], base: &str) -> String {
    let names: Vec<String> = slices.iter().map(|s| s.name.to_lowercase()).collect();
    let mut n = slices.len() + 1;
    loop {
        let name = format!("{base} {n}");
        if !names.contains(&name.to_lowercase()) {
            return name;
        }
        n += 1;
    }
}

/// Rectangle from two corners, either way round, as whole pixels (at least 1 x 1).
pub fn rect_between(a: (f64, f64), b: (f64, f64)) -> Rect {
    Rect { x: whole(a.0).min(whole(b.0)), y: whole(a.1).min(whole(b.1)), w: (whole(b.0) - whole(a.0)).abs().max(1.0), h: (whole(b.1) - whole(a.1)).abs().max(1.0) }
}

/// The slices of a layer.
pub fn slices_of(layer: &Value) -> Vec<Slice> {
    list(layer, "slices").iter().map(Slice::from_value).collect()
}

/// A layer's `slices` field from a list (none when empty, as a layer keeps none rather than an empty list).
pub fn slices_value(slices: &[Slice]) -> Option<Value> {
    (!slices.is_empty()).then(|| Value::Array(slices.iter().map(Slice::to_value).collect()))
}

// ---------------------------------------------------------------- slices that change between frames

/// The key in force at a frame: the last one at or before it, or the first when the frame is before them all.
pub fn key_at(s: &Slice, frame: f64) -> Option<&Key> {
    let keys = s.keys.as_ref().filter(|k| !k.is_empty())?;
    let mut k = &keys[0];
    for o in keys {
        if o.frame <= frame {
            k = o;
        }
    }
    Some(k)
}

/// The slice as it looks at a frame (the slice itself when it has no keys).
pub fn slice_at(s: &Slice, frame: f64) -> Slice {
    match key_at(s, frame) {
        Some(k) => Slice { g: k.g, ..s.clone() },
        None => s.clone(),
    }
}

fn same_geometry(a: &Geometry, b: &Geometry) -> bool {
    a == b
}

fn sync_first_key(s: &mut Slice) {
    if let Some(k) = s.keys.as_ref().and_then(|k| k.first()) {
        s.g = k.g;
    }
}

/// Writes the geometry of `view` (a slice as shown at `frame`) into the slice: into the key for that frame when it has keys.
pub fn write_slice_at(s: &mut Slice, frame: f64, view: &Geometry) {
    if s.keys.as_ref().is_none_or(|k| k.is_empty()) {
        s.g = *view;
        return;
    }
    let cur = key_at(s, frame).expect("keys").g;
    if same_geometry(&cur, view) {
        return;
    }
    let mut keys: Vec<Key> = s.keys.take().unwrap().into_iter().filter(|k| k.frame != frame).collect();
    keys.push(Key { frame, g: *view });
    keys.sort_by(|a, b| a.frame.partial_cmp(&b.frame).unwrap_or(std::cmp::Ordering::Equal));
    s.keys = Some(keys);
    sync_first_key(s);
}

/// Starts a key at this frame. A slice that stayed put gets its first key at frame 0 too, so it is where it was until this frame.
pub fn add_key_at(s: &mut Slice, frame: f64) {
    let now = slice_at(s, frame).g;
    let mut keys = match &s.keys {
        Some(k) if !k.is_empty() => k.clone(),
        _ => vec![Key { frame: 0.0, g: s.g }],
    };
    if !keys.iter().any(|k| k.frame == frame) {
        keys.push(Key { frame, g: now });
    }
    keys.sort_by(|a, b| a.frame.partial_cmp(&b.frame).unwrap_or(std::cmp::Ordering::Equal));
    s.keys = Some(keys);
    sync_first_key(s);
}

/// Removes the key at this frame. The last key left makes it a plain slice again.
pub fn remove_key_at(s: &mut Slice, frame: f64) {
    let Some(keys) = &s.keys else { return };
    let left: Vec<Key> = keys.iter().filter(|k| k.frame != frame).cloned().collect();
    if left.len() == keys.len() {
        return;
    }
    let few = left.len() <= 1;
    s.keys = Some(left);
    sync_first_key(s);
    if few {
        s.keys = None;
    }
}

/// Back to one place on every frame: the one it has at this frame.
pub fn stop_moving(s: &mut Slice, frame: f64) {
    let k = key_at(s, frame).map(|k| k.g);
    s.keys = None;
    if let Some(g) = k {
        s.g = g;
    }
}

/// Moves a slice, its middle and its pivot together.
pub fn move_geometry(g: &mut Geometry, dx: f64, dy: f64) {
    g.r.x += dx;
    g.r.y += dy;
    if let Some(c) = &mut g.center {
        c.x += dx;
        c.y += dy;
    }
    if let Some((x, y)) = &mut g.pivot {
        *x += dx;
        *y += dy;
    }
}

/// How far in from each side the stretchy middle of a 9-patch starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Borders {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

pub fn borders(g: &Geometry) -> Option<Borders> {
    let c = g.center?;
    let r = g.r;
    Some(Borders { left: c.x - r.x, top: c.y - r.y, right: r.x + r.w - (c.x + c.w), bottom: r.y + r.h - (c.y + c.h) })
}

/// Sets the middle from four borders. A border can be 0; the middle is at least 1 x 1.
pub fn set_borders(g: &mut Geometry, b: Borders) {
    let r = g.r;
    let left = (r.w - 1.0).min(whole(b.left)).max(0.0);
    let top = (r.h - 1.0).min(whole(b.top)).max(0.0);
    let right = (r.w - left - 1.0).min(whole(b.right)).max(0.0);
    let bottom = (r.h - top - 1.0).min(whole(b.bottom)).max(0.0);
    g.center = Some(Rect { x: r.x + left, y: r.y + top, w: r.w - left - right, h: r.h - top - bottom });
}

/// A starting 9-patch: a third in from each side (never eating the whole slice).
pub fn default_borders(w: f64, h: f64) -> Borders {
    let bx = (w / 3.0).floor().min(((w - 1.0) / 2.0).floor()).max(0.0);
    let by = (h / 3.0).floor().min(((h - 1.0) / 2.0).floor()).max(0.0);
    Borders { left: bx, right: bx, top: by, bottom: by }
}

// ---------------------------------------------------------------- picking and dragging on the canvas

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    Body,
    N,
    S,
    E,
    W,
    Ne,
    Nw,
    Se,
    Sw,
    Pivot,
    Cl,
    Cr,
    Ct,
    Cb,
}

impl Grab {
    pub fn word(self) -> &'static str {
        match self {
            Grab::Body => "body",
            Grab::N => "n",
            Grab::S => "s",
            Grab::E => "e",
            Grab::W => "w",
            Grab::Ne => "ne",
            Grab::Nw => "nw",
            Grab::Se => "se",
            Grab::Sw => "sw",
            Grab::Pivot => "pivot",
            Grab::Cl => "cl",
            Grab::Cr => "cr",
            Grab::Ct => "ct",
            Grab::Cb => "cb",
        }
    }
}

/// What is under a point (art pixels): the index of the slice and what of it. `reach` is how far off an edge still counts. The pivot and
/// the 9-patch lines win over the edges, the edges over the body, and the last slice (drawn on top) over the ones below.
pub fn hit_slice(slices: &[Slice], x: f64, y: f64, reach: f64) -> Option<(usize, Grab)> {
    for (i, s) in slices.iter().enumerate().rev() {
        if let Some((px, py)) = s.g.pivot {
            if (x - px).abs() <= reach * 1.2 && (y - py).abs() <= reach * 1.2 {
                return Some((i, Grab::Pivot));
            }
        }
    }
    for (i, sl) in slices.iter().enumerate().rev() {
        let (s, Some(c)) = (sl.g.r, sl.g.center) else { continue };
        if x >= s.x - reach && x <= s.x + s.w + reach && y >= s.y - reach && y <= s.y + s.h + reach {
            let in_x = x >= c.x - reach && x <= c.x + c.w + reach;
            let in_y = y >= c.y - reach && y <= c.y + c.h + reach;
            if in_y && (x - c.x).abs() <= reach && c.x > s.x + reach {
                return Some((i, Grab::Cl));
            }
            if in_y && (x - (c.x + c.w)).abs() <= reach && c.x + c.w < s.x + s.w - reach {
                return Some((i, Grab::Cr));
            }
            if in_x && (y - c.y).abs() <= reach && c.y > s.y + reach {
                return Some((i, Grab::Ct));
            }
            if in_x && (y - (c.y + c.h)).abs() <= reach && c.y + c.h < s.y + s.h - reach {
                return Some((i, Grab::Cb));
            }
        }
    }
    for (i, sl) in slices.iter().enumerate().rev() {
        let s = sl.g.r;
        let (near_l, near_r) = ((x - s.x).abs() <= reach, (x - (s.x + s.w)).abs() <= reach);
        let (near_t, near_b) = ((y - s.y).abs() <= reach, (y - (s.y + s.h)).abs() <= reach);
        let in_x = x >= s.x - reach && x <= s.x + s.w + reach;
        let in_y = y >= s.y - reach && y <= s.y + s.h + reach;
        if !in_x || !in_y {
            continue;
        }
        let g = match (near_t, near_b, near_l, near_r) {
            (true, _, true, _) => Grab::Nw,
            (true, _, _, true) => Grab::Ne,
            (_, true, true, _) => Grab::Sw,
            (_, true, _, true) => Grab::Se,
            (true, ..) => Grab::N,
            (_, true, ..) => Grab::S,
            (_, _, true, _) => Grab::W,
            (_, _, _, true) => Grab::E,
            _ => continue,
        };
        return Some((i, g));
    }
    for (i, sl) in slices.iter().enumerate().rev() {
        let s = sl.g.r;
        if x >= s.x && x <= s.x + s.w && y >= s.y && y <= s.y + s.h {
            return Some((i, Grab::Body));
        }
    }
    None
}

/// The slice as it was when a drag started, moved by (dx, dy) art pixels the way `grab` says.
pub fn drag_slice(start: &Slice, grab: Grab, dx: f64, dy: f64) -> Slice {
    let mut s = start.clone();
    let (dx, dy) = (whole(dx), whole(dy));
    if grab == Grab::Body {
        move_geometry(&mut s.g, dx, dy);
        return s;
    }
    if grab == Grab::Pivot {
        let (px, py) = start.g.pivot.unwrap_or((0.0, 0.0));
        s.g.pivot = Some((px + dx, py + dy));
        return s;
    }
    if s.g.center.is_some() && matches!(grab, Grab::Cl | Grab::Cr | Grab::Ct | Grab::Cb) {
        let mut b = borders(&start.g).expect("a middle");
        match grab {
            Grab::Cl => b.left += dx,
            Grab::Cr => b.right -= dx,
            Grab::Ct => b.top += dy,
            _ => b.bottom -= dy,
        }
        set_borders(&mut s.g, b);
        return s;
    }
    let r = s.g.r;
    let (mut x0, mut y0, mut x1, mut y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let w = grab.word();
    if w.contains('w') {
        x0 = (x0 + dx).min(x1 - 1.0);
    }
    if w.contains('e') {
        x1 = (x1 + dx).max(x0 + 1.0);
    }
    if w.contains('n') {
        y0 = (y0 + dy).min(y1 - 1.0);
    }
    if w.contains('s') {
        y1 = (y1 + dy).max(y0 + 1.0);
    }
    s.g.r = Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
    s.tidy();
    s
}

// ---------------------------------------------------------------- slices on every board

/// A pixel layer with slices, and the board it is on (`SliceOwner`): the board's index in `artboards` (none for the open board, whose layers are
/// the document's own) and the layer's index in that board's stack.
#[derive(Clone, Debug, PartialEq)]
pub struct SliceOwner {
    pub board_id: String,
    pub board_name: String,
    /// True for the board that is open: the timeline frame is its own, so keys can be set at it.
    pub open: bool,
    pub board_idx: Option<usize>,
    pub layer_idx: usize,
}

impl SliceOwner {
    /// Where the layer sits in the document, as a path.
    pub fn layer_path(&self) -> Vec<fl_format::patch::Seg> {
        match self.board_idx {
            None => crate::path!["layers", self.layer_idx],
            Some(b) => crate::path!["artboards", b, "content", "layers", self.layer_idx],
        }
    }

    /// The layer itself.
    pub fn layer<'a>(&self, doc: &'a Value) -> &'a Value {
        match self.board_idx {
            None => &list(doc, "layers")[self.layer_idx],
            Some(b) => &list(&list(doc, "artboards")[b]["content"], "layers")[self.layer_idx],
        }
    }
}

/// `boardLayers`: where every board's layers live, the open board's first. With shared layers the slices belong to the layers, which every board
/// has, so they are listed once, on the open board.
fn board_stacks(doc: &Value) -> Vec<(String, String, bool, Option<usize>)> {
    let open = crate::boards::active_id(doc);
    let shared = crate::jv::has(doc, "sharedLayers");
    let boards = crate::boards::artboards_of(doc);
    let mut list_: Vec<(String, String, bool, Option<usize>)> = boards
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let id = s(a, "id").unwrap_or("").to_string();
            let is_open = id == open;
            (id, s(a, "name").unwrap_or("").to_string(), is_open, if is_open { None } else { Some(i) })
        })
        .collect();
    if shared {
        list_.retain(|b| b.2);
    }
    list_.sort_by_key(|b| !b.2);
    list_
}

/// `sliceOwners`: every pixel layer with slices on any board (hidden layers included, for editing), the open board first and the active layer first
/// within it, otherwise the top layer first.
pub fn slice_owners(doc: &Value, active_layer_id: Option<&str>) -> Vec<SliceOwner> {
    let mut out = Vec::new();
    for (id, name, open, idx) in board_stacks(doc) {
        let layers: &[Value] = match idx {
            None => list(doc, "layers"),
            Some(i) => list(&list(doc, "artboards")[i]["content"], "layers"),
        };
        let mut mine: Vec<usize> = (0..layers.len()).filter(|&i| s(&layers[i], "kind") == Some("pixel") && !crate::jv::has(&layers[i], "reference") && !list(&layers[i], "slices").is_empty()).collect();
        mine.reverse();
        mine.sort_by_key(|&i| s(&layers[i], "id") != active_layer_id || active_layer_id.is_none());
        for li in mine {
            out.push(SliceOwner { board_id: id.clone(), board_name: name.clone(), open, board_idx: idx, layer_idx: li });
        }
    }
    out
}

/// `findSlice`: the slice with this id on any board, as the owner of its layer and its place in that layer.
pub fn find_slice_any(doc: &Value, id: &str) -> Option<(SliceOwner, usize)> {
    for (bid, name, open, idx) in board_stacks(doc) {
        let layers: &[Value] = match idx {
            None => list(doc, "layers"),
            Some(i) => list(&list(doc, "artboards")[i]["content"], "layers"),
        };
        for (li, l) in layers.iter().enumerate() {
            if s(l, "kind") != Some("pixel") {
                continue;
            }
            if let Some(si) = list(l, "slices").iter().position(|x| s(x, "id") == Some(id)) {
                return Some((SliceOwner { board_id: bid, board_name: name, open, board_idx: idx, layer_idx: li }, si));
            }
        }
    }
    None
}

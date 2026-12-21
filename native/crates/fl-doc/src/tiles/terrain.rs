//! Terrains: groups of tiles that fit together by their edges (grass, water, walls). Each tile says which terrain it is and which
//! terrain touches each of its sides and corners. Painting with a terrain tile then picks, for every slot, the tile whose edges fit its
//! neighbours (`src/tiles/terrain.ts`). Plain functions on a tileset value and on cell arrays.

use super::cells::{cell_key, make_cell};
use crate::jv::{f, f_or, list, s};
use serde_json::{json, Map, Value};

/// The eight neighbours with where they sit, clockwise from the right.
pub const PEERING: [(&str, i64, i64, bool); 8] = [
    ("right", 1, 0, false),
    ("bottom-right", 1, 1, true),
    ("bottom", 0, 1, false),
    ("bottom-left", -1, 1, true),
    ("left", -1, 0, false),
    ("top-left", -1, -1, true),
    ("top", 0, -1, false),
    ("top-right", 1, -1, true),
];

pub const TERRAIN_COLOURS: [&str; 6] = ["#5fbf5f", "#e0a84a", "#5aa9e6", "#c97bd8", "#e66a6a", "#8c8f99"];

/// What the terrains' edges are matched on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    CornersAndSides,
    Corners,
    Sides,
}

impl Mode {
    pub fn of(id: &str) -> Option<Mode> {
        Some(match id {
            "corners-and-sides" => Mode::CornersAndSides,
            "corners" => Mode::Corners,
            "sides" => Mode::Sides,
            _ => return None,
        })
    }

    pub fn id(self) -> &'static str {
        match self {
            Mode::CornersAndSides => "corners-and-sides",
            Mode::Corners => "corners",
            Mode::Sides => "sides",
        }
    }

    /// The words the Tileset panel shows for it, and what each one means.
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Mode::CornersAndSides => ("Corners and sides", "Edges and corners both have to fit: the full set of 47 tiles."),
            Mode::Sides => ("Sides only", "Only the four sides have to fit: a set of 16 tiles."),
            Mode::Corners => ("Corners only", "Only the four corners have to fit: a set of 16 tiles."),
        }
    }
}

pub const MODES: [Mode; 3] = [Mode::CornersAndSides, Mode::Sides, Mode::Corners];

fn bit_index(bit: &str) -> usize {
    PEERING.iter().position(|p| p.0 == bit).unwrap_or(0)
}

/// Does this way of matching look at the bit?
pub fn mode_uses(mode: Mode, bit: &str) -> bool {
    let corner = PEERING[bit_index(bit)].3;
    mode == Mode::CornersAndSides || (mode == Mode::Corners) == corner
}

pub fn mode_of(ts: Option<&Value>) -> Mode {
    ts.and_then(|t| s(t, "terrainMode")).and_then(Mode::of).unwrap_or(Mode::CornersAndSides)
}

/// What each of the eight places around a slot holds: a terrain id, or none.
pub type Around = [Option<u32>; 8];

pub fn terrain_by_id(ts: &Value, id: u32) -> Option<&Value> {
    list(ts, "terrains").iter().find(|t| f(t, "id") == id as f64)
}

fn unique_name(ts: &Value, base: &str) -> String {
    let names: Vec<&str> = list(ts, "terrains").iter().filter_map(|t| s(t, "name")).collect();
    if !names.contains(&base) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let c = format!("{base} {n}");
        if !names.contains(&c.as_str()) {
            return c;
        }
        n += 1;
    }
}

/// Adds a terrain. Ids are never reused. Returns its id.
pub fn add_terrain(ts: &mut Value, name: Option<&str>, colour: Option<&str>) -> u32 {
    let have = list(ts, "terrains").len();
    let top = list(ts, "terrains").iter().map(|t| f(t, "id")).fold(0.0, f64::max);
    let id = f_or(ts, "nextTerrain", 1.0).max(1.0 + top);
    let nm = unique_name(ts, name.map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Terrain"));
    let t = json!({"id": id, "name": nm, "color": colour.unwrap_or(TERRAIN_COLOURS[have % TERRAIN_COLOURS.len()])});
    ts["nextTerrain"] = json!(id + 1.0);
    if ts.get("terrains").is_none() {
        ts["terrains"] = json!([]);
    }
    ts["terrains"].as_array_mut().expect("just made").push(t);
    id as u32
}

pub fn rename_terrain(ts: &mut Value, id: u32, name: &str) -> bool {
    let n = name.trim();
    let Some(t) = ts.get_mut("terrains").and_then(Value::as_array_mut).and_then(|l| l.iter_mut().find(|t| f(t, "id") == id as f64)) else { return false };
    if n.is_empty() || s(t, "name") == Some(n) {
        return false;
    }
    t["name"] = json!(n);
    true
}

fn is_hex_colour(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

pub fn recolour_terrain(ts: &mut Value, id: u32, colour: &str) -> bool {
    let Some(t) = ts.get_mut("terrains").and_then(Value::as_array_mut).and_then(|l| l.iter_mut().find(|t| f(t, "id") == id as f64)) else { return false };
    if !is_hex_colour(colour) || s(t, "color") == Some(colour) {
        return false;
    }
    t["color"] = json!(colour);
    true
}

/// Removes a terrain; tiles that were part of it stop being, and edges that touched it are cleared. Returns how many tiles changed.
pub fn delete_terrain(ts: &mut Value, id: u32) -> usize {
    let Some(i) = list(ts, "terrains").iter().position(|t| f(t, "id") == id as f64) else { return 0 };
    let now_empty = {
        let l = ts["terrains"].as_array_mut().expect("there are terrains");
        l.remove(i);
        l.is_empty()
    };
    let mut n = 0;
    if let Some(tiles) = ts.get_mut("tiles").and_then(Value::as_array_mut) {
        for t in tiles {
            let Some(ter) = t.get_mut("terrain") else { continue };
            if f(ter, "id") == id as f64 {
                t.as_object_mut().expect("a tile").shift_remove("terrain");
                n += 1;
                continue;
            }
            if let Some(Value::Object(bits)) = ter.get_mut("bits") {
                let gone: Vec<String> = bits.iter().filter(|(_, v)| v.as_f64() == Some(id as f64)).map(|(k, _)| k.clone()).collect();
                for k in gone {
                    bits.shift_remove(&k);
                }
                if bits.is_empty() {
                    ter.as_object_mut().expect("terrain").shift_remove("bits");
                }
            }
        }
    }
    if now_empty {
        let o = ts.as_object_mut().expect("a tileset");
        o.shift_remove("terrains");
        o.shift_remove("nextTerrain");
        o.shift_remove("terrainMode");
    }
    n
}

/// A tile's terrain value with `bits` as they should be.
pub fn terrain_value(id: u32, bits: Map<String, Value>) -> Value {
    if bits.is_empty() { json!({"id": id}) } else { json!({"id": id, "bits": Value::Object(bits)}) }
}

pub fn bits_of(terrain: Option<&Value>) -> Map<String, Value> {
    terrain.and_then(|t| t.get("bits")).and_then(Value::as_object).cloned().unwrap_or_default()
}

// ---------------------------------------------------------------- picking tiles

/// What a slot's edges should touch, given the terrain around it. A side touches the terrain of the slot beside it; a corner touches a
/// terrain only when the slot on the diagonal and both slots beside the corner are that terrain.
pub fn wanted_bits(around: &dyn Fn(i64, i64) -> Option<u32>) -> Around {
    let mut out: Around = [None; 8];
    for (i, p) in PEERING.iter().enumerate() {
        let Some(v) = around(p.1, p.2) else { continue };
        if !p.3 || (around(p.1, 0) == Some(v) && around(0, p.2) == Some(v)) {
            out[i] = Some(v);
        }
    }
    out
}

const SIDE_COST: u32 = 4;
const CORNER_COST: u32 = 1;

/// How far a tile's edges are from what's wanted (0 is a perfect fit). Sides count more than corners.
pub fn mismatch(tile: &Value, want: &Around, mode: Mode) -> u32 {
    let have = tile.get("terrain").and_then(|t| t.get("bits"));
    let mut cost = 0;
    for (i, p) in PEERING.iter().enumerate() {
        if !mode_uses(mode, p.0) {
            continue;
        }
        let h = have.and_then(|b| b.get(p.0)).and_then(Value::as_f64).map(|x| x as u32);
        if h != want[i] {
            cost += if p.3 { CORNER_COST } else { SIDE_COST };
        }
    }
    cost
}

/// The tile of a terrain whose edges fit best. The current tile wins a tie, then the earlier one in the tileset.
pub fn best_tile<'a>(tiles: &[&'a Value], want: &Around, mode: Mode, current: Option<u32>) -> Option<&'a Value> {
    let mut best: Option<&Value> = None;
    let mut best_cost = u32::MAX;
    for &t in tiles {
        let c = mismatch(t, want, mode);
        let key = f(t, "key");
        if c < best_cost || (c == best_cost && best.is_some_and(|b| Some(key) == current.map(f64::from) && f(b, "key") != key)) {
            best = Some(t);
            best_cost = c;
        }
    }
    best
}

/// Does the tileset have any tile that is part of a terrain?
pub fn has_terrain_tiles(ts: Option<&Value>) -> bool {
    ts.is_some_and(|t| list(t, "tiles").iter().any(|x| x.get("terrain").is_some()))
}

/// Re-picks the tile of every slot in a rectangle (clamped to the map) so its edges fit what is around it. A slot that already fits
/// perfectly is left alone, even when another tile fits too, so a flower tile you placed on purpose stays. Slots that are empty or hold a
/// tile with no terrain are never touched. Returns how many slots changed.
#[allow(clippy::too_many_arguments)]
pub fn heal_cells(cells: &mut [u32], columns: i64, rows: i64, ts: &Value, x0: i64, y0: i64, x1: i64, y1: i64) -> usize {
    if !has_terrain_tiles(Some(ts)) {
        return 0;
    }
    let tiles = list(ts, "tiles");
    let mode = mode_of(Some(ts));
    // The last tile with a key wins, as a map built from the list does.
    let mut by_key: std::collections::HashMap<u32, &Value> = std::collections::HashMap::new();
    for t in tiles {
        by_key.insert(f(t, "key") as u32, t);
    }
    let terrain_id = |t: &Value| t.get("terrain").map(|x| f(x, "id") as u32);
    let mut groups: Vec<(u32, Vec<&Value>)> = Vec::new();
    for t in tiles {
        if let Some(id) = terrain_id(t) {
            match groups.iter_mut().find(|g| g.0 == id) {
                Some(g) => g.1.push(t),
                None => groups.push((id, vec![t])),
            }
        }
    }
    let terrain_at = |cells: &[u32], x: i64, y: i64| -> Option<u32> {
        if x < 0 || y < 0 || x >= columns || y >= rows {
            return None;
        }
        let v = cells[(y * columns + x) as usize];
        if v == 0 { None } else { by_key.get(&cell_key(v)).and_then(|t| terrain_id(t)) }
    };
    let mut next: Vec<(usize, u32)> = Vec::new();
    for y in y0.max(0)..=y1.min(rows - 1) {
        for x in x0.max(0)..=x1.min(columns - 1) {
            let v = cells[(y * columns + x) as usize];
            let own = if v != 0 { by_key.get(&cell_key(v)).copied() } else { None };
            let Some(own) = own.filter(|o| o.get("terrain").is_some()) else { continue };
            let want = wanted_bits(&|dx, dy| terrain_at(cells, x + dx, y + dy));
            if mismatch(own, &want, mode) == 0 {
                continue;
            }
            let group: &[&Value] = own.get("terrain").and_then(|t| groups.iter().find(|g| g.0 == f(t, "id") as u32)).map(|g| g.1.as_slice()).unwrap_or(&[]);
            if let Some(pick) = best_tile(group, &want, mode, Some(f(own, "key") as u32)) {
                if f(pick, "key") != f(own, "key") {
                    next.push(((y * columns + x) as usize, make_cell(f(pick, "key") as u32, 0)));
                }
            }
        }
    }
    // Applied after looking at every slot: the choice depends only on the terrains around, never on the tiles picked.
    let n = next.len();
    for (i, c) in next {
        cells[i] = c;
    }
    n
}

/// Puts a value in a slot and re-picks the tiles of the slot and the eight around it. Returns true when the slot changed.
#[allow(clippy::too_many_arguments)]
pub fn place_with_edges(cells: &mut [u32], columns: i64, rows: i64, ts: &Value, x: i64, y: i64, value: u32) -> bool {
    if x < 0 || y < 0 || x >= columns || y >= rows {
        return false;
    }
    let i = (y * columns + x) as usize;
    let was = cells[i];
    cells[i] = value;
    heal_cells(cells, columns, rows, ts, x - 1, y - 1, x + 1, y + 1);
    cells[i] != was
}

// ---------------------------------------------------------------- guessing edges from the picture

fn side_beside(corner: &str, x_axis: bool) -> &'static str {
    let (v, h) = corner.split_once('-').expect("a corner has two words");
    let word = if x_axis { h } else { v };
    PEERING.iter().find(|p| p.0 == word).map(|p| p.0).unwrap_or("top")
}

/// Works out which sides and corners of a picture touch the terrain by looking at where it is filled in: a side counts when the middle of
/// that edge is mostly painted, a corner when the corner block is. Meant for tiles drawn on a see-through background (grass on nothing).
pub fn guess_bits(pixels: &[u8], w: usize, h: usize, id: u32, mode: Mode) -> Value {
    let solid = |x: usize, y: usize| pixels.get((y * w + x) * 4 + 3).is_some_and(|a| *a >= 128);
    let frac = |x0: usize, y0: usize, x1: usize, y1: usize| {
        let (mut on, mut all) = (0usize, 0usize);
        for y in y0..y1 {
            for x in x0..x1 {
                all += 1;
                if solid(x, y) {
                    on += 1;
                }
            }
        }
        if all > 0 { on as f64 / all as f64 } else { 0.0 }
    };
    let jr = |x: f64| super::cells::js_round(x) as usize;
    let mn = w.min(h) as f64;
    let band = jr(mn / 8.0).max(1);
    let block = jr(mn / 4.0).max(1);
    let mx0 = w / 3;
    let mx1 = (mx0 + 1).max((2 * w).div_ceil(3));
    let my0 = h / 3;
    let my1 = (my0 + 1).max((2 * h).div_ceil(3));
    let has = |bit: &str| -> bool {
        match bit {
            "top" => frac(mx0, 0, mx1, band) >= 0.5,
            "bottom" => frac(mx0, h - band, mx1, h) >= 0.5,
            "left" => frac(0, my0, band, my1) >= 0.5,
            "right" => frac(w - band, my0, w, my1) >= 0.5,
            "top-left" => frac(0, 0, block, block) >= 0.5,
            "top-right" => frac(w - block, 0, w, block) >= 0.5,
            "bottom-left" => frac(0, h - block, block, h) >= 0.5,
            _ => frac(w - block, h - block, w, h) >= 0.5,
        }
    };
    let mut bits = Map::new();
    for p in PEERING.iter() {
        if !mode_uses(mode, p.0) || !has(p.0) {
            continue;
        }
        // With sides in play, a corner only counts when both sides beside it do.
        if p.3 && mode == Mode::CornersAndSides && !(has(side_beside(p.0, true)) && has(side_beside(p.0, false))) {
            continue;
        }
        bits.insert(p.0.to_string(), json!(id));
    }
    terrain_value(id, bits)
}

// ---------------------------------------------------------------- a starter set

/// Every way a tile's four sides and four corners can be touched: 47 in all (a corner only matters when both sides beside it are).
pub fn edge_combos(mode: Mode) -> Vec<Vec<&'static str>> {
    let mut out = Vec::new();
    let sides = ["top", "right", "bottom", "left"];
    let corners = ["top-right", "bottom-right", "bottom-left", "top-left"];
    if mode == Mode::Corners {
        for m in 0..16 {
            out.push(corners.iter().enumerate().filter(|(i, _)| m & (1 << i) != 0).map(|(_, c)| *c).collect());
        }
        return out;
    }
    for m in 0..16 {
        let s: Vec<&'static str> = sides.iter().enumerate().filter(|(i, _)| m & (1 << i) != 0).map(|(_, c)| *c).collect();
        if mode == Mode::Sides {
            out.push(s);
            continue;
        }
        let open: Vec<&'static str> = corners.iter().copied().filter(|c| s.contains(&side_beside(c, true)) && s.contains(&side_beside(c, false))).collect();
        for k in 0..(1usize << open.len()) {
            let mut v = s.clone();
            v.extend(open.iter().enumerate().filter(|(i, _)| k & (1 << i) != 0).map(|(_, c)| *c));
            out.push(v);
        }
    }
    out
}

/// Pixels of one starter tile: a block of colour that runs to the edge where the bits say it continues, with a darker outline.
pub fn draw_edge_tile(bits: &[&str], w: usize, h: usize, colour: [u8; 3]) -> Vec<u8> {
    let has = |b: &str| bits.contains(&b);
    let jr = |x: f64| super::cells::js_round(x) as usize;
    let mx = jr(w as f64 / 5.0).max(1);
    let my = jr(h as f64 / 5.0).max(1);
    let mut fill = vec![0u8; w * h];
    let left = if has("left") { 0 } else { mx };
    let right = if has("right") { w } else { w.saturating_sub(mx) };
    let top = if has("top") { 0 } else { my };
    let bottom = if has("bottom") { h } else { h.saturating_sub(my) };
    for y in top..bottom {
        for x in left..right {
            if y < h && x < w {
                fill[y * w + x] = 1;
            }
        }
    }
    let mut cut = |cx0: usize, cy0: usize, cx1: usize, cy1: usize| {
        for y in cy0..cy1.min(h) {
            for x in cx0..cx1.min(w) {
                fill[y * w + x] = 0;
            }
        }
    };
    // A corner between two continuing sides that is not touched is a notch; a corner where both sides end is rounded.
    let has2 = |a: &str, b: &str| has(a) && has(b);
    if has2("top", "left") && !has("top-left") {
        cut(0, 0, mx, my);
    }
    if has2("top", "right") && !has("top-right") {
        cut(w.saturating_sub(mx), 0, w, my);
    }
    if has2("bottom", "left") && !has("bottom-left") {
        cut(0, h.saturating_sub(my), mx, h);
    }
    if has2("bottom", "right") && !has("bottom-right") {
        cut(w.saturating_sub(mx), h.saturating_sub(my), w, h);
    }
    let set0 = |fill: &mut Vec<u8>, x: i64, y: i64| {
        if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
            fill[y as usize * w + x as usize] = 0;
        }
    };
    let (mxi, myi, wi, hi) = (mx as i64, my as i64, w as i64, h as i64);
    if !has("top") && !has("left") {
        set0(&mut fill, mxi, myi);
    }
    if !has("top") && !has("right") {
        set0(&mut fill, wi - mxi - 1, myi);
    }
    if !has("bottom") && !has("left") {
        set0(&mut fill, mxi, hi - myi - 1);
    }
    if !has("bottom") && !has("right") {
        set0(&mut fill, wi - mxi - 1, hi - myi - 1);
    }
    let mut px = vec![0u8; w * h * 4];
    let dark: Vec<u8> = colour.iter().map(|c| (super::cells::js_round(*c as f64 * 0.55)) as u8).collect();
    let solid = |x: i64, y: i64| x < 0 || y < 0 || x >= wi || y >= hi || fill[y as usize * w + x as usize] == 1;
    for y in 0..h {
        for x in 0..w {
            if fill[y * w + x] == 0 {
                continue;
            }
            let (xi, yi) = (x as i64, y as i64);
            let rim = !solid(xi - 1, yi) || !solid(xi + 1, yi) || !solid(xi, yi - 1) || !solid(xi, yi + 1);
            let c: [u8; 3] = if rim { [dark[0], dark[1], dark[2]] } else { colour };
            px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    px
}

/// `#rrggbb` as three numbers (a bad pair is 0).
pub fn hex_rgb(hex: &str) -> [u8; 3] {
    let p = |i: usize| hex.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).unwrap_or(0);
    [p(1), p(3), p(5)]
}

/// A terrain edge's name once the tile is flipped: across swaps left and right, up and down swaps top and bottom.
pub fn flipped_bit(name: &str, across: bool) -> String {
    let (a, b) = if across { ("left", "right") } else { ("top", "bottom") };
    name.split('-').map(|p| if p == a { b } else if p == b { a } else { p }).collect::<Vec<_>>().join("-")
}

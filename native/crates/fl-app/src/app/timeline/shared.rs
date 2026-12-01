//! Drawings that more than one cel points at (`src/core/sharedDrawings.ts`, `src/timeline/SharedMark.tsx`). A cel is one place
//! a drawing is shown, so a drawing on two layers, on two artboards or twice in one timeline is "shown in 2 places", and
//! changing it changes every one of them. A variation's cels are left out: a closed variation points straight at its
//! original's drawings on purpose, and an open one has its own copies.

use fl_doc::jv::{has, list, s_or_empty};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Where a shared drawing is shown. `total` is every cel that points at it (so at least 2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DrawingUse {
    pub total: usize,
    /// On the open artboard (the timeline you are looking at).
    pub here: usize,
    /// The names of the other artboards that show it, in artboard order.
    pub boards: Vec<String>,
    /// In symbols (the reusable drawings with a timeline of their own).
    pub symbols: usize,
}

type Tally = BTreeMap<String, DrawingUse>;

enum Where<'a> {
    Symbols,
    Board(&'a str),
}

fn bump(m: &mut Tally, id: &str, at: &Where) {
    let u = m.entry(id.to_string()).or_default();
    u.total += 1;
    match at {
        Where::Symbols => u.symbols += 1,
        Where::Board(b) => {
            if !u.boards.iter().any(|x| x == b) {
                u.boards.push((*b).to_string());
            }
        }
    }
}

fn count_layers(m: &mut Tally, layers: &[Value], at: &Where) {
    for l in layers {
        for c in list(l, "cels") {
            bump(m, s_or_empty(c, "drawingId"), at);
        }
    }
}

/// What the symbols and the other artboards add to each drawing's count. Nothing from the open layers.
fn rest_of(doc: &Value) -> Tally {
    let mut m = Tally::new();
    if let Some(Value::Object(symbols)) = doc.get("symbols") {
        for sym in symbols.values() {
            count_layers(&mut m, list(sym, "layers"), &Where::Symbols);
        }
    }
    for a in list(doc, "artboards") {
        let Some(content) = a.get("content").filter(|c| !c.is_null()) else { continue };
        if has(a, "variationOf") {
            continue;
        }
        let name = s_or_empty(a, "name");
        count_layers(&mut m, list(content, "layers"), &Where::Board(name));
        if let Some(Value::Object(by_layer)) = content.get("cels") {
            for cels in by_layer.values().filter_map(Value::as_array) {
                for c in cels {
                    bump(&mut m, s_or_empty(c, "drawingId"), &Where::Board(name));
                }
            }
        }
    }
    m
}

/// Every drawing shown in more than one place, with where. Nothing while a symbol is open for editing in place.
pub fn shared_drawings(doc: &Value) -> BTreeMap<String, DrawingUse> {
    if !list(doc, "editing").is_empty() {
        return BTreeMap::new();
    }
    let mut here: BTreeMap<&str, usize> = BTreeMap::new();
    for l in list(doc, "layers") {
        for c in list(l, "cels") {
            *here.entry(s_or_empty(c, "drawingId")).or_default() += 1;
        }
    }
    let rest = rest_of(doc);
    let ids: BTreeSet<&str> = here.keys().copied().chain(rest.keys().map(String::as_str)).collect();
    let mut out = BTreeMap::new();
    for id in ids {
        let h = here.get(id).copied().unwrap_or(0);
        let r = rest.get(id);
        let total = h + r.map_or(0, |r| r.total);
        if total >= 2 {
            out.insert(id.to_string(), DrawingUse { total, here: h, boards: r.map(|r| r.boards.clone()).unwrap_or_default(), symbols: r.map_or(0, |r| r.symbols) });
        }
    }
    out
}

/// How many places show this drawing (1 when it is on its own).
pub fn places_of(doc: &Value, drawing_id: &str) -> usize {
    shared_drawings(doc).get(drawing_id).map_or(1, |u| u.total)
}

fn list_words(a: &[String]) -> String {
    match a.len() {
        0 | 1 => a.join(""),
        n => format!("{} and {}", a[..n - 1].join(", "), a[n - 1]),
    }
}

/// "Shown in 3 places: 2 on this artboard and 1 on walk." for a tooltip, or None when it is on its own.
pub fn shared_words(u: Option<&DrawingUse>) -> Option<String> {
    let u = u?;
    let mut bits: Vec<String> = Vec::new();
    if u.here > 0 {
        bits.push(if u.here == 1 { "here".to_string() } else { format!("{} here", u.here) });
    }
    if !u.boards.is_empty() {
        bits.push(format!("on {} {}", if u.boards.len() == 1 { "the artboard" } else { "the artboards" }, list_words(&u.boards)));
    }
    if u.symbols > 0 {
        bits.push(if u.symbols == 1 { "in a symbol".to_string() } else { format!("{} times in symbols", u.symbols) });
    }
    Some(format!("Shown in {} places: {}.", u.total, list_words(&bits)))
}

/// What a block says when you hover it, after anything it already said.
pub fn shared_title(u: Option<&DrawingUse>, first: Option<&str>) -> Option<String> {
    let Some(w) = shared_words(u) else { return first.map(str::to_string) };
    let tail = format!("{w} Change one and they all change. Right-click, Make this drawing its own, to stop that.");
    Some(match first {
        Some(f) => format!("{f} {tail}"),
        None => tail,
    })
}

/// How wide the link and number are, with a little air round them (`SharedMark.tsx`).
pub const MARK_ROOM: f64 = 30.0;

/// Whether the mark fits on a block `width` wide, put `at` pixels in.
pub fn mark_fits(width: f64, at: f64) -> bool {
    width >= at + MARK_ROOM
}

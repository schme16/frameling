//! Swap the fonts a drawing uses (`src/text/fontSwap.ts`): which fonts its text asks for (and where), and applying a swap. Pure on a
//! document, with "is this font on this computer" passed in. The window is `app/text/swap_ui.rs`.

use std::collections::{HashMap, HashSet};

use fl_doc::draft::Draft;
use fl_doc::jv::{list, s};
use fl_doc::symbols::{board_layers, root_doc};
use serde_json::Value;

/// Where some of a font's text sits: a board and layer (or a symbol and layer), with how many text items.
#[derive(Debug, Clone, PartialEq)]
pub struct FontPlace {
    pub label: String,
    pub items: usize,
}

/// One font the drawing asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct FontUse {
    /// The name as the first text spelled it.
    pub font: String,
    pub items: usize,
    /// The first words of the first text that uses it, to show the font with.
    pub sample: String,
    pub places: Vec<FontPlace>,
    /// Not on this computer (so the drawing shows a stand-in).
    pub missing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Missing,
    All,
}

/// `fontKey`: the key two spellings of one font share.
pub fn font_key(font: &str) -> String {
    font.trim().to_lowercase()
}

fn reachable(doc: &Value) -> Vec<(String, String)> {
    let root = root_doc(doc);
    let mut out = Vec::new();
    let boards = list(&root, "artboards");
    let named = boards.len() > 1;
    let walk = |prefix: &str, layers: &[Value], out: &mut Vec<(String, String)>| {
        for l in layers {
            let mut seen: HashSet<&str> = HashSet::new();
            for c in list(l, "cels") {
                let id = s(c, "drawingId").unwrap_or("");
                if !seen.insert(id) {
                    continue;
                }
                let name = s(l, "name").unwrap_or("");
                out.push((if prefix.is_empty() { name.to_string() } else { format!("{prefix}, {name}") }, id.to_string()));
            }
        }
    };
    if !boards.is_empty() {
        for a in boards {
            walk(if named { s(a, "name").unwrap_or("") } else { "" }, &board_layers(&root, a), &mut out);
        }
    } else {
        walk("", list(&root, "layers"), &mut out);
    }
    if let Some(syms) = root.get("symbols").and_then(Value::as_object) {
        for sym in syms.values() {
            walk(&format!("Symbol {}", s(sym, "name").unwrap_or("")), list(sym, "layers"), &mut out);
        }
    }
    out
}

/// `collectFontUses`: the fonts the drawing's text uses, most used first. A text copied to a new key counts once.
pub fn collect_font_uses(doc: &Value, here: &dyn Fn(&str) -> bool) -> Vec<FontUse> {
    struct Acc {
        use_: FontUse,
        seen: HashSet<String>,
        places: Vec<(String, HashSet<String>)>,
    }
    let mut order: Vec<String> = Vec::new();
    let mut uses: HashMap<String, Acc> = HashMap::new();
    for (place, did) in reachable(doc) {
        let Some(d) = fl_format::packed::drawing(doc, &did) else { continue };
        let d = &*d;
        if s(d, "kind") != Some("vector") {
            continue;
        }
        for sh in list(d, "shapes") {
            if s(sh, "type") != Some("text") {
                continue;
            }
            // The text's own font, then any a part of it has.
            let own = crate::parts::of_shape(sh);
            let mut fonts: Vec<&str> = vec![s(sh, "font").unwrap_or("")];
            for f in own.iter().filter_map(|p| p.look.font.as_deref()) {
                if !fonts.iter().any(|g| font_key(g) == font_key(f)) {
                    fonts.push(f);
                }
            }
            for font in fonts {
                let k = font_key(font);
                if !uses.contains_key(&k) {
                    order.push(k.clone());
                    let name = if font.trim().is_empty() { font } else { font.trim() };
                    uses.insert(k.clone(), Acc { use_: FontUse { font: name.to_string(), items: 0, sample: String::new(), places: Vec::new(), missing: !here(font) }, seen: HashSet::new(), places: Vec::new() });
                }
                let u = uses.get_mut(&k).unwrap();
                let item = s(sh, "origin").or_else(|| s(sh, "id")).unwrap_or("").to_string();
                if !u.seen.insert(item.clone()) {
                    continue;
                }
                u.use_.items += 1;
                if u.use_.sample.is_empty() {
                    u.use_.sample = s(sh, "text").unwrap_or("").trim().split('\n').next().unwrap_or("").chars().take(40).collect();
                }
                match u.places.iter_mut().find(|(p, _)| *p == place) {
                    Some((_, set)) => {
                        set.insert(item);
                    }
                    None => u.places.push((place.clone(), HashSet::from([item]))),
                }
            }
        }
    }
    let mut list_: Vec<FontUse> = order
        .into_iter()
        .map(|k| {
            let mut a = uses.remove(&k).unwrap();
            a.use_.places = a.places.into_iter().map(|(label, items)| FontPlace { label, items: items.len() }).collect();
            a.use_
        })
        .collect();
    list_.sort_by(|a, b| b.missing.cmp(&a.missing).then(b.items.cmp(&a.items)).then_with(|| a.font.to_lowercase().cmp(&b.font.to_lowercase())));
    list_
}

/// `planSwaps`: from a font (by `font_key`) to the font that replaces it. A font with no pick, or one that picks itself, stays; with the
/// scope on `Missing`, fonts that are here stay as they are.
pub fn plan_swaps(uses: &[FontUse], picked: &HashMap<String, String>, scope: Scope) -> HashMap<String, String> {
    let mut plan = HashMap::new();
    for u in uses {
        let Some(to) = picked.get(&u.font).map(|t| t.trim()).filter(|t| !t.is_empty()) else { continue };
        if font_key(to) == font_key(&u.font) || (scope == Scope::Missing && !u.missing) {
            continue;
        }
        plan.insert(font_key(&u.font), to.to_string());
    }
    plan
}

/// How many text items a plan changes.
pub fn swap_item_count(uses: &[FontUse], plan: &HashMap<String, String>) -> usize {
    uses.iter().filter(|u| plan.contains_key(&font_key(&u.font))).map(|u| u.items).sum()
}

/// The ids of the drawings a swap reaches: the ones the stage and the symbols show.
pub fn swap_targets(doc: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    reachable(doc).into_iter().filter(|(_, d)| seen.insert(d.clone())).map(|(_, d)| d).collect()
}

/// `applyFontSwap`: changes the font of every text in `targets` as the plan says; weight, size and the rest stay. How many text shapes changed.
pub fn apply_font_swap(d: &mut Draft, plan: &HashMap<String, String>, targets: &[String]) -> usize {
    let mut changed = 0;
    for id in targets {
        let Some(Value::Object(drawing)) = d.at(&fl_doc::path!["drawings", id]) else { continue };
        if drawing.get("kind").and_then(Value::as_str) != Some("vector") {
            continue;
        }
        let Some(Value::Array(shapes)) = drawing.get_mut("shapes") else { continue };
        for sh in shapes {
            if sh.get("type").and_then(Value::as_str) != Some("text") {
                continue;
            }
            let font = sh.get("font").and_then(Value::as_str).unwrap_or("").to_string();
            let mut here = false;
            if let Some(to) = plan.get(&font_key(&font)) {
                if &font != to {
                    sh["font"] = Value::String(to.clone());
                    here = true;
                }
            }
            for p in sh.get_mut("parts").and_then(Value::as_array_mut).into_iter().flatten() {
                let Some(to) = p.get("font").and_then(Value::as_str).and_then(|f| plan.get(&font_key(f)).filter(|t| t.as_str() != f)) else { continue };
                p["font"] = Value::String(to.clone());
                here = true;
            }
            changed += usize::from(here);
        }
    }
    changed
}

/// `placesNote`: the first few places, then "and 3 more".
pub fn places_note(places: &[FontPlace], show: usize) -> String {
    let first: Vec<String> = places.iter().take(show).map(|p| if p.items > 1 { format!("{} ({})", p.label, p.items) } else { p.label.clone() }).collect();
    let more = places.len().saturating_sub(first.len());
    if more > 0 { format!("{}; and {} more", first.join("; "), more) } else { first.join("; ") }
}

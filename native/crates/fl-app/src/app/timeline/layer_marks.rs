//! What the layer list says about masks (`src/effects/masks.ts`): which layers a mask cuts, which mask cuts a layer. Pure, from the
//! flat layer list: a mask cuts every layer under it in its own level (the stage, or its folder, folders inside included), masks
//! left out, which is what the compositing plan does.

use fl_doc::folders::layer_is_under;
use fl_doc::jv::{has, list, s, s_or_empty};
use serde_json::Value;
use std::collections::BTreeMap;

/// The layers the mask cuts, bottom first.
pub fn mask_targets<'a>(doc: &'a Value, mask_id: &str) -> Vec<&'a Value> {
    let layers = list(doc, "layers");
    let Some(i) = layers.iter().position(|l| s_or_empty(l, "id") == mask_id) else { return Vec::new() };
    let folder = s(&layers[i], "folder").filter(|f| !f.is_empty());
    layers[..i].iter().filter(|l| !has(l, "mask") && folder.is_none_or(|f| layer_is_under(doc, l, f))).collect()
}

/// Every mask and what it cuts, and every cut layer with the nearest mask above it.
pub struct MaskLinks<'a> {
    pub by: BTreeMap<String, &'a Value>,
    pub targets: BTreeMap<String, Vec<&'a Value>>,
}

pub fn mask_links(doc: &Value) -> MaskLinks<'_> {
    let mut by = BTreeMap::new();
    let mut targets = BTreeMap::new();
    for l in list(doc, "layers") {
        if !has(l, "mask") {
            continue;
        }
        let id = s_or_empty(l, "id").to_string();
        let t = mask_targets(doc, &id);
        for x in &t {
            by.entry(s_or_empty(x, "id").to_string()).or_insert(l);
        }
        targets.insert(id, t);
    }
    MaskLinks { by, targets }
}

/// The other half of a mask and its layer: from a mask, the layer just under it; from a layer a mask cuts, that mask.
pub fn mask_partner(doc: &Value, layer_id: &str) -> Option<String> {
    let l = list(doc, "layers").iter().find(|x| s_or_empty(x, "id") == layer_id)?;
    let links = mask_links(doc);
    let other = if has(l, "mask") { links.targets.get(layer_id).and_then(|t| t.last().copied()) } else { links.by.get(layer_id).copied() };
    other.map(|o| s_or_empty(o, "id").to_string())
}

/// What a blend mode is called in the app's own words (`blendInfo(mode).label`), or None for normal and the ones it does not know.
pub fn blend_label(mode: &str) -> Option<&'static str> {
    Some(match mode {
        "multiply" => "Darken like ink",
        "screen" => "Lighten like light",
        "add" => "Glow brighter",
        "overlay" => "Boost contrast",
        "soft-light" => "Gentle light",
        "hard-light" => "Strong light",
        "darken" => "Keep the darker",
        "lighten" => "Keep the lighter",
        "color-dodge" => "Burn bright",
        "color-burn" => "Burn dark",
        "difference" => "Invert where it overlaps",
        "exclusion" => "Softer invert",
        "hue" => "Hue only",
        "saturation" => "Colourfulness only",
        "color" => "Colour only",
        "linear-dodge" => "Glow brighter, plain",
        "subtract" => "Take away",
        "divide" => "Brighten by dividing",
        "luminosity" => "Lightness only",
        _ => return None,
    })
}

/// What an effect is called (`effectInfo(kind).label`).
pub fn effect_label(kind: &str) -> &'static str {
    match kind {
        "blur" => "Soften",
        "glow" => "Glow",
        "shadow" => "Shadow",
        "adjust" => "Colour adjust",
        "outline" => "Outline",
        "pixelate" => "Pixelate",
        "grain" => "Film grain",
        "wave" => "Wave",
        "fringe" => "Colour fringe",
        "vignette" => "Dark corners",
        "motionblur" => "Motion blur",
        "tooth" => "Paper tooth",
        _ => "Effect",
    }
}

/// Plain words for a layer's look, for the tag's tip (`lookSummary`): "Darken like ink, 2 effects". Empty when it has none.
pub fn look_summary(l: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    let visible = has(l, "visible");
    if has(l, "mask") {
        if !visible {
            parts.push("Mask is off: it cuts nothing for now".into());
        } else if s(l, "mask") == Some("hide") {
            parts.push("Mask: hides the layers under it where it has drawing".into());
        } else {
            parts.push("Mask: the layers under it only show where it has drawing".into());
        }
    }
    if has(l, "clipToBelow") {
        parts.push("Clipped to the layer below".into());
    }
    if let Some(label) = s(l, "blend").filter(|b| *b != "normal").and_then(blend_label) {
        parts.push(label.into());
    }
    let on: Vec<&Value> = list(l, "effects").iter().filter(|e| e.get("on") != Some(&Value::Bool(false))).collect();
    match on.len() {
        0 => {}
        1 => parts.push(format!("1 effect ({})", effect_label(s_or_empty(on[0], "kind")))),
        n => parts.push(format!("{n} effects")),
    }
    parts.join(", ")
}

/// The words on a folder's look tip: "50% see-through, Darken like ink, 2 effects". Empty when it has none.
pub fn folder_look(f: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    let o = fl_doc::jv::f(f, "opacity");
    if o < 1.0 && f.get("opacity").is_some() {
        parts.push(format!("{}% see-through", (o * 100.0).round()));
    }
    if let Some(label) = s(f, "blend").filter(|b| *b != "normal").and_then(blend_label) {
        parts.push(label.into());
    }
    let n = list(f, "effects").len();
    if n > 0 {
        parts.push(format!("{n} effect{}", if n > 1 { "s" } else { "" }));
    }
    parts.join(", ")
}

/// Words for a row: what the mask cuts ("Ball and Shadow"), at most three names.
pub fn names_list(layers: &[&Value]) -> String {
    let names: Vec<&str> = layers.iter().map(|l| s_or_empty(l, "name")).collect();
    match names.len() {
        0 => String::new(),
        1 => names[0].to_string(),
        2 | 3 => format!("{} and {}", names[..names.len() - 1].join(", "), names[names.len() - 1]),
        n => format!("{} and {} more", names[..2].join(", "), n - 2),
    }
}

/// True when a layer has a look worth a tag: clipped, a blend mode, or effects that are on (a mask has its own chip).
pub fn has_look(l: &Value) -> bool {
    if has(l, "mask") {
        return false;
    }
    has(l, "clipToBelow") || s(l, "blend").is_some_and(|b| b != "normal" && blend_label(b).is_some()) || list(l, "effects").iter().any(|e| e.get("on") != Some(&Value::Bool(false)))
}

/// What the mask chip on a mask's row says when you hover it.
pub fn mask_row_tip(mask: &Value, cuts: &[&Value]) -> String {
    let what = if cuts.is_empty() { "Masks nothing yet: put a layer under it".to_string() } else { format!("Masks {}", names_list(cuts)) };
    format!("{what}. Where you paint, it {} them. Click to pick the layer it masks.", if s(mask, "mask") == Some("hide") { "hides" } else { "shows" })
}

/// What the small chip on a layer a mask cuts says when you hover it.
pub fn masked_tip(mask_name: &str) -> String {
    format!("Masked by {mask_name}. Click to paint its mask.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc() -> Value {
        json!({"layers": [
            {"id": "a", "name": "Ball", "kind": "vector", "visible": true},
            {"id": "b", "name": "Shadow", "kind": "vector", "visible": true, "clipToBelow": true},
            {"id": "m", "name": "Window", "kind": "vector", "visible": true, "mask": "show"},
            {"id": "c", "name": "Sky", "kind": "vector", "visible": true, "blend": "multiply", "effects": [{"id": "e1", "kind": "blur"}, {"id": "e2", "kind": "glow", "on": false}]}
        ]})
    }

    #[test]
    fn a_mask_cuts_the_layers_under_it_and_each_knows_its_mask() {
        let d = doc();
        let cut: Vec<&str> = mask_targets(&d, "m").iter().map(|l| s_or_empty(l, "id")).collect();
        assert_eq!(cut, vec!["a", "b"]);
        assert_eq!(mask_partner(&d, "m").as_deref(), Some("b"), "from a mask, the layer just under it");
        assert_eq!(mask_partner(&d, "a").as_deref(), Some("m"));
        assert_eq!(mask_partner(&d, "c"), None, "a layer above the mask is not cut");
        let links = mask_links(&d);
        assert!(links.by.contains_key("a") && !links.by.contains_key("c"));
    }

    #[test]
    fn names_read_like_a_sentence() {
        let d = doc();
        let l = list(&d, "layers");
        let r: Vec<&Value> = l.iter().collect();
        assert_eq!(names_list(&r[..1]), "Ball");
        assert_eq!(names_list(&r[..2]), "Ball and Shadow");
        assert_eq!(names_list(&r[..3]), "Ball, Shadow and Window");
        assert_eq!(names_list(&r[..4]), "Ball, Shadow and 2 more");
        assert_eq!(names_list(&[]), "");
    }

    #[test]
    fn the_look_tag_says_the_whole_story() {
        let d = doc();
        let l = list(&d, "layers");
        assert_eq!(look_summary(&l[0]), "");
        assert!(!has_look(&l[0]));
        assert_eq!(look_summary(&l[1]), "Clipped to the layer below");
        assert_eq!(look_summary(&l[2]), "Mask: the layers under it only show where it has drawing");
        assert!(!has_look(&l[2]), "a mask has its own chip");
        assert_eq!(look_summary(&l[3]), "Darken like ink, 1 effect (Soften)");
        assert!(has_look(&l[3]));
        let mut off = l[2].clone();
        off["visible"] = json!(false);
        assert_eq!(look_summary(&off), "Mask is off: it cuts nothing for now");
        let mut hide = l[2].clone();
        hide["mask"] = json!("hide");
        assert!(look_summary(&hide).starts_with("Mask: hides"));
    }

    #[test]
    fn a_folder_look_and_the_chips_tips() {
        assert_eq!(folder_look(&json!({"opacity": 0.9, "effects": [{}, {}], "blend": "screen"})), "90% see-through, Lighten like light, 2 effects");
        assert_eq!(folder_look(&json!({"opacity": 1})), "");
        let d = doc();
        let l = list(&d, "layers");
        let cuts = mask_targets(&d, "m");
        assert_eq!(mask_row_tip(&l[2], &cuts), "Masks Ball and Shadow. Where you paint, it shows them. Click to pick the layer it masks.");
        assert!(mask_row_tip(&l[2], &[]).starts_with("Masks nothing yet"));
        assert_eq!(masked_tip("Window"), "Masked by Window. Click to paint its mask.");
    }
}

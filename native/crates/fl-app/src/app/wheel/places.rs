//! What can sit on the wheel, the usual twelve for vector and for pixel work, and how the person's own picks are kept (`wheel.json`).
//!
//! A place is a command's id (`tools.pencil`, `edit.undo`, `colors.swap`), so a pick just runs that command. Two places are the wheel's
//! own: `wheel.bigger` and `wheel.smaller`, which work on whichever size the tool in hand has, on a pixel or a vector layer.

use fl_doc::registry::Tool;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ring::SLOTS;

pub const BIGGER: &str = "wheel.bigger";
pub const SMALLER: &str = "wheel.smaller";

/// Which of the two sets the layer in hand uses: pixel layers have their own, everything else uses the vector one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Vector,
    Pixel,
}

impl Kind {
    /// Pixel layers have their own set; a vector layer, a tilemap, the camera or no layer at all use the vector one.
    pub fn of_layer(on_pixel_layer: bool) -> Kind {
        if on_pixel_layer { Kind::Pixel } else { Kind::Vector }
    }
    pub fn word(self) -> &'static str {
        match self {
            Kind::Vector => "vector",
            Kind::Pixel => "pixel",
        }
    }
}

/// One thing a place can do, for the ring's chip and the dropdown in Preferences.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Place {
    pub id: String,
    pub label: String,
    /// What it does, in a few plain words.
    pub tip: String,
}

fn place(id: &str, label: &str, tip: &str) -> Place {
    Place { id: id.into(), label: label.into(), tip: tip.into() }
}

/// The places that are not tools.
pub fn extras(kind: Kind) -> Vec<Place> {
    let mut v = vec![
        place(BIGGER, "Bigger", "Make the brush a little bigger"),
        place(SMALLER, "Smaller", "Make the brush a little smaller"),
        place("edit.undo", "Undo", "Take back the last change"),
        place("edit.redo", "Redo", "Put back the change you took back"),
    ];
    v.push(match kind {
        Kind::Vector => place("colors.swap", "Swap colours", "Swap the fill and stroke colours"),
        Kind::Pixel => place("pixel.swapPaintBack", "Swap colours", "Swap the Paint and Back colours"),
    });
    v.extend([
        place("view.fit", "Fit the page", "Fit the whole page in the window"),
        place("view.zoom100", "Zoom to 100%", "Show the page at its real size"),
        place("timeline.play", "Play", "Play or pause the animation"),
    ]);
    v
}

/// The picture a place that is not a tool wears on the ring (a tool wears its own, from the registry).
pub fn icon_of(id: &str) -> &'static str {
    match id {
        BIGGER => "plus",
        SMALLER => "minus",
        "edit.undo" => "undo",
        "edit.redo" => "redo",
        "colors.swap" | "pixel.swapPaintBack" => "swap",
        "view.fit" => "artboard",
        "view.zoom100" => "zoom",
        "timeline.play" => "play",
        _ => "more",
    }
}

/// The colour a place wears on the ring, so the kinds of place sit together by eye: things you pick up and draw with in peach, things
/// that choose or move in grape, colours in rose, sizes in mint, and undo, redo and the view in sky.
pub fn hue_of(id: &str) -> super::paint::Hue {
    use super::paint::Hue;
    match id {
        BIGGER | SMALLER => Hue::Mint,
        "colors.swap" | "pixel.swapPaintBack" => Hue::Rose,
        "edit.undo" | "edit.redo" | "view.fit" | "view.zoom100" | "timeline.play" => Hue::Sky,
        _ => match id.strip_prefix("tools.") {
            Some(t) if t.contains("select") || matches!(t, "transform" | "points" | "hand" | "zoom" | "camera" | "artboard" | "pose" | "bone" | "bone-edit" | "bone-remove" | "weights") => Hue::Grape,
            Some(t) if t.contains("fill") || matches!(t, "eyedropper" | "tile-picker" | "gradient") => Hue::Rose,
            _ => Hue::Peach,
        },
    }
}

/// What a place says on the ring, where its name in Preferences is too long for a chip.
pub fn chip_label(label: &str) -> &str {
    match label {
        "Swap colours" => "Swap",
        "Zoom to 100%" => "100%",
        "Fit the page" => "Fit page",
        other => other,
    }
}

/// Every tool that suits `kind`, in the rail's order, as places (`tools.<id>`). Tools left off the rail are left out.
pub fn tool_places(tools: &[std::rc::Rc<Tool>], kind: Kind) -> Vec<Place> {
    let mut v: Vec<&Tool> = tools.iter().map(|t| &**t).filter(|t| t.layers.iter().any(|l| l == kind.word()) && t.railless != Some(true)).collect();
    v.sort_by(|a, b| a.order.unwrap_or(50.0).total_cmp(&b.order.unwrap_or(50.0)));
    v.into_iter().map(|t| place(&format!("tools.{}", t.id), &t.label, &format!("Take the {} tool", t.label.to_lowercase()))).collect()
}

/// Everything a place can be set to for `kind`: the tools, then the rest.
pub fn candidates(tools: &[std::rc::Rc<Tool>], kind: Kind) -> Vec<Place> {
    let mut v = tool_places(tools, kind);
    v.extend(extras(kind));
    v
}

/// The usual twelve, from the top, clockwise.
pub fn usual(kind: Kind) -> Vec<Option<String>> {
    let ids: [&str; SLOTS] = match kind {
        Kind::Vector => ["tools.brush", "tools.pencil", "tools.eraser", BIGGER, "tools.eyedropper", "tools.fill", "colors.swap", "edit.undo", "edit.redo", SMALLER, "tools.select", "tools.transform"],
        Kind::Pixel => ["tools.pencil", "tools.brush", "tools.eraser", BIGGER, "tools.eyedropper", "tools.fill", "pixel.swapPaintBack", "edit.undo", "edit.redo", SMALLER, "tools.pixel-select", "tools.pixel-select-wand"],
    };
    ids.iter().map(|s| Some((*s).to_owned())).collect()
}

/// What is kept between runs: the twelve places for each kind of layer, from the top, clockwise. A place left empty is `null`.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Prefs {
    pub vector: Vec<Option<String>>,
    pub pixel: Vec<Option<String>>,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs { vector: usual(Kind::Vector), pixel: usual(Kind::Pixel) }
    }
}

impl Prefs {
    /// Reads what was kept, as forgivingly as it can: a missing or damaged file is the usual, a short list is filled out with empty
    /// places, a long one is cut, and anything that is not a name is an empty place.
    pub fn from_json(v: &Value) -> Prefs {
        let d = Prefs::default();
        let list = |key: &str, dflt: Vec<Option<String>>| -> Vec<Option<String>> {
            let Some(a) = v.get(key).and_then(Value::as_array) else { return dflt };
            let mut out: Vec<Option<String>> = a.iter().take(SLOTS).map(|x| x.as_str().filter(|s| !s.is_empty()).map(str::to_owned)).collect();
            out.resize(SLOTS, None);
            out
        };
        Prefs { vector: list("vector", d.vector), pixel: list("pixel", d.pixel) }
    }

    pub fn to_json(&self) -> Value {
        serde_json::json!({ "vector": self.vector, "pixel": self.pixel })
    }

    pub fn slots(&self, kind: Kind) -> &[Option<String>] {
        match kind {
            Kind::Vector => &self.vector,
            Kind::Pixel => &self.pixel,
        }
    }

    pub fn slots_mut(&mut self, kind: Kind) -> &mut Vec<Option<String>> {
        match kind {
            Kind::Vector => &mut self.vector,
            Kind::Pixel => &mut self.pixel,
        }
    }

    pub fn id(&self, kind: Kind, slot: usize) -> Option<&str> {
        self.slots(kind).get(slot)?.as_deref()
    }

    pub fn put_usual_back(&mut self, kind: Kind) {
        *self.slots_mut(kind) = usual(kind);
    }
}

pub fn path() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("wheel.json"))
}

pub fn load() -> Prefs {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str::<Value>(&s).ok()).map(|v| Prefs::from_json(&v)).unwrap_or_default()
}

pub fn save(p: &Prefs) {
    let Some(path) = path() else { return };
    crate::app::shell::prefs::write_atomic(&path, &serde_json::to_vec_pretty(&p.to_json()).unwrap_or_default());
}

/// One step of the Bigger and Smaller places for a vector tool's size: a quarter more or less, never less than half a step, kept in a
/// sensible range. `None` when it can go no further.
pub fn step_size(now: f64, dir: i32) -> Option<f64> {
    const MIN: f64 = 0.5;
    const MAX: f64 = 400.0;
    let raw = if dir > 0 { (now * 1.25).max(now + 0.5) } else { (now / 1.25).min(now - 0.5) };
    let next = if raw < 10.0 { (raw * 2.0).round() / 2.0 } else { raw.round() }.clamp(MIN, MAX);
    ((next - now).abs() > 1e-9).then_some(next)
}

/// Which size the vector tool in hand has (a name the app maps to the setting), or `None` for a tool with no size.
pub fn vector_size_of(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "brush" => "brush",
        "pencil" => "pencil",
        "eraser" => "eraser",
        "rect" | "ellipse" | "line" | "polygon" | "star" => "shape",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_kind_has_twelve_usual_places_and_none_twice() {
        for k in [Kind::Vector, Kind::Pixel] {
            let u = usual(k);
            assert_eq!(u.len(), SLOTS);
            let mut ids: Vec<&String> = u.iter().flatten().collect();
            assert_eq!(ids.len(), SLOTS, "no empty place in the usual set");
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), SLOTS, "{k:?}: a place is on the ring twice");
        }
    }

    #[test]
    fn the_usual_places_are_all_real_and_suit_their_layers() {
        let (reg, _) = crate::app::shell::data::load_catalogue();
        let tools = reg.all_tools();
        for k in [Kind::Vector, Kind::Pixel] {
            let ok: Vec<String> = candidates(&tools, k).into_iter().map(|p| p.id).collect();
            for id in usual(k).into_iter().flatten() {
                assert!(ok.contains(&id), "{k:?}: {id} is not something a {} place can be", k.word());
                if !id.starts_with("tools.") && id != BIGGER && id != SMALLER {
                    assert!(reg.get_command(&id).is_some(), "{id} is not a command");
                }
                if let Some(t) = id.strip_prefix("tools.") {
                    assert!(reg.get_command(&id).is_some(), "{id} has no command, so a pick would do nothing");
                    assert!(reg.get_tool(t).is_some_and(|t| t.layers.iter().any(|l| l == k.word())), "{id} does not work on {} layers", k.word());
                }
            }
        }
    }

    #[test]
    fn the_ring_holds_the_tools_that_suit_the_layer() {
        let (reg, _) = crate::app::shell::data::load_catalogue();
        let tools = reg.all_tools();
        let pixel: Vec<String> = tool_places(&tools, Kind::Pixel).into_iter().map(|p| p.id).collect();
        let vector: Vec<String> = tool_places(&tools, Kind::Vector).into_iter().map(|p| p.id).collect();
        assert!(pixel.contains(&"tools.pixel-select-wand".to_string()) && !vector.contains(&"tools.pixel-select-wand".to_string()));
        assert!(vector.contains(&"tools.pen".to_string()) && vector.contains(&"tools.points".to_string()) && !pixel.contains(&"tools.points".to_string()));
        assert!(pixel.contains(&"tools.pencil".to_string()) && vector.contains(&"tools.pencil".to_string()));
    }

    #[test]
    fn what_is_kept_is_what_is_read_back() {
        let mut p = Prefs::default();
        p.vector[3] = None;
        p.pixel[0] = Some("tools.spray".into());
        assert_eq!(Prefs::from_json(&p.to_json()), p);
    }

    #[test]
    fn a_missing_short_long_or_damaged_file_still_gives_twelve_places() {
        assert_eq!(Prefs::from_json(&Value::Null), Prefs::default());
        assert_eq!(Prefs::from_json(&json!({"vector": "nope"})).vector, usual(Kind::Vector));
        let short = Prefs::from_json(&json!({"vector": ["tools.pen"]}));
        assert_eq!(short.vector.len(), SLOTS);
        assert_eq!(short.vector[0].as_deref(), Some("tools.pen"));
        assert!(short.vector[1..].iter().all(Option::is_none));
        assert_eq!(short.pixel, usual(Kind::Pixel), "the other kind is untouched");
        let long = Prefs::from_json(&json!({"pixel": vec!["edit.undo"; 40]}));
        assert_eq!(long.pixel.len(), SLOTS);
        let odd = Prefs::from_json(&json!({"vector": [1, null, "", "edit.undo"]}));
        assert_eq!(&odd.vector[..4], &[None, None, None, Some("edit.undo".to_string())]);
    }

    #[test]
    fn chips_keep_their_names_short() {
        let (reg, _) = crate::app::shell::data::load_catalogue();
        for k in [Kind::Vector, Kind::Pixel] {
            for p in extras(k) {
                assert!(chip_label(&p.label).chars().count() <= 11, "{}", p.label);
            }
            for p in usual(k).into_iter().flatten().filter(|id| id.starts_with("tools.")) {
                let t = reg.get_tool(&p["tools.".len()..]).unwrap();
                assert!(t.label.chars().count() <= 13, "{} is long for a chip", t.label);
            }
        }
    }

    #[test]
    fn every_place_on_the_ring_has_a_picture_and_a_colour() {
        use super::super::paint::Hue;
        for k in [Kind::Vector, Kind::Pixel] {
            for p in extras(k) {
                assert_ne!(icon_of(&p.id), "more", "{} has no picture of its own", p.id);
            }
        }
        assert_eq!(hue_of("tools.pencil"), Hue::Peach);
        assert_eq!(hue_of("tools.pixel-select-wand"), Hue::Grape);
        assert_eq!(hue_of("tools.eyedropper"), Hue::Rose);
        assert_eq!(hue_of(BIGGER), Hue::Mint);
        assert_eq!(hue_of("edit.undo"), Hue::Sky);
    }

    #[test]
    fn the_layer_decides_the_set() {
        assert_eq!(Kind::of_layer(true), Kind::Pixel);
        assert_eq!(Kind::of_layer(false), Kind::Vector);
    }

    #[test]
    fn putting_the_usual_back_touches_only_that_kind() {
        let mut p = Prefs::default();
        p.vector[0] = None;
        p.pixel[0] = None;
        p.put_usual_back(Kind::Vector);
        assert_eq!(p.vector, usual(Kind::Vector));
        assert!(p.pixel[0].is_none());
    }

    #[test]
    fn bigger_and_smaller_step_by_a_quarter_and_stop_at_the_ends() {
        assert_eq!(step_size(2.0, 1), Some(2.5));
        assert_eq!(step_size(2.0, -1), Some(1.5));
        assert_eq!(step_size(20.0, 1), Some(25.0));
        assert_eq!(step_size(20.0, -1), Some(16.0));
        assert_eq!(step_size(0.5, -1), None);
        assert_eq!(step_size(400.0, 1), None);
        // Always moves at least a little, never past the ends.
        assert!(step_size(1.0, 1).unwrap() > 1.0);
        assert_eq!(step_size(0.8, -1), Some(0.5));
    }

    #[test]
    fn only_tools_with_a_size_have_one() {
        assert_eq!(vector_size_of("pencil"), Some("pencil"));
        assert_eq!(vector_size_of("rect"), Some("shape"));
        assert_eq!(vector_size_of("select"), None);
    }
}

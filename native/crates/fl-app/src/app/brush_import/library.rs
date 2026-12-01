//! The brushes of your own, kept between launches (`src/brushes/library.ts`, `model.ts`, `presets.ts`): the ones brought in from other
//! programs land here, each in a group named after its set, and the pixel brush picker lists them after the starters. A brush is kept
//! the way today's list keeps a pixel one (`{ id, name, tool: "pixel", pixel: { kind: "dab", dab }, group }`), so the saved brushes
//! of a later port read the same file.

use crate::app::shell::prefs::{config_dir, write_atomic};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

/// How many brushes of your own the list keeps.
pub const MAX_PRESETS: usize = 1000;
pub const MAX_NAME: usize = 40;
pub const MAX_GROUP: usize = 40;
/// Where a brush with no group goes.
pub const MY_GROUP: &str = "My brushes";
const STARTERS_GROUP: &str = "Starters";
/// Names a group of your own can't have: they are the picker's own sections.
const RESERVED: [&str; 3] = ["favourites", "recent", "all brushes"];

#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub id: String,
    pub name: String,
    pub group: String,
    pub dab: Value,
}

#[derive(Default)]
pub struct Library {
    list: Vec<Saved>,
    file: Option<PathBuf>,
    made: u64,
}

fn tidy(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A name as it is kept: spaces tidied, cut to length. Empty when there is nothing in it (`cleanName`).
pub fn clean_name(raw: &str) -> String {
    tidy(raw).chars().take(MAX_NAME).collect::<String>().trim().to_string()
}

/// A name that isn't taken (capitals ignored): "Ink", then "Ink 2", "Ink 3" (`uniqueName`).
pub fn unique_name(name: &str, taken: &[String]) -> String {
    let base = match clean_name(name) {
        n if n.is_empty() => "My brush".to_string(),
        n => n,
    };
    let is_taken = |n: &str| taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    if !is_taken(&base) {
        return base;
    }
    for n in 2.. {
        let tail = format!(" {n}");
        let try_name = format!("{}{tail}", base.chars().take(MAX_NAME - tail.len()).collect::<String>().trim());
        if !is_taken(&try_name) {
            return try_name;
        }
    }
    unreachable!()
}

/// A group name as it is kept: spaces tidied, cut to length. None when it is nothing, or is "My brushes" or a section name (`cleanGroup`).
pub fn clean_group(raw: &str) -> Option<String> {
    let g: String = tidy(raw).chars().take(MAX_GROUP).collect::<String>().trim().to_string();
    if g.is_empty() {
        return None;
    }
    let low = g.to_lowercase();
    (low != MY_GROUP.to_lowercase() && low != STARTERS_GROUP.to_lowercase() && !RESERVED.contains(&low.as_str())).then_some(g)
}

impl Library {
    /// The list kept in `file`, or an empty one when there is none (or it is not readable).
    pub fn load(file: Option<PathBuf>) -> Library {
        let text = file.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
        let kept: Value = text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let mut list = Vec::new();
        for p in kept["presets"].as_array().into_iter().flatten() {
            if list.len() >= MAX_PRESETS {
                break;
            }
            let (Some(id), Some(name)) = (p["id"].as_str(), p["name"].as_str()) else { continue };
            if p["pixel"]["kind"].as_str() != Some("dab") || !p["pixel"]["dab"].is_object() || list.iter().any(|s: &Saved| s.id == id) {
                continue;
            }
            let group = p["group"].as_str().and_then(clean_group).unwrap_or_else(|| MY_GROUP.to_string());
            list.push(Saved { id: id.into(), name: clean_name(name), group, dab: p["pixel"]["dab"].clone() });
        }
        Library { list, file, made: 0 }
    }

    /// A list that is not saved (tests).
    #[cfg(test)]
    pub fn unsaved() -> Library {
        Library::default()
    }

    #[cfg(test)]
    pub fn list(&self) -> &[Saved] {
        &self.list
    }

    /// The groups in use, "My brushes" first, then the rest by name.
    pub fn groups(&self) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        for s in &self.list {
            if !seen.iter().any(|g| g.to_lowercase() == s.group.to_lowercase()) {
                seen.push(s.group.clone());
            }
        }
        seen.sort_by(|a, b| (a != MY_GROUP, a.to_lowercase()).cmp(&(b != MY_GROUP, b.to_lowercase())));
        seen
    }

    pub fn in_group<'a>(&'a self, group: &'a str) -> impl Iterator<Item = &'a Saved> {
        self.list.iter().filter(move |s| s.group == group)
    }

    pub fn find(&self, id: &str) -> Option<&Saved> {
        self.list.iter().find(|s| s.id == id)
    }

    fn new_id(&mut self) -> String {
        self.made += 1;
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        format!("b{ms:x}{:x}", self.made)
    }

    /// Adds brushes read from another program's file, in a group of their own, with names that don't clash (`addShared`). How many went in.
    /// `taken` is the other names in the picker (the starters'), which a new name may not repeat either.
    pub fn add_imported(&mut self, items: &[(String, Value)], group: &str, taken: &[String]) -> usize {
        let group = clean_group(group).unwrap_or_else(|| MY_GROUP.to_string());
        let mut added = 0;
        for (name, dab) in items {
            if self.list.len() >= MAX_PRESETS {
                break;
            }
            let mut names: Vec<String> = taken.to_vec();
            names.extend(self.list.iter().map(|s| s.name.clone()));
            let name = unique_name(name, &names);
            let id = self.new_id();
            self.list.push(Saved { id, name, group: group.clone(), dab: dab.clone() });
            added += 1;
        }
        if added > 0 {
            self.save();
        }
        added
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let presets: Vec<Value> = self.list.iter().map(|s| json!({ "id": s.id, "name": s.name, "tool": "pixel", "pixel": { "kind": "dab", "dab": s.dab }, "group": s.group })).collect();
        write_atomic(file, serde_json::to_string(&json!({ "version": 1, "presets": presets })).unwrap_or_default().as_bytes());
    }

    #[cfg(test)]
    pub fn is_full(&self) -> bool {
        self.list.len() >= MAX_PRESETS
    }
}

fn shared() -> &'static Mutex<Library> {
    static L: OnceLock<Mutex<Library>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(Library::load(config_dir().map(|d| d.join("brushes.json")))))
}

/// The one list the window keeps (the import adds to it, the pixel brush picker reads it).
pub fn lib() -> MutexGuard<'static, Library> {
    shared().lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_tidied_and_never_clash() {
        assert_eq!(clean_name("  A   very   spaced name "), "A very spaced name");
        assert_eq!(clean_name(&"x".repeat(80)).chars().count(), 40);
        let taken = vec!["Ink".to_string(), "ink 2".to_string()];
        assert_eq!(unique_name("INK", &taken), "INK 3");
        assert_eq!(unique_name("Pen", &taken), "Pen");
        assert_eq!(unique_name("   ", &[]), "My brush");
        let long = "y".repeat(40);
        assert_eq!(unique_name(&long, &[long.clone()]).chars().count(), 40);
    }

    #[test]
    fn a_group_cannot_be_the_pickers_own_section() {
        assert_eq!(clean_group("  Procreate  pack "), Some("Procreate pack".into()));
        assert_eq!(clean_group("my BRUSHES"), None);
        assert_eq!(clean_group("Starters"), None);
        assert_eq!(clean_group("Recent"), None);
        assert_eq!(clean_group("   "), None);
    }

    #[test]
    fn brushes_land_in_their_group_and_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("frameling-brushlib-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("brushes.json");
        let _ = std::fs::remove_file(&file);
        let mut l = Library::load(Some(file.clone()));
        let dab = json!({ "tip": "round", "size": 12 });
        let n = l.add_imported(&[("Soft".into(), dab.clone()), ("Soft".into(), dab.clone()), ("Hard".into(), dab.clone())], "Krita pack", &["Hard".to_string()]);
        assert_eq!(n, 3);
        assert_eq!(l.groups(), vec!["Krita pack".to_string()]);
        let names: Vec<_> = l.in_group("Krita pack").map(|s| s.name.clone()).collect();
        assert_eq!(names, ["Soft", "Soft 2", "Hard 2"]);
        l.add_imported(&[("Loose".into(), dab.clone())], "", &[]);
        assert_eq!(l.groups(), vec![MY_GROUP.to_string(), "Krita pack".to_string()]);
        let again = Library::load(Some(file.clone()));
        assert_eq!(again.list(), l.list());
        let id = again.list()[0].id.clone();
        assert!(again.find(&id).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_list_stops_at_its_limit() {
        let mut l = Library::unsaved();
        let items: Vec<(String, Value)> = (0..MAX_PRESETS + 5).map(|i| (format!("b{i}"), json!({}))).collect();
        assert_eq!(l.add_imported(&items, "Big", &[]), MAX_PRESETS);
        assert!(l.is_full());
        assert_eq!(l.add_imported(&items[..1], "Big", &[]), 0);
    }
}

/// A saved brush as the pixel brush in hand takes it: whole, so nothing of the brush it replaces stays (a taper or sharpness it lacks is off).
pub fn as_brush_in_hand(dab: &Value) -> Value {
    let mut d = dab.clone();
    if let Some(o) = d.as_object_mut() {
        o.entry("taper").or_insert(Value::Null);
        o.entry("sharp").or_insert(Value::Bool(false));
    }
    d
}

/// Whether the brush in hand is this saved one (the numbers that make a brush what it is, within a hair, and its picture's size).
pub fn same_brush(hand: &Value, saved: &Value) -> bool {
    let close = |k: &str| match (hand[k].as_f64(), saved[k].as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-6,
        (None, None) => true,
        _ => false,
    };
    let same = |k: &str| hand[k] == saved[k] || (hand[k].is_null() && saved[k].is_null());
    ["size", "hardness", "angle", "roundness", "spacing", "scatter", "sizeJitter", "angleJitter", "flow", "opacity", "wet", "fadeLength"].iter().all(|k| close(k))
        && ["tip", "follow", "aliased"].iter().all(|k| same(k))
        && hand["picture"]["w"] == saved["picture"]["w"]
        && hand["picture"]["h"] == saved["picture"]["h"]
        && hand["picture"]["colours"] == saved["picture"]["colours"]
        && hand["dynamics"].as_array().map(Vec::len).unwrap_or(0) == saved["dynamics"].as_array().map(Vec::len).unwrap_or(0)
}

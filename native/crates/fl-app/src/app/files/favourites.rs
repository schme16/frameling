//! Your own starters for the New drawing screen (`src/ui/favourites.ts`): a set of Custom settings kept under a name, sitting beside
//! Doodle and Square. They live in `newdrawing.json` next to the settings you last started Custom with, in the shape the Electron
//! app keeps them (`{"last": .., "favourites": [{"id", "name", "spec"}]}`).

use super::new_doc::CustomSpec;
use serde_json::{Value, json};

pub const MAX_FAVOURITES: usize = 12;
pub const MAX_NAME: usize = 28;

#[derive(Clone, Debug, PartialEq)]
pub struct Favourite {
    pub id: String,
    pub name: String,
    /// The Custom settings it stands for. The name inside is not used.
    pub spec: CustomSpec,
}

/// A name as it is kept: spaces tidied, cut to length. Empty when nothing is in it.
pub fn clean_name(raw: &str) -> String {
    let t = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    t.chars().take(MAX_NAME).collect::<String>().trim().to_string()
}

/// A name that isn't taken (capitals ignored): "Film", then "Film 2", "Film 3". Never replaces a favourite quietly.
pub fn unique_name(name: &str, taken: &[String], base: &str) -> String {
    let c = clean_name(name);
    let root = if c.is_empty() { base.to_string() } else { c };
    let has = |n: &str| taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    if !has(&root) {
        return root;
    }
    let mut n = 2;
    loop {
        let tail = format!(" {n}");
        let head: String = root.chars().take(MAX_NAME.saturating_sub(tail.chars().count())).collect();
        let t = format!("{}{tail}", head.trim());
        if !has(&t) {
            return t;
        }
        n += 1;
    }
}

fn for_keeping(spec: &CustomSpec) -> CustomSpec {
    let mut s = CustomSpec::clean(&spec.to_json(false));
    s.away = None;
    s
}

/// What the name box starts with: "1920 x 1080, 24 fps", "Pixel 32 x 32 animation".
pub fn suggested_name(spec: &CustomSpec) -> String {
    let c = CustomSpec::clean(&spec.to_json(false));
    let (w, h) = (c.width as i64, c.height as i64);
    let anim = c.animate == Some(true);
    if c.pixel { format!("Pixel {w} x {h}{}", if anim { " animation" } else { "" }) } else { format!("{w} x {h}{}", if anim { format!(", {} fps", c.fps as i64) } else { String::new() }) }
}

/// The line under a favourite's name on its card.
/// The same line in the person's units (`favouriteSize`): pixel art is always pixels, a drawing in px is plain, and in mm, cm, in or
/// pt it follows the favourite's own dots per inch.
pub fn size_words_in(f: &Favourite, units: &str) -> String {
    let c = CustomSpec::clean(&f.spec.to_json(false));
    let (w, h) = (c.width as i64, c.height as i64);
    if c.pixel {
        format!("{w} x {h} pixels")
    } else if units == "px" || !fl_doc::edit_ops::is_unit(units) {
        format!("{w} x {h}")
    } else {
        fl_doc::edit_ops::format_size(c.width, c.height, units, super::new_doc::clean_dpi(c.dpi))
    }
}

/// What a favourite makes besides the size.
pub fn kind_words(f: &Favourite) -> String {
    let c = CustomSpec::clean(&f.spec.to_json(false));
    let what = if c.pixel { "Pixel art" } else { "Drawing" };
    if c.animate == Some(true) { format!("{what}, {} frames a second", c.fps as i64) } else { format!("{what}, one picture") }
}

impl Favourite {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "name": self.name, "spec": for_keeping(&self.spec).to_json(false)})
    }
}

/// Reads a saved list. Damaged entries are left out, names and ids are made unique, and the list keeps to its limit.
pub fn sanitize(raw: &Value) -> Vec<Favourite> {
    let Some(items) = raw.as_array() else { return Vec::new() };
    let mut out: Vec<Favourite> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    for item in items {
        if out.len() >= MAX_FAVOURITES {
            break;
        }
        let Some(spec) = item.get("spec").filter(|s| s.is_object()) else { continue };
        let id_in = item.get("id").and_then(Value::as_str).unwrap_or("");
        let id = if !id_in.is_empty() && !ids.iter().any(|i| i == id_in) { id_in.to_string() } else { format!("f{}x{}", out.len(), ids.len()) };
        let spec = for_keeping(&CustomSpec::clean(spec));
        let wanted = clean_name(item.get("name").and_then(Value::as_str).unwrap_or(""));
        let wanted = if wanted.is_empty() { suggested_name(&spec) } else { wanted };
        let name = unique_name(&wanted, &out.iter().map(|f| f.name.clone()).collect::<Vec<_>>(), "My starter");
        ids.push(id.clone());
        out.push(Favourite { id, name, spec });
    }
    out
}

/// Adds a favourite at the end. None when the list is full. The name is made unique rather than replacing one you have.
pub fn add(list: &[Favourite], name: &str, spec: &CustomSpec, id: String) -> Option<(Vec<Favourite>, Favourite)> {
    if list.len() >= MAX_FAVOURITES {
        return None;
    }
    let kept = for_keeping(spec);
    let wanted = if clean_name(name).is_empty() { suggested_name(&kept) } else { name.to_string() };
    let fav = Favourite { id, name: unique_name(&wanted, &list.iter().map(|f| f.name.clone()).collect::<Vec<_>>(), "My starter"), spec: kept };
    let mut out = list.to_vec();
    out.push(fav.clone());
    Some((out, fav))
}

pub fn rename(list: &[Favourite], id: &str, name: &str) -> Vec<Favourite> {
    let clean = clean_name(name);
    if clean.is_empty() {
        return list.to_vec();
    }
    let others: Vec<String> = list.iter().filter(|f| f.id != id).map(|f| f.name.clone()).collect();
    list.iter().map(|f| if f.id == id { Favourite { name: unique_name(&clean, &others, "My starter"), ..f.clone() } } else { f.clone() }).collect()
}

pub fn remove(list: &[Favourite], id: &str) -> Vec<Favourite> {
    list.iter().filter(|f| f.id != id).cloned().collect()
}

/// Moves one place along (-1 earlier, 1 later). At either end it stays put.
pub fn move_by(list: &[Favourite], id: &str, by: i32) -> Vec<Favourite> {
    let Some(i) = list.iter().position(|f| f.id == id) else { return list.to_vec() };
    let j = i as i32 + by;
    if j < 0 || j as usize >= list.len() {
        return list.to_vec();
    }
    let mut out = list.to_vec();
    out.swap(i, j as usize);
    out
}

/// Puts a removed favourite back where it was (for Undo on the toast).
pub fn restore(list: &[Favourite], fav: &Favourite, at: usize) -> Vec<Favourite> {
    if list.iter().any(|f| f.id == fav.id) {
        return list.to_vec();
    }
    let mut out = list.to_vec();
    out.insert(at.min(out.len()), fav.clone());
    out.truncate(MAX_FAVOURITES);
    out
}

/// The Custom settings a favourite stands for, with the name back at Untitled.
pub fn spec_of(f: &Favourite) -> CustomSpec {
    CustomSpec::starting(&f.spec.to_json(false))
}

// ---------------------------------------------------------------- the kept file

fn path() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("newdrawing.json"))
}

fn read_all() -> Value {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

pub fn load() -> Vec<Favourite> {
    sanitize(read_all().get("favourites").unwrap_or(&Value::Null))
}

static VERSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Changes whenever the kept list does, so an open sheet knows to read it again.
pub fn version() -> u64 {
    VERSION.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn save(list: &[Favourite]) {
    VERSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut all = read_all();
    all["favourites"] = Value::Array(list.iter().map(Favourite::to_json).collect());
    if let Some(p) = path() {
        let _ = super::disk::write_text(&p, &all.to_string());
    }
}

/// A new id: the time in base 36 and a counter.
pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let mut t = String::new();
    let mut v = ms;
    while v > 0 {
        t.insert(0, char::from_digit((v % 36) as u32, 36).unwrap());
        v /= 36;
    }
    format!("fav{t}{}", N.fetch_add(1, Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(w: f64, h: f64, pixel: bool, animate: bool) -> CustomSpec {
        CustomSpec { width: w, height: h, pixel, animate: Some(animate), ..CustomSpec::default() }
    }

    #[test]
    fn names_are_tidied_cut_and_made_unique() {
        assert_eq!(clean_name("  a   b  "), "a b");
        assert_eq!(clean_name(&"x".repeat(40)).chars().count(), 28);
        let taken = vec!["Film".to_string(), "film 2".to_string()];
        assert_eq!(unique_name("FILM", &taken, "My starter"), "FILM 3");
        assert_eq!(unique_name("", &[], "My starter"), "My starter");
    }

    #[test]
    fn the_suggested_name_says_what_it_makes() {
        assert_eq!(suggested_name(&spec(1920.0, 1080.0, false, true)), "1920 x 1080, 12 fps");
        assert_eq!(suggested_name(&spec(32.0, 32.0, true, true)), "Pixel 32 x 32 animation");
        assert_eq!(suggested_name(&spec(32.0, 32.0, true, false)), "Pixel 32 x 32");
    }

    #[test]
    fn adding_keeps_to_twelve_and_never_replaces() {
        let mut list: Vec<Favourite> = Vec::new();
        for i in 0..12 {
            list = add(&list, "Film", &spec(100.0, 100.0, false, false), format!("f{i}")).unwrap().0;
        }
        assert_eq!(list[1].name, "Film 2");
        assert!(add(&list, "More", &spec(1.0, 1.0, false, false), "x".into()).is_none());
    }

    #[test]
    fn move_remove_and_restore() {
        let mut list: Vec<Favourite> = Vec::new();
        for (i, n) in ["A", "B", "C"].iter().enumerate() {
            list = add(&list, n, &spec(10.0, 10.0, false, false), format!("f{i}")).unwrap().0;
        }
        let list2 = move_by(&list, "f0", 1);
        assert_eq!(list2.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["B", "A", "C"]);
        assert_eq!(move_by(&list, "f0", -1), list);
        let gone = remove(&list, "f1");
        assert_eq!(gone.len(), 2);
        assert_eq!(restore(&gone, &list[1], 1), list);
        assert_eq!(restore(&list, &list[1], 0), list);
    }

    #[test]
    fn a_saved_list_is_read_back_the_way_electron_writes_it() {
        let raw = json!([
            {"id": "a", "name": "Film", "spec": {"width": 1920, "height": 1080, "fps": 24, "pixel": false, "pixelSize": 8, "animate": true}},
            {"id": "a", "name": "film", "spec": {"width": 16, "height": 16, "pixel": true}},
            {"name": "no spec"},
            "junk"
        ]);
        let l = sanitize(&raw);
        assert_eq!(l.len(), 2);
        assert_eq!(l[1].name, "film 2");
        assert_ne!(l[0].id, l[1].id);
        assert_eq!(size_words_in(&l[0], "px"), "1920 x 1080");
        assert_eq!(size_words_in(&l[0], "in"), "20 x 11.25 in");
        assert_eq!(kind_words(&l[0]), "Drawing, 24 frames a second");
        assert_eq!(kind_words(&l[1]), "Pixel art, one picture");
        assert_eq!(sanitize(&Value::Array(l.iter().map(Favourite::to_json).collect())), l);
    }
}

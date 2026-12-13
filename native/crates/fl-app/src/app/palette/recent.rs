//! The palettes used lately, newest first, so one is a click away again. Kept between launches in `recent-palettes.json` beside the
//! other settings. A palette is noted when it replaces the drawing's palette (a starter, a file, a picture, the drawing's colours), and
//! so is the one it replaced, as it was, so switching away and back loses nothing.

use crate::app::shell::prefs::{config_dir, write_atomic};
use fl_pixel::palette::Palette;
use serde_json::Value;
use std::cell::RefCell;
use std::path::PathBuf;

/// How many palettes the list keeps.
pub const KEEP: usize = 8;

/// The list with `p` at the front: once (the same colours and ramps count as the same palette, whatever its name), at most `KEEP` long.
/// An empty palette is not kept.
pub fn noted(list: &[Palette], p: &Palette) -> Vec<Palette> {
    if p.colors.is_empty() {
        return list.to_vec();
    }
    let mut out = vec![p.clone()];
    out.extend(list.iter().filter(|q| !same_palette(q, p)).cloned());
    out.truncate(KEEP);
    out
}

/// The same colours (case aside) in the same ramps.
pub fn same_palette(a: &Palette, b: &Palette) -> bool {
    a.ramps == b.ramps && a.colors.len() == b.colors.len() && a.colors.iter().zip(&b.colors).all(|(x, y)| x.eq_ignore_ascii_case(y))
}

/// The recent palettes other than the one in use, newest first.
pub fn others(list: &[Palette], current: &Palette) -> Vec<Palette> {
    list.iter().filter(|p| !same_palette(p, current)).cloned().collect()
}

fn from_json(v: &Value) -> Vec<Palette> {
    v.as_array().map(|a| a.iter().filter_map(Palette::from_json).filter(|p| !p.colors.is_empty()).take(KEEP).collect()).unwrap_or_default()
}

struct Kept {
    list: Vec<Palette>,
    file: Option<PathBuf>,
}

thread_local! {
    static KEPT: RefCell<Option<Kept>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Kept) -> R) -> R {
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        let kept = k.get_or_insert_with(|| {
            // Tests never touch the settings folder.
            let file = if cfg!(test) { None } else { config_dir().map(|d| d.join("recent-palettes.json")) };
            let list = file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| from_json(&v)).unwrap_or_default();
            Kept { list, file }
        });
        f(kept)
    })
}

/// The recent palettes, newest first.
pub fn list() -> Vec<Palette> {
    with(|k| k.list.clone())
}

/// A palette was used: it goes to the front and the list is saved.
pub fn note(p: &Palette) {
    with(|k| {
        let next = noted(&k.list, p);
        if next == k.list {
            return;
        }
        k.list = next;
        if let Some(f) = &k.file {
            let v = Value::Array(k.list.iter().map(Palette::to_json).collect());
            write_atomic(f, serde_json::to_string(&v).unwrap_or_default().as_bytes());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pal(name: &str, colors: &[&str]) -> Palette {
        Palette::new(name, colors, &[])
    }

    #[test]
    fn a_palette_noted_again_moves_to_the_front_once() {
        let a = pal("A", &["#000000", "#ffffff"]);
        let b = pal("B", &["#ff0000"]);
        let list = noted(&noted(&[], &a), &b);
        let list = noted(&list, &pal("A renamed", &["#000000", "#FFFFFF"]));
        assert_eq!(list.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["A renamed", "B"]);
    }

    #[test]
    fn the_list_keeps_eight_and_skips_empty_palettes() {
        let mut list = Vec::new();
        for i in 0..12 {
            list = noted(&list, &pal(&format!("P{i}"), &[&format!("#0000{i:02x}")]));
        }
        assert_eq!(list.len(), KEEP);
        assert_eq!(list[0].name, "P11");
        assert_eq!(noted(&list, &pal("empty", &[])), list);
    }

    #[test]
    fn the_palette_in_use_is_left_out_of_the_choices() {
        let a = pal("A", &["#000000"]);
        let b = pal("B", &["#111111"]);
        let list = noted(&noted(&[], &a), &b);
        assert_eq!(others(&list, &b), vec![a]);
    }

    #[test]
    fn a_damaged_file_reads_as_what_it_can() {
        let v = serde_json::json!([{"name": "A", "colors": ["#000000"]}, 5, {"name": "none", "colors": []}]);
        assert_eq!(from_json(&v).len(), 1);
    }
}

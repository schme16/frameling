//! A save that changes nothing leaves the file the same, byte for byte, so git (or anything that watches files) sees no
//! change where there is none. Every example is saved as the app makes it, opened, and saved again: the three files match.
//! The loader keeps a file's fields in the file's order (`fl-format/src/load/order.rs`), which is what makes this hold.

use super::templates;
use fl_format::load::load_file;
use fl_format::save::{save_file, SaveOptions};

const WHEN: &str = "2026-12-24T00:00:00.000Z";
/// The entries of a `.frameling`, by name.
fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut e = z.by_index(i).unwrap();
            let name = e.name().unwrap().into_owned();
            let mut b = Vec::new();
            e.read_to_end(&mut b).unwrap();
            (name, b)
        })
        .collect()
}

/// Where two saves part ways, in words a person can act on: the entry, and the text either side of the first difference.
fn first_difference(a: &[u8], b: &[u8]) -> Option<String> {
    if a == b {
        return None;
    }
    let (ea, eb) = (entries(a), entries(b));
    let names = |e: &[(String, Vec<u8>)]| e.iter().map(|x| x.0.clone()).collect::<Vec<_>>();
    if names(&ea) != names(&eb) {
        return Some(format!("the entries differ: {:?} against {:?}", names(&ea), names(&eb)));
    }
    for ((name, x), (_, y)) in ea.iter().zip(&eb) {
        if x != y {
            let at = x.iter().zip(y.iter()).position(|(p, q)| p != q).unwrap_or(x.len().min(y.len()));
            let from = at.saturating_sub(90);
            let show = |v: &[u8]| String::from_utf8_lossy(&v[from..(at + 90).min(v.len())]).into_owned();
            return Some(format!("{name} at byte {at}:\n  first:  {}\n  second: {}", show(x), show(y)));
        }
    }
    Some("the same entries, packed differently".into())
}

#[test]
fn saving_again_changes_nothing() {
    let mut wrong = Vec::new();
    for t in templates::all() {
        let (doc, blobs) = t.make();
        let first = save_file(&doc, &blobs, "steady", WHEN, &SaveOptions::default()).unwrap();
        let opened = load_file(&first).unwrap_or_else(|p| panic!("{} would not open: {}", t.id, p.message));
        let second = save_file(&opened.doc, &opened.blobs, "steady", WHEN, &SaveOptions::default()).unwrap();
        let opened = load_file(&second).unwrap();
        let third = save_file(&opened.doc, &opened.blobs, "steady", WHEN, &SaveOptions::default()).unwrap();
        if let Some(why) = first_difference(&first, &second) {
            wrong.push(format!("{}: saved as made, then opened and saved: {why}", t.id));
        }
        if let Some(why) = first_difference(&second, &third) {
            wrong.push(format!("{}: opened and saved twice: {why}", t.id));
        }
    }
    assert!(wrong.is_empty(), "{} saves changed a file that had not changed:\n{}", wrong.len(), wrong.join("\n"));
}

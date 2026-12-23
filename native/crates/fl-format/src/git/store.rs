//! The form git keeps a drawing in (`frameling --git-clean`, `--git-smudge`, a git filter).
//!
//! A `.frameling` is a zip whose words are squeezed. Squeezed bytes change all over when one stroke changes, so git has to
//! keep nearly the whole file again for every small edit. The same zip with nothing squeezed changes only where the drawing
//! did, and git's own packing then keeps a small edit small. So going into git the file is unsqueezed (`unsqueezed`), and
//! coming out it is squeezed again exactly as Frameling saves it (`squeezed`): the file on disk is the file that was saved,
//! byte for byte. Both forms are real `.frameling` files that open anywhere; nothing is left out of either.

use crate::load::MAX_UNZIPPED;
use crate::save::{stored_by_name, zip_entries, SavedEntry};
use serde_json::Value;
use std::io::Read;

/// Every entry of a zip in its order, with the time the manifest says the file was first saved. None when this is not a zip
/// that can be read whole.
fn entries(file: &[u8]) -> Option<(Vec<(String, Vec<u8>)>, String)> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).ok()?;
    let mut out = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).ok()?;
        if f.is_dir() {
            continue;
        }
        if f.size() > MAX_UNZIPPED {
            return None;
        }
        let name = f.name().ok()?.into_owned();
        let mut bytes = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut bytes).ok()?;
        out.push((name, bytes));
    }
    let created = out.iter().find(|(n, _)| n == "manifest.json").and_then(|(_, b)| serde_json::from_slice::<Value>(b).ok()).and_then(|m| m.get("created")?.as_str().map(str::to_string));
    Some((out, created.unwrap_or_default()))
}

fn rewritten(file: &[u8], stored: impl Fn(&str) -> bool) -> Option<Vec<u8>> {
    let (list, created) = entries(file)?;
    // Only a drawing: any other zip is left alone.
    if !list.iter().any(|(n, _)| n == "manifest.json") {
        return None;
    }
    let list: Vec<SavedEntry> = list.into_iter().map(|(name, bytes)| SavedEntry { stored: stored(&name), name, bytes }).collect();
    zip_entries(&list, &created).ok()
}

/// The file with nothing squeezed, for git to keep. None when it is not a drawing: pass it through as it is.
pub fn unsqueezed(file: &[u8]) -> Option<Vec<u8>> {
    rewritten(file, |_| true)
}

/// The file as Frameling saves it. None when it is not a drawing: pass it through as it is.
pub fn squeezed(file: &[u8]) -> Option<Vec<u8>> {
    rewritten(file, stored_by_name)
}

/// The file is a zip with nothing squeezed: the form `unsqueezed` writes.
pub fn is_unsqueezed(file: &[u8]) -> bool {
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(file)) else { return false };
    !zip.is_empty() && (0..zip.len()).all(|i| zip.by_index_raw(i).is_ok_and(|f| f.compression() == zip::CompressionMethod::Stored))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_a_drawing_is_passed_through() {
        assert!(unsqueezed(b"").is_none() && squeezed(b"hello").is_none());
        assert!(!is_unsqueezed(b"hello"));
        // A zip that is not a drawing.
        let other = zip_entries(&[SavedEntry { name: "a.txt".into(), bytes: b"hello hello hello".to_vec(), stored: false }], "").unwrap();
        assert!(unsqueezed(&other).is_none() && squeezed(&other).is_none());
    }
}

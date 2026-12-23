//! The form git keeps a drawing in (`fl_format::git::store`): unsqueezed going in, squeezed again coming out, and the file that
//! comes out is the file that was saved, byte for byte.

use fl_format::git::store::{is_unsqueezed, squeezed, unsqueezed};
use fl_format::load::load_file;
use fl_format::save::{files_to_save, save_file, stored_by_name, SaveOptions};
use std::path::PathBuf;

const WHEN: &str = "2026-12-24T00:00:00.000Z";

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/file")
}

/// Every golden file that opens, saved the way the app saves it: with a little picture, and its undo steps when it has some.
fn saved_files() -> Vec<(String, Vec<u8>)> {
    let index: Vec<String> = serde_json::from_slice(&std::fs::read(dir().join("index.json")).unwrap()).unwrap();
    let preview = b"\x89PNG\r\n\x1a\nnot really a picture, but bytes all the same";
    let mut out = Vec::new();
    for name in index {
        let Ok(l) = load_file(&std::fs::read(dir().join(format!("{name}.frameling"))).unwrap()) else { continue };
        let stacks = l.history.as_ref().map(|h| h.as_stacks(fl_format::history::DEFAULT_HISTORY_STEPS));
        let source = stacks.as_ref().map(|(undo, redo)| fl_format::history::HistorySource { doc: &l.doc, undo, redo });
        let opts = SaveOptions { history: source.as_ref(), preview: Some(preview), ..SaveOptions::default() };
        if let Ok(bytes) = save_file(&l.doc, &l.blobs, "test", WHEN, &opts) {
            // What the writer squeezes is what `stored_by_name` says it does: the way back depends on it.
            for e in files_to_save(&l.doc, &l.blobs, "test", WHEN, &opts).unwrap() {
                assert_eq!(e.stored, stored_by_name(&e.name), "{name}: {}", e.name);
            }
            out.push((name, bytes));
        }
    }
    assert!(out.len() >= 40, "only {} files", out.len());
    out
}

#[test]
fn in_and_out_again_is_the_saved_file_byte_for_byte() {
    let mut bigger = 0;
    for (name, saved) in saved_files() {
        let kept = unsqueezed(&saved).unwrap_or_else(|| panic!("{name}: not read as a drawing"));
        assert!(is_unsqueezed(&kept) && !is_unsqueezed(&saved), "{name}");
        assert!(squeezed(&kept).unwrap() == saved, "{name}: out of git, the file is not the one that was saved");
        // Doing either twice changes nothing, so git never sees a change that is not one.
        assert!(unsqueezed(&kept).unwrap() == kept, "{name}");
        assert!(squeezed(&saved).unwrap() == saved, "{name}");
        // What git keeps is a drawing too: it opens, the same, with nothing to mend, undo steps and all.
        let (a, b) = (load_file(&saved).unwrap(), load_file(&kept).unwrap());
        assert_eq!(a.to_plain(), b.to_plain(), "{name}");
        assert_eq!(a.history.is_some(), b.history.is_some(), "{name}");
        assert_eq!(fl_format::git::text::entry(&kept, "preview.png"), fl_format::git::text::entry(&saved, "preview.png"), "{name}");
        bigger += (kept.len() > saved.len()) as usize;
    }
    assert!(bigger > 20, "unsqueezed should be the bigger form ({bigger})");
}

#[test]
fn a_file_from_an_older_frameling_settles_after_one_trip() {
    // The golden files were written by another writer: out of git they are squeezed our way, and from then on nothing moves.
    for name in ["kitchen-sink", "template-walk-cycle", "history-vector"] {
        let old = std::fs::read(dir().join(format!("{name}.frameling"))).unwrap();
        let kept = unsqueezed(&old).unwrap();
        let out = squeezed(&kept).unwrap();
        assert!(unsqueezed(&out).unwrap() == kept, "{name}: git would see a change after checkout");
        assert_eq!(load_file(&out).unwrap().to_plain(), load_file(&old).unwrap().to_plain(), "{name}");
    }
}

//! What sharing does to the drawing: a reviewer's comments go in quietly (no step in Undo, one patch per note, never the whole list),
//! or as one step Keep makes, and a drawing's changes reach a reviewer only as what a reviewer may have.

use super::*;
use fl_share::review::wire::{FromReviewer, read_from_reviewer};
use fl_format::patch::Seg;

fn doc() -> Value {
    json!({"format": "frameling", "version": 5, "id": "d1", "name": "Ball", "width": 100, "height": 100, "fps": 12, "length": 10, "layers": [], "drawings": {}, "clips": [], "markers": [], "swatches": [], "notes": [{"id": "mine", "x": 1, "y": 1, "text": "own"}]})
}

fn note(id: &str, text: &str) -> ReviewItem {
    match read_from_reviewer(&json!({"t": "note", "id": id, "x": 5, "y": 6, "text": text, "frame": 3}), 1.0) {
        Some(FromReviewer::Item(i)) => i,
        other => panic!("{other:?}"),
    }
}

fn entries(items: Vec<ReviewItem>) -> Vec<fl_share::review::inbox::InboxEntry> {
    let mut inbox = Inbox::new();
    for i in items {
        inbox.add(0, "Sam", i, 100.0, false);
    }
    inbox.entries().to_vec()
}

#[test]
fn a_quiet_keep_adds_the_note_with_no_step_in_undo_and_as_one_patch() {
    let mut store = Store::new(doc());
    let mut wrote = 0;
    let es = entries(vec![note("n1", "Fix the eye")]);
    assert!(store.update_quiet(|d| wrote = write_into(d, &es, true)));
    assert_eq!(wrote, 1);
    assert!(!store.can_undo(), "a reviewer's note is never the sharer's last action");
    let notes = store.doc()["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[1]["id"], "rq0-n1");
    assert_eq!((notes[1]["by"].as_str(), notes[1]["frame"].as_i64()), (Some("Sam"), Some(3)));
    // One note is one patch at the end of the list, not the whole list rewritten.
    let ps = store.last_patches();
    assert!(ps.iter().all(|p| p.path.len() >= 2 && p.path[0].is_key("notes")), "{:?}", ps.iter().map(|p| p.to_value()).collect::<Vec<_>>());
    assert!(ps.iter().any(|p| matches!(p.path.get(1), Some(Seg::Index(1)))));
}

#[test]
fn keeping_twice_changes_nothing_and_a_kept_step_is_one_undo() {
    let mut store = Store::new(doc());
    let es = entries(vec![note("n1", "One"), note("n2", "Two")]);
    let mut wrote = 0;
    store.update("Keep reviewers' comments", |d| wrote = write_into(d, &es, false), UpdateOpts::default());
    assert_eq!(wrote, 2);
    assert_eq!(store.doc()["notes"].as_array().unwrap().len(), 3);
    assert!(store.can_undo());
    let mut again = 0;
    store.update("Keep again", |d| again = write_into(d, &es, false), UpdateOpts::default());
    assert_eq!(again, 0);
    store.undo();
    store.undo();
    assert_eq!(store.doc()["notes"].as_array().unwrap().len(), 1, "Undo takes the comments back and leaves the sharer's own note");
}

#[test]
fn what_a_reviewer_is_sent_leaves_out_the_sharers_notes_and_everything_else_private() {
    let d = doc();
    let sent = for_reviewer(&d);
    assert!(sent.get("notes").is_none() && sent.get("swatches").is_none() && sent.get("markers").is_none());
    assert_eq!(sent["name"], "Ball");
    // A drawing packs to bytes that open again, so a reviewer can be sent one.
    let bytes = pack(&sent, &fl_format::blobs::Blobs::default()).unwrap();
    let back = fl_format::load::load_file(&bytes).unwrap();
    assert_eq!(back.doc["name"], "Ball");
}

#[test]
fn patches_that_carry_bytes_send_the_whole_drawing_instead() {
    use fl_format::patch::Patch;
    let plain = Patch::replace(vec![Seg::from("name")], json!("x"));
    let blob = Patch::replace(vec![Seg::from("drawings"), Seg::from("d1")], json!({"pixels": {"$blob": "k1"}}));
    assert!(!has_blobs(&[plain.clone()]));
    assert!(has_blobs(&[plain.clone(), blob]));
    // A pixel stroke's patch names the blob in its path and holds only the key: it must send the whole drawing too.
    let by_path = Patch::replace(vec![Seg::from("drawings"), Seg::from("d1"), Seg::from("pixels"), Seg::from("$blob")], json!("drawing:d1"));
    assert!(has_blobs(&[plain, by_path]));
}

#[test]
fn a_comments_file_brought_in_lands_in_the_inbox_and_reads_cleanly() {
    let file = fl_share::review::comments::write_comments("Sam", &[note("a", "From a file")], 5.0);
    let mut s = entries_of_file(&file);
    assert_eq!(s.len(), 1);
    assert_eq!(s.pop().unwrap().by, "Sam");
    assert!(read_comments("not a file", 0.0).is_none());
}

fn entries_of_file(text: &str) -> Vec<fl_share::review::inbox::InboxEntry> {
    let f = read_comments(text, 1.0).unwrap();
    entries(f.items).into_iter().map(|mut e| {
        e.by = f.from.clone();
        e
    }).collect()
}

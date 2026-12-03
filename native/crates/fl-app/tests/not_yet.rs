//! No "not in the native app yet" text anywhere a person can see it, except the few that still wait on a big job.
//!
//! The scan reads every Rust file under `crates/*/src` and looks at each line that is not a comment. A line that holds one of the
//! waiting phrases below must be on the allow-list, and every allow-list entry must still be there, so the list can only shrink:
//! finish the job, delete the words and the entry together. `native/scripts/command-coverage.sh` is the other half: it checks the
//! running app has a handler for every command and a real panel behind every panel id.

use std::fs;
use std::path::{Path, PathBuf};

/// Phrases that say a feature is not here yet (compared in lower case).
const WAITING: &[&str] = &[
    "not in the native app",
    "isn't in the native app",
    "aren't in the native app",
    "native app yet",
    "to the native app with",
    "to the new frameling later",
    "in the native app later",
    "later in the native app",
    "arrives with",
    "not_yet",
    "not here yet",
    "new frameling yet",
    "later version of the new",
    "not made by this version",
];

/// What still waits on a big job: the file, a few of the words on the line, and the board task that will remove it.
const ALLOWED: &[(&str, &str, &str)] = &[
    // The Camera and Library panels are only a stand-in with a heading until their own tasks build them.
    ("fl-app/src/app/dock/panel.rs", "\"Not in the native app yet\"", "native-camera-panel, native-library-panel"),
    // Playing every artboard one after another needs the shots player.
    ("fl-app/src/app/boards/panel.rs", "Play all in order isn't in the native app yet", "native-shots-player"),
    // Cutting a variation to another size when the animation has a camera of its own needs each camera key zoomed.
    ("fl-doc/src/boards/variation_ops.rs", "That comes later in the native app", "native-variation-camera"),
    // A brush made from vector shapes is part of the brush, tip and stick work, which another task covers.
    ("fl-app/src/app/draw/pixel/select.rs", "comes to the new Frameling later", "the brush, tip and stick task"),
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn nothing_says_not_yet_except_what_waits_on_a_big_job() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for c in fs::read_dir(&crates).unwrap().flatten() {
        rust_files(&c.path().join("src"), &mut files);
    }
    assert!(files.len() > 200, "the scan found only {} files", files.len());
    let mut used = vec![false; ALLOWED.len()];
    let mut found = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(&crates).unwrap().to_string_lossy().replace('\\', "/");
        let text = fs::read_to_string(f).unwrap();
        for (n, line) in text.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("//") {
                continue;
            }
            let low = line.to_lowercase();
            if !WAITING.iter().any(|w| low.contains(w)) {
                continue;
            }
            match ALLOWED.iter().position(|(file, words, _)| rel.ends_with(file) && line.contains(words)) {
                Some(i) => used[i] = true,
                None => found.push(format!("{rel}:{}: {}", n + 1, line.trim())),
            }
        }
    }
    assert!(found.is_empty(), "words that say \"not yet\" came back (build it, or put it on the allow-list with its task):\n{}", found.join("\n"));
    let stale: Vec<&str> = ALLOWED.iter().zip(&used).filter(|(_, u)| !**u).map(|(a, _)| a.0).collect();
    assert!(stale.is_empty(), "these allow-list entries no longer match anything, so take them off: {stale:?}");
}

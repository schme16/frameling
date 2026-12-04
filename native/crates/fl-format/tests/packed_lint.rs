//! Nobody reads a drawing straight out of the table.
//!
//! A big vector drawing can be kept packed (`fl_format::packed`), so `doc["drawings"][id]` may be a stub, not the drawing. Code that
//! looks inside a drawing asks `packed::drawing` (or `resolve`); code that changes one asks `packed::drawing_mut` or goes through a `Draft`
//! path. This test reads the program's own source and fails on the ways of reaching one drawing that skip that, except on lines that
//! say they are about pixel, tile or camera drawings (never packed).

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name != "tests" && name != "target" && name != "examples" {
                rust_files(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn bad(line: &str) -> bool {
    let reads = line.contains("get(\"drawings\").and_then(|") && line.contains(".get(")
        || line.contains("get(\"drawings\")?.get(")
        || line.contains("[\"drawings\"].get(")
        || line.contains("[\"drawings\"].get_mut(")
        || line.contains("get_mut(\"drawings\").and_then(|") && line.contains(".get_mut(")
        || (line.contains("[\"drawings\"][") && line.contains(".clone()"));
    if !reads {
        return false;
    }
    let l = line.to_lowercase();
    !(l.contains("pixel") || l.contains("tile") || l.contains("camera") || l.contains("block_of") || l.contains("packed::"))
}

#[test]
fn no_code_reads_one_drawing_without_asking_the_packed_module() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    rust_files(&crates, &mut files);
    let mut found = Vec::new();
    for f in files {
        // Pixel, tile and camera drawings are never packed, and an importer builds a document that has nothing packed in it.
        let name = f.to_string_lossy().replace('\\', "/"); // Windows paths use backslashes
        if ["packed.rs", "/tiles/", "camera.rs", "fl-import/", "tileset.rs"].iter().any(|x| name.contains(x)) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        // The tests at the foot of a file build and read plain documents.
        let body = text.split("#[cfg(test)]").next().unwrap_or("");
        for (i, line) in body.lines().enumerate() {
            if !line.trim_start().starts_with("//") && bad(line) {
                found.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
            }
        }
    }
    assert!(found.is_empty(), "these read a drawing without `packed::drawing` / `drawing_mut`:\n{}", found.join("\n"));
}

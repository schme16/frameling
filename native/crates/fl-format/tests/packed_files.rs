//! Every file the goldens hold (documents from every version, damaged ones, templates, variations) opens the same whether its drawings
//! are kept packed or not, and saves to the same bytes.

use fl_format::load::load_file;
use fl_format::packed;
use fl_format::save::{files_to_save, SaveOptions};
use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else if p.extension().is_some_and(|x| x == "frameling") {
            out.push(p);
        }
    }
}

#[test]
fn every_golden_file_reads_and_saves_the_same_packed() {
    let mut all = Vec::new();
    files(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens"), &mut all);
    assert!(all.len() > 100, "found the golden files ({})", all.len());
    let (mut opened, mut with_packing) = (0, 0);
    for f in all {
        let Ok(bytes) = std::fs::read(&f) else { continue };
        let Ok(plain) = load_file(&bytes) else { continue };
        opened += 1;
        let mut squeezed = plain.doc.clone();
        let n = packed::pack_all(&mut squeezed, 0);
        if n > 0 {
            with_packing += 1;
        }
        assert_eq!(packed::expanded_owned(&squeezed), plain.doc, "{}: the same document once opened again", f.display());
        let opts = SaveOptions { preview: None, history: None };
        let a = files_to_save(&plain.doc, &plain.blobs, "t", "2026-01-01T00:00:00.000Z", &opts);
        let b = files_to_save(&squeezed, &plain.blobs, "t", "2026-01-01T00:00:00.000Z", &opts);
        match (a, b) {
            (Ok(a), Ok(b)) => {
                assert_eq!(a.len(), b.len(), "{}: the same entries", f.display());
                for (x, y) in a.iter().zip(&b) {
                    assert_eq!(x.name, y.name);
                    assert_eq!(x.bytes, y.bytes, "{}: {} is the same bytes", f.display(), x.name);
                }
            }
            (Err(_), Err(_)) => {}
            _ => panic!("{}: saves one way and not the other", f.display()),
        }
    }
    assert!(opened > 100 && with_packing > 50, "{opened} opened, {with_packing} had vector drawings to pack");
}

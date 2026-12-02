//! The theme maker held to today's TypeScript (`goldens/themes/model.json.gz`, written by `test/native/themes.gen.test.ts`).

use std::collections::HashSet;
use std::io::Read;
use std::path::PathBuf;

use serde_json::Value;

use super::check::{check_contrast, checks, fix_pair};
use super::model::{self, Imported, Made};
use super::starter::palette_from_colour;
use super::tokens::{Tokens, derive_tokens, switch_snap_mode};
use crate::app::shell::theme::Mode;

fn golden() -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/themes/model.json.gz");
    let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut s = String::new();
    flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut s).unwrap();
    serde_json::from_str(&s).unwrap()
}

fn mode(v: &Value) -> Mode {
    if v.as_str() == Some("light") { Mode::Light } else { Mode::Dark }
}

fn tokens(v: &Value) -> Tokens {
    v.as_object().unwrap().iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect()
}

fn same(label: &str, got: &Tokens, want: &Tokens) {
    let mut keys: Vec<&String> = want.keys().chain(got.keys()).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        assert_eq!(got.get(k), want.get(k), "{label}: {k}");
    }
}

#[test]
fn derived_colours_match() {
    let g = golden();
    for (i, c) in g["derive"].as_array().unwrap().iter().enumerate() {
        let changed: Option<Vec<String>> = c["changed"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap().to_string()).collect());
        let refs: Option<Vec<&str>> = changed.as_ref().map(|v| v.iter().map(String::as_str).collect());
        same(&format!("derive {i}"), &derive_tokens(&tokens(&c["tokens"]), mode(&c["mode"]), refs.as_deref()), &tokens(&c["out"]));
    }
}

#[test]
fn partial_themes_are_completed_the_same() {
    let g = golden();
    let (dark, light) = (tokens(&g["defaults"]["dark"]), tokens(&g["defaults"]["light"]));
    for (i, c) in g["complete"].as_array().unwrap().iter().enumerate() {
        let m = mode(&c["mode"]);
        let got = model::complete_tokens(c["partial"].as_object().unwrap(), m, if m == Mode::Dark { &dark } else { &light });
        same(&format!("complete {i}"), &got, &tokens(&c["out"]));
    }
}

#[test]
fn a_palette_from_one_colour_matches() {
    let g = golden();
    for c in g["starter"].as_array().unwrap() {
        let seed = c["seed"].as_str().unwrap();
        same(&format!("starter {seed}"), &palette_from_colour(seed, mode(&c["mode"])), &tokens(&c["out"]));
    }
}

#[test]
fn contrast_checks_and_fixes_match() {
    let g = golden();
    let ids: Vec<String> = checks().into_iter().map(|c| c.id).collect();
    let want_ids: Vec<String> = g["checkIds"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(ids, want_ids);
    for (i, c) in g["check"].as_array().unwrap().iter().enumerate() {
        let t = tokens(&c["tokens"]);
        let got = check_contrast(&t);
        let want = c["results"].as_array().unwrap();
        assert_eq!(got.len(), want.len());
        for (r, w) in got.iter().zip(want) {
            assert_eq!(r.check.id, w["id"].as_str().unwrap(), "set {i}");
            assert!((r.ratio - w["ratio"].as_f64().unwrap()).abs() < 1e-9, "set {i} {}: {} vs {}", r.check.id, r.ratio, w["ratio"]);
            assert_eq!(r.level.name(), w["level"].as_str().unwrap(), "set {i} {}", r.check.id);
            assert_eq!(r.message, w["message"].as_str().unwrap(), "set {i} {}", r.check.id);
        }
        for f in c["fixes"].as_array().unwrap() {
            let id = f["id"].as_str().unwrap();
            let r = got.iter().find(|r| r.check.id == id).unwrap();
            assert_eq!(fix_pair(&t, &r.check), f["value"].as_str().unwrap(), "set {i} fix {id}");
        }
    }
}

#[test]
fn names_files_and_snap_colours_match() {
    let g = golden();
    for c in g["uniq"].as_array().unwrap() {
        let taken: Vec<String> = c["taken"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        assert_eq!(model::unique_name(c["name"].as_str().unwrap(), &taken), c["out"].as_str().unwrap(), "{c}");
    }
    for c in g["files"].as_array().unwrap() {
        let m = Made { id: "x".into(), name: c["name"].as_str().unwrap().into(), mode: Mode::Dark, based_on: None, tokens: Tokens::new() };
        assert_eq!(model::theme_file_name(&m), c["out"].as_str().unwrap());
    }
    for (i, c) in g["snaps"].as_array().unwrap().iter().enumerate() {
        let from = mode(&c["from"]);
        same(&format!("snap {i}"), &switch_snap_mode(&tokens(&c["tokens"]), from, from.other()), &tokens(&c["out"]));
    }
}

#[test]
fn a_theme_file_reads_the_same_and_writes_the_same() {
    let g = golden();
    let (dark, light) = (tokens(&g["defaults"]["dark"]), tokens(&g["defaults"]["light"]));
    let names: Vec<String> = g["builtInNames"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    let ids = HashSet::new();
    let base = |m: Mode| if m == Mode::Dark { dark.clone() } else { light.clone() };
    for (text, want) in g["texts"].as_array().unwrap().iter().zip(g["imports"].as_array().unwrap()) {
        let got = model::import_theme_text(text.as_str().unwrap(), 0, &names, &ids, &base);
        match (got, want["ok"].as_bool().unwrap()) {
            (Imported::Ok(t), true) => {
                assert_eq!(t.name, want["name"].as_str().unwrap());
                assert_eq!(t.mode, mode(&want["mode"]));
                same(&format!("import {}", t.name), &t.tokens, &tokens(&want["tokens"]));
                assert!(t.id.starts_with("my-"));
            }
            (Imported::Err(e), false) => assert_eq!(e, want["error"].as_str().unwrap()),
            (Imported::Ok(_), false) => panic!("took a bad file: {}", want["error"]),
            (Imported::Err(e), true) => panic!("refused a good file: {e}"),
        }
    }
    // Writing: the same words, and the same colours, so the Electron app reads it back the same. (The order of the colours in the file is
    // not part of the format.)
    let t = Made { id: "my-x".into(), name: "Sample".into(), mode: Mode::Dark, based_on: None, tokens: tokens(&g["check"][0]["tokens"]) };
    let text = model::theme_to_file(&t);
    let back: Value = serde_json::from_str(&text).unwrap();
    let want: Value = serde_json::from_str(g["toFile"].as_str().unwrap()).unwrap();
    for k in ["kind", "version", "name", "mode"] {
        assert_eq!(back[k], want[k], "{k}");
    }
    assert_eq!(back["tokens"], want["tokens"]);
    assert!(text.ends_with("}\n"));
}

#[test]
fn ids_are_fresh_and_safe() {
    let mut taken = HashSet::new();
    for _ in 0..200 {
        let id = model::unique_id(&taken, "Café Crème, ok?");
        assert!(id.starts_with("my-cafe-creme-ok-") || id.starts_with("my-caf-cr-me-ok-"), "{id}");
        assert!(id.len() <= 61 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
        assert!(taken.insert(id));
    }
}

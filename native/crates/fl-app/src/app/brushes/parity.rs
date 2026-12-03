//! The vector Brush and the pixel brush are meant to offer the same brushes and the same controls (card `pixel-brush-parity`). The table of
//! what they do not share yet comes from today's `test/brushes/parityGaps.ts` (`goldens/pixelrest2/parity.json.gz`), and this checks the
//! native lists against it: every starter is in a pair or on the one sided list with a reason, nothing on the list is really paired, and
//! one list serves both kinds of layer. A brush that moves into a pair makes the test fail until its entry comes off, so the list only shrinks.
//!
//! The controls half of the table is checked for shape here (each one says which piece of the plan clears it); today's test reads each
//! panel's controls from the page, which the native panels do not have.

use super::{made_pixel, starters_list, translate};
use fl_doc::jv::s;
use serde_json::Value;
use std::io::Read;

fn golden() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest2/parity.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).expect("the parity table")).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn ids(v: &Value, k: &str) -> Vec<String> {
    v[k].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()
}

fn gap_ids(v: &Value, side: &str) -> Vec<String> {
    v.as_array().unwrap().iter().filter(|g| g["side"] == side).map(|g| g["id"].as_str().unwrap().to_string()).collect()
}

#[test]
fn the_starters_on_each_side_are_the_ones_the_table_knows() {
    let g = golden();
    let vector: Value = serde_json::from_str(super::VECTOR_STARTERS).unwrap();
    let vec_ids: Vec<String> = vector["starters"].as_array().unwrap().iter().map(|b| s(b, "id").unwrap().to_string()).collect();
    assert_eq!(vec_ids, ids(&g, "vectorIds"));
    let px_ids: Vec<String> = crate::app::draw::dab::starters::all().list.iter().map(|b| b.id.clone()).collect();
    assert_eq!(px_ids, ids(&g, "pixelIds"));
}

#[test]
fn every_starter_is_in_a_pair_or_on_the_one_sided_list() {
    let g = golden();
    let (vec_ids, px_ids) = (ids(&g, "vectorIds"), ids(&g, "pixelIds"));
    let pairs: Vec<(String, String, String)> = g["pairs"].as_array().unwrap().iter().map(|p| (p[0].as_str().unwrap().into(), p[1].as_str().unwrap().into(), p[2].as_str().unwrap().into())).collect();
    let (paired_v, paired_p): (Vec<&String>, Vec<&String>) = pairs.iter().map(|p| (&p.0, &p.1)).unzip();
    let (listed_v, listed_p) = (gap_ids(&g["oneSided"], "vector"), gap_ids(&g["oneSided"], "pixel"));
    let fine: Vec<String> = g["translatesFine"].as_array().unwrap().iter().map(|b| b["id"].as_str().unwrap().to_string()).collect();
    let loose_v: Vec<&String> = vec_ids.iter().filter(|i| !paired_v.contains(i) && !listed_v.contains(i)).collect();
    let loose_p: Vec<&String> = px_ids.iter().filter(|i| !paired_p.contains(i) && !listed_p.contains(i) && !fine.contains(i)).collect();
    assert!(loose_v.is_empty(), "vector brushes with no pixel pair and not listed: {loose_v:?}");
    assert!(loose_p.is_empty(), "pixel brushes with no vector pair and not listed: {loose_p:?}");
    // The list and the pairs are honest.
    for gap in g["oneSided"].as_array().unwrap() {
        let (side, id, clears) = (gap["side"].as_str().unwrap(), gap["id"].as_str().unwrap().to_string(), gap["clears"].as_str().unwrap());
        assert!(if side == "vector" { vec_ids.contains(&id) } else { px_ids.contains(&id) }, "{id} is not a starter of that side");
        assert!(!(if side == "vector" { paired_v.contains(&&id) } else { paired_p.contains(&&id) }), "{id} is listed as one sided but is in a pair");
        assert!(clears.starts_with("piece ") || clears.starts_with("by design"), "{id}: {clears}");
    }
    let all_listed: Vec<String> = g["oneSided"].as_array().unwrap().iter().map(|b| b["id"].as_str().unwrap().to_string()).collect();
    let mut seen = all_listed.clone();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), all_listed.len(), "an entry is on the list twice");
    for (v, p, _) in &pairs {
        assert!(vec_ids.contains(v), "{v} in a pair");
        assert!(px_ids.contains(p), "{p} in a pair");
    }
    let mut pv: Vec<&String> = paired_v.clone();
    pv.sort();
    pv.dedup();
    assert_eq!(pv.len(), paired_v.len(), "a vector brush is in two pairs");
}

#[test]
fn the_ones_listed_as_translating_fine_lose_nothing() {
    let g = golden();
    let (listed, _) = starters_list();
    let all_listed: Vec<String> = g["oneSided"].as_array().unwrap().iter().map(|b| b["id"].as_str().unwrap().to_string()).collect();
    for gap in g["translatesFine"].as_array().unwrap() {
        let id = gap["id"].as_str().unwrap();
        let b = listed.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{id} is not listed"));
        assert!(b.vector.is_none(), "{id} has a vector half made");
        let spec = made_pixel(b).expect("a pixel half");
        assert!(translate::kept_on_vectors(&spec).is_empty(), "{id} loses something");
        assert!(!all_listed.iter().any(|o| o == id), "{id} is on the one sided list too");
    }
}

#[test]
fn one_list_serves_both_kinds_of_layer_with_every_pair_once() {
    let g = golden();
    // The Basic tips group is the native picker's own (the old Tip menu's rows in the one list), so today's list doesn't have it.
    let (listed, _) = starters_list();
    let listed: Vec<super::Listed> = listed.into_iter().filter(|b| b.group != super::BASIC_TIPS_GROUP && b.group != super::STICKS_GROUP).collect();
    let same: Vec<(String, String)> = g["pairs"].as_array().unwrap().iter().filter(|p| p[2] == "same").map(|p| (p[0].as_str().unwrap().into(), p[1].as_str().unwrap().into())).collect();
    let (vec_ids, px_ids) = (ids(&g, "vectorIds"), ids(&g, "pixelIds"));
    assert_eq!(listed.len(), vec_ids.len() + px_ids.len() - same.len());
    let mut once: Vec<&String> = listed.iter().map(|b| &b.id).collect();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), listed.len(), "an id is listed twice");
    for (_, p) in &same {
        assert!(!listed.iter().any(|b| &b.id == p), "{p} is folded into its pair");
    }
    // Each is the same as today's list: which halves are made.
    let want = g["listed"].as_array().unwrap();
    assert_eq!(listed.len(), want.len());
    for (b, w) in listed.iter().zip(want) {
        assert_eq!(b.id, w["id"].as_str().unwrap());
        assert_eq!(b.name, w["name"].as_str().unwrap(), "{}", b.id);
        assert_eq!(b.vector.is_some(), w["vector"].as_bool().unwrap(), "{}: made on vectors", b.id);
        assert_eq!(made_pixel(b).is_some(), w["pixel"].as_bool().unwrap(), "{}: made on pixels", b.id);
        assert!(b.vector.is_some() || made_pixel(b).is_some(), "{} has a half made", b.id);
    }
}

#[test]
fn every_control_gap_says_which_piece_of_the_plan_clears_it() {
    let g = golden();
    let controls = g["controls"].as_array().unwrap();
    assert!(!controls.is_empty());
    let mut seen: Vec<String> = Vec::new();
    for c in controls {
        let clears = c["clears"].as_str().unwrap();
        assert!(clears.starts_with("piece ") || clears.starts_with("by design"), "{c}");
        for id in c["ids"].as_array().unwrap() {
            let key = format!("{}:{}", c["side"].as_str().unwrap(), id.as_str().unwrap());
            assert!(!seen.contains(&key), "{key} is on the list twice");
            seen.push(key);
        }
    }
}

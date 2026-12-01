//! The hello's rules held to what today's TypeScript does (`native/goldens/onboarding/flow.json`, written by `test/native/onboarding.gen.test.ts`).

use super::flow::*;
use serde_json::{json, Value};

fn golden() -> Value {
    let p = format!("{}/../../goldens/onboarding/flow.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))).unwrap()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// The same stream of numbers the goldens' generator uses.
fn rng(seed: u32) -> impl FnMut() -> f64 {
    let mut s = seed;
    move || {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        s as f64 / 4294967296.0
    }
}

#[test]
fn the_steps_and_the_cards_are_todays() {
    let g = golden();
    assert_eq!(strings(&g["steps"]), STEPS);
    assert_eq!(g["doze"].as_f64().unwrap(), DOZE_MS);
    let cards = g["interests"].as_array().unwrap();
    assert_eq!(cards.len(), INTERESTS.len());
    for (c, i) in cards.iter().zip(INTERESTS.iter()) {
        assert_eq!((c["id"].as_str().unwrap(), c["title"].as_str().unwrap(), c["blurb"].as_str().unwrap(), c["icon"].as_str().unwrap()), (i.id, i.title, i.blurb, i.icon));
        assert_eq!(c["reaction"].as_str().unwrap(), reaction_of(i.id), "what Quill says for {}", i.id);
    }
}

#[test]
fn every_action_does_what_it_did() {
    let g = golden();
    for case in g["reduced"].as_array().unwrap() {
        let mut s = start_flow("The Wobbly Pancake");
        for (a, want) in case["actions"].as_array().unwrap().iter().zip(case["states"].as_array().unwrap()) {
            let action = match a["type"].as_str().unwrap() {
                "next" => FlowAction::Next,
                "back" => FlowAction::Back,
                "skip" => FlowAction::Skip,
                "goto" => FlowAction::Goto(a["step"].as_str().unwrap().into()),
                "toggle" => FlowAction::Toggle(a["interest"].as_str().unwrap().into()),
                "name" => FlowAction::Name(a["name"].as_str().unwrap().into()),
                "tuck" => FlowAction::Tuck(a["on"].as_bool().unwrap()),
                other => panic!("{other}"),
            };
            s = reduce_flow(&s, &action);
            assert_eq!(&s.to_json(), want, "after {a}");
        }
    }
}

#[test]
fn quill_reacts_to_the_picks_as_he_did() {
    for r in golden()["reactions"].as_array().unwrap() {
        let last = r["lastPick"].as_str();
        assert_eq!(make_reaction(&strings(&r["interests"]), last), r["said"].as_str().unwrap(), "{r}");
    }
}

#[test]
fn the_suggestion_for_every_set_of_picks_is_the_same() {
    let g = golden();
    let plans = g["plans"].as_array().unwrap();
    assert_eq!(plans.len(), 64 * 5);
    for p in plans {
        let got = plan_for(&strings(&p["picks"]), &strings(&p["completed"])).to_json();
        assert_eq!(got, p["plan"], "picks {} done {}", p["picks"], p["completed"]);
    }
}

#[test]
fn the_areas_put_away_are_the_same_ones_in_the_same_order() {
    let g = golden();
    let tables: Vec<(&str, Vec<TuckFeature>)> = {
        let all: Vec<String> = ["audio", "text", "camera", "particles", "flow", "godot-export", "tiles", "rig", "lipsync", "something-else"].iter().map(|s| s.to_string()).chain(STREAM_FEATURES.iter().map(|s| s.to_string())).collect();
        let on = |list: &[&str]| -> Vec<bool> { all.iter().map(|id| list.contains(&id.as_str())).collect() };
        let req = |id: &str, with: &str| -> Vec<String> {
            let table: &[(&str, &[&str])] = if with == "all" { &[("lipsync", &["audio"]), ("stream-overlay", &["stream-door"]), ("stream-twitch", &["stream-door"]), ("stream-dares", &["stream-door"])] } else { &[("lipsync", &["audio"])] };
            table.iter().find(|(k, _)| *k == id).map(|(_, v)| v.iter().map(|s| s.to_string()).collect()).unwrap_or_default()
        };
        let build = |with: &str, ons: Vec<bool>| -> Vec<TuckFeature> { all.iter().zip(ons).map(|(id, on)| TuckFeature { id: id.clone(), on, requires: if with == "none" { vec![] } else { req(id, with) } }).collect() };
        let every: Vec<&str> = all.iter().map(String::as_str).collect();
        vec![("all on", build("all", on(&every))), ("some off", build("some", on(&["audio", "camera", "rig", "lipsync", "something-else"]))), ("nothing on", build("none", on(&[])))]
    };
    let rows = g["tuck"].as_array().unwrap();
    assert!(rows.len() >= 3 * 64);
    for r in rows {
        let table = tables.iter().find(|(n, _)| *n == r["table"].as_str().unwrap()).unwrap();
        assert_eq!(json!(features_to_tuck(&strings(&r["picks"]), &table.1)), r["away"], "{} {}", r["table"], r["picks"]);
    }
}

#[test]
fn names_are_listed_and_made_up_the_same_way() {
    let g = golden();
    let want = strings(&g["names"]);
    let lists: [Vec<&str>; 5] = [vec![], vec!["Rig"], vec!["Rig", "Lip sync"], vec!["Rig", "Lip sync", "Clip flow"], vec!["A", "B", "C", "D"]];
    for (l, w) in lists.iter().zip(want) {
        assert_eq!(name_list(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>()), w);
    }
    for s in g["silly"].as_array().unwrap() {
        let seed = s["seed"].as_u64().unwrap() as u32;
        let first = silly_name(&mut rng(seed), None);
        assert_eq!(first, s["first"].as_str().unwrap(), "seed {seed}");
        assert_eq!(silly_name(&mut rng(seed), Some(&first)), s["notFirst"].as_str().unwrap(), "seed {seed}");
    }
    let f = &g["fallback"];
    let zero = silly_name(&mut || 0.0, None);
    assert_eq!(zero, f["constant0"].as_str().unwrap());
    assert_eq!(silly_name(&mut || 0.0, Some(&zero)), f["notThat"].as_str().unwrap());
    assert_eq!(silly_name(&mut || 0.9999, None), f["end"].as_str().unwrap());
}

#[test]
fn quills_favourite_theme_is_found_the_way_it_was() {
    let g = golden();
    let all: Vec<ThemeLike> = g["themes"]["all"].as_array().unwrap().iter().map(|t| ThemeLike { id: t["id"].as_str().unwrap().into(), name: t["name"].as_str().unwrap().into(), dark: t["mode"] == "dark" }).collect();
    let fav: Vec<Option<String>> = [true, false].iter().map(|d| strawberry_for(&all, *d).map(|t| t.id.clone())).collect();
    assert_eq!(json!(fav), g["themes"]["favourites"]);
    let plain = [all[3].clone()];
    let fav: Vec<Option<String>> = [true, false].iter().map(|d| strawberry_for(&plain, *d).map(|t| t.id.clone())).collect();
    assert_eq!(json!(fav), g["themes"]["onlyPlain"]);
    let loved: Vec<bool> = all.iter().map(|t| is_strawberry(Some(t))).collect();
    assert_eq!(json!(loved), g["themes"]["loved"]);
}

#[test]
fn a_quest_starting_puts_the_hello_away_without_a_word() {
    use super::ui::Onboarding;
    let mut o = Onboarding::default();
    o.open(true);
    // A quest already going when the hello opens (Meet Quill again) leaves it alone.
    assert!(!o.make_way_for_quest(None));
    assert!(o.is_open());
    // A quest that starts while it is open sends it away, once.
    assert!(o.make_way_for_quest(Some("tiles")));
    assert!(!o.is_open());
    // The same quest carrying on does not close a hello opened later, and a different one starting does.
    o.open(false);
    assert!(!o.make_way_for_quest(Some("tiles")));
    assert!(o.is_open());
    assert!(o.make_way_for_quest(Some("first-animation")));
    assert!(!o.is_open());
}

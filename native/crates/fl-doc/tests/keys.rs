//! The shortcut code held to today's: everything in `native/goldens/keys` (written by `test/native/keys.gen.test.ts`)
//! is read back here and the Rust functions must give the same answers, exactly.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;

use fl_doc::keymap_sets::{DEFAULT_KEYMAP_SET, KEYMAP_SETS, is_keymap_set, keymap_set};
use fl_doc::keys::*;
use serde_json::Value;

fn goldens() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/keys")
}

fn load(name: &str) -> Value {
    let path = goldens().join(name);
    let mut text = String::new();
    if name.ends_with(".gz") {
        flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap()).read_to_string(&mut text).unwrap();
    } else {
        text = std::fs::read_to_string(&path).unwrap();
    }
    serde_json::from_str(&text).unwrap()
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
}

fn overrides(v: &Value) -> Overrides {
    v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), strs(v))).collect()
}

fn combo_json(c: &Option<Combo>) -> Value {
    match c {
        Some(c) => serde_json::json!([c.mod_key, c.alt, c.shift, c.key]),
        None => Value::Null,
    }
}

fn commands(v: &Value) -> Vec<CommandKeys> {
    v.as_array().unwrap().iter().map(|c| {
        let opt = |k: &str| if c[k].is_null() { None } else { Some(strs(&c[k])) };
        CommandKeys { id: c["id"].as_str().unwrap().to_string(), keys: opt("keys"), layers: opt("layers") }
    }).collect()
}

/// A keymap or conflict list as a map from shortcut to command ids.
fn id_map(m: &[(String, Vec<&CommandKeys>)]) -> BTreeMap<String, Vec<String>> {
    m.iter().map(|(k, l)| (k.clone(), l.iter().map(|c| c.id.clone()).collect())).collect()
}

fn golden_map(v: &Value) -> BTreeMap<String, Vec<String>> {
    v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), strs(v))).collect()
}

#[test]
fn the_sets_are_as_written() {
    let g = load("sets.json");
    assert_eq!(g["default"].as_str().unwrap(), DEFAULT_KEYMAP_SET);
    let sets = g["sets"].as_array().unwrap();
    assert_eq!(sets.len(), KEYMAP_SETS.len());
    for (s, mine) in sets.iter().zip(KEYMAP_SETS) {
        assert_eq!(s["id"].as_str().unwrap(), mine.id);
        assert_eq!(s["label"].as_str().unwrap(), mine.label, "{}", mine.id);
        assert_eq!(s["blurb"].as_str().unwrap(), mine.blurb, "{}", mine.id);
        let keys = s["keys"].as_object().unwrap();
        assert_eq!(keys.len(), mine.keys.len(), "{}", mine.id);
        // Same entries, in the same order.
        for ((id, list), (mid, mlist)) in keys.iter().zip(mine.keys) {
            assert_eq!(id, mid);
            assert_eq!(strs(list), mlist.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "{} {}", mine.id, id);
        }
    }
    for pair in g["isKeymapSet"].as_array().unwrap() {
        assert_eq!(is_keymap_set(pair[0].as_str().unwrap()), pair[1].as_bool().unwrap());
    }
    for pair in g["lookups"].as_array().unwrap() {
        assert_eq!(keymap_set(pair[0].as_str()).id, pair[1].as_str().unwrap());
    }
}

#[test]
fn strings_parse_normalise_and_label_like_today() {
    let g = load("parse.json.gz");
    let cases = g["cases"].as_array().unwrap();
    assert!(cases.len() > 2000);
    for c in cases {
        let s = c["s"].as_str().unwrap();
        assert_eq!(combo_json(&parse_combo(s)), c["parse"], "parse {s:?}");
        assert_eq!(normalise_combo(s), c["norm"].as_str().unwrap(), "normalise {s:?}");
        for (i, mac) in [false, true].into_iter().enumerate() {
            assert_eq!(combo_parts(s, mac), strs(&c["parts"][i]), "parts {s:?} mac {mac}");
            assert_eq!(combo_label(s, mac), c["label"][i].as_str().unwrap(), "label {s:?} mac {mac}");
        }
    }
    for c in g["comboCases"].as_array().unwrap() {
        let a = &c["combo"];
        let combo = Combo { mod_key: a[0].as_bool().unwrap(), alt: a[1].as_bool().unwrap(), shift: a[2].as_bool().unwrap(), key: a[3].as_str().unwrap().to_string() };
        assert_eq!(combo_to_string(&combo), c["str"].as_str().unwrap(), "{a}");
    }
}

#[test]
fn events_become_combos_and_match_like_today() {
    let g = load("events.json.gz");
    let events: Vec<KeyEvent> = g["events"].as_array().unwrap().iter().map(|e| {
        let f = e[2].as_u64().unwrap();
        KeyEvent { key: e[0].as_str().unwrap().to_string(), code: e[1].as_str().unwrap().to_string(), ctrl: f & 1 != 0, meta: f & 2 != 0, alt: f & 4 != 0, shift: f & 8 != 0 }
    }).collect();
    let pool = strs(&g["pool"]);
    assert!(events.len() > 20000);
    for (mac, want) in [(false, &g["pc"]), (true, &g["mac"])] {
        let want = want.as_array().unwrap();
        assert_eq!(want.len(), events.len());
        for (e, w) in events.iter().zip(want) {
            assert_eq!(combo_json(&combo_from_event(e, mac)), w[0], "{e:?} mac {mac}");
            let matched: Vec<usize> = pool.iter().enumerate().filter(|(_, p)| match_event(e, p, mac)).map(|(i, _)| i).collect();
            let expect: Vec<usize> = w[1].as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect();
            assert_eq!(matched, expect, "matches for {e:?} mac {mac}");
        }
    }
}

#[test]
fn text_is_rewritten_for_a_mac_like_today() {
    let g = load("text.json.gz");
    let cases = g["cases"].as_array().unwrap();
    assert!(cases.len() > 1000);
    let mut changed = 0;
    for c in cases {
        let input = c[0].as_str().unwrap();
        let want = c.get(1).map(|m| m.as_str().unwrap()).unwrap_or(input);
        assert_eq!(platform_keys_text(input, true), want, "mac: {input:?}");
        assert_eq!(platform_keys_text(input, false), input, "pc: {input:?}");
        changed += (want != input) as usize;
    }
    assert!(changed > 100);
}

#[test]
fn the_real_commands_settle_like_today() {
    let g = load("commands.json.gz");
    let cmds = commands(&g["commands"]);
    assert!(cmds.len() > 500);

    for (a, b, want) in g["sameContext"].as_array().unwrap().iter().map(|r| (&r[0], &r[1], r[2].as_bool().unwrap())) {
        let mk = |v: &Value| CommandKeys { id: String::new(), keys: None, layers: if v.is_null() { None } else { Some(strs(v)) } };
        assert_eq!(same_context(&mk(a), &mk(b)), want, "{a} {b}");
    }

    let sample = strs(&g["sample"]);
    let mut compared = 0;
    for set in g["sets"].as_array().unwrap() {
        let set_id = set["set"].as_str().unwrap();
        assert_eq!(set_base_keys(set_id, &cmds), overrides(&set["setBaseKeys"]), "setBaseKeys {set_id}");
        for c in &cmds {
            assert_eq!(base_keys(set_id, &cmds, c), strs(&set["baseKeys"][&c.id]), "baseKeys {set_id} {}", c.id);
        }
        // Labels with nothing of the person's own on top.
        let plain = layered_overrides(set_id, &cmds, &Overrides::new());
        for c in &cmds {
            let l = &set["labels"][&c.id];
            assert_eq!(shortcut_label(c, &plain, false), l[0].as_str().unwrap(), "label {set_id} {}", c.id);
            assert_eq!(shortcut_label(c, &plain, true), l[1].as_str().unwrap(), "label mac {set_id} {}", c.id);
        }
        for case in set["cases"].as_array().unwrap() {
            let personal = overrides(&case["personal"]);
            let layered = layered_overrides(set_id, &cmds, &personal);
            assert_eq!(layered, overrides(&case["layered"]), "layered {set_id}");
            for c in &cmds {
                assert_eq!(effective_keys(c, &layered), strs(&case["effective"][&c.id]), "effective {set_id} {}", c.id);
                assert_eq!(shortcut_label(c, &layered, false), case["labels"][&c.id].as_str().unwrap(), "label {set_id} {}", c.id);
                assert_eq!(shortcut_label(c, &layered, true), case["labelsMac"][&c.id].as_str().unwrap(), "label mac {set_id} {}", c.id);
            }
            let km = build_keymap(&cmds, &layered);
            assert_eq!(id_map(&km), golden_map(&case["keymap"]), "keymap {set_id}");
            assert_eq!(km.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(), strs(&case["keymapOrder"]), "keymap order {set_id}");
            assert_eq!(id_map(&all_conflicts(&cmds, &layered)), golden_map(&case["conflicts"]), "conflicts {set_id}");
            for row in case["conflictsFor"].as_array().unwrap() {
                let (id, shortcut) = (row[0].as_str().unwrap(), row[1].as_str().unwrap());
                assert!(sample.iter().any(|s| s == id));
                let got: Vec<String> = conflicts_for(shortcut, id, &cmds, &layered).iter().map(|c| c.id.clone()).collect();
                assert_eq!(got, strs(&row[2]), "conflictsFor {set_id} {id} {shortcut:?}");
                compared += 1;
            }
        }
    }
    assert!(compared > 1000);
}

#[test]
fn changing_the_keymap_goes_like_today() {
    let g = load("sequences.json.gz");
    let cmds = commands(&load("commands.json.gz")["commands"]);
    let mut steps_run = 0;
    for run in g["sequences"].as_array().unwrap() {
        let set_id = run["set"].as_str().unwrap();
        let mut personal = Overrides::new();
        for (n, step) in run["steps"].as_array().unwrap().iter().enumerate() {
            let find = || cmds.iter().find(|c| Some(c.id.as_str()) == step["id"].as_str()).expect("a real command");
            personal = match step["op"].as_str().unwrap() {
                "add" => add_binding(&personal, set_id, &cmds, find(), step["shortcut"].as_str().unwrap(), step["take"].as_bool().unwrap()),
                "remove" => remove_binding(&personal, set_id, &cmds, find(), step["shortcut"].as_str().unwrap()),
                "set" => set_bindings(&personal, set_id, &cmds, find(), &strs(&step["keys"])),
                "reset" => reset_bindings(&personal, step["id"].as_str()),
                other => panic!("odd op {other}"),
            };
            assert_eq!(personal, overrides(&step["keymap"]), "{set_id} take {} step {n}: {step}", run["take"]);
            let layered = layered_overrides(set_id, &cmds, &personal);
            let mut keys: Vec<String> = all_conflicts(&cmds, &layered).into_iter().map(|(k, _)| k).collect();
            keys.sort();
            assert_eq!(keys, strs(&step["conflictKeys"]), "conflicts {set_id} step {n}");
            steps_run += 1;
        }
    }
    assert!(steps_run > 1000);
}

// ---------------------------------------------------------------- re-recording (FL_BLESS=1, see docs/testing.md)

fn bless_write(name: &str, v: &Value) {
    use std::io::Write;
    let mut e = flate2::write::GzEncoder::new(std::fs::File::create(goldens().join(name)).unwrap(), flate2::Compression::best());
    e.write_all(serde_json::to_string(v).unwrap().as_bytes()).unwrap();
    e.finish().unwrap();
    println!("BLESSED keys/{name}");
}

/// Rewrites the keys goldens from the code: the list of commands follows `data/registry/commands.json` (the golden's own order is
/// kept, new commands go on the end, gone ones are dropped), then every answer about shortcuts is worked out again. A command the
/// registry did not add or change gives the answer it always did, so the diff is only what you changed.
#[test]
fn bless_keys() {
    if !std::env::var("FL_BLESS").is_ok_and(|v| !v.is_empty() && v != "0") {
        return;
    }
    let mut g = load("commands.json.gz");
    let data: Value = serde_json::from_str(&std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/registry/commands.json")).unwrap()).unwrap();
    let data = data.as_array().unwrap();
    let entry = |c: &Value| serde_json::json!({"id": c["id"], "keys": c.get("keys").cloned().unwrap_or(Value::Null), "layers": c.get("layers").cloned().unwrap_or(Value::Null)});
    let mut list: Vec<Value> = g["commands"].as_array().unwrap().iter().filter_map(|old| data.iter().find(|c| c["id"] == old["id"]).map(|c| if entry(c) == *old { old.clone() } else { entry(c) })).collect();
    for c in data {
        if !list.iter().any(|o| o["id"] == c["id"]) {
            list.push(entry(c));
        }
    }
    g["commands"] = Value::Array(list);
    let cmds = commands(&g["commands"]);
    let n_sets = g["sets"].as_array().unwrap().len();
    for si in 0..n_sets {
        let set_id = g["sets"][si]["set"].as_str().unwrap().to_string();
        g["sets"][si]["setBaseKeys"] = serde_json::to_value(set_base_keys(&set_id, &cmds)).unwrap();
        let mut bk = serde_json::Map::new();
        let mut lab = serde_json::Map::new();
        let plain = layered_overrides(&set_id, &cmds, &Overrides::new());
        for c in &cmds {
            bk.insert(c.id.clone(), serde_json::json!(base_keys(&set_id, &cmds, c)));
            lab.insert(c.id.clone(), serde_json::json!([shortcut_label(c, &plain, false), shortcut_label(c, &plain, true)]));
        }
        g["sets"][si]["baseKeys"] = Value::Object(bk);
        g["sets"][si]["labels"] = Value::Object(lab);
        let n_cases = g["sets"][si]["cases"].as_array().unwrap().len();
        for ci in 0..n_cases {
            let case = g["sets"][si]["cases"][ci].clone();
            let personal = overrides(&case["personal"]);
            let layered = layered_overrides(&set_id, &cmds, &personal);
            let mut eff = serde_json::Map::new();
            let mut labs = serde_json::Map::new();
            let mut labs_mac = serde_json::Map::new();
            for c in &cmds {
                eff.insert(c.id.clone(), serde_json::json!(effective_keys(c, &layered)));
                labs.insert(c.id.clone(), serde_json::json!(shortcut_label(c, &layered, false)));
                labs_mac.insert(c.id.clone(), serde_json::json!(shortcut_label(c, &layered, true)));
            }
            let km = build_keymap(&cmds, &layered);
            let to_obj = |m: BTreeMap<String, Vec<String>>| Value::Object(m.into_iter().map(|(k, v)| (k, serde_json::json!(v))).collect());
            let mut rows = case["conflictsFor"].as_array().unwrap().clone();
            for row in rows.iter_mut() {
                let (id, shortcut) = (row[0].as_str().unwrap().to_string(), row[1].as_str().unwrap().to_string());
                let got: Vec<String> = conflicts_for(&shortcut, &id, &cmds, &layered).iter().map(|c| c.id.clone()).collect();
                row[2] = serde_json::json!(got);
            }
            let tgt = &mut g["sets"][si]["cases"][ci];
            tgt["layered"] = serde_json::to_value(&layered).unwrap();
            tgt["effective"] = Value::Object(eff);
            tgt["labels"] = Value::Object(labs);
            tgt["labelsMac"] = Value::Object(labs_mac);
            tgt["keymap"] = to_obj(id_map(&km));
            tgt["keymapOrder"] = serde_json::json!(km.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>());
            tgt["conflicts"] = to_obj(id_map(&all_conflicts(&cmds, &layered)));
            tgt["conflictsFor"] = Value::Array(rows);
        }
    }
    bless_write("commands.json.gz", &g);
    // The sequences of changes a person makes.
    let mut q = load("sequences.json.gz");
    let n = q["sequences"].as_array().unwrap().len();
    for ri in 0..n {
        let run = q["sequences"][ri].clone();
        let set_id = run["set"].as_str().unwrap().to_string();
        let mut personal = Overrides::new();
        for (n, step) in run["steps"].as_array().unwrap().iter().enumerate() {
            let find = || cmds.iter().find(|c| Some(c.id.as_str()) == step["id"].as_str()).expect("a real command");
            personal = match step["op"].as_str().unwrap() {
                "add" => add_binding(&personal, &set_id, &cmds, find(), step["shortcut"].as_str().unwrap(), step["take"].as_bool().unwrap()),
                "remove" => remove_binding(&personal, &set_id, &cmds, find(), step["shortcut"].as_str().unwrap()),
                "set" => set_bindings(&personal, &set_id, &cmds, find(), &strs(&step["keys"])),
                "reset" => reset_bindings(&personal, step["id"].as_str()),
                other => panic!("odd op {other}"),
            };
            let layered = layered_overrides(&set_id, &cmds, &personal);
            let mut keys: Vec<String> = all_conflicts(&cmds, &layered).into_iter().map(|(k, _)| k).collect();
            keys.sort();
            q["sequences"][ri]["steps"][n]["keymap"] = serde_json::to_value(&personal).unwrap();
            q["sequences"][ri]["steps"][n]["conflictKeys"] = serde_json::json!(keys);
        }
    }
    bless_write("sequences.json.gz", &q);
}

#[test]
fn on_a_mac_control_tab_goes_to_the_next_drawing_because_cmd_tab_is_the_systems() {
    let ev = |ctrl: bool, meta: bool, shift: bool| KeyEvent { key: "Tab".into(), code: "Tab".into(), ctrl, meta, alt: false, shift };
    assert!(match_event(&ev(true, false, false), "Mod+Tab", true), "Control+Tab on a Mac");
    assert!(match_event(&ev(true, false, true), "Mod+Shift+Tab", true), "Control+Shift+Tab on a Mac");
    assert!(match_event(&ev(true, false, false), "Mod+Tab", false), "Ctrl+Tab elsewhere");
    assert_eq!(combo_label("Mod+Tab", true), "⌃⇥");
    assert_eq!(combo_parts("Mod+Tab", true)[0], "⌃");
    assert_eq!(combo_parts("Mod+S", true)[0], "⌘", "other keys still use Cmd");
    assert!(!match_event(&KeyEvent { key: "s".into(), code: "KeyS".into(), ctrl: true, meta: false, alt: false, shift: false }, "Mod+S", true), "Control+S is not Cmd+S");
}

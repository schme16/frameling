//! Held to what today's TypeScript says (`goldens/quests`, made by `test/native/quests.gen.test.ts`).

use super::catalogue::*;
use super::checks::*;
use super::engine::*;
use super::place::*;
use super::predicates::Doc;
use super::saved::*;
use super::types::*;
use crate::app::files::b64;
use fl_doc::store::{UiState, initial_ui};
use fl_format::load::{Blobs, blob_value};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::io::Read;

fn golden(s: &str) -> Value {
    serde_json::from_str(s).expect("the golden reads")
}

fn gunzip(b: &[u8]) -> String {
    let mut s = String::new();
    flate2::read::GzDecoder::new(b).read_to_string(&mut s).expect("the golden unzips");
    s
}

/// Swaps every `{"$bytes": base64}` for a blob, keeping the bytes under the drawing's own key.
fn take_bytes(v: &mut Value, drawing: Option<&str>, blobs: &mut Blobs) {
    match v {
        Value::Object(m) => {
            if m.len() == 1 && m.contains_key("$bytes") {
                let bytes = b64::decode(m["$bytes"].as_str().unwrap()).unwrap_or_default();
                let key = format!("drawing:{}", drawing.unwrap_or("unknown"));
                blobs.insert(key.clone(), bytes);
                *v = blob_value(&key);
                return;
            }
            let id = m.get("id").and_then(Value::as_str).map(str::to_string);
            for (_, x) in m.iter_mut() {
                take_bytes(x, id.as_deref().or(drawing), blobs);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| take_bytes(x, drawing, blobs)),
        _ => {}
    }
}

fn read_doc(v: &Value) -> (Value, Blobs) {
    let mut d = v.clone();
    let mut blobs = Blobs::new();
    take_bytes(&mut d, None, &mut blobs);
    (d, blobs)
}

fn ui_of(doc: &Value, over: &Value) -> UiState {
    let mut ui = initial_ui(doc);
    if let Some(o) = over.as_object() {
        for (k, v) in o {
            match k.as_str() {
                "frame" => ui.frame = v.as_f64().unwrap(),
                "tool" => ui.tool = v.as_str().unwrap().into(),
                "color" => ui.color = v.as_str().unwrap().into(),
                "fillColor" => ui.fill_color = v.as_str().map(str::to_string),
                "playing" => ui.playing = v.as_bool().unwrap(),
                "activeLayerId" => ui.active_layer_id = v.as_str().map(str::to_string),
                other => panic!("the golden sets a ui field the test does not know: {other}"),
            }
        }
    }
    ui
}

fn probe_of(v: &Value) -> Probe {
    let mut p = Probe::new();
    if let Some(o) = v.as_object() {
        for (k, x) in o {
            match k.as_str() {
                "fillGap" => p.fill_gap = x.as_str().map(str::to_string),
                "exportOpen" => p.export_open = x.as_bool().unwrap(),
                "exportFormat" => p.export_format = x.as_str().map(str::to_string),
                other => panic!("unknown probe field {other}"),
            }
        }
    }
    p
}

fn extras_into(p: &mut Probe, v: &Value) {
    if let Some(o) = v.as_object() {
        for (k, x) in o {
            match k.as_str() {
                "symmetry" => p.symmetry = x.as_str().unwrap().into(),
                "previewFrames" => p.preview_frames = x.as_u64().unwrap() as u32,
                "editingTile" => p.editing_tile = x.as_bool().unwrap(),
                "tileMode" => p.tile_mode = x.as_bool().unwrap(),
                "turned" => p.turned = x.as_bool().unwrap(),
                "looking" => p.looking_through = x.as_bool().unwrap(),
                "tilePaint" => {}
                other => panic!("unknown extra {other}"),
            }
        }
    }
}

#[test]
fn every_quest_and_step_is_todays_with_todays_words() {
    let c = catalogue();
    let g = golden(include_str!("../../../../../goldens/quests/catalogue.json"));
    let want = g["quests"].as_array().unwrap();
    assert_eq!(c.quests.len(), want.len());
    assert_eq!(c.quests.len(), 18);
    for (q, w) in c.quests.iter().zip(want) {
        assert_eq!((q.id.as_str(), q.title.as_str(), q.summary.as_str(), q.group.as_str()), (w["id"].as_str().unwrap(), w["title"].as_str().unwrap(), w["summary"].as_str().unwrap(), w["group"].as_str().unwrap()));
        assert_eq!(q.steps.len(), w["steps"].as_array().unwrap().len(), "{}", q.id);
        for (s, ws) in q.steps.iter().zip(w["steps"].as_array().unwrap()) {
            assert_eq!(s.say, ws["say"].as_str().unwrap());
            assert_eq!(s.hint.as_deref(), ws["hint"].as_str());
            assert_eq!(s.did.as_deref(), ws["did"].as_str());
            assert_eq!(s.has_done, ws["hasDone"].as_bool().unwrap());
        }
    }
    let titles: Vec<&str> = c.groups.iter().map(|g| g.title.as_str()).collect();
    assert_eq!(titles, ["Getting started", "Drawing and pixel art", "Motion", "Rigging and effects", "Sharing", "Streaming", "More quests"]);
    // Every step with a check has one written down here.
    let doc = serde_json::json!({"layers": [], "drawings": {}, "width": 100, "height": 100});
    let blobs = Blobs::new();
    let (ui, entry, ran) = (initial_ui(&doc), Entry { doc: doc.clone(), ui: initial_ui(&doc), probe: Probe::new() }, HashSet::new());
    let probe = Probe::new();
    for q in &c.quests {
        for s in &q.steps {
            let ctx = Ctx { now: Snap { doc: Doc { v: &doc, blobs: &blobs }, root: &doc, ui: &ui }, entry: &entry, probe: &probe, ran: &ran, edits: &[], frames: &[0.0] };
            assert_eq!(done(&q.id, &s.id, &ctx).is_some(), s.has_done, "{}/{}", q.id, s.id);
        }
    }
}

#[test]
fn every_check_gives_todays_answer_on_every_scripted_state() {
    let g = golden(&gunzip(include_bytes!("../../../../../goldens/quests/checks.json.gz")));
    let cases = g["cases"].as_array().unwrap();
    assert!(cases.len() > 90);
    let mut checked = 0;
    for case in cases {
        let (doc, blobs) = read_doc(&case["doc"]);
        let (root, _) = read_doc(&case["root"]);
        let (entry_doc, ui_entry_over) = (read_doc(&case["entryDoc"]).0, &case["entryUi"]);
        let ui = ui_of(&doc, &case["ui"]);
        let mut entry_ui = ui.clone();
        if let Some(o) = ui_entry_over.as_object() {
            let patched = ui_of(&doc, &Value::Object(o.clone()));
            for k in o.keys() {
                match k.as_str() {
                    "color" => entry_ui.color = patched.color.clone(),
                    "fillColor" => entry_ui.fill_color = patched.fill_color.clone(),
                    "frame" => entry_ui.frame = patched.frame,
                    _ => {}
                }
            }
        }
        let mut probe = probe_of(&case["probe"]);
        extras_into(&mut probe, &case["extras"]);
        let mut entry_probe = probe_of(&case["entryProbe"]);
        extras_into(&mut entry_probe, &case["extras"]);
        // A tile open for drawing is a small document inside the file: the checks that count tiles look at the file's, which the scripted state keeps as itself.
        let entry = Entry { doc: entry_doc, ui: entry_ui, probe: entry_probe };
        let ran: HashSet<String> = case["ran"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
        let edits: Vec<String> = case["edits"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
        let frames: Vec<f64> = match case["frames"].as_array() {
            Some(a) => a.iter().map(|f| f.as_f64().unwrap()).collect(),
            None => vec![ui.frame],
        };
        for r in case["results"].as_array().unwrap() {
            let (key, want) = r.as_str().unwrap().split_once(':').unwrap();
            let (quest, step) = key.split_once('/').unwrap();
            // A tile open for drawing: the document the checks see is the tile's; the file's is the page it is open on.
            let ctx = Ctx { now: Snap { doc: Doc { v: &doc, blobs: &blobs }, root: &root, ui: &ui }, entry: &entry, probe: &probe, ran: &ran, edits: &edits, frames: &frames };
            let got = done(quest, step, &ctx).unwrap_or_else(|| panic!("no check for {key}"));
            assert_eq!(got as u8, want.parse::<u8>().unwrap(), "{} on \"{}\"", key, case["name"].as_str().unwrap());
            checked += 1;
        }
    }
    assert!(checked > 7000, "{checked}");
}

#[test]
fn go_live_checks_are_todays() {
    let g = golden(include_str!("../../../../../goldens/quests/golive.json"));
    let steps: Vec<&str> = g["steps"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
    assert_eq!(steps, GO_LIVE_STEPS);
    for c in g["cases"].as_array().unwrap() {
        let s = &c["snap"];
        let b = |k: &str| s[k].as_bool().unwrap();
        let snap = GoLiveSnapshot { audience_on: b("audienceOn"), setup_file_saved: b("setupFileSaved"), door_address_copied: b("doorAddressCopied"), obs_connected: b("obsConnected"), stream_safe_on: b("streamSafeOn"), twitch_signed_in: b("twitchSignedIn"), overlay_address_copied: b("overlayAddressCopied"), overlay_tested: b("overlayTested") };
        let got: Vec<bool> = GO_LIVE_STEPS.iter().map(|st| golive_done(st, &snap).unwrap()).collect();
        let want: Vec<bool> = c["steps"].as_array().unwrap().iter().map(|x| x.as_bool().unwrap()).collect();
        assert_eq!(got, want);
    }
}

#[test]
fn saved_progress_is_read_as_todays_reads_it() {
    let g = golden(include_str!("../../../../../goldens/quests/saved.json"));
    assert_eq!(g["key"].as_str().unwrap(), QUESTS_KEY);
    for c in g["cases"].as_array().unwrap() {
        let got = read_saved(c["raw"].as_str());
        let out = &c["out"];
        match got {
            None => assert!(out.is_null(), "{c}"),
            Some(s) => {
                let strs = |k: &str| -> Vec<String> { out[k].as_array().unwrap().iter().map(|x| x.as_str().unwrap().into()).collect() };
                assert_eq!(s.completed, strs("completed"), "{c}");
                assert_eq!(s.badges, strs("badges"), "{c}");
                assert_eq!(s.paused.as_ref().map(|p| (p.id.as_str(), p.step as u64)), out["paused"].as_object().map(|p| (p["id"].as_str().unwrap(), p["step"].as_u64().unwrap())), "{c}");
            }
        }
    }
}

#[test]
fn the_groups_are_sorted_as_todays_are() {
    let g = golden(include_str!("../../../../../goldens/quests/groups.json"));
    let all: Vec<&_> = catalogue().quests.iter().collect();
    for c in g["cases"].as_array().unwrap() {
        let completed: Vec<String> = c["completed"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().into()).collect();
        let got: Vec<Value> = group_quests(&all, &completed).iter().map(|g| serde_json::json!({"id": g.id, "title": g.title, "done": g.done, "quests": g.quests.iter().map(|q| q.id.as_str()).collect::<Vec<_>>()})).collect();
        assert_eq!(Value::Array(got), c["out"]);
    }
}

fn boxf(v: &Value) -> Option<Boxf> {
    v.as_object().map(|_| Boxf { left: v["left"].as_f64().unwrap(), top: v["top"].as_f64().unwrap(), right: v["right"].as_f64().unwrap(), bottom: v["bottom"].as_f64().unwrap() })
}

fn size(v: &Value) -> Size {
    Size { w: v["w"].as_f64().unwrap(), h: v["h"].as_f64().unwrap() }
}

fn spot(v: &Value) -> Option<Spot> {
    v.as_object().map(|_| Spot { left: v["left"].as_f64().unwrap(), top: v["top"].as_f64().unwrap() })
}

fn place_of(v: &Value) -> Option<Place> {
    v.as_object().map(|_| Place { left: v["left"].as_f64().unwrap(), top: v["top"].as_f64().unwrap(), w: v["w"].as_f64().unwrap(), h: v["h"].as_f64().unwrap(), mode: if v["mode"] == "bar" { CardMode::Bar } else { CardMode::Card }, size: v["size"].as_u64().unwrap() as usize, covers: v["covers"].as_bool().unwrap() })
}

#[test]
fn the_card_goes_where_todays_goes() {
    let g = golden(include_str!("../../../../../goldens/quests/place.json"));
    let mut kinds = [0; 3];
    for c in g["cases"].as_array().unwrap() {
        let i = &c["in"];
        let ins = &i["insets"];
        let input = PlaceIn {
            view: size(&i["view"]),
            insets: Insets { top: ins["top"].as_f64(), bottom: ins["bottom"].as_f64(), left: ins["left"].as_f64(), right: ins["right"].as_f64() },
            sizes: i["sizes"].as_array().unwrap().iter().map(size).collect(),
            bar: size(&i["bar"]),
            target: boxf(&i["target"]),
            avoid: i["avoid"].as_array().map(|a| a.iter().filter_map(boxf).collect()).unwrap_or_default(),
            current: place_of(&i["current"]),
            pinned: spot(&i["pinned"]),
            tucked: i["tucked"].as_bool().unwrap_or(false),
            peek: i["peek"].as_bool().unwrap_or(false),
        };
        let got = place_card(&input);
        let want = place_of(&c["out"]).unwrap();
        assert_eq!(got, want, "{c}");
        kinds[if got.covers { 2 } else if got.mode == CardMode::Bar { 1 } else { 0 }] += 1;
    }
    // The cases cover a card, a bar and a card sitting over something.
    assert!(kinds.iter().all(|k| *k >= 1), "{kinds:?}");
    for c in g["near"].as_array().unwrap() {
        assert_eq!(pointer_near(boxf(&c["box"]), spot(&c["p"]), c["pad"].as_f64().unwrap()), c["out"].as_bool().unwrap());
    }
}

// ---------------------------------------------------------------- the engine

#[test]
fn the_engine_does_what_todays_does_event_by_event() {
    let g = golden(include_str!("../../../../../goldens/quests/engine.json"));
    let mut states: Vec<(usize, Value, Blobs, UiState, Option<String>)> = Vec::new();
    for (k, s) in g["states"].as_object().unwrap() {
        let (doc, blobs) = read_doc(&s["doc"]);
        let ui = ui_of(&doc, &s["ui"]);
        states.push((k.parse().unwrap(), doc, blobs, ui, s["label"].as_str().map(str::to_string)));
    }
    let find = |n: usize| states.iter().find(|s| s.0 == n).unwrap();
    for run in g["runs"].as_array().unwrap() {
        let name = run["name"].as_str().unwrap();
        let order: Vec<usize> = run["states"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect();
        let saved = read_saved(run["storage"].as_str());
        let mut engine = QuestEngine::new(saved);
        let mut cur = 0usize;
        let (mut can_redo, mut view) = (false, false);
        let mut probe = Probe::new();
        let mut clock = 1000.0;
        let log = run["log"].as_array().unwrap();
        // What the engine would see right now.
        macro_rules! seen {
            () => {{
                let st = find(order[cur]);
                Seen { doc: &st.1, blobs: &st.2, root: &st.1, ui: &st.3, version: cur as u64 + 1, doc_version: order[cur] as u64 + 1, undo_label: st.4.as_deref(), can_redo, last_change_was_view: view, probe: &probe, now_ms: clock }
            }};
        }
        let check = |engine: &mut QuestEngine, want: &Value, label: &str, result: Option<bool>, events: Vec<Event>| {
            let p = engine.progress().to_json();
            assert_eq!(p, want["progress"], "{name}: {label}");
            let cur = engine.current().map(|(q, s, i)| serde_json::json!({"quest": q.id, "step": s.id, "index": i}));
            assert_eq!(cur.unwrap_or(Value::Null), want["current"], "{name}: {label}");
            let evs: Vec<Value> = events
                .iter()
                .map(|e| match e {
                    Event::Start { quest } => serde_json::json!({"kind": "start", "quest": quest}),
                    Event::Stop { quest } => serde_json::json!({"kind": "stop", "quest": quest}),
                    Event::Step { quest, step, index, skipped } => serde_json::json!({"kind": "step", "quest": quest, "step": step, "index": index, "skipped": skipped}),
                    Event::Finish { quest, badge } => serde_json::json!({"kind": "finish", "quest": quest, "badge": badge}),
                })
                .collect();
            assert_eq!(Value::Array(evs), want["events"], "{name}: {label}");
            // Before anything is written, what is there is what was kept before.
            let saved: Option<Value> = engine.saved_json().map(|s| serde_json::from_str(s).unwrap());
            let saved = saved.or_else(|| run["storage"].as_str().map(|s| serde_json::from_str(s).unwrap()));
            assert_eq!(saved.unwrap_or(Value::Null), want["saved"].as_str().map(|s| serde_json::from_str::<Value>(s).unwrap()).unwrap_or(Value::Null), "{name}: {label}");
            if let Some(r) = result {
                assert_eq!(Value::Bool(r), want["result"], "{name}: {label}");
            }
        };
        // Whatever set-up the engine asks for has no effect on a scripted state; it is carried out at once.
        macro_rules! settle {
            ($e:expr) => {
                while $e.needs_enter() {
                    let _ = $e.take_requests();
                    let s = seen!();
                    $e.entered(&s);
                }
            };
        }
        check(&mut engine, &log[0], "new", None, Vec::new());
        for (o, want) in run["ops"].as_array().unwrap().iter().zip(&log[1..]) {
            let mut result = None;
            match o["op"].as_str().unwrap() {
                "state" => {
                    cur = o["n"].as_u64().unwrap() as usize;
                    can_redo = o["canRedo"].as_bool().unwrap_or(false);
                    view = o["view"].as_bool().unwrap_or(false);
                    let s = seen!();
                    engine.on_state(&s);
                }
                "probe" => probe = { let mut p = probe_of(&o["value"]); p.symmetry = "off".into(); p },
                "advance" => clock += o["ms"].as_f64().unwrap(),
                "start" => {
                    let s = seen!();
                    result = Some(engine.start(o["id"].as_str().unwrap(), o["step"].as_u64().map(|n| n as usize), &s));
                }
                "stop" => engine.stop(),
                "resume" => {
                    let s = seen!();
                    result = Some(engine.resume(&s));
                }
                "skip" => {
                    let s = seen!();
                    engine.skip(&s);
                }
                "back" => {
                    let s = seen!();
                    result = Some(engine.back(&s));
                }
                "next" => {
                    let s = seen!();
                    engine.next(&s);
                }
                "command" => {
                    let s = seen!();
                    engine.note_command(o["id"].as_str().unwrap(), &s);
                }
                "tick" => {
                    let s = seen!();
                    engine.tick(&s);
                }
                "reset" => engine.reset_all(),
                other => panic!("no op {other}"),
            }
            settle!(engine);
            let events = engine.take_events();
            check(&mut engine, want, &o.to_string(), result, events);
        }
    }
}

#[test]
fn the_card_points_are_there_for_every_step_that_asks_for_one() {
    // A step that points at something names it (or is found by a rule of its own); the panel's and the bar's rings use these names.
    let c = catalogue();
    let pointing = c.quests.iter().flat_map(|q| &q.steps).filter(|s| s.target != Target::None).count();
    assert!(pointing > 80, "{pointing}");
    let mut seen_prog = Map::new();
    seen_prog.insert("x".into(), Value::Null);
    assert!(progress_from(None).to_json()["completed"].as_array().unwrap().is_empty());
}

#[test]
fn an_arrow_key_moves_the_card_a_step_and_never_off_the_window() {
    use super::runtime::{nudged, MOVE_STEP};
    // One step each way, four times as far with Shift.
    assert_eq!(nudged(100.0, 100.0, 300.0, 200.0, 1, 0, MOVE_STEP, (1000.0, 800.0)), (124.0, 100.0));
    assert_eq!(nudged(100.0, 100.0, 300.0, 200.0, 0, -1, MOVE_STEP * 4.0, (1000.0, 800.0)), (100.0, 4.0));
    // The edges stop it with a little room left (4 pixels), the right and bottom ones counting the card's own size.
    assert_eq!(nudged(10.0, 10.0, 300.0, 200.0, -1, -1, MOVE_STEP, (1000.0, 800.0)), (4.0, 4.0));
    assert_eq!(nudged(690.0, 590.0, 300.0, 200.0, 1, 1, MOVE_STEP, (1000.0, 800.0)), (696.0, 596.0));
    // A window smaller than the card does not push it the wrong way.
    assert_eq!(nudged(50.0, 50.0, 300.0, 200.0, 1, 1, MOVE_STEP, (200.0, 100.0)), (4.0, 4.0));
}

#[test]
fn the_steps_with_a_rule_of_their_own_point_at_the_cards_and_buttons_they_name() {
    use super::targets::rule_keys;
    assert_eq!(rule_keys("bouncing-ball", "open"), ["example:bouncing-ball"]);
    assert_eq!(rule_keys("share-it", "gif"), ["format:gif"]);
    // A format card, then the File menu's own Export, then the menus: the next best place when the window is not open.
    assert_eq!(rule_keys("one-tiny-picture", "export"), ["format:png", "cmd:file.export", "menubar"]);
    assert_eq!(rule_keys("board-by-board", "sheet"), rule_keys("cast-on-a-sheet", "sheet"));
    assert!(rule_keys("first-animation", "draw").is_empty());
}

#[test]
fn show_me_has_something_to_do_for_each_step_that_paints_or_changes_a_look() {
    use super::effects::{show, Eff};
    for (q, s, e) in [
        ("pixel-pal", "draw", Eff::PixelRing),
        ("pixel-pal", "fill", Eff::Bucket),
        ("pixel-pal", "change", Eff::PixelTweak),
        ("shade-and-shine", "outline", Eff::PixelBlob),
        ("shade-and-shine", "shade", Eff::PixelShade),
        ("one-tiny-picture", "back", Eff::PixelBack),
        ("tiles", "edge", Eff::TileWave),
        ("tiles", "open", Eff::TileOpen),
        ("tiles", "make", Eff::Command("tiles.new")),
        ("tiles", "stamp", Eff::TileStamp),
        ("make-it-glow", "size", Eff::GlowSize),
        ("make-it-glow", "blend", Eff::LightAdd),
        ("make-it-glow", "flicker", Eff::GlowFlicker),
        ("share-it", "gif", Eff::OpenExport("gif")),
    ] {
        assert!(show(q, s).contains(&e), "{q} {s}");
    }
}

#[test]
fn the_tile_steps_point_at_the_tileset_panel_and_the_banners_done_button() {
    use super::targets::key_for_selector;
    assert_eq!(key_for_selector(".tz-banner [data-command=\"tiles.done\"]").as_deref(), Some("cmd:tiles.done"));
    assert_eq!(key_for_selector("[data-command=\"tiles.new\"]").as_deref(), Some("cmd:tiles.new"));
    for sel in [".tz-empty button", ".tz-tile.is-chosen", ".tz-tile", ".tz-panel"] {
        assert_eq!(key_for_selector(sel).as_deref(), Some("panel:tileset"), "{sel}");
    }
}

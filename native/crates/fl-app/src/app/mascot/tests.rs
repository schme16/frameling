//! Held to what today's TypeScript says (`goldens/mascot`, made by `test/native/mascot.gen.test.ts`).

use super::choices::*;
use super::claims::*;
use super::lines::*;
use super::scripts::*;
use super::timing::*;
use serde_json::Value;

fn golden(s: &str) -> Value {
    serde_json::from_str(s).expect("the golden reads")
}

fn beats(v: &Value) -> Vec<Beat> {
    v.as_array().unwrap().iter().map(|b| Beat { anim: b["anim"].as_str().unwrap().into(), hold: b.get("hold").and_then(Value::as_f64) }).collect()
}

/// Infinity is null in the files.
fn inf(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::INFINITY)
}

fn sheet() -> (Sheet, Value) {
    let g = golden(include_str!("../../../../../goldens/mascot/timing.json"));
    (parse_sheet(&g["sheet"]).expect("the sheet reads"), g)
}

#[test]
fn the_sheet_keeps_the_clip_contract_and_its_lengths_match() {
    let (s, g) = sheet();
    assert!(sheet_problems(&s).is_empty());
    assert_eq!(g["problems"].as_array().unwrap().len(), 0);
    for (name, ms) in g["totals"].as_object().unwrap() {
        assert_eq!(total_ms(s.anim(name).unwrap()), ms.as_f64().unwrap(), "{name}");
    }
    // The static Quill bundled for the file screens is this same sheet.
    assert!(s.anim("wave").is_some());
}

#[test]
fn which_frame_shows_when_is_todays() {
    let (s, g) = sheet();
    let mut n = 0;
    for c in g["poses"].as_array().unwrap() {
        let b = beats(&c["beats"]);
        let p = pose_at(&s, &b, c["t"].as_f64().unwrap(), PoseOptions { sleepy: c["sleepy"].as_bool().unwrap(), still: c["still"].as_bool().unwrap() });
        let o = &c["out"];
        let want = (o["anim"].as_str().unwrap().to_string(), o["x"].as_f64().unwrap(), o["y"].as_f64().unwrap(), o["ms"].as_f64().unwrap(), inf(&o["next"]), o["beat"].as_u64().unwrap() as usize, o["done"].as_bool().unwrap());
        assert_eq!((p.anim.clone(), p.frame.x, p.frame.y, p.frame.ms, p.next, p.beat, p.done), want, "{c}");
        n += 1;
    }
    assert!(n > 1000);
    for c in g["frames"].as_array().unwrap() {
        let a = s.anim(c["anim"].as_str().unwrap()).unwrap();
        let f = frame_at(a, c["t"].as_f64().unwrap(), c["hold"].as_f64());
        let o = &c["out"];
        assert_eq!((f.index, f.next, f.done), (o["index"].as_u64().unwrap() as usize, inf(&o["next"]), o["done"].as_bool().unwrap()), "{c}");
    }
}

#[test]
fn waking_up_clips_and_scales_are_todays() {
    let (s, g) = sheet();
    for c in g["wake"].as_array().unwrap() {
        let out = with_wake(&s, &beats(&c["prev"]), &beats(&c["next"]), c["still"].as_bool().unwrap());
        assert_eq!(out, beats(&c["out"]));
    }
    let w = g["wakeBeats"].as_array().unwrap();
    assert_eq!(wake_beats(&s, false), Some(beats(&w[0])));
    assert_eq!(wake_beats(&s, true), None);
    for c in g["resolved"].as_array().unwrap() {
        assert_eq!(resolve_anim(&s, c["name"].as_str().unwrap(), c["sleepy"].as_bool().unwrap()), c["out"].as_str().unwrap());
    }
    for c in g["clips"].as_array().unwrap() {
        assert_eq!(clip_or(&s, c["name"].as_str().unwrap()), c["out"].as_str().unwrap());
    }
    for c in g["scale"].as_array().unwrap().iter().chain(g["scaleOtherFrame"].as_array().unwrap()) {
        assert_eq!(scale_for(c["frameW"].as_f64().unwrap(), c["size"].as_f64().unwrap()), c["out"].as_f64().unwrap(), "{c}");
    }
    let t = g["toBeats"].as_array().unwrap();
    assert_eq!(to_beats_named("idle", None), beats(&t[0]["out"]));
    assert_eq!(to_beats_named("cheer", Some("idle")), beats(&t[1]["out"]));
    assert_eq!(to_beats(&[], Some("idle")), beats(&t[2]["out"]));
    assert_eq!(to_beats(&[Beat::held("wave", 5.0)], None), beats(&t[3]["out"]));
}

#[test]
fn a_broken_sheet_means_no_quill() {
    let (_, g) = sheet();
    for c in g["parse"].as_array().unwrap() {
        let got = parse_sheet(&c["raw"]);
        assert_eq!(got.is_some(), c["ok"].as_bool().unwrap(), "{c}");
        if let (Some(s), Value::Object(o)) = (got, &c["out"]) {
            assert_eq!(s.frame_w, o["frameW"].as_f64().unwrap());
            assert_eq!(s.anims.len(), o["anims"].as_object().unwrap().len());
        }
    }
}

#[test]
fn only_one_of_him_is_drawn_and_the_highest_claim_has_him() {
    let g = golden(include_str!("../../../../../goldens/mascot/claims.json"));
    let surfaces: Vec<&str> = g["surfaces"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
    assert_eq!(surfaces, SURFACES.to_vec());
    for run in g["runs"].as_array().unwrap() {
        let mut c = Claims::new();
        let mut held: Vec<(String, String, bool)> = Vec::new();
        for (op, want) in run["ops"].as_array().unwrap().iter().zip(run["log"].as_array().unwrap()) {
            if op["op"] == "claim" {
                let (s, id) = (op["surface"].as_str().unwrap().to_string(), op["id"].as_str().unwrap().to_string());
                c.claim(&s, &id);
                held.push((s, id, false));
            } else {
                let k = op["k"].as_u64().unwrap() as usize;
                // Letting go twice does nothing the second time.
                if !held[k].2 {
                    c.release(&held[k].0, &held[k].1);
                    held[k].2 = true;
                }
                if op.get("keep").is_none() {
                    held.remove(k);
                }
            }
            let now: Vec<String> = want["now"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
            assert_eq!((c.holder().map(str::to_string), c.now()), (want["holder"].as_str().map(str::to_string), now), "{run}");
        }
    }
}

#[test]
fn his_performances_are_todays() {
    let g = golden(include_str!("../../../../../goldens/mascot/scripts.json"));
    for c in g["talk"].as_array().unwrap() {
        assert_eq!(talk_for(c["text"].as_str().unwrap()), c["out"].as_f64().unwrap());
    }
    for c in g["steps"].as_array().unwrap() {
        let o = &c["o"];
        let opts = StepOpts { cheer: o["cheer"].as_bool().unwrap_or(false), pointing: o["pointing"].as_bool().unwrap_or(false), hint: o["hint"].as_bool().unwrap_or(false) };
        assert_eq!(step_script(c["say"].as_str().unwrap(), opts), beats(&c["out"]), "{c}");
    }
    assert_eq!([SAD_HOLD_LONG, SAD_HOLD_SHORT], [g["sad"]["long"].as_f64().unwrap(), g["sad"]["short"].as_f64().unwrap()]);
    assert_eq!(goodbye_script(true), beats(&g["goodbye"]["scriptShort"]));
    assert_eq!(goodbye_script(false), beats(&g["goodbye"]["scriptLong"]));
    assert_eq!(goodbye_short(), g["goodbye"]["short"].as_str().unwrap());
    let long: Vec<String> = g["goodbye"]["long"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().into()).collect();
    assert_eq!(goodbye_long(), long);
    assert_eq!(welcome_back(), g["welcomeBack"]["words"].as_str().unwrap());
    assert_eq!(welcome_back_script(), beats(&g["welcomeBack"]["script"]));
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
}

#[test]
fn every_line_says_what_it_says_on_todays() {
    let g = golden(include_str!("../../../../../goldens/mascot/lines.json"));
    let ids = line_ids();
    let want: Vec<&str> = g["entries"].as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap()).collect();
    assert_eq!(ids, want);
    assert!(ids.len() > 100);
    for e in g["entries"].as_array().unwrap() {
        let id = e["id"].as_str().unwrap();
        assert_eq!(line(id, &[]), e["line"].as_str().unwrap(), "{id}");
        assert_eq!(lines(id, &[]), strings(&e["lines"]), "{id}");
        let text = strings(&e["lines"]);
        let names = placeholders(&text);
        assert_eq!(names, strings(&e["placeholders"]), "{id}");
        let vars: Vec<(String, String)> = names.iter().enumerate().map(|(i, k)| (k.clone(), format!("<{k}{i}>"))).collect();
        let v: Vec<(&str, &str)> = vars.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(line(id, &v), e["filled"].as_str().unwrap(), "{id}");
        assert_eq!(lines(id, &v), strings(&e["filledList"]), "{id}");
        let parts: Vec<String> = line_parts(id, &names.iter().map(String::as_str).collect::<Vec<_>>())
            .into_iter()
            .map(|p| match p {
                Part::Text(t) => t,
                Part::Gap(k) => format!("[{k}]"),
            })
            .collect();
        assert_eq!(parts, strings(&e["parts"]), "{id}");
    }
    assert_eq!(line("not.a.line", &[]), "");
    for c in g["fills"].as_array().unwrap() {
        let vars: Vec<(String, String)> = c["vars"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))).collect();
        let v: Vec<(&str, &str)> = vars.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(fill(c["text"].as_str().unwrap(), &v), c["out"].as_str().unwrap(), "{c}");
    }
}

#[test]
fn the_cheers_go_round_in_turn_as_todays_do() {
    let g = golden(include_str!("../../../../../goldens/mascot/praise.json"));
    for c in g["out"].as_array().unwrap() {
        assert_eq!(praise_text(c["pixel"].as_bool().unwrap(), c["key"].as_u64().unwrap() as usize), c["text"].as_str().unwrap(), "{c}");
    }
}

#[test]
fn what_he_picks_to_say_is_todays() {
    let g = golden(include_str!("../../../../../goldens/mascot/choices.json"));
    let want: Vec<&str> = g["interests"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(interests(), want);
    for c in g["react"].as_array().unwrap() {
        let all = interests();
        let n = c["count"].as_u64().unwrap() as usize;
        assert_eq!(make_reaction(&all[..n.min(all.len())], c["lastPick"].as_str()), c["out"].as_str().unwrap(), "{c}");
    }
    for c in g["silly"].as_array().unwrap() {
        let not = c["not"].as_str();
        let got = if let Some(k) = c["constant"].as_f64() {
            silly_name(|| k, not)
        } else {
            let mut r = Seeded::new(c["seed"].as_u64().unwrap() as u32);
            silly_name(|| r.next(), not)
        };
        assert_eq!(got, c["out"].as_str().unwrap(), "{c}");
    }
    for c in g["straw"].as_array().unwrap() {
        let themes: Vec<ThemeLike> = c["themes"].as_array().unwrap().iter().map(|t| ThemeLike { id: t["id"].as_str().unwrap().into(), name: t["name"].as_str().unwrap().into(), dark: t["mode"] == "dark" }).collect();
        assert_eq!(strawberry_for(&themes, c["mode"] == "dark").map(|t| t.id.as_str()), c["out"].as_str(), "{c}");
    }
    for c in g["is"].as_array().unwrap() {
        assert_eq!(is_strawberry(c["id"].as_str().unwrap(), c["name"].as_str().unwrap()), c["out"].as_bool().unwrap(), "{c}");
    }
    for c in g["pick"].as_array().unwrap() {
        let xs = [0, 1, 2, 3, 4];
        assert_eq!(*pick_of(&xs, c["rand"].as_f64().unwrap()), c["out"].as_u64().unwrap() as i32, "{c}");
    }
    for (name, words) in g["reactions"].as_object().unwrap() {
        assert_eq!(lines(reaction_look(name).unwrap().words, &[]), strings(words), "{name}");
    }
}

/// The same small random numbers the generator used (mulberry32), so a name picked with a seed is the same name.
struct Seeded(u32);
impl Seeded {
    fn new(seed: u32) -> Seeded {
        Seeded(seed)
    }
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}

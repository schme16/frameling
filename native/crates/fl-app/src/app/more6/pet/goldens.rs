//! Held to what today's TypeScript says (`goldens/pet`, made by `test/native/pet.gen.test.ts`): the same random numbers, the same crayon
//! copy of a drawing, the same moves round his room, the same things he got up to, and the same decision about a present.

use jiff::tz::TimeZone;
use serde_json::Value;

use super::away::{self, Happening};
use super::crayon::{self, CRAYON};
use super::model::{present_due, PetState, PresentReason};
use super::potter::{pick_next, seeded, start_potter, step_potter, PotterCtx, Spot};

fn golden(text: &str) -> Value {
    serde_json::from_str(text).expect("a golden reads")
}

/// Two JSON values are the same when their numbers agree to a hair (the maths is the same, the last digit need not be).
fn close(a: &Value, b: &Value, at: &str) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            assert!((x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0), "{at}: {x} vs {y}");
        }
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{at}: lengths");
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                close(p, q, &format!("{at}[{i}]"));
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            let (mut kx, mut ky): (Vec<_>, Vec<_>) = (x.keys().collect(), y.keys().collect());
            kx.sort();
            ky.sort();
            assert_eq!(kx, ky, "{at}: keys");
            for k in kx {
                close(&x[k], &y[k], &format!("{at}.{k}"));
            }
        }
        _ => assert_eq!(a, b, "{at}"),
    }
}

#[test]
fn the_random_numbers_and_the_wander_are_today_s() {
    let g = golden(include_str!("../../../../../../goldens/pet/random.json"));
    let mut r = seeded(1);
    let got: Vec<Value> = (0..4).map(|_| serde_json::json!(r())).collect();
    close(&Value::Array(got), &g["seeded1"], "seeded1");
    let mut r = crayon::rng(12345);
    let got: Vec<Value> = (0..3).map(|_| serde_json::json!(r())).collect();
    close(&Value::Array(got), &g["rng12345"], "rng12345");
    let mut w = crayon::wander(9);
    let got: Vec<Value> = [0.0, 0.4, 1.0, 2.5, 7.9].iter().map(|t| serde_json::json!(w.value(*t))).collect();
    close(&Value::Array(got), &g["wander9"], "wander9");
}

#[test]
fn the_crayon_copy_is_today_s() {
    let g = golden(include_str!("../../../../../../goldens/pet/crayon.json"));
    let shapes: Vec<Value> = g["crayon"][0]["out"].as_array().unwrap().iter().map(|_| Value::Null).collect();
    assert_eq!(shapes.len(), 4);
    // The input drawing is the one the generator wrote: rebuild it here the same way.
    let input = serde_json::json!([
        {"id": "s1", "type": "stroke", "points": (0..14).map(|i| serde_json::json!({"x": 20 + i * 11, "y": 60 + (i % 4) * 7, "p": 0.55})).collect::<Vec<_>>(),
         "brush": {"size": 6, "thinning": 0.1, "smoothing": 0.3, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true}, "color": "#204060", "opacity": 1},
        {"id": "f1", "type": "fill", "paths": [{"points": [{"x": 10, "y": 10}, {"x": 90, "y": 10, "c1": {"x": 30, "y": 0}, "c2": {"x": 70, "y": 0}}, {"x": 90, "y": 60}], "closed": true}], "color": "#c0d080", "opacity": 1},
        {"id": "p1", "type": "path", "paths": [{"points": [{"x": 5, "y": 5}, {"x": 50, "y": 40, "c1": {"x": 20, "y": 5}, "c2": {"x": 40, "y": 30}}], "closed": false}], "fill": null, "stroke": {"color": "#aa3300", "width": 4, "join": "miter", "cap": "butt"}, "opacity": 1},
        {"id": "t", "type": "text", "text": "hi"}
    ]);
    for c in g["crayon"].as_array().unwrap() {
        let seed = c["seed"].as_u64().unwrap() as u32;
        let got = crayon::crayon_shapes(input.as_array().unwrap(), seed, 1.0, &CRAYON);
        close(&Value::Array(got), &c["out"], &format!("seed {seed}"));
    }
    for s in g["scales"].as_array().unwrap() {
        let got = crayon::scale_for(s);
        close(&serde_json::json!(got), &s["scale"], "scale");
    }
    let src = serde_json::json!({"width": 320, "height": 200, "background": null, "shapes": input});
    let doc = crayon::crayon_doc(&src, "Sunset in crayon", 99);
    let drawing = doc["drawings"].as_object().unwrap().values().next().unwrap();
    close(&drawing["shapes"], &g["docShapes"], "doc shapes");
}

fn beats_json(b: &[crate::app::mascot::timing::Beat]) -> Value {
    Value::Array(b.iter().map(|b| match b.hold {
        Some(h) => serde_json::json!({"anim": b.anim, "hold": h}),
        None => serde_json::json!({"anim": b.anim}),
    }).collect())
}

fn doing_word(d: super::potter::Doing) -> &'static str {
    use super::potter::Doing::*;
    match d {
        Wander => "wander",
        Draw => "draw",
        Window => "window",
        Eat => "eat",
        Nap => "nap",
        Hop => "hop",
        Admire => "admire",
        Rest => "rest",
        Play => "play",
    }
}

#[test]
fn his_moves_round_the_room_are_today_s() {
    let g = golden(include_str!("../../../../../../goldens/pet/potter.json"));
    let ctx = PotterCtx { has_colours: true, since_input: 12_000.0, has_toy: true };
    let mut p = start_potter();
    let mut rng = seeded(3);
    for (i, want) in g["moves"].as_array().unwrap().iter().enumerate() {
        p = step_potter(&p, p.left, &ctx, &mut rng);
        let got = serde_json::json!({"doing": doing_word(p.mv.doing), "spot": p.mv.spot.word(), "ms": p.mv.ms, "words": p.mv.words, "beats": beats_json(&p.mv.beats)});
        close(&got, want, &format!("move {i}"));
    }
    for pick in g["picks"].as_array().unwrap() {
        let from = Spot::from_word(pick["from"].as_str().unwrap()).unwrap();
        let m = pick_next(&[super::potter::Doing::Wander], from, &PotterCtx { has_colours: false, since_input: 40_000.0, has_toy: false }, &mut seeded(21));
        let got = serde_json::json!({"doing": doing_word(m.doing), "spot": m.spot.word(), "beats": beats_json(&m.beats), "ms": m.ms, "words": m.words});
        close(&got, &pick["move"], &format!("pick from {}", pick["from"]));
    }
}

#[test]
fn what_he_got_up_to_is_today_s() {
    let g = golden(include_str!("../../../../../../goldens/pet/away.json"));
    for h in g["howMany"].as_array().unwrap() {
        assert_eq!(away::how_many(h["gap"].as_f64().unwrap()) as u64, h["n"].as_u64().unwrap(), "gap {}", h["gap"]);
    }
    let pets = [PetState::default(), {
        let thing = |i: u64| super::model::PetThing { id: format!("t{i}"), name: format!("Thing {i}"), picture: "data:,".into(), given_at: 1_700_000_000_000.0 + i as f64 * 1000.0, source: None };
        PetState { colours: vec!["#112233".into(), "#445566".into(), "#778899".into()], things: vec![thing(0), thing(1)], ..Default::default() }
    }];
    for c in g["did"].as_array().unwrap() {
        let (pi, gap) = (c["pet"].as_u64().unwrap() as usize, c["gap"].as_f64().unwrap());
        let mut rng = seeded((gap as u32) * 7 + pi as u32);
        let did = away::what_he_did(&pets[pi], gap, &mut rng);
        let got = Value::Array(did.iter().map(Happening::to_json).collect());
        close(&got, &c["did"], &format!("pet {pi} gap {gap}"));
    }
    let back = away::come_back(&pets[1], 4.0, "2026-12-02", &mut seeded(5));
    close(back.lately.as_ref().unwrap(), &g["back"], "back");
    close(&away::read_lately(back.lately.as_ref()).unwrap().to_json(), &g["readBack"], "read back");
    let tz = TimeZone::system();
    for w in g["when"].as_array().unwrap() {
        assert_eq!(away::when_given(w["givenAt"].as_f64().unwrap(), w["now"].as_f64().unwrap(), &tz), w["text"].as_str().unwrap());
    }
}

#[test]
fn the_decision_to_make_a_present_is_today_s() {
    let g = golden(include_str!("../../../../../../goldens/pet/present-due.json"));
    let at = g["at"].as_f64().unwrap();
    let tz = TimeZone::system();
    for c in g["cases"].as_array().unwrap() {
        let pet: PetState = serde_json::from_value(c["pet"].clone()).unwrap();
        let want = match c["due"].as_str() {
            Some("stage") => Some(PresentReason::Stage),
            Some("thanks") => Some(PresentReason::Thanks),
            _ => None,
        };
        assert_eq!(present_due(&pet, at, &tz), want, "{}", c["name"]);
    }
}

//! The sound and lip sync maths held to what today's TypeScript does (`test/native/audio.gen.test.ts` writes `native/goldens/audio/`).

use fl_doc::draft::Draft;
use fl_lipsync::align::{align_line, blend_aligned};
use fl_lipsync::analysis::{guess_mouths, hold_at_least, pool_steps, smooth_path, to_mono, MouthOptions, Tuning};
use fl_lipsync::apply::{apply_mouths, set_mouth_at};
use fl_lipsync::chart::{frame_for_mouth, mouth_for_label, norm_label, Mouth};
use fl_lipsync::classify::classify_steps;
use fl_lipsync::dsp::{measure_steps, step_count, step_rows};
use fl_lipsync::text::{line_mouths, word_mouths, Expected};
use fl_lipsync::words::{expected_from_text, number_words, spoken_words};
use serde_json::Value;
use std::io::Read;

fn golden(name: &str) -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/audio").join(name);
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn mouth(v: &Value) -> Mouth {
    Mouth::from_id(v.as_str().unwrap()).unwrap()
}

fn mouths(v: &Value) -> Vec<Mouth> {
    v.as_array().unwrap().iter().map(mouth).collect()
}

fn ids(m: &[Mouth]) -> Vec<&'static str> {
    m.iter().map(|m| m.id()).collect()
}

fn expected_of(v: &Value) -> Vec<Expected> {
    v.as_array().unwrap().iter().map(|e| Expected { mouth: mouth(&e["mouth"]), word: e["word"].as_bool().unwrap() }).collect()
}

fn exp_json(e: &[Expected]) -> Value {
    Value::Array(e.iter().map(|x| serde_json::json!({"mouth": x.mouth.id(), "word": x.word})).collect())
}

fn odds_of(v: &Value) -> Vec<[f32; 10]> {
    v.as_array().unwrap().iter().map(|r| {
        let mut a = [0.0f32; 10];
        for (i, x) in r.as_array().unwrap().iter().enumerate() {
            a[i] = x.as_f64().unwrap() as f32;
        }
        a
    }).collect()
}

fn close(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol * (1.0 + b.abs()), "{what}: {a} vs {b}");
}

#[test]
fn the_chart_matches() {
    let g = golden("units.json.gz");
    let mut n = 0;
    for u in g["units"].as_array().unwrap().iter().filter(|u| u["group"] == "chart") {
        let a = &u["args"];
        match u["fn"].as_str().unwrap() {
            "frameForMouth" => {
                let labels: Vec<String> = a["labels"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect();
                assert_eq!(frame_for_mouth(&labels, mouth(&a["mouth"])) as f64, u["ret"].as_f64().unwrap(), "{a}");
            }
            "mouthForLabel" => assert_eq!(mouth_for_label(a["label"].as_str().unwrap()).map(|m| m.id()), u["ret"].as_str(), "{a}"),
            "normLabel" => assert_eq!(norm_label(a["label"].as_str().unwrap()), u["ret"].as_str().unwrap()),
            _ => continue,
        }
        n += 1;
    }
    assert!(n > 50, "{n}");
}

#[test]
fn spelling_and_numbers_match() {
    let g = golden("units.json.gz");
    let mut n = 0;
    for u in g["units"].as_array().unwrap() {
        let a = &u["args"];
        match (u["group"].as_str().unwrap(), u["fn"].as_str().unwrap()) {
            ("text", "wordMouths") => assert_eq!(ids(&word_mouths(a["word"].as_str().unwrap())), ids(&mouths(&u["ret"])), "{a}"),
            ("text", "lineMouths") => assert_eq!(exp_json(&line_mouths(a["text"].as_str().unwrap())), u["ret"], "{a}"),
            ("words", "numberWords") => assert_eq!(serde_json::json!(number_words(a["digits"].as_str().unwrap().replace(',', "").as_str())), u["ret"], "{a}"),
            ("words", "spokenWords") => assert_eq!(serde_json::json!(spoken_words(a["token"].as_str().unwrap())), u["ret"], "{a}"),
            _ => continue,
        }
        n += 1;
    }
    assert!(n > 70, "{n}");
}

#[test]
fn typed_lines_are_read_with_the_list() {
    let g = golden("units.json.gz");
    for l in g["lines"].as_array().unwrap() {
        let text = l["text"].as_str().unwrap();
        assert_eq!(exp_json(&expected_from_text(text)), l["expected"], "{text}");
    }
}

#[test]
fn smoothing_pooling_holding_and_aligning_match() {
    let g = golden("units.json.gz");
    let classes: Vec<Mouth> = fl_lipsync::chart::MOUTHS.to_vec();
    let _ = classes;
    for p in g["pieces"].as_array().unwrap() {
        match p["fn"].as_str().unwrap() {
            "smoothPath" => {
                let odds = odds_of(&p["odds"]);
                let got = smooth_path(&odds, p["cost"].as_f64().unwrap(), p["hold"].as_f64().unwrap(), p["free"].as_i64().unwrap());
                let want: Vec<usize> = p["ret"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect();
                assert_eq!(got, want);
            }
            "poolSteps" => {
                let odds = odds_of(&p["odds"]);
                let got = pool_steps(&odds, p["fps"].as_f64().unwrap(), p["frames"].as_u64().unwrap() as usize, 2.0, 1.2);
                let want = odds_of(&p["ret"]);
                for (i, (a, b)) in got.iter().zip(&want).enumerate() {
                    for c in 0..10 {
                        close(a[c] as f64, b[c] as f64, 2e-6, &format!("pool {i} {c}"));
                    }
                }
                assert_eq!(got.len(), want.len());
            }
            "holdAtLeast" => assert_eq!(ids(&hold_at_least(&mouths(&p["mouths"]), p["min"].as_f64().unwrap(), Mouth::Mbp)), ids(&mouths(&p["ret"]))),
            "alignLine" => {
                let odds = odds_of(&p["odds"]);
                let got = align_line(&odds, &expected_of(&p["expected"]));
                if p["ret"].is_null() {
                    assert!(got.is_none());
                } else {
                    let got = got.unwrap();
                    assert_eq!(ids(&got), ids(&mouths(&p["ret"])));
                    let blended = blend_aligned(&odds, &got, 0.4);
                    let want = odds_of(&p["blended"]);
                    for (a, b) in blended.iter().zip(&want) {
                        for c in 0..10 {
                            close(a[c] as f64, b[c] as f64, 2e-6, "blend");
                        }
                    }
                }
            }
            other => panic!("{other}"),
        }
    }
}

fn read_wav(path: &str) -> (Vec<f32>, f64) {
    let b = std::fs::read(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").join(path)).unwrap();
    let rate = u32::from_le_bytes([b[24], b[25], b[26], b[27]]) as f64;
    let samples = b[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
    (samples, rate)
}

#[test]
fn listening_matches_on_the_fixed_clips() {
    let g = golden("analysis.json.gz");
    for clip in g.as_array().unwrap() {
        let name = clip["name"].as_str().unwrap();
        let (samples, rate) = match name {
            "moon-slt" => read_wav("native/fixtures/lipsync/moon-slt.wav"),
            "moon-espeak" => read_wav("native/fixtures/lipsync/moon-espeak.wav"),
            "hello-speech" => read_wav("scripts/docs/help/assets/hello-speech.wav"),
            _ => {
                // The made-up signal.
                let n = 96000usize;
                let rate = 48000.0;
                let (mut left, mut right) = (vec![0.0f32; n], vec![0.0f32; n]);
                let mut s: u32 = 5;
                let mut rnd = || {
                    s = s.wrapping_add(0x6d2b79f5);
                    let mut t = s;
                    t = (t ^ (t >> 15)).wrapping_mul(t | 1);
                    t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
                    ((t ^ (t >> 14)) as f64) / 4294967296.0
                };
                for i in 0..n {
                    let t = i as f64 / rate;
                    let burst = if (t * 9.0).sin() > 0.1 { 1.0 } else { 0.0 };
                    let tone = (2.0 * std::f64::consts::PI * 140.0 * t).sin() * 0.5 + (2.0 * std::f64::consts::PI * 700.0 * t).sin() * 0.25 + (2.0 * std::f64::consts::PI * 1800.0 * t).sin() * 0.1;
                    left[i] = (burst * if t < 1.0 { tone } else { (rnd() - 0.5) * 0.4 }) as f32;
                    right[i] = (left[i] as f64 * 0.5) as f32;
                }
                (to_mono(&[left, right]), rate)
            }
        };
        assert_eq!(rate, clip["rate"].as_f64().unwrap(), "{name}");
        assert_eq!(samples.len() as u64, clip["length"].as_u64().unwrap(), "{name}");
        let steps = step_count(samples.len(), rate);
        assert_eq!(steps as u64, clip["steps"].as_u64().unwrap(), "{name}");
        let feats = measure_steps(&samples, rate, 0, steps);
        let rows = step_rows(&feats);
        // Every fifth row, as the numbers were written.
        let mut worst = 0.0f64;
        for (i, want) in clip["rows"].as_array().unwrap().iter().enumerate() {
            let Some(want) = want.as_array() else { continue };
            for (c, w) in want.iter().enumerate() {
                let d = (rows[i][c] as f64 - w.as_f64().unwrap()).abs();
                worst = worst.max(d);
                assert!(d < 2e-3, "{name} row {i} col {c}: {} vs {}", rows[i][c], w);
            }
        }
        eprintln!("{name}: worst row difference {worst:e}");
        if name != "synthetic" {
            let want_level = clip["feats"]["level"].as_array().unwrap();
            for (i, f) in feats.iter().enumerate() {
                close(f.level, want_level[i].as_f64().unwrap(), 1e-5, &format!("{name} level {i}"));
            }
            let odds = classify_steps(&rows);
            let want = odds_of(&clip["odds"]);
            let mut worst_odds = 0.0f64;
            for (i, (a, b)) in odds.iter().zip(&want).enumerate() {
                for c in 0..10 {
                    let d = (a[c] as f64 - b[c] as f64).abs();
                    worst_odds = worst_odds.max(d);
                    assert!(d < 2e-3, "{name} odds {i} {c}");
                }
            }
            eprintln!("{name}: worst odds difference {worst_odds:e}");
        }
        let expected = expected_of(&clip.get("expected").cloned().unwrap_or(Value::Array(vec![])));
        for case in clip["cases"].as_array().unwrap() {
            let fps = case["fps"].as_f64().unwrap();
            let frames = case["frames"].as_u64().unwrap() as usize;
            let mut opts = MouthOptions::default();
            let text = case["text"].as_str().unwrap();
            if !text.is_empty() {
                opts.expected = Some(expected.clone());
            }
            if let Some(m) = case.get("minHold").and_then(Value::as_f64) {
                opts.min_hold = Some(m);
            }
            if let Some(l) = case.get("lead").and_then(Value::as_f64) {
                opts.lead = Some(l);
            }
            if let Some(w) = case.get("textWeight").and_then(Value::as_f64) {
                opts.tune = Tuning { text_weight: w, switch_cost: 1.4, ..Tuning::default() };
            }
            let got = guess_mouths(&samples, rate, fps, frames, &opts);
            let want = mouths(&case["mouths"]);
            let differ = got.iter().zip(&want).filter(|(a, b)| a != b).count();
            eprintln!("{name} fps {fps} text {:?}: {differ} of {} frames differ", &text[..text.len().min(8)], want.len());
            assert_eq!(ids(&got), ids(&want), "{name} fps {fps} text {text:?}");
        }
    }
}

#[test]
fn mouths_on_a_layer_match() {
    let g = golden("apply.json.gz");
    for sc in g.as_array().unwrap() {
        let name = sc["name"].as_str().unwrap();
        let counter = std::cell::Cell::new(0u32);
        let c2 = std::rc::Rc::new(counter);
        let c3 = c2.clone();
        fl_doc::doc::set_uid_source(Some(Box::new(move |p| {
            c3.set(c3.get() + 1);
            format!("{p}#{}", c3.get())
        })));
        let mut doc = sc["start"].clone();
        for (i, step) in sc["steps"].as_array().unwrap().iter().enumerate() {
            let mut ret = 0.0;
            let mut d = Draft::new(&mut doc);
            if step["do"] == "apply" {
                ret = apply_mouths(&mut d, step["layer"].as_str().unwrap(), step["start"].as_f64().unwrap(), &mouths(&step["mouths"])) as f64;
            } else {
                let ok = set_mouth_at(&mut d, step["layer"].as_str().unwrap(), step["frame"].as_f64().unwrap(), step["index"].as_u64().unwrap() as usize);
                if ok {
                    ret = 1.0;
                }
            }
            let _ = d.finish();
            let want_ret = if step["ret"].is_boolean() { if step["ret"].as_bool().unwrap() { 1.0 } else { 0.0 } } else { step["ret"].as_f64().unwrap() };
            assert_eq!(ret, want_ret, "{name} step {i} return");
            assert_eq!(doc, step["doc"], "{name} step {i}");
        }
        fl_doc::doc::set_uid_source(None);
    }
}

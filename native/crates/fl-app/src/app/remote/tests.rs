//! The remote door's rules held to what today's TypeScript does (`goldens/remote/remote.json.gz`).

use super::handler::{handle, Ask, Request};
use super::rules::*;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::io::Read;

fn golden() -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/remote/remote.json.gz");
    let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut s = String::new();
    flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut s).unwrap();
    serde_json::from_str(&s).unwrap()
}

/// `{ "$repeat": ["x", n] }` stands for a long string in the golden.
fn expand(v: &Value) -> Value {
    match v {
        Value::Object(o) if o.len() == 1 && o.contains_key("$repeat") => {
            let a = o["$repeat"].as_array().unwrap();
            Value::String(a[0].as_str().unwrap().repeat(a[1].as_u64().unwrap() as usize))
        }
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), expand(x))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(expand).collect()),
        x => x.clone(),
    }
}

#[test]
fn labels_are_cleaned_the_same() {
    for c in golden()["labels"].as_array().unwrap() {
        let raw = if c["raw"] == "__undefined" { Value::Null } else { c["raw"].clone() };
        assert_eq!(clean_label(&raw, LABEL_MAX), c["out"].as_str().unwrap(), "{raw}");
        assert_eq!(clean_label(&raw, 10), c["short"].as_str().unwrap(), "{raw}");
    }
}

#[test]
fn the_same_commands_are_off_the_list() {
    let rows = golden()["runnable"].as_array().unwrap().clone();
    assert!(rows.len() > 50);
    for c in rows {
        assert_eq!(is_runnable(c["id"].as_str().unwrap()), c["out"].as_bool().unwrap(), "{}", c["id"]);
    }
}

#[test]
fn what_a_run_may_choose_is_read_the_same() {
    for c in golden()["setCases"].as_array().unwrap() {
        let raw = c["raw"].as_object().unwrap();
        let got = clean_app_set(raw);
        let want = &c["out"];
        match got {
            Ok(m) => assert_eq!(Value::Object(m), want["ok"], "{}", c["raw"]),
            Err(e) => assert_eq!(e, want["err"].as_str().unwrap(), "{}", c["raw"]),
        }
    }
}

fn run_json(r: &CleanRun) -> Value {
    let steps: Vec<Value> = r.steps.iter().map(|s| match s {
        Step::Command(c) => json!({"command": c}),
        Step::Set(m) => json!({"set": Value::Object(m.clone())}),
    }).collect();
    json!({"steps": steps, "label": r.label})
}

#[test]
fn runs_are_checked_the_same() {
    for c in golden()["runCases"].as_array().unwrap() {
        let raw = &c["raw"];
        let want = &c["out"];
        match clean_run(raw) {
            Ok(r) => {
                assert_eq!(want["ok"], true, "{raw}");
                assert_eq!(run_json(&r), want["value"], "{raw}");
            }
            Err(e) => {
                assert_eq!(want["ok"], false, "{raw}");
                assert_eq!(e.message, want["message"].as_str().unwrap(), "{raw}");
                assert_eq!(if e.refused { "refused" } else { "invalid" }, want["reason"].as_str().unwrap(), "{raw}");
            }
        }
    }
}

#[test]
fn scripts_are_checked_the_same() {
    for c in golden()["scriptCases"].as_array().unwrap() {
        let raw = expand(&c["raw"]);
        let want = &c["out"];
        match clean_script(&raw) {
            Ok(r) => {
                assert_eq!(want["ok"], true, "{raw}");
                assert_eq!(expand(&want["value"]), json!({"code": r.code, "name": r.name}), "case");
            }
            Err(e) => {
                assert_eq!(want["ok"], false);
                assert_eq!(e.message, want["message"].as_str().unwrap());
                assert_eq!(if e.refused { "refused" } else { "invalid" }, want["reason"].as_str().unwrap());
            }
        }
    }
}

#[test]
fn what_is_in_the_way_says_the_same_words() {
    let rows = golden()["busy"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 16);
    for c in rows {
        let i = &c["in"];
        let b = Busy { pointer_down: i["pointerDown"] == true, dialog_open: i["dialogOpen"] == true, script_running: i["scriptRunning"] == true, run_in_progress: i["runInProgress"] == true };
        match (busy_reason(b), &c["out"]) {
            (None, Value::Null) => {}
            (Some((d, m)), o) => assert_eq!((d, m), (o["detail"].as_str().unwrap(), o["message"].as_str().unwrap())),
            (a, o) => panic!("{a:?} vs {o}"),
        }
    }
}

#[test]
fn the_drawing_summary_is_the_same() {
    for c in golden()["summaries"].as_array().unwrap() {
        assert_eq!(summarize(&c["doc"]), c["out"]);
    }
}

#[test]
fn a_run_is_described_in_the_same_words() {
    let labels: BTreeMap<&str, &str> = [("edit.duplicate", "Duplicate"), ("view.fit", "Fit to window"), ("tween.make", "Make in-betweens"), ("select.all", "Select all")].into_iter().collect();
    for c in golden()["describes"].as_array().unwrap() {
        let steps: Vec<Step> = c["steps"].as_array().unwrap().iter().map(|s| match s.get("command") {
            Some(id) => Step::Command(id.as_str().unwrap().into()),
            None => Step::Set(s["set"].as_object().cloned().unwrap_or_else(Map::new)),
        }).collect();
        assert_eq!(describe_run(&steps, &|id| labels.get(id).map(|s| s.to_string())), c["out"].as_str().unwrap(), "{}", c["steps"]);
    }
}

#[test]
fn every_request_is_answered_the_same() {
    let g = golden();
    let key = g["key"].as_str().unwrap().to_string();
    let rows = g["handled"].as_array().unwrap().clone();
    assert!(rows.len() > 40);
    for c in rows {
        let r = expand(&c["req"]);
        let headers: BTreeMap<String, Vec<String>> = r["headers"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), match v { Value::Array(a) => a.iter().map(|x| x.as_str().unwrap().to_string()).collect(), x => vec![x.as_str().unwrap().to_string()] })).collect();
        let req = Request { method: r["method"].as_str().unwrap().into(), url: r["url"].as_str().unwrap().into(), headers, body: r["body"].as_str().unwrap().into(), port: r["port"].as_u64().unwrap() as u16 };
        let mode = r["mode"].as_str().unwrap().to_string();
        let mut asked: Vec<Value> = Vec::new();
        let out = handle(&req, &key, &mut |a: &Ask| {
            asked.push(a.to_json());
            match mode.as_str() {
                "none" => None,
                "bogus" => Some(json!({"status": 201, "body": {"ok": true}})),
                "status" => Some(json!({"status": 409, "body": {"ok": false, "reason": "busy"}})),
                _ => Some(json!({"status": 200, "body": {"ok": true, "asked": a.to_json()}})),
            }
        });
        let want = &c["out"];
        let label = format!("{} {} {:?}", req.method, req.url, req.headers);
        assert_eq!(out.status as u64, want["status"].as_u64().unwrap(), "{label}");
        assert_eq!(out.body, want["body"], "{label}");
        let hs: BTreeMap<String, String> = want["headers"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect();
        assert_eq!(out.headers, hs, "{label}");
        assert_eq!(Value::Array(asked), c["asked"], "{label}");
    }
}

#[test]
fn a_script_is_answered_the_same() {
    use super::script::*;
    let g = golden();
    let rows = g["scriptAnswers"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 6);
    for c in rows {
        let r = &c["result"];
        let res = ScriptResult {
            ok: r["ok"] == true,
            message: r["message"].as_str().map(String::from),
            line: r["line"].as_u64().map(|l| l as u32),
            ended: match r["ended"].as_str() {
                Some("stopped") => Some("stopped"),
                Some(_) => Some("stuck"),
                None => None,
            },
            changes: r["changes"].as_u64().unwrap() as usize,
            ms: r["ms"].as_u64().unwrap() as u128,
            printed: r["printed"].as_array().unwrap().iter().map(|p| (p["level"].as_str().unwrap().to_string(), p["text"].as_str().unwrap().to_string())).collect(),
        };
        let what = clean_script(&c["body"]).unwrap();
        let (out, outcome, note) = answer(&res);
        assert_eq!(out, c["out"], "{}", c["body"]);
        let log = &c["log"][0];
        assert_eq!(format!("Ran the script \"{}\" ({} lines)", what.name, what.code.split('\n').count()), log["what"].as_str().unwrap());
        assert_eq!(match outcome { super::door::Outcome::Done => "done", super::door::Outcome::Refused => "refused", super::door::Outcome::Failed => "failed" }, log["outcome"].as_str().unwrap());
        assert_eq!(note, log["note"].as_str().map(String::from));
    }
}

#[test]
fn what_a_script_prints_is_kept_short() {
    use super::script::*;
    use fl_plugins::script_run::{PrintedLine, RunOutcome};
    let printed: Vec<PrintedLine> = (0..250).map(|_| PrintedLine { level: "log".into(), text: "x".repeat(900) }).collect();
    let o = RunOutcome { ok: true, message: None, line: None, ended: None, changes: 1, ms: 3, printed };
    let r = ScriptResult::from_outcome(&o);
    assert_eq!(r.printed.len(), 200);
    assert_eq!(r.printed[0].1.chars().count(), 500);
}

#[test]
fn hello_says_scripts_are_reached() {
    let g = golden();
    assert_eq!(g["hello"]["body"]["reaches"], json!(super::door::REACHES));
}

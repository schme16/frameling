//! Going live with OBS, held to what today's TypeScript does (`test/native/obs.gen.test.ts` writes `native/goldens/obs/obs.json.gz`):
//! addresses, the rulebook over random walks, the words, the Live pill, and the messages of real conversations with a pretend OBS
//! that today's ObsSession had with the real obs-websocket-js client.

mod common;
use common::same;
use fl_stream::obs::*;
use serde_json::{Value, json};
use std::io::Read;

fn golden() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/obs/obs.json.gz");
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn state_of(v: &Value) -> State {
    State::from_json(v).expect("a state")
}

#[test]
fn addresses_are_read_as_today() {
    let g = golden();
    for c in g["addresses"].as_array().unwrap() {
        let got = match parse_address(c["in"].as_str().unwrap()) {
            Ok(a) => json!({"ok": true, "host": a.host, "port": a.port, "url": a.url}),
            Err(why) => json!({"ok": false, "why": why}),
        };
        same(&got, &c["out"], 0.0, "address", c);
    }
}

#[test]
fn outputs_and_failures_are_sorted_as_today() {
    let g = golden();
    for c in g["states"].as_array().unwrap() {
        let got = output_active(c["in"].as_str().unwrap()).map_or(Value::Null, Value::Bool);
        same(&got, &c["out"], 0.0, "state", c);
    }
    for c in g["failures"].as_array().unwrap() {
        let code = c["in"]["code"].as_f64();
        let message = c["in"]["message"].as_str().unwrap_or("");
        same(&json!(classify_failure(code, message).word()), &c["out"], 0.0, "failure", c);
    }
    for c in g["delays"].as_array().unwrap() {
        same(&json!(retry_delay(c["in"].as_u64().unwrap() as u32)), &c["out"], 0.0, "delay", c);
    }
}

#[test]
fn the_rulebook_agrees_over_every_walk() {
    let g = golden();
    let mut n = 0;
    for (w, walk) in g["walks"].as_array().unwrap().iter().enumerate() {
        let mut s = state_of(&walk["start"]);
        for (i, st) in walk["steps"].as_array().unwrap().iter().enumerate() {
            let ev = Event::from_json(&st["ev"]).expect("an event");
            let out = obs_step(&s, &ev);
            let at = format!("walk {w} step {i}");
            same(&out.state.to_json(), &st["state"], 0.0, &at, &st["ev"]);
            same(&Value::Array(out.actions.iter().map(Action::to_json).collect()), &st["actions"], 0.0, &at, &st["ev"]);
            s = out.state;
            n += 1;
        }
    }
    assert!(n > 3000, "{n} steps");
}

#[test]
fn the_words_and_the_pill_are_today_s() {
    let g = golden();
    for c in g["looks"].as_array().unwrap() {
        let s = state_of(&c["state"]);
        let got = look(&s).map_or(Value::Null, |l| json!({"tone": l.tone.word(), "label": l.label, "detail": l.detail}));
        same(&got, &c["look"], 0.0, "look", &c["state"]);
        same(&json!(status_line(&s)), &c["status"], 0.0, "status", &c["state"]);
        for p in c["pills"].as_array().unwrap() {
            let audience = p["audience"].as_bool().unwrap();
            let got = pill(audience, p["waiting"].as_u64().unwrap(), &s).map_or(Value::Null, |m| {
                json!({
                    "tone": m.tone.map_or("audience", |k| k.word()),
                    "hasAudience": m.audience,
                    "obs": m.obs.as_ref().map(|o| json!({"kind": o.kind.word(), "colour": o.colour.word(), "word": o.word, "fix": o.fix})),
                    "label": m.label,
                    "detail": m.detail,
                })
            });
            let want = if p["out"].is_null() {
                Value::Null
            } else {
                let o = &p["out"];
                json!({"tone": o["tone"], "hasAudience": !o["audience"].is_null(), "obs": o["obs"], "label": o["label"], "detail": o["detail"]})
            };
            same(&got, &want, 0.0, "pill", p);
        }
    }
}

#[test]
fn the_challenge_answer_is_today_s() {
    let g = golden();
    for c in g["auths"].as_array().unwrap() {
        let got = auth_string(c["salt"].as_str().unwrap(), c["challenge"].as_str().unwrap(), c["password"].as_str().unwrap());
        same(&json!(got), &c["out"], 0.0, "auth", c);
    }
    assert_eq!(g["outputEvents"].as_u64().unwrap(), OUTPUT_EVENTS);
}

/// Plays one recorded conversation: what Frameling would send for each thing the pretend OBS said, and what it would make of it.
#[test]
fn the_messages_match_real_conversations() {
    let g = golden();
    for t in g["talks"].as_array().unwrap() {
        let name = t["name"].as_str().unwrap();
        let typed = t["typed"].as_str().unwrap();
        let client = t["client"].as_array().unwrap();
        let mut said: Vec<Value> = vec![];
        let (mut streaming, mut recording, mut up) = (None, None, false);
        let mut emitted = vec![];
        for text in t["server"].as_array().unwrap() {
            match parse(text.as_str().unwrap()) {
                Incoming::Hello { rpc_version, auth } => {
                    said.push(identify(&rpc_version, auth.as_ref().map(|(s, c)| (s.as_str(), c.as_str())), typed));
                    if said.len() == 1 && !client.is_empty() {
                        same(&said[0], &client[0], 0.0, name, &client[0]);
                    }
                }
                Incoming::Identified => {
                    up = true;
                    said.push(request("r1", GET_STREAM));
                    said.push(request("r2", GET_RECORD));
                }
                Incoming::Response { id, ok, active } => {
                    assert!(ok);
                    if id == "r1" { streaming = Some(active) } else { recording = Some(active) }
                }
                Incoming::Output { kind, active: Some(a) } if up && streaming.is_some() && recording.is_some() => {
                    emitted.push(json!({"type": "output", "kind": if kind == OutKind::Stream { "stream" } else { "record" }, "active": a}));
                }
                _ => {}
            }
        }
        // What was sent matches, message for message.
        assert_eq!(said.len(), client.len(), "{name}: messages sent");
        for (i, (got, want)) in said.iter().zip(client).enumerate() {
            same(got, want, 0.0, &format!("{name} message {i}"), want);
        }
        let r = &t["result"];
        if r["ok"].as_bool() == Some(true) {
            same(&json!({"ok": true, "streaming": streaming.unwrap(), "recording": recording.unwrap()}), r, 0.0, name, r);
        }
        let want: Vec<Value> = t["emitted"].as_array().unwrap().iter().filter(|m| m["type"] == "output").cloned().collect();
        if r["ok"].as_bool() == Some(true) {
            same(&Value::Array(emitted), &Value::Array(want), 0.0, name, r);
        }
    }
}

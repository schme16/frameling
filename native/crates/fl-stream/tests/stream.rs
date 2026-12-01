//! The streaming logic held to what today's TypeScript does (`test/native/stream.gen.test.ts` writes `native/goldens/stream/`).

mod common;
use common::{golden, same};
use fl_stream::dares::*;
use fl_stream::gate::*;
use fl_stream::guess::{self, Ending, Reason};
use fl_stream::jar::*;
use fl_stream::text::*;
use fl_stream::votes::{self, AgainWay, NoIdWay, Turned, Ways};
use serde_json::{Value, json};

fn opt(v: &Value) -> Value {
    v.clone()
}

fn s(v: &Value) -> Value {
    // `undefined` came through as a missing key: nothing to do, a null is a null.
    v.clone()
}

#[test]
fn text_is_cleaned_as_today() {
    let g = golden("text");
    for c in g["chat"].as_array().unwrap() {
        let got = clean_chat_text(&c["raw"], c["max"].as_u64().unwrap() as usize);
        same(&json!(got.map(|t| json!({"text": t}))), &c["out"], 0.0, "chat", c);
    }
    for c in g["names"].as_array().unwrap() {
        let got = clean_display_name(&c["raw"], c["max"].as_u64().unwrap() as usize);
        same(&json!(got), &c["out"], 0.0, "name", c);
    }
    for c in g["review"].as_array().unwrap() {
        let got = clean_review_text(&c["raw"], c["max"].as_u64().unwrap() as usize);
        same(&json!(got), &c["out"], 0.0, "review", c);
    }
    for c in g["reviewer"].as_array().unwrap() {
        same(&json!(clean_reviewer_name(&c["raw"], "Reviewer")), &c["out"], 0.0, "reviewer", c);
    }
    for c in g["links"].as_array().unwrap() {
        same(&json!(without_links_and_mentions(c["raw"].as_str().unwrap())), &c["out"], 0.0, "links", c);
    }
    for c in g["message"].as_array().unwrap() {
        same(&json!(clean_message(&c["raw"]).map(|t| json!({"text": t}))), &c["out"], 0.0, "message", c);
    }
}

// ---------------------------------------------------------------- the gate

struct Spec {
    id: &'static str,
    label: &'static str,
    kind: &'static str,
    cooldown: Option<f64>,
    touches: bool,
    bulk: bool,
    parse: bool,
}

fn spec(name: &str) -> Spec {
    let sp = |id, label, kind, cooldown, touches, bulk, parse| Spec { id, label, kind, cooldown, touches, bulk, parse };
    match name {
        "plain" => sp("quill.cheer", "Quill cheers", "quill", Some(8000.0), false, false, false),
        "plain2" => sp("quill.hop", "Quill hops", "quill", Some(8000.0), false, false, false),
        "other" => sp("view.flip", "Flip", "view", Some(3000.0), false, false, false),
        "nocool" => sp("door.message", "Show a message", "door", None, false, false, false),
        "words" => sp("jar.words", "Add words", "jar", Some(1000.0), false, false, true),
        "bulk" => sp("vote.cast", "Cast a vote", "vote", Some(0.0), false, true, true),
        "bulkplain" => sp("guess.send", "Send a guess", "guess", Some(0.0), false, true, false),
        "draw" => sp("dare.googly", "Googly eyes", "dare-draw", Some(25000.0), true, false, false),
        "drawLasting" => sp("dare.colour", "Colour roulette", "dare-draw2", Some(25000.0), true, false, false),
        "lasting" => sp("dare.flip", "Flip the view", "dare-view", Some(45000.0), false, false, false),
        "refuser" => sp("vote.refuse", "Refuser", "refuse", Some(0.0), false, false, true),
        "coolrefuser" => sp("jar.refuse", "Cool refuser", "refuse2", Some(0.0), false, false, true),
        "badrefusal" => sp("jar.badword", "Bad word", "refuse3", Some(0.0), false, false, true),
        "throws" => sp("x.throws", "Throws", "broken", Some(0.0), false, false, false),
        "notready" => sp("vote.notready", "Not ready", "notready", Some(0.0), false, false, false),
        "parsethrows" => sp("x.parsethrows", "Parse throws", "broken2", Some(0.0), false, false, true),
        other => panic!("no spec {other}"),
    }
}

#[derive(Default)]
struct TestHost {
    log: Vec<Value>,
}

impl Host for TestHost {
    fn parse(&mut self, id: &str, raw: &Value) -> Parsed {
        match id {
            "jar.words" => match raw.as_str().map(|s| s.trim()) {
                Some(t) if !t.is_empty() => Parsed::Payload(json!(t)),
                _ => Parsed::Invalid,
            },
            "vote.cast" => if raw.is_object() || raw.is_array() { Parsed::Payload(raw.clone()) } else { Parsed::Invalid },
            "vote.refuse" => Parsed::Refused(refusal("closed", None)),
            "jar.refuse" => Parsed::Refused(refusal("channel-wait", Some(1234.6))),
            "jar.badword" => Parsed::Refused(refusal("Not OK!", None)),
            _ => Parsed::Invalid,
        }
    }
    fn ready(&self, id: &str) -> bool {
        id != "vote.notready"
    }
    fn run(&mut self, id: &str, payload: &Value, ctl: u64, can_edit: bool) -> Run {
        self.log.push(json!({"run": id, "n": ctl, "payload": payload, "edit": can_edit}));
        match id {
            "x.throws" => Run::Failed,
            "dare.flip" | "dare.colour" => Run::Lasting,
            _ => Run::Done,
        }
    }
    fn abort(&mut self, ctl: u64) {
        self.log.push(json!({"abort": ctl}));
    }
    fn door(&mut self, id: &str, open: bool) {
        self.log.push(json!({"door": id, "open": open}));
    }
}

fn verdict_json(v: &Verdict) -> Value {
    match v {
        Verdict::Ran => json!({"ok": true, "outcome": "ran"}),
        Verdict::Queued { position } => json!({"ok": true, "outcome": "queued", "position": position}),
        Verdict::Refused { reason, retry_in_ms, detail } => {
            let mut o = json!({"ok": false, "reason": reason.word()});
            if let Some(r) = retry_in_ms {
                o["retryInMs"] = json!(r);
            }
            if let Some(d) = detail {
                o["detail"] = json!(d);
            }
            o
        }
    }
}

fn limits_json(l: &GateLimits) -> Value {
    json!({"minGapMs": l.min_gap_ms, "maxPerMinute": l.max_per_minute, "maxQueue": l.max_queue, "cooldownScale": l.cooldown_scale, "maxWaitMs": l.max_wait_ms})
}

fn digest(gate: &Gate, host: &TestHost) -> Value {
    let s = gate.snapshot(host);
    let mut rejected = serde_json::Map::new();
    for r in RejectReason::ALL {
        rejected.insert(r.word().into(), json!(s.counts.rejected.get(&r).copied().unwrap_or(0)));
    }
    let by_kind: serde_json::Map<String, Value> = s.counts.by_kind.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    json!({
        "on": s.on,
        "drawingAllowed": s.drawing_allowed,
        "queue": s.queue.iter().map(|q| json!({"ticket": q.ticket, "label": q.label, "kind": q.kind, "at": q.at})).collect::<Vec<_>>(),
        "running": s.running,
        "counts": {"received": s.counts.received, "ran": s.counts.ran, "queued": s.counts.queued, "rejected": rejected, "expired": s.counts.expired, "cleared": s.counts.cleared, "failed": s.counts.failed, "kills": s.counts.kills, "byKind": by_kind},
        "limits": limits_json(&s.limits),
        "doors": s.doors.iter().map(|d| json!({"id": d.0, "label": d.1})).collect::<Vec<_>>(),
        "actions": s.actions.iter().map(|a| json!({"id": a.id, "label": a.label, "kind": a.kind, "cooldown": a.cooldown, "touchesDrawing": a.touches_drawing, "available": a.available, "enabled": a.enabled, "takesDetails": a.takes_details, "bulk": a.bulk, "ready": a.ready})).collect::<Vec<_>>(),
    })
}

#[test]
fn the_gate_does_what_today_s_does() {
    let g = golden("gate");
    for (si, session) in g["sessions"].as_array().unwrap().iter().enumerate() {
        let mut gate = Gate::new();
        let mut host = TestHost::default();
        let mut now = 1_000_000.0_f64;
        for (i, step) in session["steps"].as_array().unwrap().iter().enumerate() {
            let o = &step["op"];
            let mut verdict = Value::Null;
            match o["op"].as_str().unwrap() {
                "register" => {
                    let sp = spec(o["spec"].as_str().unwrap());
                    gate.register_action(ActionDef { id: sp.id.into(), label: sp.label.into(), kind: sp.kind.into(), cooldown: sp.cooldown, touches_drawing: sp.touches, bulk: sp.bulk, has_parse: sp.parse }).unwrap();
                }
                "unregister" => gate.unregister_action(o["id"].as_str().unwrap(), now, &mut host),
                "door" => gate.register_door(o["id"].as_str().unwrap(), &format!("Door {}", o["id"].as_str().unwrap()), &mut host).unwrap(),
                "undoor" => gate.unregister_door(o["id"].as_str().unwrap(), &mut host),
                "on" => gate.set_on(o["v"].as_bool().unwrap(), &mut host),
                "drawing" => gate.set_drawing_allowed(o["v"].as_bool().unwrap(), now, &mut host),
                "enable" => gate.set_action_enabled(o["id"].as_str().unwrap(), o["v"].as_bool().unwrap(), now),
                "submit" => {
                    let id = o["id"].as_str().unwrap_or("\u{0}not a string");
                    verdict = verdict_json(&gate.submit(id, &o["raw"], now, &mut host));
                }
                "kill" => gate.kill(&mut host),
                "clear" => {
                    gate.clear_queue(now);
                }
                "reset" => gate.reset_counts(),
                "limits" => gate.set_limits(limits_for(o["name"].as_str())),
                "advance" => {
                    let to = now + o["ms"].as_f64().unwrap();
                    while let Some(w) = gate.wake_at().filter(|w| *w <= to) {
                        now = now.max(w);
                        gate.pump(now, &mut host);
                    }
                    now = now.max(to);
                }
                "settle" => gate.effect_settled(o["n"].as_u64().unwrap(), o["ok"].as_bool().unwrap()),
                other => panic!("op {other}"),
            }
            let want = &step["verdict"];
            same(&verdict, want, 0.0, &format!("session {si} step {i} verdict"), o);
            let log = Value::Array(std::mem::take(&mut host.log));
            same(&log, &step["log"], 0.0, &format!("session {si} step {i} log"), o);
            same(&digest(&gate, &host), &step["digest"], 0.0, &format!("session {si} step {i} digest"), o);
        }
    }
    for c in g["limits"].as_array().unwrap() {
        same(&limits_json(&limits_for(c["name"].as_str())), &c["limits"], 0.0, "limits", c);
    }
    for (i, r) in g["refusals"].as_array().unwrap().iter().enumerate() {
        let cases = [
            refusal("closed", None),
            refusal("no-option", None),
            refusal("Bad Word!", None),
            refusal(&"x".repeat(30), None),
            refusal("ok", Some(1500.4)),
            refusal("ok", Some(-5.0)),
            refusal_with("ok", true, None),
            refusal_with("ok", false, Some(400.0)),
            refusal("", None),
        ];
        let got = &cases[i];
        let mut o = json!({"refused": true, "detail": got.detail, "reason": got.reason.word()});
        if let Some(r) = got.retry_in_ms {
            o["retryInMs"] = json!(r);
        }
        same(&o, r, 0.0, "refusal", r);
    }
}

// ---------------------------------------------------------------- votes

fn ways_of(v: &Value) -> Ways {
    Ways { again: if v["again"] == "latest" { AgainWay::Latest } else { AgainWay::First }, no_id: if v["noId"] == "count" { NoIdWay::Count } else { NoIdWay::Refuse } }
}

fn salt_of(v: &Value) -> Vec<u8> {
    v.as_array().unwrap().iter().map(|b| b.as_u64().unwrap() as u8).collect()
}

fn turned_word(t: Turned) -> &'static str {
    t.word()
}

#[test]
fn votes_count_as_today_s_do() {
    let g = golden("votes");
    for c in g["setups"].as_array().unwrap() {
        let got = match votes::clean_setup(&c["raw"]) {
            Ok(s) => json!({"ok": true, "setup": {"question": s.question, "options": s.options, "seconds": s.seconds}}),
            Err(r) => json!({"ok": false, "reason": r}),
        };
        same(&got, &c["out"], 0.0, "setup", c);
    }
    for c in g["options"].as_array().unwrap() {
        let options: Vec<String> = c["options"].as_array().unwrap().iter().map(|o| o.as_str().unwrap().to_string()).collect();
        let got = votes::option_index(&c["raw"], &options).map_or(-1, |i| i as i64);
        same(&json!(got), &c["out"], 0.0, "option", c);
    }
    for c in g["voters"].as_array().unwrap() {
        same(&json!(votes::clean_voter(&c["raw"])), &c["out"], 0.0, "voter", c);
    }
    for c in g["outcomes"].as_array().unwrap() {
        let counts: Vec<i64> = c["counts"].as_array().unwrap().iter().map(|n| n.as_i64().unwrap()).collect();
        let got = match votes::outcome_of(&counts) {
            votes::Outcome::None => json!({"kind": "none"}),
            votes::Outcome::Winner(i) => json!({"kind": "winner", "index": i}),
            votes::Outcome::Tie(v) => json!({"kind": "tie", "indices": v}),
        };
        same(&got, &c["out"], 0.0, "outcome", c);
        same(&json!(votes::percents(&counts)), &c["percents"], 0.0, "percents", c);
    }
    for session in g["sessions"].as_array().unwrap() {
        if session["cap"] == true {
            let setup = votes::clean_setup(&json!({"question": "Huge", "options": ["a", "b"]})).unwrap();
            let mut vote = votes::Vote::new(setup, 1.0, Some(salt_of(&session["salt"])));
            let ways = Ways { again: AgainWay::First, no_id: NoIdWay::Refuse };
            let mut results = vec![];
            for i in 0..5003 {
                let p = vote.prepare(&json!(1), &json!(format!("v{i}")), ways);
                match p {
                    Ok(p) => {
                        results.push(json!("ok"));
                        vote.cast(&p, ways);
                    }
                    Err(t) => results.push(json!(turned_word(t))),
                }
            }
            same(&Value::Array(results[4995..].to_vec()), &session["tail"], 0.0, "cap tail", &session["tail"]);
            same(&vote.view().to_json(), &session["view"], 0.0, "cap view", &session["view"]);
            assert_eq!(vote.held().1.len() as u64, session["heldMarks"].as_u64().unwrap());
            continue;
        }
        let st = &session["setup"];
        let setup = votes::VoteSetup { question: st["question"].as_str().unwrap().into(), options: st["options"].as_array().unwrap().iter().map(|o| o.as_str().unwrap().into()).collect(), seconds: st["seconds"].as_u64().map(|n| n as u32) };
        let mut now = session["now"].as_f64().unwrap();
        let mut vote = votes::Vote::new(setup, now, Some(salt_of(&session["salt"])));
        let mut preps: std::collections::HashMap<u64, Result<votes::Prepared, Turned>> = Default::default();
        for step in session["steps"].as_array().unwrap() {
            let o = &step["op"];
            let result = match o["op"].as_str().unwrap() {
                "prepare" => {
                    let p = vote.prepare(&o["option"], &o["voter"], ways_of(&o["ways"]));
                    let r = match &p {
                        Ok(p) => json!({"option": p.option, "mark": p.mark}),
                        Err(t) => json!(turned_word(*t)),
                    };
                    preps.insert(o["slot"].as_u64().unwrap(), p);
                    r
                }
                "cast" => match preps.get(&o["slot"].as_u64().unwrap()) {
                    Some(Ok(p)) => match vote.cast(p, ways_of(&o["ways"])) {
                        votes::Cast::Counted => json!("counted"),
                        votes::Cast::Changed => json!("changed"),
                        votes::Cast::Turned(t) => json!(turned_word(t)),
                    },
                    _ => json!("skipped"),
                },
                "end" => {
                    now = o["at"].as_f64().unwrap();
                    vote.end(now);
                    Value::Null
                }
                _ => Value::Null,
            };
            same(&result, &step["result"], 0.0, "vote result", o);
            same(&vote.view().to_json(), &step["view"], 0.0, "vote view", o);
            let (salt, marks) = vote.held();
            same(&json!({"salt": salt, "marks": marks}), &step["held"], 0.0, "vote held", o);
        }
    }
}

// ---------------------------------------------------------------- guess

#[test]
fn guesses_match_as_today_s_do() {
    let g = golden("guess");
    assert_eq!(guess::draw_words(), g["words"]["drawWords"].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_string()).collect::<Vec<_>>());
    for c in g["normalise"].as_array().unwrap() {
        same(&json!(guess::normalise(c["raw"].as_str().unwrap())), &c["out"], 0.0, "normalise", c);
    }
    for c in g["match"].as_array().unwrap() {
        let m = guess::match_guess(c["guess"].as_str().unwrap(), c["answer"].as_str().unwrap());
        let mut got = json!({"right": m.right, "alike": m.alike});
        if let Some(h) = m.how {
            got["how"] = json!(h.word());
        }
        same(&got, &c["out"], 1e-12, "match", c);
    }
    for c in g["dist"].as_array().unwrap() {
        let max = c["max"].as_f64().unwrap_or(f64::INFINITY);
        same(&json!(guess::edit_distance(c["a"].as_str().unwrap(), c["b"].as_str().unwrap(), max)), &c["out"], 0.0, "dist", c);
    }
    for c in g["sounds"].as_array().unwrap() {
        same(&json!(guess::sounds(c["raw"].as_str().unwrap())), &c["out"], 0.0, "sounds", c);
    }
    for c in g["slack"].as_array().unwrap() {
        same(&json!(guess::slack(c["n"].as_u64().unwrap() as usize)), &c["out"], 0.0, "slack", c);
    }
    for c in g["warmth"].as_array().unwrap() {
        same(&json!(guess::warmth_of(c["a"].as_f64().unwrap()).word()), &c["out"], 0.0, "warmth", c);
    }
    for c in g["letters"].as_array().unwrap() {
        same(&json!(guess::letter_counts(c["w"].as_str().unwrap())), &c["out"], 0.0, "letters", c);
    }
    for c in g["setups"].as_array().unwrap() {
        let got = match guess::clean_setup(&c["raw"]) {
            Ok(s) => json!({"ok": true, "setup": {"word": s.word, "seconds": s.seconds, "ending": if s.ending == Ending::Timer { "timer" } else { "first" }}}),
            Err(r) => json!({"ok": false, "reason": r}),
        };
        same(&got, &c["out"], 0.0, "round setup", c);
    }
    for c in g["players"].as_array().unwrap() {
        same(&json!(guess::clean_player(&c["raw"])), &c["out"], 0.0, "player", c);
    }
    for c in g["took"].as_array().unwrap() {
        same(&json!(guess::took(c["ms"].as_f64().unwrap())), &c["out"], 0.0, "took", c);
    }
    for c in g["pick"].as_array().unwrap() {
        let not: Vec<String> = c["not"].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_string()).collect();
        same(&json!(guess::pick_word(c["rand"].as_f64().unwrap(), &not)), &c["out"], 0.0, "pick", c);
    }
    for session in g["sessions"].as_array().unwrap() {
        let st = &session["setup"];
        let setup = guess::RoundSetup { word: st["word"].as_str().unwrap().into(), seconds: st["seconds"].as_u64().map(|n| n as u32), ending: if st["ending"] == "timer" { Ending::Timer } else { Ending::First } };
        let mut now = session["now"].as_f64().unwrap();
        let mut round = guess::Round::new(setup, now, Some(salt_of(&session["salt"])));
        let mut preps: std::collections::HashMap<u64, Result<guess::Prepared, guess::Turned>> = Default::default();
        for step in session["steps"].as_array().unwrap() {
            let o = &step["op"];
            let result = match o["op"].as_str().unwrap() {
                "prepare" => {
                    let p = round.prepare(&o["guess"], &o["player"], &o["name"], o["names"].as_bool().unwrap());
                    let r = match &p {
                        Ok(p) => json!({"text": p.text, "mark": p.mark, "right": p.right, "alike": p.alike, "how": p.how.map(|h| h.word()), "name": p.name}),
                        Err(t) => json!(t.word()),
                    };
                    preps.insert(o["slot"].as_u64().unwrap(), p);
                    r
                }
                "cast" => {
                    if let Some(at) = o["at"].as_f64() {
                        now = at;
                    }
                    match preps.get(&o["slot"].as_u64().unwrap()) {
                        Some(Ok(p)) => match round.cast(p, now) {
                            guess::Cast::Right => json!("right"),
                            guess::Cast::Wrong => json!("wrong"),
                            guess::Cast::Turned(t) => json!(t.word()),
                        },
                        _ => json!("skipped"),
                    }
                }
                "hint" => json!(round.hint(o["rand"].as_f64().unwrap())),
                "end" => {
                    now = o["at"].as_f64().unwrap();
                    let why = match o["reason"].as_str().unwrap() {
                        "solved" => Reason::Solved,
                        "timeup" => Reason::Timeup,
                        _ => Reason::Revealed,
                    };
                    round.end(why, now);
                    Value::Null
                }
                "forget" => {
                    now = o["at"].as_f64().unwrap();
                    round.forget(now);
                    Value::Null
                }
                "secret" => json!(round.secret()),
                _ => Value::Null,
            };
            same(&result, &step["result"], 1e-12, "round result", o);
            same(&round.view().to_json(), &step["view"], 1e-12, "round view", o);
            let recent: Vec<Value> = round.recent().iter().map(|r| json!({"text": r.text, "right": r.right})).collect();
            same(&Value::Array(recent), &step["recent"], 0.0, "round recent", o);
            let (salt, marks, word, name, recent) = round.held();
            same(&json!({"salt": salt, "marks": marks, "word": word, "name": name, "recent": recent}), &step["held"], 0.0, "round held", o);
        }
    }
}

// ---------------------------------------------------------------- the jar

#[test]
fn the_jar_holds_what_today_s_does() {
    let g = golden("jar");
    for c in g["prompts"].as_array().unwrap() {
        same(&json!(clean_prompt(&c["raw"]).map(|t| json!({"text": t}))), &c["out"], 0.0, "prompt", c);
    }
    for c in g["pace"].as_array().unwrap() {
        same(&json!(pace_ms(c["a"].as_str())), &c["out"], 0.0, "pace", c);
    }
    for c in g["left"].as_array().unwrap() {
        same(&json!(pace_left(c["now"].as_f64().unwrap(), c["last"].as_f64(), c["wait"].as_f64().unwrap())), &c["out"], 0.0, "left", c);
    }
    for c in g["same"].as_array().unwrap() {
        same(&json!(same_words(c["a"].as_str().unwrap(), c["b"].as_str().unwrap())), &c["out"], 0.0, "same", c);
    }
    for c in g["add"].as_array().unwrap() {
        let held: Vec<&str> = c["held"].as_array().unwrap().iter().map(|h| h.as_str().unwrap()).collect();
        same(&json!(can_add(&held, c["text"].as_str().unwrap(), c["inJar"].as_u64().unwrap() as usize, c["max"].as_u64().unwrap() as usize).word()), &c["out"], 0.0, "add", c);
    }
    for c in g["pick"].as_array().unwrap() {
        same(&json!(pick_slip(c["len"].as_u64().unwrap() as usize, c["rand"].as_f64().unwrap())), &c["out"], 0.0, "pick", c);
    }
    for c in g["pasted"].as_array().unwrap() {
        same(&json!(prompts_from_text(c["raw"].as_str().unwrap())), &c["out"], 0.0, "pasted", c);
    }
    for c in g["stored"].as_array().unwrap() {
        same(&json!(from_stored(&c["raw"], JAR_MAX)), &c["out"], 0.0, "stored", c);
    }
    for c in g["turn"].as_array().unwrap() {
        let says = match c["says"].as_str().unwrap() {
            "full" => AddResult::Full,
            "duplicate" => AddResult::Duplicate,
            _ => AddResult::Added,
        };
        let got = turn_away(says, c["now"].as_f64().unwrap(), c["last"].as_f64(), c["wait"].as_f64().unwrap());
        let got = match got {
            None => Value::Null,
            Some(r) => {
                let mut o = json!({"refused": true, "detail": r.detail, "reason": r.reason.word()});
                if let Some(t) = r.retry_in_ms {
                    o["retryInMs"] = json!(t);
                }
                o
            }
        };
        same(&got, &c["out"], 0.0, "turn", c);
    }
    let mut jar = Jar::new();
    for step in g["steps"].as_array().unwrap() {
        let o = &step["op"];
        let result = match o["op"].as_str().unwrap() {
            "add" => json!(jar.add(o["text"].as_str().unwrap()).word()),
            "would" => json!(jar.would_add(o["text"].as_str().unwrap()).word()),
            "noteFull" => {
                jar.note_full();
                Value::Null
            }
            "pull" => json!(jar.pull_one(o["rand"].as_f64().unwrap()).map(|s| s.text.clone())),
            "pullSlip" => match jar.slips.get(o["index"].as_u64().unwrap() as usize).map(|s| s.id) {
                Some(id) => json!(jar.pull_slip(id).map(|s| s.text.clone())),
                None => json!("no-slip"),
            },
            "putBack" => {
                jar.put_back();
                Value::Null
            }
            "pass" => {
                jar.pass_on();
                Value::Null
            }
            "empty" => json!(jar.empty()),
            other => panic!("{other}"),
        };
        same(&result, &step["result"], 0.0, "jar result", o);
        same(&json!(jar.slips.iter().map(|s| s.text.clone()).collect::<Vec<_>>()), &step["slips"], 0.0, "jar slips", o);
        same(&json!(jar.hand.as_ref().map(|s| s.text.clone())), &step["hand"], 0.0, "jar hand", o);
        same(&json!(jar.said_full), &step["saidFull"], 0.0, "jar saidFull", o);
    }
}

// ---------------------------------------------------------------- dares

#[test]
fn dares_make_what_today_s_do() {
    let g = golden("dares");
    for c in g["lengths"].as_array().unwrap() {
        same(&json!(dare_ms(c["factor"].as_f64().unwrap(), c["length"].as_str())), &c["out"], 0.0, "length", c);
    }
    for c in g["challenges"].as_array().unwrap() {
        let raw = if c["raw"] == "$undefined" { Value::Null } else { c["raw"].clone() };
        let got = match clean_challenge(&raw) {
            Ok(t) => json!({"text": t}),
            Err(()) => Value::Null,
        };
        same(&got, &c["out"], 0.0, "challenge", c);
    }
    for c in g["countdowns"].as_array().unwrap() {
        let raw = if c["raw"] == "$undefined" { Value::Null } else if c["raw"] == "NaN" { json!({"seconds": "NaN"}) } else { c["raw"].clone() };
        let got = match clean_countdown(&raw) {
            Ok((text, seconds)) => json!({"text": text, "seconds": seconds}),
            Err(()) => Value::Null,
        };
        same(&got, &c["out"], 0.0, "countdown", c);
    }
    let list: Vec<&str> = g["challengeList"].as_array().unwrap().iter().map(|w| w.as_str().unwrap()).collect();
    assert_eq!(list, CHALLENGES.to_vec());
    for c in g["seeds"].as_array().unwrap() {
        let mut r = seeded(c["seed"].as_u64().unwrap() as u32);
        let got: Vec<f64> = (0..12).map(|_| r()).collect();
        same(&json!(got), &c["out"], 0.0, "seeded", c);
    }
    let steady = || {
        let n = std::cell::Cell::new(0);
        fl_doc::doc::set_uid_source(Some(Box::new(move |p: &str| {
            n.set(n.get() + 1);
            format!("{p}{}", n.get())
        })));
    };
    for c in g["shapes"].as_array().unwrap() {
        let (w, h, seed) = (c["w"].as_f64().unwrap(), c["h"].as_f64().unwrap(), c["seed"].as_u64().unwrap() as u32);
        steady();
        let mut r = seeded(seed);
        let kind = c["kind"].as_str().unwrap();
        let got = match kind {
            "googly" => googly_shapes(w, h, &mut r),
            "splat" => splat_shapes(w, h, &mut r),
            "drop" => drop_shape(w, h, &mut r, None),
            k => {
                let which = match k.trim_start_matches("drop:") {
                    "star" => DropKind::Star,
                    "heart" => DropKind::Heart,
                    "blob" => DropKind::Blob,
                    _ => DropKind::Triangle,
                };
                drop_shape(w, h, &mut r, Some(which))
            }
        };
        fl_doc::doc::set_uid_source(None);
        same(&Value::Array(got), &c["out"], 1e-9, kind, &json!({"kind": kind, "w": w, "h": h, "seed": seed}));
    }
    let p = &g["paths"];
    same(&ellipse_path(10.0, 20.0, 30.0, 15.0), &p["ellipse"], 1e-12, "ellipse", &Value::Null);
    same(&smooth_closed(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]), &p["smooth"], 1e-12, "smooth", &Value::Null);
    same(&blob_path(50.0, 50.0, 20.0, &mut seeded(3), 8, 0.28), &p["blob"], 1e-9, "blob", &Value::Null);
    same(&star_path(50.0, 50.0, 20.0, 5, 0.45, -std::f64::consts::FRAC_PI_2), &p["star"], 1e-9, "star", &Value::Null);
    same(&heart_path(50.0, 50.0, 20.0), &p["heart"], 1e-9, "heart", &Value::Null);
    same(&triangle_path(50.0, 50.0, 20.0, 1.0), &p["triangle"], 1e-9, "triangle", &Value::Null);
    for c in g["gifts"].as_array().unwrap() {
        let got = gift_problem(&c["doc"]).map(|p| match p {
            GiftRefusal::InsideSymbol => "inside-symbol",
            GiftRefusal::SharedLayers => "shared-layers",
            GiftRefusal::TooMany => "too-many",
        });
        same(&json!(got), &c["problem"], 0.0, "gift problem", c);
    }
    steady();
    let doc = json!({"width": 800, "height": 600, "length": 0, "layers": [{"id": "old"}], "drawings": {}, "editing": []});
    let shapes = googly_shapes(800.0, 600.0, &mut seeded(2));
    let (layer, drawing) = gift_layer(&doc, "Googly eyes", shapes);
    fl_doc::doc::set_uid_source(None);
    let want = &g["gift"]["doc"];
    // Today's recipe edits the document in place; here the layer and the drawing are made, and put in the same places.
    let mut got = doc.clone();
    got["drawings"][drawing["id"].as_str().unwrap()] = drawing.clone();
    got["layers"].as_array_mut().unwrap().push(layer.clone());
    same(&got["layers"], &want["layers"], 1e-9, "gift layers", &Value::Null);
    same(&got["drawings"], &want["drawings"], 1e-9, "gift drawings", &Value::Null);
    assert_eq!(layer["id"], g["gift"]["id"]);
    for c in g["catalogue"].as_array().unwrap() {
        let d = dare_by_id(c["id"].as_str().unwrap()).unwrap_or_else(|| panic!("{}", c["id"]));
        assert_eq!(d.label, c["label"].as_str().unwrap());
        assert_eq!(d.about, c["about"].as_str().unwrap());
        assert_eq!(d.kind, c["kind"].as_str().unwrap());
        assert_eq!(d.cooldown, c["cooldown"].as_f64().unwrap());
        assert_eq!(d.keywords.to_vec(), c["keywords"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect::<Vec<_>>());
        assert_eq!(d.family == Family::Drawing, c["family"] == "drawing");
    }
    let _ = (opt, s);
    // The catalogue's order is today's: the view dares, then the drawing dares with colour roulette last.
    let ids: Vec<&str> = all_dares().iter().map(|d| d.id).collect();
    let want: Vec<&str> = g["catalogue"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(ids, want);
}

#[test]
fn budge_and_jelly_wobble_do_what_today_s_do() {
    let g = golden("dares");
    let b = &g["budge"];
    for c in b["setups"].as_array().unwrap() {
        let s = wobble_setup(c["w"].as_f64().unwrap(), c["h"].as_f64().unwrap(), &mut seeded(c["seed"].as_u64().unwrap() as u32));
        same(&json!({"amp": s.amp, "freq": s.freq, "phaseX": s.phase_x, "phaseY": s.phase_y}), &c["out"], 1e-9, "wobble setup", c);
    }
    let set = |v: &Value| WobbleSetup { amp: v["amp"].as_f64().unwrap(), freq: v["freq"].as_f64().unwrap(), phase_x: v["phaseX"].as_f64().unwrap(), phase_y: v["phaseY"].as_f64().unwrap() };
    let one = set(&b["setup"]);
    for c in b["points"].as_array().unwrap() {
        let (x, y) = wobble_point(c["x"].as_f64().unwrap(), c["y"].as_f64().unwrap(), &one);
        same(&json!({"x": x, "y": y}), &c["out"], 1e-9, "wobble point", c);
    }
    for c in b["wobbled"].as_array().unwrap() {
        let mut shapes = c["shapes"].as_array().unwrap().clone();
        let moved = wobble_shapes(&mut shapes, &wobble_setup(800.0, 600.0, &mut seeded(c["seed"].as_u64().unwrap() as u32)));
        assert_eq!(moved as u64, c["moved"].as_u64().unwrap(), "{c}");
        same(&json!(shapes), &c["out"], 1e-9, "wobbled shapes", c);
    }
    let doc = &b["doc"];
    for c in b["targets"].as_array().unwrap() {
        let layer = c["layer"].as_str();
        let frame = c["frame"].as_f64().unwrap();
        same(&json!(wobble_target(doc, layer, frame).map(|id| json!({"drawingId": id}))), &c["wobble"], 0.0, "wobble target", c);
        same(&json!(nudge_target(doc, layer, frame).map(|t| json!({"layerId": t.layer_id, "celId": t.cel_id}))), &c["nudge"], 0.0, "nudge target", c);
    }
    for c in b["steps"].as_array().unwrap() {
        let (x, y) = nudge_step(c["w"].as_f64().unwrap(), c["h"].as_f64().unwrap(), &mut seeded(c["seed"].as_u64().unwrap() as u32));
        same(&json!({"x": x, "y": y}), &c["out"], 0.0, "nudge step", c);
    }
    for c in b["nudges"].as_array().unwrap() {
        let mut layers = doc["layers"].clone();
        let layer_id = c["layerId"].as_str().unwrap();
        let step = (c["step"]["x"].as_f64().unwrap(), c["step"]["y"].as_f64().unwrap());
        let ok = layers.as_array_mut().unwrap().iter_mut().find(|l| l["id"] == layer_id).is_some_and(|l| apply_nudge(l, c["celId"].as_str().unwrap(), step));
        assert_eq!(ok, c["ok"].as_bool().unwrap(), "{c}");
        same(&layers, &c["layers"], 0.0, "nudged layers", c);
    }
}

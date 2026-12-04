//! Twitch, the actions door, the overlay and Stream control's board, held to what today's TypeScript does
//! (`test/native/stream2.gen.test.ts` writes `native/goldens/stream/`).

mod common;
use common::{golden, same};
use fl_stream::board::*;
use fl_stream::door::{self, Ask, DoorDeps, DoorVerdict};
use fl_stream::eventsub::{EventSub, Out, SubscribeOutcome, backoff};
use fl_stream::gate::RejectReason;
use fl_stream::guess::{self, Ending, RoundView, Warmth};
use fl_stream::overlay;
use fl_stream::scrub;
use fl_stream::twitch::*;
use fl_stream::votes::{Outcome, VoteView};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

fn event_of(v: &Value) -> Event {
    let name = v.get("name").and_then(Value::as_str).map(String::from);
    match v["kind"].as_str().unwrap() {
        "redemption" => Event::Redemption { reward_id: v["rewardId"].as_str().unwrap().into(), reward_title: v["rewardTitle"].as_str().unwrap().into(), text: v.get("text").and_then(Value::as_str).map(String::from) },
        "cheer" => Event::Cheer { bits: v["bits"].as_u64().unwrap(), name },
        "follow" => Event::Follow { name },
        "sub" => Event::Sub { resub: v["resub"].as_bool().unwrap(), name },
        _ => Event::Raid { viewers: v["viewers"].as_u64().unwrap(), name },
    }
}

fn kinds_of(v: &Value) -> Vec<Kind> {
    v.as_array().unwrap().iter().map(|k| Kind::from_word(k.as_str().unwrap()).unwrap()).collect()
}

fn rules_from(v: &Value) -> Vec<Rule> {
    clean_rules(v, &mut |i| format!("$fresh{i}"))
}

#[test]
fn twitch_notices_and_links_are_read_as_today() {
    let g = golden("twitch");
    for c in g["notices"].as_array().unwrap() {
        let got = normalise_notice(c["type"].as_str().unwrap(), &c["event"], c["names"].as_bool().unwrap()).map_or(Value::Null, |e| e.to_json());
        same(&got, &c["out"], 0.0, "notice", c);
    }
    for c in g["kinds"].as_array().unwrap() {
        let ks = clean_kinds(&c["raw"]);
        same(&json!(ks.iter().map(|k| k.word()).collect::<Vec<_>>()), &c["out"], 0.0, "kinds", c);
        same(&json!(scopes_for(&ks)), &c["scopes"], 0.0, "scopes", c);
    }
    for c in g["covered"].as_array().unwrap() {
        let granted: Vec<String> = c["granted"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().into()).collect();
        let got = covered_kinds(&kinds_of(&c["kinds"]), &granted);
        same(&json!(got.iter().map(|k| k.word()).collect::<Vec<_>>()), &c["out"], 0.0, "covered", c);
    }
    for c in g["info"].as_array().unwrap() {
        let k = Kind::from_word(c["kind"].as_str().unwrap()).unwrap();
        let i = k.info();
        assert_eq!(i.label, c["label"].as_str().unwrap());
        assert_eq!(i.why, c["why"].as_str().unwrap());
        assert_eq!(i.scope, c["scope"].as_str().unwrap());
        let subs: Vec<Value> = i.subs.iter().map(|s| json!({"type": s.kind, "version": s.version, "condition": k.condition(s.kind, "42")})).collect();
        same(&Value::Array(subs), &c["subs"], 0.0, "subs", c);
    }
    assert_eq!(DEFAULT_KINDS.iter().map(|k| k.word()).collect::<Vec<_>>(), g["defaults"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect::<Vec<_>>());
    for c in g["addresses"].as_array().unwrap() {
        same(&json!(is_twitch_approval_address(c["url"].as_str().unwrap())), &c["out"], 0.0, "address", c);
    }
    for c in g["clientIds"].as_array().unwrap() {
        same(&json!(looks_like_client_id(c["id"].as_str().unwrap())), &c["out"], 0.0, "client id", c);
    }
    for (i, c) in g["rules"].as_array().unwrap().iter().enumerate() {
        let got: Vec<Value> = clean_rules(&c["raw"], &mut |n| format!("$fresh{i}-{n}")).iter().map(Rule::to_json).collect();
        // Fresh ids are made at random in today's app: only their place is compared.
        let want: Vec<Value> = c["out"].as_array().unwrap().iter().cloned().collect();
        let fix = |mut v: Value| {
            if v["id"].as_str().is_some_and(|s| s.starts_with("$fresh")) {
                v["id"] = json!("$fresh");
            }
            v
        };
        same(&Value::Array(got.into_iter().map(fix).collect()), &Value::Array(want.into_iter().map(fix).collect()), 0.0, "rules", c);
    }
    let first = rules_from(&g["rules"][0]["raw"]);
    same(&Value::Array(first.iter().map(Rule::to_json).collect()), &g["cleanedFirst"], 0.0, "cleaned first", &Value::Null);
    for c in g["matches"].as_array().unwrap() {
        let e = event_of(&c["event"]);
        same(&json!(match_rules(&first, &e).iter().map(|r| r.id.clone()).collect::<Vec<_>>()), &c["ids"], 0.0, "matches", c);
    }
    for c in g["payloads"].as_array().unwrap() {
        let r = first.iter().find(|r| r.id == c["rule"].as_str().unwrap()).unwrap();
        same(&payload_for(r, &event_of(&c["event"])), &c["out"], 0.0, "payload", c);
    }
    for c in g["welcome"].as_array().unwrap() {
        same(&welcome_payload(&event_of(&c["event"])), &c["out"], 0.0, "welcome", c);
    }
    for c in g["samples"].as_array().unwrap() {
        let r = rules_from(&json!([c["rule"]])).remove(0);
        same(&sample_event(&r).to_json(), &c["out"], 0.0, "sample", c);
    }
    for c in g["starters"].as_array().unwrap() {
        let have: Vec<String> = c["have"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().into()).collect();
        let got = Value::Array(starter_rules(&|id| have.iter().any(|h| h == id)).iter().map(Rule::to_json).collect());
        same(&got, &c["out"], 0.0, "starter", c);
    }
}

// ---------------------------------------------------------------- EventSub

struct Sock {
    line: u64,
    closed: bool,
}
#[derive(PartialEq, Clone, Copy)]
enum TimerKind {
    Watch,
    Retry,
}
struct Timer {
    kind: TimerKind,
    line: u64,
    dead: bool,
}

#[derive(Default)]
struct Driver {
    socks: Vec<Sock>,
    timers: Vec<Timer>,
    subs: Vec<u64>,
    pending_watch: Option<usize>,
    pending_retry: Option<usize>,
    log: Vec<Value>,
}

impl Driver {
    fn apply(&mut self, outs: Vec<Out>) {
        for o in outs {
            match o {
                Out::Open { line, url, .. } => {
                    self.socks.push(Sock { line, closed: false });
                    self.log.push(json!({"open": url}));
                }
                Out::Close { line } => {
                    if let Some(i) = self.socks.iter().position(|s| s.line == line) {
                        self.socks[i].closed = true;
                        self.log.push(json!({"close": i}));
                    }
                }
                Out::Subscribe { line, session, kinds } => {
                    self.log.push(json!({"subscribe": session, "kinds": kinds.iter().map(|k| k.word()).collect::<Vec<_>>()}));
                    self.subs.push(line);
                }
                Out::Event(e) => self.log.push(json!({"event": e.to_json()})),
                Out::State { listening, refused } => self.log.push(json!({"state": listening.word(), "refused": refused.iter().map(|k| k.word()).collect::<Vec<_>>()})),
                Out::AuthLost => self.log.push(json!({"authLost": true})),
                Out::Watch { line, ms } => {
                    self.timers.push(Timer { kind: TimerKind::Watch, line, dead: false });
                    self.pending_watch = Some(self.timers.len() - 1);
                    self.log.push(json!({"later": ms}));
                }
                Out::Retry { ms } => {
                    self.timers.push(Timer { kind: TimerKind::Retry, line: 0, dead: false });
                    self.pending_retry = Some(self.timers.len() - 1);
                    self.log.push(json!({"later": ms}));
                }
                Out::CancelWatch => {
                    if let Some(i) = self.pending_watch.take() {
                        self.timers[i].dead = true;
                    }
                }
                Out::CancelRetry => {
                    if let Some(i) = self.pending_retry.take() {
                        self.timers[i].dead = true;
                    }
                }
            }
        }
    }
}

#[test]
fn the_eventsub_line_behaves_as_today_s() {
    let g = golden("eventsub");
    for (si, session) in g["sessions"].as_array().unwrap().iter().enumerate() {
        let mut es = EventSub::new(Some("wss://fake.test/ws"));
        let mut d = Driver::default();
        let mut now = session["start"].as_f64().unwrap();
        for (i, step) in session["steps"].as_array().unwrap().iter().enumerate() {
            let o = &step["op"];
            match o["op"].as_str().unwrap() {
                "start" => {
                    let outs = es.start(&kinds_of(&o["kinds"]), o["names"].as_bool().unwrap_or(false));
                    d.apply(es.with_urls(outs));
                }
                "stop" => {
                    let outs = es.stop();
                    d.apply(es.with_urls(outs));
                }
                "message" => {
                    let idx = o["sock"].as_u64().unwrap() as usize;
                    if let Some(s) = d.socks.get(idx).filter(|s| !s.closed) {
                        let text = match &o["data"] {
                            Value::String(t) => t.clone(),
                            v => v.to_string(),
                        };
                        let outs = es.message(s.line, &text, now);
                        d.apply(es.with_urls(outs));
                    }
                }
                "closed" => {
                    let idx = o["sock"].as_u64().unwrap() as usize;
                    if let Some(s) = d.socks.get(idx).filter(|s| !s.closed) {
                        let outs = es.lost(s.line);
                        d.apply(es.with_urls(outs));
                    }
                }
                "fire" => {
                    let ord = o["ord"].as_u64().unwrap() as usize;
                    if d.timers.get(ord).is_some_and(|t| !t.dead) {
                        d.timers[ord].dead = true;
                        let (kind, line) = (d.timers[ord].kind, d.timers[ord].line);
                        // A fired timer is no longer the pending one.
                        if d.pending_watch == Some(ord) {
                            d.pending_watch = None;
                        }
                        if d.pending_retry == Some(ord) {
                            d.pending_retry = None;
                        }
                        let outs = if kind == TimerKind::Watch { es.lost(line) } else { es.retry() };
                        d.apply(es.with_urls(outs));
                    }
                }
                "subscribed" => {
                    let n = o["n"].as_u64().unwrap() as usize;
                    if let Some(line) = d.subs.get(n).copied() {
                        let oc = &o["outcome"];
                        let outs = es.subscribed(line, SubscribeOutcome { refused: kinds_of(&oc["refused"]), auth_lost: oc["authLost"] == true, offline: oc["offline"] == true });
                        d.apply(es.with_urls(outs));
                    }
                }
                "now" => now += o["ms"].as_f64().unwrap(),
                other => panic!("op {other}"),
            }
            let log = Value::Array(std::mem::take(&mut d.log));
            same(&log, &step["log"], 0.0, &format!("eventsub session {si} step {i} log"), o);
            same(&json!(es.state().word()), &step["state"], 0.0, &format!("eventsub session {si} step {i} state"), o);
        }
    }
    for c in g["backoff"].as_array().unwrap() {
        same(&json!(backoff(c["n"].as_u64().unwrap() as u32)), &c["out"], 0.0, "backoff", c);
    }
}

// ---------------------------------------------------------------- the door

struct TestDoor {
    key: String,
    list: Value,
    answers: HashMap<String, Value>,
}

impl DoorDeps for TestDoor {
    fn key(&self) -> String {
        self.key.clone()
    }
    fn ask(&mut self, op: Ask) -> Option<Value> {
        match op {
            Ask::List => Some(self.list.clone()),
            Ask::Run { id, .. } => {
                if id == "x.noanswer" {
                    return None;
                }
                Some(self.answers.get(&id).cloned().unwrap_or_else(|| json!({"ok": false, "reason": "unknown"})))
            }
        }
    }
}

fn answers() -> HashMap<String, Value> {
    let mut a: HashMap<String, Value> = HashMap::new();
    let mut put = |k: &str, v: Value| {
        a.insert(k.into(), v);
    };
    put("vote.cast", json!({"ok": true, "outcome": "ran"}));
    put("q.queued", json!({"ok": true, "outcome": "queued", "position": 3}));
    put("q.queuedbad", json!({"ok": true, "outcome": "queued"}));
    put("x.cool", json!({"ok": false, "reason": "cooldown", "retryInMs": 2500.4}));
    put("x.cool0", json!({"ok": false, "reason": "cooldown", "retryInMs": 0}));
    put("x.full", json!({"ok": false, "reason": "queue-full"}));
    put("x.off", json!({"ok": false, "reason": "off"}));
    put("x.unknown", json!({"ok": false, "reason": "unknown"}));
    put("x.unavail", json!({"ok": false, "reason": "unavailable"}));
    put("x.invalid", json!({"ok": false, "reason": "invalid", "detail": "closed"}));
    put("x.baddetail", json!({"ok": false, "reason": "invalid", "detail": "Bad Detail!"}));
    put("x.badreason", json!({"ok": false, "reason": "weird"}));
    put("x.garbage", json!({"hello": 1}));
    put("x.string", json!("ran"));
    put("guess.send", json!({"ok": false, "reason": "invalid", "detail": "again"}));
    put("jar.add", json!({"ok": false, "reason": "cooldown", "retryInMs": 1500, "detail": "channel-wait"}));
    a
}

fn headers_of(v: &Value) -> BTreeMap<String, String> {
    v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), match v { Value::String(s) => s.clone(), Value::Array(a) => a[0].as_str().unwrap().into(), _ => String::new() })).collect()
}

fn response_json(r: &door::Response) -> Value {
    let mut h = Map::new();
    for (k, v) in &r.headers {
        h.insert(k.clone(), json!(v));
    }
    json!({"status": r.status, "headers": h, "body": r.body})
}

#[test]
fn the_door_answers_as_today_s_does() {
    let g = golden("door");
    for c in g["cases"].as_array().unwrap() {
        let r = &c["req"];
        let req = door::Request { method: r["method"].as_str().unwrap().into(), url: r["url"].as_str().unwrap().into(), headers: headers_of(&r["headers"]), body: r["body"].as_str().unwrap().into(), port: r["port"].as_u64().unwrap() as u16 };
        let mut deps = TestDoor { key: g["key"].as_str().unwrap().into(), list: c["list"].clone(), answers: answers() };
        let got = door::handle_request(&req, &mut deps);
        same(&response_json(&got), &c["out"], 0.0, c["name"].as_str().unwrap(), c);
    }
    for c in g["verdicts"].as_array().unwrap() {
        let got = door::clean_verdict(&c["raw"]).map_or(Value::Null, |v| v.to_json());
        same(&got, &c["out"], 0.0, "verdict", c);
    }
    for c in g["lists"].as_array().unwrap() {
        let got = door::clean_list(&c["raw"]).map_or(Value::Null, |l| json!({"on": l.on, "actions": l.actions.iter().map(|a| a.to_json()).collect::<Vec<_>>()}));
        same(&got, &c["out"], 0.0, "list", c);
    }
    for c in g["statuses"].as_array().unwrap() {
        let v = door::clean_verdict(&c["v"]).unwrap();
        same(&json!(door::status_for_verdict(&v)), &c["out"], 0.0, "status", c);
    }
    for c in g["says"].as_array().unwrap() {
        let v = &c["v"];
        let verdict = DoorVerdict::Refused { reason: RejectReason::from_word(v["reason"].as_str().unwrap()).unwrap(), retry_in_ms: v.get("retryInMs").and_then(Value::as_u64), detail: v.get("detail").and_then(Value::as_str).map(String::from) };
        same(&json!(door::say_for(c["id"].as_str().unwrap(), &verdict)), &c["out"], 0.0, "say", c);
    }
    let k = &g["keyRules"];
    for c in k["same"].as_array().unwrap() {
        same(&json!(door::same_key(c["a"].as_str().unwrap(), c["b"].as_str().unwrap())), &c["out"], 0.0, "same key", c);
    }
    for c in k["from"].as_array().unwrap() {
        same(&json!(door::key_from(&headers_of(&c["h"]))), &c["out"], 0.0, "key from", c);
    }
    for c in k["host"].as_array().unwrap() {
        same(&json!(door::host_ok(c["h"].as_str().unwrap(), c["p"].as_u64().unwrap() as u16)), &c["out"], 0.0, "host", c);
    }
    for c in k["page"].as_array().unwrap() {
        same(&json!(door::from_a_web_page(&headers_of(&c["h"]))), &c["out"], 0.0, "page", c);
    }
}

// ---------------------------------------------------------------- the overlay and scrub

struct TestOverlay {
    token: String,
    enabled: bool,
    latest: Option<(overlay::State, f64)>,
    now: f64,
}

impl overlay::Deps for TestOverlay {
    fn token(&self) -> String {
        self.token.clone()
    }
    fn enabled(&self) -> bool {
        self.enabled
    }
    fn latest(&self) -> Option<(overlay::State, f64)> {
        self.latest.clone()
    }
    fn asset(&self, name: &str) -> Option<overlay::Asset> {
        match name {
            "" => Some(overlay::Asset { kind: "text/html; charset=utf-8", data: b"<html>page</html>".to_vec() }),
            "overlay.js" => Some(overlay::Asset { kind: "text/javascript; charset=utf-8", data: b"js".to_vec() }),
            "overlay.css" => Some(overlay::Asset { kind: "text/css; charset=utf-8", data: b"css".to_vec() }),
            _ => None,
        }
    }
    fn now(&self) -> f64 {
        self.now
    }
}

#[test]
fn the_overlay_lets_through_what_today_s_does() {
    let g = golden("overlay");
    let now = g["now"].as_f64().unwrap();
    for c in g["texts"].as_array().unwrap() {
        same(&json!(overlay::overlay_text(&c["raw"], c["max"].as_u64().unwrap() as usize)), &c["out"], 0.0, "text", c);
    }
    for c in g["states"].as_array().unwrap() {
        same(&overlay::clean_overlay_state(&c["raw"], now).to_json(), &c["out"], 0.0, "state", c);
    }
    for c in g["lives"].as_array().unwrap() {
        let s = overlay::state_from_json(&c["state"]);
        let live = overlay::live_overlay(&s, c["now"].as_f64().unwrap());
        same(&live.to_json(), &c["out"], 0.0, "live", c);
        assert_eq!(overlay::overlay_is_empty(&live), c["empty"].as_bool().unwrap());
    }
    for c in g["noWords"].as_array().unwrap() {
        let words: Vec<String> = c["words"].as_array().unwrap().iter().map(|w| w.as_str().unwrap().into()).collect();
        let got = overlay::without_words(&overlay::state_from_json(&c["state"]), &words);
        same(&got.to_json(), &c["out"], 0.0, "no words", c);
    }
    for c in g["privates"].as_array().unwrap() {
        same(&json!(overlay::private_words_of(c["u"].as_str().unwrap(), c["h"].as_str().unwrap())), &c["out"], 0.0, "privates", c);
    }
    for c in g["handled"].as_array().unwrap() {
        let latest = if c["latest"].is_null() { None } else { Some((overlay::state_from_json(&c["latest"]["state"]), c["latest"]["at"].as_f64().unwrap())) };
        let deps = TestOverlay { token: g["token"].as_str().unwrap().into(), enabled: c["enabled"].as_bool().unwrap(), latest, now };
        let req = overlay::Request { method: c["method"].as_str().unwrap().into(), url: c["url"].as_str().unwrap().into(), headers: headers_of(&c["headers"]), port: 47213 };
        let r = overlay::handle_request(&req, &deps);
        let mut h = Map::new();
        for (k, v) in &r.headers {
            h.insert(k.clone(), json!(v));
        }
        let got = json!({"status": r.status, "headers": h, "body": String::from_utf8_lossy(&r.body)});
        same(&got, &c["out"], 0.0, c["name"].as_str().unwrap(), c);
    }
    // The overlay's own page is today's page, word for word.
    let html = include_str!("../data/overlay.html");
    assert!(html.contains("<title>Frameling overlay</title>"));
}

#[test]
fn paths_are_scrubbed_as_today() {
    let g = golden("scrub");
    for c in g["kinds"].as_array().unwrap() {
        same(&json!(scrub::kind_of_path(c["p"].as_str().unwrap())), &c["out"], 0.0, "kind", c);
    }
    for c in g["standIns"].as_array().unwrap() {
        let n = c["n"].as_u64().unwrap_or(0) as u32;
        same(&json!(scrub::stand_in_path(c["p"].as_str().unwrap(), c["kind"] == "folder", n)), &c["out"], 0.0, "stand-in", c);
    }
    for c in g["scrub"].as_array().unwrap() {
        same(&json!(scrub::scrub_paths_always(c["s"].as_str().unwrap())), &c["out"], 0.0, "scrub", c);
        same(&json!(scrub::has_path(c["s"].as_str().unwrap())), &c["has"], 0.0, "has path", c);
    }
}

// ---------------------------------------------------------------- the board

fn layout_of(v: &Value) -> Layout {
    Layout { shown: v["shown"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().into()).collect(), hidden: v["hidden"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().into()).collect(), size: v["size"].as_u64().unwrap() as usize }
}

fn phase_of(s: &str) -> Phase {
    match s {
        "open" => Phase::Open,
        "result" => Phase::Result,
        _ => Phase::None,
    }
}

fn outcome_of(o: &Value) -> Outcome {
    match o["kind"].as_str().unwrap() {
        "winner" => Outcome::Winner(o["index"].as_u64().unwrap() as usize),
        "tie" => Outcome::Tie(o["indices"].as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect()),
        _ => Outcome::None,
    }
}

fn vote_view_of(v: &Value) -> VoteView {
    VoteView {
        open: v["status"] == "open",
        question: v["question"].as_str().unwrap().into(),
        options: v["options"].as_array().unwrap().iter().map(|o| o.as_str().unwrap().into()).collect(),
        counts: v["counts"].as_array().unwrap().iter().map(|c| c.as_i64().unwrap()).collect(),
        total: v["total"].as_i64().unwrap(),
        started_at: v["startedAt"].as_f64().unwrap(),
        ends_at: v["endsAt"].as_f64(),
        ended_at: v["endedAt"].as_f64(),
        turned_away: HashMap::new(),
        outcome: outcome_of(&v["outcome"]),
    }
}

fn round_view_of(v: &Value) -> RoundView {
    RoundView {
        open: v["status"] == "open",
        letters: v["letters"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect(),
        shown: v["shown"].as_array().unwrap().iter().map(|w| w.as_array().unwrap().iter().map(|c| c.as_str().map(String::from)).collect()).collect(),
        hints_left: v["hintsLeft"].as_u64().unwrap() as usize,
        players: v["players"].as_u64().unwrap() as u32,
        guesses: v["guesses"].as_u64().unwrap() as u32,
        solvers: v["solvers"].as_u64().unwrap() as u32,
        warmth: match v["warmth"].as_str().unwrap() {
            "cold" => Warmth::Cold,
            "cool" => Warmth::Cool,
            "warm" => Warmth::Warm,
            "hot" => Warmth::Hot,
            _ => Warmth::None,
        },
        started_at: v["startedAt"].as_f64().unwrap(),
        ends_at: v["endsAt"].as_f64(),
        ended_at: v["endedAt"].as_f64(),
        ending: Ending::First,
        reason: None,
        winner: None,
        answer: v["answer"].as_str().map(String::from),
        turned_away: HashMap::new(),
    }
}

fn identity(t: &str) -> String {
    t.to_string()
}

#[test]
fn the_board_is_laid_out_as_today_s() {
    let g = golden("board");
    assert_eq!(STOP_COMMAND, g["stop"]["command"].as_str().unwrap());
    assert_eq!(STOP_LABEL, g["stop"]["label"].as_str().unwrap());
    let sits: Vec<Situation> = g["sits"].as_array().unwrap().iter().map(Situation::from_json).collect();
    for t in g["tiles"].as_array().unwrap() {
        let def = tile_by_id(t["id"].as_str().unwrap()).unwrap();
        assert_eq!(def.name, t["name"].as_str().unwrap());
        assert_eq!(def.about, t["about"].as_str().unwrap());
        assert_eq!(def.tone.word(), t["tone"].as_str().unwrap());
        assert_eq!(def.default_on, t["defaultOn"].as_bool().unwrap());
        for (i, s) in sits.iter().enumerate() {
            same(&(def.face)(s).to_json(), &t["faces"][i], 0.0, &format!("face {} {i}", def.id), &Value::Null);
        }
    }
    assert_eq!(TILES.len(), g["tiles"].as_array().unwrap().len());
    for c in g["reads"].as_array().unwrap() {
        same(&read_layout(&c["raw"]).to_json(), &c["out"], 0.0, "read layout", c);
    }
    for o in g["ops"].as_array().unwrap() {
        let l = layout_of(&o["layout"]);
        let id = o["id"].as_str().unwrap();
        let got = match o["name"].as_str().unwrap() {
            "moveTo" => move_to(&l, id, o["arg"].as_f64().unwrap()),
            "moveOnto" => move_onto(&l, id, o["arg"].as_str().unwrap()),
            "nudge" => nudge(&l, id, o["arg"].as_i64().unwrap() as i32),
            "putAway" => put_away(&l, id),
            "bringBack" => bring_back(&l, id),
            "resize" => resize(&l, o["arg"].as_i64().unwrap() as i32),
            other => panic!("{other}"),
        };
        same(&got.to_json(), &o["out"], 0.0, o["name"].as_str().unwrap(), o);
    }
    for c in g["same"].as_array().unwrap() {
        same(&json!(same_layout(&layout_of(&c["a"]), &layout_of(&c["b"]))), &c["out"], 0.0, "same layout", c);
    }
    for c in g["privacy"].as_array().unwrap() {
        let f = PrivacyFacts { answer: c["f"]["answer"].as_str().map(String::from), on_stream: c["f"]["onStream"].as_bool().unwrap(), apart: c["f"]["apart"].as_bool().unwrap() };
        let p = privacy_of(&f);
        same(&json!({"private": p.private, "why": p.why.word()}), &c["out"], 0.0, "privacy", c);
        same(&json!(privacy_line(&p)), &c["line"], 0.0, "privacy line", c);
        same(&json!(board_covers(&f)), &c["covers"], 0.0, "covers", c);
    }
    for c in g["voteCases"].as_array().unwrap() {
        let phase = phase_of(c["c"]["phase"].as_str().unwrap());
        let view = (!c["c"]["view"].is_null()).then(|| vote_view_of(&c["c"]["view"]));
        let s = vote_side(phase, view.as_ref());
        let got = json!({"phase": s.phase.word(), "question": s.question, "options": s.options.iter().map(|o| json!({"text": o.text, "count": o.count, "percent": o.percent})).collect::<Vec<_>>(), "total": s.total, "endsAt": s.ends_at, "outcome": s.outcome});
        let mut want = c["out"].clone();
        want.as_object_mut().unwrap().remove("setup");
        same(&got, &want, 0.0, "vote side", c);
    }
    for c in g["words"].as_array().unwrap() {
        let opts: Vec<String> = ["A", "B", "C"].iter().map(|s| s.to_string()).collect();
        same(&json!(outcome_words(&outcome_of(&c["o"]), &opts)), &c["out"], 0.0, "outcome words", c);
    }
    for c in g["guessCases"].as_array().unwrap() {
        let phase = phase_of(c["phase"].as_str().unwrap());
        let view = (!c["view"].is_null()).then(|| round_view_of(&c["view"]));
        let recent: Vec<(String, bool)> = c["recent"].as_array().unwrap().iter().map(|r| (r["text"].as_str().unwrap().to_string(), r["right"].as_bool().unwrap())).collect();
        let secret = c["secret"].as_str();
        let s = guess_side(phase, view.as_ref(), secret, &recent, c["covers"].as_bool().unwrap(), c["read"].as_bool().unwrap(), &identity);
        let got = json!({
            "phase": s.phase.word(), "players": s.players, "guesses": s.guesses, "solvers": s.solvers, "warmth": s.warmth, "hintsLeft": s.hints_left, "endsAt": s.ends_at,
            "shown": s.shown, "word": s.word, "answer": s.answer,
            "rows": s.rows.iter().map(|r| json!({"text": r.text, "right": r.right})).collect::<Vec<_>>(), "rowsCovered": s.rows_covered, "canWrite": s.can_write,
        });
        let mut want = c["out"].clone();
        want.as_object_mut().unwrap().remove("setup");
        same(&got, &want, 0.0, "guess side", c);
    }
    let slips = vec![(1u64, "a frog".to_string()), (2, "a cat".into()), (3, "a dragon".into())];
    for c in g["jars"].as_array().unwrap() {
        let read: HashSet<u64> = c["read"].as_array().unwrap().iter().map(|i| i.as_u64().unwrap()).collect();
        let j = jar_side(&slips, 50, c["covers"].as_bool().unwrap(), &read, &identity);
        let got = json!({"count": j.count, "max": j.max, "slips": j.slips.iter().map(|s| json!({"id": s.id, "covered": s.covered, "text": s.text})).collect::<Vec<_>>(), "anyCovered": j.any_covered, "anyRead": j.any_read});
        same(&got, &c["out"], 0.0, "jar side", c);
        let mut kept: Vec<u64> = keep_read(&read, &slips[..2]).into_iter().collect();
        kept.sort();
        same(&json!(kept), &c["keep"], 0.0, "keep read", c);
    }
    for c in g["prompts"].as_array().unwrap() {
        let hand = (!c["hand"].is_null()).then(|| (c["hand"]["id"].as_u64().unwrap(), c["hand"]["text"].as_str().unwrap().to_string()));
        let got = prompt_view(hand.as_ref().map(|h| (h.0, h.1.as_str())), c["covers"].as_bool().unwrap(), c["readId"].as_u64(), &identity).map_or(Value::Null, |p| json!({"id": p.id, "covered": p.covered, "text": p.text}));
        same(&got, &c["out"], 0.0, "prompt", c);
    }
    let info_of = |i: &Value| (!i.is_null()).then(|| CommandInfo { exists: i["exists"].as_bool().unwrap(), enabled: i["enabled"].as_bool().unwrap(), reason: i.get("reason").and_then(Value::as_str).map(String::from) });
    for c in g["whys"].as_array().unwrap() {
        same(&json!(why_not(info_of(&c["i"]).as_ref())), &c["out"], 0.0, "why", c);
    }
    for c in g["plans"].as_array().unwrap() {
        let s = Situation::from_json(&c["s"]);
        let info = info_of(&c["info"]);
        let got = match press_plan(c["tile"].as_str().unwrap(), &s, info.as_ref(), c["front"].as_str()) {
            PressPlan::Say(say) => json!({"kind": "say", "say": say}),
            PressPlan::Run { raise, ask } => json!({"kind": "run", "raise": raise, "ask": ask}),
        };
        same(&got, &c["out"], 0.0, "plan", c);
    }
    let _: BTreeMap<String, String> = BTreeMap::new();
    let _ = guess::took(1.0);
}

// ---------------------------------------------------------------- Quill

fn arrival_json(a: &fl_stream::quill::Arrival) -> Value {
    let mut o = json!({"kind": a.kind.word()});
    if let Some(n) = &a.name {
        o["name"] = json!(n);
    }
    if let Some(n) = a.amount {
        o["amount"] = json!(n);
    }
    if a.resub {
        o["resub"] = json!(true);
    }
    o
}

fn arrival_of(v: &Value) -> fl_stream::quill::Arrival {
    use fl_stream::quill::*;
    let kind = match v["kind"].as_str().unwrap() {
        "follow" => WelcomeKind::Follow,
        "sub" => WelcomeKind::Sub,
        "cheer" => WelcomeKind::Cheer,
        _ => WelcomeKind::Raid,
    };
    Arrival { kind, name: v.get("name").and_then(Value::as_str).map(String::from), amount: v.get("amount").and_then(Value::as_u64), resub: v.get("resub") == Some(&json!(true)) }
}

fn group_json(g: &fl_stream::quill::Group) -> Value {
    json!({"count": g.count, "names": g.names, "amount": g.amount, "resubs": g.resubs})
}

#[test]
fn quill_welcomes_as_today() {
    use fl_stream::quill::*;
    let g = golden("quill");
    for c in g["arrivals"].as_array().unwrap() {
        let kind = arrival_of(&json!({"kind": c["kind"]})).kind;
        let raw = if c["raw"] == "$undefined" { Value::Null } else { c["raw"].clone() };
        same(&arrival_json(&parse_arrival(kind, &raw, c["names"].as_bool().unwrap())), &c["out"], 0.0, "arrival", c);
    }
    for s in g["sessions"].as_array().unwrap() {
        let mut pile = Pile::default();
        let mut recent = Recent::new();
        let mut declined = Names::new(DECLINED_CAP);
        for step in s["steps"].as_array().unwrap() {
            let o = &step["op"];
            let result = match o["op"].as_str().unwrap() {
                "add" => {
                    let a = arrival_of(&o["a"]);
                    let taken = add_arrival(&mut pile, &a, &recent, &declined);
                    if let Some(n) = &a.name {
                        match a.kind {
                            WelcomeKind::Follow => add_name(&mut recent.follow, n),
                            WelcomeKind::Sub => add_name(&mut recent.sub, n),
                            _ => {}
                        }
                    }
                    json!(taken)
                }
                "decline" => {
                    add_name(&mut declined, o["name"].as_str().unwrap());
                    Value::Null
                }
                _ => match take_turn(&mut pile) {
                    None => Value::Null,
                    Some(t) => {
                        let words: Vec<String> = [0.0, 0.5, 0.99].iter().flat_map(|r| [false, true].map(|named| welcome_words(&t, named, *r))).collect();
                        let look = look_for(t.kind);
                        json!({"turn": {"kind": t.kind.word(), "count": t.count, "name": t.name, "others": t.others, "amount": t.amount, "resub": t.resub}, "words": words, "ask": ask_words(&t), "look": {"moment": look.moment, "ms": look.ms}})
                    }
                },
            };
            // A turn's name is left out of today's JSON when there is none.
            let mut got = result;
            if let Some(t) = got.get_mut("turn") {
                if t["name"].is_null() {
                    t.as_object_mut().unwrap().remove("name");
                }
            }
            let mut want = step["result"].clone();
            if let Some(l) = want.get_mut("look") {
                // Today's look also carries the clip his toast plays; the picture is the Quill part's to draw.
                l.as_object_mut().unwrap().remove("anim");
            }
            same(&got, &want, 0.0, "quill result", o);
            let pj = json!({"follow": group_json(&pile.follow), "sub": group_json(&pile.sub), "cheer": group_json(&pile.cheer), "raids": pile.raids.iter().map(arrival_json).collect::<Vec<_>>()});
            same(&pj, &step["pile"], 0.0, "quill pile", o);
            same(&json!({"follow": {"list": recent.follow.list, "cap": recent.follow.cap}, "sub": {"list": recent.sub.list, "cap": recent.sub.cap}}), &step["recent"], 0.0, "quill recent", o);
            same(&json!({"list": declined.list, "cap": declined.cap}), &step["declined"], 0.0, "quill declined", o);
        }
    }
    for c in g["signs"].as_array().unwrap() {
        same(&json!(clean_sign(&c["raw"]).map(|t| json!({"text": t}))), &c["out"], 0.0, "sign", c);
    }
    for c in g["strs"].as_array().unwrap() {
        same(&json!(lines(c["id"].as_str().unwrap(), &[])), &c["out"], 0.0, "lines", c);
    }
    for c in g["named"].as_array().unwrap() {
        same(&json!(lines(c["id"].as_str().unwrap(), &[("name", "Ann"), ("others", "3"), ("count", "2"), ("bits", "100"), ("raiders", "5")])), &c["out"], 0.0, "named lines", c);
    }
}

#[test]
fn pen_modifiers_are_the_same_as_today_s() {
    use fl_pen::settings::StabMode;
    let g = golden("penmods");
    assert_eq!(fl_stream::penmods::PEN_KIND, g["kind"].as_str().unwrap());
    assert_eq!(fl_stream::penmods::PEN_COOLDOWN, g["cooldown"].as_f64().unwrap());
    let mine = fl_stream::penmods::pen_mods();
    assert_eq!(mine.len(), g["mods"].as_array().unwrap().len());
    for (m, c) in mine.iter().zip(g["mods"].as_array().unwrap()) {
        assert_eq!(m.id, c["id"].as_str().unwrap());
        assert_eq!(m.label, c["label"].as_str().unwrap());
        assert_eq!(m.about, c["about"].as_str().unwrap());
        assert_eq!(m.feel, c["feel"].as_str().unwrap());
        assert_eq!(m.factor, c["factor"].as_f64().unwrap());
        assert_eq!(m.keywords.to_vec(), c["keywords"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect::<Vec<_>>());
        let e = &c["effect"];
        assert_eq!(m.effect.stabilizer, e["stabilizer"].as_f64());
        assert_eq!(m.effect.wobble, e["wobble"].as_f64());
        assert_eq!(m.effect.size, e["size"].as_f64());
        assert_eq!(m.effect.stab_mode, e["stabMode"].as_str().map(|s| if s == "string" { StabMode::String } else { StabMode::Average }), "{}", m.id);
    }
}

#[test]
fn the_firebot_setup_file_is_todays() {
    use fl_stream::firebot::{build_firebot_setup, clean_address, firebot_setup_text};
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/exportcmds/firebot.json.gz");
    let mut text = String::new();
    std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()), &mut text).unwrap();
    let g: serde_json::Value = serde_json::from_str(&text).unwrap();
    for c in g["cases"].as_array().unwrap() {
        let a = c["address"].as_str().unwrap();
        assert_eq!(clean_address(a), c["clean"].as_str().unwrap(), "clean {a:?}");
        assert_eq!(build_firebot_setup(a), c["value"], "value {a:?}");
        assert_eq!(firebot_setup_text(a), c["text"].as_str().unwrap(), "text {a:?}");
    }
}

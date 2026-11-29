//! The choices held to today's: `native/goldens/registry/choices.json.gz` (written by `test/native/registry.gen.test.ts`) holds
//! scripts of calls and answers, with after every step what the asker was shown, what the teller and the weary notice were told,
//! what the change listeners heard, what was saved and what every function received. Each is replayed here and must match.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;

use fl_doc::choices::*;
use fl_doc::owners::Owners;
use serde_json::{Value, json};

fn goldens() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/registry")
}

fn read_gz(name: &str) -> Value {
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(goldens().join(name)).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

type Events = Rc<RefCell<Vec<Value>>>;

struct Run {
    choices: Choices,
    owners: Owners,
    events: Events,
    asks: Rc<RefCell<Vec<Option<Reply>>>>,
    tells: Rc<RefCell<Vec<Rc<dyn Fn(&str)>>>>,
    listeners: HashMap<String, ListenerId>,
    fired: Rc<RefCell<Vec<String>>>,
}

fn val(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

impl Run {
    fn ev(&self, e: Value) {
        self.events.borrow_mut().push(e);
    }

    fn ask_index(&self, k: &Value) -> i64 {
        if let Some(n) = k.as_i64() {
            return n;
        }
        let open: Vec<usize> = self.asks.borrow().iter().enumerate().filter(|(_, a)| a.is_some()).map(|(i, _)| i).collect();
        let pick = if k == "first" { open.first() } else { open.last() };
        pick.map_or(-1, |i| *i as i64)
    }

    fn step(&mut self, n: usize, st: &Value) {
        let events = self.events.clone();
        let id = st["id"].as_str().unwrap_or("").to_string();
        match st["op"].as_str().unwrap() {
            "asker" => {
                let asker: Option<Asker> = if st["on"] == json!(true) {
                    let (events, asks) = (self.events.clone(), self.asks.clone());
                    Some(Rc::new(move |d: &ChoiceDef, reply: Reply| {
                        let options: Vec<Value> = d.options.iter().map(|o| json!([o.value, o.once == Some(true)])).collect();
                        events.borrow_mut().push(json!(["ask", asks.borrow().len(), d.id, d.highlight, options]));
                        asks.borrow_mut().push(Some(reply));
                    }))
                } else {
                    None
                };
                self.choices.set_asker(asker);
            }
            "teller" => {
                let teller: Option<GentleTeller> = if st["on"] == json!(true) {
                    let (events, tells) = (self.events.clone(), self.tells.clone());
                    Some(Rc::new(move |d: &ChoiceDef, value: &str, run: Rc<dyn Fn(&str)>, undo: Option<Rc<dyn Fn()>>, not_remembered: bool| {
                        events.borrow_mut().push(json!(["tell", tells.borrow().len(), d.id, value, undo.is_some(), not_remembered]));
                        tells.borrow_mut().push(run);
                    }))
                } else {
                    None
                };
                self.choices.set_gentle_teller(teller);
            }
            "notice" => {
                let notice: Option<WearyNotice> = if st["on"] == json!(true) {
                    Some(Rc::new(move |d: &ChoiceDef, v: &str| events.borrow_mut().push(json!(["notice", d.id, v]))))
                } else {
                    None
                };
                self.choices.set_weary_notice(notice);
            }
            "deferral" => {
                let ids = st["ids"].clone();
                let deferral: Option<Deferral> = if ids.is_null() {
                    None
                } else {
                    Some(Rc::new(move |id: &str| {
                        events.borrow_mut().push(json!(["defer", id]));
                        ids == "*" || ids.as_array().is_some_and(|a| a.iter().any(|x| x == id))
                    }))
                };
                self.choices.set_choice_deferral(deferral);
            }
            "register" => {
                let d = ChoiceDef::from_json(&st["def"]).expect("a choice reads");
                match st["owner"].as_str() {
                    Some(o) => self.owners.with_owner(o, || self.choices.register_choice(d)),
                    None => self.choices.register_choice(d),
                }
            }
            "removeOwned" => {
                let removed = self.owners.remove_owned(st["owner"].as_str().unwrap());
                self.ev(json!(["removed", st["owner"], removed]));
            }
            "with" => {
                let mut opts = AskOpts::default();
                opts.matters = st.get("matters").and_then(Value::as_bool);
                opts.gently = match st.get("gently") {
                    Some(Value::Bool(true)) => Some(Gently::Yes),
                    Some(Value::Object(o)) if o.get("undo") == Some(&json!(true)) => {
                        let events = self.events.clone();
                        Some(Gently::Undo(Some(Rc::new(move || events.borrow_mut().push(json!(["undo", n]))))))
                    }
                    Some(Value::Object(_)) => Some(Gently::Undo(None)),
                    _ => None,
                };
                let events = self.events.clone();
                if let Err(m) = self.choices.with_choice(&id, move |v| events.borrow_mut().push(json!(["fn", n, v])), &opts) {
                    self.ev(json!(["threw", n, m]));
                }
            }
            "choose" => {
                let events = self.events.clone();
                if let Err(m) = self.choices.choose(&id, move |v| events.borrow_mut().push(json!(["choose", n, v]))) {
                    self.ev(json!(["threw", n, m]));
                }
            }
            "askAgain" => {
                let only = st.get("without").and_then(Value::as_array).map(|a| AskOnly { without: a.iter().filter_map(val).collect() });
                let start = st.get("startOn").and_then(Value::as_str);
                self.choices.ask_again(&id, start, only.as_ref(), move |r| events.borrow_mut().push(json!(["again", n, r.map(|a| json!([a.value, a.remember]))])));
            }
            "answer" => {
                let k = self.ask_index(&st["ask"]);
                let reply = if k >= 0 { self.asks.borrow_mut().get_mut(k as usize).and_then(Option::take) } else { None };
                match reply {
                    None => self.ev(json!(["noask", st["ask"]])),
                    Some(reply) => reply(val(&st["value"]).map(|value| Answer { value, remember: st["remember"] == json!(true) })),
                }
            }
            "tellerRun" => {
                let run = self.tells.borrow().get(st["call"].as_u64().unwrap() as usize).cloned();
                if let Some(run) = run {
                    run(st["value"].as_str().unwrap());
                }
            }
            "set" => self.choices.set_choice(&id, st["value"].as_str()),
            "migrate" => {
                let how = st["pick"].as_str().unwrap().to_string();
                let olds: Vec<String> = st["olds"].as_array().unwrap().iter().filter_map(val).collect();
                let olds: Vec<&str> = olds.iter().map(String::as_str).collect();
                self.choices.migrate_choices(&id, &olds, |a| {
                    events.borrow_mut().push(json!(["pick", n, a]));
                    let defined = a.iter().flatten();
                    match how.as_str() {
                        "first" => a.iter().flatten().next().cloned(),
                        "last" => a.iter().flatten().last().cloned(),
                        "none" => None,
                        "join" => Some(defined.cloned().collect::<Vec<_>>().join("+")),
                        _ => Some("a".to_string()),
                    }
                });
            }
            "reset" => self.choices.reset_choices(),
            "usual" => {
                let ids = self.choices.set_usual_answers();
                self.ev(json!(["usual", ids]));
            }
            "usualIds" => self.ev(json!(["usualIds", self.choices.usual_answer_ids()])),
            "forget" => self.choices.forget_answers(&st["ids"].as_array().unwrap().iter().filter_map(val).collect::<Vec<_>>()),
            "askMeAgain" => self.choices.ask_me_again(&id),
            "canAsk" => self.ev(json!(["canAsk", id, self.choices.can_ask(&id)])),
            "listen" => {
                let name = st["name"].as_str().unwrap().to_string();
                let reacts: Vec<Value> = st.get("reacts").and_then(Value::as_array).cloned().unwrap_or_default();
                let (choices, fired, name2) = (self.choices.clone(), self.fired.clone(), name.clone());
                let l = self.choices.on_choice_change(move |id, value| {
                    events.borrow_mut().push(json!(["change", name2, id, value]));
                    for (j, r) in reacts.iter().enumerate() {
                        let key = format!("{name2}:{j}");
                        let wants = r.get("value").is_none_or(|w| *w == json!(value));
                        if fired.borrow().contains(&key) || r["id"] != id || !wants {
                            continue;
                        }
                        fired.borrow_mut().push(key);
                        choices.set_choice(r["set"].as_str().unwrap(), r["to"].as_str());
                    }
                });
                self.listeners.insert(name, l);
            }
            "unlisten" => {
                if let Some(l) = self.listeners.get(st["name"].as_str().unwrap()) {
                    self.choices.unsubscribe(*l);
                }
            }
            "nothing" => {}
            other => panic!("unknown op {other}"),
        }
    }

    fn state(&self, watch: &[String]) -> Value {
        let mut ids: Vec<String> = self.choices.all_choices().iter().map(|d| d.id.clone()).collect();
        for w in watch {
            if !ids.contains(w) {
                ids.push(w.clone());
            }
        }
        Value::Array(ids.iter().map(|id| json!([id, self.choices.remembered_choice(id), self.choices.current_choice(id)])).collect())
    }
}

fn run_script(script: &Value) {
    let name = script["name"].as_str().unwrap();
    let owners = Owners::new();
    let choices = Choices::new(owners.clone(), script["saved"].as_str());
    let events: Events = Rc::new(RefCell::new(Vec::new()));
    let e = events.clone();
    choices.set_save_hook(Some(Rc::new(move |json: &str| e.borrow_mut().push(json!(["save", json])))));
    for d in script["defs"].as_array().unwrap() {
        choices.register_choice(ChoiceDef::from_json(d).expect("a choice reads"));
    }
    let watch: Vec<String> = script.get("watch").and_then(Value::as_array).map(|a| a.iter().filter_map(val).collect()).unwrap_or_default();
    let mut run = Run { choices, owners, events: events.clone(), asks: Default::default(), tells: Default::default(), listeners: HashMap::new(), fired: Default::default() };
    for (n, (st, want)) in script["steps"].as_array().unwrap().iter().zip(script["log"].as_array().unwrap()).enumerate() {
        events.borrow_mut().clear();
        run.fired.borrow_mut().clear();
        run.step(n, st);
        let got = json!({ "events": *events.borrow(), "state": run.state(&watch) });
        assert_eq!(&got, want, "{name}, step {n}: {st}");
    }
}

#[test]
fn choice_scripts_match_todays() {
    let scripts = read_gz("choices.json.gz");
    let scripts = scripts.as_array().unwrap();
    assert!(scripts.len() >= 100, "{} scripts", scripts.len());
    let mut steps = 0;
    for s in scripts {
        run_script(s);
        steps += s["steps"].as_array().unwrap().len();
    }
    assert!(steps > 1500, "{steps} steps");
}

#[test]
fn the_pure_parts_match_todays() {
    let g: Value = serde_json::from_str(&std::fs::read_to_string(goldens().join("choices-pure.json")).unwrap()).unwrap();
    assert_eq!(g["wearyAfter"], json!(WEARY_AFTER));
    for p in g["plans"].as_array().unwrap() {
        let f = &p["facts"];
        let b = |k: &str| f[k] == json!(true);
        let facts = AskFacts { remembered: b("remembered"), can_ask: b("canAsk"), silent: b("silent"), matters: b("matters"), gently: b("gently"), must_ask: b("mustAsk"), can_tell: b("canTell"), weary: b("weary") };
        let plan = match plan_ask(&facts) {
            AskPlan::Remembered => "remembered",
            AskPlan::Usual => "usual",
            AskPlan::Weary => "weary",
            AskPlan::Toast => "toast",
            AskPlan::Sheet => "sheet",
        };
        assert_eq!(p["plan"], json!(plan), "{f}");
    }
    let defs = |i: u64| -> Option<ChoiceDef> {
        let mut d = ChoiceDef::new("d", "t", "q", vec![], "a", "c");
        match i {
            0 => return None,
            1 => {}
            2 => d.must_ask = Some(true),
            3 => d.silent = Some(true),
            4 => {
                d.must_ask = Some(true);
                d.silent = Some(true);
            }
            _ => {
                d.must_ask = Some(false);
                d.silent = Some(false);
            }
        }
        Some(d)
    };
    for w in g["weary"].as_array().unwrap() {
        let d = defs(w["def"].as_u64().unwrap());
        assert_eq!(w["weary"], json!(is_weary(w["closed"].as_u64().unwrap() as u32, d.as_ref())), "{w}");
    }
    for a in g["answers"].as_array().unwrap() {
        let mut d = ChoiceDef::new("d", "t", "q", vec![], a["def"]["default"].as_str().unwrap_or(""), "c");
        d.dismiss = a["def"]["dismiss"].as_str().map(str::to_string);
        // The generator's `{}` has neither field: TypeScript gives undefined there, which the Rust side cannot hold.
        if a["def"].get("default").is_some() {
            assert_eq!(a["answer"], json!(weary_answer(&d)), "{a}");
        }
    }
}

#[test]
fn a_closure_can_call_straight_back_in() {
    // A function run by `with_choice` that changes another choice, and a second asker answer arriving inside the first.
    let owners = Owners::new();
    let c = Choices::new(owners, None);
    c.register_choice(ChoiceDef::new("x", "t", "q", vec![ChoiceOption::new("a", "A")], "a", "c"));
    c.register_choice(ChoiceDef::new("y", "t", "q", vec![ChoiceOption::new("a", "A")], "a", "c"));
    let asked: Rc<RefCell<Vec<Reply>>> = Default::default();
    let a = asked.clone();
    c.set_asker(Some(Rc::new(move |_, r| a.borrow_mut().push(r))));
    let seen: Rc<RefCell<Vec<String>>> = Default::default();
    let (c2, s) = (c.clone(), seen.clone());
    c.with_choice("x", move |v| {
        s.borrow_mut().push(format!("x={v}"));
        c2.set_choice("y", Some("z"));
    }, &AskOpts::default()).unwrap();
    let reply = asked.borrow_mut().pop().unwrap();
    reply(Some(Answer { value: "a".into(), remember: true }));
    assert_eq!(*seen.borrow(), vec!["x=a"]);
    assert_eq!(c.to_json(), r#"{"x":"a","y":"z"}"#);
}

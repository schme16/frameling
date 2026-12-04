//! The registries and owners held to today's: `native/goldens/registry` (written by `test/native/registry.gen.test.ts`)
//! holds everything the whole app registers, and scripts of registrations and owner removals, with the four lists after each
//! step. Order, replacing in place, the order sort, the railless filter and owner undo must all come out the same.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;

use fl_doc::choices::{ChoiceDef, Choices};
use fl_doc::owners::Owners;
use fl_doc::registry::{Command, HelpTopic, PanelDef, Registry, Tool};
use serde_json::{Value, json};

fn goldens() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/registry")
}

fn data() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

/// The catalogue as the app embeds it: `native/data/registry/<kind>.json`, one object.
fn catalogue() -> Value {
    let mut cat = serde_json::Map::new();
    for k in ["commands", "help", "panels", "tools", "choices"] {
        let text = std::fs::read_to_string(data().join(format!("registry/{k}.json"))).unwrap();
        cat.insert(k.into(), serde_json::from_str(&text).unwrap());
    }
    Value::Object(cat)
}

/// The help words, one `native/data/help/<id>.md` a topic.
fn help_bodies() -> HashMap<String, String> {
    std::fs::read_dir(data().join("help"))
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
        .collect()
}

fn read(name: &str) -> Value {
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(goldens().join(name)).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn items<'a>(cat: &'a Value, k: &str) -> &'a Vec<Value> {
    cat[k].as_array().unwrap_or_else(|| panic!("{k} is a list"))
}

#[test]
fn the_whole_apps_registrations_round_trip_in_order() {
    let cat = catalogue();
    let reg = Registry::new(Owners::new());
    let commands = items(&cat, "commands");
    let help = items(&cat, "help");
    let panels = items(&cat, "panels");
    let tools = items(&cat, "tools");
    let defs = items(&cat, "choices");
    assert!(commands.len() > 500 && help.len() > 100 && panels.len() > 10 && tools.len() > 20 && defs.len() > 50, "the catalogue is the whole app");

    for v in commands {
        reg.register_command(Command::from_json(v).unwrap_or_else(|| panic!("a command reads: {v}")));
    }
    for v in help {
        reg.register_help(HelpTopic::from_json(v).unwrap_or_else(|| panic!("a topic reads: {v}")));
    }
    for v in panels {
        reg.register_panel(PanelDef::from_json(v).unwrap_or_else(|| panic!("a panel reads: {v}")));
    }
    for v in tools {
        reg.register_tool(Tool::from_json(v).unwrap_or_else(|| panic!("a tool reads: {v}")));
    }
    let choices = Choices::new(Owners::new(), None);
    for v in defs {
        choices.register_choice(ChoiceDef::from_json(v).unwrap_or_else(|| panic!("a choice reads: {v}")));
    }

    let got: Vec<Value> = reg.all_commands().iter().map(|c| c.to_json()).collect();
    assert_eq!(&got, commands, "commands");
    let got: Vec<Value> = reg.all_help().iter().map(|c| c.to_json()).collect();
    assert_eq!(&got, help, "help");
    let got: Vec<Value> = reg.all_panels().iter().map(|c| c.to_json()).collect();
    assert_eq!(&got, panels, "panels");
    let got: Vec<Value> = reg.all_tools().iter().map(|c| c.to_json()).collect();
    assert_eq!(&got, tools, "tools");
    let got: Vec<Value> = choices.all_choices().iter().map(|c| c.to_json()).collect();
    assert_eq!(&got, defs, "choices");

    // Every one can be found by id, and a command with a closure still says so.
    for v in commands {
        let c = reg.get_command(v["id"].as_str().unwrap()).unwrap();
        assert_eq!(c.enabled.is_some(), v["hasEnabled"] == json!(true));
    }
    assert!(commands.iter().any(|c| c["hasEnabled"] == json!(true)) && commands.iter().any(|c| c["hasReason"] == json!(true)) && commands.iter().any(|c| c["hasChecked"] == json!(true)));
    assert!(reg.get_panel("nope").is_none() && reg.get_tool("nope").is_none() && reg.get_help("nope").is_none() && choices.get_choice_def("nope").is_none());
}

#[test]
fn the_help_words_come_in_once() {
    let cat = catalogue();
    let bodies: HashMap<String, String> = help_bodies();
    let reg = Registry::new(Owners::new());
    for v in items(&cat, "help") {
        reg.register_help(HelpTopic::from_json(v).unwrap());
    }
    let heard = Rc::new(RefCell::new(0));
    let h = heard.clone();
    let stopped = Rc::new(RefCell::new(0));
    let s = stopped.clone();
    let listener = reg.on_help_bodies(move || *h.borrow_mut() += 1);
    let gone = reg.on_help_bodies(move || *s.borrow_mut() += 1);
    reg.off_help_bodies(gone);
    assert!(!reg.help_bodies_loaded());
    let own = reg.all_help().into_iter().find(|t| t.body.is_some());
    let bare = reg.all_help().into_iter().find(|t| t.body.is_none()).expect("built-in topics carry no words");
    assert_eq!(reg.help_body(&bare), "");
    assert!(reg.set_help_bodies(bodies.clone()));
    assert!(reg.help_bodies_loaded());
    assert!(!reg.set_help_bodies(HashMap::new()), "the second set does nothing");
    assert_eq!((*heard.borrow(), *stopped.borrow()), (1, 0));
    reg.off_help_bodies(listener);
    for t in reg.all_help() {
        assert_eq!(reg.help_body(&t), bodies[&t.id], "the words of {}", t.id);
    }
    if let Some(t) = own {
        assert_eq!(reg.help_body(&t), t.body.clone().unwrap());
    }
}

// ---------------------------------------------------------------- scripts

struct Run {
    reg: Registry,
    owners: Owners,
    version: u32,
    seen_tools: Vec<String>,
    events: Rc<RefCell<Vec<Value>>>,
}

fn ord(o: &Value, k: &str) -> Option<f64> {
    o.get(k).and_then(Value::as_f64)
}

impl Run {
    fn exec(&mut self, o: &Value) {
        self.version += 1;
        let v = format!("v{}", self.version);
        let id = o["id"].as_str().unwrap_or("");
        match o["op"].as_str().unwrap() {
            "cmd" => {
                self.reg.register_command(Command::new(id, &v, "x"));
            }
            "help" => {
                self.reg.register_help(HelpTopic::new(id, &v, "s", "x"));
            }
            "panel" => {
                let mut p = PanelDef::new(id, &v, "i", "left");
                p.order = ord(o, "order");
                self.reg.register_panel(p);
            }
            "tool" => {
                if !self.seen_tools.iter().any(|t| t == id) {
                    self.seen_tools.push(id.to_string());
                }
                let mut t = Tool::new(id, &v, "i", &["vector"]);
                t.order = ord(o, "order");
                t.railless = o.get("railless").and_then(Value::as_bool);
                self.reg.register_tool(t);
            }
            "unreg" => match o["kind"].as_str().unwrap() {
                "command" => self.reg.unregister_command(id),
                "panel" => self.reg.unregister_panel(id),
                _ => self.reg.unregister_tool(id),
            },
            "owner" => {
                let owners = self.owners.clone();
                let steps = o["steps"].as_array().unwrap().clone();
                owners.with_owner(o["name"].as_str().unwrap(), || {
                    for s in &steps {
                        self.exec(s);
                    }
                });
            }
            "remove" => {
                let n = self.owners.remove_owned(o["name"].as_str().unwrap());
                self.events.borrow_mut().push(json!(["removed", o["name"], n]));
            }
            "undoer" => {
                let (events, tag, throws) = (self.events.clone(), o["tag"].clone(), o["throws"] == json!(true));
                self.owners.owned_undo(move || {
                    events.borrow_mut().push(json!(["undo", tag]));
                    if throws {
                        panic!("nope");
                    }
                });
            }
            "who" => self.events.borrow_mut().push(json!(["who", self.owners.current_owner()])),
            "count" => self.events.borrow_mut().push(json!(["count", o["name"], self.owners.owned_count(o["name"].as_str().unwrap())])),
            other => panic!("unknown op {other}"),
        }
    }
}

#[test]
fn registry_scripts_match_todays() {
    // A failing undo panics on purpose, and its message is noise.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let scripts = read("registry-scripts.json.gz");
    let mut steps_run = 0;
    for script in scripts.as_array().unwrap() {
        let name = script["name"].as_str().unwrap();
        let owners = Owners::new();
        let mut run = Run { reg: Registry::new(owners.clone()), owners, version: 0, seen_tools: Vec::new(), events: Rc::new(RefCell::new(Vec::new())) };
        for (i, (step, want)) in script["steps"].as_array().unwrap().iter().zip(script["log"].as_array().unwrap()).enumerate() {
            run.events.borrow_mut().clear();
            run.exec(step);
            let ids = |v: Vec<(String, String)>| -> Vec<String> { v.into_iter().map(|(a, b)| format!("{a}:{b}")).collect() };
            let got = json!({
                "events": *run.events.borrow(),
                "commands": ids(run.reg.all_commands().iter().map(|c| (c.id.clone(), c.label.clone())).collect()),
                "help": ids(run.reg.all_help().iter().map(|c| (c.id.clone(), c.title.clone())).collect()),
                "panels": ids(run.reg.all_panels().iter().map(|c| (c.id.clone(), c.title.clone())).collect()),
                "tools": ids(run.reg.all_tools().iter().map(|c| (c.id.clone(), c.label.clone())).collect()),
                "toolGets": run.seen_tools.iter().map(|id| run.reg.get_tool(id).map(|t| format!("{id}:{}", t.label))).collect::<Vec<_>>(),
                "current": run.owners.current_owner(),
            });
            assert_eq!(&got, want, "{name}, step {i}: {step}");
            steps_run += 1;
        }
    }
    std::panic::set_hook(hook);
    assert!(steps_run > 1000, "{steps_run} steps");
}

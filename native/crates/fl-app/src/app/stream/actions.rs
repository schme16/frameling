//! What the audience may do, registered on the gate: the allowlist, each action's cooldown and kind, how its payload is read, and
//! what it does (`registerAudienceAction` across `src/quillreacts`, `dares`, `penmods`, `promptjar`, `votes`, `guess` and
//! `streamdoor/actions.ts`). The gate is `fl_stream::gate`; the doing is `Core`.

use super::core::{Core, Then, Todo, UNREAD_MESSAGE, UNREAD_SIGN};
use fl_stream::dares::{self, Family};
use fl_stream::gate::{ActionDef, Host, Parsed, Run, refusal};
use fl_stream::guess::{self, Ending};
use fl_stream::jar::{self, AddResult};
use fl_stream::penmods;
use fl_stream::quill::{self, Arrival, WelcomeKind};
use fl_stream::votes::{self, Cast};
use serde_json::{Value, json};

/// The feature each action belongs to, so switching the feature off switches its actions off.
pub fn feature_of(id: &str) -> &'static str {
    match id.split('.').next().unwrap_or("") {
        "door" => "stream-door",
        "quill" => "quill-reacts",
        "dare" => "stream-dares",
        "penmod" => "stream-penmods",
        "jar" => "prompt-jar",
        "vote" => "stream-votes",
        "guess" => "stream-guess",
        _ => "stream-door",
    }
}

fn def(id: &str, label: &str, kind: &str, cooldown: Option<f64>, touches: bool, bulk: bool, parse: bool) -> ActionDef {
    ActionDef { id: id.into(), label: label.into(), kind: kind.into(), cooldown, touches_drawing: touches, bulk, has_parse: parse }
}

/// Every action the audience may ask for.
pub fn all_defs() -> Vec<ActionDef> {
    let mut v = vec![
        def("door.message", "Show a message", "door", Some(6000.0), false, false, true),
        def("door.zoom", "Zoom the view in or out", "view", Some(3000.0), false, false, true),
        def("door.fit-view", "Fit the drawing in the window", "view", Some(3000.0), false, false, false),
    ];
    for (id, label, _, cd) in quill::REACTION_ACTIONS {
        v.push(def(id, label, "quill", Some(cd), false, false, false));
    }
    for (id, label, _) in fl_stream::twitch::WELCOME_ACTIONS {
        v.push(def(id, label, "quill-welcome", None, false, true, true));
    }
    v.push(def(quill::SIGN_ACTION, "Quill holds up a sign", "quill-sign", Some(quill::SIGN_COOLDOWN), false, false, true));
    for d in dares::all_dares() {
        v.push(def(d.id, d.label, d.kind, Some(d.cooldown), d.family == Family::Drawing, false, matches!(d.id, "dare.challenge" | "dare.countdown")));
    }
    for m in penmods::pen_mods() {
        v.push(def(m.id, m.label, penmods::PEN_KIND, Some(penmods::PEN_COOLDOWN), true, false, false));
    }
    v.push(def("jar.add", "Add a prompt to the jar", "jar", Some(0.0), false, true, true));
    v.push(def("vote.cast", "Cast a vote", "vote", Some(0.0), false, true, true));
    v.push(def("guess.send", "Send a guess", "guess", Some(0.0), false, true, true));
    v
}

fn text_payload(t: String) -> Parsed {
    Parsed::Payload(json!({"text": t}))
}

fn arrival_json(a: &Arrival) -> Value {
    json!({"kind": a.kind.word(), "name": a.name, "amount": a.amount, "resub": a.resub})
}

fn arrival_from(v: &Value) -> Arrival {
    let kind = match v["kind"].as_str() {
        Some("follow") => WelcomeKind::Follow,
        Some("sub") => WelcomeKind::Sub,
        Some("cheer") => WelcomeKind::Cheer,
        _ => WelcomeKind::Raid,
    };
    Arrival { kind, name: v["name"].as_str().map(String::from), amount: v["amount"].as_u64(), resub: v["resub"] == true }
}

impl Host for Core {
    fn parse(&mut self, id: &str, raw: &Value) -> Parsed {
        match id {
            "door.message" => dares::clean_message(raw).map_or(Parsed::Invalid, text_payload),
            "door.zoom" => {
                let v = match raw {
                    Value::String(s) => Some(s.as_str()),
                    Value::Object(o) => o.get("direction").and_then(Value::as_str),
                    _ => None,
                };
                match v {
                    Some(d @ ("in" | "out")) => Parsed::Payload(json!({"direction": d})),
                    _ => Parsed::Invalid,
                }
            }
            quill::SIGN_ACTION => {
                if self.choice("quillreacts.signs").as_deref() == Some("off") {
                    return Parsed::Invalid;
                }
                quill::clean_sign(raw).map_or(Parsed::Invalid, text_payload)
            }
            _ if WelcomeKind::from_action(id).is_some() => {
                let a = quill::parse_arrival(WelcomeKind::from_action(id).unwrap(), raw, self.names_mode() != "never");
                Parsed::Payload(arrival_json(&a))
            }
            "dare.challenge" => match dares::clean_challenge(raw) {
                Ok(t) => Parsed::Payload(json!({"text": t})),
                Err(()) => Parsed::Invalid,
            },
            "dare.countdown" => match dares::clean_countdown(raw) {
                Ok((t, s)) => Parsed::Payload(json!({"text": t, "seconds": s})),
                Err(()) => Parsed::Invalid,
            },
            "jar.add" => {
                let Some(text) = jar::clean_prompt(raw) else { return Parsed::Refused(refusal("no-prompt", None)) };
                let says = self.jar.would_add(&text);
                match jar::turn_away(says, self.now, self.last_add_at, jar::pace_ms(self.choice("promptjar.pace").as_deref())) {
                    Some(r) => {
                        if r.detail == "full" {
                            self.jar.note_full();
                        }
                        Parsed::Refused(r)
                    }
                    None => text_payload(text),
                }
            }
            "vote.cast" => {
                let ways = self.ways();
                let now_open = self.vote_open();
                let Some(vote) = self.vote.as_mut().filter(|_| now_open) else { return Parsed::Refused(refusal("closed", None)) };
                let body = match raw {
                    Value::Object(_) => raw.clone(),
                    other => json!({"option": other}),
                };
                match vote.prepare(&body["option"], &body["voter"], ways) {
                    Err(t) => Parsed::Refused(refusal(t.word(), None)),
                    Ok(p) => Parsed::Payload(json!({"option": p.option, "mark": p.mark})),
                }
            }
            "guess.send" => {
                let names = self.names_allowed_guess();
                let Some(round) = self.round.as_mut().filter(|r| r.is_open()) else { return Parsed::Refused(refusal("closed", None)) };
                let body = match raw {
                    Value::Object(_) => raw.clone(),
                    other => json!({"guess": other}),
                };
                match round.prepare(&body["guess"], &body["player"], &body["name"], names) {
                    Err(t) => Parsed::Refused(refusal(t.door_word(), None)),
                    Ok(p) => Parsed::Payload(json!({"text": p.text, "mark": p.mark, "right": p.right, "alike": p.alike, "how": p.how.map(|h| h.word()), "name": p.name})),
                }
            }
            _ => Parsed::Invalid,
        }
    }

    fn ready(&self, id: &str) -> bool {
        match id {
            "vote.cast" => self.vote_open(),
            "guess.send" => self.round_open(),
            _ => true,
        }
    }

    fn run(&mut self, id: &str, payload: &Value, ctl: u64, _can_edit: bool) -> Run {
        match id {
            "door.message" => {
                let text = payload["text"].as_str().unwrap_or_default().to_string();
                let covered = self.covering().then_some(UNREAD_MESSAGE);
                self.ask(text, covered, "Got it", "", Then::Read, 6000);
                Run::Done
            }
            "door.zoom" => {
                self.todo.push(Todo::Command(if payload["direction"] == "in" { "view.zoomIn" } else { "view.zoomOut" }.into()));
                Run::Done
            }
            "door.fit-view" => {
                self.todo.push(Todo::Command("view.fit".into()));
                Run::Done
            }
            quill::SIGN_ACTION => {
                let text = payload["text"].as_str().unwrap_or_default().to_string();
                let ask = quill::lines("stream.sign.ask", &[]).into_iter().next().unwrap_or_default();
                self.ask(format!("{ask} \u{201c}{text}\u{201d}"), Some(UNREAD_SIGN), "Hold it up", "Not that one", Then::Sign(text), quill::SIGN_ASK_MS);
                Run::Done
            }
            _ if WelcomeKind::from_action(id).is_some() => {
                let a = arrival_from(payload);
                let asking = self.names_mode() == "ask";
                if !asking {
                    self.declined.list.clear();
                }
                let declined = if asking { self.declined.clone() } else { quill::Names::new(0) };
                if quill::add_arrival(&mut self.pile, &a, &self.recent, &declined) {
                    if let Some(n) = &a.name {
                        match a.kind {
                            WelcomeKind::Follow => quill::add_name(&mut self.recent.follow, n),
                            WelcomeKind::Sub => quill::add_name(&mut self.recent.sub, n),
                            _ => {}
                        }
                    }
                }
                Run::Done
            }
            "jar.add" => {
                let text = payload["text"].as_str().unwrap_or_default();
                match self.jar.add(text) {
                    AddResult::Added => {
                        self.last_add_at = Some(self.now);
                        self.todo.push(Todo::JarChanged);
                        Run::Done
                    }
                    AddResult::Full => Run::Failed,
                    AddResult::Duplicate => Run::Done,
                }
            }
            "vote.cast" => {
                let ways = self.ways();
                let p = votes::Prepared { option: payload["option"].as_u64().unwrap_or(0) as usize, mark: payload["mark"].as_str().map(String::from) };
                if let Some(v) = self.vote.as_mut() {
                    let _ = matches!(v.cast(&p, ways), Cast::Counted | Cast::Changed | Cast::Turned(_));
                }
                Run::Done
            }
            "guess.send" => {
                let how = payload["how"].as_str().and_then(|h| match h {
                    "exact" => Some(guess::How::Exact),
                    "tidy" => Some(guess::How::Tidy),
                    "plural" => Some(guess::How::Plural),
                    "sound" => Some(guess::How::Sound),
                    "typo" => Some(guess::How::Typo),
                    _ => None,
                });
                let p = guess::Prepared { text: payload["text"].as_str().unwrap_or_default().into(), mark: payload["mark"].as_str().unwrap_or_default().into(), right: payload["right"] == true, alike: payload["alike"].as_f64().unwrap_or(0.0), how, name: payload["name"].as_str().map(String::from) };
                let now = self.now;
                let result = self.round.as_mut().map(|r| r.cast(&p, now));
                if let Some(c) = result {
                    self.after_guess(c);
                }
                Run::Done
            }
            _ if penmods::pen_mod_by_id(id).is_some() => {
                let m = penmods::pen_mod_by_id(id).unwrap();
                self.run_penmod(&m, Some(ctl));
                Run::Lasting
            }
            _ if dares::dare_by_id(id).is_some() => self.run_dare(id, payload, Some(ctl)),
            _ => {
                if let Some((_, _, which, _)) = quill::REACTION_ACTIONS.iter().find(|a| a.0 == id) {
                    self.react(*which);
                    return Run::Done;
                }
                Run::Failed
            }
        }
    }

    fn abort(&mut self, ctl: u64) {
        let res = self.claims.iter().find(|(_, c)| c.ctl == Some(ctl)).map(|(r, _)| *r);
        if let Some(r) = res {
            self.release(r);
        }
    }

    fn door(&mut self, id: &str, open: bool) {
        self.door_events.push((id.to_string(), open));
    }
}

impl Core {
    /// Called after a guess is counted: Quill reacts to the first near miss, and a right guess may end the round.
    fn after_guess(&mut self, result: guess::Cast) {
        let Some(v) = self.round.as_ref().filter(|r| r.is_open()).map(|r| r.view()) else { return };
        match result {
            guess::Cast::Right if v.ending == Ending::First => self.end_round(guess::Reason::Solved),
            guess::Cast::Right => {
                if v.solvers == 1 {
                    self.quill_says("stream.guess.win", "cheer", &[]);
                }
            }
            guess::Cast::Wrong => {
                if v.warmth == guess::Warmth::Hot && !self.said_hot {
                    self.said_hot = true;
                    self.quill_says("stream.guess.close", "hop", &[]);
                }
            }
            guess::Cast::Turned(_) => {}
        }
    }
}

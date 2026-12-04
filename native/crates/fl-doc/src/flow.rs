//! The clip flow (state graph): which clip plays first and what follows what (`src/core/flow.ts`). Pure functions on the plain
//! document (`clips` and `flow`).
//!
//! States are the document's clips. A transition goes from one clip to another when the first ends, or when a named trigger
//! fires. The Godot export of the same flow is in `fl_export::flow`.

use std::collections::{BTreeMap, HashSet};

use serde_json::{json, Map, Value};

use crate::doc::uid;
use crate::jv::{f, list, num, s, s_or_empty, truthy};

/// The "Any clip" state's id.
pub const FLOW_ANY: &str = "*";
/// The longest an arrow may fade, in seconds.
pub const MAX_FLOW_BLEND: f64 = 5.0;

fn clips(doc: &Value) -> &[Value] {
    list(doc, "clips")
}

fn set(v: &mut Value, k: &str, x: Value) {
    if let Value::Object(o) = v {
        o.insert(k.to_string(), x);
    }
}

fn del(v: &mut Value, k: &str) {
    if let Value::Object(o) = v {
        o.shift_remove(k);
    }
}

/// `cleanFlow`: the flow with anything pointing at a missing clip left out (clips can be deleted after the flow was made).
pub fn clean_flow(doc: &Value) -> Value {
    let ids: HashSet<&str> = clips(doc).iter().map(|c| s_or_empty(c, "id")).collect();
    let fl = doc.get("flow").cloned().unwrap_or(Value::Null);
    let mut out = Map::new();
    if let Some(st) = s(&fl, "start").filter(|x| !x.is_empty() && ids.contains(x)) {
        out.insert("start".into(), st.into());
    }
    let ts: Vec<Value> = list(&fl, "transitions").iter().filter(|t| (s_or_empty(t, "from") == FLOW_ANY || ids.contains(s_or_empty(t, "from"))) && ids.contains(s_or_empty(t, "to"))).cloned().collect();
    out.insert("transitions".into(), Value::Array(ts));
    if truthy(fl.get("positions")) {
        out.insert("positions".into(), fl["positions"].clone());
    }
    if !list(&fl, "inputs").is_empty() {
        out.insert("inputs".into(), fl["inputs"].clone());
    }
    if fl.get("anyFirst") == Some(&Value::Bool(false)) {
        out.insert("anyFirst".into(), Value::Bool(false));
    }
    Value::Object(out)
}

/// `startClip`: the clip that plays first: the chosen one, else the first clip.
pub fn start_clip(doc: &Value) -> Option<&Value> {
    let fl = clean_flow(doc);
    let st = s(&fl, "start");
    clips(doc).iter().find(|c| st == Some(s_or_empty(c, "id"))).or_else(|| clips(doc).first())
}

/// What an input is right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FlowValue {
    On(bool),
    Number(f64),
}

/// What each input is right now, by name.
pub type FlowValues = BTreeMap<String, FlowValue>;

/// What happened: the clip finished, a trigger was fired, or an input changed (or a clip was just entered).
#[derive(Clone, Debug, PartialEq)]
pub enum FlowEvent {
    End,
    Trigger(String),
    Check,
}

/// `inputStart`: the starting value of an input: what it says, else off or 0.
pub fn input_start(i: &Value) -> FlowValue {
    if s(i, "kind") == Some("toggle") {
        FlowValue::On(i.get("start") == Some(&Value::Bool(true)))
    } else {
        FlowValue::Number(i.get("start").and_then(Value::as_f64).filter(|x| x.is_finite()).unwrap_or(0.0))
    }
}

/// `inputDefaults`: every input at its starting value.
pub fn input_defaults(doc: &Value) -> FlowValues {
    list(doc.get("flow").unwrap_or(&Value::Null), "inputs").iter().map(|i| (s_or_empty(i, "name").to_string(), input_start(i))).collect()
}

/// `conditionHolds`: does one check hold? An input that doesn't exist, or a value of the wrong kind, never does.
pub fn condition_holds(c: &Value, values: &FlowValues) -> bool {
    let Some(v) = values.get(s_or_empty(c, "input")) else { return false };
    let op = s_or_empty(c, "op");
    match (v, c.get("value")) {
        (FlowValue::On(a), Some(Value::Bool(b))) => match op {
            "==" => a == b,
            "!=" => a != b,
            _ => false,
        },
        (FlowValue::Number(a), Some(Value::Number(b))) => {
            let b = b.as_f64().unwrap_or(f64::NAN);
            match op {
                ">" => *a > b,
                ">=" => *a >= b,
                "<" => *a < b,
                "<=" => *a <= b,
                "==" => *a == b,
                "!=" => *a != b,
                _ => false,
            }
        }
        _ => false,
    }
}

/// `conditionsHold`: do all of an arrow's checks hold? No checks means yes.
pub fn conditions_hold(t: &Value, values: &FlowValues) -> bool {
    list(t, "conditions").iter().all(|c| condition_holds(c, values))
}

/// `transitionOrder`: the arrows in the order they are tried: "Any clip" ones first unless the flow says its own go first.
pub fn transition_order(ts: &[Value], any_first: Option<bool>) -> Vec<Value> {
    let any: Vec<Value> = ts.iter().filter(|t| s_or_empty(t, "from") == FLOW_ANY).cloned().collect();
    let own: Vec<Value> = ts.iter().filter(|t| s_or_empty(t, "from") != FLOW_ANY).cloned().collect();
    if any_first == Some(false) { own.into_iter().chain(any).collect() } else { any.into_iter().chain(own).collect() }
}

/// `pickTransition`: the arrow to take from clip `from` after `event`, or None to stay. The first ready one in `transition_order`
/// wins. An arrow that waits for the clip's end or a trigger also needs its checks to hold; an "as soon as" arrow (`now`) is looked
/// at on `Check` events only and needs at least one check. An "Any clip" arrow is skipped when its target is already playing.
pub fn pick_transition(doc: &Value, from: &str, event: &FlowEvent, values: &FlowValues) -> Option<Value> {
    let fl = clean_flow(doc);
    let any_first = if fl.get("anyFirst") == Some(&Value::Bool(false)) { Some(false) } else { None };
    transition_order(list(&fl, "transitions"), any_first).into_iter().find(|t| {
        let tf = s_or_empty(t, "from");
        if tf != from && tf != FLOW_ANY {
            return false;
        }
        if tf == FLOW_ANY && s_or_empty(t, "to") == from {
            return false;
        }
        let when = s_or_empty(t, "when");
        let timed = match event {
            FlowEvent::End => when == "end",
            FlowEvent::Trigger(n) => when == "trigger" && s(t, "trigger") == Some(n.as_str()),
            FlowEvent::Check => when == "now" && !list(t, "conditions").is_empty(),
        };
        timed && conditions_hold(t, values)
    })
}

/// `conditionWords`: the words for one check, in plain English: "speed is above 0.5", "grounded is on".
pub fn condition_words(c: &Value) -> String {
    let input = s_or_empty(c, "input");
    if let Some(Value::Bool(v)) = c.get("value") {
        let on = if s(c, "op") == Some("!=") { !v } else { *v };
        return format!("{input} is {}", if on { "on" } else { "off" });
    }
    let n = js_text(c.get("value"));
    match s_or_empty(c, "op") {
        ">" => format!("{input} is above {n}"),
        ">=" => format!("{input} is at least {n}"),
        "<" => format!("{input} is below {n}"),
        "<=" => format!("{input} is at most {n}"),
        "==" => format!("{input} is {n}"),
        _ => format!("{input} is not {n}"),
    }
}

fn js_text(v: Option<&Value>) -> String {
    v.map(fl_format::load::js::to_js_string).unwrap_or_else(|| "undefined".into())
}

/// `arrowWords`: when an arrow goes, in plain words, for its label: "at the end", "on jump", "when speed is above 0.5".
pub fn arrow_words(t: &Value) -> String {
    let checks: Vec<String> = list(t, "conditions").iter().map(condition_words).collect();
    let when = s_or_empty(t, "when");
    if when == "now" {
        return if checks.is_empty() { "when (no check yet)".into() } else { format!("when {}", checks.join(" and ")) };
    }
    let base = if when == "end" { "at the end".to_string() } else { format!("on {}", s(t, "trigger").unwrap_or("go")) };
    if checks.is_empty() { base } else { format!("{base} if {}", checks.join(" and ")) }
}

/// `conditionShort`: one check as briefly as it reads on an arrow in the graph: "speed > 0.5", "grounded", "not grounded".
pub fn condition_short(c: &Value) -> String {
    let input = s_or_empty(c, "input");
    if let Some(Value::Bool(v)) = c.get("value") {
        let on = if s(c, "op") == Some("!=") { !v } else { *v };
        return if on { input.to_string() } else { format!("not {input}") };
    }
    let sym = match s_or_empty(c, "op") {
        ">" => ">",
        ">=" => "\u{2265}",
        "<" => "<",
        "<=" => "\u{2264}",
        "==" => "=",
        _ => "\u{2260}",
    };
    format!("{input} {sym} {}", js_text(c.get("value")))
}

/// `arrowShort`: an arrow's label in the graph, short: "at the end", "on jump, grounded", "speed > 0.5".
pub fn arrow_short(t: &Value) -> String {
    let checks = list(t, "conditions").iter().map(condition_short).collect::<Vec<_>>().join(", ");
    let when = s_or_empty(t, "when");
    if when == "now" {
        return if checks.is_empty() { "no check yet".into() } else { checks };
    }
    let base = if when == "end" { "at the end".to_string() } else { format!("on {}", s(t, "trigger").unwrap_or("go")) };
    if checks.is_empty() { base } else { format!("{base}, {checks}") }
}

fn clip_name_of<'a>(doc: &'a Value, id: &str) -> &'a str {
    if id == FLOW_ANY {
        return "Any clip";
    }
    clips(doc).iter().find(|c| s_or_empty(c, "id") == id).and_then(|c| s(c, "name")).unwrap_or("?")
}

/// `flowProblems`: something about the flow that won't do what it looks like it should, in plain words. Empty = all fine.
pub fn flow_problems(doc: &Value) -> Vec<String> {
    let fl = clean_flow(doc);
    let kinds: std::collections::HashMap<&str, &str> = list(&fl, "inputs").iter().map(|i| (s_or_empty(i, "name"), s_or_empty(i, "kind"))).collect();
    let mut out: Vec<String> = Vec::new();
    for t in list(&fl, "transitions") {
        let what = format!("The arrow from {} to {}", clip_name_of(doc, s_or_empty(t, "from")), clip_name_of(doc, s_or_empty(t, "to")));
        if s(t, "when") == Some("now") && list(t, "conditions").is_empty() {
            out.push(format!("{what} says \"as soon as\" but has no check, so it never goes."));
        }
        for c in list(t, "conditions") {
            let input = s_or_empty(c, "input");
            match kinds.get(input) {
                None => out.push(format!("{what} checks \"{input}\", but there is no input with that name, so it never goes.")),
                Some(k) if (*k == "toggle") != matches!(c.get("value"), Some(Value::Bool(_))) => out.push(format!("{what} checks \"{input}\" against the wrong kind of value, so it never goes.")),
                _ => {}
            }
        }
    }
    let mut seen = HashSet::new();
    out.retain(|x| seen.insert(x.clone()));
    out
}

/// `flowExtras`: which of the newer parts a flow uses (inputs, checks on arrows, "Any clip" arrows, fades).
pub fn flow_extras(doc: &Value) -> (bool, bool, bool, bool) {
    let fl = clean_flow(doc);
    let ts = list(&fl, "transitions");
    (!list(&fl, "inputs").is_empty(), ts.iter().any(|t| !list(t, "conditions").is_empty() || s(t, "when") == Some("now")), ts.iter().any(|t| s(t, "from") == Some(FLOW_ANY)), ts.iter().any(|t| f(t, "blend") > 0.0))
}

/// `triggerNames`: every trigger name used, sorted.
pub fn trigger_names(doc: &Value) -> Vec<String> {
    let fl = clean_flow(doc);
    let mut v: Vec<String> = list(&fl, "transitions").iter().filter(|t| s(t, "when") == Some("trigger")).filter_map(|t| s(t, "trigger").filter(|x| !x.is_empty()).map(str::to_string)).collect();
    v.sort();
    v.dedup();
    v
}

// ---------------------------------------------------------------- changes (on a document)

fn flow_of(doc: &mut Value) -> &mut Value {
    if !doc.get("flow").is_some_and(|f| truthy(Some(f))) {
        set(doc, "flow", json!({"transitions": []}));
    }
    doc.get_mut("flow").unwrap()
}

fn trim(x: &str) -> &str {
    fl_format::load::js::trim(x)
}

/// `addTransition`: adds an arrow (or finds the same one). None when a clip is missing.
pub fn add_transition(doc: &mut Value, from: &str, to: &str, when: &str, trigger: Option<&str>) -> Option<String> {
    if (from != FLOW_ANY && !clips(doc).iter().any(|c| s_or_empty(c, "id") == from)) || !clips(doc).iter().any(|c| s_or_empty(c, "id") == to) {
        return None;
    }
    let fl = flow_of(doc);
    if let Some(same) = list(fl, "transitions").iter().find(|t| s_or_empty(t, "from") == from && s_or_empty(t, "to") == to && s_or_empty(t, "when") == when && (when != "trigger" || s(t, "trigger") == trigger)) {
        return Some(s_or_empty(same, "id").to_string());
    }
    let id = uid("t");
    let mut t = json!({"id": id, "from": from, "to": to, "when": when});
    if when == "trigger" {
        let name = trim(trigger.unwrap_or("go"));
        set(&mut t, "trigger", if name.is_empty() { "go".into() } else { name.into() });
    }
    if !fl.get("transitions").is_some_and(Value::is_array) {
        set(fl, "transitions", json!([]));
    }
    fl["transitions"].as_array_mut().unwrap().push(t);
    Some(id)
}

fn transition_mut<'a>(doc: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    doc.get_mut("flow")?.get_mut("transitions")?.as_array_mut()?.iter_mut().find(|t| s_or_empty(t, "id") == id)
}

/// `updateTransition`: changes an arrow (`patch` is the fields to set).
pub fn update_transition(doc: &mut Value, id: &str, patch: &Map<String, Value>) -> bool {
    let Some(t) = transition_mut(doc, id) else { return false };
    for (k, v) in patch {
        if v.is_null() {
            del(t, k);
        } else {
            set(t, k, v.clone());
        }
    }
    if s(t, "when") != Some("trigger") {
        del(t, "trigger");
    } else {
        let tr = trim(s(t, "trigger").unwrap_or("go")).to_string();
        set(t, "trigger", Value::String(if tr.is_empty() { "go".into() } else { tr }));
    }
    if list(t, "conditions").is_empty() {
        del(t, "conditions");
    }
    if t.get("blend").is_some() {
        let raw = t.get("blend").and_then(Value::as_f64).filter(|x| !x.is_nan()).unwrap_or(0.0);
        let b = fl_geom::js::round(MAX_FLOW_BLEND.min(0f64.max(raw)) * 100.0) / 100.0;
        if b > 0.0 {
            set(t, "blend", num(b));
        } else {
            del(t, "blend");
        }
    }
    true
}

/// `removeTransition`.
pub fn remove_transition(doc: &mut Value, id: &str) -> bool {
    let Some(ts) = doc.get_mut("flow").and_then(|f| f.get_mut("transitions")).and_then(Value::as_array_mut) else { return false };
    match ts.iter().position(|t| s_or_empty(t, "id") == id) {
        Some(i) => {
            ts.remove(i);
            true
        }
        None => false,
    }
}

/// `setStartClip`.
pub fn set_start_clip(doc: &mut Value, id: &str) {
    if clips(doc).iter().any(|c| s_or_empty(c, "id") == id) {
        set(flow_of(doc), "start", id.into());
    }
}

/// `moveFlowBox`.
pub fn move_flow_box(doc: &mut Value, id: &str, x: f64, y: f64) {
    let fl = flow_of(doc);
    if !fl.get("positions").is_some_and(Value::is_object) {
        set(fl, "positions", json!({}));
    }
    set(&mut fl["positions"], id, json!({"x": num(fl_geom::js::round(x)), "y": num(fl_geom::js::round(y))}));
}

/// `flowLayout`: boxes laid out in rows when they haven't been placed by hand (the "Any clip" box last).
pub fn flow_layout(doc: &Value, width: f64) -> Vec<(String, (f64, f64))> {
    let per = 1f64.max((width / 170.0).floor());
    let pos = doc.get("flow").and_then(|f| f.get("positions"));
    let at = |id: &str, i: usize| {
        pos.and_then(|p| p.get(id)).filter(|p| p.is_object()).map(|p| (f(p, "x"), f(p, "y"))).unwrap_or((20.0 + (i as f64 % per) * 170.0, 20.0 + (i as f64 / per).floor() * 90.0))
    };
    let mut out: Vec<(String, (f64, f64))> = clips(doc).iter().enumerate().map(|(i, c)| (s_or_empty(c, "id").to_string(), at(s_or_empty(c, "id"), i))).collect();
    out.push((FLOW_ANY.to_string(), at(FLOW_ANY, clips(doc).len())));
    out
}

/// `uniqueInputName`: a name no other input has: the wanted one, or with 2, 3... added.
pub fn unique_input_name(inputs: &[Value], wanted: &str) -> String {
    let t: String = trim(wanted).chars().take(40).collect();
    let base = if t.is_empty() { "input".to_string() } else { t };
    let mut name = base.clone();
    let mut n = 2;
    while inputs.iter().any(|i| s(i, "name") == Some(name.as_str())) {
        name = format!("{base} {n}");
        n += 1;
    }
    name
}

/// `addInput`: adds an input and returns the name it got.
pub fn add_input(doc: &mut Value, kind: &str, name: Option<&str>) -> String {
    let fl = flow_of(doc);
    if !fl.get("inputs").is_some_and(Value::is_array) {
        set(fl, "inputs", json!([]));
    }
    let n = unique_input_name(list(fl, "inputs"), name.unwrap_or(if kind == "toggle" { "grounded" } else { "speed" }));
    fl["inputs"].as_array_mut().unwrap().push(json!({"name": n, "kind": kind}));
    n
}

/// What `editInput` is asked to change: any of these.
#[derive(Clone, Debug, Default)]
pub struct InputPatch {
    pub name: Option<String>,
    pub kind: Option<String>,
    /// `Some(None)` is "start" present but empty.
    pub start: Option<Option<Value>>,
}

/// `editInput`: changes an input. A new name is made unique, and every check that used the old name follows it. Returns the name it ended up with.
pub fn edit_input(doc: &mut Value, name: &str, patch: &InputPatch) -> Option<String> {
    let fl = doc.get_mut("flow")?;
    let ii = list(fl, "inputs").iter().position(|x| s(x, "name") == Some(name))?;
    let cur_kind = s_or_empty(&fl["inputs"][ii], "kind").to_string();
    if let Some(k) = patch.kind.as_ref().filter(|k| **k != cur_kind) {
        // A different kind means the old checks and starting value no longer make sense, so they are reset.
        set(&mut fl["inputs"][ii], "kind", k.clone().into());
        del(&mut fl["inputs"][ii], "start");
        if let Some(Value::Array(ts)) = fl.get_mut("transitions") {
            for t in ts.iter_mut() {
                if let Some(Value::Array(cs)) = t.get_mut("conditions") {
                    for c in cs.iter_mut() {
                        if s(c, "input") == Some(name) {
                            *c = if k == "toggle" { json!({"input": name, "op": "==", "value": true}) } else { json!({"input": name, "op": ">", "value": 0}) };
                        }
                    }
                }
            }
        }
    }
    if let Some(st) = &patch.start {
        let kind = s_or_empty(&fl["inputs"][ii], "kind").to_string();
        let zero = if kind == "toggle" { Value::Bool(false) } else { json!(0) };
        match st {
            None => del(&mut fl["inputs"][ii], "start"),
            Some(v) if *v == zero || (v.as_f64() == Some(0.0) && kind != "toggle") => del(&mut fl["inputs"][ii], "start"),
            Some(v) => set(&mut fl["inputs"][ii], "start", v.clone()),
        }
    }
    if let Some(nn) = patch.name.as_ref().filter(|n| trim(n) != name) {
        let others: Vec<Value> = list(fl, "inputs").iter().enumerate().filter(|(k, _)| *k != ii).map(|(_, x)| x.clone()).collect();
        let next = unique_input_name(&others, nn);
        if let Some(Value::Array(ts)) = fl.get_mut("transitions") {
            for t in ts.iter_mut() {
                if let Some(Value::Array(cs)) = t.get_mut("conditions") {
                    for c in cs.iter_mut() {
                        if s(c, "input") == Some(name) {
                            set(c, "input", next.clone().into());
                        }
                    }
                }
            }
        }
        set(&mut fl["inputs"][ii], "name", next.clone().into());
        return Some(next);
    }
    Some(s_or_empty(&fl["inputs"][ii], "name").to_string())
}

/// `removeInput`: removes an input. Checks that used it stay (and are reported as problems) rather than vanishing.
pub fn remove_input(doc: &mut Value, name: &str) {
    let Some(fl) = doc.get_mut("flow") else { return };
    let Some(Value::Array(inputs)) = fl.get_mut("inputs") else { return };
    inputs.retain(|i| s(i, "name") != Some(name));
    if inputs.is_empty() {
        del(fl, "inputs");
    }
}

/// `newCondition`: a first check for an arrow: the first input, "is on" or "is above 0". None when there are no inputs.
pub fn new_condition(inputs: &[Value], used: &[Value]) -> Option<Value> {
    let i = inputs.iter().find(|x| !used.iter().any(|c| s(c, "input") == s(x, "name"))).or_else(|| inputs.first())?;
    let n = s_or_empty(i, "name");
    Some(if s(i, "kind") == Some("toggle") { json!({"input": n, "op": "==", "value": true}) } else { json!({"input": n, "op": ">", "value": 0}) })
}

/// `addCondition`.
pub fn add_condition(doc: &mut Value, id: &str) -> bool {
    let Some(fl) = doc.get("flow") else { return false };
    let Some(t) = list(fl, "transitions").iter().find(|x| s_or_empty(x, "id") == id) else { return false };
    let Some(c) = new_condition(list(fl, "inputs"), list(t, "conditions")) else { return false };
    let t = transition_mut(doc, id).unwrap();
    if !t.get("conditions").is_some_and(Value::is_array) {
        set(t, "conditions", json!([]));
    }
    t["conditions"].as_array_mut().unwrap().push(c);
    true
}

/// `editCondition`: changes one check. Picking a different input resets the operator and value to suit its kind.
pub fn edit_condition(doc: &mut Value, id: &str, index: usize, patch: &Map<String, Value>) -> bool {
    let kinds: Vec<(String, String)> = doc.get("flow").map(|f| list(f, "inputs").iter().map(|i| (s_or_empty(i, "name").to_string(), s_or_empty(i, "kind").to_string())).collect()).unwrap_or_default();
    let Some(t) = transition_mut(doc, id) else { return false };
    let Some(c) = t.get_mut("conditions").and_then(Value::as_array_mut).and_then(|cs| cs.get_mut(index)) else { return false };
    if let Some(inp) = patch.get("input").and_then(Value::as_str).filter(|i| s(c, "input") != Some(*i)) {
        let k = kinds.iter().find(|(n, _)| n == inp).map(|(_, k)| k.as_str());
        set(c, "input", inp.into());
        if k == Some("number") {
            set(c, "op", ">".into());
            set(c, "value", json!(0));
        } else {
            set(c, "op", "==".into());
            set(c, "value", json!(true));
        }
        // Anything else asked for in the same change wins over the reset.
        for (k, v) in patch {
            if k != "input" {
                set(c, k, v.clone());
            }
        }
        return true;
    }
    for (k, v) in patch {
        set(c, k, v.clone());
    }
    true
}

/// `removeCondition`.
pub fn remove_condition(doc: &mut Value, id: &str, index: usize) -> bool {
    let Some(t) = transition_mut(doc, id) else { return false };
    let Some(cs) = t.get_mut("conditions").and_then(Value::as_array_mut).filter(|cs| index < cs.len()) else { return false };
    cs.remove(index);
    if cs.is_empty() {
        del(t, "conditions");
    }
    true
}

/// `setAnyFirst`: which goes first when an Any clip arrow and a clip's own arrow are both ready. Missing = Any clip first.
pub fn set_any_first(doc: &mut Value, first: bool) {
    let fl = flow_of(doc);
    if first {
        del(fl, "anyFirst");
    } else {
        set(fl, "anyFirst", Value::Bool(false));
    }
}

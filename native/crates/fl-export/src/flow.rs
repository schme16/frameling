//! The clip flow for Godot (`src/core/flow.ts` and `godotFlowScript` in `engines.ts`): which clip follows which, as plain JSON, and a
//! small GDScript for an AnimatedSprite2D that plays it. Text held to what today's writes.

use crate::clip_play::clean_repeat;
use fl_doc::jv::{f, list, num, s, truthy};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// The id an arrow uses for "from any clip".
pub const FLOW_ANY: &str = "*";

/// Clip names the way sheet exports make them: trimmed, never empty, unique in clip order.
pub fn export_clip_names(clips: &[Value], keep: &dyn Fn(&Value) -> bool, count_all: bool) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut used: Vec<String> = Vec::new();
    for c in clips {
        let k = keep(c);
        if !k && !count_all {
            continue;
        }
        let name = s(c, "name").unwrap_or("").trim();
        let mut n = if name.is_empty() { "clip".to_string() } else { name.to_string() };
        while used.contains(&n) {
            n.push('_');
        }
        used.push(n.clone());
        if k {
            out.insert(s(c, "id").unwrap_or("").to_string(), n);
        }
    }
    out
}

fn input_start(i: &Value) -> Value {
    if s(i, "kind") == Some("toggle") {
        return Value::Bool(i.get("start") == Some(&Value::Bool(true)));
    }
    match i.get("start").and_then(Value::as_f64) {
        Some(x) if x.is_finite() => num(x),
        _ => num(0.0),
    }
}

/// The flow by name for exports, or None when there is nothing to say (no transitions). `name_of` gives each clip's name in the export:
/// None leaves it out.
pub fn flow_manifest(doc: &Value, name_of: &dyn Fn(&Value) -> Option<String>) -> Option<Value> {
    let clips = list(doc, "clips");
    let ids: Vec<&str> = clips.iter().filter_map(|c| s(c, "id")).collect();
    let named: Vec<(&Value, String)> = clips.iter().filter_map(|c| name_of(c).map(|n| (c, n))).collect();
    let name_for = |id: &str| named.iter().find(|(c, _)| s(c, "id") == Some(id)).map(|(_, n)| n.clone());
    let flow = doc.get("flow").filter(|f| f.is_object());
    let all: Vec<&Value> = flow.map(|f| list(f, "transitions").iter().collect()).unwrap_or_default();
    // A clean flow: anything pointing at a missing clip is left out.
    let clean: Vec<&Value> = all.into_iter().filter(|t| (s(t, "from") == Some(FLOW_ANY) || s(t, "from").is_some_and(|x| ids.contains(&x))) && s(t, "to").is_some_and(|x| ids.contains(&x))).collect();
    let any_first = flow.and_then(|f| f.get("anyFirst")) != Some(&Value::Bool(false));
    let (any, own): (Vec<&Value>, Vec<&Value>) = clean.into_iter().partition(|t| s(t, "from") == Some(FLOW_ANY));
    let ordered: Vec<&Value> = if any_first { any.into_iter().chain(own).collect() } else { own.into_iter().chain(any).collect() };
    let transitions: Vec<&Value> = ordered.into_iter().filter(|t| (s(t, "from") == Some(FLOW_ANY) || name_for(s(t, "from").unwrap_or("")).is_some()) && name_for(s(t, "to").unwrap_or("")).is_some()).collect();
    if named.is_empty() || transitions.is_empty() {
        return None;
    }
    let start_id = flow.and_then(|f| s(f, "start")).filter(|x| ids.contains(x));
    let start_name = start_id.and_then(name_for).unwrap_or_else(|| named[0].1.clone());
    let states: Vec<Value> = named.iter().map(|(c, name)| {
        let mut m = Map::new();
        m.insert("name".into(), json!(name));
        if let Some(l) = c.get("loop").filter(|l| l.is_boolean()) {
            m.insert("loop".into(), l.clone());
        }
        m.insert("frames".into(), num((f(c, "end") - f(c, "start")).abs() + 1.0));
        if let Some(d) = s(c, "direction").filter(|d| matches!(*d, "reverse" | "pingpong" | "pingpong-reverse")) {
            m.insert("direction".into(), json!(d));
        }
        if !truthy(c.get("loop")) {
            if let Some(r) = clean_repeat(c.get("repeat")).filter(|r| *r > 1.0) {
                m.insert("repeat".into(), num(r));
            }
        }
        Value::Object(m)
    }).collect();
    let mut out = Map::new();
    out.insert("start".into(), json!(start_name));
    out.insert("states".into(), Value::Array(states));
    let inputs = flow.map(|f| list(f, "inputs")).unwrap_or(&[]);
    if !inputs.is_empty() {
        out.insert("inputs".into(), Value::Array(inputs.iter().map(|i| json!({"name": i["name"], "kind": i["kind"], "start": input_start(i)})).collect()));
    }
    let ts: Vec<Value> = transitions.iter().map(|t| {
        let mut m = Map::new();
        if s(t, "from") == Some(FLOW_ANY) {
            m.insert("any".into(), Value::Bool(true));
        } else {
            m.insert("from".into(), json!(name_for(s(t, "from").unwrap_or(""))));
        }
        m.insert("to".into(), json!(name_for(s(t, "to").unwrap_or(""))));
        m.insert("on".into(), t["when"].clone());
        if s(t, "when") == Some("trigger") {
            let tr = s(t, "trigger").filter(|x| !x.is_empty()).unwrap_or("go");
            m.insert("trigger".into(), json!(tr));
        }
        let conds = list(t, "conditions");
        if !conds.is_empty() {
            m.insert("conditions".into(), Value::Array(conds.iter().map(|c| json!({"input": c["input"], "op": c["op"], "value": c["value"]})).collect()));
        }
        if f(t, "blend") > 0.0 {
            m.insert("blend".into(), t["blend"].clone());
        }
        Value::Object(m)
    }).collect();
    out.insert("transitions".into(), Value::Array(ts));
    Some(Value::Object(out))
}

/// `JSON.stringify(v, null, '\t')`.
pub fn tab_json(v: &Value) -> String {
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b"\t");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    serde::Serialize::serialize(v, &mut ser).expect("JSON writes");
    String::from_utf8(buf).unwrap_or_default()
}

/// A GDScript for an AnimatedSprite2D that follows the clip flow.
pub fn godot_flow_script(flow: &Value, resource: &str) -> String {
    let data = tab_json(flow);
    format!(
        "# Made by Frameling. Attach to the AnimatedSprite2D that plays {resource}.
# It plays the clips the way the clip flow says: the start clip first, then on to the next one when a clip ends,
# fire(\"trigger name\") follows a trigger (a jump, a hit), and set_flow_input(\"speed\", 0.7) sets an input (on/off
# inputs take true or false). Arrows can check inputs, start from any clip, and fade. clip_changed tells you when
# it moves on.
extends AnimatedSprite2D

signal clip_changed(clip: String)

const FLOW := {data}

var _values := {{}}

{BODY}"
    )
}

const BODY: &str = "func _ready() -> void:
	for i in FLOW.get(\"inputs\", []):
		_values[i[\"name\"]] = i[\"start\"]
	animation_finished.connect(_on_clip_end)
	animation_looped.connect(_on_clip_end)
	go_to(FLOW[\"start\"])
	_settle()

## Plays a clip by name. Blend is seconds of cross fade from the clip that was playing (0 is a straight cut).
func go_to(clip: String, blend := 0.0) -> void:
	if blend > 0.0 and sprite_frames != null and sprite_frames.has_animation(animation):
		_fade_out_copy(blend)
	play(clip)
	clip_changed.emit(clip)

## Follows a trigger from the clip playing now. Returns false when it leads nowhere from here.
func fire(trigger: String) -> bool:
	var t := _first_ready(\"trigger\", trigger)
	if t.is_empty():
		return false
	_take(t)
	return true

## Sets an input (true or false, or a number) and takes any \"as soon as\" arrow that is now ready.
func set_flow_input(input_name: String, value) -> void:
	_values[input_name] = value
	_settle()

func get_flow_input(input_name: String):
	return _values.get(input_name)

func _on_clip_end() -> void:
	var t := _first_ready(\"end\")
	if not t.is_empty():
		_take(t)

func _take(t: Dictionary) -> void:
	go_to(t[\"to\"], t.get(\"blend\", 0.0))
	_settle()

# The first arrow, in file order, that leaves the clip playing now (or any clip), is about this event and has its checks holding.
func _first_ready(event: String, trigger := \"\") -> Dictionary:
	for t in FLOW[\"transitions\"]:
		var any: bool = t.get(\"any\", false)
		if not any and t[\"from\"] != animation:
			continue
		if any and t[\"to\"] == animation:
			continue
		if t[\"on\"] != event:
			continue
		if event == \"trigger\" and t.get(\"trigger\", \"\") != trigger:
			continue
		if event == \"now\" and t.get(\"conditions\", []).is_empty():
			continue
		if _holds(t):
			return t
	return {}

func _holds(t: Dictionary) -> bool:
	for c in t.get(\"conditions\", []):
		if not _values.has(c[\"input\"]):
			return false
		var v = _values[c[\"input\"]]
		var w = c[\"value\"]
		if (typeof(v) == TYPE_BOOL) != (typeof(w) == TYPE_BOOL):
			return false
		match c[\"op\"]:
			\">\":
				if not (v > w):
					return false
			\">=\":
				if not (v >= w):
					return false
			\"<\":
				if not (v < w):
					return false
			\"<=\":
				if not (v <= w):
					return false
			\"==\":
				if not (v == w):
					return false
			\"!=\":
				if not (v != w):
					return false
	return true

# Takes \"as soon as\" arrows that are ready, one after another. At most a few, so two that point at each other can't spin.
func _settle() -> void:
	for _i in 8:
		var t := _first_ready(\"now\")
		if t.is_empty():
			return
		go_to(t[\"to\"], t.get(\"blend\", 0.0))

# A cross fade: a still copy of the old clip sits on top and fades away while the new clip plays.
func _fade_out_copy(seconds: float) -> void:
	var ghost := AnimatedSprite2D.new()
	ghost.sprite_frames = sprite_frames
	ghost.animation = animation
	ghost.frame = frame
	ghost.centered = centered
	ghost.offset = offset
	ghost.flip_h = flip_h
	ghost.flip_v = flip_v
	add_child(ghost)
	var tween := create_tween()
	tween.tween_property(ghost, \"modulate:a\", 0.0, seconds)
	tween.tween_callback(ghost.queue_free)
";

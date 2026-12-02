//! The dock held to what today's TypeScript does, against `native/goldens/dock` (written by `test/native/dock.gen.test.ts`).
//!
//! Window ids and workspace ids come from the clock, so the goldens name them F1, F2... and U1, U2... in the order they first show
//! up; `Names` does the same renaming to what this code makes, and turns a name a script uses back into the real id.

use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use super::back::*;
use super::drag::*;
use super::fit::*;
use super::info::{self, Info};
use super::lock::*;
use super::model::*;
use super::state::*;

fn gold(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/dock").join(name);
    let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    if name.ends_with(".gz") {
        let mut s = String::new();
        flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut s).unwrap();
        serde_json::from_str(&s).unwrap()
    } else {
        serde_json::from_slice(&bytes).unwrap()
    }
}

/// The first difference between two JSON values (numbers compared as numbers), or None when they are the same.
fn diff(a: &Value, b: &Value, path: &str) -> Option<String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => (x.as_f64() != y.as_f64()).then(|| format!("{path}: {x} vs {y}")),
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{path}: {} items vs {}", x.len(), y.len()));
            }
            x.iter().zip(y).enumerate().find_map(|(i, (p, q))| diff(p, q, &format!("{path}[{i}]")))
        }
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys() {
                if !y.contains_key(k) {
                    return Some(format!("{path}.{k}: only in the first"));
                }
            }
            for k in y.keys() {
                if !x.contains_key(k) {
                    return Some(format!("{path}.{k}: only in the second"));
                }
            }
            x.iter().find_map(|(k, p)| diff(p, &y[k], &format!("{path}.{k}")))
        }
        _ => (a != b).then(|| format!("{path}: {a} vs {b}")),
    }
}

fn same(got: &Value, want: &Value, what: &str) {
    if let Some(d) = diff(got, want, "") {
        panic!("{what}: {d}\n got:  {}\n want: {}", short(got), short(want));
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 1500 { format!("{}...", &s[..1500]) } else { s }
}

fn is_float_id(s: &str) -> bool {
    s.len() > 2 && s.starts_with("fl") && s[2..].chars().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
}
fn is_ws_id(s: &str) -> bool {
    s.len() > 2 && s.starts_with("u-") && s[2..].chars().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
}

#[derive(Default)]
struct Names {
    float: Vec<(String, String)>,
    ws: Vec<(String, String)>,
}

impl Names {
    fn scan(&mut self, v: &Value) {
        match v {
            Value::Array(a) => a.iter().for_each(|x| self.scan(x)),
            Value::Object(o) => {
                if let Some(Value::Array(fs)) = o.get("floats") {
                    for f in fs {
                        if let Some(id) = f.get("id").and_then(Value::as_str) {
                            if is_float_id(id) && !self.float.iter().any(|(r, _)| r == id) {
                                self.float.push((id.to_string(), format!("F{}", self.float.len() + 1)));
                            }
                        }
                    }
                }
                for key in ["id", "workspaceId"] {
                    if let Some(id) = o.get(key).and_then(Value::as_str) {
                        if is_ws_id(id) && !self.ws.iter().any(|(r, _)| r == id) {
                            self.ws.push((id.to_string(), format!("U{}", self.ws.len() + 1)));
                        }
                    }
                }
                o.values().for_each(|x| self.scan(x));
            }
            _ => {}
        }
    }

    fn canon(&mut self, v: &Value) -> Value {
        self.scan(v);
        self.walk(v, true)
    }

    fn walk(&self, v: &Value, to_short: bool) -> Value {
        match v {
            Value::String(s) => {
                let table = self.float.iter().chain(self.ws.iter());
                let hit = if to_short { table.clone().find(|(r, _)| r == s).map(|(_, c)| c.clone()) } else { table.clone().find(|(_, c)| c == s).map(|(r, _)| r.clone()) };
                Value::String(hit.unwrap_or_else(|| s.clone()))
            }
            Value::Array(a) => Value::Array(a.iter().map(|x| self.walk(x, to_short)).collect()),
            Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), self.walk(x, to_short))).collect()),
            _ => v.clone(),
        }
    }

    fn real(&self, v: &Value) -> Value {
        self.walk(v, false)
    }
}

fn metas(v: &Value) -> Vec<PanelMeta> {
    v.as_array().unwrap().iter().map(|p| PanelMeta { id: p["id"].as_str().unwrap().into(), zone: Zone::parse(p["zone"].as_str().unwrap()).unwrap(), starts_away: p["startsAway"] == true }).collect()
}

fn zone(v: &Value) -> Zone {
    Zone::parse(v.as_str().unwrap()).unwrap_or_else(|| panic!("zone {v}"))
}
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_else(|| panic!("string {v}"))
}
fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("number {v}"))
}
fn opt_f(v: &Value) -> Option<f64> {
    v.as_f64()
}
fn id64(v: &Value) -> Option<i64> {
    v.as_f64().map(|x| x as i64)
}
fn pt(v: &Value) -> Option<(f64, f64)> {
    v.as_object().map(|_| (f(&v["x"]), f(&v["y"])))
}

// ---------------------------------------------------------------- the constants

#[test]
fn constants_match() {
    let m = gold("model.json.gz");
    let c = &m["consts"];
    for z in ZONES {
        assert_eq!(c["DEFAULT_SIZE"][z.name()].as_f64().unwrap(), z.default_size());
        assert_eq!(c["MIN_SIZE"][z.name()].as_f64().unwrap(), z.min_size());
        assert_eq!(c["MAX_SIZE"][z.name()].as_f64().unwrap(), z.max_size());
    }
    assert_eq!((f(&c["FLOAT_MIN"]["w"]), f(&c["FLOAT_MIN"]["h"])), FLOAT_MIN);
    assert_eq!((f(&c["FLOAT_DEFAULT"]["w"]), f(&c["FLOAT_DEFAULT"]["h"])), FLOAT_DEFAULT);
    assert_eq!(f(&c["MAX_SAVED"]) as usize, MAX_SAVED);
    assert_eq!(f(&c["MAX_GROUPS"]) as usize, MAX_GROUPS);
    assert_eq!(f(&c["MIN_SHARE"]), MIN_SHARE);
    let groups: Vec<&str> = c["RAIL_GROUPS"].as_array().unwrap().iter().map(|g| g.as_str().unwrap()).collect();
    assert_eq!(groups, RAIL_GROUPS);
    assert_eq!(c["START_RAIL_AT"], json!({ "library": "more" }));
    let hidden: Vec<&str> = c["PIXEL_HIDDEN"].as_array().unwrap().iter().map(|g| g.as_str().unwrap()).collect();
    assert_eq!(hidden, PIXEL_HIDDEN);
    let tools: Vec<&str> = c["PIXEL_TOOLS"].as_array().unwrap().iter().map(|g| g.as_str().unwrap()).collect();
    assert_eq!(tools, PIXEL_TOOLS);
    for x in m["clampSize"].as_array().unwrap() {
        assert_eq!(clamp_size(zone(&x["zone"]), f(&x["n"])), f(&x["out"]), "clampSize {x}");
    }
    for x in m["names"].as_array().unwrap() {
        let v = &x["v"];
        assert_eq!(clean_name(Some(v), 40), s(&x["out"]), "cleanName {v}");
    }
}

// ---------------------------------------------------------------- tidying and questions

#[test]
fn normalise_matches_dock_model_ts() {
    let m = gold("model.json.gz");
    let mut ids = IdGen::fixed(0);
    let mut names = Names::default();
    for c in m["normalise"].as_array().unwrap() {
        let out = names.canon(&normalise_layout(&c["raw"], &mut ids).to_json());
        same(&out, &c["out"], &format!("normaliseLayout {}", short(&c["raw"])));
    }
}

#[test]
fn saved_workspaces_match() {
    let m = gold("model.json.gz");
    let mut ids = IdGen::fixed(0);
    let mut names = Names::default();
    for c in m["sanitizeWorkspace"].as_array().unwrap() {
        let out = sanitize_workspace(&c["raw"], &mut ids).map(|w| w.to_json()).unwrap_or(Value::Null);
        let out = names.canon(&out);
        same(&out, &c["out"], &format!("sanitizeWorkspace {}", short(&c["raw"])));
    }
    for c in m["sanitizeWorkspaces"].as_array().unwrap() {
        let out = Value::Array(sanitize_workspaces(&c["raw"], &mut ids).iter().map(Workspace::to_json).collect());
        same(&names.canon(&out), &c["out"], "sanitizeWorkspaces");
    }
}

#[test]
fn builtin_workspaces_match() {
    let m = gold("model.json.gz");
    let mut names = Names::default();
    for c in m["builtin"].as_array().unwrap() {
        let out = Value::Array(builtin_workspaces(&metas(&c["panels"])).iter().map(Workspace::to_json).collect());
        same(&names.canon(&out), &c["out"], "builtinWorkspaces");
    }
}

#[test]
fn reconcile_matches() {
    let m = gold("model.json.gz");
    let mut ids = IdGen::fixed(0);
    let mut names = Names::default();
    for c in m["reconcile"].as_array().unwrap() {
        let out = reconcile_value(&c["layout"], &metas(&c["panels"]), &mut ids).to_json();
        same(&names.canon(&out), &c["out"], &format!("reconcile {}", short(&c["layout"])));
    }
}

#[test]
fn questions_about_a_layout_match() {
    let m = gold("model.json.gz");
    let is_sect = |id: &str| Info::load().is_section(id) || id == "sect-x";
    for q in m["queries"].as_array().unwrap() {
        let l = Layout::from_json(&q["layout"]);
        let strs = |v: Vec<String>| json!(v);
        same(&strs(placed_ids(&l)), &q["placed"], "placedIds");
        assert_eq!(tools_home(&l).name(), s(&q["tools_home"]));
        for (i, z) in ZONES.iter().enumerate() {
            same(&strs(zone_tabs(&l[*z])), &q["zone_tabs"][i], "zoneTabs");
            same(&json!(shares_of(&l[*z])), &q["shares"][i], "sharesOf");
            assert_eq!(group_count(&l[*z]) as f64, f(&q["counts"][i]));
        }
        for (i, fw) in l.floats.iter().enumerate() {
            assert_eq!(float_title(&l, fw, &|id| format!("T:{id}")), s(&q["titles"][i]));
        }
        for e in q["each"].as_array().unwrap() {
            let id = s(&e["id"]);
            let at = locate(&l, id);
            let got = match &at {
                None => Value::Null,
                Some(Place::Zone { zone, group }) => match group {
                    Some(g) => json!({ "zone": zone.name(), "group": g }),
                    None => json!({ "zone": zone.name() }),
                },
                Some(Place::Float(fid)) => json!({ "float": fid }),
            };
            same(&got, &e["locate"], &format!("locate {id}"));
            assert_eq!(is_front(&l, id), e["isFront"] == true, "isFront {id}");
            assert_eq!(covered_by(&l, id, &is_sect), e["covered"].as_str().map(str::to_string), "coveredBy {id}");
            assert_eq!(is_placed(&l, id), e["placed"] == true);
            assert_eq!(at.as_ref().map(|a| group_tabs(&l, a)), e["tabs"].as_array().map(|a| a.iter().map(|x| s(x).to_string()).collect::<Vec<_>>()));
            assert_eq!(name_of(&l, id, &format!("T:{id}")), s(&e["name"]));
            let active = match &at {
                Some(Place::Zone { zone, group }) => active_of_group(&l, *zone, *group),
                _ => None,
            };
            assert_eq!(active.as_deref(), e["active"].as_str(), "activeOfGroup {id}");
        }
    }
}

#[test]
fn boxes_and_words_match() {
    let m = gold("model.json.gz");
    for c in m["boxes"].as_array().unwrap() {
        let b = (f(&c["b"]["x"]), f(&c["b"]["y"]), f(&c["b"]["w"]), f(&c["b"]["h"]));
        let win = (f(&c["win"]["w"]), f(&c["win"]["h"]));
        let tup = |v: &Value| (f(&v["x"]), f(&v["y"]), f(&v["w"]), f(&v["h"]));
        assert_eq!(clamp_box(b, win), tup(&c["clampBox"]), "clampBox {c}");
        let at = &c["at"];
        let (w, h) = (opt_f(&at["w"]), opt_f(&at["h"]));
        assert_eq!(new_box(f(&at["x"]), f(&at["y"]), w, h, Some(win)), tup(&c["newBox"]), "newBox {c}");
        assert_eq!(new_box(f(&at["x"]), f(&at["y"]), w, h, None), tup(&c["newBoxNoWin"]), "newBox no screen {c}");
    }
    for c in m["dropWords"].as_array().unwrap() {
        let t = DropTarget::from_json(&c["t"]);
        let got = drop_words(t.as_ref(), &|z| format!("Z:{}", z.name()), &|id| format!("W:{id}"));
        assert_eq!(got, s(&c["out"]));
    }
}

#[test]
fn renaming_matches() {
    let m = gold("model.json.gz");
    for c in m["rename"].as_array().unwrap() {
        let l = Layout::from_json(&c["layout"]);
        same(&rename_panel_in(&l, s(&c["id"]), s(&c["name"])).to_json(), &c["panel"], "renamePanelIn");
        same(&rename_float_in(&l, s(&c["floatId"]), s(&c["name"])).to_json(), &c["float"], "renameFloatIn");
    }
}

// ---------------------------------------------------------------- the dock's own calls, scripted

fn exec(m: &mut DockModel, names: &Names, op: &str, args: &Value, info: &Info) -> Value {
    let a = names.real(args);
    let ret_box = |r: Option<(f64, f64)>| r.map(|(w, h)| json!({ "w": js_n(w), "h": js_n(h) })).unwrap_or(Value::Null);
    match op {
        "placePanel" => m.place_panel(s(&a["id"]), &DropTarget::from_json(&a["to"]).unwrap()),
        "movePanel" => m.move_panel(s(&a["id"]), zone(&a["zone"]), id64(&a["index"])),
        "floatPanel" => m.float_panel(s(&a["id"]), pt(&a["at"])),
        "floatPlacement" => m.float_placement(s(&a["id"]), f(&a["box"]["x"]), f(&a["box"]["y"]), f(&a["box"]["w"]), f(&a["box"]["h"])),
        "moveFloatTo" => m.move_float_to(s(&a["floatId"]), &DropTarget::from_json(&a["to"]).unwrap()),
        "dockFloatBack" => m.dock_float_back(s(&a["floatId"])),
        "dockEverythingBack" => m.dock_everything_back(),
        "closeFloatWindow" => m.close_float_window(s(&a["floatId"])),
        "raiseFloatWindow" => m.raise_float_window(s(&a["floatId"])),
        "setFloatWindowBox" => m.set_float_window_box(s(&a["floatId"]), opt_f(&a["box"]["x"]), opt_f(&a["box"]["y"]), opt_f(&a["box"]["w"]), opt_f(&a["box"]["h"]), a["persist"] == true),
        "resizeFloatBy" => return ret_box(m.resize_float_by(s(&a["floatId"]), f(&a["dw"]), f(&a["dh"]))),
        "resetFloatSize" => return ret_box(m.reset_float_size(s(&a["floatId"]))),
        "setActive" => m.set_active(zone(&a["zone"]), s(&a["id"])),
        "setFloatActive" => m.set_float_active(s(&a["floatId"]), s(&a["id"])),
        "resizeZone" => m.resize_zone(zone(&a["zone"]), f(&a["size"]), true),
        "toggleCollapsed" => m.toggle_collapsed(zone(&a["zone"]), a["to"].as_bool()),
        "setGroupSplit" => m.set_group_split(zone(&a["zone"]), f(&a["boundary"]) as i64, f(&a["first"]), true),
        "nudgeGroupSplit" => m.nudge_group_split(zone(&a["zone"]), f(&a["boundary"]) as i64, f(&a["by"])),
        "evenGroupSplit" => m.even_group_split(zone(&a["zone"]), f(&a["boundary"]) as i64),
        "joinGroup" => m.join_group(zone(&a["zone"]), f(&a["group"]) as i64),
        "joinGroups" => m.join_groups(zone(&a["zone"])),
        "stackPanelsIn" => m.stack_panels_in(s(&a["top"]), s(&a["bottom"]), a["zone"].as_str().map_or(Zone::Right, |_| zone(&a["zone"])), opt_f(&a["topShare"]).unwrap_or(0.4)),
        "hidePanel" => m.hide_panel(s(&a["id"])),
        "showPanel" => m.show_panel(s(&a["id"])),
        "showPanelGently" => return m.show_panel_gently(s(&a["id"]), &|id| info.is_section(id)).map(Value::from).unwrap_or(Value::Null),
        "togglePanel" => m.toggle_panel(s(&a["id"])),
        "renamePanel" => m.rename_panel(s(&a["id"]), s(&a["name"])),
        "renameFloat" => m.rename_float(s(&a["floatId"]), s(&a["name"])),
        "placeTools" => m.place_tools(ToolsPlace::parse(s(&a["place"])).unwrap(), pt(&a["at"]), a["persist"] != false),
        "applyWorkspace" => return Value::Bool(m.apply_workspace(s(&a["id"]))),
        "saveWorkspace" => return m.save_workspace(s(&a["name"])).map(|w| w.to_json()).unwrap_or(Value::Null),
        "deleteWorkspace" => m.delete_workspace(s(&a["id"])),
        "renameWorkspace" => m.rename_workspace(s(&a["id"]), s(&a["name"])),
        "moveWorkspace" => m.move_workspace(s(&a["id"]), f(&a["to"]) as i64),
        "setLock" => m.set_lock(LockKind::parse(s(&a["kind"])).unwrap(), a["on"] == true),
        "resetLayout" => m.reset_layout(),
        "freshSync" => {
            m.state = DockState { layout: empty_layout(), fresh: Some(true), workspace_id: s(&a["workspaceId"]).into(), user: vec![], rails: None, rail_widths: None, locks: None, menus: None };
            m.sync_panels();
        }
        "sync" => m.sync_panels(),
        other => panic!("no step {other}"),
    }
    Value::Null
}

fn js_n(x: f64) -> Value {
    fl_format::load::js::n(x)
}

#[test]
fn scripted_runs_match_dock_ts() {
    let g = gold("state.json.gz");
    let panels = metas(&g["panels"]);
    let info = Info::load();
    let win = (f(&g["win"]["w"]), f(&g["win"]["h"]));
    let mut steps = 0;
    for (n, run) in g["runs"].as_array().unwrap().iter().enumerate() {
        let mut names = Names::default();
        let mut m = DockModel::new(panels.clone(), IdGen::fixed(0));
        m.win = Some(win);
        m.reset_dock();
        // The runs start from one of the built-in workspaces; the last one starts as the tests do.
        let first = run["start"]["workspaceId"].as_str().unwrap();
        if n + 1 < g["runs"].as_array().unwrap().len() {
            m.apply_workspace(first);
        }
        same(&names.canon(&m.state.to_json()), &run["start"], &format!("run {n} start"));
        for (i, step) in run["steps"].as_array().unwrap().iter().enumerate() {
            let op = s(&step["op"]);
            let ret = exec(&mut m, &names, op, &step["args"], &info);
            let state = names.canon(&m.state.to_json());
            let what = format!("run {n} step {i} {op} {}", short(&step["args"]));
            same(&state, &step["state"], &what);
            let ret = names.canon(&ret);
            same(&ret, &step["ret"], &format!("{what} (what it gave back)"));
            steps += 1;
        }
    }
    assert!(steps > 1500, "{steps} steps");
}

// ---------------------------------------------------------------- put the panels back, locks, fit

#[test]
fn putting_the_panels_back_matches() {
    let g = gold("back.json.gz");
    let mut names = Names::default();
    for c in g.as_array().unwrap() {
        let current = Layout::from_json(&c["current"]);
        let target = Layout::from_json(&c["target"]);
        let w = WindowsBack::parse(s(&c["windows"])).unwrap();
        same(&names.canon(&panels_back_layout(&current, &target, w).to_json()), &c["back"], "panelsBackLayout");
        assert_eq!(panels_differ(&current, &target, w), c["differ"] == true, "panelsDiffer");
        assert_eq!(panels_signature(&current), s(&c["signature"]), "panelsSignature");
        same(&names.canon(&panels_restored(&current, &target).to_json()), &c["restored"], "panelsRestored");
        let mut away: Vec<String> = in_windows(&current).into_iter().collect();
        away.sort();
        let mut want: Vec<String> = c["inWindows"].as_array().unwrap().iter().map(|x| s(x).to_string()).collect();
        want.sort();
        assert_eq!(away, want);
    }
}

fn locks_json(l: Option<Locks>) -> Value {
    l.map(|l| l.to_json()).unwrap_or(Value::Null)
}
fn locks_in(v: &Value) -> Option<Locks> {
    Locks::clean(Some(v), false)
}

#[test]
fn locks_match() {
    let g = gold("lock.json");
    for c in g["cleanLocks"].as_array().unwrap() {
        same(&locks_json(Locks::clean(Some(&c["raw"]), false)), &c["all"], "cleanLocks");
        same(&locks_json(Locks::clean(Some(&c["raw"]), true)), &c["onlyLocked"], "cleanLocks only locked");
    }
    for c in g["sanitizeLockMap"].as_array().unwrap() {
        let out = Value::Object(sanitize_lock_map(&c["raw"]).into_iter().map(|(k, v)| (k, v.to_json())).collect());
        same(&out, &c["out"], "sanitizeLockMap");
    }
    for c in g["savedLocks"].as_array().unwrap() {
        same(&locks_json(saved_locks(locks_in(&c["raw"]).as_ref())), &c["out"], &format!("savedLocks {}", c["raw"]));
    }
    for c in g["merge"].as_array().unwrap() {
        let m = merge_locks(locks_in(&c["brought"]).as_ref(), locks_in(&c["own"]).as_ref());
        same(&m.to_json(), &c["out"], "mergeLocks");
        assert_eq!(is_locked_in(Some(&m), LockKind::Tools), c["tools"] == true);
        assert_eq!(is_locked_in(Some(&m), LockKind::Panels), c["panels"] == true);
    }
    for c in g["withLock"].as_array().unwrap() {
        let out = with_lock(locks_in(&c["own"]).as_ref(), locks_in(&c["brought"]).as_ref(), LockKind::parse(s(&c["kind"])).unwrap(), c["on"] == true);
        same(&locks_json(out), &c["out"], &format!("withLock {c}"));
    }
    for c in g["reasons"].as_array().unwrap() {
        assert_eq!(locked_reason(LockKind::parse(s(&c["kind"])).unwrap(), Doing::parse(s(&c["doing"])).unwrap()), s(&c["out"]));
    }
    for c in g["why"].as_array().unwrap() {
        assert_eq!(locked_why(LockKind::parse(s(&c["kind"])).unwrap()), s(&c["out"]));
    }
    for c in g["accidental"].as_array().unwrap() {
        assert_eq!(looks_accidental(f(&c["ms"]), f(&c["px"])), c["out"] == true, "looksAccidental {c}");
    }
}

fn fit_zone(v: &Value) -> FitZone {
    FitZone { present: v["present"] == true, min: f(&v["min"]), folded: f(&v["folded"]) }
}

#[test]
fn fitting_matches() {
    let g = gold("fit.json.gz");
    assert_eq!((f(&g["CANVAS_LEAST"]["x"]), f(&g["CANVAS_LEAST"]["y"])), CANVAS_LEAST);
    let named: Vec<&str> = g["NAMED_PANELS"].as_array().unwrap().iter().map(|x| s(x)).collect();
    assert_eq!(named, NAMED_PANELS);
    for c in g["folds"].as_array().unwrap() {
        let was = if c["was"].is_null() { Folds::default() } else { Folds { start: c["was"]["start"] == true, end: c["was"]["end"] == true } };
        let out = folds_for(f(&c["room"]), f(&c["other"]), f(&c["least"]), fit_zone(&c["start"]), fit_zone(&c["end"]), was);
        assert_eq!(out, Folds { start: c["out"]["start"] == true, end: c["out"]["end"] == true }, "foldsFor {c}");
    }
    let nums = |v: &Value| -> Vec<f64> { v.as_array().unwrap().iter().map(f).collect() };
    let idx = |v: &Value| -> Vec<usize> { v.as_array().unwrap().iter().map(|x| f(x) as usize).collect() };
    for c in g["tabs"].as_array().unwrap() {
        let i = &c["input"];
        let (full, icon) = (nums(&i["full"]), nums(&i["icon"]));
        let pinned: Vec<i64> = i["pinned"].as_array().map(|a| a.iter().map(|x| f(x) as i64).collect()).unwrap_or_default();
        let out = fit_tabs(&TabFitInput { avail: f(&i["avail"]), gap: f(&i["gap"]), full: &full, icon: &icon, active: f(&i["active"]) as usize, more: f(&i["more"]), pinned: &pinned });
        let mode = match out.mode {
            FitMode::Full => "full",
            FitMode::Compact => "compact",
            FitMode::Overflow => "overflow",
        };
        assert_eq!(mode, s(&c["out"]["mode"]), "fitTabs {c}");
        assert_eq!(out.shown, idx(&c["out"]["shown"]), "shown {c}");
        assert_eq!(out.hidden, idx(&c["out"]["hidden"]), "hidden {c}");
        assert_eq!(out.named, idx(&c["out"]["named"]), "named {c}");
    }
}

// ---------------------------------------------------------------- dragging

fn rect(v: &Value) -> Rect {
    Rect { left: f(&v["left"]), top: f(&v["top"]), right: f(&v["right"]), bottom: f(&v["bottom"]) }
}

fn place_at(v: &Value) -> PlaceAt {
    match v.get("float").and_then(Value::as_str) {
        Some(id) => PlaceAt::Float(id.into()),
        None => PlaceAt::Zone { zone: zone(&v["zone"]), group: v["group"].as_f64().map(|g| g as usize) },
    }
}

fn strip_in(v: &Value) -> StripInfo {
    StripInfo { at: place_at(&v["at"]), tabs: v["tabs"].as_array().unwrap().iter().map(|x| s(x).to_string()).collect(), vertical: v["vertical"] == true, drawn: v["drawn"].as_array().unwrap().iter().map(|d| (s(&d["id"]).to_string(), rect(&d["rect"]))).collect() }
}

fn area_in(v: &Value) -> AreaInfo {
    AreaInfo { at: place_at(&v["at"]), group: v["group"].as_f64().map(|x| x as usize), groups: v["groups"].as_f64().map(|x| x as usize), across: v["across"] == true, rect: rect(&v["rect"]), strip_rect: v.get("stripRect").map(rect) }
}

fn hit_el(v: &Value) -> HitEl {
    HitEl { in_float: v["inFloat"].as_str().map(str::to_string), edge: v["edge"].as_str().and_then(Zone::parse), strip: v.get("strip").map(strip_in), area: v.get("area").map(area_in) }
}

#[test]
fn drop_maths_match_dock_drag_ts() {
    let g = gold("drag.json.gz");
    for c in g["target"].as_array().unwrap() {
        let els: Vec<HitEl> = c["els"].as_array().unwrap().iter().map(hit_el).collect();
        let hit = if c["hit"].is_null() { Hit::default() } else { Hit { edges: c["hit"]["edges"] == true, strips: c["hit"]["strips"] == true, areas: c["hit"]["areas"] == true, exclude: c["hit"]["exclude"].as_str() } };
        let out = target_at_els(&els, f(&c["x"]), f(&c["y"]), hit);
        same(&out.to_json(), &c["out"], &format!("targetAt {}", short(c)));
    }
    for c in g["dropIdx"].as_array().unwrap() {
        let t = DropTarget::from_json(&c["target"]);
        let at = place_at(&c["at"]);
        let t = if c["none"] == true { None } else { t };
        let got = drop_index_for(t.as_ref(), &at, f(&c["len"]) as usize);
        assert_eq!(got, id64(&c["index"]), "dropIndexFor {c}");
        if let PlaceAt::Zone { zone, group } = &at {
            let got = split_for(t.as_ref(), *zone, *group).map(Split::name);
            assert_eq!(got, c["split"].as_str(), "splitFor {c}");
        }
    }
    let mut names = Names::default();
    let panels = metas(&gold("state.json.gz")["panels"]);
    let _ = panels;
    for c in g["notes"].as_array().unwrap() {
        let layout = Layout::from_json(&c["layout"]);
        let st = &c["state"];
        let d = DragState {
            kind: match s(&st["kind"]) {
                "group" => DragKind::Group,
                "tools" => DragKind::Tools,
                _ => DragKind::Panel,
            },
            panels: vec!["x".into()],
            label: "X".into(),
            x: 1.0,
            y: 2.0,
            target: DropTarget::from_json(&st["target"]),
            tools_at: None,
        };
        // The real panel titles: a panel's own name, else its title (the Electron dock asks the registry; here the id stands in).
        let titles = gold("state.json.gz");
        let _ = &titles;
        let got = drop_note(&d, &layout, &|id| name_of(&layout, id, &real_title(id)));
        let _ = &mut names;
        assert_eq!(got, s(&c["out"]), "dropNote {c}");
    }
    for c in g["clamp"].as_array().unwrap() {
        let (x, y) = clamp_pos_in(f(&c["x"]), f(&c["y"]), f(&c["w"]), (f(&c["win"]["w"]), f(&c["win"]["h"])));
        assert_eq!((x, y), (f(&c["out"]["x"]), f(&c["out"]["y"])), "clampPosIn {c}");
    }
    for c in g["resize"].as_array().unwrap() {
        let fw = FloatWin { id: "x".into(), name: None, tabs: vec![], active: None, x: f(&c["f"]["x"]), y: f(&c["f"]["y"]), w: f(&c["f"]["w"]), h: f(&c["f"]["h"]), back: None };
        let (x, y, w, h) = resized_box(&fw, s(&c["edge"]), f(&c["dx"]), f(&c["dy"]), (f(&c["win"]["w"]), f(&c["win"]["h"])));
        let o = &c["out"];
        assert_eq!((x, y, w, h), (f(&o["x"]), f(&o["y"]), f(&o["w"]), f(&o["h"])), "resizedBox {c}");
    }
    for c in g["strips"].as_array().unwrap() {
        assert_eq!(index_in_strip(&strip_in(&c["strip"]), f(&c["x"]), f(&c["y"])) as f64, f(&c["out"]), "indexInStrip {c}");
    }
    for c in g["splits"].as_array().unwrap() {
        let a = area_in(&c["area"]);
        let t = &c["t"];
        let out = split_hit(&a, zone(&t["zone"]), t["group"].as_f64().map(|x| x as usize), f(&c["x"]), f(&c["y"]));
        same(&out.to_json(), &c["out"], &format!("splitHit {c}"));
    }
    for z in ZONES {
        assert_eq!(zone_words(z), s(&g["ZONE_WORDS"][z.name()]));
        assert_eq!(zone_name(z), s(&g["ZONE_NAMES"][z.name()]));
        assert_eq!(split_words(z, Split::Before), s(&g["SPLIT_WORDS"][z.name()]["before"]));
        assert_eq!(split_words(z, Split::After), s(&g["SPLIT_WORDS"][z.name()]["after"]));
    }
}

/// A panel's registered title, for the words a drag chip says.
fn real_title(id: &str) -> String {
    let cat = super::super::shell::data::gunzip_json(super::super::shell::data::CATALOGUE);
    cat["panels"].as_array().unwrap().iter().find(|p| p["id"] == id).and_then(|p| p["title"].as_str()).unwrap_or(id).to_string()
}

// ---------------------------------------------------------------- what each panel is

#[test]
fn panel_info_matches_panel_info_ts() {
    let g = gold("info.json.gz");
    let table = Info::load();
    for (id, name) in info::GROUP_NAMES {
        assert_eq!(s(&g["GROUP_NAMES"][id]), name);
    }
    let cat = super::super::shell::data::gunzip_json(super::super::shell::data::CATALOGUE);
    let title_of = |id: &str| -> String { cat["panels"].as_array().unwrap().iter().find(|p| p["id"] == id).and_then(|p| p["title"].as_str()).map(str::to_string).unwrap_or_else(|| if id == "plugin-thing" { "A thing".into() } else { "Nope".into() }) };
    for c in g["panels"].as_array().unwrap() {
        let id = s(&c["id"]);
        let title = title_of(id);
        let i = table.info_for(id, &title);
        assert_eq!(i.blurb, s(&c["info"]["blurb"]), "blurb {id}");
        assert_eq!(i.group, s(&c["info"]["group"]), "group {id}");
        assert_eq!(table.short_name(id, &title), s(&c["short"]), "short {id}");
        assert_eq!(table.is_section(id), c["isSection"] == true, "section {id}");
        assert_eq!(table.when_shown(id).as_deref(), c["when"].as_str(), "whenShown {id}");
    }
    for c in g["match"].as_array().unwrap() {
        let id = s(&c["id"]);
        assert_eq!(table.match_panel(id, &title_of(id), s(&c["q"])), c["out"] == true, "matchPanel {c}");
    }
    for c in g["splitZone"].as_array().unwrap() {
        let tabs: Vec<String> = c["tabs"].as_array().unwrap().iter().map(|x| s(x).to_string()).collect();
        let (sections, rail) = table.split_zone(&tabs, c["merge"] == true);
        same(&json!({ "sections": sections, "rail": rail }), &c["out"], "splitZone");
    }
    for c in g["railGroups"].as_array().unwrap() {
        let tabs: Vec<String> = c["tabs"].as_array().unwrap().iter().map(|x| s(x).to_string()).collect();
        let out: Vec<Value> = table.rail_groups(&tabs, &|id| table.group_of(id)).into_iter().map(|(g, ids)| json!({ "group": g, "ids": ids })).collect();
        same(&Value::Array(out), &c["out"], "railGroups");
    }
    for c in g["groupWord"].as_array().unwrap() {
        assert_eq!(info::group_word(f(&c["index"]) as usize, f(&c["count"]) as usize), s(&c["out"]));
    }
    for c in g["plan"].as_array().unwrap() {
        let groups: Vec<(Vec<String>, Option<String>)> = c["groups"].as_array().unwrap().iter().map(|g| (g["tabs"].as_array().unwrap().iter().map(|x| s(x).to_string()).collect(), g["active"].as_str().map(str::to_string))).collect();
        let rail_at: Option<std::collections::BTreeMap<String, String>> = c["railAt"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), s(v).to_string())).collect());
        let out: Vec<Value> = info::plan_right(&table, &groups, c["merge"] == true, rail_at.as_ref())
            .into_iter()
            .map(|p| json!({ "index": p.index, "tabs": p.tabs, "sections": p.sections, "places": p.places.into_iter().map(|(g, ids)| json!({ "group": g, "ids": ids })).collect::<Vec<_>>(), "active": p.active, "onProps": p.on_props }))
            .collect();
        same(&Value::Array(out), &c["out"], "planRight");
    }
    let _ = HashMap::<u8, u8>::new();
    let _: Map<String, Value> = Map::new();
}

#[test]
fn a_tutorial_step_gets_its_panels_back_in_view() {
    let g = gold("state.json.gz");
    let mut m = DockModel::new(metas(&g["panels"]), IdGen::fixed(0));
    m.reset_dock();
    m.hide_panel("colors");
    assert!(!m.is_visible("colors"));
    m.reveal(&["colors", "no-such-panel"]);
    assert!(m.is_visible("colors"), "a panel put away comes back");
    assert_eq!(m.reveal, vec!["colors".to_string()], "only real panels are asked for, once the dock draws");
}

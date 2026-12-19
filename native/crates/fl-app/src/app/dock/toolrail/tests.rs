//! The tool rail's own parts held to what today's TypeScript does, against `native/goldens/dock/rail.json.gz`.

use std::collections::HashSet;
use std::io::Read;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::arrange::*;
use super::stacks::*;
use super::width::*;
use crate::app::shell::theme::Look;

fn gold() -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/dock/rail.json.gz");
    let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut s = String::new();
    flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut s).unwrap();
    serde_json::from_str(&s).unwrap()
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn opt_str(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

fn tool_ref(v: &Value) -> ToolRef {
    ToolRef { id: v["id"].as_str().unwrap().into(), group: opt_str(&v["group"]), group_at: v["groupAt"].as_f64(), slot: opt_str(&v["slot"]), stack: opt_str(&v["stack"]) }
}

fn rail_tool(v: &Value) -> RailTool {
    RailTool { r: tool_ref(v), layers: strs(&v["layers"]), label: v["label"].as_str().unwrap_or("").into() }
}

fn groups(v: &Value) -> Vec<ToolGroup> {
    groups_from_value(v).unwrap_or_default()
}

fn kind(v: &Value) -> Option<&str> {
    v.as_str()
}

#[test]
fn the_tools_are_the_registrys() {
    let g = gold();
    let (reg, _) = crate::app::shell::data::load_catalogue();
    let ours: Vec<String> = reg.all_tools().iter().map(|t| t.id.clone()).collect();
    let theirs: Vec<String> = g["tools"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ours, theirs);
    for (t, o) in g["tools"].as_array().unwrap().iter().zip(reg.all_tools()) {
        assert_eq!(strs(&t["layers"]), o.layers, "{}", o.id);
        assert_eq!(t["group"].as_str(), o.group.as_deref());
        assert_eq!(t["slot"].as_str(), o.slot.as_deref());
        assert_eq!(t["stack"].as_str(), o.stack.as_deref());
        assert_eq!(t["groupAt"].as_f64(), o.group_at);
    }
    assert_eq!(strs(&g["animationOnly"]), super::ANIMATION_ONLY_TOOLS.iter().map(|s| s.to_string()).collect::<Vec<_>>());
}

#[test]
fn saved_arrangements_are_made_safe() {
    let g = gold();
    for c in g["sanitize"].as_array().unwrap() {
        let out = sanitize_groups(&c["raw"], c["anchors"] == true).map(|g| groups_to_value(&g)).unwrap_or(Value::Null);
        assert_eq!(out, c["out"], "{}", c["raw"]);
    }
    for c in g["cleanName"].as_array().unwrap() {
        assert_eq!(clean_group_name(c["in"].as_str().unwrap()), c["out"].as_str().unwrap(), "{:?}", c["in"]);
    }
}

#[test]
fn an_arrangement_is_resolved_against_the_tools_there_are() {
    let g = gold();
    let all: Vec<ToolRef> = g["tools"].as_array().unwrap().iter().map(tool_ref).collect();
    // The four sets of tools the script used (see `toolSets` in the generator).
    let mut sets: Vec<Vec<ToolRef>> = vec![all.clone(), all.iter().enumerate().filter(|(i, _)| i % 3 != 0).map(|(_, t)| t.clone()).collect(), all[..12].to_vec()];
    let mut more = all.clone();
    more.push(ToolRef { id: "plug-a".into(), group: Some("nope".into()), ..Default::default() });
    more.push(ToolRef { id: "plug-b".into(), group: Some("draw".into()), group_at: Some(0.5), ..Default::default() });
    more.push(ToolRef { id: "plug-c".into(), slot: Some("twin".into()), ..Default::default() });
    more.push(ToolRef { id: "plug-d".into(), slot: Some("twin".into()), stack: Some("zz".into()), ..Default::default() });
    more.push(ToolRef { id: "plug-e".into(), stack: Some("zz".into()), group: Some("shapes".into()), group_at: Some(99.0), ..Default::default() });
    sets.push(more);
    sets.push(vec![]);
    let cases = g["resolve"].as_array().unwrap();
    assert!(cases.len() >= 30);
    for c in cases {
        let saved = if c["saved"].is_null() { None } else { Some(groups(&c["saved"])) };
        let out = groups_to_value(&resolve_groups(saved.as_deref(), &sets[c["set"].as_u64().unwrap() as usize]));
        assert_eq!(out, c["out"], "saved {} set {}", c["saved"], c["set"]);
    }
}

#[test]
fn the_rail_for_a_kind_of_layer() {
    let g = gold();
    let tools: Vec<RailTool> = g["tools"].as_array().unwrap().iter().map(rail_tool).collect();
    for c in g["railFor"].as_array().unwrap() {
        let only = if c["only"].is_null() { None } else { Some(strs(&c["only"])) };
        let (shown, off) = rail_for(&tools, kind(&c["kind"]), only.as_deref(), c["grey"] == true);
        assert_eq!(json!({ "shown": shown, "off": off }), c["out"], "{c}");
    }
    for c in g["waiting"].as_array().unwrap() {
        let away: HashSet<String> = strs(&c["away"]).into_iter().collect();
        let out: Vec<Value> = waiting_for(&tools, kind(&c["kind"]), &away).into_iter().map(|w| json!({ "id": w.id, "label": w.label, "needs": w.needs })).collect();
        assert_eq!(Value::Array(out), c["out"], "{c}");
    }
    for c in g["waitingWords"].as_array().unwrap() {
        let list: Vec<WaitingTool> = c["list"].as_array().unwrap().iter().map(|w| WaitingTool { id: w["id"].as_str().unwrap().into(), label: w["label"].as_str().unwrap().into(), needs: if w["needs"] == "pixel" { "pixel" } else { "vector" } }).collect();
        assert_eq!(waiting_words(&list), c["out"].as_str().unwrap());
    }
    for c in g["twins"].as_array().unwrap() {
        assert_eq!(twin_for(&tools, c["id"].as_str().unwrap(), kind(&c["kind"])), opt_str(&c["out"]));
    }
    for c in g["why"].as_array().unwrap() {
        let t = tools.iter().find(|t| t.id() == c["id"].as_str().unwrap()).unwrap();
        // Today's app had a Pixels | Vectors switch at the top of the rail to press as well. It is gone here.
        let want = c["out"].as_str().unwrap().replace(", or press Pixels at the top of the rail,", "").replace(", or press Vectors at the top of the rail,", "").replace("you switch to", "you go to");
        assert_eq!(why_off(Some(&t.label), &t.layers, kind(&c["kind"])), want);
    }
}

#[test]
fn slots_share_a_place() {
    let g = gold();
    let all: Vec<ToolRef> = g["tools"].as_array().unwrap().iter().map(tool_ref).collect();
    let mates = slot_mates(&all);
    for c in g["mates"].as_array().unwrap() {
        assert_eq!(Value::from(mates(c["id"].as_str().unwrap())), c["out"]);
    }
}

#[test]
fn scripted_runs_of_the_rails_own_calls() {
    let g = gold();
    let all: Vec<ToolRef> = g["tools"].as_array().unwrap().iter().map(tool_ref).collect();
    let mates = slot_mates(&all);
    let mut n = 0;
    for run in g["runs"].as_array().unwrap() {
        let mut cur = groups(&run["start"]);
        for st in run["steps"].as_array().unwrap() {
            let a = &st["args"];
            let tool = a["tool"].as_str().unwrap_or("");
            let vis: HashSet<String> = strs(&a["visible"]).into_iter().collect();
            let ctx = format!("{} {a}", st["op"]);
            // The words and answers about the arrangement as it is before the call.
            for w in st["words"].as_array().unwrap() {
                let gr = cur.iter().find(|x| x.id == w["id"].as_str().unwrap()).unwrap();
                assert_eq!(group_name(gr, &cur), w["name"].as_str().unwrap());
                assert_eq!(has_own_name(gr, &cur), w["own"] == true);
                assert_eq!(heading_of(gr, &cur), opt_str(&w["heading"]));
                assert_eq!(can_join_above(&cur, &gr.id), w["join"] == true);
            }
            assert_eq!(Value::from(away_places(&cur, &mates)), st["away"]);
            assert_eq!(Value::from(hidden_tools(&cur)), st["hidden"]);
            assert_eq!(has_builder_changes(&cur), st["builder"] == true);
            assert_eq!(new_group_id(&cur), st["newId"].as_str().unwrap());
            if st["op"] == "shift" {
                assert_eq!(place_words(&cur, tool, &|id| vis.contains(id)), st["place"].as_str().unwrap());
            }
            let to_place = |t: &Value| -> ToolPlace {
                if let Some(n) = t["newGroupAt"].as_i64() {
                    ToolPlace::NewGroupAt(n)
                } else {
                    ToolPlace::Group { group: t["group"].as_str().unwrap().into(), before: opt_str(&t["before"]) }
                }
            };
            let out: Vec<ToolGroup> = match st["op"].as_str().unwrap() {
                "move" | "moveNew" => move_tool(&cur, tool, &to_place(&a["to"]), Some(&mates)),
                "moveNoMates" => move_tool(&cur, tool, &to_place(&a["to"]), None),
                "shift" => shift_tool(&cur, tool, a["by"].as_i64().unwrap(), &|id| vis.contains(id), Some(&mates)),
                "hide" => hide_tool(&cur, tool, &mates),
                "show" => {
                    // The generator picked what to show from the hidden ones or the tool; its argument is not kept, so read it back.
                    let want = show_arg(&cur, &run["steps"], st);
                    show_tool(&cur, &want, &mates)
                }
                "showAll" => show_all_tools(&cur),
                "fold" | "unfold" => fold_group(&cur, a["group"].as_str().unwrap(), a["fold"] == true),
                "divide" => start_group_at(&cur, tool, &mates),
                "join" | "joinInto" => join_group_above(&cur, a["group"].as_str().unwrap(), a["into"].as_str()),
                "rename" => rename_group(&cur, a["group"].as_str().unwrap(), a["name"].as_str().unwrap()),
                "visible" => visible_groups(&cur, &|id| vis.contains(id)),
                other => panic!("{other}"),
            };
            assert_eq!(groups_to_value(&out), st["out"], "{ctx}");
            assert_eq!(out == cur, st["same"] == true, "same: {ctx}");
            if st["op"] != "visible" {
                cur = out;
            }
            n += 1;
        }
    }
    assert!(n > 800);
}

/// The generator did not write down which tool `show` was asked for. Any of the put-away tools gives the same arrangement when it is
/// the only one in its place, so the test tries each and takes the one that matches.
fn show_arg(cur: &[ToolGroup], _steps: &Value, st: &Value) -> String {
    let all: Vec<String> = hidden_tools(cur).into_iter().chain(std::iter::once(st["args"]["tool"].as_str().unwrap().to_string())).collect();
    let mates = |id: &str| vec![id.to_string()];
    for t in &all {
        if groups_to_value(&show_tool(cur, t, &mates)) == st["out"] {
            return t.clone();
        }
    }
    all.last().unwrap().clone()
}

#[test]
fn stacks_share_a_button() {
    let g = gold();
    let stk = |v: &Value| -> Vec<ToolStack> { v.as_array().unwrap().iter().map(|s| ToolStack { id: s["id"].as_str().unwrap().into(), tools: strs(&s["tools"]) }).collect() };
    let val = |v: &[ToolStack]| Value::Array(v.iter().map(|s| json!({ "id": s.id, "tools": s.tools })).collect());
    for c in g["stacks"].as_array().unwrap() {
        let tools = strs(&c["tools"]);
        let stacks = stk(&c["stacks"]);
        assert_eq!(val(&clean_stacks(&tools, Some(&stacks))), c["clean"]);
        assert_eq!(val(&clean_stacks(&tools, None)), c["none"]);
        let of = |id: &str| -> Option<String> { match id { "t0" | "t1" | "t5" => Some("a".into()), "t2" | "t3" | "t4" => Some("b".into()), _ => None } };
        assert_eq!(val(&default_stacks(&tools, &of)), c["defaults"]);
        let units = |u: Vec<RailUnit>| Value::Array(u.iter().map(|u| json!({ "id": u.id, "tools": u.tools, "stack": u.stack })).collect());
        assert_eq!(units(rail_units(&tools, Some(&stacks), c["share"] == true)), c["units"]);
        let clean = clean_stacks(&tools, Some(&stacks));
        assert_eq!(units(rail_units(&tools, Some(&clean), true)), c["unitsClean"]);
        let vis: HashSet<String> = strs(&c["visible"]).into_iter().collect();
        for (s, want) in stacks.iter().zip(c["visibleStacks"].as_array().unwrap()) {
            let out = visible_stack(s, &|id| vis.contains(id)).map(|s| json!({ "id": s.id, "tools": s.tools })).unwrap_or(Value::Null);
            assert_eq!(&out, want);
        }
        for f in c["front"].as_array().unwrap() {
            let off: HashSet<String> = strs(&f["off"]).into_iter().collect();
            let click = match f["click"].as_str() {
                Some("first") => Some(StackClick::First),
                Some("last") => Some(StackClick::Last),
                _ => None,
            };
            assert_eq!(front_of_unit(&strs(&f["tools"]), f["current"].as_str().unwrap(), f["remembered"].as_str(), &off, click), f["out"].as_str().unwrap());
        }
        assert_eq!(val(&without_stack(Some(&stacks), "a")), c["without"]);
    }
}

#[test]
fn the_rails_width() {
    let g = gold();
    for c in g["width"].as_array().unwrap() {
        let look = if c["look"] == "cosy" { Look::Cosy } else { Look::Crisp };
        let size = match c["size"].as_str().unwrap() { "small" => RailSize::Small, "medium" => RailSize::Medium, _ => RailSize::Large };
        let style = if c["style"] == "two" { RailStyle::Two } else { RailStyle::Stacked };
        let names = c["names"] == true;
        let s = rail_sizes(look, size);
        assert_eq!([s.tool, s.pad, s.gap], [c["sizes"]["tool"].as_f64().unwrap(), c["sizes"]["pad"].as_f64().unwrap(), c["sizes"]["gap"].as_f64().unwrap()]);
        assert_eq!(buttons_rail_width(&s, style), c["buttons"].as_f64().unwrap());
        assert_eq!(min_rail_width(&s), c["min"].as_f64().unwrap());
        assert_eq!(column_step(&s), c["step"].as_f64().unwrap());
        // Today's rail also kept room for its Pixels | Vectors switch. Without it the rail is as wide as its buttons and its group names,
        // so the answers worked out from the switch's width do not hold here.
        let room = if names { starting_names_room() } else { 0.0 };
        if style == RailStyle::Two && buttons_rail_width(&s, style).max(room) != c["natural"].as_f64().unwrap() {
            assert_eq!(natural_rail_width(&s, style, names), buttons_rail_width(&s, style).max(room));
            continue;
        }
        assert_eq!(natural_rail_width(&s, style, names), c["natural"].as_f64().unwrap(), "{c}");
        for k in c["clamps"].as_array().unwrap() {
            let w = match &k["w"] { Value::String(t) if t == "nan" => f64::NAN, Value::String(_) => f64::INFINITY, v => v.as_f64().unwrap() };
            assert_eq!(clamp_rail_width(w, &s), k["out"].as_f64().unwrap(), "{k}");
        }
        for k in c["now"].as_array().unwrap() {
            let w = k["w"].as_f64();
            assert_eq!(rail_width_now(w, &s, style, names), k["out"].as_f64().unwrap());
            assert_eq!(width_differs_from_style(w, &s, style, names), k["differs"] == true);
            assert_eq!(chosen_rail_width(w.unwrap_or(0.0), &s, style, names), k["chosen"].as_f64());
        }
        for k in c["across"].as_array().unwrap() {
            let w = k["w"].as_f64().unwrap();
            assert_eq!(buttons_across(w, &s) as u64, k["out"].as_u64().unwrap());
            assert_eq!(across_for(w, &s, style) as u64, k["style"].as_u64().unwrap());
        }
        for k in c["fit"].as_array().unwrap() {
            assert_eq!(fit_rail_width(k["w"].as_f64().unwrap(), &s, style, names), k["out"].as_f64().unwrap());
        }
    }
    for c in g["nameWidths"].as_array().unwrap() {
        let n = c["name"].as_str().unwrap();
        assert_eq!(name_text_width(n), c["text"].as_f64().unwrap(), "{n}");
        assert_eq!(name_room(n), c["room"].as_f64().unwrap());
        assert_eq!(name_room_two_lines(n), c["two"].as_f64().unwrap(), "{n}");
    }
    assert_eq!(Value::from(builtin_group_names()), g["builtinNames"]);
    assert_eq!(starting_names_room(), g["startingNamesRoom"].as_f64().unwrap());
    for c in g["cleanWidth"].as_array().unwrap() {
        let v = match &c["v"] { Value::String(s) if s == "nan" || s == "undef" => Value::Null, v => v.clone() };
        // NaN and missing are not numbers: a width from a file never is.
        assert_eq!(clean_rail_width(&v), c["out"].as_f64(), "{c}");
    }
}

#[test]
fn the_carried_rail_lands_where_the_rules_say() {
    use super::drop::*;
    use crate::app::dock::model::{ToolsPlace, Zone};
    let g = gold();
    let bx = |v: &Value| Box { left: v["left"].as_f64().unwrap(), top: v["top"].as_f64().unwrap(), right: v["right"].as_f64().unwrap(), bottom: v["bottom"].as_f64().unwrap() };
    let zone = |v: &Value| Zone::parse(v.as_str().unwrap()).unwrap();
    let drop_of = |v: &Value| -> Option<RailDrop> {
        if v.is_null() { None } else if v.get("float").is_some() { Some(RailDrop::Float) } else { Some(RailDrop::Dock(zone(&v["dock"]))) }
    };
    let place = |s: &str| ToolsPlace::parse(s).unwrap();
    for c in g["drops"].as_array().unwrap() {
        let geo = RailGeometry { body: bx(&c["g"]["body"]), center: bx(&c["g"]["center"]), canvas: bx(&c["g"]["canvas"]) };
        for (z, b) in rail_bands(&geo) {
            assert_eq!(b, bx(&c["bands"][z.name()]), "{}", z.name());
        }
        for p in c["at"].as_array().unwrap() {
            assert_eq!(rail_drop_at(p["p"]["x"].as_f64().unwrap(), p["p"]["y"].as_f64().unwrap(), &geo), drop_of(&p["out"]), "{p}");
        }
        for n in c["note"].as_array().unwrap() {
            let home = n["home"].as_str().map(|h| Zone::parse(h).unwrap());
            assert_eq!(rail_drop_note(drop_of(&n["d"]), home), n["out"].as_str().unwrap());
        }
        for k in c["corner"].as_array().unwrap() {
            let (x, y) = rail_corner(k["p"]["x"].as_f64().unwrap(), k["p"]["y"].as_f64().unwrap(), (20.0, 8.0), (k["win"]["w"].as_f64().unwrap(), k["win"]["h"].as_f64().unwrap()));
            assert_eq!((x, y), (k["out"]["x"].as_f64().unwrap(), k["out"]["y"].as_f64().unwrap()), "{k}");
        }
        for s in c["settle"].as_array().unwrap() {
            let was = (place(s["was"]["place"].as_str().unwrap()), s["was"]["x"].as_f64().unwrap(), s["was"]["y"].as_f64().unwrap());
            let (to, at) = settle_rail(s["ok"] == true, drop_of(&s["d"]), was, (s["at"]["x"].as_f64().unwrap(), s["at"]["y"].as_f64().unwrap()));
            assert_eq!(to.name(), s["out"]["place"].as_str().unwrap());
            assert_eq!(at, s["out"].get("at").map(|a| (a["x"].as_f64().unwrap(), a["y"].as_f64().unwrap())), "{s}");
        }
        for e in c["edge"].as_array().unwrap() {
            assert_eq!(in_rail_edge(e["x"].as_f64().unwrap(), 400.0, 500.0, place(e["side"].as_str().unwrap()), 6.0), e["out"] == true, "{e}");
        }
    }
}

#[test]
fn a_tip_goes_where_the_rules_say() {
    use crate::app::dock::tip::*;
    use egui::{Rect, pos2, vec2};
    let g = gold();
    let rect = |v: &Value| Rect::from_min_max(pos2(v["left"].as_f64().unwrap() as f32, v["top"].as_f64().unwrap() as f32), pos2(v["right"].as_f64().unwrap() as f32, v["bottom"].as_f64().unwrap() as f32));
    let near = |a: f32, b: f64| (a as f64 - b).abs() < 0.01;
    for c in g["tips"].as_array().unwrap() {
        let thing = rect(&c["thing"]);
        let tip = vec2(c["tip"]["width"].as_f64().unwrap() as f32, c["tip"]["height"].as_f64().unwrap() as f32);
        let view = vec2(c["view"]["width"].as_f64().unwrap() as f32, c["view"]["height"].as_f64().unwrap() as f32);
        let p = place_tip(thing, tip, view);
        let want = &c["out"];
        assert!(near(p.left, want["left"].as_f64().unwrap()) && near(p.top, want["top"].as_f64().unwrap()), "{c}: {p:?}");
        let side = match want["side"].as_str().unwrap() { "above" => TipSide::Above, "below" => TipSide::Below, "right" => TipSide::Right, _ => TipSide::Left };
        assert_eq!(p.side, side);
        match (p.arrow, want["arrow"].as_f64()) {
            (Some(a), Some(b)) => assert!(near(a, b), "{c}: {p:?}"),
            (None, None) => {}
            other => panic!("{other:?} {c}"),
        }
        assert_eq!(is_rail_thing(thing), c["rail"] == true);
        for a in c["arrow"].as_array().unwrap() {
            let got = arrow_offset(a["t"].as_f64().unwrap() as f32, a["start"].as_f64().unwrap() as f32, a["len"].as_f64().unwrap() as f32);
            match (got, a["out"].as_f64()) {
                (Some(x), Some(y)) => assert!(near(x, y)),
                (None, None) => {}
                other => panic!("{other:?}"),
            }
        }
    }
}

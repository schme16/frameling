//! How the tool rail's tools are grouped and ordered (`src/ui/toolArrange.ts`). Pure: no registry, no storage, so it is held to goldens.
//! The arrangement is a list of groups, each a list of tool ids. Every workspace has its own; tools nobody has placed yet are put away
//! for you.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value, json};

use super::stacks::{ToolStack, clean_stacks, default_stacks};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ToolGroup {
    pub id: String,
    /// A name for the rail and the move menu (missing = the usual name, or "Group N").
    pub name: Option<String>,
    pub tools: Vec<String>,
    /// Tools of this group put away (hidden from the rail, still here: they come back to the same place). Always a part of `tools`.
    pub hidden: Option<Vec<String>>,
    /// Folded into one button, with the rest of the group behind it.
    pub fold: bool,
    pub stacks: Option<Vec<ToolStack>>,
}

impl ToolGroup {
    pub fn new(id: &str, tools: &[&str]) -> ToolGroup {
        ToolGroup { id: id.into(), tools: tools.iter().map(|t| t.to_string()).collect(), ..Default::default() }
    }

    pub fn is_hidden(&self, tool: &str) -> bool {
        self.hidden.as_ref().is_some_and(|h| h.iter().any(|t| t == tool))
    }

    /// Reads one group from JSON that is already well formed (a built-in arrangement, or one that was sanitised).
    pub fn from_value(v: &Value) -> Option<ToolGroup> {
        let o = v.as_object()?;
        let strs = |k: &str| o.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>());
        Some(ToolGroup {
            id: o.get("id")?.as_str()?.to_string(),
            name: o.get("name").and_then(Value::as_str).map(str::to_string),
            tools: strs("tools")?,
            hidden: strs("hidden"),
            fold: o.get("fold").and_then(Value::as_bool) == Some(true),
            stacks: o.get("stacks").and_then(Value::as_array).map(|a| a.iter().filter_map(|s| Some(ToolStack { id: s.get("id")?.as_str()?.to_string(), tools: s.get("tools")?.as_array()?.iter().filter_map(|x| x.as_str().map(str::to_string)).collect() })).collect()),
        })
    }

    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        if let Some(n) = &self.name {
            m.insert("name".into(), json!(n));
        }
        m.insert("tools".into(), json!(self.tools));
        if let Some(h) = &self.hidden {
            m.insert("hidden".into(), json!(h));
        }
        if self.fold {
            m.insert("fold".into(), json!(true));
        }
        if let Some(s) = &self.stacks {
            m.insert("stacks".into(), Value::Array(s.iter().map(|s| json!({ "id": s.id, "tools": s.tools })).collect()));
        }
        Value::Object(m)
    }
}

pub fn groups_from_value(v: &Value) -> Option<Vec<ToolGroup>> {
    v.as_array().map(|a| a.iter().filter_map(ToolGroup::from_value).collect())
}

pub fn groups_to_value(g: &[ToolGroup]) -> Value {
    Value::Array(g.iter().map(ToolGroup::to_value).collect())
}

/// The groups the rail starts with. A tool says which one it starts in (`group`) and where (`groupAt`) when it is registered.
pub const DEFAULT_GROUPS: [(&str, &str); 7] = [("select", "Select"), ("draw", "Draw"), ("retouch", "Retouch"), ("extras", "Colour"), ("shapes", "Shapes"), ("rig", "Rig and motion"), ("view", "View")];
pub const OTHER_GROUP: (&str, &str) = ("other", "Other");

/// What the rail needs to know of a tool to place it: its id and where it asked to start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolRef {
    pub id: String,
    pub group: Option<String>,
    pub group_at: Option<f64>,
    /// Tools with the same slot share one place on the rail (the Lasso and the Pixel lasso).
    pub slot: Option<String>,
    /// The stack it starts in.
    pub stack: Option<String>,
}

/// A tool as the rail sees it for the layer you're on: what it works on, as well as where it sits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RailTool {
    pub r: ToolRef,
    pub layers: Vec<String>,
    pub label: String,
}

impl RailTool {
    pub fn id(&self) -> &str {
        &self.r.id
    }
    fn works_on(&self, kind: Option<&str>) -> bool {
        kind.is_none_or(|k| self.layers.iter().any(|l| l == k))
    }
}

const MAX_GROUPS: usize = 24;
const MAX_TOOLS: usize = 120;
pub const MAX_GROUP_NAME: usize = 40;

fn is_id(v: &str) -> bool {
    // /^[\w.:/-]{1,80}$/ with no reserved word and no "..".
    let n = v.chars().count();
    n >= 1 && n <= 80 && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '/' | '-')) && !matches!(v, "__proto__" | "constructor" | "prototype") && !v.contains("..")
}

/// What JavaScript's `\s` and `trim` treat as a space.
pub fn is_js_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

/// A group name from outside made safe: no control characters, spaces tidied, trimmed, not too long ("" when there is none).
pub fn clean_group_name(v: &str) -> String {
    let swapped: String = v.chars().map(|c| if (c as u32) < 0x20 || c as u32 == 0x7f { ' ' } else { c }).collect();
    let mut out = String::new();
    let mut in_space = false;
    for c in swapped.chars() {
        if is_js_space(c) {
            in_space = true;
        } else {
            if in_space && !out.is_empty() {
                out.push(' ');
            }
            in_space = false;
            out.push(c);
        }
    }
    // Cut to 40 UTF-16 units, as JavaScript's slice does (after the trim, so a space may end it).
    let units: Vec<u16> = out.encode_utf16().take(MAX_GROUP_NAME).collect();
    String::from_utf16_lossy(&units)
}

/// A saved arrangement made safe: bad ids and repeats dropped, sizes capped. None when there is nothing to keep. With `anchors` a
/// group with no tools is kept: it only says where that group sits among the others.
pub fn sanitize_groups(raw: &Value, anchors: bool) -> Option<Vec<ToolGroup>> {
    let arr = raw.as_array()?;
    let mut out: Vec<ToolGroup> = Vec::new();
    let mut seen_groups: HashSet<String> = HashSet::new();
    let mut seen_tools: HashSet<String> = HashSet::new();
    for g in arr.iter().take(MAX_GROUPS) {
        let Some(r) = g.as_object() else { continue };
        let Some(id) = r.get("id").and_then(Value::as_str).filter(|i| is_id(i)) else { continue };
        let Some(raw_tools) = r.get("tools").and_then(Value::as_array) else { continue };
        if seen_groups.contains(id) {
            continue;
        }
        let mut tools: Vec<String> = Vec::new();
        for t in raw_tools.iter().take(MAX_TOOLS) {
            let Some(t) = t.as_str().filter(|t| is_id(t)) else { continue };
            if seen_tools.contains(t) {
                continue;
            }
            seen_tools.insert(t.to_string());
            tools.push(t.to_string());
        }
        if tools.is_empty() && !anchors {
            continue;
        }
        seen_groups.insert(id.to_string());
        let name = clean_group_name(r.get("name").and_then(Value::as_str).unwrap_or(""));
        let hidden = clean_hidden(r.get("hidden"), &tools);
        let stacks = clean_stacks(&tools, Some(&read_stacks(r.get("stacks"))));
        out.push(ToolGroup {
            id: id.to_string(),
            name: (!name.is_empty()).then_some(name),
            tools,
            hidden: (!hidden.is_empty()).then_some(hidden),
            fold: r.get("fold") == Some(&Value::Bool(true)),
            stacks: (!stacks.is_empty()).then_some(stacks),
        });
    }
    (!out.is_empty()).then_some(out)
}

/// Stacks read from a saved rail: only well formed ones (`clean_stacks` then keeps the ones that still hold up).
fn read_stacks(raw: Option<&Value>) -> Vec<ToolStack> {
    let Some(arr) = raw.and_then(Value::as_array) else { return vec![] };
    let mut out = Vec::new();
    for s in arr.iter().take(12) {
        let Some(r) = s.as_object() else { continue };
        let Some(id) = r.get("id").and_then(Value::as_str).filter(|i| is_id(i)) else { continue };
        let Some(tools) = r.get("tools").and_then(Value::as_array) else { continue };
        out.push(ToolStack { id: id.to_string(), tools: tools.iter().filter_map(Value::as_str).filter(|t| is_id(t)).take(24).map(str::to_string).collect() });
    }
    out
}

/// The hidden list of a group made safe: only tools that are in the group, each once, in the group's order.
fn clean_hidden(raw: Option<&Value>, tools: &[String]) -> Vec<String> {
    let Some(arr) = raw.and_then(Value::as_array) else { return vec![] };
    let want: HashSet<&str> = arr.iter().filter_map(Value::as_str).filter(|t| is_id(t)).collect();
    tools.iter().filter(|t| want.contains(t.as_str())).cloned().collect()
}

/// The order groups had before Select moved to the top: a rail someone saved is kept as it is.
const LEGACY_ORDER: [&str; 7] = ["draw", "extras", "shapes", "select", "pen", "rig", "view"];

fn rank_of_group(id: &str, order: &[&str]) -> usize {
    let i = order.iter().position(|o| *o == id);
    if id == OTHER_GROUP.0 {
        order.len()
    } else {
        i.unwrap_or(order.len() + 1)
    }
}

fn default_order() -> Vec<&'static str> {
    DEFAULT_GROUPS.iter().map(|g| g.0).collect()
}

/// Which default group a tool starts in (Other when it names none, or one that is not a default group).
pub fn default_group_of(t: &ToolRef) -> &'static str {
    t.group.as_deref().and_then(|g| DEFAULT_GROUPS.iter().find(|d| d.0 == g)).map_or(OTHER_GROUP.0, |d| d.0)
}

/// The name a group has without one of its own.
fn usual_name(g: &ToolGroup, groups: &[ToolGroup]) -> String {
    if let Some(d) = DEFAULT_GROUPS.iter().find(|d| d.0 == g.id) {
        return d.1.to_string();
    }
    if g.id == "pen" {
        return "Pen and edit".into();
    }
    if g.id == OTHER_GROUP.0 {
        return OTHER_GROUP.1.to_string();
    }
    format!("Group {}", groups.iter().position(|x| x.id == g.id).map_or(0, |i| i as i64 + 1))
}

/// The name to show for a group.
pub fn group_name(g: &ToolGroup, groups: &[ToolGroup]) -> String {
    match &g.name {
        Some(n) if !n.is_empty() => n.clone(),
        _ => usual_name(g, groups),
    }
}

/// True when a group carries a name that is not the one it would have anyway.
pub fn has_own_name(g: &ToolGroup, groups: &[ToolGroup]) -> bool {
    g.name.as_ref().is_some_and(|n| !n.is_empty() && *n != usual_name(g, groups))
}

/// The words above a group on the rail: the name it was given, or its usual one. A group you made and never named has none.
pub fn heading_of(g: &ToolGroup, groups: &[ToolGroup]) -> Option<String> {
    if let Some(n) = g.name.as_ref().filter(|n| !n.is_empty()) {
        return Some(n.clone());
    }
    (DEFAULT_GROUPS.iter().any(|d| d.0 == g.id) || g.id == OTHER_GROUP.0).then(|| usual_name(g, groups))
}

pub fn can_join_above(groups: &[ToolGroup], id: &str) -> bool {
    groups.iter().position(|g| g.id == id).is_some_and(|i| i > 0)
}

/// The group with its `hidden` list cut to the tools it holds (and dropped when none is left).
fn with_hidden(g: &ToolGroup, tools: Vec<String>, hidden: Option<&[String]>) -> ToolGroup {
    let keep: Vec<String> = tools.iter().filter(|t| hidden.is_some_and(|h| h.contains(t))).cloned().collect();
    ToolGroup { tools, hidden: (!keep.is_empty()).then_some(keep), ..g.clone() }
}

/// The group with these stacks, the ones that hold up.
fn with_stacks(g: ToolGroup, stacks: Option<Vec<ToolStack>>) -> ToolGroup {
    let keep = clean_stacks(&g.tools, stacks.as_deref());
    ToolGroup { stacks: (!keep.is_empty()).then_some(keep), ..g }
}

/// For each tool that shares a place with others (a slot), every tool in it: itself too, in registration order.
pub fn slot_mates(tools: &[ToolRef]) -> impl Fn(&str) -> Vec<String> + use<> {
    let mut by_slot: HashMap<String, Vec<String>> = HashMap::new();
    let mut slot_of: HashMap<String, Option<String>> = HashMap::new();
    for t in tools {
        if let Some(s) = &t.slot {
            by_slot.entry(s.clone()).or_default().push(t.id.clone());
        }
        slot_of.insert(t.id.clone(), t.slot.clone());
    }
    move |id: &str| match slot_of.get(id).and_then(|s| s.as_ref()).and_then(|s| by_slot.get(s)) {
        Some(list) => list.clone(),
        None => vec![id.to_string()],
    }
}

/// The arrangement with the tools of each slot side by side, in the group of whichever the arrangement places first.
fn bind_slots(groups: Vec<ToolGroup>, mates: &dyn Fn(&str) -> Vec<String>) -> Vec<ToolGroup> {
    let mut placed: HashSet<String> = HashSet::new();
    let have: HashSet<String> = groups.iter().flat_map(|g| g.tools.iter().cloned()).collect();
    groups
        .into_iter()
        .map(|g| {
            let mut tools: Vec<String> = Vec::new();
            for t in &g.tools {
                if placed.contains(t) {
                    continue;
                }
                placed.insert(t.clone());
                tools.push(t.clone());
                for m in mates(t) {
                    if m == *t || placed.contains(&m) || !have.contains(&m) {
                        continue;
                    }
                    placed.insert(m.clone());
                    tools.push(m);
                }
            }
            ToolGroup { tools, ..g }
        })
        .collect()
}

/// The arrangement to use for the tools that exist: the saved one with tools that are gone dropped, and tools it doesn't place yet
/// put in their default group (which comes back if it was emptied away), unknown ones in Other.
pub fn resolve_groups(saved: Option<&[ToolGroup]>, tools: &[ToolRef]) -> Vec<ToolGroup> {
    let ids: Vec<&str> = tools.iter().map(|t| t.id.as_str()).collect();
    let by_id: HashMap<&str, &ToolRef> = tools.iter().map(|t| (t.id.as_str(), t)).collect();
    let have: HashSet<&str> = ids.iter().copied().collect();
    let mut groups: Vec<ToolGroup> = Vec::new();
    let mut placed: HashSet<String> = HashSet::new();
    let mut fresh: HashSet<String> = HashSet::new();
    for g in saved.unwrap_or(&[]) {
        if g.tools.is_empty() {
            fresh.insert(g.id.clone());
        }
        let mut mine = Vec::new();
        for t in &g.tools {
            if have.contains(t.as_str()) && !placed.contains(t) {
                mine.push(t.clone());
            }
        }
        for t in &mine {
            placed.insert(t.clone());
        }
        if !mine.is_empty() || g.tools.is_empty() {
            groups.push(with_hidden(g, mine, g.hidden.as_deref()));
        }
    }
    let order = |t: &str| -> f64 {
        let r = by_id[t];
        if default_group_of(r) != OTHER_GROUP.0 && r.group_at.is_some() {
            r.group_at.unwrap()
        } else {
            1000.0 + ids.iter().position(|i| *i == t).unwrap() as f64
        }
    };
    let mut loose: Vec<&str> = ids.iter().copied().filter(|t| !placed.contains(*t)).collect();
    loose.sort_by(|a, b| order(a).partial_cmp(&order(b)).unwrap_or(std::cmp::Ordering::Equal));
    let def = default_order();
    for t in loose {
        let gid = default_group_of(by_id[t]);
        let at = match groups.iter().position(|x| x.id == gid) {
            Some(i) => i,
            None => {
                let name = if gid == OTHER_GROUP.0 { OTHER_GROUP.1 } else { DEFAULT_GROUPS.iter().find(|x| x.0 == gid).unwrap().1 };
                fresh.insert(gid.to_string());
                let rank_order: &[&str] = if saved.is_some_and(|s| !s.is_empty()) { &LEGACY_ORDER } else { &def };
                let at = groups.iter().position(|x| rank_of_group(&x.id, rank_order) > rank_of_group(gid, rank_order));
                let g = ToolGroup { id: gid.into(), name: Some(name.into()), ..Default::default() };
                match at {
                    Some(i) => {
                        groups.insert(i, g);
                        i
                    }
                    None => {
                        groups.push(g);
                        groups.len() - 1
                    }
                }
            }
        };
        groups[at].tools.push(t.to_string());
    }
    let mates = slot_mates(tools);
    let ref_stack = |t: &str| by_id.get(t).and_then(|r| r.stack.clone());
    bind_slots(groups, &mates)
        .into_iter()
        .map(|g| {
            let hidden: Option<Vec<String>> = g.hidden.as_ref().map(|h| h.iter().flat_map(|t| mates(t)).collect());
            let tools = g.tools.clone();
            with_hidden(&g, tools, hidden.as_deref())
        })
        .map(|g| {
            let stacks = if fresh.contains(&g.id) && g.stacks.is_none() { Some(default_stacks(&g.tools, &ref_stack)) } else { g.stacks.clone() };
            with_stacks(g, stacks)
        })
        .filter(|g| !g.tools.is_empty())
        .collect()
}

fn everyday(k: Option<&str>) -> bool {
    matches!(k, Some("vector" | "pixel"))
}

/// Which tools the rail shows for a kind of layer, and which of those are greyed out because they don't work there. Vector and pixel
/// layers get the same rail: every tool that works on either, one button per slot. Other kinds of layer (tiles, camera) and no layer
/// at all show only what works. With `grey_out` false the ones that don't work are left out instead. `only` is a workspace narrowing
/// the strip for this kind: just those tools.
pub fn rail_for(tools: &[RailTool], kind: Option<&str>, only: Option<&[String]>, grey_out: bool) -> (Vec<String>, Vec<String>) {
    let works = |t: &RailTool| t.works_on(kind);
    let mut pool: Vec<&RailTool> = tools.iter().collect();
    if let Some(only) = only {
        pool.retain(|t| only.iter().any(|o| o == t.id()) && works(t));
    } else if everyday(kind) {
        pool.retain(|t| t.layers.iter().any(|l| l == "vector" || l == "pixel"));
    } else {
        pool.retain(|t| works(t));
    }
    // One button per slot: the tool that works here, or the first when none does.
    let mut pick: HashMap<&str, &RailTool> = HashMap::new();
    for t in &pool {
        let Some(slot) = t.r.slot.as_deref() else { continue };
        match pick.get(slot) {
            Some(had) if works(had) || !works(t) => {}
            _ => {
                pick.insert(slot, t);
            }
        }
    }
    let shown: Vec<&RailTool> = pool.iter().copied().filter(|t| t.r.slot.as_deref().is_none_or(|s| std::ptr::eq(pick[s], *t))).collect();
    if !grey_out {
        return (shown.iter().filter(|t| works(t)).map(|t| t.id().to_string()).collect(), vec![]);
    }
    (shown.iter().map(|t| t.id().to_string()).collect(), shown.iter().filter(|t| !works(t)).map(|t| t.id().to_string()).collect())
}

/// A tool the rail leaves out on this layer, and the kind of layer it needs.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitingTool {
    pub id: String,
    pub label: String,
    pub needs: &'static str,
}

fn needs_of(t: &RailTool) -> &'static str {
    if t.layers.iter().any(|l| l == "pixel") && !t.layers.iter().any(|l| l == "vector") { "pixel" } else { "vector" }
}

/// The tools that are missing from the rail only because of the layer you are on, so the rail can say so instead of just being
/// shorter. A tool whose twin is on the rail isn't missing, and ones put away on purpose aren't waiting for anything.
pub fn waiting_for(tools: &[RailTool], kind: Option<&str>, away: &HashSet<String>) -> Vec<WaitingTool> {
    if !everyday(kind) {
        return vec![];
    }
    let k = kind.unwrap();
    let works = |t: &RailTool| t.layers.iter().any(|l| l == k);
    let mut out = Vec::new();
    for t in tools {
        if works(t) || away.contains(t.id()) || !t.layers.iter().any(|l| l == "vector" || l == "pixel") {
            continue;
        }
        if let Some(s) = &t.r.slot {
            if tools.iter().any(|o| o.r.slot.as_ref() == Some(s) && o.id() != t.id() && works(o)) {
                continue;
            }
        }
        out.push(WaitingTool { id: t.id().to_string(), label: if t.label.is_empty() { t.id().to_string() } else { t.label.clone() }, needs: needs_of(t) });
    }
    out
}

/// "Text and Gradient work on vector layers." for the tools waiting for one kind of layer.
pub fn waiting_words(list: &[WaitingTool]) -> String {
    if list.is_empty() {
        return String::new();
    }
    let names: Vec<&str> = list.iter().map(|t| t.label.as_str()).collect();
    let joined = if names.len() > 1 { format!("{} and {}", names[..names.len() - 1].join(", "), names[names.len() - 1]) } else { names[0].to_string() };
    format!("{joined} {} on {} layers.", if names.len() > 1 { "work" } else { "works" }, list[0].needs)
}

/// The tool of the same slot that works on this kind of layer, or None when it has no slot or none works.
pub fn twin_for(tools: &[RailTool], id: &str, kind: Option<&str>) -> Option<String> {
    let me = tools.iter().find(|t| t.id() == id)?;
    let slot = me.r.slot.as_ref()?;
    tools.iter().find(|t| t.r.slot.as_ref() == Some(slot) && t.id() != id && t.works_on(kind)).map(|t| t.id().to_string())
}

fn kind_word(k: &str) -> &'static str {
    match k {
        "pixel" => "pixel",
        "tilemap" => "tile",
        "camera" => "camera",
        _ => "vector",
    }
}

/// Why a greyed-out tool is greyed out, in plain words, and what to do about it.
pub fn why_off(label: Option<&str>, layers: &[String], kind: Option<&str>) -> String {
    let name = label.unwrap_or("This tool");
    let needs = if layers.iter().any(|l| l == "pixel") && !layers.iter().any(|l| l == "vector") { "pixel" } else { "vector" };
    let on = kind_word(kind.unwrap_or("vector"));
    format!("{name} works on {needs} layers, and you're on a {on} layer. Pick {}, or press {} at the top of the rail, and you switch to a {needs} layer.", label.unwrap_or("it"), if needs == "pixel" { "Pixels" } else { "Vectors" })
}

/// The arrangement with one group named. An empty name takes the name away. The same arrangement comes back when nothing changes.
pub fn rename_group(groups: &[ToolGroup], id: &str, name: &str) -> Vec<ToolGroup> {
    let Some(i) = groups.iter().position(|g| g.id == id) else { return groups.to_vec() };
    let clean = clean_group_name(name);
    let g = &groups[i];
    if g.name.clone().unwrap_or_default() == clean {
        return groups.to_vec();
    }
    let mut out = groups.to_vec();
    out[i] = ToolGroup { name: (!clean.is_empty()).then_some(clean), ..g.clone() };
    out
}

/// The arrangement with only the tools that show now; groups left empty are dropped.
pub fn visible_groups(groups: &[ToolGroup], visible: &dyn Fn(&str) -> bool) -> Vec<ToolGroup> {
    groups
        .iter()
        .map(|g| {
            let kept: Vec<ToolStack> = g.stacks.iter().flatten().map(|s| ToolStack { id: s.id.clone(), tools: s.tools.iter().filter(|t| visible(t)).cloned().collect() }).filter(|s| s.tools.len() > 1).collect();
            ToolGroup { tools: g.tools.iter().filter(|t| visible(t)).cloned().collect(), stacks: (!kept.is_empty()).then_some(kept), ..g.clone() }
        })
        .filter(|g| !g.tools.is_empty())
        .collect()
}

/// Where a tool can be put: into a group (before a tool, or at the end), or into a group of its own.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolPlace {
    Group { group: String, before: Option<String> },
    NewGroupAt(i64),
}

/// A group with these tools taken out of its hidden list.
fn unhidden(g: &ToolGroup, gone: &[String]) -> ToolGroup {
    if !g.hidden.as_ref().is_some_and(|h| h.iter().any(|t| gone.contains(t))) {
        return g.clone();
    }
    let rest: Vec<String> = g.hidden.iter().flatten().filter(|t| !gone.contains(t)).cloned().collect();
    with_hidden(g, g.tools.clone(), Some(&rest))
}

/// A fresh id for a group the person makes.
pub fn new_group_id(groups: &[ToolGroup]) -> String {
    let mut n = groups.len() + 1;
    while groups.iter().any(|g| g.id == format!("g{n}")) {
        n += 1;
    }
    format!("g{n}")
}

type Mates<'a> = &'a dyn Fn(&str) -> Vec<String>;

/// The arrangement with one tool moved. `before` names the tool it goes in front of (None: the end of the group). Groups left empty are
/// dropped. A tool it doesn't know is left alone.
pub fn move_tool(groups: &[ToolGroup], tool: &str, to: &ToolPlace, mates: Option<Mates>) -> Vec<ToolGroup> {
    let has = |t: &str| groups.iter().any(|g| g.tools.iter().any(|x| x == t));
    let slot: Vec<String> = mates.map(|m| m(tool).into_iter().filter(|t| has(t)).collect()).unwrap_or_default();
    if slot.len() > 1 {
        return move_slot(groups, &slot, to, mates.unwrap());
    }
    // A drop before one of a pair lands before the pair, never between the two.
    if let (Some(m), ToolPlace::Group { group, before: Some(b) }) = (mates, to) {
        let flat: Vec<&String> = groups.iter().flat_map(|g| g.tools.iter()).collect();
        let mut ahead: Vec<String> = m(b).into_iter().filter(|t| flat.contains(&t)).collect();
        ahead.sort_by_key(|t| flat.iter().position(|f| *f == t));
        if let Some(a) = ahead.first().filter(|a| *a != tool) {
            return move_one(groups, tool, &ToolPlace::Group { group: group.clone(), before: Some(a.clone()) });
        }
    }
    move_one(groups, tool, to)
}

/// A slot moves as one: its tools go together, in the order they are in now.
fn move_slot(groups: &[ToolGroup], slot: &[String], to: &ToolPlace, mates: Mates) -> Vec<ToolGroup> {
    let flat: Vec<&String> = groups.iter().flat_map(|g| g.tools.iter()).collect();
    let first = |ids: &[String]| -> Vec<String> {
        let mut v: Vec<String> = ids.iter().filter(|t| flat.contains(t)).cloned().collect();
        v.sort_by_key(|t| flat.iter().position(|f| *f == t));
        v
    };
    let mine = first(slot);
    let mut dest = to.clone();
    if let ToolPlace::Group { group, before: Some(b) } = to {
        if mine.contains(b) {
            return groups.to_vec();
        }
        dest = ToolPlace::Group { group: group.clone(), before: Some(first(&mates(b)).into_iter().next().unwrap_or_else(|| b.clone())) };
    }
    let mut out = move_one(groups, &mine[0], &dest);
    for (idx, t) in mine.iter().enumerate().skip(1) {
        let before_t = &mine[idx - 1];
        let Some(prev) = out.iter().find(|g| g.tools.contains(before_t)).cloned() else { continue };
        let at = prev.tools.iter().position(|x| x == before_t).unwrap() + 1;
        out = move_one(&out, t, &ToolPlace::Group { group: prev.id.clone(), before: prev.tools.get(at).cloned() });
    }
    if out == groups { groups.to_vec() } else { out }
}

fn move_one(groups: &[ToolGroup], tool: &str, to: &ToolPlace) -> Vec<ToolGroup> {
    if !groups.iter().any(|g| g.tools.iter().any(|t| t == tool)) {
        return groups.to_vec();
    }
    let mut out = groups.to_vec();
    let from_i = out.iter().position(|g| g.tools.iter().any(|t| t == tool)).unwrap();
    // A tool that is moved is wanted: it shows again wherever it lands.
    if out[from_i].is_hidden(tool) {
        let rest: Vec<String> = out[from_i].hidden.iter().flatten().filter(|t| *t != tool).cloned().collect();
        out[from_i].hidden = (!rest.is_empty()).then_some(rest);
    }
    match to {
        ToolPlace::NewGroupAt(n) => {
            // The place counts the groups as they were, so moving a lone tool next to itself changes nothing.
            let at = (*n).clamp(0, out.len() as i64) as usize;
            let alone = out[from_i].tools.len() == 1;
            if alone && (at == from_i || at == from_i + 1) {
                return if out == groups { groups.to_vec() } else { out };
            }
            out[from_i].tools.retain(|t| t != tool);
            let made = ToolGroup { id: new_group_id(&out), tools: vec![tool.to_string()], ..Default::default() };
            out.insert(at, made);
            out.retain(|g| !g.tools.is_empty());
            out
        }
        ToolPlace::Group { group, before } => {
            let Some(into_i) = out.iter().position(|g| g.id == *group) else { return groups.to_vec() };
            if before.as_deref() == Some(tool) {
                return groups.to_vec();
            }
            out[from_i].tools.retain(|t| t != tool);
            let i = before.as_ref().and_then(|b| out[into_i].tools.iter().position(|t| t == b));
            match i {
                Some(i) => out[into_i].tools.insert(i, tool.to_string()),
                None => out[into_i].tools.push(tool.to_string()),
            }
            if out == groups { groups.to_vec() } else { out.into_iter().filter(|g| !g.tools.is_empty()).collect() }
        }
    }
}

/// One step along the rail for the keyboard: `by` places later (negative: earlier) among the tools that show. Past the end of its
/// group a tool crosses into the next group. At the very start or end nothing happens.
pub fn shift_tool(groups: &[ToolGroup], tool: &str, by: i64, visible: &dyn Fn(&str) -> bool, mates: Option<Mates>) -> Vec<ToolGroup> {
    let Some(gi) = groups.iter().position(|g| g.tools.iter().any(|t| t == tool)) else { return groups.to_vec() };
    if by == 0 {
        return groups.to_vec();
    }
    let shown: Vec<&String> = groups[gi].tools.iter().filter(|t| visible(t)).collect();
    let j = shown.iter().position(|t| *t == tool).map_or(-1, |p| p as i64) + by;
    if j >= 0 && (j as usize) < shown.len() {
        let rest: Vec<&String> = shown.iter().copied().filter(|t| *t != tool).collect();
        return move_tool(groups, tool, &ToolPlace::Group { group: groups[gi].id.clone(), before: rest.get(j as usize).map(|s| (*s).clone()) }, mates);
    }
    let step: i64 = if j < 0 { -1 } else { 1 };
    let mut k = gi as i64 + step;
    while k >= 0 && (k as usize) < groups.len() {
        let there: Vec<&String> = groups[k as usize].tools.iter().filter(|t| visible(t)).collect();
        if there.is_empty() {
            k += step;
            continue;
        }
        let before = if step < 0 { None } else { Some(there[0].clone()) };
        return move_tool(groups, tool, &ToolPlace::Group { group: groups[k as usize].id.clone(), before }, mates);
    }
    groups.to_vec()
}

/// The place a tool is in, as words for a screen reader: "Draw, place 2 of 4".
pub fn place_words(groups: &[ToolGroup], tool: &str, visible: &dyn Fn(&str) -> bool) -> String {
    let Some(g) = groups.iter().find(|x| x.tools.iter().any(|t| t == tool)) else { return String::new() };
    let shown: Vec<&String> = g.tools.iter().filter(|t| visible(t)).collect();
    format!("{}, place {} of {}", group_name(g, groups), shown.iter().position(|t| *t == tool).map_or(0, |p| p as i64 + 1), shown.len())
}

// ---------------------------------------------------------------- the builder: hide, fold, divide, join

/// Every tool that is put away now, in the order of the rail.
pub fn hidden_tools(groups: &[ToolGroup]) -> Vec<String> {
    groups.iter().flat_map(|g| g.hidden.iter().flatten().cloned()).collect()
}

/// True when anything is put away or folded.
pub fn has_builder_changes(groups: &[ToolGroup]) -> bool {
    groups.iter().any(|g| g.hidden.as_ref().is_some_and(|h| !h.is_empty()) || g.fold)
}

/// The arrangement with a tool put away (and the tools that share its place, as one). It stays in its group, to come back to.
pub fn hide_tool(groups: &[ToolGroup], tool: &str, mates: Mates) -> Vec<ToolGroup> {
    let Some(gi) = groups.iter().position(|g| g.tools.iter().any(|t| t == tool)) else { return groups.to_vec() };
    let g = &groups[gi];
    let all: Vec<String> = mates(tool).into_iter().filter(|t| g.tools.contains(t)).collect();
    if all.iter().all(|t| g.is_hidden(t)) {
        return groups.to_vec();
    }
    let hidden: Vec<String> = g.tools.iter().filter(|t| all.contains(t) || g.is_hidden(t)).cloned().collect();
    let mut out = groups.to_vec();
    out[gi].hidden = Some(hidden);
    out
}

/// The arrangement with a put-away tool (and its mates) back on the rail, where it was.
pub fn show_tool(groups: &[ToolGroup], tool: &str, mates: Mates) -> Vec<ToolGroup> {
    let all = mates(tool);
    if !groups.iter().any(|g| g.hidden.iter().flatten().any(|t| all.contains(t))) {
        return groups.to_vec();
    }
    groups.iter().map(|g| unhidden(g, &all)).collect()
}

/// The arrangement with every tool back on the rail.
pub fn show_all_tools(groups: &[ToolGroup]) -> Vec<ToolGroup> {
    if hidden_tools(groups).is_empty() {
        return groups.to_vec();
    }
    groups.iter().map(|g| unhidden(g, &g.hidden.clone().unwrap_or_default())).collect()
}

/// The arrangement with one group folded into one button (or not).
pub fn fold_group(groups: &[ToolGroup], id: &str, fold: bool) -> Vec<ToolGroup> {
    let Some(i) = groups.iter().position(|g| g.id == id) else { return groups.to_vec() };
    if groups[i].fold == fold {
        return groups.to_vec();
    }
    let mut out = groups.to_vec();
    out[i].fold = fold;
    out
}

/// The arrangement with a divider put in before a tool: the tool and the ones after it in its group start a group of their own, right
/// after. Nothing changes when the tool already starts its group (or is in the middle of a pair that share a place).
pub fn start_group_at(groups: &[ToolGroup], tool: &str, mates: Mates) -> Vec<ToolGroup> {
    let Some(gi) = groups.iter().position(|g| g.tools.iter().any(|t| t == tool)) else { return groups.to_vec() };
    let g = &groups[gi];
    let at = mates(tool).iter().filter_map(|t| g.tools.iter().position(|x| x == t)).min();
    let Some(at) = at.filter(|a| *a > 0) else { return groups.to_vec() };
    let head: Vec<String> = g.tools[..at].to_vec();
    let tail: Vec<String> = g.tools[at..].to_vec();
    let keep = |list: &[String]| -> Option<Vec<String>> { g.hidden.as_ref().map(|h| h.iter().filter(|t| list.contains(t)).cloned().collect()) };
    let first = with_hidden(g, head.clone(), keep(&head).as_deref());
    let made = ToolGroup { id: new_group_id(groups), tools: tail.clone(), ..Default::default() };
    let second = with_hidden(&made, tail.clone(), keep(&tail).as_deref());
    let mut out: Vec<ToolGroup> = groups[..gi].to_vec();
    out.push(first);
    out.push(second);
    out.extend_from_slice(&groups[gi + 1..]);
    out
}

/// The arrangement with a group joined to the one above it (or to `into`, a group further up): its tools go on the end of that one.
pub fn join_group_above(groups: &[ToolGroup], id: &str, into: Option<&str>) -> Vec<ToolGroup> {
    let Some(i) = groups.iter().position(|g| g.id == id) else { return groups.to_vec() };
    let u = match into {
        Some(into) => groups.iter().position(|g| g.id == into).map(|p| p as i64).unwrap_or(-1),
        None => i as i64 - 1,
    };
    if u < 0 || u as usize >= i {
        return groups.to_vec();
    }
    let (up, g) = (&groups[u as usize], &groups[i]);
    let tools: Vec<String> = up.tools.iter().chain(g.tools.iter()).cloned().collect();
    let hidden: Vec<String> = up.hidden.iter().flatten().chain(g.hidden.iter().flatten()).cloned().collect();
    let joined = with_hidden(up, tools, Some(&hidden));
    groups.iter().enumerate().filter_map(|(j, x)| if j == u as usize { Some(joined.clone()) } else if j == i { None } else { Some(x.clone()) }).collect()
}

/// The put-away tools as the shelf shows them: one for each place, in rail order.
pub fn away_places(groups: &[ToolGroup], mates: Mates) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for t in hidden_tools(groups) {
        if seen.contains(&t) {
            continue;
        }
        for m in mates(&t) {
            seen.insert(m);
        }
        out.push(t);
    }
    out
}

/// What each built-in workspace starts its tool rail with (`BUILTIN_RAILS`), from the golden `rails.json`.
pub fn builtin_rails() -> HashMap<String, Vec<ToolGroup>> {
    let v: Value = serde_json::from_str(crate::app::dock::state::RAILS).expect("rails.json");
    v.as_object().into_iter().flatten().filter_map(|(k, g)| Some((k.clone(), groups_from_value(g)?))).collect()
}

/// The names the built-in rails give their own groups (for the room a rail needs to show them whole).
pub fn builtin_group_names() -> Vec<String> {
    let mut out: Vec<String> = DEFAULT_GROUPS.iter().map(|g| g.1.to_string()).collect();
    out.push(OTHER_GROUP.1.to_string());
    let mut own: Vec<(String, Vec<String>)> = builtin_rails().into_iter().map(|(k, gs)| (k, gs.into_iter().filter_map(|g| g.name).collect())).collect();
    // Object order in TypeScript is the order the keys were written: draw, animate, pixel.
    own.sort_by_key(|(k, _)| ["draw", "animate", "pixel"].iter().position(|x| x == k).unwrap_or(9));
    for (_, names) in own {
        for n in names {
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }
    out
}

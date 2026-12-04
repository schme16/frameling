//! What the rail shows right now, worked out from the document, the settings and the saved arrangement (the top of `ToolStrip.tsx`):
//! which tools there are, which are on for this kind of layer, which are put away, which are greyed, and the groups that show.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use fl_doc::registry::Tool;
use serde_json::Value;

use super::arrange::*;
use super::stacks::*;
use super::width::*;
use crate::app::dock::state::PIXEL_TOOLS;

/// The tools that exist, and how the rail sees them (made once, from the registry).
pub struct ToolTable {
    pub tools: Vec<Rc<Tool>>,
    pub rail: Vec<RailTool>,
    pub refs: Vec<ToolRef>,
    pub by_id: HashMap<String, Rc<Tool>>,
}

impl ToolTable {
    pub fn new(tools: Vec<Rc<Tool>>) -> ToolTable {
        let rail: Vec<RailTool> = tools
            .iter()
            .map(|t| RailTool {
                r: ToolRef { id: t.id.clone(), group: t.group.clone(), group_at: t.group_at, slot: t.slot.clone(), stack: t.stack.clone() },
                layers: t.layers.clone(),
                label: t.label.clone(),
            })
            .collect();
        let refs = rail.iter().map(|t| t.r.clone()).collect();
        let by_id = tools.iter().map(|t| (t.id.clone(), t.clone())).collect();
        ToolTable { tools, rail, refs, by_id }
    }
}

/// What the person has set that decides how the rail looks and acts.
#[derive(Clone, Copy)]
pub struct RailSettings {
    pub style: RailStyle,
    pub size: RailSize,
    pub names: bool,
    pub grey: bool,
    pub share: bool,
    pub click: StackClick,
}

pub struct Plan {
    pub whole: Vec<ToolGroup>,
    /// The groups that show: put-away tools and the ones this layer leaves off are not in them.
    pub groups: Vec<ToolGroup>,
    pub off: HashSet<String>,
    pub away: HashSet<String>,
    pub away_count: usize,
    pub shown: HashSet<String>,
    pub kind: Option<String>,
    pub layer_name: String,
    pub waiting: Vec<WaitingTool>,
    pub current: String,
    pub set: RailSettings,
    pub sizes: RailSizes,
}

/// What the document gives the rail: the kind of the layer you draw on and its name, whether the drawing has animation, the tool.
pub struct DocFacts {
    pub kind: Option<String>,
    pub layer_name: String,
    pub animated: bool,
    pub current: String,
}

pub fn doc_facts(store: &fl_doc::store::Store) -> DocFacts {
    let doc = store.doc();
    let layers = fl_doc::doc::layers(doc);
    let active = fl_doc::doc::find_layer(doc, store.ui().active_layer_id.as_deref()).or_else(|| layers.last());
    let kind = active.map(|l| l.get("kind").and_then(Value::as_str).unwrap_or("vector").to_string());
    let layer_name = active.and_then(|l| l.get("name")).and_then(Value::as_str).unwrap_or("").to_string();
    let length = doc.get("length").and_then(Value::as_f64).unwrap_or(1.0);
    let animated = doc.get("animated").and_then(Value::as_bool).unwrap_or(length > 1.0);
    DocFacts { kind, layer_name, animated, current: store.ui().tool.clone() }
}

/// The tools a workspace narrows the strip to for a kind of layer (the Pixel workspace on a pixel layer).
pub fn only_for(workspace_id: &str, user_tools: Option<&serde_json::Map<String, Value>>, kind: &str) -> Option<Vec<String>> {
    let pixel = workspace_id == "pixel";
    let fix = |list: Vec<String>| if pixel { crate::app::dock::state::with_native_tools(list) } else { list };
    if let Some(t) = user_tools {
        return t.get(kind).and_then(Value::as_array).map(|a| fix(a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()));
    }
    (pixel && kind == "pixel").then(|| fix(PIXEL_TOOLS.iter().map(|s| s.to_string()).collect()))
}

pub fn plan(table: &ToolTable, facts: &DocFacts, set: RailSettings, sizes: RailSizes, saved: Option<&[ToolGroup]>, only: Option<Vec<String>>, front: &HashMap<String, String>) -> Plan {
    let _ = front;
    let still = !facts.animated;
    let everything: Vec<RailTool> = table.rail.iter().filter(|t| !(still && super::ANIMATION_ONLY_TOOLS.contains(&t.id()))).cloned().collect();
    let kind = facts.kind.as_deref();
    let only = if kind.is_some() { only } else { None };
    let (mut shown_list, mut off_list) = rail_for(&everything, kind, only.as_deref(), set.grey);
    let whole = resolve_groups(saved, &table.refs);
    // With the tools that do not work here hidden, the ones in a stack stay, greyed in their pull-out, so a stack never loses a tool
    // without saying why.
    let in_stacks: Vec<ToolStack> = if set.share { whole.iter().flat_map(|g| g.stacks.iter().flatten().cloned()).collect() } else { vec![] };
    let pool: HashSet<String> = everything.iter().filter(|t| only.as_ref().is_none_or(|o| o.iter().any(|x| x == t.id())) && t.layers.iter().any(|k| k == "vector" || k == "pixel")).map(|t| t.id().to_string()).collect();
    let kept = if set.grey || in_stacks.is_empty() { vec![] } else { greyed_in_stacks(&in_stacks, &shown_list.iter().cloned().collect(), &pool) };
    if !kept.is_empty() {
        shown_list.extend(kept.iter().cloned());
        off_list.extend(kept.iter().cloned());
    }
    let shown: HashSet<String> = shown_list.into_iter().filter(|id| table.by_id.contains_key(id)).collect();
    let off: HashSet<String> = off_list.into_iter().collect();
    let away: HashSet<String> = hidden_tools(&whole).into_iter().collect();
    let mates = slot_mates(&table.refs);
    let away_count = away_places(&whole, &mates).into_iter().filter(|id| table.by_id.contains_key(id)).count();
    let kept_set: HashSet<String> = kept.iter().cloned().collect();
    let waiting = if only.is_some() {
        vec![]
    } else {
        let mut gone: HashSet<String> = away.clone();
        gone.extend(kept_set.iter().cloned());
        waiting_for(&everything, kind, &gone).into_iter().filter(|w| !kept_set.contains(&w.id)).collect()
    };
    let visible = |id: &str| shown.contains(id) && !away.contains(id);
    let groups = visible_groups(&whole, &visible);
    Plan { whole, groups, off, away, away_count, shown, kind: facts.kind.clone(), layer_name: facts.layer_name.clone(), waiting, current: facts.current.clone(), set, sizes }
}

impl Plan {
    pub fn visible(&self, id: &str) -> bool {
        self.shown.contains(id) && !self.away.contains(id)
    }
    pub fn stacked(&self) -> bool {
        self.set.style == RailStyle::Stacked
    }
    /// The group above one as the rail shows now (the groups with nothing showing do not count).
    pub fn group_above(&self, id: &str) -> Option<&ToolGroup> {
        let i = self.groups.iter().position(|g| g.id == id)?;
        (i > 0).then(|| &self.groups[i - 1])
    }
}

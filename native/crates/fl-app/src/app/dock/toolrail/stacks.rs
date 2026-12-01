//! Tools that share one rail button, with the rest behind it in a pull-out (`src/ui/toolStacks.ts`): a Brush stack, an Eraser stack,
//! the Retouch tools. Plain logic, so it is held to goldens without a screen.

use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct ToolStack {
    pub id: String,
    pub tools: Vec<String>,
}

/// What a plain click on a stack picks: the tool used last, or always the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackClick {
    Last,
    First,
}

/// The choices that say how stacks behave (registered by `drawingMode.ts`).
pub const STACK_CLICK_CHOICE: &str = "tools.stackClick";
pub const STACK_SHARE_CHOICE: &str = "tools.stackShare";

/// The title of a stack's pull-out.
pub fn stack_name(id: &str) -> &'static str {
    match id {
        "brush" => "Brushes",
        "eraser" => "Erasers",
        "retouch" => "Retouch",
        _ => "Tools",
    }
}

/// The stacks that hold up: only tools the group has, each stack's tools next to each other and in the group's order, a tool in one
/// stack only, and at least two tools in a stack.
pub fn clean_stacks(tools: &[String], stacks: Option<&[ToolStack]>) -> Vec<ToolStack> {
    let Some(stacks) = stacks.filter(|s| !s.is_empty()) else { return vec![] };
    let mut out = Vec::new();
    let mut used: HashSet<&str> = HashSet::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for s in stacks {
        if seen.contains(s.id.as_str()) {
            continue;
        }
        let at: Vec<Option<usize>> = s.tools.iter().map(|t| tools.iter().position(|x| x == t)).collect();
        if s.tools.len() < 2 || at.iter().any(Option::is_none) || s.tools.iter().any(|t| used.contains(t.as_str())) {
            continue;
        }
        let mut sorted: Vec<usize> = at.into_iter().flatten().collect();
        sorted.sort_unstable();
        if sorted.windows(2).any(|w| w[1] != w[0] + 1) {
            continue;
        }
        let ordered: Vec<String> = sorted.iter().map(|i| tools[*i].clone()).collect();
        for t in &s.tools {
            used.insert(t);
        }
        seen.insert(&s.id);
        out.push(ToolStack { id: s.id.clone(), tools: ordered });
    }
    out
}

/// The stacks a group starts with: each run of tools next to each other that name the same stack.
pub fn default_stacks(tools: &[String], stack_of: &dyn Fn(&str) -> Option<String>) -> Vec<ToolStack> {
    let mut out = Vec::new();
    let mut run: Option<ToolStack> = None;
    for t in tools {
        match stack_of(t) {
            Some(id) if run.as_ref().is_some_and(|r| r.id == id) => run.as_mut().unwrap().tools.push(t.clone()),
            other => {
                if let Some(r) = run.take() {
                    if r.tools.len() > 1 {
                        out.push(r);
                    }
                }
                run = other.map(|id| ToolStack { id, tools: vec![t.clone()] });
            }
        }
    }
    if let Some(r) = run {
        if r.tools.len() > 1 {
            out.push(r);
        }
    }
    out
}

/// A stack with only the tools that show now; None when fewer than two are left.
pub fn visible_stack(s: &ToolStack, visible: &dyn Fn(&str) -> bool) -> Option<ToolStack> {
    let tools: Vec<String> = s.tools.iter().filter(|t| visible(t)).cloned().collect();
    (tools.len() > 1).then(|| ToolStack { id: s.id.clone(), tools })
}

/// One place on the rail: a tool of its own, or a stack of tools sharing one button.
#[derive(Clone, Debug, PartialEq)]
pub struct RailUnit {
    /// The stack's id, or the tool's own id when it stands alone.
    pub id: String,
    pub tools: Vec<String>,
    pub stack: bool,
}

/// A group's places on the rail, in order. A stack takes the place of its first tool. With `share` off every tool is a place of its own.
pub fn rail_units(tools: &[String], stacks: Option<&[ToolStack]>, share: bool) -> Vec<RailUnit> {
    let mut by_tool: HashMap<&str, &ToolStack> = HashMap::new();
    if share {
        for s in stacks.unwrap_or(&[]) {
            for t in &s.tools {
                if tools.contains(t) {
                    by_tool.insert(t, s);
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut done: HashSet<&str> = HashSet::new();
    for t in tools {
        if done.contains(t.as_str()) {
            continue;
        }
        let s = by_tool.get(t.as_str());
        let mine: Vec<String> = s.map(|s| s.tools.iter().filter(|x| tools.contains(x)).cloned().collect()).unwrap_or_default();
        match s {
            Some(s) if mine.len() >= 2 => {
                for x in &s.tools {
                    if tools.contains(x) {
                        done.insert(x);
                    }
                }
                out.push(RailUnit { id: s.id.clone(), tools: mine, stack: true });
            }
            _ => out.push(RailUnit { id: t.clone(), tools: vec![t.clone()], stack: false }),
        }
    }
    out
}

/// The tool a place's button stands for: the tool in use if it is in the stack; else (clicks to the last used) the one remembered;
/// else the first that works on this layer, or the first of all when none does.
pub fn front_of_unit(tools: &[String], current: &str, remembered: Option<&str>, off: &HashSet<String>, click: Option<StackClick>) -> String {
    let first_working = tools.iter().find(|t| !off.contains(*t)).or(tools.first()).cloned().unwrap_or_default();
    if click == Some(StackClick::First) {
        return first_working;
    }
    if tools.iter().any(|t| t == current) {
        return current.to_string();
    }
    if let Some(r) = remembered {
        if tools.iter().any(|t| t == r) && !off.contains(r) {
            return r.to_string();
        }
    }
    first_working
}

/// Tools the layer leaves off the rail that stay in their stack, greyed: hiding removes nothing.
pub fn greyed_in_stacks(stacks: &[ToolStack], shown: &HashSet<String>, pool: &HashSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    for s in stacks {
        for t in &s.tools {
            if pool.contains(t) && !shown.contains(t) {
                out.push(t.clone());
            }
        }
    }
    out
}

/// The arrangement's stacks with one taken apart.
pub fn without_stack(stacks: Option<&[ToolStack]>, id: &str) -> Vec<ToolStack> {
    stacks.unwrap_or(&[]).iter().filter(|s| s.id != id).cloned().collect()
}

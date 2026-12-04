//! Reset panels to defaults (`src/ui/dockBack.ts`), as plain functions: what a workspace's panels look like when they are the way it
//! comes, how to get there from where they are now, whether there is anything to do, and what Undo puts back.

use std::collections::{BTreeMap, HashSet};

use fl_format::load::js;
use serde_json::{Value, json};

use super::model::{Group, Layout, ZONES, groups_of, retain_tabs, shares_of};

/// What happens to panels that were moved out to a window of their own: docked back with the rest, or left where they are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowsBack {
    Dock,
    Leave,
}

impl WindowsBack {
    pub fn parse(s: &str) -> Option<WindowsBack> {
        match s {
            "dock" => Some(WindowsBack::Dock),
            "leave" => Some(WindowsBack::Leave),
            _ => None,
        }
    }
}

/// Which panels sit in a window now.
pub fn in_windows(l: &Layout) -> HashSet<String> {
    l.floats.iter().flat_map(|f| f.tabs.iter().cloned()).collect()
}

/// The layout the panels go back to. `target` is what the workspace comes with, already made to fit the panels that exist. Only
/// the panels change: where the tool rail sits, and which panels this layout has met, stay as they are now.
pub fn panels_back_layout(current: &Layout, target: &Layout, windows: WindowsBack) -> Layout {
    let mut next = target.clone();
    next.tools = current.tools.clone();
    let mut known = current.known.clone();
    for k in &next.known {
        if !known.contains(k) {
            known.push(k.clone());
        }
    }
    next.known = known;
    next.rail_at = current.rail_at.clone();
    if windows == WindowsBack::Leave && !current.floats.is_empty() {
        let away = in_windows(current);
        for z in ZONES {
            retain_tabs(&mut next[z], &|id| !away.contains(id));
        }
        next.hidden.retain(|id| !away.contains(id));
        let held: HashSet<&String> = current.floats.iter().map(|f| &f.id).collect();
        let mut floats: Vec<_> = next
            .floats
            .iter()
            .filter(|f| !held.contains(&f.id))
            .map(|f| {
                let mut f = f.clone();
                f.tabs.retain(|id| !away.contains(id));
                f
            })
            .filter(|f| !f.tabs.is_empty())
            .collect();
        floats.extend(current.floats.iter().cloned());
        next.floats = floats;
        for f in next.floats.iter_mut() {
            if f.active.as_ref().is_none_or(|a| !f.tabs.contains(a)) {
                f.active = f.tabs.first().cloned();
            }
        }
        // A panel left in its window keeps the name you gave it.
        let mut names: BTreeMap<String, String> = next.names.take().unwrap_or_default();
        let mut tidy: Vec<&String> = away.iter().collect();
        tidy.sort();
        for id in tidy {
            match current.names.as_ref().and_then(|n| n.get(id)) {
                Some(n) => {
                    names.insert(id.clone(), n.clone());
                }
                None => {
                    names.remove(id);
                }
            }
        }
        next.names = if names.is_empty() { None } else { Some(names) };
    }
    next
}

fn round3(n: f64) -> f64 {
    js::round(n * 1000.0) / 1000.0
}

/// What a person would call "the way the panels are": which panels are open, the group each sits in and the order of its tabs,
/// the size of each side and of each group in it, whether a side is folded away, the names, and the windows. Which tab is in
/// front, and where a window sits on the screen, are left out. The text is the same as today's `JSON.stringify` writes.
pub fn panels_signature(l: &Layout) -> String {
    let zones: Vec<Value> = ZONES
        .iter()
        .map(|z| {
            let s = &l[*z];
            let gs: Vec<Group> = groups_of(s);
            let empty = gs.iter().all(|g| g.tabs.is_empty());
            let any = gs.iter().any(|g| !g.tabs.is_empty());
            json!([z.name(), if empty { js::n(0.0) } else { js::n(s.size) }, s.collapsed && any, gs.iter().map(|g| g.tabs.clone()).collect::<Vec<_>>(), shares_of(s).into_iter().map(|v| js::n(round3(v))).collect::<Vec<_>>()])
        })
        .collect();
    let mut hidden = l.hidden.clone();
    hidden.sort();
    let names: Vec<Value> = l.names.iter().flat_map(|n| n.iter()).map(|(k, v)| json!([k, v])).collect();
    let floats: Vec<Value> = l.floats.iter().map(|f| json!([f.tabs, f.name.clone().unwrap_or_default()])).collect();
    json!({ "zones": zones, "hidden": hidden, "names": names, "floats": floats }).to_string()
}

/// True when putting the panels back would change something.
pub fn panels_differ(current: &Layout, target: &Layout, windows: WindowsBack) -> bool {
    panels_signature(current) != panels_signature(&panels_back_layout(current, target, windows))
}

/// What Undo puts back: the panels as they were, into the layout as it is now, so a tool rail moved since stays moved.
pub fn panels_restored(now: &Layout, before: &Layout) -> Layout {
    let mut next = now.clone();
    next.zones = before.zones.clone();
    next.floats = before.floats.clone();
    next.hidden = before.hidden.clone();
    next.names = before.names.clone();
    let mut known = now.known.clone();
    for k in &before.known {
        if !known.contains(k) {
            known.push(k.clone());
        }
    }
    next.known = known;
    next
}

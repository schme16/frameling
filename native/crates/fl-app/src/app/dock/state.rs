//! The dock's live state (`src/ui/dock.ts`): where every panel is (the left, right, bottom and top zones, or a floating
//! window), how big each zone is, and the workspaces (saved layouts). The pure model is `model.rs`. This is plain state with
//! no screen in it, so it is held to the same goldens: every call here is one the Electron dock makes, and after each one the
//! whole state is what today's code leaves.
//!
//! Where today's code writes to storage, this sets `save_due`; the host writes the settings file when it sees it.

use std::collections::{BTreeMap, HashSet};

use fl_format::load::js;
use serde_json::{Map, Value};

use super::lock::{LockKind, Locks, is_locked_in, merge_locks, saved_locks, sanitize_lock_map, with_lock};
use super::model::*;

/// What the dock needs to know about a registered panel.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelMeta {
    pub id: String,
    pub zone: Zone,
    pub starts_away: bool,
}

impl PanelMeta {
    pub fn from_def(p: &fl_doc::registry::PanelDef) -> PanelMeta {
        PanelMeta { id: p.id.clone(), zone: Zone::parse(&p.zone).unwrap_or(Zone::Right), starts_away: p.starts_away == Some(true) }
    }
}

pub const DOCK_VERSION: u32 = 2;

/// The tools the Pixel workspace shows on a pixel layer, drawing tools first.
pub const PIXEL_TOOLS: [&str; 31] = [
    "pencil", "eraser", "fill", "shade", "dither", "gradient", "spray", "soft-brush", "airbrush", "highlighter", "soft-eraser", "smudge", "charcoal", "pixel-brush", "clone-stamp", "blur-brush", "sharpen-brush", "line", "rect", "ellipse", "polygon", "star", "text",
    "pixel-select", "pixel-select-lasso", "pixel-select-polygon", "pixel-select-magnetic", "pixel-select-wand", "eyedropper", "hand", "zoom",
];
/// The tools only the native app has, and the tool each sits after on the Pixel workspace's strip.
pub const NATIVE_PIXEL_TOOLS: [(&str, &str); 2] = [("jumble", "spray"), ("lasso-fill", "fill")];

/// The Pixel workspace's own list of tools with the native-only ones placed beside their neighbours, when the list is the untouched one (a
/// strip somebody arranged is left as they made it).
pub fn with_native_tools(list: Vec<String>) -> Vec<String> {
    if list.iter().map(String::as_str).ne(PIXEL_TOOLS) {
        return list;
    }
    let mut out = list;
    for (tool, after) in NATIVE_PIXEL_TOOLS {
        if let Some(i) = out.iter().position(|t| t == after) {
            out.insert(i + 1, tool.to_string());
        }
    }
    out
}

/// Panels the Pixel workspace starts with closed.
pub const PIXEL_HIDDEN: [&str; 6] = ["rig", "lipsync", "text", "particles", "camera", "symbol-props"];

#[derive(Clone, PartialEq, Debug)]
pub struct DockState {
    pub layout: Layout,
    /// True until the first sync after a fresh start, so the first layout is built from every panel, in order.
    pub fresh: Option<bool>,
    pub workspace_id: String,
    pub user: Vec<Workspace>,
    /// What the person changed in each workspace's tool rail, by workspace id (carried as it is).
    pub rails: Option<Map<String, Value>>,
    pub rail_widths: Option<Map<String, Value>>,
    pub locks: Option<BTreeMap<String, Locks>>,
    pub menus: Option<Map<String, Value>>,
}

impl DockState {
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("layout".into(), self.layout.to_json());
        if let Some(f) = self.fresh {
            m.insert("fresh".into(), f.into());
        }
        m.insert("workspaceId".into(), self.workspace_id.clone().into());
        m.insert("user".into(), Value::Array(self.user.iter().map(Workspace::to_json).collect()));
        if let Some(r) = &self.rails {
            m.insert("rails".into(), Value::Object(r.clone()));
        }
        if let Some(r) = &self.rail_widths {
            m.insert("railWidths".into(), Value::Object(r.clone()));
        }
        if let Some(l) = &self.locks {
            m.insert("locks".into(), Value::Object(l.iter().map(|(k, v)| (k.clone(), v.to_json())).collect()));
        }
        if let Some(r) = &self.menus {
            m.insert("menus".into(), Value::Object(r.clone()));
        }
        Value::Object(m)
    }
}

fn nonempty(m: Map<String, Value>) -> Option<Map<String, Value>> {
    if m.is_empty() { None } else { Some(m) }
}

// ---------------------------------------------------------------- the built-in workspaces

fn is_help(p: &PanelMeta) -> bool {
    p.id.contains("help")
}
fn is_colour(p: &PanelMeta) -> bool {
    p.id.contains("color") || p.id.contains("colour") || p.id.contains("palette") || p.id.contains("swatch")
}

/// Panels in their registered zones, in order, the first one (that isn't help) showing.
fn layout_from(panels: &[PanelMeta], place: &dyn Fn(&PanelMeta) -> Zone, order: &dyn Fn(&PanelMeta, &PanelMeta) -> std::cmp::Ordering) -> Layout {
    let mut l = empty_layout();
    let mut sorted: Vec<&PanelMeta> = panels.iter().collect();
    sorted.sort_by(|a, b| (is_help(a) as i32).cmp(&(is_help(b) as i32)).then_with(|| order(a, b)));
    // Panels that start put away are closed, the same state as one the person closed.
    for p in sorted {
        if p.starts_away {
            l.hidden.push(p.id.clone());
        } else {
            l[place(p)].tabs.push(p.id.clone());
        }
    }
    for z in ZONES {
        l[z].active = l[z].tabs.first().cloned();
    }
    l.known = panels.iter().map(|p| p.id.clone()).collect();
    // Where the rail puts a panel other than in its usual group (Library: the end). Only a new layout says so.
    let rail_at: BTreeMap<String, String> = panels.iter().filter_map(|p| START_RAIL_AT.iter().find(|(k, _)| *k == p.id).map(|(k, g)| (k.to_string(), g.to_string()))).collect();
    if !rail_at.is_empty() {
        l.rail_at = Some(rail_at);
    }
    l
}

/// Colours first and Palette directly under it, on the right, so the colours you draw with are always in the same place. The front
/// panel stays as it was (`leadWithColours` in `dock.ts`).
fn lead_with_colours(l: &mut Layout) {
    let right = &mut l[Zone::Right].tabs;
    for id in ["palette", "colors"] {
        if let Some(at) = right.iter().position(|t| t == id).filter(|a| *a > 0) {
            let t = right.remove(at);
            right.insert(0, t);
        }
    }
}

/// What the three built-in workspaces say about the tool rail (`rails.json`, written by TypeScript).
pub static RAILS: &str = include_str!("../../../../../data/dock/rails.json");

/// The three layouts that come with the app. They're built from whatever panels are registered.
pub fn builtin_workspaces(panels: &[PanelMeta]) -> Vec<Workspace> {
    let rails: Value = serde_json::from_str(RAILS).expect("rails.json");
    let none = |_: &PanelMeta, _: &PanelMeta| std::cmp::Ordering::Equal;
    let mut draw = layout_from(panels, &|p| p.zone, &none);
    lead_with_colours(&mut draw);
    // Wide enough for Tool options, a named Colours tab and the +N button; tall enough for the timeline buttons and two layer rows.
    draw[Zone::Right].size = 316.0;
    draw[Zone::Bottom].size = 260.0;

    // Animate: the timeline gets room. Its own layer column already lists the layers, so the Layers panel is a tab away.
    let mut animate = layout_from(panels, &|p| p.zone, &none);
    lead_with_colours(&mut animate);
    animate[Zone::Bottom].size = 330.0;
    animate[Zone::Right].size = 316.0;

    // Pixel: a big palette on the left where it's always in reach, the real-size Preview leading the right, and the panels
    // pixel art never needs tucked away.
    let preview_first = |a: &PanelMeta, b: &PanelMeta| ((b.id == "preview") as i32).cmp(&((a.id == "preview") as i32));
    let mut pixel = layout_from(panels, &|p| if is_colour(p) { Zone::Left } else { p.zone }, &preview_first);
    pixel[Zone::Left].size = 280.0;
    if pixel[Zone::Left].tabs.iter().any(|t| t == "palette") {
        let mut tabs = vec!["palette".to_string()];
        tabs.extend(pixel[Zone::Left].tabs.iter().filter(|t| *t != "palette").cloned());
        pixel[Zone::Left].tabs = tabs;
        pixel[Zone::Left].active = Some("palette".into());
    }
    for id in PIXEL_HIDDEN {
        for z in ZONES {
            pixel[z].tabs.retain(|t| t != id);
        }
        if panels.iter().any(|p| p.id == id) {
            pixel.hidden.push(id.to_string());
        }
    }
    for z in ZONES {
        let ok = pixel[z].active.as_ref().is_some_and(|a| pixel[z].tabs.contains(a));
        if !ok {
            pixel[z].active = pixel[z].tabs.first().cloned();
        }
    }
    // Slices sit right after Preview and Tool options, not at the back of a long row of tabs.
    {
        let right = &mut pixel[Zone::Right].tabs;
        if let Some(at) = right.iter().position(|t| t == "slices") {
            right.remove(at);
            let base = right.iter().position(|t| t == "tool-options").unwrap_or(0);
            right.insert((base + 1).min(right.len()), "slices".into());
        }
    }
    pixel[Zone::Right].size = 264.0;
    pixel[Zone::Bottom].size = 260.0;

    let ws = |id: &str, name: &str, about: &str, layout: Layout| Workspace {
        id: id.into(),
        name: name.into(),
        builtin: true,
        about: Some(about.into()),
        layout,
        pixel: false,
        tools: None,
        rail: rails.get(id).cloned(),
        rail_width: None,
        locks: None,
        menus: None,
    };
    let mut out = vec![
        ws("draw", "Draw", "Tools and colours close at hand, with a small timeline underneath once the drawing has animation. Scripts opens in that same drawer (Ctrl+Shift+J).", draw),
        ws("animate", "Animate", "A tall timeline across the bottom, with its layer list down the side. On a drawing with no animation, an Add animation button stands where the timeline goes. The Layers panel is a tab away for long lists. Scripts opens in that same drawer (Ctrl+Shift+J).", animate),
        ws("pixel", "Pixel", "For pixel art: only the pixel tools, a big palette on the left and a real-size Preview. Scripts opens in a drawer along the bottom (Ctrl+Shift+J).", pixel),
    ];
    out[2].pixel = true;
    out[2].tools = Some(Map::from_iter([("pixel".to_string(), Value::Array(PIXEL_TOOLS.iter().map(|t| Value::from(*t)).collect()))]));
    out
}

// ---------------------------------------------------------------- fitting a layout to the panels there are

/// Fixes a layout against the registered panels: drops ones that no longer exist, places new ones, and brings an older saved
/// layout up to date.
pub fn reconcile_value(raw: &Value, panels: &[PanelMeta], ids: &mut IdGen) -> Layout {
    let mut l = normalise_layout(raw, ids);
    let have: HashSet<&str> = panels.iter().map(|p| p.id.as_str()).collect();
    for z in ZONES {
        retain_tabs(&mut l[z], &|id| have.contains(id));
    }
    for f in l.floats.iter_mut() {
        f.tabs.retain(|id| have.contains(id.as_str()));
        if f.active.as_ref().is_none_or(|a| !f.tabs.contains(a)) {
            f.active = f.tabs.first().cloned();
        }
    }
    l.floats.retain(|f| !f.tabs.is_empty());
    let placed: HashSet<String> = placed_ids(&l).into_iter().collect();
    l.hidden.retain(|id| have.contains(id.as_str()) && !placed.contains(id));
    if let Some(names) = l.names.as_mut() {
        names.retain(|id, _| have.contains(id.as_str()));
        if names.is_empty() {
            l.names = None;
        }
    }
    let mut known: Vec<String> = l.known.clone();
    for p in panels {
        if known.contains(&p.id) || placed.contains(&p.id) || l.hidden.contains(&p.id) {
            continue;
        }
        known.push(p.id.clone());
        // A panel this layout has never met and that starts put away goes to the closed list, not onto the rail.
        if p.starts_away {
            l.hidden.push(p.id.clone());
            continue;
        }
        l[p.zone].tabs.push(p.id.clone());
        if l[p.zone].active.is_none() {
            l[p.zone].active = Some(p.id.clone());
        }
    }
    for p in panels {
        if !known.contains(&p.id) {
            known.push(p.id.clone());
        }
    }
    l.known = known;
    l
}

pub fn reconcile(layout: &Layout, panels: &[PanelMeta], ids: &mut IdGen) -> Layout {
    reconcile_value(&layout.to_json(), panels, ids)
}

// ---------------------------------------------------------------- the live state

fn valid_ws_key(id: &str) -> bool {
    is_workspace_id(id) && id != "__proto__"
}

pub struct DockModel {
    pub state: DockState,
    pub panels: Vec<PanelMeta>,
    pub ids: IdGen,
    /// The screen's size, for keeping new windows on it (None when windows live on any screen: the native default).
    pub win: Option<(f64, f64)>,
    /// A change that wants writing out has been made.
    pub save_due: bool,
    /// Counts every change, saved or not, so a screen can tell when to look again.
    pub revision: u64,
    /// Properties sections something wants in view (a tutorial step): the dock opens and scrolls to them the next time it draws.
    pub reveal: Vec<String>,
    /// The help-picture harness asked for the section at the top of the list (`panel <id>` in the `--cmd-file`).
    pub reveal_top: bool,
}

impl DockModel {
    pub fn new(panels: Vec<PanelMeta>, ids: IdGen) -> DockModel {
        DockModel { state: DockState { layout: empty_layout(), fresh: Some(true), workspace_id: "draw".into(), user: vec![], rails: None, rail_widths: None, locks: None, menus: None }, panels, ids, win: None, save_due: false, revision: 0, reveal: Vec::new(), reveal_top: false }
    }

    /// The dock as it was saved (`initial()`): a layout tidied, the workspaces, what is locked. Nothing saved is a fresh start.
    pub fn from_saved(saved: Option<&Value>, panels: Vec<PanelMeta>, mut ids: IdGen) -> DockModel {
        let mut m = DockModel::new(panels, IdGen::default());
        let Some(Value::Object(s)) = saved else {
            m.ids = ids;
            return m;
        };
        let user = sanitize_workspaces(s.get("user").unwrap_or(&Value::Null), &mut ids);
        if !s.get("layout").is_some_and(Value::is_object) {
            m.state.user = user;
            m.ids = ids;
            return m;
        }
        let mut layout = normalise_layout(&s["layout"], &mut ids);
        let workspace_id = s.get("workspaceId").and_then(Value::as_str).unwrap_or("draw").to_string();
        let mut rails = Map::new();
        if let Some(Value::Object(o)) = s.get("rails") {
            for (id, v) in o.iter().take(64) {
                if valid_ws_key(id) {
                    if let Some(g) = super::toolrail::arrange::sanitize_groups(v, false) {
                        rails.insert(id.clone(), super::toolrail::arrange::groups_to_value(&g));
                    }
                }
            }
        }
        // Before each workspace had its own rail there was one arrangement, in the layout.
        if let Some(g) = layout.tools.groups.take() {
            rails.entry(workspace_id.clone()).or_insert(g);
        }
        let mut widths = Map::new();
        if let Some(Value::Object(o)) = s.get("railWidths") {
            for (id, v) in o.iter().take(64) {
                if let (true, Some(w)) = (valid_ws_key(id), js::fin(Some(v)).map(js::round)) {
                    if (20.0..=RAIL_MAX).contains(&w) {
                        widths.insert(id.clone(), js::n(w));
                    } else if w > RAIL_MAX {
                        widths.insert(id.clone(), js::n(RAIL_MAX));
                    }
                }
            }
        }
        let locks: BTreeMap<String, Locks> = sanitize_lock_map(s.get("locks").unwrap_or(&Value::Null)).into_iter().collect();
        let menus = match s.get("menus") {
            Some(Value::Object(o)) if !o.is_empty() => Some(o.clone()),
            _ => None,
        };
        m.state = DockState { layout, fresh: None, workspace_id, user, rails: nonempty(rails), rail_widths: nonempty(widths), locks: if locks.is_empty() { None } else { Some(locks) }, menus };
        m.ids = ids;
        m
    }

    /// What is written to the settings file.
    pub fn saved_json(&self) -> Value {
        let mut v = self.state.to_json();
        if let Value::Object(o) = &mut v {
            o.insert("v".into(), DOCK_VERSION.into());
        }
        v
    }

    pub fn panel(&self, id: &str) -> Option<&PanelMeta> {
        self.panels.iter().find(|p| p.id == id)
    }

    /// Where a panel was made to go: its own zone, or the right side when it isn't registered.
    pub fn home_of(&self, id: &str) -> Zone {
        self.panel(id).map_or(Zone::Right, |p| p.zone)
    }

    pub fn layout(&self) -> &Layout {
        &self.state.layout
    }

    // ------------------------------------------------------------ committing

    pub(super) fn commit(&mut self, next: DockState) {
        self.state = next;
        self.save_due = true;
        self.revision += 1;
    }

    /// Replaces the layout with what a pure function made of it. Nothing changes when it hands nothing back.
    fn apply(&mut self, f: impl FnOnce(&Layout, &mut IdGen) -> Option<Layout>, persist: bool) {
        let Some(layout) = f(&self.state.layout, &mut self.ids) else { return };
        self.state.layout = layout;
        self.revision += 1;
        if persist {
            self.save_due = true;
        }
    }

    /// Writes the layout out (after changes that were made without saving, like a window being dragged).
    pub fn flush(&mut self) {
        self.save_due = true;
    }

    /// Call once everything has registered (and again if a panel registers later).
    pub fn sync_panels(&mut self) {
        if self.state.fresh == Some(true) {
            let ws = builtin_workspaces(&self.panels);
            let w = ws.iter().find(|x| x.id == self.state.workspace_id).unwrap_or(&ws[0]);
            let mut next = self.state.clone();
            next.fresh = Some(false);
            next.layout = w.layout.clone();
            self.commit(next);
            return;
        }
        let layout = reconcile(&self.state.layout, &self.panels.clone(), &mut self.ids);
        if layout != self.state.layout {
            let mut next = self.state.clone();
            next.layout = layout;
            self.commit(next);
        }
    }

    /// For tests: the start the Electron dock's own tests use.
    pub fn reset_dock(&mut self) {
        let draw = builtin_workspaces(&self.panels).remove(0);
        self.commit(DockState { layout: draw.layout, fresh: Some(false), workspace_id: "draw".into(), user: vec![], rails: None, rail_widths: None, locks: None, menus: None });
    }

    // ------------------------------------------------------------ questions

    pub fn is_visible(&self, id: &str) -> bool {
        locate(&self.state.layout, id).is_some()
    }
    pub fn zone_of(&self, id: &str) -> Option<Zone> {
        match locate(&self.state.layout, id) {
            Some(Place::Zone { zone, .. }) => Some(zone),
            _ => None,
        }
    }
    pub fn place_of(&self, id: &str) -> Option<Place> {
        locate(&self.state.layout, id)
    }

    // ------------------------------------------------------------ calls

    pub fn set_active(&mut self, zone: Zone, id: &str) {
        self.apply(|l, _| match locate(l, id) {
            Some(Place::Zone { zone: z, .. }) if z == zone => front_panel(l, id),
            _ => None,
        }, true);
    }

    /// Makes a panel the front tab of a floating window and brings the window to the front.
    pub fn set_float_active(&mut self, float_id: &str, id: &str) {
        self.apply(|l, _| match locate(l, id) {
            Some(Place::Float(f)) if f == float_id => front_panel(l, id),
            _ => None,
        }, true);
    }

    pub fn resize_zone(&mut self, zone: Zone, size: f64, persist: bool) {
        let mut next = self.state.clone();
        next.layout[zone].size = clamp_size(zone, size);
        if persist {
            self.commit(next);
        } else {
            self.state = next;
            self.revision += 1;
        }
    }

    /// Folds a zone away or opens it again. (Whether there is room to open it is the screen's to say.)
    pub fn toggle_collapsed(&mut self, zone: Zone, to: Option<bool>) {
        let mut next = self.state.clone();
        next.layout[zone].collapsed = to.unwrap_or(!next.layout[zone].collapsed);
        self.commit(next);
    }

    /// Puts a panel somewhere: a zone or window at a position, or a new window. Works for panels anywhere and for closed ones.
    pub fn place_panel(&mut self, id: &str, to: &DropTarget) {
        if self.panel(id).is_none() {
            return;
        }
        let win = self.win;
        self.apply(|l, ids| move_panel_to(l, id, to, win, ids), true);
    }

    /// Puts a panel in a zone at a position (the end by default).
    pub fn move_panel(&mut self, id: &str, zone: Zone, index: Option<i64>) {
        self.place_panel(id, &DropTarget::zone_at(zone, index));
    }

    /// Gives a panel a window of its own, near the middle of the screen unless told where.
    pub fn float_panel(&mut self, id: &str, at: Option<(f64, f64)>) {
        let w = self.win.map_or(1200.0, |s| s.0);
        let n = self.state.layout.floats.len() as f64;
        let (x, y) = at.unwrap_or((js::round(w / 2.0 - 190.0) + n * 28.0, 120.0 + n * 28.0));
        self.place_panel(id, &DropTarget::new_float(x, y));
    }

    /// Gives a panel a window at an exact place and size.
    pub fn float_placement(&mut self, id: &str, x: f64, y: f64, w: f64, h: f64) {
        self.place_panel(id, &DropTarget::NewFloat { x, y, w: Some(w), h: Some(h) });
    }

    /// Puts a window's whole group into a zone or another window.
    pub fn move_float_to(&mut self, float_id: &str, to: &DropTarget) {
        self.apply(|l, _| move_group_to(l, float_id, to), true);
    }

    /// Docks a window back: its panels return to the zones they were made for.
    pub fn dock_float_back(&mut self, float_id: &str) {
        let homes: Vec<(String, Zone)> = self.panels.iter().map(|p| (p.id.clone(), p.zone)).collect();
        self.apply(|l, _| dock_float(l, float_id, &|id| homes.iter().find(|(i, _)| i == id).map_or(Zone::Right, |h| h.1)), true);
    }

    pub fn dock_everything_back(&mut self) {
        let homes: Vec<(String, Zone)> = self.panels.iter().map(|p| (p.id.clone(), p.zone)).collect();
        self.apply(|l, _| Some(dock_all_floats(l, &|id| homes.iter().find(|(i, _)| i == id).map_or(Zone::Right, |h| h.1))), true);
    }

    /// Closes a window and its panels (they're in the panel list to bring back).
    pub fn close_float_window(&mut self, float_id: &str) {
        self.apply(|l, _| close_float(l, float_id), true);
    }

    pub fn raise_float_window(&mut self, float_id: &str) {
        self.apply(|l, _| raise_float(l, float_id), false);
    }

    /// Moves or resizes a window. `persist` false while it is being dragged (call `flush` when it lets go).
    pub fn set_float_window_box(&mut self, float_id: &str, x: Option<f64>, y: Option<f64>, w: Option<f64>, h: Option<f64>, persist: bool) {
        self.apply(|l, _| Some(set_float_box(l, float_id, x, y, w, h)), persist);
    }

    /// Makes a window bigger or smaller by a step (negative = smaller) from the keyboard, kept on screen.
    pub fn resize_float_by(&mut self, float_id: &str, dw: f64, dh: f64) -> Option<(f64, f64)> {
        let f = self.state.layout.floats.iter().find(|x| x.id == float_id)?.clone();
        let (w, h) = resize_box((f.x, f.y, f.w, f.h), dw, dh, self.win);
        self.apply(|l, _| Some(set_float_box(l, float_id, None, None, Some(w), Some(h))), true);
        Some((w, h))
    }

    /// Puts a window back to the size new windows start with.
    pub fn reset_float_size(&mut self, float_id: &str) -> Option<(f64, f64)> {
        let f = self.state.layout.floats.iter().find(|x| x.id == float_id)?.clone();
        self.resize_float_by(float_id, FLOAT_DEFAULT.0 - f.w, FLOAT_DEFAULT.1 - f.h)
    }

    /// The line between stacked groups moved (`first` is the first group's share of the zone).
    pub fn set_group_split(&mut self, zone: Zone, boundary: i64, first: f64, persist: bool) {
        self.apply(|l, _| split_groups_at(l, zone, boundary, first), persist);
    }
    pub fn nudge_group_split(&mut self, zone: Zone, boundary: i64, by: f64) {
        self.apply(|l, _| nudge_split(l, zone, boundary, by), true);
    }
    pub fn even_group_split(&mut self, zone: Zone, boundary: i64) {
        self.apply(|l, _| even_split(l, zone, boundary), true);
    }
    /// A group joined into the one before it.
    pub fn join_group(&mut self, zone: Zone, group: i64) {
        self.apply(|l, _| join_group_up(l, zone, group), true);
    }
    /// Every group of a zone made one.
    pub fn join_groups(&mut self, zone: Zone) {
        self.apply(|l, _| join_all_groups(l, zone), true);
    }
    pub fn rename_panel(&mut self, id: &str, name: &str) {
        self.apply(|l, _| Some(rename_panel_in(l, id, name)), true);
    }
    pub fn rename_float(&mut self, float_id: &str, name: &str) {
        self.apply(|l, _| Some(rename_float_in(l, float_id, name)), true);
    }
    pub fn place_tools(&mut self, place: ToolsPlace, at: Option<(f64, f64)>, persist: bool) {
        self.apply(|l, _| Some(place_tools_in(l, place, at)), persist);
    }

    /// The Tool options panel starts closed now that the tool bar carries the main settings. A saved layout that is still the one that came
    /// with the app, with the panel open and nothing else moved, is brought up to date; one the person has arranged is left alone. Returns
    /// whether it closed the panel. The host asks once, so a panel opened again by hand stays open.
    pub fn close_untouched_tool_options(&mut self) -> bool {
        const ID: &str = "tool-options";
        let live = &self.state.layout;
        if !matches!(self.state.workspace_id.as_str(), "draw" | "animate" | "pixel") || !matches!(locate(live, ID), Some(Place::Zone { .. })) || !live.floats.is_empty() {
            return false;
        }
        let Some(came_with) = builtin_workspaces(&self.panels).into_iter().find(|w| w.id == self.state.workspace_id) else { return false };
        let came_with = reconcile(&came_with.layout, &self.panels.clone(), &mut self.ids);
        // Without the panel, every zone holds just what the app's own layout holds.
        let Some(without) = close_panel(live, ID) else { return false };
        let same = ZONES.iter().all(|z| without[*z].tabs == came_with[*z].tabs && without[*z].more == came_with[*z].more);
        if !same || self.panels.iter().find(|p| p.id == ID).is_none_or(|p| !p.starts_away) {
            return false;
        }
        self.apply(|l, _| close_panel(l, ID), true);
        true
    }

    pub fn hide_panel(&mut self, id: &str) {
        self.apply(|l, _| close_panel(l, id), true);
    }

    pub fn show_panel(&mut self, id: &str) {
        let Some(zone) = self.panel(id).map(|p| p.zone) else { return };
        if locate(&self.state.layout, id).is_some() {
            self.apply(|l, _| front_panel(l, id), true);
        } else {
            self.move_panel(id, zone, None);
        }
    }

    /// Brings one panel forward and scrolls its heading to the top of the list (for the help pictures: it never hides a panel, as
    /// the View menu's toggle does).
    pub fn reveal_at_top(&mut self, id: &str) {
        self.reveal(&[id]);
        self.reveal_top = true;
    }

    /// Puts these panels where they can be seen: brought into the layout when they were put away, brought forward, and (as the dock draws)
    /// opened and scrolled to. A tutorial step uses it for the panels its words name.
    pub fn reveal(&mut self, ids: &[&str]) {
        for id in ids {
            if self.panel(id).is_some() {
                self.show_panel(id);
                self.reveal.push((*id).to_string());
            }
        }
    }

    /// Brings a panel forward only when that hides nothing the person chose to look at. Says what it left in front, or None.
    pub fn show_panel_gently(&mut self, id: &str, is_sect: &dyn Fn(&str) -> bool) -> Option<String> {
        let l = &self.state.layout;
        let at = locate(l, id)?;
        if let Place::Zone { zone, .. } = &at {
            if l[*zone].collapsed {
                return None;
            }
        }
        if let Some(front) = covered_by(l, id, is_sect) {
            return Some(front);
        }
        self.apply(|l, _| front_panel(l, id), true);
        None
    }

    /// Puts one panel over another in a zone (each front of its own group), opening whichever was hidden.
    pub fn stack_panels_in(&mut self, top: &str, bottom: &str, zone: Zone, top_share: f64) {
        if self.panel(top).is_none() || self.panel(bottom).is_none() {
            let one = if self.panel(top).is_some() { top } else { bottom };
            return self.show_panel(one);
        }
        self.apply(|l, ids| stack_panels(l, top, bottom, zone, top_share, ids), true);
    }

    /// Opens a hidden panel, or closes a panel that's showing at the front. A panel hiding behind another tab comes forward.
    pub fn toggle_panel(&mut self, id: &str) {
        let l = &self.state.layout;
        if locate(l, id).is_none() || !is_front(l, id) {
            return self.show_panel(id);
        }
        self.hide_panel(id);
    }

    // ------------------------------------------------------------ the menus, kept with the workspace

    /// What a saved workspace or workspace file brings for the menus, if anything.
    fn menus_brought(&self) -> Option<crate::app::shell::menu_edits::MenuEdits> {
        use crate::app::shell::menu_edits::clean_brought;
        self.state.user.iter().find(|w| w.id == self.state.workspace_id).and_then(|w| w.menus.as_ref()).and_then(clean_brought)
    }

    /// The menu changes in force: the person's own for this workspace, else the ones it brings, else none (`menuEditsOf`).
    pub fn menu_edits(&self) -> crate::app::shell::menu_edits::MenuEdits {
        use crate::app::shell::menu_edits::sanitize_menu_edits;
        let own = self.state.menus.as_ref().and_then(|m| m.get(&self.state.workspace_id)).filter(|v| v.is_object()).map(sanitize_menu_edits);
        own.or_else(|| self.menus_brought()).unwrap_or_default()
    }

    /// Sets the menu changes for the workspace the person is in. Kept with the workspace, and in its file when it is saved
    /// (`setWorkspaceMenus`).
    pub fn set_workspace_menus(&mut self, next: &crate::app::shell::menu_edits::MenuEdits) {
        use crate::app::shell::menu_edits::{own_after, sanitize_menu_map, with_menu_entry};
        let brought = self.menus_brought();
        let own = own_after(next, brought.as_ref());
        let now = self.state.menus.as_ref().map(|m| sanitize_menu_map(&Value::Object(m.clone())));
        let map = with_menu_entry(now.as_ref(), &self.state.workspace_id, own);
        let menus: Option<Map<String, Value>> = map.map(|m| m.0.iter().map(|(k, e)| (k.clone(), e.to_json())).collect());
        if menus == self.state.menus {
            return;
        }
        let mut s = self.state.clone();
        s.menus = menus;
        self.commit(s);
    }

    // ------------------------------------------------------------ the rail, widths, locks

    pub fn locks_of(&self) -> Locks {
        let brought = self.state.user.iter().find(|w| w.id == self.state.workspace_id).and_then(|w| Locks::clean(w.locks.as_ref(), false));
        merge_locks(brought.as_ref(), self.state.locks.as_ref().and_then(|l| l.get(&self.state.workspace_id)))
    }

    pub fn is_locked(&self, kind: LockKind) -> bool {
        is_locked_in(Some(&self.locks_of()), kind)
    }

    /// Locks or unlocks the tool rail or the panels in the current workspace.
    pub fn set_lock(&mut self, kind: LockKind, on: bool) {
        let s = &self.state;
        let id = s.workspace_id.clone();
        let brought = s.user.iter().find(|w| w.id == id).and_then(|w| Locks::clean(w.locks.as_ref(), false));
        let own = with_lock(s.locks.as_ref().and_then(|l| l.get(&id)), brought.as_ref(), kind, on);
        let mut locks = s.locks.clone().unwrap_or_default();
        match own {
            Some(o) => {
                locks.insert(id, o);
            }
            None => {
                locks.remove(&id);
            }
        }
        if locks == s.locks.clone().unwrap_or_default() {
            return;
        }
        let mut next = s.clone();
        next.locks = if locks.is_empty() { None } else { Some(locks) };
        self.commit(next);
    }


    // ------------------------------------------------------------ the tool rail's own arrangement and width

    /// What a workspace's tool rail starts with: what it brings (the built-in ones, or the one it was saved with).
    pub fn default_rail_of(&self, workspace_id: &str) -> Option<Vec<super::toolrail::arrange::ToolGroup>> {
        let v: Value = serde_json::from_str(RAILS).ok()?;
        v.get(workspace_id).cloned().or_else(|| self.state.user.iter().find(|w| w.id == workspace_id).and_then(|w| w.rail.clone())).and_then(|v| super::toolrail::arrange::groups_from_value(&v))
    }

    /// The arrangement to use in the current workspace: the person's own for it, or what it brings.
    pub fn rail_of(&self) -> Option<Vec<super::toolrail::arrange::ToolGroup>> {
        let id = &self.state.workspace_id;
        self.state.rails.as_ref().and_then(|r| r.get(id)).and_then(super::toolrail::arrange::groups_from_value).or_else(|| self.default_rail_of(id))
    }

    /// Saves how the current workspace's tool rail is grouped (None, or what the workspace brings, goes back to its default).
    pub fn set_tool_groups(&mut self, groups: Option<Vec<super::toolrail::arrange::ToolGroup>>, tools: &[super::toolrail::arrange::ToolRef]) {
        use super::toolrail::arrange::{groups_to_value, resolve_groups};
        let s = self.state.clone();
        let id = s.workspace_id.clone();
        let mut rails = s.rails.clone().unwrap_or_default();
        let brought = self.default_rail_of(&id);
        let same = groups.as_ref().is_some_and(|g| resolve_groups(Some(g), tools) == resolve_groups(brought.as_deref(), tools));
        match (&groups, same) {
            (Some(g), false) => {
                rails.insert(id, groups_to_value(g));
            }
            _ => {
                rails.remove(&id);
            }
        }
        if rails == s.rails.clone().unwrap_or_default() {
            return;
        }
        let mut next = s;
        next.rails = nonempty(rails);
        self.commit(next);
    }

    /// The width to use for the current workspace's tool rail: the person's own for it, or what it brings (None = the natural width).
    pub fn rail_width_of(&self) -> Option<f64> {
        let id = &self.state.workspace_id;
        self.state.rail_widths.as_ref().and_then(|r| r.get(id)).and_then(Value::as_f64).or_else(|| self.default_rail_width_of(id))
    }

    pub fn default_rail_width_of(&self, workspace_id: &str) -> Option<f64> {
        self.state.user.iter().find(|w| w.id == workspace_id).and_then(|w| w.rail_width)
    }

    /// Saves how wide the current workspace's tool rail is. None, or what the workspace brings, goes back to its default. `persist`
    /// false while the edge is being dragged (call `flush` when it lets go).
    pub fn set_rail_width(&mut self, width: Option<f64>, persist: bool) {
        let s = self.state.clone();
        let id = s.workspace_id.clone();
        let mut widths = s.rail_widths.clone().unwrap_or_default();
        match width {
            Some(w) if Some(w) != self.default_rail_width_of(&id) => {
                widths.insert(id, js::n(w));
            }
            _ => {
                widths.remove(&id);
            }
        }
        if widths == s.rail_widths.clone().unwrap_or_default() {
            return;
        }
        let mut next = s;
        next.rail_widths = nonempty(widths);
        if persist {
            self.commit(next);
        } else {
            self.state = next;
            self.revision += 1;
        }
    }

    // ------------------------------------------------------------ workspaces

    pub fn list_workspaces(&self) -> Vec<Workspace> {
        let mut v = builtin_workspaces(&self.panels);
        v.extend(self.state.user.iter().cloned());
        v
    }

    pub fn current_workspace(&self) -> Option<Workspace> {
        self.list_workspaces().into_iter().find(|w| w.id == self.state.workspace_id)
    }

    pub fn apply_workspace(&mut self, id: &str) -> bool {
        let Some(w) = self.list_workspaces().into_iter().find(|x| x.id == id) else { return false };
        let s = self.state.clone();
        let panels = self.panels.clone();
        let mut layout = reconcile(&w.layout, &panels, &mut self.ids);
        // The ones that come with the app only say where panels go: the person's own panel names and where the tool rail sits stay.
        if w.builtin {
            layout.tools = s.layout.tools.clone();
            if let Some(n) = &s.layout.names {
                layout.names = Some(n.clone());
            }
        }
        layout.tools.groups = None;
        let mut next = s;
        next.workspace_id = w.id.clone();
        next.layout = layout;
        self.commit(next);
        true
    }

    /// The panels of the current workspace as it comes (or was saved), made to fit the panels there are. Nothing is changed.
    pub fn workspace_layout_now(&mut self) -> Layout {
        let w = self.current_workspace().unwrap_or_else(|| builtin_workspaces(&self.panels).remove(0));
        let panels = self.panels.clone();
        reconcile(&w.layout, &panels, &mut self.ids)
    }

    /// What `workspace_layout_now` gives, from a shared borrow.
    pub fn layout_now(&self) -> Layout {
        let w = self.current_workspace().unwrap_or_else(|| builtin_workspaces(&self.panels).remove(0));
        let mut ids = self.ids.clone();
        reconcile(&w.layout, &self.panels, &mut ids)
    }

    /// Replaces the layout with one made by a pure function from the layout there is now, and saves it.
    pub fn set_panel_layout(&mut self, f: impl FnOnce(&Layout) -> Layout) {
        self.apply(|l, _| Some(f(l)), true);
    }

    /// Back to the current workspace as it was saved (or as it came with the app).
    pub fn reset_layout(&mut self) {
        let id = self.state.workspace_id.clone();
        // A locked rail stays where it is, with its arrangement and width: the reset is about the panels then.
        let rail_kept = if self.is_locked(LockKind::Tools) { Some(self.state.layout.tools.clone()) } else { None };
        if !self.apply_workspace(&id) {
            self.apply_workspace("draw");
            return;
        }
        if let Some(kept) = rail_kept {
            let mut next = self.state.clone();
            next.layout.tools = kept;
            self.commit(next);
            return;
        }
        // One of your own goes back to the arrangement it was saved with; the ones that come with the app keep yours.
        let own = self.state.user.iter().any(|w| w.id == id);
        if own && self.state.rails.as_ref().is_some_and(|r| r.contains_key(&id)) {
            let mut next = self.state.clone();
            let mut r = next.rails.take().unwrap();
            r.shift_remove(&id);
            next.rails = nonempty(r);
            self.commit(next);
        }
        if own && self.state.rail_widths.as_ref().is_some_and(|r| r.contains_key(&id)) {
            let mut next = self.state.clone();
            let mut r = next.rail_widths.take().unwrap();
            r.shift_remove(&id);
            next.rail_widths = nonempty(r);
            self.commit(next);
        }
    }

    pub fn workspaces_full(&self) -> bool {
        self.state.user.len() >= MAX_SAVED
    }

    /// Saves the layout as it is now under a name. Same name again replaces it. None when the name is empty or you have the most you can keep.
    /// The layout as it is now, as a workspace: the panels, the tools, and the tool arrangement, locks and menu changes as they stand
    /// (yours, or the ones this workspace brings). `existing` is the saved workspace of the same name, whose id and note it keeps.
    pub(super) fn snapshot(&mut self, clean: String, existing: Option<&Workspace>) -> Workspace {
        let s = self.state.clone();
        let from = self.current_workspace();
        let id = s.workspace_id.clone();
        // The tool arrangement as it is now (yours, or the one the workspace brings) becomes this workspace's default.
        let rails: Value = serde_json::from_str(RAILS).unwrap_or(Value::Null);
        let rail = s.rails.as_ref().and_then(|r| r.get(&id).cloned()).or_else(|| rails.get(&id).cloned()).or_else(|| s.user.iter().find(|w| w.id == id).and_then(|w| w.rail.clone()));
        let rail_width = s.rail_widths.as_ref().and_then(|r| r.get(&id)).and_then(Value::as_f64).or_else(|| s.user.iter().find(|w| w.id == id).and_then(|w| w.rail_width)).filter(|w| *w != 0.0);
        let brought = s.user.iter().find(|w| w.id == id).and_then(|w| Locks::clean(w.locks.as_ref(), false));
        let locks_now = saved_locks(Some(&merge_locks(brought.as_ref(), s.locks.as_ref().and_then(|l| l.get(&id))))).map(|l| l.to_json());
        let menus_now = s.menus.as_ref().and_then(|m| m.get(&id)).filter(|m| m.as_object().is_some_and(|o| !o.is_empty())).cloned().or_else(|| s.user.iter().find(|w| w.id == id).and_then(|w| w.menus.clone()));
        let ws = Workspace {
            id: existing.map(|e| e.id.clone()).unwrap_or_else(|| self.ids.workspace()),
            name: clean,
            builtin: false,
            about: existing.and_then(|e| e.about.clone()).filter(|a| !a.is_empty()),
            layout: s.layout.clone(),
            pixel: from.as_ref().is_some_and(|f| f.pixel),
            tools: from.as_ref().and_then(|f| f.tools.clone()),
            rail,
            rail_width,
            locks: locks_now,
            menus: menus_now,
        };
        ws
    }

    pub fn save_workspace(&mut self, name: &str) -> Option<Workspace> {
        let clean = clean_name_str(name, 40);
        if clean.is_empty() {
            return None;
        }
        let s = self.state.clone();
        let existing = s.user.iter().find(|w| w.name.to_lowercase() == clean.to_lowercase()).cloned();
        if existing.is_none() && s.user.len() >= MAX_SAVED {
            return None;
        }
        let ws = self.snapshot(clean.clone(), existing.as_ref());
        let user: Vec<Workspace> = if existing.is_some() { s.user.iter().map(|w| if w.id == ws.id { ws.clone() } else { w.clone() }).collect() } else { s.user.iter().cloned().chain([ws.clone()]).collect() };
        // A workspace saved again starts from what was just saved, so its own changes to the arrangement are folded in.
        let mut next = s;
        let fold_map = |m: &Option<Map<String, Value>>| m.clone().and_then(|mut r| { r.shift_remove(&ws.id); nonempty(r) });
        next.rails = fold_map(&next.rails);
        next.rail_widths = fold_map(&next.rail_widths);
        next.locks = next.locks.take().and_then(|mut l| { l.remove(&ws.id); if l.is_empty() { None } else { Some(l) } });
        next.menus = fold_map(&next.menus);
        next.user = user;
        next.workspace_id = ws.id.clone();
        self.commit(next);
        Some(ws)
    }

    pub fn delete_workspace(&mut self, id: &str) {
        let s = self.state.clone();
        if !s.user.iter().any(|w| w.id == id) {
            return;
        }
        let mut next = s.clone();
        let drop_key = |m: &Option<Map<String, Value>>| m.clone().and_then(|mut r| { r.shift_remove(id); nonempty(r) });
        next.rails = drop_key(&next.rails);
        next.rail_widths = drop_key(&next.rail_widths);
        next.menus = drop_key(&next.menus);
        next.locks = next.locks.take().and_then(|mut l| { l.remove(id); if l.is_empty() { None } else { Some(l) } });
        next.user.retain(|w| w.id != id);
        if s.workspace_id == id {
            next.workspace_id = "draw".into();
        }
        self.commit(next);
        if s.workspace_id == id {
            self.apply_workspace("draw");
        }
    }

    pub fn rename_workspace(&mut self, id: &str, name: &str) {
        let clean = clean_name_str(name, 40);
        if clean.is_empty() {
            return;
        }
        let mut next = self.state.clone();
        for w in next.user.iter_mut() {
            if w.id == id {
                w.name = clean.clone();
            }
        }
        self.commit(next);
    }

    /// Moves one of your own workspaces to a place in the list (0 is first). The ones that come with the app stay put.
    pub fn move_workspace(&mut self, id: &str, to: i64) {
        let s = &self.state;
        let Some(from) = s.user.iter().position(|w| w.id == id) else { return };
        let at = to.clamp(0, s.user.len() as i64 - 1) as usize;
        if at == from {
            return;
        }
        let mut next = s.clone();
        let w = next.user.remove(from);
        next.user.insert(at, w);
        self.commit(next);
    }
}

#[cfg(test)]
mod tidy_tests {
    use super::*;

    fn metas(tool_options_away: bool) -> Vec<PanelMeta> {
        let reg = crate::app::shell::data::load_registry();
        reg.all_panels().iter().map(|p| PanelMeta::from_def(p)).map(|mut m| {
            if m.id == "tool-options" {
                m.starts_away = tool_options_away;
            }
            m
        }).collect()
    }

    /// A dock saved in the days when the Tool options panel started open, then opened by an app where it starts closed.
    fn saved_with_panel_open() -> DockModel {
        let mut old = DockModel::from_saved(None, metas(false), IdGen::fixed(0));
        old.sync_panels();
        assert!(old.is_visible("tool-options"));
        let saved = old.state.layout.to_json();
        let mut m = DockModel::from_saved(None, metas(true), IdGen::fixed(0));
        m.state.fresh = Some(false);
        m.state.layout = reconcile_value(&saved, &metas(true), &mut IdGen::fixed(0));
        m
    }

    #[test]
    fn a_new_dock_starts_with_the_tool_options_panel_closed() {
        let mut m = DockModel::from_saved(None, metas(true), IdGen::fixed(0));
        m.sync_panels();
        assert!(!m.is_visible("tool-options"));
        assert!(m.state.layout.hidden.iter().any(|h| h == "tool-options"));
        assert!(m.is_visible("colors"), "the other panels are where they were");
    }

    #[test]
    fn a_saved_layout_that_is_still_the_apps_own_gets_the_panel_closed() {
        let mut m = saved_with_panel_open();
        assert!(m.is_visible("tool-options"));
        assert!(m.close_untouched_tool_options());
        assert!(!m.is_visible("tool-options"));
        assert!(m.is_visible("colors") && m.is_visible("layers"));
        // It can be opened again, and asking again would not be done by the app (the host asks once).
        m.show_panel("tool-options");
        assert!(m.is_visible("tool-options"));
    }

    #[test]
    fn a_layout_the_person_arranged_is_left_alone() {
        let mut m = saved_with_panel_open();
        m.hide_panel("layers");
        assert!(!m.close_untouched_tool_options());
        assert!(m.is_visible("tool-options"));
        // A panel floating in its own window counts as arranged too.
        let mut m = saved_with_panel_open();
        m.move_panel("colors", Zone::Bottom, None);
        assert!(!m.close_untouched_tool_options());
        assert!(m.is_visible("tool-options"));
    }

    #[test]
    fn a_workspace_of_the_persons_own_is_left_alone() {
        let mut m = saved_with_panel_open();
        m.state.workspace_id = "mine".into();
        assert!(!m.close_untouched_tool_options());
        assert!(m.is_visible("tool-options"));
    }
}

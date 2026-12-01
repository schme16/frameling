//! The drop-target maths of dragging in the dock (`src/ui/dockDrag.ts`): what is under a point tells what letting go would do.
//! The screen records, as it draws, a list of what is under each place (`HitEl`s, topmost first); these functions read it.
//! Nothing here touches the screen, so it is held to goldens.

use fl_format::load::js;

use super::model::{DropTarget, FloatWin, Layout, MAX_GROUPS, Split, ToolsPlace, Zone, float_title, FLOAT_MIN};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// A zone's group or a window, as a drop sees it.
#[derive(Clone, PartialEq, Debug)]
pub enum PlaceAt {
    Zone { zone: Zone, group: Option<usize> },
    Float(String),
}

/// A tab bar as a drop sees it: where it is, its tabs in order, which way they run, and where each drawn tab sits.
#[derive(Clone, PartialEq, Debug)]
pub struct StripInfo {
    pub at: PlaceAt,
    pub tabs: Vec<String>,
    pub vertical: bool,
    pub drawn: Vec<(String, Rect)>,
}

/// A whole zone group or window as a drop sees it. `group` and `groups` are only given for a zone's groups.
#[derive(Clone, PartialEq, Debug)]
pub struct AreaInfo {
    pub at: PlaceAt,
    pub group: Option<usize>,
    pub groups: Option<usize>,
    /// The groups of the zone stack side by side (the bottom and top).
    pub across: bool,
    pub rect: Rect,
    /// The group's own tab bar when it runs along the top of the body (it sits outside the body: the band starts under it).
    pub strip_rect: Option<Rect>,
}

/// One thing under the pointer, topmost first.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct HitEl {
    /// The window it is inside (a drop never lands on the window being carried).
    pub in_float: Option<String>,
    pub edge: Option<Zone>,
    pub strip: Option<StripInfo>,
    pub area: Option<AreaInfo>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Hit<'a> {
    pub edges: bool,
    pub strips: bool,
    pub areas: bool,
    pub exclude: Option<&'a str>,
}

impl Default for Hit<'_> {
    fn default() -> Self {
        Hit { edges: true, strips: true, areas: true, exclude: None }
    }
}

fn target_for(at: &PlaceAt, index: Option<i64>) -> DropTarget {
    match at {
        PlaceAt::Zone { zone, group } => DropTarget::Zone { zone: *zone, index, group: *group, split: None },
        PlaceAt::Float(id) => DropTarget::Float { id: id.clone(), index },
    }
}

/// What dropping at a point would do, from what is under it (topmost first): onto an edge band, between a bar's tabs, onto a
/// zone or window, or a new window.
pub fn target_at_els(els: &[HitEl], x: f64, y: f64, hit: Hit) -> DropTarget {
    for h in els {
        if let (Some(ex), Some(f)) = (hit.exclude, &h.in_float) {
            if ex == f {
                continue;
            }
        }
        if hit.edges {
            if let Some(z) = h.edge {
                return DropTarget::zone(z);
            }
        }
        if hit.strips {
            if let Some(s) = &h.strip {
                return target_for(&s.at, Some(index_in_strip(s, x, y) as i64));
            }
        }
        if hit.areas {
            if let Some(a) = &h.area {
                return match &a.at {
                    PlaceAt::Zone { zone, group } => split_hit(a, *zone, *group, x, y),
                    PlaceAt::Float(id) => DropTarget::Float { id: id.clone(), index: None },
                };
            }
        }
    }
    DropTarget::new_float(x - 60.0, y - 14.0)
}

/// Over a group's body: the middle joins its tabs, and the edge toward the stack's ends would make a new group there instead.
pub fn split_hit(area: &AreaInfo, zone: Zone, group: Option<usize>, x: f64, y: f64) -> DropTarget {
    let plain = DropTarget::Zone { zone, index: None, group, split: None };
    if area.group.is_none() || area.groups.unwrap_or(1) >= MAX_GROUPS {
        return plain;
    }
    let r = area.rect;
    let across = area.across;
    // A tab bar along the top sits outside the body: the band starts under it.
    let sr = if !across { area.strip_rect } else { None };
    let from = if across { r.left } else { sr.map_or(r.top, |s| r.top.max(s.bottom)) };
    let to = if across { r.right } else { r.bottom };
    let size = to - from;
    if size < 90.0 {
        return plain;
    }
    let band = 24f64.max(56f64.min(size * 0.2));
    let at = if across { x } else { y };
    if at < from + band {
        return DropTarget::Zone { zone, index: None, group, split: Some(Split::Before) };
    }
    if at > to - band {
        return DropTarget::Zone { zone, index: None, group, split: Some(Split::After) };
    }
    plain
}

/// The place among a bar's tabs a drop at (x, y) would take, counting tabs that don't fit and so aren't drawn.
pub fn index_in_strip(strip: &StripInfo, x: f64, y: f64) -> usize {
    for (id, r) in &strip.drawn {
        let before = if strip.vertical { y < r.top + (r.bottom - r.top) / 2.0 } else { x < r.left + (r.right - r.left) / 2.0 };
        if before {
            return strip.tabs.iter().position(|t| t == id).unwrap_or(0);
        }
    }
    strip.tabs.len()
}

/// Where in a tab bar the current drop would land: its tab position, or None when the drag isn't headed for this zone or
/// window. A drop on the area rather than the tab bar goes to the end.
pub fn drop_index_for(target: Option<&DropTarget>, at: &PlaceAt, len: usize) -> Option<i64> {
    let t = target?;
    match (t, at) {
        (DropTarget::NewFloat { .. }, _) => None,
        (DropTarget::Zone { zone, group, split, index }, PlaceAt::Zone { zone: az, group: ag }) if zone == az && group.unwrap_or(0) == ag.unwrap_or(0) && split.is_none() => Some(index.unwrap_or(len as i64)),
        (DropTarget::Float { id, index }, PlaceAt::Float(af)) if id == af => Some(index.unwrap_or(len as i64)),
        _ => None,
    }
}

/// Which edge of a group the current drop would make a new group at, or None.
pub fn split_for(target: Option<&DropTarget>, zone: Zone, group: Option<usize>) -> Option<Split> {
    match target? {
        DropTarget::Zone { zone: z, group: g, split: Some(s), .. } if *z == zone && g.unwrap_or(0) == group.unwrap_or(0) => Some(*s),
        _ => None,
    }
}

/// Words for where a split drop puts the new group.
pub fn split_words(zone: Zone, split: Split) -> &'static str {
    match (zone.horizontal(), split) {
        (false, Split::Before) => "above",
        (false, Split::After) => "below",
        (true, Split::Before) => "to the left",
        (true, Split::After) => "to the right",
    }
}

pub fn zone_words(zone: Zone) -> &'static str {
    match zone {
        Zone::Left => "on the left",
        Zone::Right => "on the right",
        Zone::Bottom => "at the bottom",
        Zone::Top => "at the top",
    }
}

pub fn zone_name(zone: Zone) -> &'static str {
    match zone {
        Zone::Left => "Left side",
        Zone::Right => "Right side",
        Zone::Bottom => "Bottom",
        Zone::Top => "Top",
    }
}

/// What is being carried.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DragKind {
    Panel,
    Group,
    Tools,
}

/// A drag in progress.
#[derive(Clone, PartialEq, Debug)]
pub struct DragState {
    pub kind: DragKind,
    /// The panels being carried (the tool rail carries none).
    pub panels: Vec<String>,
    pub label: String,
    pub x: f64,
    pub y: f64,
    /// What letting go would do. None: nothing (a window being moved over open canvas, say).
    pub target: Option<DropTarget>,
    /// For the tool rail: the edge it would dock on, or float.
    pub tools_at: Option<ToolsPlace>,
}

/// Words for the chip that follows the pointer.
pub fn drop_note(d: &DragState, layout: &Layout, title_of: &dyn Fn(&str) -> String) -> String {
    if d.kind == DragKind::Tools {
        return "floating".into();
    }
    let Some(t) = &d.target else { return if d.kind == DragKind::Group { "drop on an edge or a tab bar to dock it".into() } else { String::new() } };
    match t {
        DropTarget::NewFloat { .. } => "new window".into(),
        DropTarget::Zone { zone, split, .. } => match split {
            Some(s) => format!("new group {}", split_words(*zone, *s)),
            None => format!("dock {}", zone_words(*zone)),
        },
        DropTarget::Float { id, .. } => match layout.floats.iter().find(|x| &x.id == id) {
            Some(f) => format!("into {}", float_title(layout, f, title_of)),
            None => "into that window".into(),
        },
    }
}

/// Where a window dragged by its title bar goes: kept on the screen, with a strip of the bar still in reach.
pub fn clamp_pos_in(x: f64, y: f64, w: f64, win: (f64, f64)) -> (f64, f64) {
    (0f64.max(js::round(x).min(win.0 - w.min(120.0))), 0f64.max(js::round(y).min(win.1 - 36.0)))
}

/// A window's box after an edge or corner was pulled by (dx, dy). `edge` says which sides move ('n', 'e', 's', 'w' and pairs).
pub fn resized_box(f: &FloatWin, edge: &str, dx: f64, dy: f64, win: (f64, f64)) -> (f64, f64, f64, f64) {
    let (mut x, mut y, mut w, mut h) = (f.x, f.y, f.w, f.h);
    if edge.contains('e') {
        w = FLOAT_MIN.0.max(f.w + dx);
    }
    if edge.contains('s') {
        h = FLOAT_MIN.1.max(f.h + dy);
    }
    if edge.contains('w') {
        w = FLOAT_MIN.0.max(f.w - dx);
        x = f.x + f.w - w;
    }
    if edge.contains('n') {
        h = FLOAT_MIN.1.max(f.h - dy);
        y = f.y + f.h - h;
    }
    (js::round(x), js::round(y.max(0.0)), js::round(w.min(win.0)), js::round(h.min(win.1)))
}

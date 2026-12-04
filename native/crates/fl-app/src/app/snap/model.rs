//! Snapping choices: what things can snap to, which of those are on for each kind of work, and which ones are in force
//! right now (`src/canvas/snapModel.ts`). Pure, so the choosing is tested.
//!
//! There are three kinds of work (a "context"): drawing on a vector layer, drawing on a pixel layer, and moving or sizing
//! artboards. Each has its own ticks, because they want different things.

/// Something a point or a box can snap to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SnapTarget {
    Page,
    Centre,
    Guides,
    Grid,
    Points,
    Shapes,
    Spacing,
    Perspective,
    Plugins,
    Cells,
    Angles,
    Artboards,
}

/// The kinds of work, each with its own ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SnapContext {
    Vector,
    Pixel,
    Artboard,
}

/// Every target, in the order the options list them.
pub const SNAP_TARGETS: [SnapTarget; 12] = [
    SnapTarget::Page,
    SnapTarget::Centre,
    SnapTarget::Guides,
    SnapTarget::Grid,
    SnapTarget::Points,
    SnapTarget::Shapes,
    SnapTarget::Spacing,
    SnapTarget::Perspective,
    SnapTarget::Plugins,
    SnapTarget::Cells,
    SnapTarget::Angles,
    SnapTarget::Artboards,
];

impl SnapTarget {
    /// The id the TypeScript uses (and the theme variable `--snap-<id>` is named after).
    pub fn id(self) -> &'static str {
        match self {
            SnapTarget::Page => "page",
            SnapTarget::Centre => "centre",
            SnapTarget::Guides => "guides",
            SnapTarget::Grid => "grid",
            SnapTarget::Points => "points",
            SnapTarget::Shapes => "shapes",
            SnapTarget::Spacing => "spacing",
            SnapTarget::Perspective => "perspective",
            SnapTarget::Plugins => "plugins",
            SnapTarget::Cells => "cells",
            SnapTarget::Angles => "angles",
            SnapTarget::Artboards => "artboards",
        }
    }

    pub fn from_id(id: &str) -> Option<SnapTarget> {
        SNAP_TARGETS.iter().copied().find(|t| t.id() == id)
    }

    /// The word for the "Snapped to ..." note.
    pub fn note(self) -> &'static str {
        match self {
            SnapTarget::Page => "page edge",
            SnapTarget::Centre => "page middle",
            SnapTarget::Guides => "guide",
            SnapTarget::Grid => "grid",
            SnapTarget::Points => "line end",
            SnapTarget::Shapes => "another shape",
            SnapTarget::Spacing => "equal gap",
            SnapTarget::Perspective => "perspective line",
            SnapTarget::Plugins => "plugin guide",
            SnapTarget::Cells => "pixel cell",
            SnapTarget::Angles => "angle step",
            SnapTarget::Artboards => "artboard edge",
        }
    }

    /// Where it means something.
    pub fn applies_in(self, ctx: SnapContext) -> bool {
        use SnapContext::*;
        match self {
            SnapTarget::Page | SnapTarget::Centre | SnapTarget::Guides | SnapTarget::Grid | SnapTarget::Perspective | SnapTarget::Plugins | SnapTarget::Angles => ctx == Vector || ctx == Pixel,
            SnapTarget::Points | SnapTarget::Shapes | SnapTarget::Spacing => ctx == Vector,
            SnapTarget::Cells => ctx == Pixel,
            SnapTarget::Artboards => ctx == Artboard,
        }
    }
}

/// The ticks for one kind of work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Picks {
    pub page: bool,
    pub centre: bool,
    pub guides: bool,
    pub grid: bool,
    pub points: bool,
    pub shapes: bool,
    pub spacing: bool,
    pub perspective: bool,
    pub plugins: bool,
    pub cells: bool,
    pub angles: bool,
    pub artboards: bool,
}

impl Picks {
    pub fn get(&self, t: SnapTarget) -> bool {
        match t {
            SnapTarget::Page => self.page,
            SnapTarget::Centre => self.centre,
            SnapTarget::Guides => self.guides,
            SnapTarget::Grid => self.grid,
            SnapTarget::Points => self.points,
            SnapTarget::Shapes => self.shapes,
            SnapTarget::Spacing => self.spacing,
            SnapTarget::Perspective => self.perspective,
            SnapTarget::Plugins => self.plugins,
            SnapTarget::Cells => self.cells,
            SnapTarget::Angles => self.angles,
            SnapTarget::Artboards => self.artboards,
        }
    }

    pub fn set(&mut self, t: SnapTarget, on: bool) {
        match t {
            SnapTarget::Page => self.page = on,
            SnapTarget::Centre => self.centre = on,
            SnapTarget::Guides => self.guides = on,
            SnapTarget::Grid => self.grid = on,
            SnapTarget::Points => self.points = on,
            SnapTarget::Shapes => self.shapes = on,
            SnapTarget::Spacing => self.spacing = on,
            SnapTarget::Perspective => self.perspective = on,
            SnapTarget::Plugins => self.plugins = on,
            SnapTarget::Cells => self.cells = on,
            SnapTarget::Angles => self.angles = on,
            SnapTarget::Artboards => self.artboards = on,
        }
    }
}

/// The ticks, for every kind of work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapPicks {
    pub vector: Picks,
    pub pixel: Picks,
    pub artboard: Picks,
}

impl SnapPicks {
    pub fn for_ctx(&self, ctx: SnapContext) -> &Picks {
        match ctx {
            SnapContext::Vector => &self.vector,
            SnapContext::Pixel => &self.pixel,
            SnapContext::Artboard => &self.artboard,
        }
    }
}

impl Default for SnapPicks {
    /// What a new person has: today's behaviour (`defaultPicks`).
    fn default() -> SnapPicks {
        SnapPicks {
            vector: Picks { page: true, centre: true, guides: true, grid: true, points: true, shapes: true, spacing: true, perspective: true, plugins: true, angles: true, ..Picks::default() },
            pixel: Picks { cells: true, perspective: true, angles: true, ..Picks::default() },
            artboard: Picks { artboards: true, ..Picks::default() },
        }
    }
}

/// A set of targets (the ones in force).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TargetSet(u16);

impl TargetSet {
    fn bit(t: SnapTarget) -> u16 {
        1 << SNAP_TARGETS.iter().position(|x| *x == t).unwrap()
    }
    pub fn add(&mut self, t: SnapTarget) {
        self.0 |= Self::bit(t);
    }
    pub fn has(&self, t: SnapTarget) -> bool {
        self.0 & Self::bit(t) != 0
    }
    pub fn len(&self) -> usize {
        self.0.count_ones() as usize
    }
    pub fn is_empty(&self) -> bool {
        self.0 == 0
    }
}

/// The grid over the page. The isometric grid is not ported yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grid {
    Off,
    Square,
}

/// What is showing, since a target only has something to snap to while its lines are there.
#[derive(Debug, Clone, Copy)]
pub struct SnapScene {
    pub guides: bool,
    pub grid: Grid,
    pub perspective: bool,
}

/// The targets in force for one gesture (`activeTargets`). Off, or Ctrl held, means nothing snaps to lines and points.
/// The angle steps are a Shift choice rather than a pull, so only their own tick turns them off. On a pixel layer, Pixel
/// cells wins: only cells, perspective and angles apply, however the guide, grid and page ticks are set.
pub fn active_targets(on: bool, picks: &SnapPicks, ctx: SnapContext, bypass: bool, scene: SnapScene) -> TargetSet {
    let p = picks.for_ctx(ctx);
    let mut out = TargetSet::default();
    if p.angles && SnapTarget::Angles.applies_in(ctx) {
        out.add(SnapTarget::Angles);
    }
    if !on || bypass {
        return out;
    }
    let cells = ctx == SnapContext::Pixel && p.cells;
    for t in SNAP_TARGETS {
        if t == SnapTarget::Angles || !p.get(t) || !t.applies_in(ctx) {
            continue;
        }
        if cells && t != SnapTarget::Cells && t != SnapTarget::Perspective {
            continue;
        }
        if t == SnapTarget::Guides && !scene.guides {
            continue;
        }
        if t == SnapTarget::Grid && scene.grid == Grid::Off {
            continue;
        }
        if t == SnapTarget::Perspective && !scene.perspective {
            continue;
        }
        out.add(t);
    }
    out
}

/// Is every target ticked for this kind of work off? (The master switch can be on and still do nothing.)
pub fn nothing_ticked(picks: &SnapPicks, ctx: SnapContext) -> bool {
    !SNAP_TARGETS.iter().any(|t| *t != SnapTarget::Angles && t.applies_in(ctx) && picks.for_ctx(ctx).get(*t))
}

/// The targets in a "Snapped to ..." note, each word once, in order.
pub fn snap_note_parts(kinds: &[SnapTarget]) -> Vec<(SnapTarget, &'static str)> {
    let mut out: Vec<(SnapTarget, &'static str)> = Vec::new();
    for k in kinds {
        let word = k.note();
        if out.iter().any(|(_, w)| *w == word) {
            continue;
        }
        out.push((*k, word));
    }
    out
}

/// "Snapped to guide and page edge", for the little note while something snaps. Empty for nothing.
pub fn describe_snap(kinds: &[SnapTarget]) -> String {
    let words: Vec<&str> = snap_note_parts(kinds).iter().map(|p| p.1).collect();
    match words.len() {
        0 => String::new(),
        1 => format!("Snapped to {}", words[0]),
        n => format!("Snapped to {} and {}", words[..n - 1].join(", "), words[n - 1]),
    }
}

/// How close (screen pixels) something has to come before it snaps: the least, the most and the usual.
pub const SNAP_DISTANCE: (f64, f64, f64) = (2.0, 24.0, 6.0);

/// How close (screen pixels) a stroke's start or end has to be before it is pulled: a little stronger than the usual.
pub const DRAW_DISTANCE: (f64, f64, f64) = (2.0, 24.0, 8.0);

fn clamp_to(v: f64, (min, max, usual): (f64, f64, f64)) -> f64 {
    if !v.is_finite() {
        return usual;
    }
    fl_geom::js::round(v).clamp(min, max)
}

/// A distance from saved or typed input, made whole and put inside the range (junk gives the usual).
pub fn clamp_distance(v: f64) -> f64 {
    clamp_to(v, SNAP_DISTANCE)
}

/// A pull distance from saved or typed input, whole and inside the range (junk gives the usual).
pub fn clamp_draw_distance(v: f64) -> f64 {
    clamp_to(v, DRAW_DISTANCE)
}

/// What the pen, pencil and brush pull their start and end onto: only lines and points that have a fixed place.
pub const DRAW_TARGETS: [SnapTarget; 6] = [SnapTarget::Points, SnapTarget::Guides, SnapTarget::Grid, SnapTarget::Page, SnapTarget::Centre, SnapTarget::Plugins];

/// What the freehand tools take from the targets in force.
pub fn draw_targets(set: &TargetSet) -> TargetSet {
    let mut out = TargetSet::default();
    for t in DRAW_TARGETS {
        if set.has(t) {
            out.add(t);
        }
    }
    out
}

/// The ticks as saved: `{ vector: { page: true, ... }, pixel: {...}, artboard: {...} }` with every target that means something there.
pub fn picks_to_json(p: &SnapPicks) -> serde_json::Value {
    let one = |ctx: SnapContext| {
        let picks = p.for_ctx(ctx);
        let mut m = serde_json::Map::new();
        for t in SNAP_TARGETS {
            if t.applies_in(ctx) {
                m.insert(t.id().to_string(), picks.get(t).into());
            }
        }
        serde_json::Value::Object(m)
    };
    serde_json::json!({ "vector": one(SnapContext::Vector), "pixel": one(SnapContext::Pixel), "artboard": one(SnapContext::Artboard) })
}

/// Saved ticks made safe: anything missing or odd takes the default, unknown targets are dropped (`sanitizePicks`).
pub fn picks_from_json(raw: Option<&serde_json::Value>) -> SnapPicks {
    let mut out = SnapPicks::default();
    let Some(raw) = raw.filter(|r| r.is_object()) else { return out };
    for (ctx, name) in [(SnapContext::Vector, "vector"), (SnapContext::Pixel, "pixel"), (SnapContext::Artboard, "artboard")] {
        let Some(saved) = raw.get(name).filter(|s| s.is_object()) else { continue };
        let picks = match ctx {
            SnapContext::Vector => &mut out.vector,
            SnapContext::Pixel => &mut out.pixel,
            SnapContext::Artboard => &mut out.artboard,
        };
        for t in SNAP_TARGETS {
            if let Some(v) = saved.get(t.id()).and_then(serde_json::Value::as_bool).filter(|_| t.applies_in(ctx)) {
                picks.set(t, v);
            }
        }
    }
    out
}

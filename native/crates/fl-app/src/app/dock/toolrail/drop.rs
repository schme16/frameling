//! Where the tool rail lands when it is carried by its grip (`src/ui/railDrop.ts`), as plain functions so the rules are held to goldens.
//! Every place the rail can live is a drop target, and a drop that isn't on one puts the rail back.
//!
//!   a band along each outer edge of the work area   the rail docks on that side (the left and right bands win the corners)
//!   the canvas                                      the rail floats there, where it was let go
//!   anywhere else                                   nowhere: the rail goes back to where it was picked up

use crate::app::dock::model::{ToolsPlace, Zone};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Box {
    fn has(&self, x: f64, y: f64) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// The three boxes the rules read: the whole work area (left and right edges), the middle column (top and bottom edges), the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailGeometry {
    pub body: Box,
    pub center: Box,
    pub canvas: Box,
}

/// How thick the drop bands along the edges are.
pub const RAIL_BAND: f64 = 64.0;
/// The top and bottom bands are a little thinner, so they leave the corners to the left and right ones.
pub const RAIL_BAND_FLAT: f64 = RAIL_BAND - 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RailDrop {
    Dock(Zone),
    Float,
}

/// The drop bands: where each side's band is on screen (left, right, top, bottom).
pub fn rail_bands(g: &RailGeometry) -> [(Zone, Box); 4] {
    [
        (Zone::Left, Box { left: g.body.left, top: g.body.top, right: g.body.left + RAIL_BAND, bottom: g.body.bottom }),
        (Zone::Right, Box { left: g.body.right - RAIL_BAND, top: g.body.top, right: g.body.right, bottom: g.body.bottom }),
        (Zone::Top, Box { left: g.center.left, top: g.center.top, right: g.center.right, bottom: g.center.top + RAIL_BAND_FLAT }),
        (Zone::Bottom, Box { left: g.center.left, top: g.center.bottom - RAIL_BAND_FLAT, right: g.center.right, bottom: g.center.bottom }),
    ]
}

/// What letting go at a point would do.
pub fn rail_drop_at(x: f64, y: f64, g: &RailGeometry) -> Option<RailDrop> {
    for (z, b) in rail_bands(g) {
        if b.has(x, y) {
            return Some(RailDrop::Dock(z));
        }
    }
    g.canvas.has(x, y).then_some(RailDrop::Float)
}

/// Where the rail ends up. A drop on a side docks it there; a drop on the canvas floats it where the pointer let go; a drop nowhere,
/// or Escape, puts it back where it was picked up. `was` is the place, and where it floated; the answer's point is only for a float.
pub fn settle_rail(ok: bool, drop: Option<RailDrop>, was: (ToolsPlace, f64, f64), float_at: (f64, f64)) -> (ToolsPlace, Option<(f64, f64)>) {
    if let (true, Some(d)) = (ok, drop) {
        return match d {
            RailDrop::Dock(z) => (ToolsPlace::Zone(z), None),
            RailDrop::Float => (ToolsPlace::Float, Some(float_at)),
        };
    }
    match was.0 {
        ToolsPlace::Float => (ToolsPlace::Float, Some((was.1, was.2))),
        p => (p, None),
    }
}

/// Where the carried rail's corner goes so the grip stays under the pointer, kept on the screen.
pub fn rail_corner(px: f64, py: f64, grab: (f64, f64), win: (f64, f64)) -> (f64, f64) {
    (0f64.max((px - grab.0).min(win.0 - 60.0)), 0f64.max((py - grab.1).min(win.1 - 60.0)))
}

/// Whether a press at `x` (screen) is on the resize edge of a docked rail, which belongs to the rail's width and not to the grip.
pub fn in_rail_edge(x: f64, rail_left: f64, rail_right: f64, side: ToolsPlace, edge: f64) -> bool {
    match side {
        ToolsPlace::Zone(Zone::Left) => x >= rail_right - edge,
        ToolsPlace::Zone(Zone::Right) => x <= rail_left + edge,
        _ => false,
    }
}

fn side_words(z: Zone) -> &'static str {
    match z {
        Zone::Left => "the left",
        Zone::Right => "the right",
        Zone::Top => "the top",
        Zone::Bottom => "the bottom",
    }
}

/// What the label by the pointer says. `home` is the side the rail was on when it was picked up (None: it was floating).
pub fn rail_drop_note(drop: Option<RailDrop>, home: Option<Zone>) -> String {
    match drop {
        None => "let go to put it back".into(),
        Some(RailDrop::Float) => "float here".into(),
        Some(RailDrop::Dock(z)) => {
            if Some(z) == home {
                format!("back on {}, as it was", side_words(z))
            } else {
                format!("dock on {}", side_words(z))
            }
        }
    }
}

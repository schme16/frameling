//! Preferences > Snapping (`SnappingPage` in `PrefsModal.tsx`): the master switch opposite the title, then the same choices the Snapping
//! options window holds (`app/snap/options.rs`), and a way back to the usual ones. Changes land straight away: the app hands the
//! canvas's view options in each frame and takes back what was changed.

use super::page::PageCx;
use super::widgets::{Btn, Change, Control};
use crate::app::canvas::overlays::ViewOpts;
use crate::app::snap::{commands, options, SnapContext};

/// What the page and the app say to each other: the live view options in, the changed ones out.
pub struct SnapLink {
    pub opts: ViewOpts,
    /// The kind of layer in hand, so its column is the one that reads as "here".
    pub here: SnapContext,
    pub changed: Option<ViewOpts>,
}

impl Default for SnapLink {
    fn default() -> SnapLink {
        SnapLink { opts: ViewOpts::default(), here: SnapContext::Vector, changed: None }
    }
}

/// What the master switch means now, under the title.
pub fn status(on: bool) -> &'static str {
    if on {
        "Snapping is on. Shapes jump onto what is ticked below."
    } else {
        "Snapping is off, so nothing jumps. Your ticks below are kept for when you switch it on."
    }
}

/// Draws the page. True when something changed.
pub fn show(pc: &mut PageCx, link: &mut SnapLink) -> bool {
    let mut o = link.opts;
    let before = o;
    if let Some(on) = pc.title_switch("snapping.master", "Snapping", "Snapping", false, o.snap, true) {
        o.snap = on;
    }
    pc.intro("Pick what shapes jump onto when they get close. Hold Ctrl while dragging to skip it for a moment. The Snapping options window (View > Snapping options) holds the same choices.");
    pc.status(status(o.snap));
    pc.ui.add_space(8.0);
    let mut marks = Vec::new();
    let here = link.here;
    options::choices(pc.ui, pc.cx, &mut o, here, &mut marks);
    for (label, rect) in marks {
        pc.mark(label, rect);
    }
    pc.ui.add_space(8.0);
    if let Some(Change::Button(_)) = pc.row("snapping.reset", "Reset to defaults", Some("Puts every snapping choice back as it came."), Some(Control::Buttons(vec![Btn::new("Reset to defaults").small()])), None) {
        commands::reset(&mut o);
    }
    if o != before {
        link.changed = Some(o);
        link.opts = o;
        true
    } else {
        false
    }
}

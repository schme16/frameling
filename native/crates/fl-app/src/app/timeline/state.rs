//! Timeline-only UI state (`src/timeline/state.ts`): things the core store has no room for. Not part of the document and never undone.

use fl_geom::js::{max, min, round};
use std::collections::BTreeSet;

/// Frames can go very narrow, so a clip of thousands of frames still fits the window (see `thin_cels`).
pub const MIN_CW: f64 = 0.2;
pub const MAX_CW: f64 = 64.0;
pub const DEFAULT_CW: f64 = 22.0;

/// The zoom slider runs on a log scale, so the tiny end gets as much of the track as the roomy end.
pub fn cw_to_slider(cw: f64) -> f64 {
    (max(MIN_CW, min(MAX_CW, cw)) / MIN_CW).ln() / (MAX_CW / MIN_CW).ln()
}

pub fn slider_to_cw(v: f64) -> f64 {
    MIN_CW * (MAX_CW / MIN_CW).powf(max(0.0, min(1.0, v)))
}

/// A frame width the way `setTl` keeps it: to a thousandth, between the narrowest and widest.
pub fn clamp_cw(cw: f64) -> f64 {
    max(MIN_CW, min(MAX_CW, round(cw * 1000.0) / 1000.0))
}

#[derive(Clone, Debug)]
pub struct TlState {
    /// Width of one frame cell in screen pixels.
    pub cw: f64,
    /// The clip chosen as the play range.
    pub clip_id: Option<String>,
    /// Layers opened up to show their property rows (detailed timeline).
    pub open: BTreeSet<String>,
    /// Keys picked on the detailed timeline (see `tracks` for the ref format).
    pub keys: BTreeSet<String>,
    /// Folders shut in the layer list (this session only).
    pub shut: BTreeSet<String>,
    /// A name box that is open right now (a new clip or marker, a layer or a drawing being renamed).
    pub editing: Option<Editing>,
    /// Moving a drawing (Ctrl+Alt+arrows) moves the whole folder it is in instead, so the group moves together.
    pub move_folder: bool,
}

/// What a name box is for: a clip, a marker, a layer or a drawing (a key), and which one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editing {
    pub kind: EditKind,
    pub id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Clip,
    Marker,
    Layer,
    Cel,
}

impl Default for TlState {
    fn default() -> TlState {
        TlState { cw: DEFAULT_CW, clip_id: None, open: BTreeSet::new(), keys: BTreeSet::new(), shut: BTreeSet::new(), editing: None, move_folder: false }
    }
}

impl TlState {
    pub fn set_cw(&mut self, cw: f64) {
        self.cw = clamp_cw(cw);
    }

    /// Opens or folds a layer's property rows.
    pub fn toggle_open(&mut self, id: &str, to: Option<bool>) {
        let on = to.unwrap_or(!self.open.contains(id));
        if on {
            self.open.insert(id.to_string());
        } else {
            self.open.remove(id);
        }
    }

    /// Opens or shuts a folder's rows.
    pub fn toggle_folder(&mut self, id: &str, to: Option<bool>) {
        let on = to.unwrap_or(!self.shut.contains(id));
        if on {
            self.shut.insert(id.to_string());
        } else {
            self.shut.remove(id);
        }
    }

    /// Picks keys (replacing the pick, or adding to it).
    pub fn pick_keys<I: IntoIterator<Item = String>>(&mut self, refs: I, add: bool) {
        let mut next: BTreeSet<String> = if add { self.keys.clone() } else { BTreeSet::new() };
        next.extend(refs);
        if !add && next == self.keys {
            return;
        }
        self.keys = next;
    }

    pub fn clear_keys(&mut self) {
        self.keys.clear();
    }
}

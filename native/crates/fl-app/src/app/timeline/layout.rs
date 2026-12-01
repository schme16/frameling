//! Where each row of the timeline sits, top to bottom (`src/timeline/layout.ts`). The clean timeline has one even height for
//! everything. The detailed one has slimmer layer rows, and property rows under a layer when it is opened up. The layer list
//! and the frame grid both lay out from this, so they always line up.

use super::rows::TimelineRow;
use super::tracks::Track;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Detailed,
    Clean,
}

pub const CLEAN_ROW_H: f64 = 36.0;
pub const DETAIL_ROW_H: f64 = 28.0;
pub const PROP_ROW_H: f64 = 22.0;

#[derive(Clone, Debug)]
pub enum RowKind {
    Folder { folder: Value, layer_ids: Vec<String>, collapsed: bool, depth: usize },
    Layer { layer: usize, half: Option<usize>, in_folder: bool, depth: usize, tracks: Vec<Track>, open: bool },
    /// A property row of `layer`; `track` is its place in that layer's row's `tracks`.
    Prop { layer: usize, depth: usize, track: Track, last: bool },
}

#[derive(Clone, Debug)]
pub struct LayoutRow {
    pub key: String,
    pub y: f64,
    pub h: f64,
    pub kind: RowKind,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub rows: Vec<LayoutRow>,
    pub height: f64,
    pub style: Style,
}

/// `tracks_of(layer index)` gives a layer's property rows.
pub fn build_layout(doc: &Value, rows: &[TimelineRow], style: Style, open: &BTreeSet<String>, tracks_of: &mut dyn FnMut(usize) -> Vec<Track>) -> Layout {
    let layers = fl_doc::jv::list(doc, "layers");
    let row_h = if style == Style::Clean { CLEAN_ROW_H } else { DETAIL_ROW_H };
    let mut out = Vec::new();
    let mut y = 0.0;
    for r in rows {
        match r {
            TimelineRow::Folder { folder, layer_ids, collapsed, depth, .. } => {
                let key = format!("f-{}-{}", fl_doc::jv::s_or_empty(folder, "id"), layer_ids.first().map(String::as_str).unwrap_or("undefined"));
                out.push(LayoutRow { key, y, h: row_h, kind: RowKind::Folder { folder: folder.clone(), layer_ids: layer_ids.clone(), collapsed: *collapsed, depth: *depth } });
                y += row_h;
            }
            TimelineRow::Layer { layer, half, in_folder, depth } => {
                let id = fl_doc::jv::s_or_empty(&layers[*layer], "id").to_string();
                let tracks = if style == Style::Clean { Vec::new() } else { tracks_of(*layer) };
                let is_open = !tracks.is_empty() && open.contains(&id);
                out.push(LayoutRow { key: id.clone(), y, h: row_h, kind: RowKind::Layer { layer: *layer, half: *half, in_folder: *in_folder, depth: *depth, tracks: tracks.clone(), open: is_open } });
                y += row_h;
                if is_open {
                    for (i, t) in tracks.iter().enumerate() {
                        out.push(LayoutRow { key: format!("{id}/{}", t.id), y, h: PROP_ROW_H, kind: RowKind::Prop { layer: *layer, depth: *depth, track: t.clone(), last: i == tracks.len() - 1 } });
                        y += PROP_ROW_H;
                    }
                }
            }
        }
    }
    Layout { rows: out, height: y, style }
}

/// The row under a y position (0 is the top of the rows), clamped to the first and last.
pub fn row_at_y(layout: &Layout, y: f64) -> Option<usize> {
    let rs = &layout.rows;
    if rs.is_empty() {
        return None;
    }
    let (mut lo, mut hi) = (0usize, rs.len() - 1);
    while lo < hi {
        let mid = (lo + hi + 1) >> 1;
        if rs[mid].y <= y {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    Some(lo)
}

/// A run of rows, by index into `layout.rows`, both ends included (`hi` is one before `lo` when there are none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowWindow {
    pub lo: i64,
    pub hi: i64,
}

/// The rows to draw in full for a stretch of the rows' own height (`top` to `bottom`, 0 being the top of the first row), so a
/// document with 40 layers draws the dozen you can see and not all forty.
pub fn row_window(layout: &Layout, top: f64, bottom: f64) -> RowWindow {
    if layout.rows.is_empty() {
        return RowWindow { lo: 0, hi: -1 };
    }
    let first = row_at_y(layout, top.max(0.0)).unwrap_or(0);
    let last = row_at_y(layout, bottom.max(0.0)).unwrap_or(0);
    RowWindow { lo: first as i64, hi: last as i64 }
}

/// The row a layer shows on: its own, or its folder's header when the folder is shut.
pub fn row_of_layer_in(doc: &Value, layout: &Layout, layer_id: Option<&str>) -> Option<usize> {
    let id = layer_id.filter(|i| !i.is_empty())?;
    let layers = fl_doc::jv::list(doc, "layers");
    layout
        .rows
        .iter()
        .position(|r| matches!(&r.kind, RowKind::Layer { layer, .. } if fl_doc::jv::s(&layers[*layer], "id") == Some(id)))
        .or_else(|| layout.rows.iter().position(|r| matches!(&r.kind, RowKind::Folder { layer_ids, .. } if layer_ids.iter().any(|x| x == id))))
}

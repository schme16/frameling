//! One size for every tool that has one. Change the size of any tool (the bar, the Tool options panel, the Bigger and Smaller keys, the
//! wheel, a typed number) and every other tool with a size takes it too, each held to its own range. The preference "Tools share one
//! size" turns it off, and each tool keeps its own again.
//!
//! The maths is a pure `SizeLink`: it is handed every size once a frame, compares them with the frame before, and says which ones to
//! change. `sync` reads the sizes out of the app and writes the answer back through the usual setters, so it all saves.

use crate::app::tool_options::state::ToolState;
use fl_doc::store::Store;
use fl_dab::retouch::RetouchKind;
use fl_media::dry::{DryId, MEDIA};
use fl_media::soft::{SoftKind, SOFT_KINDS};

/// How far one tool's size goes, and whether it takes only whole numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub min: f64,
    pub max: f64,
    pub whole: bool,
}

impl Limit {
    pub const fn new(min: f64, max: f64, whole: bool) -> Limit {
        Limit { min, max, whole }
    }
    /// A size made fit for this tool.
    pub fn fit(&self, v: f64) -> f64 {
        let v = if self.whole { v.round() } else { v };
        v.clamp(self.min, self.max)
    }
}

/// Every place a size lives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slot {
    /// Vector layers: the brush (kept in the shared UI state), the pencil, the eraser and the shapes' outline.
    VBrush,
    VPencil,
    VEraser,
    VShape,
    /// Pixel layers: the pencil, the eraser, dither, spray, jumble, and the pixel brush in hand.
    PPencil,
    PEraser,
    PDither,
    PSpray,
    PJumble,
    PBrush,
    Soft(SoftKind),
    Dry(DryId),
    Clone,
    Blur,
    Sharpen,
}

const TYPED_MAX: f64 = fl_doc::tool_options::TYPED_MAX;

impl Slot {
    /// A vector tool's size is in page pixels; every other tool works on pixel layers, in art pixels.
    pub fn is_vector(self) -> bool {
        matches!(self, Slot::VBrush | Slot::VPencil | Slot::VEraser | Slot::VShape)
    }

    /// Every slot, in a fixed order.
    pub fn all() -> Vec<Slot> {
        let mut v = vec![Slot::VBrush, Slot::VPencil, Slot::VEraser, Slot::VShape, Slot::PPencil, Slot::PEraser, Slot::PDither, Slot::PSpray, Slot::PJumble, Slot::PBrush];
        v.extend(SOFT_KINDS.iter().map(|k| Slot::Soft(*k)));
        v.extend(MEDIA.iter().map(|m| Slot::Dry(m.id)));
        v.extend([Slot::Clone, Slot::Blur, Slot::Sharpen]);
        v
    }

    pub fn limit(self) -> Limit {
        use fl_media::settings::{DRY_SIZE, SOFT_SIZE};
        match self {
            Slot::VBrush => Limit::new(fl_doc::tool_options::MIN_BRUSH, TYPED_MAX, false),
            Slot::VPencil | Slot::VEraser | Slot::VShape => Limit::new(0.5, TYPED_MAX, false),
            Slot::PPencil => Limit::new(1.0, TYPED_MAX, true),
            Slot::PEraser => Limit::new(1.0, crate::app::draw::pixel::commands::MAX_BRUSH, true),
            Slot::PDither => Limit::new(1.0, crate::app::draw::pixel::commands::MAX_DITHER, true),
            Slot::PSpray => Limit::new(2.0, crate::app::draw::pixel::commands::MAX_DITHER, true),
            Slot::PJumble => Limit::new(1.0, fl_pixel::jumble::MAX_SIZE, true),
            Slot::PBrush => Limit::new(fl_dab::spec::SIZE_RANGE.0, fl_dab::spec::SIZE_RANGE.1, true),
            Slot::Soft(_) => Limit::new(SOFT_SIZE.0, SOFT_SIZE.1, true),
            Slot::Dry(_) => Limit::new(DRY_SIZE.0, DRY_SIZE.1, true),
            Slot::Clone | Slot::Blur | Slot::Sharpen => Limit::new(fl_dab::spec::SIZE_RANGE.0, fl_dab::spec::SIZE_SLIDER_MAX, true),
        }
    }

    /// The slot the tool in hand uses, so a change to it wins when two change at once. `dry` is the medium the chalk tool has.
    pub fn of_tool(tool: &str, on_pixel: bool, dry: DryId) -> Option<Slot> {
        if let Some(k) = SoftKind::of(tool) {
            return Some(Slot::Soft(k));
        }
        if let Some(k) = RetouchKind::of_tool(tool) {
            return Some(match k {
                RetouchKind::Clone => Slot::Clone,
                RetouchKind::Blur => Slot::Blur,
                RetouchKind::Sharpen => Slot::Sharpen,
            });
        }
        Some(match (tool, on_pixel) {
            ("charcoal", _) => Slot::Dry(dry),
            ("brush", false) => Slot::VBrush,
            ("pencil", false) => Slot::VPencil,
            ("eraser", false) => Slot::VEraser,
            ("rect" | "ellipse" | "line" | "polygon" | "star", _) => Slot::VShape,
            ("brush" | "pixel-brush", true) => Slot::PBrush,
            ("pencil" | "shade", true) => Slot::PPencil,
            ("eraser", true) => Slot::PEraser,
            ("dither", _) => Slot::PDither,
            ("spray", _) => Slot::PSpray,
            ("jumble", _) => Slot::PJumble,
            _ => return None,
        })
    }
}

/// What the last frame's sizes were, and what to change when one of them moves.
#[derive(Clone, Debug, Default)]
pub struct SizeLink {
    last: Option<Vec<f64>>,
    /// The vector brush and the pixel brush, but for their size, last frame: when one of these changes with its size, a whole brush
    /// was picked (a preset), and its size stays its own.
    rest: Option<(fl_format::types::BrushSettings, serde_json::Value)>,
    /// The link was on last frame (turning it on matches every size up, as starting does).
    was_on: bool,
    /// How many page pixels each place's size counts in, last frame (`scales`): a new one matches every size up again.
    scales: Option<Vec<f64>>,
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

impl SizeLink {
    /// Given every size now (in the order of `limits`), the ones to change, as (place, new size). The first frame only takes note, and
    /// so does any frame with `on` false. When two sizes moved in the same frame the tool in hand (`active`) wins, else the first.
    pub fn step(&mut self, now: &[f64], limits: &[Limit], active: Option<usize>, on: bool) -> Vec<(usize, f64)> {
        self.step_with(now, limits, active, on, &[])
    }

    /// `step`, where the places in `picked` had a whole brush picked this frame (a preset): their size is noted and not passed on.
    pub fn step_with(&mut self, now: &[f64], limits: &[Limit], active: Option<usize>, on: bool, picked: &[usize]) -> Vec<(usize, f64)> {
        self.step_scaled(now, limits, &vec![1.0; now.len()], active, on, picked)
    }

    /// `step_with`, where each size counts in `scales[i]` page pixels: a pixel tool's size is in art pixels, each `pixelSize` page
    /// pixels wide, and a vector tool's in page pixels. The size is passed on as the same width on the page, so 8 on the vector brush is
    /// 1 on the pixel brush of a layer whose pixels are 8 wide, and they draw lines that look the same.
    pub fn step_scaled(&mut self, now: &[f64], limits: &[Limit], scales: &[f64], active: Option<usize>, on: bool, picked: &[usize]) -> Vec<(usize, f64)> {
        // Starting, the link just turned on, or the pixels changed size (another layer): sizes that disagree are matched to the tool in
        // hand, else the first, so the tools agree from the start and not only after one is changed.
        let rescaled = self.scales.as_deref().is_some_and(|s| s != scales);
        let starting = on && (self.last.is_none() || !self.was_on || rescaled);
        self.was_on = on;
        self.scales = Some(scales.to_vec());
        if starting && !now.is_empty() {
            return self.spread(now, limits, scales, active.filter(|a| *a < now.len()).unwrap_or(0));
        }
        let moved: Vec<usize> = match (&self.last, on) {
            (Some(last), true) if last.len() == now.len() => (0..now.len()).filter(|&i| !same(last[i], now[i]) && !picked.contains(&i)).collect(),
            _ => Vec::new(),
        };
        let Some(&first) = moved.first() else {
            self.last = Some(now.to_vec());
            return Vec::new();
        };
        let src = active.filter(|a| moved.contains(a)).unwrap_or(first);
        self.spread(now, limits, scales, src)
    }

    /// Every size but `src`'s takes `src`'s width on the page, each in its own units and held to its own range: the ones that change.
    fn spread(&mut self, now: &[f64], limits: &[Limit], scales: &[f64], src: usize) -> Vec<(usize, f64)> {
        let page = now[src] * scales[src];
        let mut out = Vec::new();
        let mut after = now.to_vec();
        for i in 0..now.len() {
            if i == src {
                continue;
            }
            let to = limits[i].fit(page / scales[i].max(1e-9));
            if !same(to, now[i]) {
                out.push((i, to));
                after[i] = to;
            }
        }
        self.last = Some(after);
        out
    }

    /// Notes the sizes as they really are after the changes were written (a setter may have tidied one), so that is not taken for a change.
    pub fn settle(&mut self, now: &[f64]) {
        self.last = Some(now.to_vec());
    }
}

/// Every size in the app, in the order of `Slot::all`.
pub fn read(store: &Store, st: &ToolState, slots: &[Slot]) -> Vec<f64> {
    slots
        .iter()
        .map(|s| match s {
            Slot::VBrush => store.ui().brush.size,
            Slot::VPencil => st.settings.pencil_size,
            Slot::VEraser => st.settings.eraser_size,
            Slot::VShape => st.settings.shape_stroke,
            Slot::PPencil => st.pixel.brush_size,
            Slot::PEraser => st.pixel.eraser_size,
            Slot::PDither => st.pixel.dither_size,
            Slot::PSpray => st.pixel.spray_size,
            Slot::PJumble => st.pixel.jumble_size,
            Slot::PBrush => fl_dab::spec::DabBrush::clean(&st.brush).size,
            Slot::Soft(k) => st.soft.tool(*k).size,
            Slot::Dry(d) => st.dry.tool(*d).size,
            Slot::Clone => st.clone_stamp.size,
            Slot::Blur => st.blur.brush.size,
            Slot::Sharpen => st.sharpen.brush.size,
        })
        .collect()
}

/// Writes one size, the way each tool's own setter does, so it is kept. The vector brush's lives in the store: it comes back as `Some`.
fn write(st: &mut ToolState, slot: Slot, n: f64) -> Option<f64> {
    match slot {
        Slot::VBrush => return Some(n),
        Slot::VPencil => st.set_settings(|t| t.pencil_size = n),
        Slot::VEraser => st.set_settings(|t| t.eraser_size = n),
        Slot::VShape => st.set_settings(|t| t.shape_stroke = n),
        Slot::PPencil => st.set_pixel(|p| p.brush_size = n),
        Slot::PEraser => st.set_pixel(|p| p.eraser_size = n),
        Slot::PDither => st.set_pixel(|p| p.dither_size = n),
        Slot::PSpray => st.set_pixel(|p| p.spray_size = n),
        Slot::PJumble => st.set_pixel(|p| p.jumble_size = n),
        Slot::PBrush => st.set_brush_fields(&[("size", serde_json::json!(n))]),
        Slot::Soft(k) => st.set_soft(|s| s.set_tool(k, |o| o.size = n)),
        Slot::Dry(d) => st.set_dry(|s| s.set_tool(d, |o| o.size = n)),
        Slot::Clone => st.set_clone(|c| c.size = n),
        Slot::Blur => st.set_amount(RetouchKind::Blur, |a| a.brush.size = n),
        Slot::Sharpen => st.set_amount(RetouchKind::Sharpen, |a| a.brush.size = n),
    }
    None
}

/// How many page pixels wide one art pixel is, for the pixel tools: the layer in hand's, else the first pixel layer's, else 1.
fn pixel_scale(store: &Store, _on_pixel: bool) -> f64 {
    let doc = store.doc();
    let size = |l: &serde_json::Value| (l.get("kind").and_then(|k| k.as_str()) == Some("pixel")).then(|| l.get("pixelSize").and_then(|v| v.as_f64()).unwrap_or(1.0));
    let active = fl_doc::doc::find_layer(doc, store.ui().active_layer_id.as_deref()).and_then(size);
    let first = || doc.get("layers").and_then(|l| l.as_array()).and_then(|ls| ls.iter().find_map(size));
    active.or_else(first).unwrap_or(1.0).max(1.0)
}

/// The vector brush and the pixel brush with their size left out.
fn brush_rest(store: &Store, st: &ToolState) -> (fl_format::types::BrushSettings, serde_json::Value) {
    let mut v = store.ui().brush.clone();
    v.size = 0.0;
    let mut p = st.brush.clone();
    if let Some(o) = p.as_object_mut() {
        o.shift_remove("size");
    }
    (v, p)
}

/// Once a frame, before the tool state goes out to the drawing tools: lets a changed size spread to the others.
pub fn sync(link: &mut SizeLink, store: &mut Store, st: &mut ToolState, on: bool, on_pixel: bool) {
    let slots = Slot::all();
    let limits: Vec<Limit> = slots.iter().map(|s| s.limit()).collect();
    let now = read(store, st, &slots);
    let active = Slot::of_tool(&store.ui().tool, on_pixel, st.dry.medium).and_then(|a| slots.iter().position(|s| *s == a));
    // A brush preset keeps its own size (the answer to `q-preset-size-link`): a brush that changed more than its size was picked whole.
    let rest = brush_rest(store, st);
    let picked: Vec<usize> = match &link.rest {
        Some((v, p)) => {
            let mut out = Vec::new();
            if !fl_doc::brush_library::same_brush(v, &rest.0) {
                out.extend(slots.iter().position(|s| *s == Slot::VBrush));
            }
            if *p != rest.1 {
                out.extend(slots.iter().position(|s| *s == Slot::PBrush));
            }
            out
        }
        None => Vec::new(),
    };
    link.rest = Some(rest);
    let px = pixel_scale(store, on_pixel);
    let scales: Vec<f64> = slots.iter().map(|s| if s.is_vector() { 1.0 } else { px }).collect();
    let changes = link.step_scaled(&now, &limits, &scales, active, on, &picked);
    if changes.is_empty() {
        return;
    }
    let mut brush = None;
    for (i, n) in changes {
        if let Some(b) = write(st, slots[i], n) {
            brush = Some(b);
        }
    }
    if let Some(b) = brush {
        store.set_ui_with(|u| u.brush.size = b);
    }
    link.settle(&read(store, st, &slots));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lim() -> Vec<Limit> {
        vec![Limit::new(1.0, 100.0, false), Limit::new(1.0, 24.0, true), Limit::new(1.0, 120.0, true)]
    }

    #[test]
    fn sizes_saved_apart_are_matched_to_the_tool_in_hand_at_the_start() {
        // The report: the brushes at 6 and the pencils still at their old sizes, until one was changed.
        let mut l = SizeLink::default();
        assert_eq!(l.step(&[5.0, 9.0, 40.0], &lim(), Some(2), true), vec![(0, 40.0), (1, 24.0)]);
        assert!(l.step(&[40.0, 24.0, 40.0], &lim(), Some(2), true).is_empty(), "and then they agree");
        let mut l = SizeLink::default();
        assert_eq!(l.step(&[5.0, 9.0, 40.0], &lim(), None, true), vec![(1, 5.0), (2, 5.0)], "no tool in hand: the first");
        let mut l = SizeLink::default();
        assert!(l.step(&[5.0, 9.0, 40.0], &lim(), Some(0), false).is_empty(), "off: each keeps its own");
    }

    #[test]
    fn a_change_on_one_spreads_to_all() {
        let mut l = SizeLink::default();
        l.step(&[5.0, 9.0, 40.0], &lim(), Some(0), true);
        let c = l.step(&[12.0, 9.0, 40.0], &lim(), Some(0), true);
        assert_eq!(c, vec![(1, 12.0), (2, 12.0)]);
        // The next frame sees them all the same and has nothing to do: no ping-pong.
        assert!(l.step(&[12.0, 12.0, 12.0], &lim(), Some(0), true).is_empty());
    }

    /// A brush preset keeps its own size: picking one notes its size, and the other tools keep theirs. The next change on it spreads.
    #[test]
    fn a_picked_preset_keeps_its_size_to_itself() {
        let mut l = SizeLink::default();
        l.step(&[5.0, 5.0, 5.0], &lim(), Some(0), true);
        assert!(l.step_with(&[30.0, 5.0, 5.0], &lim(), Some(0), true, &[0]).is_empty(), "the preset's 30 stays with it");
        assert!(l.step(&[30.0, 5.0, 5.0], &lim(), Some(0), true).is_empty(), "and is not taken for a change next frame");
        assert_eq!(l.step(&[32.0, 5.0, 5.0], &lim(), Some(0), true), vec![(1, 24.0), (2, 32.0)], "changing it after does spread");
    }

    /// The report: 8 on the vector brush and 8 on the pixel brush drew lines 8 and 64 page pixels wide, on a layer whose pixels are 8
    /// wide. The size goes over as the same width on the page: 8 page pixels is 1 art pixel there, and back.
    #[test]
    fn a_size_goes_over_as_the_same_width_on_the_page() {
        // A vector place (page pixels, any size) and two pixel places (art pixels, whole numbers).
        let lim = vec![Limit::new(0.5, 500.0, false), Limit::new(1.0, 100.0, true), Limit::new(1.0, 100.0, true)];
        let scales = [1.0, 8.0, 8.0];
        let mut l = SizeLink::default();
        assert_eq!(l.step_scaled(&[8.0, 8.0, 8.0], &lim, &scales, Some(0), true, &[]), vec![(1, 1.0), (2, 1.0)], "8 page pixels is 1 art pixel");
        assert_eq!(l.step_scaled(&[8.0, 3.0, 1.0], &lim, &scales, Some(1), true, &[]), vec![(0, 24.0), (2, 3.0)], "3 art pixels is 24 page pixels");
        assert_eq!(l.step_scaled(&[4.0, 3.0, 3.0], &lim, &scales, Some(0), true, &[]), vec![(1, 1.0), (2, 1.0)], "never less than one pixel");
        // Another layer, its pixels 2 wide: the sizes match up again from the tool in hand.
        assert_eq!(l.step_scaled(&[4.0, 1.0, 1.0], &lim, &[1.0, 2.0, 2.0], Some(0), true, &[]), vec![(1, 2.0), (2, 2.0)]);
    }

    #[test]
    fn each_size_is_held_to_its_own_range_and_rounded() {
        let mut l = SizeLink::default();
        l.step(&[5.0, 5.0, 5.0], &lim(), Some(0), true);
        let c = l.step(&[60.5, 5.0, 5.0], &lim(), Some(0), true);
        assert_eq!(c, vec![(1, 24.0), (2, 61.0)]);
        // The one that could not follow is not taken for a change next frame.
        assert!(l.step(&[60.5, 24.0, 61.0], &lim(), Some(0), true).is_empty());
        // A change on the narrow one spreads its smaller number to the others.
        let c = l.step(&[60.5, 10.0, 61.0], &lim(), Some(1), true);
        assert_eq!(c, vec![(0, 10.0), (2, 10.0)]);
    }

    #[test]
    fn two_changes_in_one_frame_pick_the_tool_in_hand() {
        let mut l = SizeLink::default();
        l.step(&[5.0, 5.0, 5.0], &lim(), None, true);
        let c = l.step(&[7.0, 5.0, 9.0], &lim(), Some(2), true);
        assert_eq!(c, vec![(0, 9.0), (1, 9.0)]);
        let mut l = SizeLink::default();
        l.step(&[5.0, 5.0, 5.0], &lim(), None, true);
        let c = l.step(&[7.0, 5.0, 9.0], &lim(), None, true);
        assert_eq!(c, vec![(1, 7.0), (2, 7.0)], "with no tool in hand, the first to move wins");
    }

    #[test]
    fn off_leaves_every_size_alone_and_turning_it_on_starts_clean() {
        let mut l = SizeLink::default();
        l.step(&[5.0, 5.0, 5.0], &lim(), Some(0), true);
        assert!(l.step(&[8.0, 5.0, 5.0], &lim(), Some(0), false).is_empty());
        assert_eq!(l.step(&[8.0, 5.0, 5.0], &lim(), Some(0), true), vec![(1, 8.0), (2, 8.0)], "turned on again: they match the tool in hand");
        assert_eq!(l.step(&[9.0, 8.0, 8.0], &lim(), Some(0), true), vec![(1, 9.0), (2, 9.0)]);
    }

    #[test]
    fn a_size_that_already_matches_is_not_rewritten() {
        let mut l = SizeLink::default();
        l.step(&[5.0, 5.0, 5.0], &lim(), Some(0), true);
        assert_eq!(l.step(&[5.0, 5.0, 8.0], &lim(), Some(2), true), vec![(0, 8.0), (1, 8.0)]);
        l.step(&[8.0, 8.0, 8.0], &lim(), Some(2), true);
        assert_eq!(l.step(&[8.0, 3.0, 8.0], &lim(), Some(1), true), vec![(0, 3.0), (2, 3.0)]);
    }

    #[test]
    fn every_slot_has_a_sane_limit_and_the_tool_in_hand_maps_to_one() {
        for s in Slot::all() {
            let l = s.limit();
            assert!(l.min >= 0.5 && l.max > l.min, "{s:?}");
        }
        let d = DryId::Chalk;
        assert_eq!(Slot::of_tool("brush", false, d), Some(Slot::VBrush));
        assert_eq!(Slot::of_tool("brush", true, d), Some(Slot::PBrush));
        assert_eq!(Slot::of_tool("eraser", true, d), Some(Slot::PEraser));
        assert_eq!(Slot::of_tool("airbrush", false, d), Some(Slot::Soft(SoftKind::Airbrush)));
        assert_eq!(Slot::of_tool("charcoal", false, d), Some(Slot::Dry(DryId::Chalk)));
        assert_eq!(Slot::of_tool("blur-brush", true, d), Some(Slot::Blur));
        assert_eq!(Slot::of_tool("select", false, d), None);
        let all = Slot::all();
        assert!(all.iter().enumerate().all(|(i, s)| all.iter().position(|o| o == s) == Some(i)), "no slot twice");
    }
}

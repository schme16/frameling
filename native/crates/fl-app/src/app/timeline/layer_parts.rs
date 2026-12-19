//! Where the parts of a row in the layer column sit (the buttons, the twisty, the name, the tags), worked out from the row's
//! rectangle alone. Drawing, pressing and the tooltips all read the same boxes, so what you see is what you click. Pure.

use egui::{pos2, vec2, Pos2, Rect};
use fl_doc::tl::effects_edit::Drop;

/// A row's small buttons are this big (the detailed look's `.tl-icon-btn`), and sit this far apart.
pub const BTN: f32 = 21.0;
pub const STEP: f32 = 23.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// Anywhere else on the row.
    Row,
    Name,
    /// The little arrow that opens a layer's property rows, or a folder's rows.
    Twisty,
    Solo,
    Eye,
    Lock,
    Onion,
    More,
    /// The mask chip: what a mask cuts, or the mask that cuts this layer.
    MaskLink,
    /// The small mark for a clip, a blend mode or effects.
    LookTag,
    /// One half of a pair shown as one row (0 is the left one).
    Half(u8),
}

/// The chip a row shows for masks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Chip {
    #[default]
    None,
    /// This layer is a mask.
    Mask,
    /// This layer is cut by a mask.
    Masked,
}

/// What decides where a layer row's parts go.
#[derive(Clone, Copy, Debug, Default)]
pub struct LayerShape {
    pub detailed: bool,
    /// How many folders in (0 when on the stage).
    pub depth: usize,
    /// Has property rows, so shows a twisty (the detailed look only).
    pub twisty: bool,
    /// A pair shown as one row: halves, eye and lock only.
    pub pair_row: bool,
    pub chip: Chip,
    pub look: bool,
}

/// How far in a row sits inside `depth` folders: a full step for each of the first six, then small ones, and never so far that a very
/// deep row has no room for its name.
pub fn indent(depth: usize) -> f32 {
    let full = depth.min(6) as f32 * 14.0;
    (full + depth.saturating_sub(6) as f32 * 4.0).min(120.0)
}

/// Where the name starts: after the grip or twisty, and the picture (the same in both looks).
pub fn name_x(left: f32, detailed: bool, depth: usize) -> f32 {
    let x = left + if detailed { 7.0 } else { 2.0 } + indent(depth);
    if detailed { x + 16.0 + 2.0 + 18.0 + 4.0 } else { x + 12.0 + 4.0 + 20.0 + 4.0 }
}

fn btn(x: f32, cy: f32) -> Rect {
    Rect::from_center_size(pos2(x, cy), vec2(BTN, BTN))
}

/// The parts of a layer's row, the buttons first (right to left), then the tags, then the name. Anything not in the list is `Part::Row`.
pub fn layer_parts(rect: Rect, s: &LayerShape) -> Vec<(Part, Rect)> {
    let cy = rect.center().y;
    let mut out = Vec::new();
    let mut bx = rect.right() - 4.0 - 10.5;
    let push = |out: &mut Vec<(Part, Rect)>, p: Part, bx: &mut f32| {
        out.push((p, btn(*bx, cy)));
        *bx -= STEP;
    };
    push(&mut out, Part::More, &mut bx);
    if !s.pair_row {
        push(&mut out, Part::Onion, &mut bx);
    }
    push(&mut out, Part::Lock, &mut bx);
    push(&mut out, Part::Eye, &mut bx);
    if s.detailed && !s.pair_row {
        push(&mut out, Part::Solo, &mut bx);
    }
    // What is left of the last button is where the tags and the name live.
    let mut x = bx + STEP - 10.5 - 2.0;
    let tag = |out: &mut Vec<(Part, Rect)>, p: Part, w: f32, x: &mut f32| {
        out.push((p, Rect::from_min_max(pos2(*x - w, cy - 10.0), pos2(*x, cy + 10.0))));
        *x -= w + 2.0;
    };
    match s.chip {
        Chip::Mask => tag(&mut out, Part::MaskLink, 24.0, &mut x),
        Chip::Masked => tag(&mut out, Part::MaskLink, 20.0, &mut x),
        Chip::None => {}
    }
    if s.look {
        tag(&mut out, Part::LookTag, 16.0, &mut x);
    }
    if s.pair_row {
        // Pixels on the left, vectors on the right.
        out.push((Part::Half(1), Rect::from_min_max(pos2(x - 24.0, cy - 11.0), pos2(x, cy + 11.0))));
        out.push((Part::Half(0), Rect::from_min_max(pos2(x - 48.0, cy - 11.0), pos2(x - 24.0, cy + 11.0))));
        x -= 50.0;
    }
    let nx = name_x(rect.left(), s.detailed, s.depth);
    out.push((Part::Name, Rect::from_min_max(pos2(nx, rect.top()), pos2((x - 2.0).max(nx + 8.0), rect.bottom()))));
    if s.twisty && s.detailed {
        out.push((Part::Twisty, Rect::from_min_size(pos2(rect.left() + 7.0 + indent(s.depth), cy - 10.0), vec2(16.0, 20.0))));
    }
    out
}

/// A folder's row: the twisty, the name, the eye and the "..." (which shows on hover).
pub fn folder_parts(rect: Rect, depth: usize) -> Vec<(Part, Rect)> {
    let cy = rect.center().y;
    let x = rect.left() + 4.0 + indent(depth);
    let more = Rect::from_center_size(pos2(rect.right() - 6.0 - 12.0, cy), vec2(24.0, 24.0));
    let eye = Rect::from_center_size(pos2(rect.right() - 6.0 - 12.0 - 30.0, cy), vec2(24.0, 24.0));
    let nx = x + 22.0 + 6.0 + 16.0 + 6.0;
    vec![
        (Part::More, more),
        (Part::Eye, eye),
        (Part::Twisty, Rect::from_center_size(pos2(x + 11.0, cy), vec2(22.0, 22.0))),
        (Part::Name, Rect::from_min_max(pos2(nx, rect.top()), pos2((eye.left() - 6.0).max(nx + 8.0), rect.bottom()))),
    ]
}

/// The part a point is on (the first box that has it), or the row itself.
pub fn part_at(parts: &[(Part, Rect)], pt: Pos2) -> Part {
    parts.iter().find(|(_, r)| r.contains(pt)).map_or(Part::Row, |(p, _)| *p)
}

/// Where a layer dropped on a layer lands: the top half is above it, the bottom half below.
pub fn drop_on_layer(frac: f32) -> Drop {
    if frac < 0.5 { Drop::Above } else { Drop::Below }
}

/// Where a layer dropped on a folder's row lands: the top edge is above the folder; the bottom edge is below it when it is folded
/// shut; anywhere else is inside it.
pub fn drop_on_folder(frac: f32, collapsed: bool) -> Drop {
    if frac < 0.3 {
        Drop::Above
    } else if frac > 0.7 && collapsed {
        Drop::Below
    } else {
        Drop::Into
    }
}

/// How far down a row a point is, 0 to 1.
pub fn frac_of(rect: Rect, y: f32) -> f32 {
    ((y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0)
}

/// The tip over a layer's own buttons (`title` in `Layers.tsx`), by what state it is in.
pub fn button_tip(part: Part, on: bool, mask: bool) -> &'static str {
    match (part, on) {
        (Part::Eye, true) if mask => "Mask is on. Click to turn it off for a moment: it is kept, and cuts nothing.",
        (Part::Eye, false) if mask => "Mask is off. Click to turn it on again.",
        (Part::Eye, true) => "Hide this layer",
        (Part::Eye, false) => "Show this layer",
        (Part::Lock, true) => "Unlock this layer",
        (Part::Lock, false) => "Lock this layer so it can not be changed by accident",
        (Part::Onion, true) => "Leave this layer out of the onion skin (handy for backgrounds)",
        (Part::Onion, false) => "Show this layer in the onion skin",
        (Part::Solo, true) => "Show the other layers again",
        (Part::Solo, false) => "Show only this layer (solo)",
        (Part::More, _) => "More: see-through, move up or down, duplicate, delete",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> Rect {
        Rect::from_min_size(pos2(0.0, 100.0), vec2(235.0, 28.0))
    }

    #[test]
    fn the_buttons_run_right_to_left_and_do_not_overlap() {
        let s = LayerShape { detailed: true, twisty: true, ..Default::default() };
        let parts = layer_parts(row(), &s);
        let order: Vec<Part> = parts.iter().map(|p| p.0).collect();
        assert_eq!(&order[..5], &[Part::More, Part::Onion, Part::Lock, Part::Eye, Part::Solo]);
        for w in parts[..5].windows(2) {
            assert!(w[0].1.left() >= w[1].1.right(), "{:?} overlaps {:?}", w[0], w[1]);
        }
        // The name is what is left in the middle, the twisty at the start.
        let name = parts.iter().find(|p| p.0 == Part::Name).unwrap().1;
        assert!(name.left() < name.right() && name.right() <= parts[4].1.left());
        assert!(parts.iter().any(|p| p.0 == Part::Twisty));
    }

    #[test]
    fn the_clean_look_has_no_solo_and_no_twisty() {
        let parts = layer_parts(row(), &LayerShape { twisty: true, ..Default::default() });
        assert!(parts.iter().all(|p| p.0 != Part::Solo && p.0 != Part::Twisty));
    }

    #[test]
    fn a_pair_row_keeps_the_eye_and_the_lock_for_both_and_shows_two_halves() {
        let parts = layer_parts(row(), &LayerShape { pair_row: true, detailed: true, ..Default::default() });
        let has = |p: Part| parts.iter().any(|x| x.0 == p);
        assert!(has(Part::Eye) && has(Part::Lock) && has(Part::Half(0)) && has(Part::Half(1)));
        assert!(!has(Part::Onion) && !has(Part::Solo));
    }

    #[test]
    fn tags_sit_between_the_name_and_the_buttons() {
        let plain = layer_parts(row(), &LayerShape { detailed: true, ..Default::default() });
        let tagged = layer_parts(row(), &LayerShape { detailed: true, chip: Chip::Mask, look: true, ..Default::default() });
        let w = |v: &[(Part, Rect)]| v.iter().find(|p| p.0 == Part::Name).unwrap().1.width();
        assert!(w(&tagged) < w(&plain));
        let solo = tagged.iter().find(|p| p.0 == Part::Solo).unwrap().1;
        let mask = tagged.iter().find(|p| p.0 == Part::MaskLink).unwrap().1;
        let look = tagged.iter().find(|p| p.0 == Part::LookTag).unwrap().1;
        assert!(mask.right() <= solo.left() && look.right() <= mask.left());
    }

    #[test]
    fn a_point_is_on_the_part_that_has_it() {
        let s = LayerShape { detailed: true, ..Default::default() };
        let parts = layer_parts(row(), &s);
        let eye = parts.iter().find(|p| p.0 == Part::Eye).unwrap().1;
        assert_eq!(part_at(&parts, eye.center()), Part::Eye);
        assert_eq!(part_at(&parts, pos2(1.0, 101.0)), Part::Row);
        let name = parts.iter().find(|p| p.0 == Part::Name).unwrap().1;
        assert_eq!(part_at(&parts, name.center()), Part::Name);
    }

    #[test]
    fn a_folder_row_has_its_twisty_name_eye_and_more() {
        let parts = folder_parts(row(), 1);
        let order: Vec<Part> = parts.iter().map(|p| p.0).collect();
        assert_eq!(order, vec![Part::More, Part::Eye, Part::Twisty, Part::Name]);
        let (more, eye) = (parts[0].1, parts[1].1);
        assert!(eye.right() <= more.left());
        let name = parts[3].1;
        assert!(name.right() <= eye.left());
    }

    #[test]
    fn where_a_drop_lands() {
        assert_eq!(drop_on_layer(0.2), Drop::Above);
        assert_eq!(drop_on_layer(0.5), Drop::Below);
        assert_eq!(drop_on_folder(0.1, false), Drop::Above);
        assert_eq!(drop_on_folder(0.5, false), Drop::Into);
        assert_eq!(drop_on_folder(0.9, false), Drop::Into);
        assert_eq!(drop_on_folder(0.9, true), Drop::Below);
        assert_eq!(drop_on_folder(0.5, true), Drop::Into);
        let r = row();
        assert_eq!(frac_of(r, r.top()), 0.0);
        assert!((frac_of(r, r.center().y) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_buttons_say_what_they_will_do() {
        assert_eq!(button_tip(Part::Eye, true, false), "Hide this layer");
        assert_eq!(button_tip(Part::Eye, false, false), "Show this layer");
        assert!(button_tip(Part::Eye, true, true).starts_with("Mask is on"));
        assert_eq!(button_tip(Part::Solo, false, false), "Show only this layer (solo)");
        assert_eq!(button_tip(Part::Lock, true, false), "Unlock this layer");
    }

    #[test]
    fn the_name_starts_in_the_same_place_in_both_looks() {
        assert_eq!(name_x(0.0, true, 0), 7.0 + 18.0 + 18.0 + 4.0);
        assert_eq!(name_x(0.0, false, 0), 2.0 + 16.0 + 20.0 + 4.0);
        assert_eq!(name_x(0.0, true, 2), name_x(0.0, true, 0) + 28.0);
    }
}

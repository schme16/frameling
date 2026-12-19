//! What the tool bar holds for each tool, in order of use: the one place that says which options a tool has up top. A narrow window moves
//! the tail of a list into More (`bar_fit.rs`), so the first items are the ones people reach for most.

use super::bar::Item::{self, *};
use super::bar_more::cmd;

const ZOOM_IN: Item = cmd("Zoom in", "view.zoomIn", "Get closer to your drawing.");
const ZOOM_OUT: Item = cmd("Zoom out", "view.zoomOut", "Move further away.");
const FIT: Item = cmd("Fit to window", "view.fit", "Show the whole page.");
const ACTUAL: Item = cmd("100%", "view.zoom100", "One drawing pixel for each screen pixel.");
const CENTRE: Item = cmd("Centre", "view.center", "Put the page in the middle of the window.");
const CAM_RESET: Item = cmd("Whole stage again", "camera.reset", "Put the camera back to see the whole stage.");
const CAM_LOOK: Item = cmd("Look through the camera", "camera.lookThrough", "See the picture the way the camera does.");
const XF_APPLY: Item = cmd("Apply", "transform.apply", "Keep the change (Enter).");
const XF_BACK: Item = cmd("Put back", "transform.putBack", "Undo the change and start again (Escape).");
const XF_PIVOT: Item = cmd("Pivot to the middle", "transform.pivotMiddle", "Put the point it turns around back in the middle.");
const SEL_ALL: Item = cmd("Select all", "select.all", "Pick everything on this layer.");
const SEL_INVERT: Item = cmd("Invert", "select.invert", "Pick what is not picked, and let go of what is.");
const SEL_NONE: Item = cmd("Deselect", "select.none", "Let go of the pick.");
const FLIP_H: Item = cmd("Flip left-right", "pixel.flipH", "Mirror the picked pixels left to right.");
const FLIP_V: Item = cmd("Flip up-down", "pixel.flipV", "Mirror the picked pixels top to bottom.");
const FROM_PICK_PX: Item = cmd("Brush from selection", "brush.fromSelection", "Turn the selected pixels into a brush you stamp by clicking.");
const SLICES: Item = cmd("Slices list", "view.panel.slices", "Open the list of slices.");
const MARKS_FRAME: Item = cmd("Clear this frame", "marks.clearFrame", "Remove the marks showing on this frame.");
const MARKS_ALL: Item = cmd("Clear all", "marks.clearAll", "Remove every mark on this page.");
const TILE_FX: Item = cmd("Flip left-right", "tiles.flipX", "Mirror the tile left to right (Shift+H).");
const TILE_FY: Item = cmd("Flip up-down", "tiles.flipY", "Mirror the tile top to bottom (Shift+V).");
const TILE_TURN: Item = cmd("Turn", "tiles.rotate", "A quarter turn clockwise (Shift+R). Only square tiles can turn.");
const TILE_NEW: Item = cmd("New tile", "tiles.new", "Make a new tile.");
const TILE_MOVE: Item = cmd("Move to layer...", "tiles.moveToLayer", "Take the picked tiles off this layer and put them on another tile layer.");
const TILE_COPY: Item = cmd("Copy to layer...", "tiles.copyToLayer", "Put a copy of the picked tiles on another tile layer.");
const TILE_CLEAR: Item = cmd("Clear", "edit.delete", "Empty the picked cells (Delete).");
const BONE_NEXT: Item = cmd("Add next bone", "rig.addChildBone", "Add a bone after the picked one.");
const BONE_DEL: Item = cmd("Remove bone", "rig.deleteBone", "Take the picked bone away.");
const BONE_ATTACH: Item = cmd("Attach parts", "rig.autoAttach", "Tie each part of the drawing to its nearest bone.");
const BONE_PIN: Item = cmd("Pin", "rig.togglePin", "Pin or free the picked bone.");
const BONE_UP: Item = cmd("Pick the one above", "rig.pickParent", "Step to the bone this one hangs from.");
const BONE_DOWN: Item = cmd("Pick the one below", "rig.pickChild", "Step to a bone hanging from this one.");
const POSE_SAVE: Item = cmd("Save pose", "rig.savePose", "Keep this pose to use again.");
const POSE_MIRROR: Item = cmd("Mirror", "rig.mirrorPose", "Flip the pose left to right.");
const POSE_RESET: Item = cmd("Reset", "rig.resetPose", "Put every bone back as drawn.");
const W_SMOOTH: Item = cmd("Smooth all", "rig.smoothWeights", "Blend the weights everywhere.");
const W_EVEN: Item = cmd("Even out totals", "rig.normaliseWeights", "Make each point's weights add up to one.");
const W_WIDTH: Item = cmd("Shape the width", "width.tool", "Make a line fat or thin along its length.");

/// Every command a bar button runs, so a test can check they exist.
pub const BUTTONS: &[Item] = &[
    ZOOM_IN, ZOOM_OUT, FIT, ACTUAL, CENTRE, CAM_RESET, CAM_LOOK, XF_APPLY, XF_BACK, XF_PIVOT, SEL_ALL, SEL_INVERT, SEL_NONE, FLIP_H, FLIP_V, FROM_PICK_PX, SLICES, MARKS_FRAME, MARKS_ALL, TILE_FX, TILE_FY,
    TILE_TURN, TILE_NEW, TILE_MOVE, TILE_COPY, TILE_CLEAR, BONE_NEXT, BONE_DEL, BONE_ATTACH, BONE_PIN, BONE_UP, BONE_DOWN, POSE_SAVE, POSE_MIRROR, POSE_RESET, W_SMOOTH, W_EVEN, W_WIDTH,
];

/// What the bar holds for a tool on this kind of layer. Empty: the bar says what the tool is for instead.
pub fn plan(tool: &str, pixel: bool) -> &'static [Item] {
    // The tools that are the same on any layer.
    match tool {
        "camera" => return &[CAM_RESET, CAM_LOOK],
        "zoom" | "hand" => return &[ZOOM_IN, ZOOM_OUT, FIT, ACTUAL, CENTRE],
        "transform" => return &[SelNumbers, XF_APPLY, XF_BACK, XF_PIVOT],
        "notes" => return &[NotesPin],
        "marks" => return &[MarksShape, MarksThickness, MarksPin, MarksShow, MARKS_FRAME, MARKS_ALL],
        "record-move" => return &[RecordDetail, RecordKeep, RecordFace],
        "eyedropper" => return &[PickLayer],
        "bone" => return &[BoneTool, BONE_NEXT, BONE_DEL, BONE_ATTACH],
        "bone-edit" => return &[BoneTool, BONE_NEXT, BONE_PIN, BONE_DEL, BONE_UP, BONE_DOWN],
        "bone-remove" => return &[BoneTool, RigRemoveHow],
        "pose" => return &[RigGrab, RigStretch, BONE_PIN, POSE_SAVE, POSE_MIRROR, POSE_RESET],
        "weights" => return &[RigBrushMode, RigBrushSize, RigBrushStrength, W_SMOOTH, W_EVEN],
        "tile-brush" | "tile-rect" | "tile-fill" | "tile-eraser" | "tile-picker" => return &[TILE_FX, TILE_FY, TILE_TURN, TileAuto, TILE_NEW],
        "tile-select" => return &[TILE_MOVE, TILE_COPY, TILE_CLEAR],
        "tile-shape" => return &[],
        "points" => return &[PointsSmooth, PointsDelete, W_WIDTH],
        "width" => return &[WidthDelete, WidthEven],
        "shape-builder" => return &[BuilderMode, BuilderLook],
        _ => {}
    }
    if pixel || tool.starts_with("pixel-") {
        return pixel_plan(tool);
    }
    match tool {
        "brush" => &[ColourA, BrushPicker, BrushSize, Stabilizer("brush"), Smoothing, GrainGrows, HoldTidy, Mirror],
        "pencil" => &[ColourA, PencilLine, PencilSize, PencilTip, Stabilizer("pencil"), HoldTidy, Mirror],
        "eraser" => &[EraserWay, EraserSize, Stabilizer("eraser"), Mirror],
        "rect" => &[ShapeInside, ShapeOutline, ShapeStroke, Corners, Merge, Mirror],
        "ellipse" | "pen" => &[ShapeInside, ShapeOutline, ShapeStroke, Merge, Mirror],
        "line" => &[ColourA, ShapeStroke, Merge, Mirror],
        "polygon" => &[ShapeInside, ShapeOutline, ShapeStroke, Sides, Merge, Mirror],
        "star" => &[ShapeInside, ShapeOutline, ShapeStroke, Points, Dip, Merge, Mirror],
        "select" | "select-lasso" | "select-polygon" => &[Picks, SelNumbers, SelAutoLayer, SelHandles, XF_APPLY, XF_BACK],
        "select-magnetic" => &[Picks, SelNumbers, Cling, SelAutoLayer, SelHandles, XF_APPLY, XF_BACK],
        "fill" => &[ColourA, FillGap, FillTop, FillAll],
        "text" => &[ColourA, TextFont, TextSize, TextWeight, TextAlign],
        _ => &[],
    }
}

/// The tools on a pixel layer (and the ones that only work on one).
fn pixel_plan(tool: &str) -> &'static [Item] {
    match tool {
        // In the vector brush's order: the brush, its size, steady, then what is the pixel brush's own.
        "brush" => &[ColourA, BrushPicker, PxBrushSize, Stabilizer("brush"), PxOpacity, PxHardness, PxEdges, PxSpacing, PxFlow, Mirror, FROM_PICK_PX],
        "pixel-brush" => &[ColourA, BrushPicker, PxBrushSize, Stabilizer("pixel-brush"), PxOpacity, PxHardness, PxEdges, PxSpacing, PxFlow, Mirror, FROM_PICK_PX],
        "pencil" => &[ColourA, PxSize, PxTip, PxPerfect, Stabilizer("pencil"), Mirror],
        "eraser" => &[PxEraserSize, Stabilizer("eraser"), Mirror],
        "shade" => &[PxShadeWay, PxSize, PxTip, PxPerfect, Mirror, Stabilizer("shade")],
        "dither" => &[ColourA, PxDitherSize, Mirror],
        "spray" => &[ColourA, PxSpraySize, Stabilizer("spray"), Mirror],
        "soft-brush" | "airbrush" | "highlighter" => &[ColourA, SoftSize, SoftHardness, SoftFlow, SoftBuilds, Stabilizer("soft-brush")],
        "soft-eraser" | "smudge" => &[SoftSize, SoftHardness, SoftFlow, SoftBuilds, Stabilizer("soft-brush")],
        "charcoal" => &[ColourA, DryMedium, DrySize, DryPress, DryEdge, GrainGrows, Stabilizer("charcoal")],
        "clone-stamp" => &[CloneSample, CloneAlign, CloneSize, CloneHardness, CloneFlow, CloneSource],
        "blur-brush" | "sharpen-brush" => &[RetouchSize, RetouchHardness, RetouchAmount],
        "slice" => &[SliceShow, SLICES],
        "rect" | "ellipse" => &[ShapeInside, ShapeOutline, PxFilled, PxThick, PxOutline, Mirror],
        "line" => &[ColourA, PxThick, PxOutline, Mirror],
        "fill" => &[ColourA, FillAlike, FillTouching, FillSmooth],
        "select" | "pixel-select" | "pixel-select-lasso" | "select-lasso" | "pixel-select-polygon" | "select-polygon" => &[PxSelectOp, SelNumbers, SEL_ALL, SEL_INVERT, SEL_NONE, FLIP_H, FLIP_V],
        "pixel-select-magnetic" | "select-magnetic" => &[PxSelectOp, SelNumbers, Cling, SEL_ALL, SEL_INVERT, SEL_NONE, FLIP_H, FLIP_V],
        "pixel-select-wand" => &[PxSelectOp, PxMatch, PxTouching, SelNumbers, SEL_ALL, SEL_INVERT, SEL_NONE, FLIP_H, FLIP_V],
        "eyedropper" => &[PickLayer],
        "text" => &[ColourA, PxTextFont, PxTextSize, PxTextBold, PxTextAlign, PxTextSpacing, PxTextLineGap],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_tool_in_the_registry_is_planned_or_says_why_not() {
        // A tool with no list says what it is for in the hint line instead, or has nothing to set.
        let tools: serde_json::Value = serde_json::from_str(include_str!("../../../../../data/registry/tools.json")).unwrap();
        let mut bare: Vec<String> = Vec::new();
        for t in tools.as_array().unwrap() {
            let id = t["id"].as_str().unwrap();
            for pixel in [false, true] {
                if plan(id, pixel).is_empty() && super::super::bar::hint(id, pixel).is_empty() && t["hasOptions"].as_bool() == Some(true) {
                    bare.push(format!("{id}{}", if pixel { " (pixel)" } else { "" }));
                }
            }
        }
        assert!(bare.is_empty(), "{bare:?} have nothing in the bar and no line about them");
    }

    #[test]
    fn the_bar_never_sends_you_to_the_panel() {
        let tools: serde_json::Value = serde_json::from_str(include_str!("../../../../../data/registry/tools.json")).unwrap();
        for t in tools.as_array().unwrap() {
            let id = t["id"].as_str().unwrap();
            for pixel in [false, true] {
                let h = super::super::bar::hint(id, pixel);
                assert!(!h.to_lowercase().contains("panel"), "{id}: {h}");
            }
        }
    }

    #[test]
    fn every_button_runs_a_command_that_exists() {
        let cmds: serde_json::Value = serde_json::from_str(include_str!("../../../../../data/registry/commands.json")).unwrap();
        let ids: HashSet<&str> = cmds.as_array().unwrap().iter().filter_map(|c| c["id"].as_str()).collect();
        for b in BUTTONS {
            let Item::Cmd(c) = b else { panic!("not a button") };
            assert!(ids.contains(c.command), "{}", c.command);
            assert!(!c.label.contains('\u{2014}') && !c.tip.contains('\u{2014}'), "{}", c.command);
        }
    }

    #[test]
    fn the_most_wanted_item_comes_first() {
        // The brushes, pixel and vector alike: the colour, the brush, its size, then steady. Select: its mode first.
        assert_eq!(pixel_plan("brush")[..4], [ColourA, BrushPicker, PxBrushSize, Stabilizer("brush")]);
        assert_eq!(pixel_plan("pixel-brush")[..4], [ColourA, BrushPicker, PxBrushSize, Stabilizer("pixel-brush")]);
        assert_eq!(plan("brush", false)[..4], [ColourA, BrushPicker, BrushSize, Stabilizer("brush")]);
        assert_eq!(pixel_plan("pencil")[..2], [ColourA, PxSize]);
        assert_eq!(pixel_plan("pixel-select-wand")[0], PxSelectOp);
    }

    #[test]
    fn the_pencil_tip_sits_right_after_the_size_on_both_kinds_of_layer() {
        let v = plan("pencil", false);
        let at = v.iter().position(|i| *i == PencilSize).unwrap();
        assert_eq!(v[at + 1], PencilTip);
        let p = pixel_plan("pencil");
        let at = p.iter().position(|i| *i == PxSize).unwrap();
        assert_eq!(p[at + 1], PxTip);
        assert!(pixel_plan("shade").contains(&PxTip), "the shade tool paints with the same tip");
    }

    #[test]
    fn buttons_have_plain_short_labels() {
        for b in BUTTONS {
            let Item::Cmd(c) = b else { panic!() };
            assert!(c.label.len() <= 26, "{}", c.label);
        }
    }
}

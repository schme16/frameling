//! Which of the Tool options panel's controls say the same thing as an item in the bar. The More dropdown holds the options the bar did
//! not fit and then the tool's other options, so the panel's own copy of anything the bar (or the dropdown's top) already has is left out
//! (`controls::hiding`). The ids are the ones the panel's controls are drawn with.

use super::bar::Item;
use super::bar_more::Button;

/// The ids of the panel controls that an item stands for. Empty when the item has no twin in the panel (a button, say).
pub fn body_ids(item: Item) -> &'static [&'static str] {
    use Item::*;
    match item {
        BrushPicker => &["brush-picker"],
        BrushSize => &["tool-brush-size"],
        Stabilizer(_) => &["tool-stabilizer"],
        PencilLine => &["tool-pencil-line"],
        PencilSize => &["tool-pencil-size"],
        PencilTip => &["tool-pencil-tip"],
        EraserWay => &["tool-eraser-way"],
        EraserSize => &["tool-eraser-size"],
        ShapeStroke => &["tool-shape-stroke"],
        Corners => &["tool-corner"],
        Sides => &["tool-sides"],
        Points => &["tool-points"],
        Dip => &["tool-dip"],
        Merge => &["tool-merge-shapes"],
        Picks => &["tool-select-picks"],
        SelHandles => &["tool-select-handles"],
        SelAutoLayer => &["tool-select-auto-layer"],
        Cling => &["tool-cling"],
        FillGap => &["tool-fill-gap"],
        FillTop => &["tool-fill-top"],
        FillAll => &["tool-fill-all"],
        PickLayer => &["tool-pick-layer"],
        TextFont => &["text-font"],
        TextSize => &["text-size"],
        TextWeight => &["text-weight"],
        TextAlign => &["text-align"],
        ColourA | ShapeInside | ShapeOutline => &[],
        PxTextFont => &["pxt-font"],
        PxTextSize => &["pxt-size", "pxt-px"],
        PxTextBold => &["pxt-bold"],
        PxTextSpacing => &["pxt-spacing"],
        PxTextLineGap => &["pxt-linegap"],
        PxTextAlign => &["pxt-align"],
        FillAlike => &["px-fill-match"],
        FillTouching => &["px-fill-all"],
        FillSmooth => &["px-fill-smooth"],
        Smoothing => &["tool-smoothing"],
        HoldTidy => &["tool-hold-tidy"],
        Mirror => &["tool-mirror", "px-mirror"],
        PxSize => &["px-size"],
        PxPerfect => &["px-perfect"],
        PxTip => &["px-tip"],
        PxEraserSize => &["px-eraser-size"],
        PxSpraySize => &["px-spray-size"],
        PxDitherSize => &["px-dither-size"],
        PxShadeWay => &["px-shade-way"],
        PxBrushSize => &["px-brush-size"],
        PxSpacing => &["px-brush-spacing"],
        PxEdges => &["px-brush-edges"],
        PxHardness => &["px-brush-hardness"],
        PxFlow => &["px-flow"],
        PxOpacity => &["px-opacity"],
        PxFilled => &["px-filled"],
        PxThick => &["px-thick"],
        PxOutline => &["px-outline"],
        PxSelectOp => &["px-select-op"],
        PxMatch => &["px-select-match"],
        PxTouching => &["px-select-touching"],
        SoftSize => &["soft-size"],
        SoftHardness => &["soft-hardness"],
        SoftFlow => &["soft-flow"],
        SoftBuilds => &["soft-builds-up"],
        DryMedium => &["dry-medium"],
        DrySize => &["dry-size"],
        DryPress => &["dry-press"],
        DryEdge => &["dry-edge"],
        CloneSample => &["clone-sample"],
        CloneAlign => &["clone-align"],
        CloneSize => &["clone-size"],
        CloneHardness => &["clone-hardness"],
        CloneFlow => &["clone-flow"],
        CloneSource => &["clone-forget"],
        SliceShow => &["slice-show"],
        RecordDetail => &["record-detail"],
        RecordKeep => &["record-keep"],
        RecordFace => &["record-face"],
        NotesPin => &["notes-pin"],
        MarksShape => &["marks-shape"],
        MarksThickness => &["marks-thickness"],
        MarksPin => &["marks-pin"],
        MarksShow => &["marks-show"],
        BuilderMode => &["builder-mode"],
        BuilderLook => &["builder-look"],
        Cmd(Button { .. }) => &[],
        _ => &[],
    }
}

/// Every panel control id the given items stand for.
pub fn hidden_for(items: &[Item]) -> Vec<&'static str> {
    items.iter().flat_map(|i| body_ids(*i).iter().copied()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The panel's source files, to check an id here is one a control is really drawn with.
    const SOURCES: [&str; 10] = [
        include_str!("mirror_ui.rs"),
        include_str!("mod.rs"),
        include_str!("media.rs"),
        include_str!("pixel.rs"),
        include_str!("text_ui.rs"),
        include_str!("shapes.rs"),
        include_str!("select_ui.rs"),
        include_str!("retouch.rs"),
        include_str!("gest_ui.rs"),
        include_str!("marks_ui.rs"),
    ];

    #[test]
    fn every_id_is_one_the_panel_draws_a_control_with() {
        let mut all: Vec<Item> = Vec::new();
        let tools: serde_json::Value = serde_json::from_str(include_str!("../../../../../data/registry/tools.json")).unwrap();
        for t in tools.as_array().unwrap() {
            for pixel in [false, true] {
                all.extend_from_slice(super::super::bar::plan(t["id"].as_str().unwrap(), pixel));
            }
        }
        all.push(Item::TextFont);
        for item in all {
            for id in body_ids(item) {
                let quoted = format!("\"{id}\"");
                assert!(SOURCES.iter().any(|s| s.contains(&quoted)), "{item:?}: nothing in the panel is drawn with {id}");
            }
        }
    }

    #[test]
    fn the_brush_bar_leaves_its_size_and_picker_out_of_the_dropdown() {
        let ids = hidden_for(super::super::bar::plan("brush", false));
        assert!(ids.contains(&"tool-brush-size"));
        assert!(ids.contains(&"brush-picker"));
    }
}

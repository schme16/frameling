//! Why a command is greyed, in words (`src/core/commandReasons.ts`): a greyed menu row, palette row or button says what would turn
//! it on ("Select some shapes first.") instead of a generic note. Most commands have one sentence whatever the state; a few look at
//! the drawing, so the sentence given is the one for what is missing now. A feature's own handler can still say its own (that
//! wins, as a command's own `reason` does in the Electron app); this table is the one place the rest were written up together.
//!
//! Held to `goldens/shell/reasons.json.gz` (`test/native/reasons.gen.test.ts`): 200 states, every command.

/// What the sentences look at. The app fills it in each frame (`Env::reasons`).
#[derive(Clone, Debug, Default)]
pub struct ReasonCx {
    /// Inside a symbol (`doc.editing` has something in it).
    pub in_symbol: bool,
    /// The artboards share their layers (`doc.sharedLayers`).
    pub shared_layers: bool,
    /// How many shapes are picked.
    pub selection: usize,
    /// The picked layer, as far as the sentences care.
    pub layer: Option<LayerFacts>,
    /// A shape is half made (a pen, polygon or lasso holding points), so Redo waits.
    pub points_in_progress: bool,
}

#[derive(Clone, Debug, Default)]
pub struct LayerFacts {
    pub kind: String,
    pub is_mask: bool,
}

const CLOSE_SYMBOL_FIRST: &str = "Close the symbol you are editing first.";

/// The sentences that say the same thing in every state, by command id (sorted, so the lookup is a binary search).
const CONSTANT: &[(&str, &str)] = &[
    ("arrange.back", "Select some shapes first."),
    ("arrange.backward", "Select some shapes first."),
    ("arrange.breakApart", "Select some shapes first."),
    ("arrange.forward", "Select some shapes first."),
    ("arrange.front", "Select some shapes first."),
    ("arrange.group", "Select some shapes first."),
    ("arrange.strokeToLine", "Select a shape on a vector layer first."),
    ("arrange.tidyStroke", "Select a shape with an outline on a vector layer first."),
    ("arrange.ungroup", "Select a group first."),
    ("artboards.duplicate", "Close the symbol you are editing first."),
    ("artboards.find", "Close the symbol you are editing first."),
    ("artboards.new", "Close the symbol you are editing first."),
    ("artboards.newFolder", "Close the symbol you are editing first."),
    ("artboards.outOfFolder", "Open an artboard inside a folder first."),
    ("artboards.ungroupFolder", "Open an artboard inside a folder first."),
    ("artboards.wrapFolder", "Open an artboard inside a folder first."),
    ("artboards.zoomTo", "Close the symbol you are editing first."),
    ("audio.mute", "Add some sound first."),
    ("audio.remove", "Add some sound first."),
    ("audio.startHere", "Add some sound first."),
    ("brush.copyText", "Save a brush of your own first."),
    ("brush.delete", "Pick a brush of your own first. The built-in ones stay."),
    ("brush.pixelReset", "Pick a pixel brush that has been changed first."),
    ("brush.rename", "Pick a brush of your own first. The built-in ones stay."),
    ("brush.saveFile", "Save a brush of your own first."),
    ("brush.update", "Change a brush of your own first."),
    ("camera.lookThrough", "Add a camera first."),
    ("camera.pick", "Add a camera first."),
    ("camera.reset", "Add a camera first."),
    ("colors.recolourFrame", "Add a layer first."),
    ("colors.recolourLayer", "Add a layer first."),
    ("colors.recolourSelection", "Select something to recolour first."),
    ("convert.toPixels", "Pick a pixel layer first."),
    ("convert.toShapes", "Pick a layer with something drawn on it first."),
    ("draw.toggleMerge", "Merging shapes works on a vector layer. Pick one in the Layers panel, or add one."),
    ("edit.copy", "Select something first."),
    ("edit.copySvg", "Select some shapes first."),
    ("edit.cut", "Select something first."),
    ("edit.delete", "Select something to delete first."),
    ("edit.duplicate", "Select something first."),
    ("edit.paste", "Pasting works on a vector or pixel layer. Pick one in the Layers panel, or add one."),
    ("edit.undo", "Nothing to undo yet. Make a change first."),
    ("effects.add.adjust", "Pick a layer first."),
    ("effects.add.blur", "Pick a layer first."),
    ("effects.add.fringe", "Pick a layer first."),
    ("effects.add.glow", "Pick a layer first."),
    ("effects.add.grain", "Pick a layer first."),
    ("effects.add.motionblur", "Pick a layer first."),
    ("effects.add.outline", "Pick a layer first."),
    ("effects.add.pixelate", "Pick a layer first."),
    ("effects.add.shadow", "Pick a layer first."),
    ("effects.add.tooth", "Pick a layer first."),
    ("effects.add.vignette", "Pick a layer first."),
    ("effects.add.wave", "Pick a layer first."),
    ("effects.reset", "This layer has no effects or blend to put back."),
    ("flow.fromAny", "Pick a clip in the Clips panel first."),
    ("flow.try", "Make a clip first."),
    ("history.back", "Nothing to undo yet. Make a change first."),
    ("history.forward", "Nothing to redo yet. Undo something first."),
    ("layers.addHalf", "This layer already has both halves."),
    ("layers.delete", "A drawing needs at least one layer, so this one stays."),
    ("layers.deletePair", "Pick a layer that is half of a pair, with another layer left over."),
    ("layers.exportPicked", "Pick a layer with a picture first. Inside a symbol or a tile, go back out."),
    ("layers.flipMask", "Pick a layer that is a mask first."),
    ("layers.folderIntoFolder", "Pick a layer inside a folder first."),
    ("layers.folderOutOfFolder", "Pick a folder that sits inside another folder first."),
    ("layers.intoFolder", "Pick a layer first."),
    ("layers.maskOnOff", "Pick a layer that is a mask first."),
    ("layers.maskSwitch", "Pick a layer that has a mask first."),
    ("layers.moveTogether", "Pick two or more layers first: hold Ctrl and click them in the layer list."),
    ("layers.newFolder", "Pick a layer first."),
    ("layers.outOfFolder", "Pick a layer inside a folder first."),
    ("layers.removeMask", "Pick a layer that is a mask first."),
    ("layers.ungroupFolder", "Pick a layer inside a folder first."),
    ("layers.unpair", "Pick a layer that is half of a pair first."),
    ("layers.wrapFolder", "Pick a layer inside a folder first."),
    ("marks.clearAll", "Nothing is marked yet."),
    ("marks.clearFrame", "Nothing is marked on this frame."),
    ("motion.bounce", "Draw something on this frame first, then it can move."),
    ("motion.fadeIn", "Draw something on this frame first, then it can move."),
    ("motion.float", "Draw something on this frame first, then it can move."),
    ("motion.popIn", "Draw something on this frame first, then it can move."),
    ("motion.shake", "Draw something on this frame first, then it can move."),
    ("motion.wobble", "Draw something on this frame first, then it can move."),
    ("notes.clearDone", "Tick a note as done first."),
    ("notes.next", "Add a note first."),
    ("notes.previous", "Add a note first."),
    ("notes.toggleDone", "Write something in the note first."),
    ("palette.fromDrawing", "Pick a pixel layer first."),
    ("palette.fromSwatches", "Add some colours to your swatches first."),
    ("particles.shuffle", "Select a particle first."),
    ("pen.stabilizer", "Pick a drawing tool, like the brush or pen, first."),
    ("pixel.boardsToFrames", "Needs more than one board in a pixel art drawing."),
    ("pixel.changeWay", "Start a pixel art drawing first."),
    ("pixel.deleteSlice", "Pick a slice first."),
    ("pixel.flipH", "Pick a pixel layer first."),
    ("pixel.flipV", "Pick a pixel layer first."),
    ("pixel.framesToBoards", "Needs a pixel art drawing with more than one frame and a single board."),
    ("pixel.makeItMove", "Needs a pixel art picture, not an animation."),
    ("pixel.nextColor", "Pick a pixel layer first."),
    ("pixel.outline", "Pick a pixel layer first."),
    ("pixel.outlineInside", "Pick a pixel layer first."),
    ("pixel.paletteLock", "Pick a pixel layer first."),
    ("pixel.previousColor", "Pick a pixel layer first."),
    ("pixel.reduceToPalette", "Pick a pixel layer first."),
    ("pixel.rotate", "Pick a pixel layer first."),
    ("pixel.rotate180", "Pick a pixel layer first."),
    ("pixel.rotateLeft", "Pick a pixel layer first."),
    ("pixel.rotateRight", "Pick a pixel layer first."),
    ("pixel.shareLayers", "Needs more than one board. Add another first."),
    ("pixel.sizeDown", "Pick a pixel layer that can go smaller first."),
    ("pixel.sizeUp", "Pick a pixel layer that can go bigger first."),
    ("pixel.swapPaintBack", "Pick a colour B first."),
    ("pixel.unshareLayers", "The boards are not sharing layers."),
    ("pixel.zoom1", "Pick a pixel layer first."),
    ("pixel.zoom2", "Pick a pixel layer first."),
    ("pixel.zoom3", "Pick a pixel layer first."),
    ("pixel.zoom4", "Pick a pixel layer first."),
    ("pixel.zoom5", "Pick a pixel layer first."),
    ("pixel.zoom6", "Pick a pixel layer first."),
    ("popout.front", "Open the second window first."),
    ("popout.toggle", "The second window needs the desktop app."),
    ("quests.cardHome", "Start a quest first."),
    ("quests.resume", "Pause a quest first."),
    ("quests.stop", "Start a quest first."),
    ("quests.tuckCard", "Start a quest first."),
    ("quillPet.feed", "Turn on Show Quill in Preferences first."),
    ("quillPet.give", "Turn on Show Quill in Preferences first."),
    ("quillPet.pat", "Turn on Show Quill in Preferences first."),
    ("reference.fill", "Add a reference picture first."),
    ("reference.fit", "Add a reference picture first."),
    ("reference.pictureFromHere", "Pick a layer that has a reference picture first."),
    ("reference.place", "Add a reference picture first."),
    ("reference.removeFromHere", "Pick a frame where a picture starts, on a layer with more than one."),
    ("reference.reset", "Add a reference picture first."),
    ("reference.toggleShow", "Add a reference picture first."),
    ("rig.addChildBone", "Pick a bone first."),
    ("rig.autoAttach", "Add some bones to this layer first."),
    ("rig.bendLayer", "Add some bones, then pick a drawing layer that is not the skeleton."),
    ("rig.deleteBone", "Pick a bone first."),
    ("rig.deleteBranch", "Pick a bone first."),
    ("rig.detachLayer", "Pick a layer that is attached to bones first."),
    ("rig.mirrorPose", "Add some bones to this layer first."),
    ("rig.normaliseWeights", "Pick a layer that is attached to bones first."),
    ("rig.paintWeights", "Pick a layer that is attached to bones first."),
    ("rig.pickChild", "Pick a bone that has a child first."),
    ("rig.pickParent", "Pick a bone that has a parent first."),
    ("rig.renameBone", "Pick a bone first."),
    ("rig.resetPose", "Add some bones to this layer first."),
    ("rig.savePose", "Add some bones to this layer first."),
    ("rig.smoothWeights", "Pick a layer that is attached to bones first."),
    ("rig.swapSides", "Add some bones to this layer first."),
    ("rig.togglePin", "Pick a bone first."),
    ("select.alignBottom", "Select some shapes first, or make a pixel selection."),
    ("select.alignCentre", "Select some shapes first, or make a pixel selection."),
    ("select.alignLeft", "Select some shapes first, or make a pixel selection."),
    ("select.alignMiddle", "Select some shapes first, or make a pixel selection."),
    ("select.alignRight", "Select some shapes first, or make a pixel selection."),
    ("select.alignTop", "Select some shapes first, or make a pixel selection."),
    ("select.all", "Draw something on this layer first, then there is something to select."),
    ("select.flipH", "Select some shapes first."),
    ("select.flipV", "Select some shapes first."),
    ("select.invert", "Inverting a selection works on a pixel layer. Pick one first."),
    ("select.none", "Nothing is selected."),
    ("select.nudgeDown", "Select something to move first."),
    ("select.nudgeDownMore", "Select something to move first."),
    ("select.nudgeLeft", "Select something to move first."),
    ("select.nudgeLeftMore", "Select something to move first."),
    ("select.nudgeRight", "Select something to move first."),
    ("select.nudgeRightMore", "Select something to move first."),
    ("select.nudgeUp", "Select something to move first."),
    ("select.nudgeUpMore", "Select something to move first."),
    ("select.numbers", "Select something first."),
    ("select.spreadAcross", "Select three or more shapes first."),
    ("select.spreadDown", "Select three or more shapes first."),
    ("select.wand", "The magic wand works on a pixel layer. Pick one first."),
    ("symbols.deleteUnused", "There are no symbols yet."),
    ("symbols.edit", "Select a symbol on the canvas first."),
    ("symbols.exit", "You are not inside a symbol."),
    ("symbols.exitAll", "You are not inside a symbol."),
    ("symbols.resetTransform", "Select a symbol on the canvas first."),
    ("symbols.swap", "Select a symbol on the canvas first."),
    ("text.animate.fade", "Select some text first."),
    ("text.animate.rotate", "Select some text first."),
    ("text.animate.scale", "Select some text first."),
    ("text.animate.slide", "Select some text first."),
    ("text.animate.typewriter", "Select some text first."),
    ("text.animate.wave", "Select some text first."),
    ("text.pixelBigger", "The text is already as big as it goes."),
    ("text.pixelSmaller", "The text is already as small as it goes."),
    ("text.toShapes", "Select some text first."),
    ("tiles.addTerrain", "Add some tiles first."),
    ("tiles.addValue", "Add some tiles first."),
    ("tiles.autoEdges", "Add some terrain tiles first."),
    ("tiles.clearShapes", "This tile has no collision shapes."),
    ("tiles.coverAsk", "This works on a drawing with a tile layer. Add one in the Layers panel first."),
    ("tiles.coverKeep", "This works on a drawing with a tile layer. Add one in the Layers panel first."),
    ("tiles.coverMine", "This works on a drawing with a tile layer. Add one in the Layers panel first."),
    ("tiles.coverReplace", "This works on a drawing with a tile layer. Add one in the Layers panel first."),
    ("tiles.delete", "Pick a tile in the Tileset panel first."),
    ("tiles.done", "You are not editing a tile."),
    ("tiles.drawBox", "Pick a tile in the Tileset panel first."),
    ("tiles.drawShape", "Pick a tile in the Tileset panel first."),
    ("tiles.duplicate", "Pick a tile in the Tileset panel first."),
    ("tiles.edit", "Pick a tile in the Tileset panel first."),
    ("tiles.export", "Add some tiles first."),
    ("tiles.flipX", "Flipping tiles works on a tile layer. Pick one in the Layers panel, or add one."),
    ("tiles.flipY", "Flipping tiles works on a tile layer. Pick one in the Layers panel, or add one."),
    ("tiles.guessEdges", "Pick a tile that has a terrain first."),
    ("tiles.makeEdgeTiles", "Add a terrain first."),
    ("tiles.nextTile", "Add some tiles first."),
    ("tiles.oneWay", "Give this tile a collision shape first."),
    ("tiles.prevTile", "Add some tiles first."),
    ("tiles.rotate", "Turning tiles works on a tile layer. Pick one in the Layers panel, or add one."),
    ("tiles.showShapes", "Add some tiles first."),
    ("tiles.solid", "Pick a tile in the Tileset panel first."),
    ("timeline.clearInOut", "There is no in or out point to clear."),
    ("timeline.clipBackAndForth", "Pick a clip in the Clips panel first."),
    ("timeline.clipBackAndForthEnd", "Pick a clip in the Clips panel first."),
    ("timeline.clipBackward", "Pick a clip in the Clips panel first."),
    ("timeline.clipDuplicate", "Pick a clip in the Clips panel first."),
    ("timeline.clipForever", "Pick a clip in the Clips panel first."),
    ("timeline.clipForward", "Pick a clip in the Clips panel first."),
    ("timeline.clipOnce", "Pick a clip in the Clips panel first."),
    ("timeline.copyKeys", "Pick some drawings on the timeline first."),
    ("timeline.cutKeys", "Pick some drawings on the timeline first."),
    ("timeline.deleteKeys", "Pick some drawings on the timeline first."),
    ("timeline.duplicateKey", "Click an empty part of the canvas to deselect first."),
    ("timeline.keysEarlier", "Pick some drawings on the timeline first."),
    ("timeline.keysLater", "Pick some drawings on the timeline first."),
    ("timeline.keysSpread", "Pick two or more drawings on the timeline first."),
    ("timeline.keysSqueeze", "Pick two or more drawings on the timeline first."),
    ("timeline.makeOwnDrawing", "Pick a drawing that is shown in more than one place first."),
    ("timeline.nameKey", "Pick a frame with a drawing on it first."),
    ("timeline.offsetReset", "This drawing has not been moved on its own."),
    ("timeline.pasteKeys", "Copy some drawings on the timeline first."),
    ("timeline.pasteKeysAtEnd", "Copy some drawings on the timeline first."),
    ("timeline.pasteKeysInPlace", "Copy some drawings on the timeline first."),
    ("timeline.toggleProperties", "Pick a layer first."),
    ("tools.dither", "Dither works on a pixel layer. Pick one first."),
    ("transform.apply", "Nothing has been changed yet."),
    ("transform.pivotMiddle", "Pick a drawing first."),
    ("transform.putBack", "Nothing has been changed yet."),
    ("trim.drawOff", "Select a shape first."),
    ("trim.drawOn", "Select a shape first."),
    ("trim.whole", "Select a shape first."),
    ("tween.drawPath", "Draw something on this frame first."),
    ("tween.ease.backIn", "Make an in-between on this frame first."),
    ("tween.ease.backOut", "Make an in-between on this frame first."),
    ("tween.ease.bounceOut", "Make an in-between on this frame first."),
    ("tween.ease.easeIn", "Make an in-between on this frame first."),
    ("tween.ease.easeInOut", "Make an in-between on this frame first."),
    ("tween.ease.easeOut", "Make an in-between on this frame first."),
    ("tween.ease.elasticOut", "Make an in-between on this frame first."),
    ("tween.ease.linear", "Make an in-between on this frame first."),
    ("tween.hints", "Pick an in-between on a shape first."),
    ("tween.hints.clear", "This in-between has no hints to clear."),
    ("tween.make", "Draw something on this frame first."),
    ("tween.morph", "Draw something on this frame first."),
    ("tween.pathFromSelection", "Select a line on the canvas first."),
    ("tween.recordAgain", "Record a move first."),
    ("tween.recordMove", "Draw something on a frame first, then pick it."),
    ("tween.recordPlay", "Record a move first."),
    ("tween.remove", "Make an in-between on this frame first."),
    ("view.clearGuides", "There are no guides to clear."),
    ("view.clearLightTable", "The light table is empty."),
    ("view.dockAllWindows", "No panels are floating."),
    ("view.featuresAllOn", "Everything is already turned on."),
    ("view.lightTableDrawing", "Pick a layer first."),
    ("view.menusEverywhere", "Change the menus here first, and have another workspace that does not have the change yet."),
    ("view.menusReset", "Your menus are as they came."),
    ("view.panelsReset", "The panels are as they came."),
    ("view.removePerspective", "This drawing has no perspective grid."),
    ("view.resetTurn", "The canvas is not turned."),
    ("view.showPerspective", "This drawing has no perspective grid."),
    ("view.toolGroupFold", "Set the tool rail style to Two wide in Preferences first."),
    ("view.toolRailFit", "Dock the tool rail to the left or right first."),
    ("view.toolRailNarrower", "Dock the tool rail to the left or right first."),
    ("view.toolRailWider", "Dock the tool rail to the left or right first."),
    ("view.toolRailWidthReset", "The tool rail is already its usual width."),
    ("view.toolsHome", "The tools are already docked."),
    ("view.toolsReset", "The tool rail is as it came."),
    ("view.toolsShowAll", "No tools are hidden."),
];

/// "Fitting them all needs a second artboard. Add one first.", or the symbol to leave first.
fn artboards_first(cx: &ReasonCx, what: &str) -> String {
    if cx.in_symbol { CLOSE_SYMBOL_FIRST.to_string() } else { format!("{what} needs a second artboard. Add one first.") }
}

fn variation_first(cx: &ReasonCx, what: &str) -> String {
    if cx.in_symbol { CLOSE_SYMBOL_FIRST.to_string() } else { format!("{what} works on a variation. Pick one in the Artboards panel first.") }
}

fn outside_symbol(cx: &ReasonCx) -> String {
    if cx.in_symbol { CLOSE_SYMBOL_FIRST.to_string() } else { "Not while artboards share their layers. Make them separate first.".to_string() }
}

/// The sentences that look at the drawing. None when the id isn't one of them.
fn by_state(id: &str, cx: &ReasonCx) -> Option<String> {
    Some(match id {
        "edit.redo" => if cx.points_in_progress { "Finish the shape you are drawing first, then Redo works again.".into() } else { "Nothing to redo yet. Undo something first.".into() },
        "shapes.cut" | "shapes.join" | "shapes.overlap" | "shapes.punch" => if cx.selection < 2 { "Select two or more shapes first.".into() } else { "Pick a vector layer first, because shapes can only be combined there.".into() },
        "artboards.delete" => artboards_first(cx, "Deleting one"),
        "artboards.export" => artboards_first(cx, "Exporting them one by one"),
        "artboards.exportAtlas" => artboards_first(cx, "An atlas"),
        "artboards.fitAll" | "artboards.fitBars" | "artboards.fitFill" => artboards_first(cx, "Fitting them all"),
        "artboards.lineUp" => artboards_first(cx, "Lining them up"),
        "artboards.intoFolder" => artboards_first(cx, "Putting one in a folder beside it"),
        "artboards.next" | "artboards.previous" => artboards_first(cx, "Moving between them"),
        "artboards.pictureCustom" | "artboards.pictureFirst" | "artboards.pictureLargest" => artboards_first(cx, "Choosing the picture"),
        "artboards.playAll" => artboards_first(cx, "Playing them one after another"),
        "timeline.onionBoards" => artboards_first(cx, "Seeing the others as a ghost"),
        "artboards.detachVariation" => variation_first(cx, "Detaching"),
        "artboards.goToOriginal" => variation_first(cx, "Going to the original"),
        "artboards.recolourVariation" => variation_first(cx, "Recolouring"),
        "artboards.resetVariation" => variation_first(cx, "Resetting"),
        "artboards.exportVariations" => if cx.in_symbol { CLOSE_SYMBOL_FIRST.into() } else { "Make a variation of this artboard first.".into() },
        "artboards.sameSpeed" => if cx.in_symbol { CLOSE_SYMBOL_FIRST.into() } else if cx.shared_layers { outside_symbol(cx) } else { "Needs two or more artboards that play at different speeds.".into() },
        "artboards.makeVariation" | "artboards.variation.square" | "artboards.variation.tall" | "artboards.variation.wide" => outside_symbol(cx),
        "camera.add" => if cx.in_symbol { CLOSE_SYMBOL_FIRST.into() } else { "This drawing already has a camera.".into() },
        "symbols.makeFrames" => if cx.in_symbol { CLOSE_SYMBOL_FIRST.into() } else { "Draw something on this layer first.".into() },
        "symbols.makeOne" => if cx.in_symbol { CLOSE_SYMBOL_FIRST.into() } else { "Draw something on this frame first.".into() },
        "layers.addMask" => match &cx.layer {
            Some(l) if l.kind == "camera" => "A camera layer cannot have a mask. Pick another layer first.".into(),
            Some(l) if l.is_mask => "This layer is already a mask.".into(),
            _ => "Pick a layer first.".into(),
        },
        _ => return None,
    })
}

/// Does the table have a sentence for this command?
pub fn has_reason(id: &str) -> bool {
    CONSTANT.binary_search_by(|(k, _)| k.cmp(&id)).is_ok() || by_state(id, &ReasonCx::default()).is_some()
}

/// What a greyed command says it needs right now (`COMMAND_REASONS` and `reasonFor`), or None when nobody wrote that down for it.
/// The still drawing's "Add animation first" is the shell's own check, made before this.
pub fn reason_for(id: &str, cx: &ReasonCx) -> Option<String> {
    if let Some(s) = by_state(id, cx) {
        return Some(s);
    }
    CONSTANT.binary_search_by(|(k, _)| k.cmp(&id)).ok().map(|i| CONSTANT[i].1.to_string())
}

/// Every id the table has a sentence for, in one list (tests).
pub fn table_ids() -> Vec<String> {
    let mut v: Vec<String> = CONSTANT.iter().map(|(k, _)| k.to_string()).collect();
    for id in STATE_IDS {
        v.push(id.to_string());
    }
    v.sort();
    v
}

/// The ids `by_state` answers for.
const STATE_IDS: &[&str] = &[
    "edit.redo", "shapes.cut", "shapes.join", "shapes.overlap", "shapes.punch", "artboards.delete", "artboards.export", "artboards.exportAtlas", "artboards.fitAll", "artboards.fitBars", "artboards.fitFill",
    "artboards.intoFolder", "artboards.lineUp", "artboards.next", "artboards.previous", "artboards.pictureCustom", "artboards.pictureFirst", "artboards.pictureLargest", "artboards.playAll", "timeline.onionBoards",
    "artboards.detachVariation", "artboards.goToOriginal", "artboards.recolourVariation", "artboards.resetVariation", "artboards.exportVariations", "artboards.sameSpeed", "artboards.makeVariation",
    "artboards.variation.square", "artboards.variation.tall", "artboards.variation.wide", "camera.add", "symbols.makeFrames", "symbols.makeOne", "layers.addMask",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn golden() -> serde_json::Value {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../goldens/shell/reasons.json.gz")).unwrap();
        let mut text = String::new();
        flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn the_constant_list_is_sorted() {
        assert!(CONSTANT.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn the_table_has_the_ids_today_has() {
        let g = golden();
        let want: Vec<String> = g["table"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        // New since the app these answers came from.
        let new = ["artboards.intoFolder", "artboards.newFolder", "artboards.outOfFolder", "artboards.ungroupFolder", "artboards.wrapFolder", "layers.exportPicked", "layers.moveTogether", "layers.wrapFolder"];
        let (added, kept): (Vec<String>, Vec<String>) = table_ids().into_iter().partition(|id| new.contains(&id.as_str()));
        assert_eq!(kept, want);
        assert_eq!(added, new);
    }

    /// Every command, in 200 states, says what today's `reasonFor` does (or nothing, where today's says nothing).
    #[test]
    fn every_state_says_what_today_says() {
        let g = golden();
        let commands: Vec<String> = g["commands"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap().to_string()).collect();
        let mut checked = 0;
        for s in g["states"].as_array().unwrap() {
            // A still drawing's "Add animation first" is the shell's own check; the table's own sentences are held in the animated states.
            if !s["animated"].as_bool().unwrap() {
                continue;
            }
            let layer = match s["layer"].as_str().unwrap() {
                "none" => None,
                "mask" => Some(LayerFacts { kind: "vector".into(), is_mask: true }),
                k => Some(LayerFacts { kind: k.into(), is_mask: false }),
            };
            let cx = ReasonCx { in_symbol: s["editing"].as_bool().unwrap(), shared_layers: s["shared"].as_bool().unwrap(), selection: s["selection"].as_u64().unwrap() as usize, layer, points_in_progress: s["points"].as_bool().unwrap() };
            let out = s["out"].as_object().unwrap();
            for id in &commands {
                let want = out.get(id).map(|v| v.as_str().unwrap().to_string());
                assert_eq!(reason_for(id, &cx), want, "{id} in {:?}", s);
                checked += 1;
            }
        }
        assert!(checked > 10_000);
    }
}

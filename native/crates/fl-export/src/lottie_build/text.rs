//! Text in Lottie (`textToLottie` in `src/text/exports.ts`): every letter becomes a small outline with its own motion, the same number
//! on each frame (a letter that is hidden on a frame fades out there).

use fl_doc::jv::s;
use fl_text::sprites::glyph_sprites;
use serde_json::Value;

use super::particles::{fill_gaps, hide_look};
use super::Item;
use crate::lottie::*;

pub(super) fn text_to_lottie(tints: &[Tint], frames: &[&Value]) -> Vec<Vec<Item>> {
    let per: Vec<_> = frames.iter().map(|t| glyph_sprites(t)).collect();
    let most = per.iter().map(|g| g.len()).max().unwrap_or(0);
    let mut items: Vec<Vec<Item>> = Vec::new();
    for g in 0..most {
        let col: Vec<Option<Item>> = per
            .iter()
            .enumerate()
            .map(|(f, gs)| {
                let gl = gs.get(g)?;
                let t = frames[f];
                let (rgb, calpha) = tinted(s(t, "color").unwrap_or("#000000"), tints);
                Some(Item::Look(ShapeLook {
                    paths: gl.paths.iter().map(lottie_path).collect(),
                    fill: Some(LFill { rgb, o: r3(calpha * 100.0), grad: None }),
                    stroke: None,
                    tr: Some(tr_of(&gl.m, gl.alpha)),
                    ..Default::default()
                }))
            })
            .collect();
        if let Some(full) = fill_gaps(&col, &hide_look) {
            items.push(full);
        }
    }
    (0..frames.len()).map(|f| items.iter().map(|c| c[f].clone()).collect()).collect()
}

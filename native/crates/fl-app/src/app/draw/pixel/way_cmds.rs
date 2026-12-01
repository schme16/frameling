//! Frames on boards: put the boards on one stack of layers, or give each its own (`src/pixel/wayCommands.ts`, over the artboards' own
//! `shareLayers` and `unshareLayers`). The way a sprite is built and the moves between ways come with the pixel workspace's later work.

use crate::app::ask::{Kind, Queue, ToastOpts};
use crate::app::boards::Boards;
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::boards::shared::SharedChange;
use fl_doc::jv::{has, list, s};
use serde_json::Value;
use std::rc::Rc;

/// `isPixelDoc`: there is pixel art, and nothing on the layers that is a drawing of shapes.
pub fn is_pixel_doc(doc: &Value) -> bool {
    let mut pixel = 0;
    for l in list(doc, "layers") {
        match s(l, "kind") {
            Some("pixel") => pixel += 1,
            Some("vector") if !has(l, "reference") && !has(l, "rig") => return false,
            _ => {}
        }
    }
    pixel > 0
}

/// `boardCount`: how many boards the file has (a file with none has one).
pub fn board_count(doc: &Value) -> usize {
    list(doc, "artboards").len().max(1)
}

pub fn register(table: &mut CommandTable, boards: &Rc<Boards>, asks: &Queue) {
    for (id, share) in [("pixel.shareLayers", true), ("pixel.unshareLayers", false)] {
        let (b, q, b2) = (boards.clone(), asks.clone(), boards.clone());
        table.register(
            id,
            Handler::new(move || {
                let r = b.with(|ops| if share { ops.share_layers(false) } else { ops.unshare_layers() });
                let (msg, kind) = match r {
                    SharedChange::Ok(m) => (m, Kind::Success),
                    SharedChange::Problem(m) => (m, Kind::Warn),
                };
                q.toast(&msg, ToastOpts { kind: Some(kind), ..Default::default() });
            })
            .enabled(move || {
                let Ok(st) = b2.store.try_borrow() else { return false };
                let d = st.doc();
                let shared = has(d, "sharedLayers");
                if share {
                    is_pixel_doc(d) && board_count(d) > 1 && !shared
                } else {
                    shared && board_count(d) > 1
                }
            }),
        );
    }
}


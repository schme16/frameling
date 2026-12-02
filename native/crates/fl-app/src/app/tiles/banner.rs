//! Floats over the canvas while a tile is open, so it's always clear what you're drawing and how to get back (`src/tiles/TileEditBanner.tsx`).

use crate::app::controls::{self, Skin};
use crate::app::shell::tip::TipExt;
use crate::app::shell::Shell;
use egui::{pos2, Align2, Color32, Stroke};
use fl_doc::store::Store;
use std::cell::RefCell;
use std::rc::Rc;

pub fn show(ctx: &egui::Context, store: &Rc<RefCell<Store>>, canvas: &Option<egui::Rect>, shell: &mut Shell) {
    let Some(rect) = canvas else { return };
    let name = match store.try_borrow() {
        Ok(s) if s.nested_tag().is_some_and(|t| t.starts_with("tile:")) => s.doc().get("name").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
        _ => return,
    };
    let (pal, look) = (shell.palette(), shell.look());
    let mut done = false;
    egui::Area::new(egui::Id::unique("tile edit banner")).order(egui::Order::Foreground).pivot(Align2::CENTER_TOP).fixed_pos(pos2(rect.center().x, rect.top() + 10.0)).show(ctx, |ui| {
        egui::Frame::NONE.fill(pal.panel).stroke(Stroke::new(1.0, pal.line)).corner_radius(crate::app::shell::theme::card_radius()).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let sk = Skin::new(&pal, look);
                ui.label(egui::RichText::new(format!("Drawing the tile {name}. It repeats around itself so you can see the seams.")).color(pal.text));
                let r = controls::button(ui, sk, "tile-banner-done", "Done", false, true);
                r.clone().tip_cmd("tiles.done", "Back to your drawing");
                if r.clicked() {
                    done = true;
                }
            });
        });
    });
    let _ = Color32::WHITE;
    if done {
        shell.request("tiles.done");
    }
}

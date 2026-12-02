//! The Turn into section of Properties (`src/convert/ConvertPanel.tsx`): one button for the kind of layer you are on.

use super::Convert;
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use fl_doc::doc::find_layer;
use fl_doc::jv::list;
use fl_pixel::convert::scope::way_for;
use fl_pixel::convert::Way;
use std::cell::Cell;
use std::rc::Rc;

/// Room round the section's words and button, the same as the panels beside it.
const PAD: f32 = 12.0;

pub struct ConvertPanel {
    convert: Rc<Convert>,
    /// How tall the section was last time it drew, so it asks for just that much room.
    height: Cell<f32>,
}

impl ConvertPanel {
    pub fn new(convert: Rc<Convert>) -> ConvertPanel {
        ConvertPanel { convert, height: Cell::new(150.0) }
    }
}

impl Panel for ConvertPanel {
    fn id(&self) -> &str {
        "convert"
    }
    fn title(&self) -> &str {
        "Turn into"
    }
    fn icon(&self) -> &str {
        "convert"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height.get())
    }
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut PanelCx<'_>) {
        let sk = Skin::new(&cx.pal, cx.look);
        let way = {
            let st = cx.store.borrow();
            let doc = st.doc();
            let layer = find_layer(doc, st.ui().active_layer_id.as_deref()).or_else(|| list(doc, "layers").last());
            way_for(doc, layer)
        };
        let top = ui.cursor().top();
        egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| match way {
            Some(Way::Pixels) => {
                controls::tip(ui, sk, "Turns the shapes you picked, or this whole drawing, into pixels. You can paint them afterwards, but you can no longer reshape them. You see it first, and one undo takes it back.");
                ui.add_space(6.0);
                if controls::button(ui, sk, "convert-open-px", "Turn into pixels (rasterize)", true, true).on_hover_text("Turn these shapes into a grid of pixels (rasterize)").clicked() {
                    self.convert.ask(Way::Pixels);
                }
            }
            Some(Way::Shapes) => {
                controls::tip(ui, sk, "Turns the pixels you selected, or this whole drawing, into flat-colour shapes you can reshape. Flat colours work best: a photo makes a mess. You see it first, and one undo takes it back.");
                ui.add_space(6.0);
                if controls::button(ui, sk, "convert-open-sh", "Turn into shapes (trace)", true, true).on_hover_text("Trace these pixels into shapes (vectorize)").clicked() {
                    self.convert.ask(Way::Shapes);
                }
            }
            None => controls::tip(ui, sk, "Pick a layer of shapes or a pixel layer with something on it."),
        });
        let used = ui.min_rect().bottom() - top;
        if (used - self.height.get()).abs() > 0.5 {
            self.height.set(used);
            ui.ctx().request_repaint();
        }
    }
}

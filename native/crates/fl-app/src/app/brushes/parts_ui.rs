//! The "Parts of this brush" box on the pixel panel (`PixelPartsBox` in `src/brushes/PartsOptions.tsx`): the Tip of a dab brush (Round, Square
//! or a Picture) and the Stick of chalk and charcoal, each saying "as it comes" or "changed" with its own small reset, and one button that puts
//! the whole brush back. What counts as changed is `Library::parts`, held to today's (`goldens/pixelrest/parts.json.gz`). Soft paint has
//! neither, so it shows no box.

use super::Library;
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::PanelCx;
use egui::Ui;
use serde_json::{json, Value};
use std::rc::Rc;

enum Act {
    Tip(&'static str),
    Reset(&'static str),
    Back,
}

/// Draws the box for the pixel brush in hand, or nothing when its kind has no tip or stick.
pub fn show(lib: &Rc<Library>, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, brush: &Value) {
    let spec = lib.current_spec();
    let kind = spec.get("kind").and_then(Value::as_str).unwrap_or("dab");
    let (tip, stick) = (kind == "dab", kind == "dry");
    if !tip && !stick {
        return;
    }
    let parts = lib.parts();
    let was = lib.picked_listed().filter(|p| !p.name.is_empty());
    controls::head(ui, s, "Parts of this brush", None);
    ui.add_space(4.0);
    let mut act: Option<Act> = None;
    if tip {
        let now = brush.get("tip").and_then(Value::as_str).unwrap_or("round");
        let at = match now {
            "square" => 1,
            "picture" => 2,
            _ => 0,
        };
        let status = if was.is_some() { if parts.tip { "Stamp shape: changed" } else { "Stamp shape: as it comes" } } else { "Stamp shape" };
        if let Some(i) = controls::choice(ui, s, "px-part-tip", status, &["Round", "Square", "Picture"], at, true) {
            match i {
                0 => act = Some(Act::Tip("round")),
                1 => act = Some(Act::Tip("square")),
                _ => {
                    // A picture tip comes from a picture: the one you made, or a file.
                    if now != "picture" {
                        cx.shell.request("pixelbrush.tip.picture");
                    }
                }
            }
        }
        if was.is_some() && parts.tip {
            ui.add_space(4.0);
            if controls::button(ui, s, "px-part-tip-reset", "Reset the tip to defaults", false, true).clicked() {
                act = Some(Act::Reset("tip"));
            }
        }
        ui.add_space(6.0);
    }
    if stick {
        let status = if was.is_some() { if parts.stick { "Stick: changed" } else { "Stick: as it comes" } } else { "Stick" };
        controls::head(ui, s, status, None);
        ui.add_space(2.0);
        controls::tip(ui, s, "The stick is the chalk or charcoal you draw with. Pick another in the list above, or put this one back as the brush comes.");
        if was.is_some() && parts.stick {
            ui.add_space(4.0);
            if controls::button(ui, s, "px-part-stick-reset", "Reset the stick to defaults", false, true).clicked() {
                act = Some(Act::Reset("stick"));
            }
        }
        ui.add_space(6.0);
    }
    if was.is_some() && parts.changed {
        let name = was.as_ref().map(|p| p.name.clone()).unwrap_or_default();
        if controls::button(ui, s, "px-part-back", "Reset to defaults", true, true).clicked() {
            act = Some(Act::Back);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, &format!("Put the tip, the stick and the rest back as {name} comes."));
    }
    match act {
        Some(Act::Tip(k)) => lib.set_pixel_tip(k),
        Some(Act::Reset(w)) => {
            lib.reset(w);
        }
        Some(Act::Back) => {
            lib.back_to_how_it_came();
        }
        None => {}
    }
}

impl Library {
    /// Round or Square for the pixel brush's tip.
    pub fn set_pixel_tip(&self, kind: &str) {
        self.tools.borrow_mut().set_brush_fields(&[("tip", json!(kind))]);
    }
}

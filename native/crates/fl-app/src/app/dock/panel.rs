//! What a part of the app plugs into the dock as: a `Panel`. The dock knows every panel today's app registers (the catalogue,
//! 31 of them); each one without a body yet gets a friendly placeholder, and a part that has one swaps it in with one line:
//!
//! ```ignore
//! dock.plug(Box::new(TimelinePanel::new(store.clone())));
//! ```

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use egui::{Align2, Ui, vec2};
use fl_doc::store::Store;

use crate::app::shell::Shell;
use crate::app::shell::theme::{Look, Palette, font};

/// What a panel is handed to draw with: the document, and the shell (colours, icons, commands, the note at the bottom).
pub struct PanelCx<'a> {
    pub store: &'a Rc<RefCell<Store>>,
    pub shell: &'a mut Shell,
    pub pal: Palette,
    pub look: Look,
}

pub trait Panel {
    /// The registry's id for it (`timeline`, `layers`...), which says where it goes in the layouts.
    fn id(&self) -> &str;
    fn title(&self) -> &str;
    /// An icon name (`icons.json`).
    fn icon(&self) -> &str;
    /// Draws the panel's body into `ui`, which is the room it has.
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>);
    /// True for the stand-in a panel without a body has, which a section of Properties shows in a small box.
    fn is_stand_in(&self) -> bool {
        false
    }
    /// How tall a section of Properties makes this panel: what it drew last frame, so a section is as tall as its panel needs.
    /// None gives the standard height.
    fn section_height(&self) -> Option<f32> {
        None
    }
}

/// The stand-in for a panel the native app doesn't have a body for yet.
pub struct Placeholder {
    id: String,
    title: String,
    icon: String,
    blurb: String,
}

impl Placeholder {
    pub fn new(id: &str, title: &str, icon: &str, blurb: &str) -> Placeholder {
        Placeholder { id: id.into(), title: title.into(), icon: icon.into(), blurb: blurb.into() }
    }
}

impl Panel for Placeholder {
    fn is_stand_in(&self) -> bool {
        true
    }
    fn id(&self) -> &str {
        &self.id
    }
    fn title(&self) -> &str {
        &self.title
    }
    fn icon(&self) -> &str {
        &self.icon
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let r = ui.max_rect();
        ui.allocate_rect(r, egui::Sense::hover());
        let p = ui.painter();
        let c = r.center();
        let side = (r.width() - 32.0).max(60.0);
        let icon_at = egui::pos2(c.x, c.y - 34.0);
        let shell = &mut *cx.shell;
        shell.icons_mut().paint_at(ui, &self.icon, icon_at, 28.0, cx.pal.faint);
        let head = crate::app::shell::widgets::layout_fit(p, "Not in the native app yet", font(cx.look, 700, 13.0), cx.pal.text, side, false);
        p.galley(egui::pos2(c.x - head.size().x / 2.0, c.y - 8.0), head, egui::Color32::PLACEHOLDER);
        let mut job = egui::text::LayoutJob::simple(self.blurb.clone(), font(cx.look, 400, 12.0), cx.pal.muted, side);
        job.halign = egui::Align::Center;
        let g = p.layout_job(job);
        // A centred paragraph is laid out about the point it is painted at.
        p.galley(egui::pos2(c.x, c.y + 14.0), g, egui::Color32::PLACEHOLDER);
        let _ = (Align2::CENTER_CENTER, vec2(0.0, 0.0));
    }
}

/// Every panel the dock can show, by id.
#[derive(Default)]
pub struct Panels {
    by_id: HashMap<String, Box<dyn Panel>>,
}

impl Panels {
    /// Plugs a panel in, replacing a placeholder (or an earlier panel) with the same id.
    pub fn plug(&mut self, p: Box<dyn Panel>) {
        self.by_id.insert(p.id().to_string(), p);
    }
    /// Takes a panel away (a section that has no reason to be there now).
    pub fn unplug(&mut self, id: &str) {
        self.by_id.remove(id);
    }
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Box<dyn Panel>> {
        self.by_id.get_mut(id)
    }
    pub fn is_stand_in(&self, id: &str) -> bool {
        self.by_id.get(id).is_none_or(|p| p.is_stand_in())
    }
    pub fn section_height(&self, id: &str) -> Option<f32> {
        self.by_id.get(id).and_then(|p| p.section_height())
    }
    pub fn has(&self, id: &str) -> bool {
        self.by_id.contains_key(id)
    }
    /// Gives a placeholder to every id that has no panel yet.
    pub fn fill_placeholders(&mut self, defs: &[(String, String, String, String)]) {
        for (id, title, icon, blurb) in defs {
            self.by_id.entry(id.clone()).or_insert_with(|| Box::new(Placeholder::new(id, title, icon, blurb)));
        }
    }
}

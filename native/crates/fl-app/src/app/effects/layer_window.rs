//! The Layer window: one layer's name, how see-through it is, how it blends and its effects with their settings, in a window you can leave
//! open beside the drawing (a "layer style" window). It is the Effects panel's own body, pinned to the layer it was opened for, so the two
//! never drift apart.

use super::{EffectsPanel, Panel};
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::PanelCx;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::layout_fit;
use crate::app::shell::Shell;
use crate::app::timeline::edit::Hub;
use egui::{pos2, vec2, Color32, Context, CornerRadius, Id, Stroke};
use fl_doc::jv::s_or_empty;
use fl_doc::store::Store;
use std::cell::RefCell;
use std::rc::Rc;

pub struct LayerWindow {
    hub: Rc<Hub>,
    panel: EffectsPanel,
    /// The layer it is open for.
    layer: Option<String>,
    /// What is typed in the name box, while it has the keys.
    name: String,
    /// Brought to the front the next time it draws (it was asked for again).
    raise: bool,
}

/// What a kind of layer is called in the window's small print.
pub fn kind_words(kind: &str) -> &'static str {
    match kind {
        "pixel" => "Pixel layer",
        "tilemap" => "Tile layer",
        "camera" => "Camera",
        _ => "Vector layer",
    }
}

/// The name to put in the document: trimmed, and only when it is a real change.
pub fn new_name(typed: &str, current: &str) -> Option<String> {
    let t = typed.trim();
    if t.is_empty() || t == current {
        None
    } else {
        Some(t.to_string())
    }
}

impl LayerWindow {
    pub fn new(hub: Rc<Hub>) -> LayerWindow {
        let mut panel = EffectsPanel::new(hub.clone());
        panel.salt = "layer-window";
        LayerWindow { hub, panel, layer: None, name: String::new(), raise: false }
    }

    pub fn is_open(&self) -> bool {
        self.layer.is_some()
    }

    pub fn layer(&self) -> Option<&str> {
        self.layer.as_deref()
    }

    /// Opens it for a layer (or brings it forward when it is already open, and moves it to that layer).
    pub fn open(&mut self, id: &str, store: &Store) {
        let Some(l) = fl_doc::doc::find_layer(store.doc(), Some(id)) else { return };
        if self.layer.as_deref() != Some(id) {
            self.name = s_or_empty(l, "name").to_string();
            self.panel.fixed = Some(id.to_string());
            self.panel.pick = None;
            self.panel.menu = None;
        }
        self.layer = Some(id.to_string());
        self.raise = true;
    }

    pub fn close(&mut self) {
        self.layer = None;
        self.panel.fixed = None;
    }

    /// Draws the window when it is open.
    pub fn show(&mut self, ctx: &Context, store: &Rc<RefCell<Store>>, shell: &mut Shell) {
        let Some(id) = self.layer.clone() else { return };
        let (name, kind) = {
            let st = store.borrow();
            match fl_doc::doc::find_layer(st.doc(), Some(&id)) {
                Some(l) => (s_or_empty(l, "name").to_string(), s_or_empty(l, "kind").to_string()),
                None => {
                    drop(st);
                    self.close();
                    return;
                }
            }
        };
        let (pal, look) = (shell.palette().clone(), shell.look());
        let m = look.metrics();
        let mut open = true;
        let mut rename: Option<String> = None;
        let screen = ctx.content_rect();
        let title = {
            let g = egui::RichText::new("Layer").font(font(look, 800, m.fs)).color(pal.text);
            g
        };
        let frame = egui::Frame::new().fill(pal.panel).stroke(Stroke::new(1.0, pal.line)).corner_radius(CornerRadius::same(m.radius as u8)).inner_margin(egui::Margin::same(0)).shadow(pal.shadow.egui());
        let resp = egui::Window::new(title)
            .id(Id::unique("layer-window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_pos(pos2((screen.right() - 440.0).max(screen.left() + 20.0), screen.top() + 90.0))
            .default_size(vec2(400.0, 700.0))
            .min_width(320.0)
            .frame(frame)
            .show(ctx, |ui| {
                let s = Skin::new(&pal, look);
                egui::Frame::NONE.inner_margin(egui::Margin { left: 12, right: 12, top: 10, bottom: 4 }).show(ui, |ui| {
                    let w = ui.available_width();
                    let box_id = Id::unique(("layer-window-name", &id));
                    let focused = ui.ctx().memory(|mem| mem.has_focus(box_id));
                    if !focused && self.name != name {
                        self.name = name.clone();
                    }
                    let r = controls::text_box(ui, s, box_id, &mut self.name, w, false, false, true);
                    let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                    if r.has_focus() && esc {
                        self.name = name.clone();
                        r.surrender_focus();
                    } else if enter || (r.lost_focus() && !esc) {
                        rename = new_name(&self.name, &name);
                    }
                    ui.add_space(4.0);
                    let g = layout_fit(ui.painter(), kind_words(&kind), font(look, 400, m.fs_small), pal.muted, w, false);
                    let (gr, _) = ui.allocate_exact_size(vec2(w, g.size().y), egui::Sense::hover());
                    ui.painter().galley(gr.min, g, Color32::PLACEHOLDER);
                });
                ui.painter().hline(ui.min_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, pal.line_soft));
                let mut cx = PanelCx { store, shell, pal: pal.clone(), look };
                self.panel.draw(ui, &mut cx);
            });
        if let Some(r) = resp {
            if self.raise {
                ctx.move_to_top(r.response.layer_id);
                self.raise = false;
            }
        }
        if let Some(n) = rename {
            let hub = self.hub.clone();
            let mut st = store.borrow_mut();
            hub.run_say(&mut st, |o| o.rename_layer(&id, &n));
        }
        if !open {
            self.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_changes_only_when_it_is_a_real_one() {
        assert_eq!(new_name("  Sky ", "Layer 1"), Some("Sky".to_string()));
        assert_eq!(new_name("Layer 1", "Layer 1"), None);
        assert_eq!(new_name("   ", "Layer 1"), None);
        assert_eq!(new_name(" Layer 1 ", "Layer 1"), None);
    }

    #[test]
    fn kinds_have_plain_words() {
        assert_eq!(kind_words("pixel"), "Pixel layer");
        assert_eq!(kind_words("vector"), "Vector layer");
        assert_eq!(kind_words("whatever"), "Vector layer");
    }

    fn world() -> (egui::Context, Shell, Rc<RefCell<Store>>, Rc<Hub>) {
        let doc = serde_json::json!({"format": "frameling", "version": 5, "id": "t", "name": "t", "width": 100, "height": 100, "fps": 12, "length": 4, "background": "#ffffff",
            "layers": [{"id": "a", "name": "Sky", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [], "effects": [{"id": "e1", "kind": "glow", "on": true, "values": {}}]}],
            "folders": {}, "drawings": {}, "clips": [], "markers": [], "swatches": []});
        let ctx = egui::Context::default();
        let shell = Shell::with_prefs(&ctx, crate::app::shell::prefs::Prefs::default(), false);
        let hub = Hub::new(fl_doc::choices::Choices::new(fl_doc::owners::Owners::new(), None), crate::app::ask::Queue::new(false));
        (ctx, shell, Rc::new(RefCell::new(Store::new(doc))), hub)
    }

    fn frame(ctx: &Context, shell: &mut Shell, store: &Rc<RefCell<Store>>, w: &mut LayerWindow) {
        let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 800.0))), ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            let c = ui.ctx().clone();
            shell.begin(&c);
            w.show(&c, store, shell);
        });
        let shapes = std::mem::take(&mut out.shapes);
        let _ = ctx.tessellate(shapes, out.pixels_per_point);
        out.textures_delta.clear();
    }

    #[test]
    fn it_opens_for_a_layer_draws_and_ignores_a_layer_that_is_not_there() {
        let (ctx, mut shell, store, hub) = world();
        let mut w = LayerWindow::new(hub);
        w.open("zzz", &store.borrow());
        assert!(!w.is_open());
        w.open("a", &store.borrow());
        assert_eq!(w.layer(), Some("a"));
        for _ in 0..4 {
            frame(&ctx, &mut shell, &store, &mut w);
        }
        assert!(w.is_open());
        assert_eq!(w.name, "Sky");
        w.close();
        assert!(!w.is_open());
    }
}

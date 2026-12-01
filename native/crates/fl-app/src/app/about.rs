//! Help > About Frameling (`src/ui/About.tsx`): which version you have, and Quill saying hello (or the logo, with Show Quill off), a
//! way to meet him in the help, and Lovely to close.

use crate::app::files::quill::Quill;
use crate::app::files::ui;
use crate::app::mascot::lines::line;
use crate::app::mascot::timing::Beat;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{vec2, Context, Id, Key, Modifiers};
use std::cell::Cell;
use std::rc::Rc;

pub struct About {
    pub open: Rc<Cell<bool>>,
    quill: Quill,
    /// Which time it opened, so the wave starts again each time.
    opened: Cell<bool>,
}

impl About {
    pub fn new() -> About {
        About { open: Rc::new(Cell::new(false)), quill: Quill::new(), opened: Cell::new(false) }
    }

    pub fn show(&mut self, ctx: &Context, shell: &mut Shell) {
        if !self.open.get() {
            self.opened.set(false);
            return;
        }
        self.quill.ensure(ctx);
        let (pal, look) = (shell.palette().clone(), shell.look());
        let quill_on = shell.prefs.show_quill;
        ui::raise(ctx, "about");
        if ui::backdrop(ctx, &pal, "about") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.open.set(false);
            return;
        }
        let (mut done, mut meet) = (false, false);
        let beats = vec![Beat::held("wave", 2480.0), Beat::new("idle")];
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        let quill = &self.quill;
        ui::window(ctx, &mut cx, "about", 360.0, true, |ui, cx| {
            let (pal, look) = (cx.pal.clone(), cx.look);
            let inner = 360.0 - 44.0;
            egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 20, bottom: 6 }).show(ui, |ui| {
                ui.set_width(inner);
                ui.vertical_centered(|ui| {
                    if quill_on {
                        let side = quill.drawn(96.0);
                        let (r, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
                        quill.paint(&ui.painter().with_clip_rect(r.expand(2.0)), r.min, &beats, 96.0);
                        ui.ctx().request_repaint();
                    }
                    ui::words(ui, &format!("Frameling {}", env!("CARGO_PKG_VERSION")), 800, 20.0, pal.text, look, inner);
                    ui::gap(ui, 6.0);
                    ui::words(ui, "A friendly tool for drawing and animating, vector and pixel alike. Made with care, and a little bit of glitter.", 400, look.metrics().fs, pal.muted, look, inner);
                    if quill_on {
                        ui::gap(ui, 6.0);
                        ui::words(ui, &line("about.quill", &[]), 400, look.metrics().fs_small, pal.muted, look, inner);
                    }
                    ui::gap(ui, 4.0);
                });
            });
            ui::line(ui, &pal, 360.0);
            egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
                ui.set_width(inner_width());
                ui::right_aligned(ui, inner_width(), 36.0, |ui| {
                    if ui::btn(ui, cx, Id::unique("about-ok"), "Lovely", ui::Kind::Primary, true) {
                        done = true;
                    }
                    ui.add_space(8.0);
                    if ui::btn(ui, cx, Id::unique("about-meet"), "Meet Quill", ui::Kind::Quiet, true) {
                        meet = true;
                    }
                });
            });
        });
        if meet {
            self.open.set(false);
            shell.open_help(Some("meet-quill"), None, None);
        } else if done {
            self.open.set(false);
        }
    }
}

fn inner_width() -> f32 {
    360.0 - 44.0
}

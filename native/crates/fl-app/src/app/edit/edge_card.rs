//! The card for Grow, shrink or feather (`src/select/EdgeDialog.tsx`): pick the way, type how far, press the button. On shapes, grow and shrink
//! make them bigger or smaller all the way round and feather softens their edges. What it was last set to is kept, so the quick commands start
//! from it. (The live look at the edge before the button comes with the pixel selection work.)

use super::cmds::{EdgeWay, EditCmd};
use super::state::{Ask, EditState, MAX_REACH};
use crate::app::draw::clip::ToolCmd;
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{vec2, Context, Id, Key, Modifiers, Ui};
use std::rc::Rc;

pub struct EdgeCard {
    open: Option<Form>,
    cmds: super::commands::Queue,
}

struct Form {
    way: EdgeWay,
    text: String,
    focused: bool,
}

impl EdgeCard {
    pub fn new(cmds: super::commands::Queue) -> EdgeCard {
        EdgeCard { open: None, cmds }
    }

    pub fn show(&mut self, ctx: &Context, shell: &mut Shell, state: &Rc<EditState>) {
        let asks: Vec<Ask> = std::mem::take(&mut *state.asks.borrow_mut());
        for a in asks {
            match a {
                Ask::Edge => self.open = Some(Form { way: EdgeWay::Grow, text: fl_doc::edit_ops::plain_number(state.reach.get()), focused: false }),
                other => state.asks.borrow_mut().push(other),
            }
        }
        let Some(mut fm) = self.open.take() else { return };
        let (pal, look) = (shell.palette().clone(), shell.look());
        ui::raise(ctx, "edge-card");
        let mut go = None::<bool>;
        if ui::backdrop(ctx, &pal, "edge-card") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            go = Some(false);
        }
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        ui::window(ctx, &mut cx, "edge-card", 420.0, true, |ui, cx| body(ui, cx, &mut fm, enter, &mut go));
        match go {
            Some(true) => {
                let px = state.remember_reach(fm.text.trim().parse::<f64>().unwrap_or(state.reach.get()));
                self.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::Edge { way: fm.way, px }));
            }
            Some(false) => {}
            None => self.open = Some(fm),
        }
    }
}

fn body(ui: &mut Ui, cx: &mut Cx, fm: &mut Form, enter: bool, go: &mut Option<bool>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = 420.0 - 44.0;
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Grow, shrink or feather", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 6.0);
        ui::words(ui, "Push the edge out or in, or fade it so it blends in. On shapes, grow and shrink make them bigger or smaller all the way round, and feather softens their edges.", 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 12.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (way, label) in [(EdgeWay::Grow, "Grow"), (EdgeWay::Shrink, "Shrink"), (EdgeWay::Feather, "Feather")] {
                if super::widgets::chip(ui, crate::app::controls::Skin::new(&pal, look), Id::unique(("edge-way", label)), label, fm.way == way, true).clicked() {
                    fm.way = way;
                }
            }
        });
        ui::gap(ui, 12.0);
        ui::words(ui, &format!("How far, in pixels (1 to {MAX_REACH})"), 600, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 4.0);
        let (r, _) = ui.allocate_exact_size(vec2(120.0, m.control_h + 2.0), egui::Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
        let resp = ui::input(&mut child, cx, Id::unique("edge-px"), &mut fm.text, 120.0, "4");
        if !fm.focused {
            resp.request_focus();
            fm.focused = true;
        }
        ui::gap(ui, 8.0);
    });
    ui::line(ui, &pal, 420.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            let label = match fm.way {
                EdgeWay::Grow => "Grow",
                EdgeWay::Shrink => "Shrink",
                EdgeWay::Feather => "Feather",
            };
            if ui::io_btn(ui, cx, Id::unique("edge-go"), label, true, false) || enter {
                *go = Some(true);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("edge-cancel"), "Cancel", false, false) {
                *go = Some(false);
            }
        });
    });
}

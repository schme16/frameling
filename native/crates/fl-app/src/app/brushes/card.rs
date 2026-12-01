//! The card that asks for a brush's name (`startNaming` in `src/brushes/presets.ts`): to save the brush in use, or to rename a saved one, with
//! a group to keep it in (empty: My brushes).

use super::Library;
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{Context, Id, Key, Modifiers};
use fl_doc::brush_library as lib;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Save,
    Rename,
}

#[derive(Default)]
pub struct Card {
    open: Option<Form>,
}

struct Form {
    mode: Mode,
    name: String,
    group: String,
    first: bool,
}

impl Card {
    pub fn start(&mut self, mode: Mode, name: &str, group: &str) {
        self.open = Some(Form { mode, name: name.to_string(), group: group.to_string(), first: true });
    }
}

const WIDTH: f32 = 400.0;

/// Draws the card when one is asked for, and does what it says when it is done.
pub fn show(lib_: &Rc<Library>, ctx: &Context, shell: &mut Shell) {
    let Some(mut fm) = lib_.card.borrow_mut().open.take() else { return };
    let (pal, look) = (shell.palette().clone(), shell.look());
    ui::raise(ctx, "brush-name-card");
    let mut go = None::<bool>;
    if ui::backdrop(ctx, &pal, "brush-name-card") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        go = Some(false);
    }
    let enter = ctx.input(|i| i.key_pressed(Key::Enter));
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    ui::window(ctx, &mut cx, "brush-name-card", WIDTH, true, |ui, cx| {
        let m = cx.look.metrics();
        let inner = WIDTH - 44.0;
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
            ui.set_width(inner);
            ui::words(ui, if fm.mode == Mode::Save { "Save this brush" } else { "Rename the brush" }, 800, 17.0, pal.text, look, inner);
            ui::gap(ui, 10.0);
            ui::words(ui, "Name", 700, m.fs_small, pal.muted, look, inner);
            let r = ui::input(ui, cx, Id::unique("brush-name"), &mut fm.name, inner, "Wobbly pen");
            if fm.first {
                r.request_focus();
                fm.first = false;
            }
            ui::gap(ui, 8.0);
            ui::words(ui, "Group (leave it empty for My brushes)", 700, m.fs_small, pal.muted, look, inner);
            ui::input(ui, cx, Id::unique("brush-group"), &mut fm.group, inner, "My brushes");
            ui::gap(ui, 8.0);
        });
        ui::line(ui, &pal, WIDTH);
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
            ui.set_width(inner);
            ui::right_aligned(ui, inner, 36.0, |ui| {
                let ready = !lib::clean_name(&fm.name).is_empty();
                if ui::btn(ui, cx, Id::unique("brush-name-go"), if fm.mode == Mode::Save { "Save" } else { "Rename" }, ui::Kind::Primary, ready) || (enter && ready) {
                    go = Some(true);
                }
                ui.add_space(8.0);
                if ui::io_btn(ui, cx, Id::unique("brush-name-cancel"), "Cancel", false, false) {
                    go = Some(false);
                }
            });
        });
    });
    match go {
        Some(true) => {
            let group = Some(fm.group.as_str());
            match fm.mode {
                Mode::Save => {
                    lib_.save_as(&fm.name, group);
                }
                Mode::Rename => {
                    lib_.rename_active(&fm.name, group);
                }
            }
        }
        Some(false) => {}
        None => lib_.card.borrow_mut().open = Some(fm),
    }
}

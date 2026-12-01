//! "Add brushes from pasted text" (`addBrushesFromClipboard` in `src/brushes/presets.ts`): a box to paste what a friend sent (or what Copy my
//! brushes as text made), and the brushes in it go into your list. The text is read by `fl_doc::brush_library::parse_brushes_text`, held to
//! today's; the box stands in for reading the clipboard behind your back.

use super::Library;
use crate::app::ask::{Kind, ToastOpts};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::theme::font;
use crate::app::shell::Shell;
use egui::{Context, Id, Key, Modifiers};
use fl_doc::brush_library::{self as lib, Parsed};
use std::rc::Rc;

#[derive(Default)]
pub struct PasteCard {
    open: Option<Form>,
}

struct Form {
    text: String,
    first: bool,
}

impl PasteCard {
    pub fn start(&mut self) {
        self.open = Some(Form { text: String::new(), first: true });
    }
}

const WIDTH: f32 = 480.0;

impl Library {
    /// Adds the brushes in some text (a file's or pasted). Says what happened.
    pub fn add_text(&self, text: &str) -> bool {
        let warn = |m: &str| {
            self.asks.toast(m, ToastOpts { kind: Some(Kind::Warn), ..Default::default() });
            false
        };
        match lib::parse_brushes_text(text) {
            Parsed::Bad(why) => warn(&why),
            Parsed::Ok { presets, skipped } => {
                let (list, added) = {
                    let m = self.mem.borrow();
                    lib::add_shared(&m.mine, &self.starter_names, &presets, || self.new_id())
                };
                if added == 0 {
                    return warn(&format!("You have {} saved brushes already. Delete some to make room.", lib::MAX_PRESETS));
                }
                self.mem.borrow_mut().mine = list;
                self.save();
                let left = if skipped > 0 { format!(" {skipped} could not be read and {} left out.", if skipped == 1 { "was" } else { "were" }) } else { String::new() };
                self.asks.toast(&format!("Added {added} brush{}.{left}", if added == 1 { "" } else { "es" }), ToastOpts { kind: Some(Kind::Success), ..Default::default() });
                true
            }
        }
    }
}

/// Draws the card when it is asked for, and adds what is pasted when you press Add.
pub fn show(lib_: &Rc<Library>, ctx: &Context, shell: &mut Shell) {
    let Some(mut fm) = lib_.paste.borrow_mut().open.take() else { return };
    let (pal, look) = (shell.palette().clone(), shell.look());
    ui::raise(ctx, "brush-paste-card");
    let mut go = None::<bool>;
    if ui::backdrop(ctx, &pal, "brush-paste-card") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        go = Some(false);
    }
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    ui::window(ctx, &mut cx, "brush-paste-card", WIDTH, true, |ui, cx| {
        let m = cx.look.metrics();
        let inner = WIDTH - 44.0;
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
            ui.set_width(inner);
            ui::words(ui, "Add brushes from pasted text", 800, 17.0, pal.text, look, inner);
            ui::gap(ui, 6.0);
            ui::words(ui, "Paste the text a friend sent, or what Copy my brushes as text made. You can add a few brushes or a whole set.", 400, m.fs, pal.muted, look, inner);
            ui::gap(ui, 10.0);
            let te = egui::TextEdit::multiline(&mut fm.text).id(Id::unique("brush-paste-text")).desired_width(inner).desired_rows(8).font(font(look, 400, m.fs_small)).hint_text("Paste here");
            let r = ui.add(te);
            if fm.first {
                r.request_focus();
                fm.first = false;
            }
            ui::gap(ui, 8.0);
        });
        ui::line(ui, &pal, WIDTH);
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
            ui.set_width(inner);
            ui::right_aligned(ui, inner, 36.0, |ui| {
                let ready = !fm.text.trim().is_empty();
                if ui::btn(ui, cx, Id::unique("brush-paste-go"), "Add", ui::Kind::Primary, ready) {
                    go = Some(true);
                }
                ui.add_space(8.0);
                if ui::io_btn(ui, cx, Id::unique("brush-paste-cancel"), "Cancel", false, false) {
                    go = Some(false);
                }
            });
        });
    });
    match go {
        // A text that does not read stays in the box, with the reason in a toast, so a slip is easy to fix.
        Some(true) => {
            if !lib_.add_text(&fm.text) {
                lib_.paste.borrow_mut().open = Some(fm);
            }
        }
        Some(false) => {}
        None => lib_.paste.borrow_mut().open = Some(fm),
    }
}

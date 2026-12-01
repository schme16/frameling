//! The Swap fonts window (`src/text/FontSwapDialog.tsx`): the fonts the drawing's text asks for and where, which are not on this
//! computer, and a swap for each, applied in one undo step.

use super::text_ops::swap_apply;
use crate::app::ask::{Queue, ToastOpts};
use fl_doc::choices::Choices;
use fl_doc::store::Store;
use fl_text::fonts::{font_is_here, replacement_fonts};
use fl_text::swap::{collect_font_uses, places_note, plan_swaps, swap_item_count, FontUse, Scope};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Default)]
pub struct SwapWindow {
    open: bool,
    uses: Vec<FontUse>,
    picked: HashMap<String, String>,
    all: bool,
}

impl SwapWindow {
    /// Opens it, reading the drawing's fonts now. It starts on the missing fonts, or on every font when none is missing.
    pub fn start(&mut self, store: &Store, choices: &Choices) {
        self.uses = collect_font_uses(store.doc(), &font_is_here);
        self.picked.clear();
        let any_missing = self.uses.iter().any(|u| u.missing);
        self.all = !any_missing || choices.current_choice("text.fontSwapScope").as_deref() == Some("all");
        self.open = true;
    }

    pub fn show(&mut self, ctx: &egui::Context, store: &Rc<RefCell<Store>>, choices: &Choices, asks: &Queue) {
        if !self.open {
            return;
        }
        let mut open = true;
        let mut apply = false;
        let mut close = false;
        egui::Window::new("Swap fonts").open(&mut open).collapsible(false).resizable(true).default_width(520.0).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
            if self.uses.is_empty() {
                ui.label("This drawing has no text in it, so there are no fonts to swap.");
                if ui.button("Close").clicked() {
                    close = true;
                }
                return;
            }
            ui.label("The fonts your text uses. Pick a stand-in for any of them; the size, weight and look stay as they are.");
            ui.add_space(6.0);
            let scope = if self.all { Scope::All } else { Scope::Missing };
            ui.horizontal(|ui| {
                if ui.selectable_label(!self.all, "Only fonts missing here").clicked() {
                    self.all = false;
                    choices.set_choice("text.fontSwapScope", Some("missing"));
                }
                if ui.selectable_label(self.all, "Every font").clicked() {
                    self.all = true;
                    choices.set_choice("text.fontSwapScope", Some("all"));
                }
            });
            ui.add_space(6.0);
            let extra: Vec<String> = self.uses.iter().map(|u| u.font.clone()).collect();
            let (shipped, system) = replacement_fonts(&extra);
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for u in &self.uses {
                    if scope == Scope::Missing && !u.missing {
                        continue;
                    }
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.strong(&u.font);
                            if u.missing {
                                ui.colored_label(egui::Color32::from_rgb(200, 90, 60), "not on this computer");
                            }
                            ui.label(format!("{} text{}", u.items, if u.items == 1 { "" } else { "s" }));
                        });
                        if !u.sample.is_empty() {
                            ui.label(egui::RichText::new(&u.sample).italics());
                        }
                        ui.label(egui::RichText::new(places_note(&u.places, 3)).small());
                        let cur = self.picked.get(&u.font).cloned().unwrap_or_default();
                        egui::ComboBox::from_id_salt(("swap", &u.font)).selected_text(if cur.is_empty() { "Keep as it is".to_string() } else { cur.clone() }).show_ui(ui, |ui| {
                            if ui.selectable_label(cur.is_empty(), "Keep as it is").clicked() {
                                self.picked.remove(&u.font);
                            }
                            for f in shipped.iter().chain(system.iter()) {
                                if f.eq_ignore_ascii_case(&u.font) {
                                    continue;
                                }
                                if ui.selectable_label(&cur == f, f).clicked() {
                                    self.picked.insert(u.font.clone(), f.clone());
                                }
                            }
                        });
                    });
                }
            });
            let plan = plan_swaps(&self.uses, &self.picked, scope);
            let n = swap_item_count(&self.uses, &plan);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(n > 0, egui::Button::new(if n == 0 { "Swap".to_string() } else { format!("Swap {n} text{}", if n == 1 { "" } else { "s" }) })).clicked() {
                    apply = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if apply {
            let scope = if self.all { Scope::All } else { Scope::Missing };
            let plan = plan_swaps(&self.uses, &self.picked, scope);
            let changed = swap_apply(&mut store.borrow_mut(), &plan);
            asks.toast(&if changed == 0 { "Nothing changed.".to_string() } else { format!("Swapped the font on {changed} text{}.", if changed == 1 { "" } else { "s" }) }, ToastOpts::default());
            close = true;
        }
        if close || !open {
            self.open = false;
        }
    }
}

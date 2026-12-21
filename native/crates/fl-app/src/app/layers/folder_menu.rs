//! The menu of a folder's row, the same one for layer folders and artboard folders.

use crate::app::controls::Skin;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, layout_fit, themed_scroll, with_alpha};
use egui::{pos2, vec2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};

/// What a folder's menu can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Rename,
    Fold,
    /// A new folder round this one.
    Wrap,
    Nest,
    Out,
    Up,
    Down,
    Export,
    Ungroup,
}

pub struct Open {
    pub id: String,
    pub at: Pos2,
    /// The pass it opened in, so the press that opened it doesn't shut it.
    pub born: u64,
}

impl Open {
    pub fn here(ui: &Ui, id: &str, r: Rect) -> Open {
        Open { id: id.to_string(), at: ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.right_bottom()), born: ui.ctx().cumulative_pass_nr() }
    }
}

/// What the menu needs to know about the folder.
pub struct Facts {
    pub name: String,
    /// What is in it, as words: "3 layers".
    pub holds: String,
    /// The same without the number: "layers" or "artboards".
    pub things: &'static str,
    pub open: bool,
    pub can_nest: bool,
    pub can_out: bool,
    pub can_up: bool,
    pub can_down: bool,
    pub export: bool,
}

/// The rows: what each does, its words, whether it works now and why not.
fn items(f: &Facts) -> Vec<(Pick, String, bool, &'static str)> {
    let mut out = vec![
        (Pick::Rename, "Rename".to_string(), true, ""),
        (Pick::Fold, if f.open { "Fold (hide what is in it here)".into() } else { "Unfold".into() }, true, ""),
        (Pick::Wrap, "Put in a new folder".into(), true, ""),
        (Pick::Nest, "Put in the folder next to it".into(), f.can_nest, "There is no folder next to this one"),
        (Pick::Out, "Take out of its folder".into(), f.can_out, "This folder is not inside another one"),
        (Pick::Up, "Move up".into(), f.can_up, "It is at the top already"),
        (Pick::Down, "Move down".into(), f.can_down, "It is at the bottom already"),
    ];
    if f.export {
        out.push((Pick::Export, format!("Export these {}...", f.things), true, ""));
    }
    out.push((Pick::Ungroup, format!("Take the {} out (remove folder)", f.things), true, ""));
    out
}

/// Shows a folder's menu. Gives back what was picked, and whether the menu is done with.
pub fn show(ui: &Ui, s: Skin, m: &Open, f: &Facts) -> (Option<Pick>, bool) {
    let rows = items(f);
    let words: Vec<(&str, bool, &str)> = rows.iter().map(|r| (r.1.as_str(), r.2, r.3)).collect();
    let (picked, done) = row_menu(ui, s, "folder-menu", m, &format!("{} (folder, {})", f.name, f.holds), &words);
    (picked.map(|i| rows[i].0), done)
}

/// A row's right-click menu: its heading, and each item's words, whether it works now, and why not when it doesn't. It stays inside the
/// window, scrolling when it is taller. Gives back the item picked, and whether the menu is done with.
pub fn row_menu(ui: &Ui, s: Skin, key: &str, m: &Open, title: &str, rows: &[(&str, bool, &str)]) -> (Option<usize>, bool) {
    use crate::app::shell::{pointer::PointerExt, tip::TipExt};
    crate::app::shell::mark_row_menu(ui.ctx());
    let (w, row_h) = (260.0, 28.0);
    let h = 30.0 + rows.len() as f32 * row_h + 8.0;
    let spot = crate::app::shell::place::place_at(m.at, vec2(w, h), ui.ctx().content_rect(), crate::app::shell::place::EDGE).rect;
    let mut picked = None;
    let area = egui::Area::new(Id::unique(("row-menu", key))).order(egui::Order::Foreground).fixed_pos(spot.min).show(ui.ctx(), |ui| {
        let (r, _) = ui.allocate_exact_size(spot.size(), Sense::hover());
        let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
        ui.painter().rect_filled(r.translate(vec2(0.0, 3.0)), rad, Color32::from_black_alpha(50));
        ui.painter().rect_filled(r, rad, s.pal.raised);
        ui.painter().rect_stroke(r, rad, Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
        let g = layout_fit(ui.painter(), title, font(s.look, 800, s.look.metrics().fs), s.pal.text, w - 24.0, false);
        ui.painter().galley(pos2(r.left() + 12.0, r.top() + 10.0), g, Color32::PLACEHOLDER);
        let inner = Rect::from_min_max(pos2(r.left(), r.top() + 30.0), pos2(r.right(), r.bottom() - 4.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(inner.intersect(ui.clip_rect()));
        themed_scroll(&mut child, s.pal, ("row-menu-scroll", key), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for (k, (word, on, why)) in rows.iter().enumerate() {
                let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                let resp = ui.interact(slot, Id::unique(("row-menu-item", key, k)), if *on { Sense::click() } else { Sense::hover() });
                if resp.hovered() && *on {
                    ui.painter().rect_filled(slot.shrink2(vec2(4.0, 0.0)), rad, s.pal.hover_bg);
                }
                let g = layout(ui.painter(), word, font(s.look, 400, s.look.metrics().fs), with_alpha(s.pal.text, if *on { 1.0 } else { 0.4 }));
                ui.painter().galley(pos2(slot.left() + 12.0, slot.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                let resp = crate::app::timeline::a11y::button(if *on { resp.hand() } else { resp.tip(*why) }, word.to_string());
                if resp.clicked() {
                    picked = Some(k);
                }
            }
        });
    });
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let away = ui.ctx().cumulative_pass_nr() != m.born && ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p));
    (picked, esc || away || picked.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cant_be_done_stays_in_the_menu_and_says_why() {
        let f = Facts { name: "Hero".into(), holds: "2 artboards".into(), things: "artboards", open: true, can_nest: false, can_out: false, can_up: true, can_down: false, export: true };
        let rows = items(&f);
        assert!(rows.iter().all(|r| r.2 || !r.3.is_empty()));
        assert!(rows.iter().any(|r| r.1 == "Export these artboards..."));
        assert!(!items(&Facts { export: false, ..f }).iter().any(|r| r.0 == Pick::Export));
    }
}

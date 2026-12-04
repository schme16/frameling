//! The workspace switcher at the right end of the top bar (`WorkspaceSwitcher.tsx`, `switcherModel.ts`): which workspace you are in, and a
//! press to change it. Small tabs (or one chip with the name, by choice or on a narrow window), with a list for the rest and for saving
//! or managing them. Preferences > General > Workspace switcher says which look it has, or hides it.

use egui::{pos2, vec2, CornerRadius, Rect, Sense, Ui};

use super::icons::Icons;
use super::theme::{font, Look, Palette};
use super::widgets::layout;
use crate::app::prefs::fields::SwitcherLook;

/// How many tabs fit before the rest go behind the list: the three that come with the app and two of your own.
pub const MAX_TABS: usize = 5;
/// Narrower than this the tabs make way for the chip, so the menus and the name still fit.
pub const NARROW: f32 = 1400.0;

/// One workspace to show.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub name: String,
}

/// The tabs (positions in the list) and what waits in the list (`switcherSlots`). The first `max` get tabs; if the one in use is further
/// down it takes the last tab, so you can always see where you are, and the one it pushed out goes into the list.
pub fn slots(ids: &[&str], current: &str, max: usize) -> (Vec<usize>, Vec<usize>) {
    if ids.len() <= max {
        return ((0..ids.len()).collect(), Vec::new());
    }
    let at = ids.iter().position(|i| *i == current);
    if at.is_none_or(|a| a < max) {
        return ((0..max).collect(), (max..ids.len()).collect());
    }
    let at = at.unwrap_or(0);
    let mut tabs: Vec<usize> = (0..max - 1).collect();
    tabs.push(at);
    let more = (0..ids.len()).filter(|i| !tabs.contains(i)).collect();
    (tabs, more)
}

/// The name on the chip: the workspace in use, or a plain word when it was deleted from under it (`chipName`).
pub fn chip_name<'a>(items: &'a [Item], current: &str) -> &'a str {
    items.iter().find(|w| w.id == current).map(|w| w.name.as_str()).unwrap_or("Workspace")
}

/// Whether it is drawn as the chip: by choice, or because the window is narrow.
pub fn as_chip(look: SwitcherLook, window_w: f32) -> bool {
    look == SwitcherLook::Chip || window_w < NARROW
}

/// What the person did on it.
#[derive(Debug, PartialEq)]
pub enum Pick {
    /// A tab was pressed: use this workspace.
    Use(String),
    /// The chip or the arrow was pressed: open the list under this rectangle.
    List(Rect),
}

const TAB_PAD: f32 = 10.0;
const H: f32 = 28.0;

fn text_w(ui: &Ui, text: &str, look: Look, pal: &Palette, size: f32) -> f32 {
    layout(ui.painter(), text, font(look, 600, size), pal.text).size().x
}

/// How wide it is, so the menus on the bar leave room for it.
pub fn width(ui: &Ui, items: &[Item], current: &str, sw: SwitcherLook, window_w: f32, look: Look, pal: &Palette) -> f32 {
    if sw == SwitcherLook::Off || items.is_empty() {
        return 0.0;
    }
    let m = look.metrics();
    if as_chip(sw, window_w) {
        return 14.0 + 6.0 + text_w(ui, chip_name(items, current), look, pal, m.fs_small) + 6.0 + 12.0 + 14.0;
    }
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    let (tabs, _) = slots(&ids, current, MAX_TABS);
    4.0 + tabs.iter().map(|i| text_w(ui, &items[*i].name, look, pal, m.fs_small) + 2.0 * TAB_PAD + 2.0).sum::<f32>() + 26.0 + 4.0
}

/// Draws it into the room at the right end of the bar (a row laid out right to left) and says what was pressed.
#[allow(clippy::too_many_arguments)]
pub fn draw(ui: &mut Ui, items: &[Item], current: &str, sw: SwitcherLook, window_w: f32, look: Look, pal: &Palette, icons: &mut Icons, open: bool) -> Option<Pick> {
    if sw == SwitcherLook::Off || items.is_empty() {
        return None;
    }
    let m = look.metrics();
    let w = width(ui, items, current, sw, window_w, look, pal);
    let (area, _) = ui.allocate_exact_size(vec2(w, H), Sense::hover());
    let radius = CornerRadius::same(m.radius_small.round() as u8);
    let mut out = None;
    if as_chip(sw, window_w) {
        let resp = ui.interact(area, egui::Id::unique("ws-chip"), Sense::click());
        crate::app::shell::pointer::hand(&resp);
        let bg = if open || resp.hovered() { pal.hover_bg } else { pal.panel_2 };
        ui.painter().rect_filled(area, radius, bg);
        icons.paint_at(ui, "workspace", pos2(area.left() + 14.0, area.center().y), 14.0, pal.text);
        let g = layout(ui.painter(), chip_name(items, current), font(look, 600, m.fs_small), pal.text);
        ui.painter().galley(pos2(area.left() + 14.0 + 10.0, area.center().y - g.size().y / 2.0), g, egui::Color32::PLACEHOLDER);
        icons.paint_at(ui, "chevron-down", pos2(area.right() - 12.0, area.center().y), 12.0, pal.text);
        if resp.clicked() {
            out = Some(Pick::List(area));
        }
        return out;
    }
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    let (tabs, _) = slots(&ids, current, MAX_TABS);
    ui.painter().rect_filled(area, radius, pal.panel_2);
    let mut x = area.left() + 4.0;
    for i in tabs {
        let w = items[i].name.as_str();
        let tw = text_w(ui, w, look, pal, m.fs_small) + 2.0 * TAB_PAD;
        let r = Rect::from_min_size(pos2(x, area.top() + 2.0), vec2(tw, H - 4.0));
        let on = items[i].id == current;
        let resp = ui.interact(r, egui::Id::unique(("ws-tab", &items[i].id)), Sense::click());
        crate::app::shell::pointer::hand(&resp);
        if on {
            ui.painter().rect_filled(r, radius, pal.chosen_bg);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, radius, pal.hover_bg);
        }
        let g = layout(ui.painter(), w, font(look, 600, m.fs_small), if on { pal.chosen_fg } else { pal.muted });
        ui.painter().galley(pos2(r.left() + TAB_PAD, r.center().y - g.size().y / 2.0), g, egui::Color32::PLACEHOLDER);
        if resp.clicked() && !on {
            out = Some(Pick::Use(items[i].id.clone()));
        }
        x += tw + 2.0;
    }
    let r = Rect::from_min_size(pos2(x, area.top() + 2.0), vec2(26.0, H - 4.0));
    let resp = ui.interact(r, egui::Id::unique("ws-more"), Sense::click());
    crate::app::shell::pointer::hand(&resp);
    if open || resp.hovered() {
        ui.painter().rect_filled(r, radius, pal.hover_bg);
    }
    icons.paint_at(ui, "chevron-down", r.center(), 13.0, pal.text);
    if resp.clicked() {
        out = Some(Pick::List(area));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_to_five_workspaces_all_get_a_tab() {
        let ids = ["draw", "animate", "pixel", "a", "b"];
        assert_eq!(slots(&ids, "draw", MAX_TABS), ((0..5).collect(), vec![]));
        assert_eq!(slots(&ids[..3], "pixel", MAX_TABS), ((0..3).collect(), vec![]));
    }

    #[test]
    fn more_than_five_keep_the_first_five_in_tabs_and_the_rest_in_the_list() {
        let ids = ["draw", "animate", "pixel", "a", "b", "c", "d"];
        assert_eq!(slots(&ids, "animate", MAX_TABS), (vec![0, 1, 2, 3, 4], vec![5, 6]));
    }

    #[test]
    fn the_one_in_use_always_has_a_tab_so_you_can_see_where_you_are() {
        let ids = ["draw", "animate", "pixel", "a", "b", "c", "d"];
        let (tabs, more) = slots(&ids, "d", MAX_TABS);
        assert_eq!(tabs, vec![0, 1, 2, 3, 6]);
        assert_eq!(more, vec![4, 5]);
        // A workspace that is gone from the list leaves the first five.
        assert_eq!(slots(&ids, "gone", MAX_TABS).0, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn the_chip_names_the_workspace_or_says_workspace() {
        let items = vec![Item { id: "draw".into(), name: "Draw".into() }, Item { id: "w1".into(), name: "My corner".into() }];
        assert_eq!(chip_name(&items, "w1"), "My corner");
        assert_eq!(chip_name(&items, "deleted"), "Workspace");
    }

    #[test]
    fn a_narrow_window_or_the_choice_makes_it_a_chip() {
        assert!(!as_chip(SwitcherLook::Tabs, 1400.0));
        assert!(as_chip(SwitcherLook::Tabs, 1399.0));
        assert!(as_chip(SwitcherLook::Chip, 2000.0));
    }
}

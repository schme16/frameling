//! The selection's right-click menu on the canvas: the clipboard, then align and space out, flip and arrange, each from the commands
//! that already do them, so their keys, words and greyed reasons come along.

use crate::app::shell::menu_ui::{self, Node};
use crate::app::shell::Shell;
use egui::{vec2, Context, Pos2, Rect};

/// The rows, as command ids ("-" a line). Submenus are (their words, their ids).
pub const TOP: &[&str] = &["edit.cut", "edit.copy", "edit.paste", "edit.duplicate", "edit.delete"];
pub const SUBS: &[(&str, &[&str])] = &[
    ("Align and space out", &["select.alignLeft", "select.alignCentre", "select.alignRight", "-", "select.alignTop", "select.alignMiddle", "select.alignBottom", "-", "select.spreadAcross", "select.spreadDown", "-", "select.alignToPage"]),
    ("Flip", &["select.flipH", "select.flipV"]),
    ("Arrange", &["arrange.front", "arrange.forward", "arrange.backward", "arrange.back", "-", "arrange.group", "arrange.ungroup"]),
];
pub const END: &[&str] = &["select.none"];

/// Every command id the menu names.
#[cfg(test)]
pub fn ids() -> Vec<&'static str> {
    TOP.iter().chain(SUBS.iter().flat_map(|(_, s)| s.iter())).chain(END.iter()).copied().filter(|i| *i != "-").collect()
}

/// The menu while it is open: where it opened, and its own keys and hover.
pub struct SelMenu {
    pub at: Pos2,
    pub st: menu_ui::State,
}

impl SelMenu {
    pub fn open(at: Pos2) -> SelMenu {
        SelMenu { at, st: menu_ui::State { open: Some(0), ..Default::default() } }
    }

    fn rows(shell: &Shell) -> Vec<Node> {
        let mut rows = shell.command_rows(TOP);
        rows.push(Node::Separator);
        for (label, ids) in SUBS {
            let sub = shell.command_rows(ids);
            if !sub.is_empty() {
                rows.push(Node::Submenu { label: label.to_string(), rows: sub });
            }
        }
        rows.push(Node::Separator);
        rows.extend(shell.command_rows(END));
        rows
    }

    /// Draws the menu. False once it has closed (a pick, a click away or Esc); a pick runs its command.
    pub fn show(&mut self, ctx: &Context, shell: &mut Shell) -> bool {
        let rows = SelMenu::rows(shell);
        let anchor = Rect::from_min_size(self.at, vec2(1.0, 1.0));
        let (pal, look) = (shell.palette().clone(), shell.look());
        let res = menu_ui::dropdown(ctx, &mut self.st, anchor, &rows, &pal, look, shell.icons_mut(), &[anchor]);
        if let Some(id) = res.run {
            shell.request(&id);
            return false;
        }
        if let Some(why) = res.explain {
            shell.say(why);
        }
        self.st.open.is_some()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_command_the_menu_names_is_a_real_one() {
        let reg = crate::app::shell::data::load_registry();
        for id in super::ids() {
            assert!(reg.get_command(id).is_some(), "{id} is not a command");
        }
    }
}

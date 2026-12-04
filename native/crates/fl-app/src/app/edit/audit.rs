//! Which of the Edit menu's commands, and of the commands that work from anywhere (even while typing), the native app does yet. The
//! app prints this with `FRAMELING_AUDIT_EDIT=1`, so a command that a key, the menu and the palette all show but nothing answers is
//! found by looking, not by pressing it.

use fl_doc::registry::Command;
use std::rc::Rc;

use crate::app::shell::menus::MenuItem;
use crate::app::shell::Shell;

fn walk(items: &[MenuItem], path: &str, out: &mut Vec<(String, Rc<Command>)>) {
    for it in items {
        match it {
            MenuItem::Command(c) => out.push((path.to_string(), c.clone())),
            MenuItem::Submenu { label, items } => walk(items, &format!("{path} > {label}"), out),
            _ => {}
        }
    }
}

/// One line for each command in the Edit menu (submenus too) and each global command: where it is, its keys, and whether it has a handler.
pub fn report(shell: &Shell) -> Vec<String> {
    let mut rows: Vec<(String, Rc<Command>)> = Vec::new();
    for (menu, items) in shell.resolve_menus() {
        if menu.title() == "Edit" {
            walk(&items, "Edit", &mut rows);
        }
    }
    for c in shell.registry.all_commands() {
        if c.global == Some(true) && !rows.iter().any(|(_, r)| r.id == c.id) {
            rows.push(("Global".to_string(), c));
        }
    }
    rows.into_iter()
        .map(|(path, c)| {
            let keys = shell.caps(&c).join("+");
            format!("{} | {} | {} | {} | {}", if shell.commands.has(&c.id) { "HANDLER" } else { "NONE   " }, c.id, shell.label_of(&c), path, keys)
        })
        .collect()
}

/// Every command the registry lists that nothing in the native app answers yet, one line each: its id, its label and its category.
/// Printed with `FRAMELING_AUDIT_ALL=1`.
pub fn missing(shell: &Shell) -> Vec<String> {
    let mut rows: Vec<String> = shell.registry.all_commands().into_iter().filter(|c| !shell.commands.has(&c.id)).map(|c| format!("{} | {} | {}", c.id, shell.label_of(&c), c.category)).collect();
    rows.sort();
    rows
}

//! A workspace as a file or as text, to share (`src/ui/workspaceFile.ts`, `workspaceText` and `importWorkspace` in `dock.ts`): plain JSON
//! with a format tag, so a file that isn't one is turned away with a sentence, and nothing in it is trusted: it goes through the same
//! tidying as a saved layout.

use super::model::{clean_name_str, sanitize_workspace, Workspace, MAX_SAVED};
use super::state::DockModel;
use serde_json::{json, Value};

pub const WORKSPACE_FORMAT: &str = "frameling-workspace";
pub const WORKSPACE_VERSION: f64 = 1.0;
pub const WORKSPACE_EXT: &str = ".frameling-workspace.json";
/// Bigger than this isn't a workspace.
pub const MAX_WORKSPACE_BYTES: usize = 256 * 1024;

/// The text to save or copy for a workspace (`workspaceToText`).
pub fn workspace_to_text(w: &Workspace) -> String {
    let mut m = serde_json::Map::new();
    m.insert("format".into(), WORKSPACE_FORMAT.into());
    m.insert("version".into(), json!(1));
    if let Value::Object(o) = w.to_json() {
        for (k, v) in o {
            if k != "id" && k != "builtin" {
                m.insert(k, v);
            }
        }
    }
    serde_json::to_string_pretty(&Value::Object(m)).unwrap_or_default()
}

/// A file name for a workspace: its name, made safe for any system (`workspaceFileName`).
pub fn workspace_file_name(name: &str) -> String {
    let cleaned = clean_name_str(name, 40);
    let kept: String = cleaned.chars().filter(|c| c.is_alphanumeric() || *c == '_' || *c == ' ' || *c == '-').collect();
    let base = kept.trim().split_whitespace().collect::<Vec<_>>().join("-").to_lowercase();
    format!("{}{WORKSPACE_EXT}", if base.is_empty() { "workspace" } else { &base })
}

/// A name that isn't taken (compared without caring about capitals): "Mine", then "Mine 2", "Mine 3" (`uniqueWorkspaceName`).
pub fn unique_workspace_name(name: &str, taken: &[String]) -> String {
    let max = 40;
    let lower: Vec<String> = taken.iter().map(|t| t.to_lowercase()).collect();
    let cleaned = clean_name_str(name, max);
    let base = if cleaned.is_empty() { "My workspace".to_string() } else { cleaned };
    if !lower.contains(&base.to_lowercase()) {
        return base;
    }
    for n in 2..1000 {
        let suffix = format!(" {n}");
        let keep: String = base.chars().take(max - suffix.len()).collect();
        let cand = format!("{keep}{suffix}");
        if !lower.contains(&cand.to_lowercase()) {
            return cand;
        }
    }
    base
}

/// Reads a workspace out of text (a file's or what was pasted). The result has the id the caller gives it (`parseWorkspaceText`).
pub fn parse_workspace_text(text: &str, id: &str, ids: &mut super::model::IdGen) -> Result<Workspace, String> {
    if text.len() > MAX_WORKSPACE_BYTES {
        return Err("That is too big to be a workspace.".into());
    }
    let Ok(raw) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
        return Err("That is not a workspace. It should be a file or text copied from Frameling.".into());
    };
    if raw.get("format").and_then(Value::as_str) != Some(WORKSPACE_FORMAT) {
        return Err("That is not a Frameling workspace.".into());
    }
    if raw.get("version").and_then(Value::as_f64).is_some_and(|v| v > WORKSPACE_VERSION) {
        return Err("That workspace is from a newer Frameling. Update Frameling to use it.".into());
    }
    if !raw.get("layout").is_some_and(Value::is_object) {
        return Err("That workspace has no layout in it.".into());
    }
    let mut r = raw.clone();
    r["id"] = Value::String(id.to_string());
    sanitize_workspace(&r, ids).ok_or_else(|| "That workspace has no name.".to_string())
}

impl DockModel {
    /// A workspace as text to save to a file or copy: any workspace in the list, or the layout as it is now when no id is given
    /// (`workspaceText`). None when that workspace is gone.
    pub fn workspace_text(&mut self, id: Option<&str>) -> Option<String> {
        match id {
            Some(id) => {
                let w = self.list_workspaces().into_iter().find(|w| w.id == id)?;
                Some(workspace_to_text(&w))
            }
            None => {
                let name = self.current_workspace().map(|w| w.name).unwrap_or_else(|| "My workspace".into());
                let w = self.snapshot(name, None);
                Some(workspace_to_text(&w))
            }
        }
    }

    /// Adds a workspace from a file's text or pasted text to your own. It keeps the current layout until you switch to it
    /// (`importWorkspace`).
    pub fn import_workspace(&mut self, text: &str) -> Result<Workspace, String> {
        let id = self.ids.workspace();
        let parsed = parse_workspace_text(text, &id, &mut self.ids)?;
        if self.state.user.len() >= MAX_SAVED {
            return Err(format!("You already have {MAX_SAVED} workspaces of your own. Delete one to make room."));
        }
        let taken: Vec<String> = self.list_workspaces().into_iter().map(|w| w.name).collect();
        let mut ws = parsed;
        ws.id = id;
        ws.name = unique_workspace_name(&ws.name, &taken);
        ws.builtin = false;
        let mut next = self.state.clone();
        next.user.push(ws.clone());
        self.commit(next);
        Ok(ws)
    }

    /// The next (or previous) workspace in the list, wrapping round (`stepWorkspace`'s choice).
    pub fn apply_workspace_by_id(&mut self, id: &str) -> bool {
        self.apply_workspace(id)
    }
}

use crate::app::shell::menu_edits::{clean_brought, own_after, sanitize_menu_edits, sanitize_menu_map, with_menu_entry, MenuEdits};
use serde_json::Map;

impl DockModel {
    /// The menu changes in force for one workspace: the person's own, else the ones it brings, else none (`menuEditsIn`).
    fn menu_edits_of(&self, w: &Workspace) -> MenuEdits {
        let own = self.state.menus.as_ref().and_then(|m| m.get(&w.id)).filter(|v| v.is_object()).map(sanitize_menu_edits);
        own.or_else(|| w.menus.as_ref().and_then(clean_brought)).unwrap_or_default()
    }

    /// Can the menus of this workspace be copied to the others: it has changes, and some workspace doesn't have them yet?
    pub fn menus_can_be_shared(&self) -> bool {
        let now = self.menu_edits();
        !now.is_unchanged() && self.list_workspaces().iter().any(|w| self.menu_edits_of(w) != now)
    }

    /// Every workspace, the ones that come with the app and your own, gets the menu changes of the one you are in (`shareMenusWithAll`).
    pub fn share_menus_with_all(&mut self) {
        let now = self.menu_edits();
        let mut map = self.state.menus.as_ref().map(|m| sanitize_menu_map(&Value::Object(m.clone())));
        for w in self.list_workspaces() {
            let brought = w.menus.as_ref().and_then(clean_brought);
            map = with_menu_entry(map.as_ref(), &w.id, own_after(&now, brought.as_ref()));
        }
        let mut next = self.state.clone();
        next.menus = map.map(|m| m.0.iter().map(|(k, e)| (k.clone(), e.to_json())).collect());
        self.commit(next);
    }

    /// The menu changes of every workspace, to put back with `restore_menu_map` (`menuMapOf`).
    pub fn menu_map(&self) -> Option<Map<String, Value>> {
        self.state.menus.clone()
    }

    pub fn restore_menu_map(&mut self, menus: Option<Map<String, Value>>) {
        let mut next = self.state.clone();
        next.menus = menus;
        self.commit(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workspace_file_is_named_after_it() {
        assert_eq!(workspace_file_name("My Cosy Room!"), "my-cosy-room.frameling-workspace.json");
        assert_eq!(workspace_file_name("  "), "workspace.frameling-workspace.json");
    }

    #[test]
    fn a_name_that_is_taken_gets_a_number() {
        let taken = vec!["Mine".to_string(), "mine 2".to_string()];
        assert_eq!(unique_workspace_name("mine", &taken), "mine 3");
        assert_eq!(unique_workspace_name("Other", &taken), "Other");
        assert_eq!(unique_workspace_name("", &taken), "My workspace");
    }

    #[test]
    fn text_that_is_not_a_workspace_is_turned_away_in_plain_words() {
        let mut ids = super::super::model::IdGen::default();
        assert_eq!(parse_workspace_text("not json", "u-1", &mut ids).unwrap_err(), "That is not a workspace. It should be a file or text copied from Frameling.");
        assert_eq!(parse_workspace_text("{\"format\": \"other\"}", "u-1", &mut ids).unwrap_err(), "That is not a Frameling workspace.");
        assert_eq!(parse_workspace_text("{\"format\": \"frameling-workspace\", \"version\": 9, \"layout\": {}}", "u-1", &mut ids).unwrap_err(), "That workspace is from a newer Frameling. Update Frameling to use it.");
        assert_eq!(parse_workspace_text("{\"format\": \"frameling-workspace\", \"name\": \"x\"}", "u-1", &mut ids).unwrap_err(), "That workspace has no layout in it.");
    }
}

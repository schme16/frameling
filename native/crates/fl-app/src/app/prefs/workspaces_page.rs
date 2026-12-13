//! Preferences > Workspaces (`src/ui/WorkspacesPage.tsx`): switch between the workspaces that come with Frameling and your own, save the
//! layout you have, rename, reorder and delete yours, share them as files or text, and put the panels back. The page draws what the app
//! gives it (`WsLink::list`) and leaves what was done in `acts`; the app does them on the dock (`frame`), so the page never touches the dock.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Mutex;

use super::page::PageCx;
use super::widgets::{Btn, Change, Control, Opt};
use crate::app::ask::{Action, Kind, ToastOpts};
use crate::app::dock::model::{Workspace, MAX_SAVED};
use crate::app::dock::share::{workspace_file_name, MAX_WORKSPACE_BYTES};
use crate::app::dock::state::DockModel;

/// One workspace as the page shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct WsRow {
    pub id: String,
    pub name: String,
    pub about: String,
    pub builtin: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WsAct {
    Use(String),
    Move(String, i64),
    Rename(String, String),
    /// Keep the layout you have now under this workspace's name.
    Update(String),
    Delete(String),
    Save(String),
    /// A file (a workspace's id, or `None` for the layout as it is now).
    File(Option<String>),
    Text(Option<String>),
    AddFile,
    AddText(String),
    ResetLayout,
    DockBack,
    /// How floating windows look: "titled" or "compact".
    Chrome(String),
}

#[derive(Default)]
pub struct WsLink {
    pub list: Vec<WsRow>,
    pub current: String,
    pub floats: usize,
    /// How floating windows look now ("titled" or "compact").
    pub chrome: String,
    /// The words typed to name the layout, the one being renamed with its draft, the one asked "Really delete?", and the pasted text.
    pub name: String,
    pub renaming: Option<(String, String)>,
    pub confirm: Option<String>,
    pub pasted: String,
    pub acts: Vec<WsAct>,
}

impl WsLink {
    pub fn mine(&self) -> Vec<&WsRow> {
        self.list.iter().filter(|w| !w.builtin).collect()
    }
    pub fn full(&self) -> bool {
        self.mine().len() >= MAX_SAVED
    }
    /// The name typed is one of yours already: saving replaces it.
    pub fn same_name(&self) -> bool {
        let n = self.name.trim().to_lowercase();
        !n.is_empty() && self.mine().iter().any(|w| w.name.to_lowercase() == n)
    }
}

/// Fills the page's list from the dock (each frame the window is open).
pub fn sync(link: &mut WsLink, model: &DockModel) {
    let to_row = |w: &Workspace| WsRow { id: w.id.clone(), name: w.name.clone(), about: w.about.clone().unwrap_or_default(), builtin: w.builtin };
    link.list = model.list_workspaces().iter().map(to_row).collect();
    link.current = model.state.workspace_id.clone();
    link.floats = model.layout().floats.len();
}

fn buttons(list: &[(&str, bool)]) -> Control {
    Control::Buttons(list.iter().map(|(l, on)| Btn { enabled: *on, ..Btn::new(l).small() }).collect())
}

fn workspace_rows(pc: &mut PageCx, link: &mut WsLink, own: bool) {
    let rows: Vec<WsRow> = link.list.iter().filter(|w| w.builtin != own).cloned().collect();
    let mine_n = rows.len();
    for (at, w) in rows.iter().enumerate() {
        let now = w.id == link.current;
        let label = if now { format!("{} (in use)", w.name) } else { w.name.clone() };
        let key = format!("ws.{}", w.id);
        let about = if w.about.is_empty() { if own { "Your saved panel layout.".to_string() } else { String::new() } } else { w.about.clone() };
        let hint = Some(about.as_str()).filter(|h| !h.is_empty());
        if link.renaming.as_ref().is_some_and(|(id, _)| id == &w.id) {
            let draft = link.renaming.as_ref().map(|(_, d)| d.clone()).unwrap_or_default();
            let ctl = Control::Field { text: draft, width: 220.0, edit: true, buttons: vec![Btn::new("Save").small(), Btn::new("Cancel").small().quiet()] };
            match pc.row(&key, &w.name, hint, Some(ctl), None) {
                Some(Change::Field(t)) => link.renaming = Some((w.id.clone(), t.chars().take(40).collect())),
                Some(Change::Button(0)) => {
                    if let Some((id, d)) = link.renaming.take() {
                        link.acts.push(WsAct::Rename(id, d));
                    }
                }
                Some(Change::Button(_)) => link.renaming = None,
                _ => {}
            }
            continue;
        }
        let confirming = link.confirm.as_deref() == Some(w.id.as_str());
        let mut list: Vec<(&str, bool)> = Vec::new();
        if !now {
            list.push(("Use", true));
        }
        if own {
            list.extend([("Up", at > 0), ("Down", at + 1 < mine_n), ("Rename", true), ("Update", true)]);
        }
        list.extend([("File", true), ("Text", true)]);
        if own {
            list.push((if confirming { "Really delete?" } else { "Delete" }, true));
        }
        let names: Vec<&str> = list.iter().map(|(l, _)| *l).collect();
        if let Some(Change::Button(i)) = pc.row(&key, &label, hint, Some(buttons(&list)), None) {
            let id = w.id.clone();
            match names[i] {
                "Use" => link.acts.push(WsAct::Use(id)),
                "Up" => link.acts.push(WsAct::Move(id, at as i64 - 1)),
                "Down" => link.acts.push(WsAct::Move(id, at as i64 + 1)),
                "Rename" => link.renaming = Some((id, w.name.clone())),
                "Update" => link.acts.push(WsAct::Update(id)),
                "File" => link.acts.push(WsAct::File(Some(id))),
                "Text" => link.acts.push(WsAct::Text(Some(id))),
                "Delete" => link.confirm = Some(id),
                _ => {
                    link.confirm = None;
                    link.acts.push(WsAct::Delete(id));
                }
            }
        }
    }
}

/// Draws the page.
pub fn show(pc: &mut PageCx, link: &mut WsLink) {
    pc.title("Workspaces");
    pc.intro("A workspace is a way of arranging your panels: which sides they sit on, which float in windows of their own, and how big each is. Switch between them any time.");
    workspace_rows(pc, link, false);

    let n = link.mine().len();
    pc.group("Yours");
    pc.intro(&format!("{n} of {MAX_SAVED}"));
    if n > 0 {
        workspace_rows(pc, link, true);
    } else {
        pc.intro("Nothing here yet. Arrange the panels the way you like, then save them below.");
    }

    let same = link.same_name();
    let full = link.full() && !same;
    let hint = if same { "This name is taken. Saving replaces it with the layout you have now." } else { "Save the panels as they are now, under a name." };
    let ctl = Control::Field { text: link.name.clone(), width: 240.0, edit: true, buttons: vec![Btn { enabled: !link.name.trim().is_empty() && !full, primary: true, ..Btn::new(if same { "Replace" } else { "Save" }) }] };
    match pc.row("ws.save", "Save my layout", Some(hint), Some(ctl), None) {
        Some(Change::Field(t)) => link.name = t.chars().take(40).collect(),
        Some(Change::Button(_)) => link.acts.push(WsAct::Save(std::mem::take(&mut link.name))),
        _ => {}
    }
    if full {
        pc.intro(&format!("You have {MAX_SAVED} of your own, the most you can keep. Delete one to save another."));
    }

    pc.group("Share");
    let b = Control::Buttons(vec![Btn::new("Save this layout as a file").icon("export"), Btn::new("Copy this layout as text").icon("duplicate"), Btn { enabled: !link.full(), ..Btn::new("Add a workspace file...").icon("open") }]);
    if let Some(Change::Button(i)) = pc.row("ws.share", "Share a workspace", Some("Save any workspace as a small file, or copy it as text, and send it to a friend. Add one you were sent here."), Some(b), None) {
        link.acts.push(match i {
            0 => WsAct::File(None),
            1 => WsAct::Text(None),
            _ => WsAct::AddFile,
        });
    }
    let paste = Control::Field { text: link.pasted.clone(), width: 260.0, edit: true, buttons: vec![Btn { enabled: !link.pasted.trim().is_empty() && !link.full(), ..Btn::new("Add it to my workspaces").small() }] };
    match pc.row("ws.paste", "Or paste workspace text here", Some("Text copied from Frameling, which starts with { \"format\": \"frameling-workspace\"."), Some(paste), None) {
        Some(Change::Field(t)) => link.pasted = t,
        Some(Change::Button(_)) => link.acts.push(WsAct::AddText(std::mem::take(&mut link.pasted))),
        _ => {}
    }

    pc.group("Floating windows");
    let seg = Control::Seg { options: vec![Opt::new("titled", "Titled"), Opt::new("compact", "Compact")], value: if link.chrome == "titled" { "titled" } else { "compact" }.into() };
    if let Some(Change::Seg(v)) = pc.row("ws.window-style", "Window style", Some("Titled shows a name on a bar with the tabs under it. Compact puts the tabs in the bar."), Some(seg), None) {
        link.acts.push(WsAct::Chrome(v));
    }

    let foot = Control::Buttons(vec![Btn::new("Reset layout"), Btn { enabled: link.floats > 0, ..Btn::new("Dock every window back") }]);
    if let Some(Change::Button(i)) = pc.row("ws.reset", "Reset layout", Some("Reset puts the panels back to how the workspace in use began."), Some(foot), None) {
        link.acts.push(if i == 0 { WsAct::ResetLayout } else { WsAct::DockBack });
    }
}

static TEXTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static SAYS: Mutex<Vec<(String, Kind)>> = Mutex::new(Vec::new());

fn say(msg: impl Into<String>, kind: Kind) {
    SAYS.lock().unwrap_or_else(|e| e.into_inner()).push((msg.into(), kind));
}

/// What the dock says about a workspace file or text that did not come in: its own words.
fn name_of(model: &DockModel, id: Option<&str>) -> String {
    match id {
        Some(id) => model.list_workspaces().into_iter().find(|w| w.id == id).map(|w| w.name),
        None => model.current_workspace().map(|w| w.name),
    }
    .unwrap_or_else(|| "My workspace".into())
}

/// Does what the page asked, on the dock; and says how it went. `request` runs a command by id (Reset layout, Dock every window back).
pub fn frame(shell: &mut crate::app::shell::Shell, model: &Rc<RefCell<DockModel>>, link: &mut WsLink, ctx: &egui::Context) {
    for act in std::mem::take(&mut link.acts) {
        match act {
            WsAct::Use(id) => {
                model.borrow_mut().apply_workspace(&id);
            }
            WsAct::Chrome(c) => {
                if let Some(c) = crate::app::prefs::fields::FloatChrome::from_id(&c) {
                    shell.prefs.float_chrome = c;
                    shell.prefs_changed();
                }
            }
            WsAct::Move(id, to) => model.borrow_mut().move_workspace(&id, to),
            WsAct::Rename(id, name) => model.borrow_mut().rename_workspace(&id, &name),
            WsAct::Update(id) => {
                let name = name_of(&model.borrow(), Some(&id));
                if model.borrow_mut().save_workspace(&name).is_some() {
                    say(format!("Updated \"{name}\" to the layout you have now."), Kind::Success);
                }
            }
            WsAct::Delete(id) => model.borrow_mut().delete_workspace(&id),
            WsAct::Save(name) => match model.borrow_mut().save_workspace(&name) {
                Some(ws) => say(format!("Saved \"{}\". Find it in the View menu.", ws.name), Kind::Success),
                None => say(format!("You can keep {MAX_SAVED} of your own. Delete one to make room."), Kind::Warn),
            },
            WsAct::File(id) => {
                let text = model.borrow_mut().workspace_text(id.as_deref());
                let name = name_of(&model.borrow(), id.as_deref());
                match text {
                    None => say("That workspace is gone.", Kind::Warn),
                    Some(text) => {
                        let wake = ctx.clone();
                        std::thread::spawn(move || {
                            if let Some(path) = crate::app::files::picker::Picker::new().set_title("Save a workspace").set_file_name(workspace_file_name(&name)).add_filter("Frameling workspace", &["json"]).save_file() {
                                match std::fs::write(path, text) {
                                    Ok(()) => say(format!("Saved {name} as a file you can share."), Kind::Success),
                                    Err(_) => say("That file could not be saved.", Kind::Error),
                                }
                                wake.request_repaint();
                            }
                        });
                    }
                }
            }
            WsAct::Text(id) => match model.borrow_mut().workspace_text(id.as_deref()) {
                None => say("That workspace is gone.", Kind::Warn),
                Some(text) => {
                    ctx.copy_text(text);
                    say(format!("Copied {} as text. Paste it into a message to share it.", name_of(&model.borrow(), id.as_deref())), Kind::Success);
                }
            },
            WsAct::AddFile => {
                let wake = ctx.clone();
                std::thread::spawn(move || {
                    let Some(path) = crate::app::files::picker::Picker::new().set_title("Add a workspace").add_filter("Frameling workspace", &["json"]).pick_file() else { return };
                    match std::fs::metadata(&path) {
                        Ok(m) if m.len() as usize > MAX_WORKSPACE_BYTES => say("That file is too big to be a workspace.", Kind::Warn),
                        _ => match std::fs::read_to_string(&path) {
                            Ok(t) => TEXTS.lock().unwrap_or_else(|e| e.into_inner()).push(t),
                            Err(_) => say("That file could not be opened.", Kind::Warn),
                        },
                    }
                    wake.request_repaint();
                });
            }
            WsAct::AddText(t) => TEXTS.lock().unwrap_or_else(|e| e.into_inner()).push(t),
            WsAct::ResetLayout => shell.request("view.panelsReset"),
            WsAct::DockBack => shell.request("view.dockAllWindows"),
        }
    }
    // Workspace text that came in (a file picked, or pasted).
    let texts: Vec<String> = std::mem::take(&mut *TEXTS.lock().unwrap_or_else(|e| e.into_inner()));
    for t in texts {
        let r = model.borrow_mut().import_workspace(&t);
        match r {
            Ok(ws) => {
                let (m, id) = (model.clone(), ws.id.clone());
                shell.asks.toast(&format!("Added \"{}\" to your workspaces.", ws.name), ToastOpts { kind: Some(Kind::Success), action: Some(Action::new("Use it", move || {
                    m.borrow_mut().apply_workspace(&id);
                })), ..Default::default() });
            }
            Err(e) => say(e, Kind::Warn),
        }
    }
    let said: Vec<(String, Kind)> = std::mem::take(&mut *SAYS.lock().unwrap_or_else(|e| e.into_inner()));
    for (m, k) in said {
        shell.asks.toast(&m, ToastOpts { kind: Some(k), ..Default::default() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, name: &str, builtin: bool) -> WsRow {
        WsRow { id: id.into(), name: name.into(), about: String::new(), builtin }
    }

    #[test]
    fn a_name_that_is_yours_already_replaces_it() {
        let mut l = WsLink { list: vec![row("draw", "Draw", true), row("w1", "My cosy corner", false)], ..Default::default() };
        l.name = "my COSY corner".into();
        assert!(l.same_name());
        l.name = "Draw".into();
        assert!(!l.same_name(), "the ones that come with the app can't be replaced");
        l.name = "  ".into();
        assert!(!l.same_name());
    }

    #[test]
    fn twelve_of_your_own_is_the_most() {
        let mut l = WsLink { list: vec![row("draw", "Draw", true)], ..Default::default() };
        for i in 0..MAX_SAVED - 1 {
            l.list.push(row(&format!("w{i}"), &format!("Mine {i}"), false));
        }
        assert!(!l.full());
        l.list.push(row("last", "Last", false));
        assert!(l.full());
        assert_eq!(l.mine().len(), MAX_SAVED);
    }
}

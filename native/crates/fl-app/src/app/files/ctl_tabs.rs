//! Several drawings open at once: what opening, switching, closing and quitting do with them. The one in front lives in the store; the
//! others are parked in `Files::tabs` with their own undo, view and unsaved mark, and come back as they were left (nothing is read
//! from disk). A drawing with unsaved work is copied aside before it goes behind another, so a crash loses nothing from any tab.

use super::*;
use crate::app::files::templates;
use crate::app::tabs::model::{self, MANY};
use crate::app::tabs::view::{self, ListRow, RowTab};

/// What waits to change which drawing is in front. Done one a frame, between gestures.
pub enum TabOp {
    /// A drawing came in (a file, a new one, an example, a recovered one): it gets a tab.
    Open(After),
    Switch(u64),
    /// Ctrl+Tab (1) and Ctrl+Shift+Tab (-1).
    Step(i32),
    /// Close this tab: it comes to the front first, so the question about its unsaved work is about the drawing in view.
    Close(u64),
    /// Save this tab's drawing: it comes to the front first, so a Save as box is about the drawing in view.
    Save(u64),
    /// Move this tab to this place in the row.
    Move(u64, usize),
    /// Show where this tab's file is, in the system's file browser.
    Reveal(u64),
    /// Copy where this tab's file is saved.
    CopyPath(u64),
}

impl std::fmt::Debug for TabOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TabOp::Open(_) => write!(f, "Open"),
            TabOp::Switch(id) => write!(f, "Switch({id})"),
            TabOp::Step(by) => write!(f, "Step({by})"),
            TabOp::Close(id) => write!(f, "Close({id})"),
            TabOp::Save(id) => write!(f, "Save({id})"),
            TabOp::Move(id, to) => write!(f, "Move({id}, {to})"),
            TabOp::Reveal(id) => write!(f, "Reveal({id})"),
            TabOp::CopyPath(id) => write!(f, "CopyPath({id})"),
        }
    }
}

/// What a tab shows for a drawing that is put away.
pub fn tab_info_of(p: &Parked) -> TabInfo {
    TabInfo { name: p.name().to_string(), path: p.file_path().map(str::to_string), dirty: p.dirty(), doc_id: p.doc_id().to_string() }
}

/// The drawing's own id as the saved file has it (with a tile open inside it, the one it is inside).
pub(super) fn front_id(s: &Store) -> String {
    if s.nested_tag().is_some() { s.root_doc().get("id").and_then(Value::as_str).unwrap_or("").to_string() } else { s.doc().get("id").and_then(Value::as_str).unwrap_or("").to_string() }
}

/// The tabs the last run had open, to offer again. Asked once, then remembered (`tabs.reopen`).
#[derive(Default)]
pub struct Reopen {
    paths: Vec<String>,
    front: Option<String>,
    asked: Option<Rc<RefCell<Option<String>>>>,
    /// Files dropped on the window together, still to open. They come after the last run's, whatever was answered about those.
    dropped: Vec<String>,
    /// The file asked for and not in a tab yet, and when it was last seen being read.
    waiting: Option<(String, f64)>,
    /// The ones that would not open, and why: told together once the rest are in.
    failed: Vec<(String, String)>,
}

/// How long a file that has been read may take to get its tab before the next one goes ahead (a safety net: it takes a frame or two).
const LANDING: f64 = 20.0;

impl Reopen {
    /// Still bringing tabs back (or waiting to be told whether to).
    pub fn active(&self) -> bool {
        self.asked.is_some() || !self.paths.is_empty() || !self.dropped.is_empty() || self.waiting.is_some() || self.front.is_some() || !self.failed.is_empty()
    }
}

/// The files that were open last time and the one in front, read from the note the last run left.
pub fn read_session(file: &std::path::Path) -> Option<(Vec<String>, Option<String>)> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    let paths: Vec<String> = v.get("tabs")?.as_array()?.iter().filter_map(|t| t.get("path").and_then(Value::as_str).map(str::to_string)).collect();
    Some((paths, v.get("active").and_then(Value::as_str).map(str::to_string)))
}

/// The note that says which files are open and which is in front.
pub fn session_json(tabs: &[(Option<String>, String)], active: Option<&str>) -> String {
    let list: Vec<Value> = tabs.iter().filter_map(|(p, id)| p.as_ref().map(|p| serde_json::json!({"path": p, "docId": id}))).collect();
    serde_json::json!({"tabs": list, "active": active}).to_string()
}

impl Files {
    // ---------------------------------------------------------------- the copies kept for each drawing

    /// Where a drawing's own copy of its unsaved work lives.
    pub(super) fn slot_dir(&self, doc_id: &str) -> PathBuf {
        self.autosaves.dir().join("tabs").join(crate::app::files::recovery::kept_id(doc_id))
    }

    /// Throws that copy away (the work was saved or given up).
    pub(super) fn clear_slot(&self, doc_id: &str) {
        if doc_id.is_empty() {
            return;
        }
        let _ = std::fs::remove_dir_all(self.slot_dir(doc_id));
    }

    // ---------------------------------------------------------------- what the row shows

    /// The tab in front shows what the store holds (the others were noted when they were put away). Cheap: only what changed is copied.
    pub(super) fn sync_front_tab(&mut self) {
        let s = self.store.borrow();
        let t = &mut self.tabs.front_mut().info;
        let ui = s.ui();
        t.dirty = ui.dirty;
        if t.path.as_deref() != ui.file_path.as_deref() {
            t.path = ui.file_path.clone();
        }
        // With a tile open the store holds the tile; the drawing it is in keeps the name and id the tab already has.
        if s.nested_tag().is_none() {
            let (name, id) = (s.doc().get("name").and_then(Value::as_str).unwrap_or(""), s.doc().get("id").and_then(Value::as_str).unwrap_or(""));
            if t.name != name {
                t.name = name.to_string();
            }
            if t.doc_id != id {
                t.doc_id = id.to_string();
            }
        }
    }

    pub fn any_unsaved(&self) -> bool {
        self.store.borrow().ui().dirty || self.tabs.tabs.iter().enumerate().any(|(i, t)| i != self.tabs.active && t.info.dirty)
    }

    /// Is the drawing in front a page nobody has touched, so a file that comes in can take its place?
    pub(super) fn front_reusable(&self) -> bool {
        let s = self.store.borrow();
        s.nested_tag().is_none() && model::reusable(s.ui().file_path.as_deref(), s.ui().dirty, s.can_undo() || s.can_redo(), new_doc::is_blank_doc(s.doc(), &s.blobs))
    }

    /// The window should land what is lifted or half-drawn before the next frame of the file side switches drawings.
    pub fn switch_pending(&self) -> bool {
        !self.tab_ops.is_empty() || self.quit_run.is_some()
    }

    // ---------------------------------------------------------------- doing it

    /// The next thing waiting to change the drawing in front, once the moment is right: nothing is being copied (the copy reads the store
    /// over several frames), no question is up, and no group of changes is open.
    pub(super) fn tab_frame(&mut self, shell: &mut Shell, acts: &mut Vec<HostAction>) {
        if self.tab_ops.is_empty() {
            return;
        }
        let calm = matches!(self.busy, Busy::Idle | Busy::Writing { .. }) && !self.store.borrow().swap_refused() && self.unsaved.is_none() && self.quit_sheet.is_none() && self.quit_run.is_none();
        if !calm {
            self.ctx.request_repaint();
            return;
        }
        match self.tab_ops.remove(0) {
            TabOp::Open(after) => self.open_in_tab(after, acts),
            TabOp::Switch(id) => self.switch_with_copy(id, acts),
            TabOp::Step(by) => {
                let i = self.tabs.step(by);
                if i != self.tabs.active {
                    let id = self.tabs.tabs[i].id;
                    self.switch_with_copy(id, acts);
                }
            }
            TabOp::Save(id) => {
                if id == self.tabs.front().id {
                    self.push(Cmd::Save);
                } else if self.tabs.index_of(id).is_some() {
                    self.tab_ops.insert(0, TabOp::Save(id));
                    self.tab_ops.insert(0, TabOp::Switch(id));
                }
            }
            TabOp::Move(id, to) => {
                if let Some(from) = self.tabs.index_of(id) {
                    self.tabs.move_tab(from, to.min(self.tabs.len() - 1));
                }
            }
            TabOp::Reveal(id) => {
                if let Some(p) = self.tabs.index_of(id).and_then(|i| self.tabs.tabs[i].info.path.clone()) {
                    crate::app::files::saver::show_in_folder(std::path::Path::new(&p));
                }
            }
            TabOp::CopyPath(id) => {
                if let Some(p) = self.tabs.index_of(id).and_then(|i| self.tabs.tabs[i].info.path.clone()) {
                    self.ctx.copy_text(p);
                    acts.push(HostAction::Hint("Copied where it's saved.".into()));
                }
            }
            TabOp::Close(id) => {
                if id == self.tabs.front().id {
                    self.guard(After::CloseDrawing, shell, acts);
                } else if self.tabs.index_of(id).is_some() {
                    // It comes forward first, then the question (if it has unsaved work) is about what is in view.
                    self.tab_ops.insert(0, TabOp::Close(id));
                    self.tab_ops.insert(0, TabOp::Switch(id));
                }
            }
        }
        self.ctx.request_repaint();
    }

    /// A drawing came in: to a tab of its own, unless it is a file that is open already (then that tab comes forward).
    fn open_in_tab(&mut self, after: After, acts: &mut Vec<HostAction>) {
        if let After::Load { path: Some(p), .. } = &after {
            if let Some(i) = self.tabs.find_path(p) {
                let (id, name) = (self.tabs.tabs[i].id, self.tabs.tabs[i].info.shown());
                self.modal = Modal::None;
                self.modal_closed = true;
                if i == self.tabs.active {
                    acts.push(HostAction::Hint(format!("{name} is already open here.")));
                } else {
                    acts.push(HostAction::Hint(format!("{name} is already open, so here it is.")));
                    self.tab_ops.insert(0, TabOp::Switch(id));
                }
                return;
            }
        }
        if self.front_reusable() {
            return self.run_after(after, acts);
        }
        if let Err(a) = self.copy_front_then(after, acts) {
            self.tab_ops.insert(0, TabOp::Open(a));
        }
    }

    fn switch_with_copy(&mut self, id: u64, acts: &mut Vec<HostAction>) {
        if id == self.tabs.front().id || self.tabs.index_of(id).is_none() {
            return;
        }
        if let Err(a) = self.copy_front_then(After::Switch { to: id }, acts) {
            if let After::Switch { to } = a {
                self.tab_ops.insert(0, TabOp::Switch(to));
            }
        }
    }

    /// Copies the drawing in front aside when it has unsaved work the copy does not have, and then does `after` (the drawing is not
    /// touched until the copy is made). Err hands `after` back when the file side is busy: try again a frame on.
    fn copy_front_then(&mut self, after: After, acts: &mut Vec<HostAction>) -> Result<(), After> {
        let (dirty, version, id) = {
            let s = self.store.borrow();
            (s.ui().dirty, s.doc_version, front_id(&s))
        };
        if dirty && self.autosaved.get(&id) != Some(&version) {
            if !matches!(self.busy, Busy::Idle) {
                return Err(after);
            }
            self.begin(What::Autosave, false, Some(after));
            return Ok(());
        }
        self.run_after(after, acts);
        Ok(())
    }

    /// Brings the tab with this number to the front. Nothing is read or rebuilt: the drawing, its undo, its view come back as they were.
    pub(super) fn do_switch(&mut self, id: u64) -> bool {
        let Some(i) = self.tabs.index_of(id) else { return false };
        if i == self.tabs.active {
            return true;
        }
        let Some(incoming) = self.tabs.tabs[i].parked.take() else { return false };
        let old = match self.store.borrow_mut().unpark(incoming) {
            Ok(old) => old,
            Err(back) => {
                self.tabs.tabs[i].parked = Some(back);
                return false;
            }
        };
        let from = self.tabs.active;
        self.tabs.tabs[from].info = tab_info_of(&old);
        self.tabs.tabs[from].parked = Some(old);
        self.tabs.activate(i);
        self.sync_front_tab();
        self.share_undo_budget();
        true
    }

    /// Keeps the undo history of every open drawing within one budget: the drawing in front keeps its own, the ones behind share what is
    /// left, the most recently used first. A drawing behind that is over lets go of its oldest steps.
    pub(super) fn share_undo_budget(&mut self) {
        let front = self.store.borrow().history_weight();
        let parked: Vec<(usize, u64, usize)> = self.tabs.tabs.iter().enumerate().filter_map(|(i, t)| t.parked.as_ref().map(|p| (i, t.used, p.history_weight()))).collect();
        let budgets = model::parked_budgets(model::SHARED_HISTORY_BYTES, front, &parked.iter().map(|&(_, u, w)| (u, w)).collect::<Vec<_>>());
        for (&(i, _, w), b) in parked.iter().zip(budgets) {
            if b < w {
                if let Some(p) = self.tabs.tabs[i].parked.as_mut() {
                    p.trim_history_to(b);
                }
            }
        }
    }

    /// Before a drawing is put in: the one in front goes behind, in a tab of its own (an untouched blank page is simply replaced).
    pub(super) fn make_room_for_new_tab(&mut self, acts: &mut Vec<HostAction>) {
        if self.front_reusable() {
            return;
        }
        let Some(old) = self.store.borrow_mut().park() else { return };
        let from = self.tabs.active;
        self.tabs.tabs[from].info = tab_info_of(&old);
        self.tabs.tabs[from].parked = Some(old);
        self.tabs.push(TabInfo::default(), None);
        self.tabs.activate(self.tabs.len() - 1);
        self.share_undo_budget();
        if self.tabs.len() == MANY {
            acts.push(HostAction::Hint("Lots of drawings open. Frameling may slow down. Close some if it does.".into()));
        }
    }

    /// Closes the tab in front (its unsaved work was dealt with): the one to its right comes forward, else the left. The last tab is
    /// not taken away: it becomes a blank page and the start screen shows, as closing always did.
    pub(super) fn close_front_tab(&mut self, acts: &mut Vec<HostAction>) {
        let (path, id) = {
            let s = self.store.borrow();
            (s.ui().file_path.clone(), front_id(&s))
        };
        // The drawing waits in Open recent. A save or an open already put it there; this moves it to the top.
        if let Some(p) = path {
            self.recent.add(&p);
        }
        self.autosaves.clear();
        self.clear_slot(&id);
        self.autosaved.remove(&id);
        if self.tabs.len() > 1 {
            if self.store.borrow().swap_refused() {
                return;
            }
            let Some((_gone, next)) = self.tabs.remove(self.tabs.active) else { return };
            if let Some(p) = self.tabs.tabs[next].parked.take() {
                // What was in front is let go of here: its memory is freed.
                let _ = self.store.borrow_mut().unpark(p).map_err(|p| self.tabs.tabs[next].parked = Some(p));
                self.sync_front_tab();
                return;
            }
        }
        let blank = new_doc::new_doc(&NewDoc { animated: Some(false), ..Default::default() });
        self.store.borrow_mut().load(blank, Blobs::new(), None, None);
        self.open_welcome();
        let _ = acts;
    }

    // ---------------------------------------------------------------- quitting with several unsaved

    /// Asks what to do about unsaved work before the window closes: nothing when there is none, the usual question for one drawing in front,
    /// and one sheet for several.
    pub(super) fn ask_before_quit(&mut self, acts: &mut Vec<HostAction>) {
        self.sync_front_tab();
        let front = self.tabs.front().id;
        let rows: Vec<dialogs::QuitRow> = self
            .tabs
            .tabs
            .iter()
            .filter(|t| t.info.dirty)
            .map(|t| dialogs::QuitRow { id: t.id, name: t.info.shown(), never_saved: t.info.path.is_none(), save: true })
            .collect();
        match rows.len() {
            0 => self.run_after(After::Quit, acts),
            1 if rows[0].id == front => {
                let r = &rows[0];
                self.unsaved = Some(Unsaved::new(r.name.clone(), r.never_saved, After::Quit));
            }
            _ => self.quit_sheet = Some(dialogs::QuitSheet { rows }),
        }
    }

    /// Goes through the drawings the person chose, one at a time: each comes forward, is saved (or put aside for a week), and then the
    /// next. When all are done the window closes. A save that is cancelled stops the quit.
    pub(super) fn quit_run_frame(&mut self, acts: &mut Vec<HostAction>) {
        if self.quit_run.is_none() {
            return;
        }
        if !matches!(self.busy, Busy::Idle) || self.unsaved.is_some() || self.ask.is_some() || self.shared.ask.borrow().is_some() || !matches!(self.modal, Modal::None) {
            return;
        }
        let next = self.quit_run.as_mut().filter(|r| !r.is_empty()).map(|r| r.remove(0));
        let Some((id, save)) = next else {
            self.quit_run = None;
            return self.run_after(After::Quit, acts);
        };
        if !self.do_switch(id) {
            // The drawing was closed meanwhile, or a gesture is open: ask again rather than leave without it.
            self.quit_run = None;
            return;
        }
        if save {
            let ask = self.store.borrow().ui().file_path.is_none();
            self.begin(What::Save, ask, Some(After::QuitStep));
        } else {
            self.begin(What::Keep, false, Some(After::QuitStep));
        }
    }

    /// Three drawings open, for the help pictures (`--show tabs`): the first in front, the second with changes that are not saved.
    pub fn show_tabs_demo(&mut self) {
        let make = |id: &str| templates::all().iter().find(|t| t.id == id).map(|t| t.make());
        let (Some((doc, blobs)), Some(second), Some(third)) = (make("puppet"), make("tileset"), make("bouncing-ball")) else { return };
        let mut parked = Vec::new();
        for (i, (doc, blobs)) in [second, third].into_iter().enumerate() {
            let mut s = Store::new(doc);
            s.blobs = blobs;
            if i == 0 {
                s.update("Rename", |d| { d.set(&[], "name", serde_json::json!("Village tiles")); }, Default::default());
            }
            if let Some(p) = s.park() {
                parked.push(p);
            }
        }
        self.store.borrow_mut().load(doc, blobs, None, None);
        self.sync_front_tab();
        for p in parked {
            let info = tab_info_of(&p);
            self.tabs.push(info, Some(p));
        }
        self.modal = Modal::None;
    }

    // ---------------------------------------------------------------- the row and the list

    /// The row under the menus. What is pressed is queued like any other tab operation.
    pub fn tabs_row(&mut self, ui: &mut egui::Ui, shell: &mut Shell) {
        let labels = self.tabs.labels();
        let rows: Vec<RowTab> = self.tabs.tabs.iter().zip(labels).map(|(t, label)| RowTab { id: t.id, label, tip: model::tooltip(&t.info), dirty: t.info.dirty }).collect();
        let (pal, look) = (shell.palette().clone(), shell.look());
        let out = view::show(ui, &rows, self.tabs.active, &pal, look, shell.icons_mut());
        if let Some(id) = out.switch {
            self.tab_ops.push(TabOp::Switch(id));
        }
        if let Some(id) = out.close {
            self.tab_ops.push(TabOp::Close(id));
        }
        if out.new_tab {
            self.push(Cmd::NewSheet { custom: false });
        }
        if let Some(at) = out.list {
            self.tabs_list = if self.tabs_list.is_some() { None } else { Some(at) };
        }
        // A drag along the row moves the tab at once (nothing about the drawings changes, so it needn't wait its turn).
        if let Some((id, to)) = out.reorder {
            if let Some(from) = self.tabs.index_of(id) {
                self.tabs.move_tab(from, to);
            }
        }
        if let Some((id, at)) = out.menu {
            if let Some(i) = self.tabs.index_of(id) {
                let entries = tab_menu(&self.tabs, i, &self.tab_menu_acts);
                self.tab_menu = Some((crate::app::timeline::edit::menu::Menu { at, entries }, true));
            }
        }
        if !self.tab_ops.is_empty() {
            self.ctx.request_repaint();
        }
        self.tabs_button = ui.min_rect();
    }

    /// The list of every open drawing, while it is open, and a tab's right-click menu.
    pub fn tabs_list_show(&mut self, ctx: &egui::Context, shell: &mut Shell) {
        self.tab_menu_show(ctx, shell);
        self.tabs_list_popup(ctx, shell);
    }

    fn tab_menu_show(&mut self, ctx: &egui::Context, shell: &mut Shell) {
        use crate::app::timeline::edit::menu;
        let Some((m, fresh)) = self.tab_menu.as_mut() else { return };
        let was_fresh = std::mem::replace(fresh, false);
        match menu::show(ctx, shell.palette(), shell.look(), m) {
            menu::Outcome::Open | menu::Outcome::Live(_) => {}
            menu::Outcome::Close => {
                if !was_fresh {
                    self.tab_menu = None;
                }
            }
            menu::Outcome::Picked(run) => {
                self.tab_menu = None;
                if let Some(run) = run {
                    // The items only leave what they ask for in `tab_menu_acts`; the store and the hub go unused.
                    let hub = crate::app::timeline::edit::Hub::new(self.choices.clone(), crate::app::ask::Queue::new(false));
                    run(&mut self.store.borrow_mut(), &hub);
                }
                let asked: Vec<TabOp> = self.tab_menu_acts.borrow_mut().drain(..).collect();
                self.tab_ops.extend(asked);
                ctx.request_repaint();
            }
        }
    }

    fn tabs_list_popup(&mut self, ctx: &egui::Context, shell: &mut Shell) {
        let Some(mut at) = self.tabs_list else { return };
        if at == egui::Rect::NOTHING {
            at = egui::Rect::from_min_size(egui::pos2(self.tabs_button.right() - 30.0, self.tabs_button.top() + 4.0), egui::vec2(28.0, 26.0));
        }
        let labels = self.tabs.labels();
        let rows: Vec<ListRow> = self.tabs.tabs.iter().enumerate().zip(labels).map(|((i, t), l)| ListRow { text: model::list_label(i, &l, t.info.dirty), front: i == self.tabs.active }).collect();
        let (pal, look) = (shell.palette().clone(), shell.look());
        let (pick, close) = view::list(ctx, at, &rows, &pal, look);
        if let Some(i) = pick {
            let id = self.tabs.tabs[i].id;
            self.tab_ops.push(TabOp::Switch(id));
        }
        if close {
            self.tabs_list = None;
        }
    }

    // ---------------------------------------------------------------- remembering the tabs between runs

    /// Writes down which files are open and which is in front, when that changed. Not while the last run's tabs are still being brought back.
    pub(super) fn write_session(&mut self) {
        if self.reopen.active() {
            return;
        }
        let list: Vec<(Option<String>, String)> = self.tabs.tabs.iter().map(|t| (t.info.path.clone(), t.info.doc_id.clone())).collect();
        let text = session_json(&list, self.tabs.front().info.path.as_deref());
        if text != self.session_seen {
            let dir = self.autosaves.dir();
            let _ = std::fs::create_dir_all(dir);
            let _ = crate::app::files::disk::write_atomic(&dir.join("session.json"), text.as_bytes());
            self.session_seen = text;
        }
    }

    /// At start-up, with no file named: if the last run had several drawings open, asks once whether to open them again (then remembers).
    pub fn start_reopen(&mut self) {
        let Some((paths, front)) = read_session(&self.autosaves.dir().join("session.json")) else { return };
        let paths: Vec<String> = paths.into_iter().filter(|p| std::path::Path::new(p).is_file()).collect();
        let restarted = std::env::var_os("FRAMELING_RESTARTED").is_some();
        if paths.len() < if restarted { 1 } else { 2 } {
            return;
        }
        let answer = Rc::new(RefCell::new(None));
        // A restart (Preferences, or Restart Frameling) brings every tab back without asking.
        if restarted {
            *answer.borrow_mut() = Some("reopen".to_string());
            self.reopen = Reopen { paths, front, asked: Some(answer), ..Default::default() };
            return;
        }
        let (a, ctx) = (answer.clone(), self.ctx.clone());
        let _ = self.choices.choose("tabs.reopen", move |v| {
            *a.borrow_mut() = Some(v);
            ctx.request_repaint();
        });
        self.reopen = Reopen { paths, front, asked: Some(answer), ..Default::default() };
    }

    /// Several drawings dropped on the window at once: each opens in a tab of its own, one after another, and the last one is left in front.
    pub fn open_several(&mut self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        self.reopen.dropped.extend(paths);
        self.ctx.request_repaint();
    }

    /// The window could not open this file. True when it was one of several, so it is told with the others and the next goes ahead at once.
    pub fn would_not_open(&mut self, path: &std::path::Path, why: &str) -> bool {
        if !self.reopen.waiting.as_ref().is_some_and(|(p, _)| std::path::Path::new(p) == path) {
            return false;
        }
        self.reopen.waiting = None;
        self.reopen.failed.push((crate::app::files::names::base_name(&path.to_string_lossy()).to_string(), why.to_string()));
        self.ctx.request_repaint();
        true
    }

    /// Brings the last run's tabs back one at a time (the window reads a file on a worker, one at a time), then the one that was in front.
    pub(super) fn reopen_frame(&mut self, acts: &mut Vec<HostAction>) {
        if !self.reopen.active() {
            return;
        }
        let now = self.ctx.input(|i| i.time);
        if let Some(a) = self.reopen.asked.clone() {
            let Some(v) = a.borrow().clone() else { return };
            self.reopen.asked = None;
            if v != "reopen" {
                self.reopen.paths.clear();
                self.reopen.front = None;
            }
        }
        // One file is read at a time, however long it takes: asking for the next would throw this one away.
        if self.reading {
            if let Some((_, since)) = &mut self.reopen.waiting {
                *since = now;
            }
            return;
        }
        if let Some((p, since)) = self.reopen.waiting.clone() {
            if self.tabs.find_path(&p).is_none() && now - since < LANDING {
                self.ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            self.reopen.waiting = None;
        }
        if !self.reopen.paths.is_empty() {
            let p = self.reopen.paths.remove(0);
            return self.ask_for(p, now, acts);
        }
        if let Some(front) = self.reopen.front.take() {
            if let Some(i) = self.tabs.find_path(&front) {
                let id = self.tabs.tabs[i].id;
                self.tab_ops.push(TabOp::Switch(id));
            }
        }
        if !self.reopen.dropped.is_empty() {
            let p = self.reopen.dropped.remove(0);
            return self.ask_for(p, now, acts);
        }
        if let Some(text) = failed_words(&std::mem::take(&mut self.reopen.failed)) {
            acts.push(HostAction::Tell(text));
        }
    }

    fn ask_for(&mut self, path: String, now: f64, acts: &mut Vec<HostAction>) {
        acts.push(HostAction::Open(PathBuf::from(&path)));
        self.reopen.waiting = Some((path, now));
        self.ctx.request_repaint_after(Duration::from_millis(100));
    }
}

/// What to say about the files that would not open: the reason when there is one, the names when there are a few, else how many.
pub(super) fn failed_words(failed: &[(String, String)]) -> Option<String> {
    match failed {
        [] => None,
        [(name, why)] => Some(format!("{name} did not open. {why}")),
        _ if failed.len() <= 3 => {
            let names: Vec<&str> = failed.iter().map(|(n, _)| n.as_str()).collect();
            let (last, rest) = names.split_last()?;
            Some(format!("{} and {last} did not open.", rest.join(", ")))
        }
        _ => Some(format!("{} and {} others did not open.", failed[0].0, failed.len() - 1)),
    }
}

/// What a right-click on tab `i` offers. Each item leaves what it asks for in `acts`.
fn tab_menu<P>(tabs: &model::TabList<P>, i: usize, acts: &Rc<RefCell<Vec<TabOp>>>) -> Vec<crate::app::timeline::edit::menu::Entry> {
    use crate::app::timeline::edit::menu::{Entry, Item};
    let n = tabs.len();
    let id = tabs.tabs[i].id;
    let path = tabs.tabs[i].info.path.is_some();
    let others: Vec<u64> = tabs.tabs.iter().filter(|t| t.id != id).map(|t| t.id).collect();
    let right: Vec<u64> = tabs.tabs[i + 1..].iter().map(|t| t.id).collect();
    let item = |label: &str, ops: Vec<TabOp>| {
        let acts = acts.clone();
        let ops = Rc::new(RefCell::new(Some(ops)));
        Item::new(label, move |_, _| {
            if let Some(o) = ops.borrow_mut().take() {
                acts.borrow_mut().extend(o);
            }
        })
    };
    let no_file = "Not saved yet, so it has no file";
    // The keys work on the drawing in front, so only its menu shows them.
    let front = i == tabs.active;
    let hint = |it: Item, keys: &str| match crate::app::timeline::grid_menus::key_hint(keys) {
        Some(h) if front => it.hint(h),
        _ => it,
    };
    let save = hint(item(if path { "Save" } else { "Save as..." }, vec![TabOp::Save(id)]), "Mod+S");
    let mut reveal = item("Show in folder", vec![TabOp::Reveal(id)]);
    let mut copy = item("Copy where it's saved (path)", vec![TabOp::CopyPath(id)]);
    if !path {
        reveal = reveal.disabled(no_file);
        copy = copy.disabled(no_file);
    }
    let mut start = item("Move to the start", vec![TabOp::Move(id, 0)]);
    let mut end = item("Move to the end", vec![TabOp::Move(id, n.saturating_sub(1))]);
    if i == 0 {
        start = start.disabled("It is first already");
    }
    if i + 1 >= n {
        end = end.disabled("It is last already");
    }
    let mut close_others = item("Close the others", others.into_iter().map(TabOp::Close).collect());
    let mut close_right = item("Close the ones to the right", right.into_iter().map(TabOp::Close).collect());
    if n < 2 {
        close_others = close_others.disabled("It is the only drawing open");
    }
    if i + 1 >= n {
        close_right = close_right.disabled("There are none to its right");
    }
    vec![
        Entry::Heading(tabs.labels()[i].clone()),
        Entry::Item(save),
        Entry::Item(reveal),
        Entry::Item(copy),
        Entry::Sep,
        Entry::Item(start),
        Entry::Item(end),
        Entry::Sep,
        Entry::Item(hint(item("Close", vec![TabOp::Close(id)]), "Mod+W")),
        Entry::Item(close_others),
        Entry::Item(close_right),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_note_lists_only_files_and_says_which_is_in_front() {
        let list = vec![(Some("/a/cat.frameling".to_string()), "d_1".to_string()), (None, "d_2".to_string()), (Some("/a/dog.frameling".to_string()), "d_3".to_string())];
        let v: Value = serde_json::from_str(&session_json(&list, Some("/a/dog.frameling"))).unwrap();
        assert_eq!(v["tabs"].as_array().unwrap().len(), 2);
        assert_eq!(v["active"], "/a/dog.frameling");
    }

    fn picked(entries: &[crate::app::timeline::edit::menu::Entry], label: &str, acts: &Rc<RefCell<Vec<TabOp>>>) -> Vec<String> {
        use crate::app::timeline::edit::menu::Entry;
        let it = entries.iter().find_map(|e| match e { Entry::Item(i) if i.label == label => Some(i), _ => None }).expect(label);
        assert!(it.enabled, "{label} is greyed: {:?}", it.why);
        let hub = crate::app::timeline::edit::Hub::new(fl_doc::choices::Choices::new(fl_doc::owners::Owners::new(), None), crate::app::ask::Queue::new(false));
        let mut store = Store::new(serde_json::json!({}));
        (it.run.as_ref().unwrap())(&mut store, &hub);
        acts.borrow_mut().drain(..).map(|o| format!("{o:?}")).collect()
    }

    #[test]
    fn a_tabs_menu_closes_the_others_or_the_ones_to_its_right_and_moves_it() {
        let mut l: model::TabList<u8> = model::TabList::new();
        for n in ["b", "c", "d"] {
            l.push(TabInfo { name: n.into(), ..Default::default() }, Some(0));
        }
        let acts = Rc::new(RefCell::new(Vec::new()));
        let m = tab_menu(&l, 1, &acts);
        assert_eq!(picked(&m, "Close the others", &acts), vec!["Close(1)", "Close(3)", "Close(4)"]);
        assert_eq!(picked(&m, "Close the ones to the right", &acts), vec!["Close(3)", "Close(4)"]);
        assert_eq!(picked(&m, "Move to the start", &acts), vec!["Move(2, 0)"]);
        assert_eq!(picked(&m, "Move to the end", &acts), vec!["Move(2, 3)"]);
        assert_eq!(picked(&m, "Save as...", &acts), vec!["Save(2)"], "never saved: Save as");
        let last = tab_menu(&l, 3, &acts);
        use crate::app::timeline::edit::menu::Entry;
        let greyed = |label: &str| last.iter().any(|e| matches!(e, Entry::Item(i) if i.label == label && !i.enabled));
        assert!(greyed("Close the ones to the right") && greyed("Move to the end") && greyed("Show in folder"));
    }

    #[test]
    fn a_session_note_reads_back() {
        let dir = std::env::temp_dir().join(format!("fl-session-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("session.json");
        std::fs::write(&f, session_json(&[(Some("/x.frameling".into()), "d".into())], None)).unwrap();
        assert_eq!(read_session(&f), Some((vec!["/x.frameling".to_string()], None)));
        assert_eq!(read_session(&dir.join("nothing.json")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

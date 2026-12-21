//! The small Help and File commands that open something or hand over to the host: Restart Frameling, About, the welcome screen and the
//! gentle nudges switch. Each is a line or two over what the app already does.

use std::cell::Cell;
use std::rc::Rc;

use crate::app::shell::commands::{CommandTable, Handler};

/// What the host looks at each frame: restart was asked for (it goes through Quit, so unsaved work is asked about first, as closing does).
pub fn register(table: &mut CommandTable, restart: &Rc<Cell<bool>>, about: &Rc<Cell<bool>>) {
    let r = restart.clone();
    table.register("app.restart", Handler::new(move || r.set(true)));
    let a = about.clone();
    table.register("help.about", Handler::new(move || a.set(true)));
}

/// `quill.nudges`: the faint line on an empty page and Quill's tip after the first drawing, both on or both off.
pub fn register_nudges(table: &mut CommandTable, choices: &fl_doc::choices::Choices, asks: &crate::app::ask::Queue) {
    let asks = asks.clone();
    let ch = choices.clone();
    table.register(
        "quill.nudges",
        Handler::new(move || {
            let on = ch.current_choice("nudge.page").as_deref() != Some("off") || ch.current_choice("nudge.drawn").as_deref() != Some("off");
            let v = if on { "off" } else { "on" };
            ch.set_choice("nudge.page", Some(v));
            ch.set_choice("nudge.drawn", Some(v));
            if !on {
                super::nudge::reset_shown();
            }
            asks.toast(if on { "Nudges are off." } else { "Nudges are on. Quill has your back." }, Default::default());
        }),
    );
}

/// Things a command asked for that need the window's frame to do (the shell, the dock, the clipboard, a file dialog).
#[derive(Clone, Copy)]
enum Job {
    MenusReset,
    MenusEverywhere,
    Properties,
    ExportWorkspace,
    ImportWorkspace,
    CopyWorkspace,
    PasteWorkspace,
}

/// A file dialog running on a thread of its own, and what it will give back.
enum Pick {
    /// Where to write a workspace file (the text is what goes in it), then a word on how it went.
    Save(std::sync::mpsc::Receiver<String>),
    /// A workspace file's text, or why it could not be read.
    Open(std::sync::mpsc::Receiver<Result<String, String>>),
}

/// What the host keeps for this fourth pass of commands: the windows they open and the asks they leave for the host.
pub struct More {
    pub about: crate::app::about::About,
    templates: crate::app::files::template_window::Templates,
    grid: crate::app::canvas::grid_settings::GridSettings,
    /// What the notes remember, and where the middle of the view is (the host sets it each frame).
    pub notes: crate::app::notes::Shared,
    pub nudge: crate::app::nudge::Nudge,
    pub centre: Rc<Cell<(f64, f64)>>,
    pub panel_asks: Rc<Cell<bool>>,
    /// Restart was asked for: the host sends Quit and starts the program again after.
    pub restart: Rc<Cell<bool>>,
    jobs: Rc<std::cell::RefCell<Vec<Job>>>,
    model: Rc<std::cell::RefCell<crate::app::dock::state::DockModel>>,
    pick: Option<Pick>,
    /// Waiting for Ctrl+V to bring the text of a workspace.
    paste_wait: bool,
}

impl More {
    pub fn new(shell: &mut crate::app::shell::Shell, model: Rc<std::cell::RefCell<crate::app::dock::state::DockModel>>, store: Rc<std::cell::RefCell<fl_doc::store::Store>>, opts: Rc<Cell<crate::app::canvas::overlays::ViewOpts>>, hub: Rc<crate::app::timeline::edit::Hub>) -> More {
        let about = crate::app::about::About::new();
        let restart = Rc::new(Cell::new(false));
        register(&mut shell.commands, &restart, &about.open);
        register_nudges(&mut shell.commands, &shell.prefs_win.choices, &shell.asks);
        let jobs: Rc<std::cell::RefCell<Vec<Job>>> = Rc::default();
        for (id, job) in [
            ("view.menusReset", Job::MenusReset),
            ("view.menusEverywhere", Job::MenusEverywhere),
            ("view.properties", Job::Properties),
            ("view.exportWorkspace", Job::ExportWorkspace),
            ("view.importWorkspace", Job::ImportWorkspace),
            ("view.copyWorkspace", Job::CopyWorkspace),
            ("view.pasteWorkspace", Job::PasteWorkspace),
        ] {
            let j = jobs.clone();
            let mut h = Handler::new(move || j.borrow_mut().push(job));
            let m = model.clone();
            match id {
                "view.menusEverywhere" => h = h.enabled(move || m.try_borrow().map(|m| m.menus_can_be_shared()).unwrap_or(true)),
                _ => {}
            }
            shell.commands.register(id, h);
        }
        let notes: crate::app::notes::Shared = Rc::new(std::cell::RefCell::new(crate::app::notes::load()));
        let centre = Rc::new(Cell::new((0.0, 0.0)));
        let panel_asks = Rc::new(Cell::new(false));
        {
            let (c, p) = (centre.clone(), panel_asks.clone());
            crate::app::notes::register(&mut shell.commands, &store, &hub, &notes, Rc::new(move || c.get()), Rc::new(move || p.set(true)));
        }
        let grid = crate::app::canvas::grid_settings::GridSettings::new(opts, store.clone());
        grid.register(shell);
        let templates = crate::app::files::template_window::Templates::new(store);
        templates.register(shell);
        More { about, templates, grid, notes, nudge: crate::app::nudge::Nudge::new(), centre, panel_asks, restart, jobs, model, pick: None, paste_wait: false }
    }

    fn say(shell: &crate::app::shell::Shell, msg: &str, kind: crate::app::ask::Kind, action: Option<crate::app::ask::Action>) {
        shell.asks.toast(msg, crate::app::ask::ToastOpts { kind: Some(kind), action, ..Default::default() });
    }

    /// The toast after a workspace was added, with a way to use it straight away.
    fn added(&self, shell: &crate::app::shell::Shell, r: Result<crate::app::dock::model::Workspace, String>) {
        use crate::app::ask::{Action, Kind};
        match r {
            Err(e) => Self::say(shell, &e, Kind::Warn, None),
            Ok(w) => {
                let (m, id) = (self.model.clone(), w.id.clone());
                Self::say(shell, &format!("Added \"{}\" to your workspaces.", w.name), Kind::Success, Some(Action::new("Use it", move || {
                    if let Ok(mut m) = m.try_borrow_mut() {
                        m.apply_workspace(&id);
                    }
                })));
            }
        }
    }

    /// Each frame: the windows, and what they asked of the host.
    pub fn frame(&mut self, ctx: &egui::Context, shell: &mut crate::app::shell::Shell, info: &crate::app::dock::info::Info) {
        use crate::app::ask::Kind;
        use crate::app::dock::share::{workspace_file_name, MAX_WORKSPACE_BYTES};
        self.about.show(ctx, shell);
        if self.panel_asks.take() {
            self.model.borrow_mut().show_panel("notes");
        }
        self.templates.show(ctx, shell);
        self.grid.show(ctx, shell);
        if self.restart.take() {
            RESTARTING.store(true, std::sync::atomic::Ordering::SeqCst);
            shell.request("file.quit");
        }
        // A file dialog that finished.
        match self.pick.take() {
            Some(Pick::Save(rx)) => match rx.try_recv() {
                Ok(msg) => {
                    if !msg.is_empty() {
                        Self::say(shell, &msg, Kind::Success, None)
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.pick = Some(Pick::Save(rx)),
                Err(_) => {}
            },
            Some(Pick::Open(rx)) => match rx.try_recv() {
                Ok(Ok(text)) => {
                    let r = self.model.borrow_mut().import_workspace(&text);
                    self.added(shell, r);
                }
                Ok(Err(e)) => {
                    if !e.is_empty() {
                        Self::say(shell, &e, Kind::Warn, None)
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.pick = Some(Pick::Open(rx)),
                Err(_) => {}
            },
            None => {}
        }
        // Ctrl+V after Add a workspace from text.
        if self.paste_wait {
            let pasted = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None }));
            if let Some(text) = pasted {
                self.paste_wait = false;
                let r = self.model.borrow_mut().import_workspace(&text);
                self.added(shell, r);
            }
        }
        let jobs: Vec<Job> = self.jobs.borrow_mut().drain(..).collect();
        for job in jobs {
            match job {
                Job::MenusReset => {
                    if !shell.menu_edits.is_unchanged() {
                        shell.change_menus_with_undo(Default::default(), "The menus are back the way they came.");
                    }
                }
                Job::MenusEverywhere => {
                    let before = self.model.borrow().menu_map();
                    self.model.borrow_mut().share_menus_with_all();
                    let m = self.model.clone();
                    Self::say(shell, "Every workspace now has these menus.", Kind::Success, Some(crate::app::ask::Action::new("Undo", move || {
                        if let Ok(mut m) = m.try_borrow_mut() {
                            m.restore_menu_map(before.clone());
                        }
                    })));
                }
                Job::Properties => {
                    let mut m = self.model.borrow_mut();
                    let tabs = m.state.layout[crate::app::dock::model::Zone::Right].tabs.clone();
                    if let Some(to) = tabs.iter().find(|t| info.is_section(t)).or_else(|| tabs.first()).cloned() {
                        m.set_active(crate::app::dock::model::Zone::Right, &to);
                    }
                }
                Job::ExportWorkspace => {
                    let name = self.model.borrow().current_workspace().map(|w| w.name).unwrap_or_else(|| "My workspace".into());
                    let Some(text) = self.model.borrow_mut().workspace_text(None) else { return Self::say(shell, "That workspace is gone.", Kind::Warn, None) };
                    let (tx, rx) = std::sync::mpsc::channel();
                    let (file, ctx2, shown) = (workspace_file_name(&name), ctx.clone(), name.clone());
                    std::thread::spawn(move || {
                        let msg = match crate::app::files::picker::Picker::new().set_title("Save the workspace to share").set_file_name(&file).save_file() {
                            Some(p) => match std::fs::write(&p, text) {
                                Ok(()) => format!("Saved {shown} as a file you can share."),
                                Err(_) => "Frameling couldn't save that file.".to_string(),
                            },
                            None => String::new(),
                        };
                        let _ = tx.send(msg);
                        ctx2.request_repaint();
                    });
                    self.pick = Some(Pick::Save(rx));
                }
                Job::ImportWorkspace => {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let ctx2 = ctx.clone();
                    std::thread::spawn(move || {
                        let got = match crate::app::files::picker::Picker::new().set_title("Add a workspace from a file").add_filter("Workspace files", &["json"]).pick_file() {
                            Some(p) => {
                                if std::fs::metadata(&p).map(|m| m.len() as usize > MAX_WORKSPACE_BYTES).unwrap_or(false) {
                                    Err("That file is too big to be a workspace.".to_string())
                                } else {
                                    std::fs::read_to_string(&p).map_err(|_| "That file could not be opened.".to_string())
                                }
                            }
                            None => Err(String::new()),
                        };
                        let _ = tx.send(got);
                        ctx2.request_repaint();
                    });
                    self.pick = Some(Pick::Open(rx));
                }
                Job::CopyWorkspace => {
                    let name = self.model.borrow().current_workspace().map(|w| w.name).unwrap_or_else(|| "My workspace".into());
                    if let Some(text) = self.model.borrow_mut().workspace_text(None) {
                        ctx.copy_text(text);
                        Self::say(shell, &format!("Copied {name} as text. Paste it into a message to share it."), Kind::Success, None);
                    }
                }
                Job::PasteWorkspace => {
                    self.paste_wait = true;
                    Self::say(shell, "Press Ctrl+V and the workspace you copied is added to your list.", Kind::Info, None);
                }
            }
        }
    }
}

/// Restart was asked for and Quit is under way: when the window really closes (after any question about unsaved work), `main` opens the
/// program again.
pub static RESTARTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static QUIT_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Called every frame with whether a quit is waiting on something (the question about unsaved work, a save in progress). A restart
/// that was asked for stands only while its quit does: when the quit is dropped (Cancel at the question, or the Save as window shut
/// without saving), the restart is dropped too, so the next time the window closes the program does not start again by itself.
pub fn watch_restart(quit_waiting: bool) {
    use std::sync::atomic::Ordering::SeqCst;
    let asked = RESTARTING.load(SeqCst) || crate::app::perf::report::RESTART.load(SeqCst);
    if !asked {
        QUIT_SEEN.store(false, SeqCst);
    } else if quit_waiting {
        QUIT_SEEN.store(true, SeqCst);
    } else if QUIT_SEEN.swap(false, SeqCst) {
        RESTARTING.store(false, SeqCst);
        crate::app::perf::report::RESTART.store(false, SeqCst);
    }
}

/// More than one drawing was open when the restart was asked for.
pub static MANY_TABS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static REOPEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The drawing to open again after a restart (the saved file the person was in).
pub fn set_reopen(path: Option<String>) {
    if let Ok(mut r) = REOPEN.lock() {
        *r = path;
    }
}

/// The arguments the restarted program gets: the ones this one had, and the open drawing when none was given.
pub fn restart_args(mut args: Vec<std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    let named = args.iter().any(|a| !a.to_string_lossy().starts_with('-'));
    // With several drawings open they all come back (the new run reads the note of what was open), so no one file is named.
    if !named && !MANY_TABS.load(std::sync::atomic::Ordering::SeqCst) {
        if let Some(p) = REOPEN.lock().ok().and_then(|r| r.clone()) {
            args.push(p.into());
        }
    }
    args
}

/// The reference picture commands that need no file: fit, fill and put back to its own size, show or hide them all, and take away the
/// picture set on this frame (`src/reference/commands.ts`). Another picture from a frame on is in `imports/`.
pub fn register_reference(table: &mut CommandTable, store: &Rc<std::cell::RefCell<fl_doc::store::Store>>, hub: &Rc<crate::app::timeline::edit::Hub>) {
    use fl_doc::tl::reference_ops::{any_picture, reference_layer_to_edit};
    let any = {
        let st = store.clone();
        move || st.try_borrow().map(|s| any_picture(s.doc())).unwrap_or(true)
    };
    let target = |s: &fl_doc::store::Store| reference_layer_to_edit(s.doc(), s.ui().active_layer_id.as_deref()).map(|l| fl_doc::jv::s_or_empty(l, "id").to_string());
    for (id, which) in [("reference.fit", 0), ("reference.fill", 1), ("reference.reset", 2)] {
        let (st, hb) = (store.clone(), hub.clone());
        table.register(
            id,
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                let Some(layer) = target(&s) else { return };
                hb.run(&mut s, |ops| match which {
                    0 => ops.fit_picture(&layer, false),
                    1 => ops.fit_picture(&layer, true),
                    _ => ops.reset_picture(&layer),
                });
            })
            .enabled(any.clone()),
        );
    }
    let (st, hb) = (store.clone(), hub.clone());
    table.register(
        "reference.toggleShow",
        Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                hb.run(&mut s, |ops| ops.toggle_reference_pictures());
            }
        })
        .enabled(any.clone()),
    );
    let (st, hb, st2) = (store.clone(), hub.clone(), store.clone());
    table.register(
        "reference.removeFromHere",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let (layer, frame) = (s.ui().active_layer_id.clone(), s.ui().frame);
            let Some(layer) = layer else { return };
            if !hb.run(&mut s, |ops| ops.remove_picture_from(&layer, frame)) {
                hb.say("There is no picture set on this frame.");
            }
        })
        .enabled(move || {
            st2.try_borrow()
                .map(|s| {
                    let shots = fl_doc::doc::find_layer(s.doc(), s.ui().active_layer_id.as_deref()).and_then(|l| l.get("picture")).map(|p| fl_doc::jv::list(p, "shots").to_vec()).unwrap_or_default();
                    shots.len() > 1 && shots.iter().any(|sh| fl_doc::jv::f(sh, "start") == s.ui().frame)
                })
                .unwrap_or(true)
        }),
    );
}

#[cfg(test)]
mod restart_tests {
    use super::*;
    use std::sync::atomic::Ordering::SeqCst;

    #[test]
    fn a_restart_stands_only_while_its_quit_is_waiting() {
        let perf = &crate::app::perf::report::RESTART;
        RESTARTING.store(true, SeqCst);
        perf.store(true, SeqCst);
        // Nothing waiting yet (the quit has not got as far as its question): the restart stays.
        watch_restart(false);
        assert!(RESTARTING.load(SeqCst) && perf.load(SeqCst));
        // The question about unsaved work is up, and still stands.
        watch_restart(true);
        watch_restart(true);
        assert!(RESTARTING.load(SeqCst) && perf.load(SeqCst));
        // Cancel: nothing waits any more, so neither restart does.
        watch_restart(false);
        assert!(!RESTARTING.load(SeqCst) && !perf.load(SeqCst));
        // And a later quit that is not a restart does not start the program again.
        watch_restart(true);
        watch_restart(false);
        assert!(!RESTARTING.load(SeqCst) && !perf.load(SeqCst));
    }
}

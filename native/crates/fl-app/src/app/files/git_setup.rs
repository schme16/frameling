//! **Set this folder up for git** (File menu): tells the git folder a drawing is saved in to use Frameling for drawings, so
//! `git diff` shows what changed in one, `git merge` joins two people's edits, and a small edit is kept small (`git_cli.rs`
//! is what git then runs; `docs/git.md` says how it all decides).
//!
//! It is offered once, the first time a drawing is opened or saved in a git folder that is not set up (the `git.setUp`
//! choice, remembered), and a folder whose set-up points at a Frameling that has moved is pointed at this one. Looking at a
//! folder runs `git`, so it happens off the window's thread. Nothing here touches a drawing.

use crate::app::ask::{Action, Kind, Request, ToastOpts};
use crate::app::shell::commands::Handler;
use crate::app::shell::Shell;
use fl_doc::choices::Choices;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

pub const HELP: &str = "frameling-and-git";
pub const CHOICE: &str = "git.setUp";
/// The line that sends drawings Frameling's way. `-text` keeps git from ever touching line ends inside one.
pub const ATTRIBUTES: &str = "*.frameling diff=frameling merge=frameling filter=frameling -text";
/// Where a folder remembers it was told that undo steps saved in a file go into git too.
const SAID_STEPS: &str = "frameling.saidundosteps";

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Git could not be run.
    NoGit,
    /// The drawing's folder is not under git.
    NoRepo,
    NotSetUp(PathBuf),
    /// Drawings here already go through somebody else's filter (Git LFS): not ours to change.
    Theirs,
    /// Set up, but for a Frameling that is not where it was.
    Moved(PathBuf),
    SetUp(PathBuf),
}

/// What a look at a drawing's folder found.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub status: Status,
    pub said_steps: bool,
}

/// What setting up did to `.gitattributes`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wrote {
    /// Our line went in (or took the place of a plain `*.frameling binary`).
    Line,
    /// A line for Frameling was there already, and was left as it is.
    Nothing,
    /// Drawings already go through somebody else's filter (Git LFS): left alone.
    Theirs,
}

/// The git folder a file is in: the nearest folder above it with a `.git`.
pub fn repo_of(file: &Path) -> Option<PathBuf> {
    file.parent()?.ancestors().find(|d| d.join(".git").exists()).map(Path::to_path_buf)
}

/// This Frameling, as git should run it: the AppImage when it is one (the program inside moves every time it starts).
pub fn program() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()).or_else(|| std::env::current_exe().ok())
}

/// The line git runs: the program in quotes with forward slashes (git hands it to a shell, on Windows too), then the flag.
pub fn command_line(program: &Path, flag: &str) -> String {
    let mut quoted = String::new();
    for c in program.to_string_lossy().replace('\\', "/").chars() {
        if matches!(c, '"' | '$' | '`') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    format!("\"{quoted}\" {flag}")
}

/// The program a line made by `command_line` runs.
pub fn program_in(line: &str) -> Option<PathBuf> {
    let rest = line.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(PathBuf::from(out)),
            '\\' => out.push(chars.next()?),
            c => out.push(c),
        }
    }
    None
}

fn names_drawings(line: &str) -> bool {
    line.split_whitespace().next() == Some("*.frameling")
}

/// `.gitattributes` with the line for drawings in it, or why it is left as it is.
pub fn attributes_with(text: &str) -> Result<String, Wrote> {
    for line in text.lines().filter(|l| names_drawings(l)) {
        if line.contains("merge=frameling") || line.contains("diff=frameling") {
            return Err(Wrote::Nothing);
        }
        if line.contains("filter=") {
            return Err(Wrote::Theirs);
        }
    }
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out: Vec<&str> = Vec::new();
    let mut placed = false;
    for line in text.lines() {
        if !names_drawings(line) {
            out.push(line);
        } else if !std::mem::replace(&mut placed, true) {
            out.push(ATTRIBUTES);
        }
    }
    if !placed {
        out.push(ATTRIBUTES);
    }
    Ok(out.join(end) + end)
}

fn git(repo: &Path) -> Command {
    let mut c = Command::new("git");
    c.arg("-C").arg(repo).env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// A setting of the folder's own. `Err` when git could not be run at all.
fn config_get(repo: &Path, key: &str) -> Result<Option<String>, ()> {
    let out = git(repo).args(["config", "--local", "--get", key]).output().map_err(|_| ())?;
    Ok(out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()))
}

fn config_set(repo: &Path, key: &str, value: &str) -> Result<(), String> {
    match git(repo).args(["config", "--local", key, value]).output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        Err(_) => Err("Git could not be run.".into()),
    }
}

/// Looks at the folder a drawing is saved in. Runs git: not for the window's thread.
pub fn look(file: &Path) -> Look {
    let Some(repo) = repo_of(file) else { return Look { status: Status::NoRepo, said_steps: false } };
    let Ok(driver) = config_get(&repo, "merge.frameling.driver") else { return Look { status: Status::NoGit, said_steps: false } };
    let said_steps = config_get(&repo, SAID_STEPS).ok().flatten().as_deref() == Some("true");
    let attributes = std::fs::read_to_string(repo.join(".gitattributes")).unwrap_or_default();
    let ours = attributes_with(&attributes);
    let status = match driver {
        _ if ours == Err(Wrote::Theirs) => Status::Theirs,
        Some(line) if ours == Err(Wrote::Nothing) => {
            if program_in(&line).is_some_and(|p| p.exists()) {
                Status::SetUp(repo)
            } else {
                Status::Moved(repo)
            }
        }
        _ => Status::NotSetUp(repo),
    };
    Look { status, said_steps }
}

/// Sets the folder up: its own git settings point at `program`, and `.gitattributes` sends drawings that way.
pub fn set_up(repo: &Path, program: &Path) -> Result<Wrote, String> {
    let settings = [
        ("diff.frameling.textconv", command_line(program, "--git-text")),
        ("diff.frameling.cachetextconv", "true".to_string()),
        ("merge.frameling.name", "Frameling drawings".to_string()),
        ("merge.frameling.driver", command_line(program, "--git-merge %O %A %B %P")),
        ("filter.frameling.clean", command_line(program, "--git-clean")),
        ("filter.frameling.smudge", command_line(program, "--git-smudge")),
    ];
    for (key, value) in &settings {
        config_set(repo, key, value)?;
    }
    let file = repo.join(".gitattributes");
    match attributes_with(&std::fs::read_to_string(&file).unwrap_or_default()) {
        Ok(text) => std::fs::write(&file, text).map(|_| Wrote::Line).map_err(|e| format!("The folder's .gitattributes could not be written: {e}")),
        Err(left) => Ok(left),
    }
}

/// Why the command can't run for this drawing, or None when it can.
pub fn why_not(path: Option<&str>, look: Option<&Look>) -> Option<String> {
    if path.is_none() {
        return Some("Save the drawing first: the folder it is saved in is the one that gets set up.".into());
    }
    match look.map(|l| &l.status) {
        None => Some("Still looking at the folder this drawing is in.".into()),
        Some(Status::NoGit) => Some("Git isn't on this computer, or Frameling can't find it.".into()),
        Some(Status::NoRepo) => Some("The folder this drawing is in isn't kept in git yet. Run git init there first.".into()),
        Some(Status::Theirs) => Some("Drawings in this folder already go through another git filter (Git LFS, say), so git won't use Frameling for them.".into()),
        Some(_) => None,
    }
}

/// What to say once a folder is set up.
fn said(wrote: Wrote, why: Why) -> String {
    match (why, wrote) {
        (Why::Moved, _) => "This folder's git set-up pointed at a Frameling that isn't there any more. It points at this one now.".into(),
        (_, Wrote::Line) => "This folder is set up for git. Commit .gitattributes so everyone who works here gets it, and any drawings git now lists as changed: it keeps them a new way, nothing in them is different.".into(),
        (_, Wrote::Theirs) => "Drawings in this folder already go through another git filter (Git LFS, say), so .gitattributes is left as it was.".into(),
        (Why::Asked, Wrote::Nothing) => "This folder is set up for git, and points at this Frameling.".into(),
        (Why::Offered, Wrote::Nothing) => "This folder is set up for git.".into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Why {
    /// The command.
    Asked,
    /// The once-asked offer, or its remembered yes.
    Offered,
    Moved,
}

#[derive(Default)]
struct State {
    path: Option<String>,
    look: Option<Look>,
}

pub struct GitSetup {
    /// What is known about the drawing in front, shared with the command.
    state: Rc<RefCell<State>>,
    /// The command was run.
    asked: Rc<Cell<bool>>,
    /// The offer's answer, when it comes.
    answer: Rc<RefCell<Option<String>>>,
    looking: Option<(String, Receiver<Look>)>,
    working: Option<(Why, Receiver<Result<(PathBuf, Wrote), String>>)>,
    /// Folders the offer was made for since Frameling started.
    offered: HashSet<PathBuf>,
    /// The offer waits here while another question is up.
    to_offer: bool,
    /// A save has just finished: look again, and the note about undo steps may be due.
    saved: bool,
    after_save: bool,
    /// A picture, a measuring run or a test: no offers, no notes. The command still works.
    pub quiet: Cell<bool>,
}

impl GitSetup {
    pub fn new() -> GitSetup {
        GitSetup { state: Rc::default(), asked: Rc::default(), answer: Rc::default(), looking: None, working: None, offered: HashSet::new(), to_offer: false, saved: false, after_save: false, quiet: Cell::new(cfg!(test)) }
    }

    pub fn register(&self, shell: &mut Shell) {
        let (asked, can, why) = (self.asked.clone(), self.state.clone(), self.state.clone());
        shell.commands.register(
            "file.gitSetUp",
            Handler::new(move || asked.set(true))
                .enabled(move || {
                    let s = can.borrow();
                    why_not(s.path.as_deref(), s.look.as_ref()).is_none()
                })
                .reason(move || {
                    let s = why.borrow();
                    why_not(s.path.as_deref(), s.look.as_ref())
                }),
        );
    }

    /// A save finished.
    pub fn saved(&mut self) {
        self.saved = true;
    }

    fn start_look(&mut self, path: &str, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let (file, ctx) = (PathBuf::from(path), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(look(&file));
            ctx.request_repaint();
        });
        self.looking = Some((path.to_string(), rx));
    }

    fn start_set_up(&mut self, repo: PathBuf, why: Why, ctx: &egui::Context) {
        let Some(program) = program() else { return };
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(set_up(&repo, &program).map(|w| (repo, w)));
            ctx.request_repaint();
        });
        self.working = Some((why, rx));
    }

    /// Once a frame: `path` is where the drawing in front is saved, `has_steps` whether it has undo steps to save, `free`
    /// that no other question or window is up.
    pub fn frame(&mut self, path: Option<&str>, has_steps: bool, free: bool, choices: &Choices, shell: &mut Shell, ctx: &egui::Context) {
        let quiet = self.quiet.get();
        // Another drawing in front, or this one saved somewhere new: look at its folder.
        let moved = self.state.borrow().path.as_deref() != path;
        if moved {
            let mut s = self.state.borrow_mut();
            s.path = path.map(str::to_string);
            s.look = None;
            self.to_offer = false;
        }
        let saved = std::mem::take(&mut self.saved);
        if let Some(p) = path.filter(|_| (moved || saved) && !(quiet && cfg!(test))) {
            self.after_save = saved;
            self.start_look(p, ctx);
        }
        if let Some((for_path, rx)) = &self.looking {
            match rx.try_recv() {
                Ok(found) => {
                    let mine = path == Some(for_path.as_str());
                    self.looking = None;
                    if mine {
                        self.state.borrow_mut().look = Some(found.clone());
                        if !quiet {
                            self.found(&found, has_steps, choices, shell, ctx);
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => self.looking = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        // One question at a time: the offer waits for whatever else is being asked.
        if self.to_offer && free {
            self.to_offer = false;
            let (answer, wake) = (self.answer.clone(), ctx.clone());
            let _ = choices.choose(CHOICE, move |v| {
                *answer.borrow_mut() = Some(v);
                wake.request_repaint();
            });
        }
        let repo = match self.state.borrow().look.as_ref().map(|l| l.status.clone()) {
            Some(Status::NotSetUp(r) | Status::Moved(r) | Status::SetUp(r)) => Some(r),
            _ => None,
        };
        if self.answer.borrow_mut().take().as_deref() == Some("yes") && self.working.is_none() {
            if let Some(r) = repo.clone() {
                self.start_set_up(r, Why::Offered, ctx);
            }
        }
        if self.asked.take() && self.working.is_none() {
            if let Some(r) = repo {
                self.start_set_up(r, Why::Asked, ctx);
            }
        }
        if let Some((why, rx)) = &self.working {
            let why = *why;
            match rx.try_recv() {
                Ok(Ok((repo, wrote))) => {
                    self.working = None;
                    let asks = shell.asks.clone();
                    let how = Action::new("How it works", move || asks.request(Request::Help { topic: HELP.into(), anchor: None }));
                    shell.asks.toast(&said(wrote, why), ToastOpts { kind: Some(Kind::Success), action: Some(how), duration_ms: Some(12_000), ..Default::default() });
                    let mut s = self.state.borrow_mut();
                    if let Some(l) = s.look.as_mut() {
                        l.status = Status::SetUp(repo);
                    }
                }
                Ok(Err(e)) => {
                    self.working = None;
                    shell.asks.toast(&format!("This folder could not be set up for git. {e}"), ToastOpts { kind: Some(Kind::Error), ..Default::default() });
                }
                Err(TryRecvError::Disconnected) => self.working = None,
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    /// A look came back for the drawing in front: the offer, the quiet fix, the note about undo steps.
    fn found(&mut self, found: &Look, has_steps: bool, choices: &Choices, shell: &mut Shell, ctx: &egui::Context) {
        match &found.status {
            Status::NotSetUp(repo) if self.offered.insert(repo.clone()) => self.to_offer = true,
            Status::Moved(repo) if self.working.is_none() => self.start_set_up(repo.clone(), Why::Moved, ctx),
            _ => {}
        }
        let repo = match &found.status {
            Status::NotSetUp(r) | Status::Moved(r) | Status::SetUp(r) => r.clone(),
            _ => return,
        };
        // Said once for each folder: the folder's own git settings remember it.
        if std::mem::take(&mut self.after_save) && has_steps && !found.said_steps && choices.remembered_choice("save.history").as_deref() == Some("keep") {
            let again = choices.clone();
            let change = Action::new("Change", move || again.ask_again("save.history", None, None, |_| {}));
            shell.asks.toast("Your Undo steps are saved inside this file, so they go into git with it, and anything you drew and took out can be found there.", ToastOpts { action: Some(change), duration_ms: Some(12_000), ..Default::default() });
            std::thread::spawn(move || {
                let _ = config_set(&repo, SAID_STEPS, "true");
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_for_drawings_goes_in_once_and_other_filters_are_left_alone() {
        assert_eq!(attributes_with(""), Ok(format!("{ATTRIBUTES}\n")));
        assert_eq!(attributes_with("*.png binary\n"), Ok(format!("*.png binary\n{ATTRIBUTES}\n")));
        // A plain "it's binary" line gives way, where it was, and Windows line ends are kept.
        assert_eq!(attributes_with("*.png binary\r\n*.frameling binary\r\n*.gif binary\r\n"), Ok(format!("*.png binary\r\n{ATTRIBUTES}\r\n*.gif binary\r\n")));
        // Ours already, in whatever form the folder chose (no filter, say): left as it is.
        assert_eq!(attributes_with(&format!("{ATTRIBUTES}\n")), Err(Wrote::Nothing));
        assert_eq!(attributes_with("*.frameling diff=frameling merge=frameling -text\n"), Err(Wrote::Nothing));
        assert_eq!(attributes_with("*.frameling diff=frameling -merge -text\n"), Err(Wrote::Nothing));
        // Git LFS has the drawings: not ours to change.
        assert_eq!(attributes_with("*.frameling filter=lfs diff=lfs merge=lfs -text\n"), Err(Wrote::Theirs));
        // Somebody else's pattern is not ours.
        assert!(attributes_with("art/*.frameling binary\n").unwrap().ends_with(&format!("{ATTRIBUTES}\n")));
    }

    #[test]
    fn the_line_git_runs_survives_spaces_windows_paths_and_odd_names() {
        assert_eq!(command_line(Path::new("/opt/My Apps/frameling"), "--git-text"), "\"/opt/My Apps/frameling\" --git-text");
        assert_eq!(command_line(Path::new("C:\\Program Files\\Frameling\\frameling.exe"), "--git-clean"), "\"C:/Program Files/Frameling/frameling.exe\" --git-clean");
        for p in ["/opt/My Apps/frameling", "/home/a\"b/$HOME/fr`x`", "C:/Program Files/Frameling/frameling.exe"] {
            assert_eq!(program_in(&command_line(Path::new(p), "--git-merge %O %A %B %P")), Some(PathBuf::from(p)), "{p}");
        }
        assert_eq!(program_in("frameling --git-text"), None);
    }

    #[test]
    fn the_command_says_why_it_cannot_run() {
        let look = |status| Look { status, said_steps: false };
        assert!(why_not(None, None).unwrap().starts_with("Save the drawing first"));
        assert!(why_not(Some("/a/b.frameling"), None).unwrap().contains("looking"));
        assert!(why_not(Some("/a/b.frameling"), Some(&look(Status::NoRepo))).unwrap().contains("git init"));
        assert!(why_not(Some("/a/b.frameling"), Some(&look(Status::NoGit))).is_some());
        assert!(why_not(Some("/a/b.frameling"), Some(&look(Status::Theirs))).unwrap().contains("another git filter"));
        for s in [Status::NotSetUp("/a".into()), Status::Moved("/a".into()), Status::SetUp("/a".into())] {
            assert_eq!(why_not(Some("/a/b.frameling"), Some(&look(s))), None);
        }
    }

    #[test]
    fn a_real_folder_is_looked_at_set_up_and_found_set_up() {
        if Command::new("git").arg("--version").output().is_err() {
            return eprintln!("skipped: no git here");
        }
        let dir = std::env::temp_dir().join(format!("fl-git-setup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("art/heroes")).unwrap();
        let file = dir.join("art/heroes/pip.frameling");
        assert_eq!(look(&file).status, Status::NoRepo);
        assert!(Command::new("git").arg("-C").arg(&dir).args(["init", "-q"]).status().unwrap().success());
        assert_eq!(repo_of(&file), Some(dir.clone()));
        assert_eq!(look(&file), Look { status: Status::NotSetUp(dir.clone()), said_steps: false });
        // Set up for a program that is there (this test's own), then found set up, and a second go changes nothing.
        let me = std::env::current_exe().unwrap();
        assert_eq!(set_up(&dir, &me), Ok(Wrote::Line));
        assert_eq!(std::fs::read_to_string(dir.join(".gitattributes")).unwrap(), format!("{ATTRIBUTES}\n"));
        assert_eq!(look(&file).status, Status::SetUp(dir.clone()));
        assert_eq!(set_up(&dir, &me), Ok(Wrote::Nothing));
        assert_eq!(config_get(&dir, "filter.frameling.clean"), Ok(Some(command_line(&me, "--git-clean"))));
        assert_eq!(config_get(&dir, "diff.frameling.cachetextconv"), Ok(Some("true".into())));
        // For a Frameling that has gone, it has moved.
        set_up(&dir, Path::new("/no/such/place/frameling")).unwrap();
        assert_eq!(look(&file).status, Status::Moved(dir.clone()));
        // Drawings that go through Git LFS are not ours.
        std::fs::write(dir.join(".gitattributes"), "*.frameling filter=lfs diff=lfs merge=lfs -text\n").unwrap();
        assert_eq!(look(&file).status, Status::Theirs);
        // What the folder was told is remembered by the folder.
        config_set(&dir, SAID_STEPS, "true").unwrap();
        assert!(look(&file).said_steps);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

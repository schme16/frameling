//! The command handler table. The registry says what commands exist (all of today's, as data); this table says which of them
//! the native app can do yet, and how. Later waves register theirs here (`shell.commands.register("edit.undo", ...)`), and
//! a command with none shows greyed, with a note saying so.
//!
//! A handler is plain closures with no arguments, as a registry command's `run` is: whoever registers one keeps hold of what it
//! needs (`Rc<RefCell<..>>` for the canvas, say). They run between frames, never while the screen is being drawn, so a handler
//! may change anything.

use std::collections::HashMap;
use std::rc::Rc;

/// What a greyed-out command with no handler says. Every command of the registry has one, so this is only for a command that is
/// taken away while the app runs (a plugin's, once the plugin is stopped).
pub const NO_HANDLER: &str = "This can't be used right now";

#[derive(Clone)]
pub struct Handler {
    pub run: Rc<dyn Fn()>,
    /// Grey out when this says no (the way `Command.enabled` does).
    pub enabled: Option<Rc<dyn Fn() -> bool>>,
    /// Shows a tick in menus when this says yes.
    pub checked: Option<Rc<dyn Fn() -> bool>>,
    /// What would turn it on, asked only while `enabled` says no.
    pub reason: Option<Rc<dyn Fn() -> Option<String>>>,
    /// The words to show in menus and the palette in place of the command's label (Undo says which step: "Undo Draw stroke").
    pub label: Option<Rc<dyn Fn() -> Option<String>>>,
    /// A held key runs it again and again (stepping frames, zooming). Off, a held key runs it once.
    pub repeats: bool,
    /// Asked for every press of its key, with whether it is a repeat of a held one: yes drops it (Undo held down stops at the last corner of a shape, not on into the drawing).
    pub swallows: Option<Rc<dyn Fn(bool) -> bool>>,
}

impl Handler {
    pub fn new(run: impl Fn() + 'static) -> Handler {
        Handler { run: Rc::new(run), enabled: None, checked: None, reason: None, label: None, repeats: false, swallows: None }
    }
    pub fn enabled(mut self, f: impl Fn() -> bool + 'static) -> Handler {
        self.enabled = Some(Rc::new(f));
        self
    }
    pub fn checked(mut self, f: impl Fn() -> bool + 'static) -> Handler {
        self.checked = Some(Rc::new(f));
        self
    }
    pub fn repeats(mut self) -> Handler {
        self.repeats = true;
        self
    }
    pub fn swallows_repeat(mut self, f: impl Fn(bool) -> bool + 'static) -> Handler {
        self.swallows = Some(Rc::new(f));
        self
    }
    pub fn label(mut self, f: impl Fn() -> Option<String> + 'static) -> Handler {
        self.label = Some(Rc::new(f));
        self
    }
    pub fn reason(mut self, f: impl Fn() -> Option<String> + 'static) -> Handler {
        self.reason = Some(Rc::new(f));
        self
    }
}

/// What the shell does itself, with the handlers outside it can't reach (it owns the palette, the theme and the look).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Builtin {
    TogglePalette,
    ToggleTheme,
    NextTheme,
    /// Copies the theme in use and opens it in the theme editor.
    MakeTheme,
    ToggleLook,
    /// Opens Preferences (the Preferences command), or Preferences with the search box ready (Search settings).
    OpenPrefs,
    SearchSettings,
    /// Preferences on the Pen and tablet page, or the Performance page.
    OpenPrefsAt(&'static str),
    /// The Help command (F1): the topic for what the pointer is over, or the contents.
    Help,
    /// Flips one preference and says so (`pref_cmds`).
    Pref(super::pref_cmds::PrefCmd),
}

#[derive(Clone)]
pub enum Action {
    Builtin(Builtin),
    Handler(Handler),
}

#[derive(Default)]
pub struct CommandTable {
    map: HashMap<String, Action>,
    /// Ids a second registration replaced, so a part that registers what another already does is found (see `registered_twice`).
    twice: Vec<String>,
}

impl CommandTable {
    /// The table with what the shell itself can do.
    pub fn with_builtins() -> CommandTable {
        let mut t = CommandTable::default();
        for (id, b) in [("view.commandPalette", Builtin::TogglePalette), ("view.toggleTheme", Builtin::ToggleTheme), ("view.nextTheme", Builtin::NextTheme), ("view.makeTheme", Builtin::MakeTheme), ("view.toggleLook", Builtin::ToggleLook), ("view.preferences", Builtin::OpenPrefs), ("view.searchSettings", Builtin::SearchSettings), ("view.penTablet", Builtin::OpenPrefsAt("pen")), ("tablet.learn", Builtin::OpenPrefsAt("pen")), ("help.shortcuts", Builtin::OpenPrefsAt("keyboard")), ("view.themes", Builtin::OpenPrefsAt("themes")), ("view.changeMenus", Builtin::OpenPrefsAt("menus")), ("view.manageWorkspaces", Builtin::OpenPrefsAt("workspaces")), ("view.features", Builtin::OpenPrefsAt("features")), ("view.performance", Builtin::OpenPrefsAt("performance")), ("brush.grainSize", Builtin::OpenPrefsAt("performance")), ("help.contents", Builtin::Help)] {
            t.map.insert(id.into(), Action::Builtin(b));
        }
        for (id, p) in super::pref_cmds::all() {
            t.map.insert(id, Action::Builtin(Builtin::Pref(p)));
        }
        t
    }

    /// Adds (or replaces) the handler for a command id.
    pub fn register(&mut self, id: &str, h: Handler) {
        if matches!(self.map.get(id), Some(Action::Handler(_))) {
            self.twice.push(id.to_string());
        }
        self.map.insert(id.into(), Action::Handler(h));
    }

    /// The ids registered more than once, where the last one won without a word. Should be empty: each command has one home.
    pub fn registered_twice(&self) -> &[String] {
        &self.twice
    }

    pub fn unregister(&mut self, id: &str) {
        self.map.remove(id);
    }

    pub fn get(&self, id: &str) -> Option<&Action> {
        self.map.get(id)
    }

    /// Does the native app do this command yet?
    pub fn has(&self, id: &str) -> bool {
        self.map.contains_key(id)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// What the shell needs to know about the app to say whether a command can run now. The app updates it as things change.
#[derive(Clone, Debug)]
pub struct Env {
    /// The drawing is an animation (`doc.animated`). On a still, commands that only mean something with frames are greyed.
    pub animated: bool,
    /// The kind of the layer that is picked, which decides which tools work.
    pub layer_kind: Option<String>,
    /// The audience features are on (they stop being held back in the palette).
    pub audience_on: bool,
    /// The pointer is over the drawing, which is where a bare Tab is a shortcut.
    pub pointer_over_canvas: bool,
    /// A line you pull (a splitter, a window's grip) has the keyboard, so the arrows, Home, End and Enter are its own.
    pub focus_moving: bool,
    /// The tool in hand wants an Enter (an open pen line, a shape it just closed).
    pub tool_takes_enter: bool,
    /// A tool has something open that Enter finishes (a lasso, a pen path), so a bare Enter is the tool's and does not play the animation.
    pub tool_holds_enter: bool,
    /// One of the file side's questions or sheets is up (a question about a brush, Save changes, the New sheet). It takes the keys:
    /// Escape closes it, and no shortcut runs behind it (Escape must not also let go of the selection).
    pub modal_up: bool,
    /// What the greyed rows' sentences look at (inside a symbol, how many shapes are picked...), filled in each frame.
    pub reasons: super::reasons::ReasonCx,
}

impl Default for Env {
    fn default() -> Env {
        // A new drawing is a still picture, which is what Frameling opens to.
        Env { animated: false, layer_kind: None, audience_on: false, pointer_over_canvas: false, focus_moving: false, tool_takes_enter: false, tool_holds_enter: false, modal_up: false, reasons: Default::default() }
    }
}

impl Env {
    /// `toolEnabled`: a tool works when no layer is picked or its kind is on the tool's list.
    pub fn tool_enabled(&self, layers: &[String]) -> bool {
        match &self.layer_kind {
            None => true,
            Some(k) => layers.contains(k),
        }
    }
}

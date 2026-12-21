//! The shell: what makes the window Frameling's before there is any drawing in it. The themes and the look, the fonts and icons,
//! the menu bar, the command palette and the keyboard, all driven from the registry (every command, as data) and the command
//! handler table (which of them the native app does yet).
//!
//! How the pieces plug into the app (`main.rs`):
//!
//! ```ignore
//! let mut shell = Shell::new(&cc.egui_ctx);
//! shell.commands.register("edit.undo", Handler::new(move || ...).enabled(move || ...)); // a feature registers what it does
//! // every frame:
//! shell.begin(ctx);                       // keys into commands, queued commands run, the theme is applied
//! shell.top_bar(ui);                      // the brand and the menu names
//! shell.overlays(ctx);                    // the open menu, the palette, a note
//! ```
//!
//! Commands run between frames, never in the middle of drawing one, so a handler may change anything.

// A toolkit the later waves draw on (help search uses the matcher, a prefs page the themes): not all of it is used yet.
#![allow(dead_code)]

pub mod commands;
pub mod data;
pub mod fonts;
pub mod frost;
pub mod hover_intent;
pub mod icons;
pub mod keyboard;
pub mod localecmp;
pub mod matcher;
pub mod menu_edits;
pub mod menu_fold;
pub mod contrast;
pub mod electron_import;
pub mod menu_ui;
pub mod menus;
pub mod palette;
pub mod palette_ui;
pub mod pref_cmds;
pub mod prefs;
pub mod place;
pub mod reasons;
pub mod popup;
pub mod switcher;
pub mod pointer;
pub mod theme;
pub mod theme_model;
pub mod tip;
pub mod widgets;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use egui::{Color32, Context, Event, Frame, Key, Margin, Sense, TextureHandle, TextureOptions, Ui, vec2};
use fl_doc::keys::{self, KeyEvent, Overrides};
use fl_doc::registry::{Command, Registry};

#[allow(unused_imports)]
pub use commands::{Action, Builtin, CommandTable, Env, Handler, NO_HANDLER};
use icons::Icons;
use keyboard::{KeyCx, Keymap};
use menus::{MenuData, MenuItem, ResolveCtx};
use palette::{Hit, Item, RankCtx};
use prefs::{ModePref, Prefs};
use crate::app::prefs::pages::Page as PrefsPage;
use crate::app::prefs::palette_link::Slot;
use crate::app::prefs::window::{Model as PrefsModel, Window as PrefsWindow};
use theme::{Look, Mode, Palette, Themes};

/// What a greyed command that needs frames says (`ADD_ANIMATION_FIRST`).
pub const ADD_ANIMATION_FIRST: &str = "This drawing has no animation yet. Add animation first, from the Animate menu or by searching \"animation\".";

/// Does this command change the layers, the frames or the artboards, or make something new of the whole drawing? What is still being moved
/// or typed has to be down first, or it would be lost with no way to bring it back.
pub fn needs_landing(id: &str) -> bool {
    const GROUPS: [&str; 15] = ["layers.", "timeline.", "artboards.", "animation.", "symbols.", "tween.", "motion.", "effects.", "convert.", "camera.", "rig.", "repeat.", "trim.", "document.", "flow."];
    const ONES: [&str; 12] = ["pixel.changeWay", "pixel.makeItMove", "pixel.framesToBoards", "pixel.boardsToFrames", "pixel.shareLayers", "pixel.unshareLayers", "pixel.rotate", "colors.recolourAll", "colors.recolourLayer", "colors.recolourFrame", "text.toShapes", "file.save"];
    GROUPS.iter().any(|g| id.starts_with(g)) || ONES.contains(&id)
}

/// What Copy and Cut leave on the computer's clipboard, so that Ctrl+V reaches the app (see `run_now`).
pub const CLIPBOARD_NOTE: &str = "Frameling shapes";

pub struct Shell {
    pub registry: Registry,
    /// Which commands the native app does yet. Features register theirs here.
    pub commands: CommandTable,
    /// What the shell needs to know about the app now (a still drawing or an animation, the picked layer's kind).
    pub env: Env,
    pub prefs: Prefs,
    themes: Themes,
    menu_data: MenuData,
    dynamic: HashSet<String>,
    icons: Icons,
    logo: Option<TextureHandle>,
    pal: Palette,
    applied: Option<(String, Look, u64)>,
    system_mode: Option<Mode>,
    keymap: Keymap,
    overrides: Overrides,
    keymap_for: (String, Overrides),
    /// The menus as the bar shows them, rebuilt when what decides them changes.
    resolved: Vec<(menus::MenuDef, Vec<MenuItem>)>,
    resolved_for: Option<(bool, usize)>,
    /// The kind of layer you're on (vector, pixel, tilemap), set each frame: where tools share a key (V is Select for every kind of
    /// layer), the key takes the one for this layer.
    pub key_layer: Option<String>,
    menu: menu_ui::State,
    bar_rects: Vec<egui::Rect>,
    /// The blur behind the palette and the question sheet.
    frost: frost::Frost,
    /// The menus as Frameling comes with them, before the person's changes (`menu_data` holds them laid over).
    base_menus: (Vec<menus::MenuDef>, std::collections::HashMap<String, menus::SubmenuDef>),
    /// The menu changes for this workspace (the dock keeps them with the workspace), and whether they are waiting to be saved there.
    pub menu_edits: menu_edits::MenuEdits,
    pub menu_edits_dirty: bool,
    /// What the Undo on a menu change's toast asks to go back to, taken up at the next frame.
    menu_undo: std::rc::Rc<std::cell::RefCell<Option<menu_edits::MenuEdits>>>,
    /// The name of the workspace the menu changes belong to (the host keeps it current).
    pub workspace_name: String,
    /// Commands the person took out of every menu, so they don't come back at the bottom of one.
    hidden_in_menus: HashSet<String>,
    /// The More button, when some menus are folded into it.
    more_rect: Option<egui::Rect>,
    palette: palette_ui::State,
    items: Vec<Item>,
    hits: Vec<Hit>,
    /// The palette's list as shown: the ranked hits with a few settings let in between them.
    slots: Vec<Slot>,
    /// The Preferences window, and the remembered answers it holds.
    pub prefs_win: PrefsWindow,
    /// What the Pen and tablet page and the pen path say to each other.
    pub pen_link: crate::app::prefs::pen_page::PenLink,
    /// What the Plugins and Features pages show and ask for (filled and answered by `app/plugins/`).
    pub plugins_link: std::rc::Rc<std::cell::RefCell<crate::app::prefs::plugins_link::PluginsLink>>,
    pub perf_link: crate::app::prefs::perf_page::PerfLink,
    pub snap_link: crate::app::prefs::snap_page::SnapLink,
    pub ws_link: crate::app::prefs::workspaces_page::WsLink,
    /// The workspace list is open from the switcher on the bar, hung from this rectangle.
    ws_list: Option<egui::Rect>,
    ws_list_state: menu_ui::State,
    /// The question sheet and the toasts: what `with_choice` asks and tells with.
    pub asks: crate::app::ask::Queue,
    /// The help window: the topics, the search and the pictures and clips.
    pub help: crate::app::help::Help,
    /// The interface size the window was last given.
    zoom: f32,
    queue: Vec<String>,
    /// Pixels being moved, a transform or words being typed are still in the air: a command that changes layers, frames or artboards waits in
    /// `held` until they are put down (`land_then_run`).
    pub loose: bool,
    held: Vec<String>,
    /// The commands that ran, for the quests to notice (`take_ran`).
    ran: Vec<String>,
    /// Quill, for the toasts he stands in.
    pub quill: crate::app::files::quill::Quill,
    space_held: bool,
    /// Where Copy, Cut and Paste go when a part of the window has its own meaning for them (the timeline's keys): the command it wants run
    /// in their place, or None. Asked with `edit.copy`, `edit.cut` or `edit.paste`.
    pub clipboard_route: Option<Rc<dyn Fn(&str) -> Option<&'static str>>>,
    /// The size of the picture Copy last left on the computer's clipboard, to know it again when it is pasted.
    pub copied_picture: Option<[usize; 2]>,
    notice: Option<(String, Instant)>,
    mac: bool,
    save_prefs: bool,
    fallbacks: fonts::Fallbacks,
    persist: bool,
}

impl Shell {
    pub fn new(ctx: &Context) -> Shell {
        // The very first start carries the Electron app's settings over; after that the native files are the truth.
        let prefs = electron_import::first_run().unwrap_or_else(prefs::load);
        Shell::with_prefs(ctx, prefs, true)
    }

    /// A shell with the preferences it is given, and whether it writes them to the settings file when they change (tests don't).
    pub fn with_prefs(ctx: &Context, prefs: Prefs, persist: bool) -> Shell {
        let (registry, choice_defs) = data::load_catalogue();
        let mut themes = Themes::from_json(&serde_json::from_str(data::THEMES).expect("themes.json"));
        themes.sync_custom(&prefs.custom_themes);
        let menu_json: serde_json::Value = serde_json::from_str(data::MENUS).expect("menus.json");
        let mut menu_data = MenuData::from_json(&menu_json);
        menu_data.add_after("View", "view.rulers", "view.toolBar");
        menu_data.add_after("View", "view.toolBar", "view.statusBar");
        menu_data.add_after("View", "view.themes", "view.makeTheme");
        // Quill's house: what the pet learned in the native app, in groups, after the Electron app's entries.
        menu_data.extend_sub("quill", menus::QUILL_NATIVE);
        let base_menus = (menu_data.menus.clone(), menu_data.subs.clone());
        let dynamic: HashSet<String> = menu_json["situations"][0]["dynamic"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
        let icons = Icons::from_json(&serde_json::from_str(data::ICONS).expect("icons.json"));
        fonts::install(ctx);
        ctx.add_plugin(crate::app::controls::one_line::OneLine::default());
        let pal = Palette::from_theme(themes.pick(Mode::Dark, &prefs.dark_theme));
        let logo = load_logo(ctx);
        let keymap = Keymap::build(&registry, &prefs.keymap_set, &prefs.keymap);
        let overrides = Self::layered(&registry, &prefs);
        let keymap_for = (prefs.keymap_set.clone(), prefs.keymap.clone());
        let mut prefs_win = PrefsWindow::new(choice_defs, persist);
        let asks = crate::app::ask::Queue::new(persist);
        asks.install(&prefs_win.choices);
        prefs_win.asks = Some(asks.clone());
        let shell = Shell {
            registry,
            commands: CommandTable::with_builtins(),
            env: Env::default(),
            prefs,
            themes,
            menu_data,
            dynamic,
            icons,
            logo,
            pal,
            applied: None,
            system_mode: None,
            keymap,
            overrides,
            keymap_for,
            resolved: Vec::new(),
            resolved_for: None,
            key_layer: None,
            menu: menu_ui::State::default(),
            bar_rects: Vec::new(),
            more_rect: None,
            frost: frost::Frost::default(),
            base_menus,
            menu_edits: menu_edits::MenuEdits::default(),
            menu_edits_dirty: false,
            menu_undo: Default::default(),
            workspace_name: "this workspace".into(),
            hidden_in_menus: HashSet::new(),
            palette: palette_ui::State::default(),
            items: Vec::new(),
            hits: Vec::new(),
            slots: Vec::new(),
            prefs_win,
            pen_link: Default::default(),
            plugins_link: Default::default(),
            perf_link: Default::default(),
            snap_link: Default::default(),
            ws_link: Default::default(),
            ws_list: None,
            ws_list_state: Default::default(),
            asks,
            help: crate::app::help::Help::new(),
            zoom: 1.0,
            queue: Vec::new(),
            loose: false,
            held: Vec::new(),
            ran: Vec::new(),
            quill: crate::app::files::quill::Quill::new(),
            space_held: false,
            clipboard_route: None,
            copied_picture: None,
            notice: None,
            mac: cfg!(target_os = "macos"),
            save_prefs: false,
            fallbacks: Default::default(),
            persist,
        };
        shell.publish_keys();
        shell
    }

    /// Hands every command's first key to the tooltips (`tip::command_keys`), so a button anywhere can show the key it has.
    fn publish_keys(&self) {
        let map = self.registry.all_commands().iter().filter_map(|c| keys::effective_keys(c.as_ref(), &self.overrides).into_iter().next().map(|k| (c.id.clone(), k))).collect();
        tip::command_keys::publish(map, self.mac);
    }

    fn layered(registry: &Registry, prefs: &Prefs) -> Overrides {
        keys::layered_overrides(&prefs.keymap_set, &registry.all_commands(), &prefs.keymap)
    }

    // ------------------------------------------------------------ what a command is right now

    /// Can this command run now? The native app has to do it, the drawing has to be the kind it works on, and its own rule has to say yes.
    pub fn enabled(&self, c: &Command) -> bool {
        match self.commands.get(&c.id) {
            None => false,
            Some(Action::Builtin(_)) => true,
            Some(Action::Handler(h)) => {
                if !self.env.animated && self.menu_data.animation_kind(c) == menus::AnimationKind::Needs {
                    return false;
                }
                h.enabled.as_ref().is_none_or(|f| f())
            }
        }
    }

    /// What would turn a greyed command on, or that the native app doesn't do it yet.
    pub fn why_not(&self, c: &Command) -> Option<String> {
        match self.commands.get(&c.id) {
            None => Some(NO_HANDLER.to_string()),
            Some(Action::Handler(h)) => {
                if !self.env.animated && self.menu_data.animation_kind(c) == menus::AnimationKind::Needs {
                    return Some(ADD_ANIMATION_FIRST.to_string());
                }
                if self.enabled(c) { None } else { h.reason.as_ref().and_then(|f| f()).or_else(|| reasons::reason_for(&c.id, &self.env.reasons)) }
            }
            _ => None,
        }
    }

    /// The words for a command on screen: its label, or what its handler says now ("Undo Draw stroke").
    pub fn label_of(&self, c: &Command) -> String {
        match self.commands.get(&c.id) {
            Some(Action::Handler(h)) => h.label.as_ref().and_then(|f| f()).unwrap_or_else(|| c.label.clone()),
            _ => c.label.clone(),
        }
    }

    pub fn checked(&self, c: &Command) -> bool {
        match self.commands.get(&c.id) {
            Some(Action::Handler(h)) => h.checked.as_ref().is_some_and(|f| f()),
            Some(Action::Builtin(Builtin::Pref(p))) => p.on(&self.prefs),
            Some(Action::Builtin(_)) | None => false,
        }
    }

    /// The first shortcut of a command in this set, as the key caps are labelled.
    pub fn caps(&self, c: &Command) -> Vec<String> {
        keys::effective_keys(c, &self.overrides).first().map(|k| keys::combo_parts(k, self.mac)).unwrap_or_default()
    }

    /// The keys a command has right now (the preference's own, else its default), as the combos are written.
    pub fn command_keys(&self, c: &Command) -> Vec<String> {
        keys::effective_keys(c, &self.overrides)
    }

    /// Is a dialog, the palette, Preferences or Help in the way (the remote door waits for them to close)?
    pub fn dialog_open(&self) -> bool {
        self.palette.open || self.prefs_win.open || self.help.open || self.asks.has_sheet()
    }

    /// Presses a command the way a key would, between frames (the remote door): Err in plain words when it can't be pressed.
    pub fn press(&mut self, ctx: &Context, id: &str) -> Result<(), String> {
        let Some(c) = self.registry.get_command(id) else { return Err(format!("Frameling has no command \"{}\" a script can press.", id.chars().take(60).collect::<String>())) };
        if !self.enabled(&c) {
            let why = self.why_not(&c).unwrap_or_default();
            return Err(format!("\"{}\" can't run right now{}", c.label, if why.is_empty() { ".".to_string() } else { format!(": {why}") }));
        }
        self.run_now(ctx, id);
        Ok(())
    }

    /// The dock's saved layout (kept in the settings file with the other preferences).
    pub fn dock_pref(&self) -> Option<&serde_json::Value> {
        self.prefs.dock.as_ref()
    }

    /// Sets the dock's layout in the settings and writes the file at the start of the next frame.
    pub fn set_dock_pref(&mut self, dock: serde_json::Value) {
        self.prefs.dock = Some(dock);
        self.save_prefs = true;
    }

    /// Keys pressed in another window of the app (a floating panel): read there and run, the way the main window's are. Call it with
    /// that window's own context, while nothing holds the document.
    pub fn dispatch_keys(&mut self, ctx: &Context) {
        self.read_keys(ctx);
        let todo: Vec<String> = std::mem::take(&mut self.queue);
        for id in todo {
            self.run_now(ctx, &id);
        }
    }

    /// The commands that ran since last asked, oldest first.
    pub fn take_ran(&mut self) -> Vec<String> {
        std::mem::take(&mut self.ran)
    }

    /// Queue a command to run when the frame is done. Does nothing for a greyed one, and says why.
    pub fn request(&mut self, id: &str) {
        self.queue.push(id.to_string());
    }

    fn explain(&mut self, c: &Command) {
        let why = self.why_not(c).unwrap_or_default();
        let msg = if why == NO_HANDLER || why.is_empty() { format!("\"{}\" can't be used right now.", c.label) } else { format!("\"{}\" is greyed out. {}", c.label, why) };
        self.say(msg);
    }

    /// Something outside the shell changed a preference: it is written out with the next frame.
    pub fn prefs_changed(&mut self) {
        self.save_prefs = true;
    }

    /// A short note at the bottom of the window (`toast`).
    pub fn say(&mut self, msg: String) {
        self.notice = Some((msg, Instant::now()));
    }

    /// The commands that waited for what was in the air.
    pub fn has_held(&self) -> bool {
        !self.held.is_empty()
    }

    /// Runs the commands that waited, now that everything is down.
    pub fn run_held(&mut self, ctx: &Context) {
        self.loose = false;
        for id in std::mem::take(&mut self.held) {
            self.run_now(ctx, &id);
        }
    }

    fn run_now(&mut self, ctx: &Context, id: &str) {
        let Some(c) = self.registry.get_command(id) else { return };
        if !self.enabled(&c) {
            self.explain(&c);
            return;
        }
        if self.loose && needs_landing(id) {
            self.held.push(id.to_string());
            ctx.request_repaint();
            return;
        }
        self.ran.push(id.to_string());
        // A harness that types keys (`scripts/keys-test.sh`) reads which commands ran from this line.
        if std::env::var_os("FRAMELING_LOG_COMMANDS").is_some() {
            println!("COMMAND {id}");
        }
        match self.commands.get(id).cloned() {
            Some(Action::Builtin(b)) => self.run_builtin(ctx, b),
            Some(Action::Handler(h)) => (h.run)(),
            None => {}
        }
        // Copying leaves a note on the computer's clipboard too (a picture takes its place when there is one: `Draw::copied`). Ctrl+V only reaches the app when the clipboard holds some text
        // (egui turns it into a Paste event and sends nothing at all when it's empty), so without the note a paste from the keys did
        // nothing after a copy on a clean clipboard.
        if matches!(id, "edit.copy" | "edit.cut" | "timeline.copyKeys" | "timeline.cutKeys") {
            ctx.copy_text(CLIPBOARD_NOTE.to_string());
        }
        ctx.request_repaint();
    }

    fn run_builtin(&mut self, ctx: &Context, b: Builtin) {
        match b {
            Builtin::TogglePalette => self.toggle_palette(),
            Builtin::ToggleTheme => {
                let now = self.mode();
                self.prefs.theme = if now == Mode::Dark { ModePref::Light } else { ModePref::Dark };
                self.save_prefs = true;
            }
            Builtin::NextTheme => {
                let mode = self.mode();
                let cur = if mode == Mode::Dark { self.prefs.dark_theme.clone() } else { self.prefs.light_theme.clone() };
                if let Some(next) = self.themes.next(mode, &cur).map(|t| (t.id.clone(), t.name.clone())) {
                    if mode == Mode::Dark { self.prefs.dark_theme = next.0 } else { self.prefs.light_theme = next.0 }
                    self.say(format!("Theme: {}", next.1));
                    self.save_prefs = true;
                }
            }
            Builtin::MakeTheme => {
                self.close_overlays();
                let mode = self.mode();
                let id = if mode == Mode::Dark { self.prefs.dark_theme.clone() } else { self.prefs.light_theme.clone() };
                match crate::app::prefs::theme_editor::make_copy(&self.themes, &mut self.prefs, &id) {
                    Ok(copy) => {
                        self.save_prefs = true;
                        self.prefs_win.open_at(PrefsPage::Themes, None, None);
                        self.prefs_win.themes_state.open_editor(&copy);
                    }
                    Err(e) => self.say(e),
                }
            }
            Builtin::ToggleLook => {
                self.prefs.look = self.prefs.look.other();
                self.save_prefs = true;
            }
            Builtin::OpenPrefs => {
                self.close_overlays();
                self.prefs_win.open_at(PrefsPage::General, None, None);
            }
            Builtin::OpenPrefsAt(page) => {
                self.close_overlays();
                self.prefs_win.open_at(PrefsPage::from_id(page).unwrap_or(PrefsPage::General), None, None);
            }
            Builtin::Help => {
                let topic = crate::app::help::pointed_topic(ctx, &self.registry);
                self.open_help(topic.as_deref(), None, None);
            }
            Builtin::Pref(p) => {
                let words = p.run(&mut self.prefs);
                self.save_prefs = true;
                if !words.is_empty() {
                    self.say(words);
                }
            }
            Builtin::SearchSettings => {
                self.close_overlays();
                self.prefs_win.open_search();
            }
        }
        let _ = ctx;
    }

    // ------------------------------------------------------------ theme and look

    /// The mode in use: the pick, or the computer's when left on System.
    pub fn mode(&self) -> Mode {
        self.prefs.mode(self.system_mode)
    }

    pub fn look(&self) -> Look {
        self.prefs.look
    }

    /// The pattern the theme scatters round the page, when it has one and Preferences > Textures is on.
    pub fn surround_kind(&self) -> Option<crate::app::canvas::surround::Kind> {
        if !self.prefs.show_textures {
            return None;
        }
        let id = self.theme_in_use();
        let based_on = self.prefs.custom_themes.iter().find(|t| t.id == id).and_then(|t| t.based_on.as_deref());
        crate::app::canvas::surround::kind_for(&id, based_on)
    }

    /// The icons, for a panel that draws its own.
    pub fn icons_mut(&mut self) -> &mut Icons {
        &mut self.icons
    }

    /// What a window that has Quill in it needs: the icons to draw with, him (his sheet loaded), and whether he is turned on.
    pub fn icons_and_quill(&mut self, ctx: &egui::Context) -> (&mut Icons, &crate::app::files::quill::Quill, bool) {
        self.quill.ensure(ctx);
        (&mut self.icons, &self.quill, self.prefs.show_quill)
    }

    pub fn palette(&self) -> &Palette {
        &self.pal
    }

    /// Picks a mode, a theme and a look straight away (for a harness or a prefs page).
    pub fn set_look(&mut self, mode: ModePref, look: Look) {
        self.prefs.theme = mode;
        self.prefs.look = look;
        self.save_prefs = true;
    }

    pub fn themes(&self) -> &Themes {
        &self.themes
    }

    /// The theme in use: the one being made while the Themes page is on it (so the whole app shows it as it changes), else the pick for the mode.
    fn theme_in_use(&self) -> String {
        if let Some(id) = self.prefs_win.editing_theme() {
            if self.themes.get(id).is_some() {
                return id.to_string();
            }
        }
        let mode = self.mode();
        let wanted = if mode == Mode::Dark { &self.prefs.dark_theme } else { &self.prefs.light_theme };
        self.themes.pick(mode, wanted).id.clone()
    }

    fn apply_theme(&mut self, ctx: &Context) {
        self.themes.sync_custom(&self.prefs.custom_themes);
        let id = self.theme_in_use();
        let key = (id.clone(), self.prefs.look, self.themes.custom_gen);
        if self.applied.as_ref() == Some(&key) {
            return;
        }
        let theme = self.themes.get(&id).cloned().expect("a theme");
        self.pal = Palette::from_theme(&theme);
        theme::apply(ctx, &self.pal, self.prefs.look);
        self.applied = Some(key);
        ctx.request_repaint();
    }

    // ------------------------------------------------------------ every frame

    /// Adds what only the native app has (the Timers panel, the Jumble tool, the tablet page's command): its commands, panel, tool and help
    /// topics, its remembered answers and its icons. The registry stays today's until this is called, so what is held to today's stays held.
    pub fn add_native_features(&mut self) {
        crate::app::extras::add(&self.registry);
        for d in crate::app::extras::choices() {
            self.prefs_win.choices.register_choice(d.clone());
            self.prefs_win.add_def(d);
        }
        self.icons.add_native();
        self.keymap = Keymap::build(&self.registry, &self.prefs.keymap_set, &self.prefs.keymap);
        self.overrides = Self::layered(&self.registry, &self.prefs);
        self.publish_keys();
    }

    /// The start of a frame: the keys, the commands they and the menus asked for, and the theme.
    pub fn begin(&mut self, ctx: &Context) {
        // Tests run without the computer's fonts looked up.
        if !cfg!(test) {
            self.fallbacks.poll(ctx);
        }
        self.take_menu_undo();
        self.system_mode = ctx.system_theme().map(|t| if t == egui::Theme::Light { Mode::Light } else { Mode::Dark });
        self.apply_theme(ctx);
        if self.keymap_for != (self.prefs.keymap_set.clone(), self.prefs.keymap.clone()) {
            self.keymap = Keymap::build(&self.registry, &self.prefs.keymap_set, &self.prefs.keymap);
            self.overrides = Self::layered(&self.registry, &self.prefs);
            self.publish_keys();
            self.keymap_for = (self.prefs.keymap_set.clone(), self.prefs.keymap.clone());
        }
        // The interface size (Preferences > General): the whole interface drawn bigger or smaller, still sharp.
        let want = self.prefs.ui_scale as f32;
        if (self.zoom - want).abs() > f32::EPSILON {
            ctx.set_zoom_factor(want);
            self.zoom = want;
        }
        crate::app::help::roll_pointer(ctx);
        for (topic, anchor) in crate::app::help::take_requests(ctx) {
            self.open_help(Some(&topic), anchor.as_deref(), None);
        }
        self.read_keys(ctx);
        let todo: Vec<String> = std::mem::take(&mut self.queue);
        for id in todo {
            self.run_now(ctx, &id);
        }
        if self.save_prefs {
            self.save_prefs = false;
            if self.persist {
                prefs::save(&self.prefs);
            }
            self.apply_theme(ctx);
        }
        if self.notice.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(4)) {
            self.notice = None;
        }
    }

    /// The command a part of the window wants run for a Copy, Cut or Paste (`clipboard_route`).
    fn routed(&self, e: &Event) -> Option<&'static str> {
        let id = match e {
            Event::Copy => "edit.copy",
            Event::Cut => "edit.cut",
            Event::Paste(_) | Event::PasteImage(_) => "edit.paste",
            _ => return None,
        };
        self.clipboard_route.as_ref().and_then(|r| r(id))
    }

    /// The palette, a menu, Preferences, a sheet or a window of the file side is open (so nothing should land on top of it by itself).
    pub fn overlay_up(&self) -> bool {
        self.palette.open || self.menu.open.is_some() || self.menu.more || self.prefs_win.open || self.asks.has_sheet() || self.env.modal_up
    }

    /// egui's key events into commands (`dispatchKey`).
    fn read_keys(&mut self, ctx: &Context) {
        self.read_keys_with(ctx, text_box_has_keyboard(ctx), ctx.memory(|m| m.focused()).is_some());
    }

    /// `typing`: a text box has the keyboard, and keeps every key. `focused`: some control has it (a slider, a button, a switch), which
    /// keeps only the keys it moves or presses with; Ctrl+Z and every other shortcut still work, where egui's own "wants the keyboard"
    /// is true for any of them and held every shortcut back.
    fn read_keys_with(&mut self, ctx: &Context, typing: bool, focused: bool) {
        // While a shortcut is being recorded in Preferences every key is the recorder's.
        if self.prefs_win.recording() {
            return;
        }
        let cx = KeyCx {
            typing,
            overlay: self.overlay_up(),
            space_held: self.space_held,
            control_wants: self.env.tool_holds_enter,
            pointer_over_canvas: self.env.pointer_over_canvas,
            focus_moving: self.env.focus_moving,
            tool_takes_enter: self.env.tool_takes_enter,
        };
        let events = ctx.input(|i| i.events.clone());
        let mut taken: Vec<usize> = Vec::new();
        let mut taken_text = false;
        for (n, e) in events.iter().enumerate() {
            let ev: Option<KeyEvent> = match e {
                // A held Space is the pan key. Letting go always counts, even if a text box took the keyboard meanwhile.
                Event::Key { key: Key::Space, pressed: false, .. } => {
                    self.space_held = false;
                    None
                }
                Event::Key { key: Key::Space, pressed: true, .. } if !typing => {
                    self.space_held = true;
                    None
                }
                Event::WindowFocused(false) => {
                    self.space_held = false;
                    None
                }
                Event::Key { key: Key::Escape, pressed: true, .. } if row_menu_up(ctx) => None,
                Event::Key { key, pressed: true, .. } if focused && !typing && control_key(*key) => None,
                Event::Key { key, physical_key, pressed: true, modifiers, .. } => Some(keyboard::key_event(*key, *physical_key, *modifiers)),
                // Ctrl+C, X and V arrive as clipboard events, not as keys: outside a text box they are the Copy, Cut and Paste commands.
                Event::Copy | Event::Cut | Event::Paste(_) | Event::PasteImage(_) if !typing && self.routed(e).is_some() => {
                    // The timeline has its own meaning for them while the pointer is over it (copying keys, not shapes).
                    let cmd = self.routed(e).expect("checked");
                    self.queue.push(cmd.to_string());
                    taken.push(n);
                    continue;
                }
                Event::Copy if !typing => Some(clipboard_key("c", "KeyC", self.mac)),
                Event::Cut if !typing => Some(clipboard_key("x", "KeyX", self.mac)),
                Event::Paste(_) if !typing => {
                    crate::app::draw::paste_in::offer_outside(None);
                    Some(clipboard_key("v", "KeyV", self.mac))
                }
                // A picture: the one Copy left there stands for Frameling's own copy.
                Event::PasteImage(img) if !typing && self.copied_picture == Some(img.size) => {
                    crate::app::draw::paste_in::offer_outside(None);
                    Some(clipboard_key("v", "KeyV", self.mac))
                }
                // One from another app pastes in on a vector or pixel layer: as a picture you can move and resize, or as pixels.
                Event::PasteImage(img) if !typing && !cx.overlay && matches!(self.key_layer.as_deref(), Some("vector" | "pixel")) => {
                    crate::app::draw::paste_in::offer_outside(Some(img.clone()));
                    Some(clipboard_key("v", "KeyV", self.mac))
                }
                Event::PasteImage(_) if !typing && !cx.overlay => {
                    self.asks.toast("That's a picture from another app. \"Paste a picture as a reference\" (press Ctrl+K to find it) puts it behind your drawing.", crate::app::ask::ToastOpts { duration_ms: Some(9000), ..Default::default() });
                    None
                }
                _ => None,
            };
            let Some(ev) = ev else { continue };
            let reg = &self.registry;
            let can = |c: &fl_doc::registry::Command| self.commands.get(&c.id).is_some() && reg.get_command(&c.id).is_some_and(|c| self.enabled(&c));
            // The one for this kind of layer first; any other that works when none is.
            let found = keyboard::resolve(&self.keymap, &ev, self.mac, cx, &|c| can(c) && fits_layer(self.key_layer.as_deref(), c.layers.as_deref()))
                .or_else(|| keyboard::resolve(&self.keymap, &ev, self.mac, cx, &|c| can(c)));
            if found.is_none() && matches!(e, Event::Key { .. }) && self.prefs.sounds && !cfg!(test) {
                // Undo with nothing left to undo: a soft bonk, so you know the key did land.
                let undo = keyboard::resolve(&self.keymap, &ev, self.mac, cx, &|c| c.id == "edit.undo" && self.commands.has(&c.id));
                if undo.is_some() {
                    crate::app::edit::cue::play(crate::app::edit::cue::Cue::NothingToUndo, self.prefs.sound_volume);
                }
            }
            if let Some(c) = found {
                // A held key repeats only the commands that mean to (stepping, zooming); the rest run once a press.
                let repeat = matches!(e, Event::Key { repeat: true, .. });
                let repeats = matches!(self.commands.get(&c.id), Some(Action::Handler(h)) if h.repeats);
                let swallowed = matches!(self.commands.get(&c.id), Some(Action::Handler(h)) if h.swallows.as_ref().is_some_and(|f| f(repeat)));
                if (!repeat || repeats) && !swallowed {
                    self.queue.push(c.id.clone());
                }
                taken.push(n);
                taken_text = true;
            }
        }
        if !taken.is_empty() {
            // The key that ran a command is not left for anything else to read, and neither is the letter it would have typed.
            ctx.input_mut(|i| {
                let mut n = 0;
                i.events.retain(|e| {
                    let keep = !(taken.contains(&n) || (taken_text && matches!(e, Event::Text(t) if t.chars().count() == 1)));
                    n += 1;
                    keep
                });
            });
        }
    }

    // ------------------------------------------------------------ the palette

    pub fn toggle_palette(&mut self) {
        if self.palette.open {
            self.palette.open = false;
        } else {
            self.menu.close();
            self.palette = palette_ui::State { open: true, query: String::new(), at: 0, scroll_to: true, focus: true };
            let enabled = |c: &Command| self.enabled(c);
            self.items = palette::palette_items(self.registry.all_commands(), &self.registry.all_help(), &[], &enabled);
            self.rank();
            // For pictures: the palette opens with words already typed (`FRAMELING_PALETTE_QUERY`).
            if let Ok(q) = std::env::var("FRAMELING_PALETTE_QUERY") {
                self.set_palette_query(&q);
            }
        }
    }

    /// Whether the computer's fonts for other scripts are still being looked up (a picture waits for them).
    pub fn fonts_pending(&self) -> bool {
        self.fallbacks.pending()
    }

    /// A real window is there: the palette and the question sheet blur what is behind them (see `frost.rs`).
    pub fn enable_blur(&mut self) {
        self.frost.enabled = true;
    }

    pub fn palette_open(&self) -> bool {
        self.palette.open
    }

    /// Types into the palette (for a harness).
    pub fn set_palette_query(&mut self, q: &str) {
        self.palette.query = q.to_string();
        self.palette.at = 0;
        self.rank();
    }

    fn rank(&mut self) {
        let ctx = RankCtx { animated: self.env.animated, families: palette::quiet_families(self.env.audience_on) };
        let recent: Vec<String> = self.prefs.recent.iter().take(5).cloned().collect();
        self.hits = palette::rank_palette(&self.palette.query, &self.items, &recent, 60, &ctx);
        self.slots = self.prefs_win.palette_slots(&self.registry, &self.prefs, &self.palette.query, self.hits.len());
    }

    fn palette_rows(&self) -> Vec<palette_ui::Row> {
        self.slots
            .iter()
            .filter_map(|s| match *s {
                Slot::Hit(i) => {
                    let h = self.hits.get(i)?;
                    let it = &h.item;
                    let cmd = it.command.as_ref();
                    // A help row always opens its page; a command row is as live as the command.
                    let enabled = cmd.is_none_or(|c| self.enabled(c));
                    let why = match cmd {
                        Some(c) if !enabled => self.why_not(c),
                        _ => None,
                    };
                    Some(palette_ui::Row {
                        label: cmd.map(|c| self.label_of(c)).unwrap_or_else(|| it.label.clone()),
                        description: it.description.clone(),
                        category: it.category.clone(),
                        group: h.group.map(str::to_string).unwrap_or_else(|| it.category.clone()),
                        is_help: it.kind == palette::Kind::Help,
                        is_setting: false,
                        enabled,
                        why,
                        caps: cmd.map(|c| self.caps(c)).unwrap_or_default(),
                    })
                }
                // A row of Preferences: pressing it opens Preferences there.
                Slot::Setting { row, .. } => {
                    let r = self.prefs_win.palette_row(row)?;
                    let category = format!("Preferences, {}", r.page.name());
                    Some(palette_ui::Row { label: r.label.clone(), description: r.hint.clone().unwrap_or_default(), group: category.clone(), category, is_help: false, is_setting: true, enabled: true, why: None, caps: Vec::new() })
                }
            })
            .collect()
    }

    // ------------------------------------------------------------ the menus

    fn menu_ctx<'a>(&'a self, tool_enabled: &'a dyn Fn(&[String]) -> bool) -> ResolveCtx<'a> {
        let workspaces = self.registry.all_commands().iter().filter_map(|c| c.id.strip_prefix("view.workspace.").map(str::to_string)).collect();
        ResolveCtx { data: &self.menu_data, registry: &self.registry, tool_enabled, workspaces, dynamic: &self.dynamic, hidden: self.hidden_in_menus.clone() }
    }

    /// The menus as the bar shows them now.
    pub fn resolve_menus(&self) -> Vec<(menus::MenuDef, Vec<MenuItem>)> {
        let te = |l: &[String]| self.env.tool_enabled(l);
        self.menu_ctx(&te).resolve_menus(!self.env.animated)
    }

    /// The menus as they are now: what Frameling comes with, with this workspace's changes laid over it (`currentShape`).
    pub fn menu_shape(&self) -> menu_edits::Shape {
        let new = if self.prefs_win.choices.remembered_choice("menus.newEntries").as_deref() == Some("leave") { menu_edits::NewEntries::Leave } else { menu_edits::NewEntries::Add };
        let contributed = |k: &str| self.menu_data.contributed.get(k).cloned().unwrap_or_default();
        menu_edits::shape_menus(&self.base_menus.0, &self.base_menus.1, &self.menu_edits, new, &contributed)
    }

    /// Lays the menu changes over the built-in menus, and has the bar and every menu look again.
    fn apply_menu_edits(&mut self) {
        let shape = self.menu_shape();
        self.menu_data.menus = shape.menus;
        self.menu_data.subs = shape.subs;
        self.hidden_in_menus = shape.hidden.into_iter().collect();
        self.resolved_for = None;
    }

    /// The person changed the menus (the Menus page): they are in force now and wait to be kept with the workspace.
    pub fn set_menu_edits(&mut self, e: menu_edits::MenuEdits) {
        if e == self.menu_edits {
            return;
        }
        self.menu_edits = e;
        self.menu_edits_dirty = true;
        self.apply_menu_edits();
    }

    /// Puts the menus back to some other shape and says so, with an Undo that brings the old one back.
    pub fn change_menus_with_undo(&mut self, next: menu_edits::MenuEdits, msg: &str) {
        let before = self.menu_edits.clone();
        self.set_menu_edits(next);
        let slot = self.menu_undo.clone();
        self.asks.toast(msg, crate::app::ask::ToastOpts { kind: Some(crate::app::ask::Kind::Success), action: Some(crate::app::ask::Action::new("Undo", move || *slot.borrow_mut() = Some(before.clone()))), ..Default::default() });
    }

    /// An Undo on a toast about the menus was pressed: put the changes back as they were.
    pub fn take_menu_undo(&mut self) {
        let back = self.menu_undo.borrow_mut().take();
        if let Some(e) = back {
            self.set_menu_edits(e);
        }
    }

    /// The changes the dock holds for the workspace (it changed, or was undone): take them over, unless there is a change of ours not yet kept.
    pub fn sync_menu_edits(&mut self, from_dock: menu_edits::MenuEdits) {
        if self.menu_edits_dirty || from_dock == self.menu_edits {
            return;
        }
        self.menu_edits = from_dock;
        self.apply_menu_edits();
    }

    fn refresh_menus(&mut self) {
        let key = Some((self.env.animated, self.commands.len()));
        if self.resolved_for != key || self.env.layer_kind.is_some() {
            self.resolved = self.resolve_menus();
            self.resolved_for = key;
        }
    }

    /// Menu rows for a list of command ids, as the menus would show them (their words, keys and why they are greyed): "-" is a line,
    /// "heading:Words" a heading, and ids no one has registered are left out.
    pub fn command_rows(&self, ids: &[&str]) -> Vec<menu_ui::Node> {
        let mut rows: Vec<menu_ui::Node> = Vec::new();
        for id in ids {
            let row = match *id {
                "-" => menu_ui::Node::Separator,
                h if h.starts_with("heading:") => menu_ui::Node::Heading(h["heading:".len()..].to_string()),
                id => {
                    let Some(c) = self.registry.get_command(id).filter(|_| self.commands.has(id)) else { continue };
                    let enabled = self.enabled(&c);
                    menu_ui::Node::Command { id: c.id.clone(), label: self.label_of(&c), caps: self.caps(&c), enabled, checked: self.checked(&c), why: if enabled { None } else { self.why_not(&c) } }
                }
            };
            // No line at the top, and never two in a row.
            if matches!(row, menu_ui::Node::Separator) && rows.last().is_none_or(|r| matches!(r, menu_ui::Node::Separator)) {
                continue;
            }
            rows.push(row);
        }
        if matches!(rows.last(), Some(menu_ui::Node::Separator)) {
            rows.pop();
        }
        rows
    }

    fn nodes(&self, items: &[MenuItem]) -> Vec<menu_ui::Node> {
        items
            .iter()
            .map(|it| match it {
                MenuItem::Separator => menu_ui::Node::Separator,
                MenuItem::Heading(h) => menu_ui::Node::Heading(h.clone()),
                MenuItem::Submenu { label, items } => menu_ui::Node::Submenu { label: label.clone(), rows: self.nodes(items) },
                MenuItem::Command(c) => {
                    let enabled = self.enabled(c);
                    menu_ui::Node::Command { id: c.id.clone(), label: self.label_of(c), caps: self.caps(c), enabled, checked: self.checked(c), why: if enabled { None } else { self.why_not(c) } }
                },
            })
            .collect()
    }

    // ------------------------------------------------------------ drawing

    /// The top bar: the brand and the menu names, in a panel the height the look says.
    pub fn top_bar(&mut self, ui: &mut Ui) {
        self.refresh_menus();
        let m = self.look().metrics();
        let fill = if self.look() == Look::Crisp { self.pal.panel } else { self.pal.bg };
        let frame = Frame::NONE.fill(fill).inner_margin(Margin::symmetric((m.pad + 4.0) as i8, 0));
        let titles: Vec<String> = self.resolved.iter().map(|(m, _)| m.title().to_string()).collect();
        let pal = self.pal.clone();
        let look = self.look();
        let logo = self.logo.clone();
        // The crisp look has a line under the bar (`border-bottom: 1px solid var(--line)`); the cosy one has none.
        egui::Panel::top("shell-top-bar").frame(frame).exact_size(m.bar_h).show_separator_line(false).show(ui, |ui| {
            // The workspace switcher at the right end: what it lists comes from the dock (`ws_link`), what is pressed goes back to it.
            let (window_w, sw) = (ui.ctx().content_rect().width(), self.prefs.workspace_switcher);
            let items: Vec<switcher::Item> = self.ws_link.list.iter().map(|w| switcher::Item { id: w.id.clone(), name: w.name.clone() }).collect();
            let current = self.ws_link.current.clone();
            let end_w = switcher::width(ui, &items, &current, sw, window_w, look, &pal);
            let (mut pick, listing) = (None, self.ws_list.is_some());
            let rects = menu_ui::bar(ui, &mut self.menu, &titles, &pal, look, logo.as_ref(), &mut self.icons, end_w, &mut |ui, icons| {
                pick = switcher::draw(ui, &items, &current, sw, window_w, look, &pal, icons, listing);
            });
            match pick {
                Some(switcher::Pick::Use(id)) => self.ws_link.acts.push(crate::app::prefs::workspaces_page::WsAct::Use(id)),
                Some(switcher::Pick::List(at)) => {
                    self.ws_list = if listing { None } else { Some(at) };
                    self.menu.close();
                }
                None => {}
            }
            self.bar_rects = rects.menus;
            // Where a quest can point at "the menus".
            if let Some(first) = self.bar_rects.first() {
                crate::app::quests::targets::note(ui.ctx(), "menubar", *first);
            }
            self.more_rect = rects.more;
            if look == Look::Crisp {
                let r = ui.max_rect();
                let y = r.bottom() - 0.5;
                ui.painter().line_segment([egui::pos2(ui.clip_rect().left(), y), egui::pos2(ui.clip_rect().right(), y)], egui::Stroke::new(1.0, pal.line));
            }
        });
    }

    /// Everything that floats over the window: the open menu, the palette and the note.
    pub fn overlays(&mut self, ctx: &Context) {
        let look = self.look();
        let pal = self.pal.clone();
        // A menu on the bar hangs from its name. One folded into More hangs from More, with a way back to the list; with none picked,
        // the More list shows the folded names.
        let shown = self.menu.shown.min(self.resolved.len());
        let mut nodes: Option<(Vec<menu_ui::Node>, egui::Rect)> = None;
        match (self.menu.open, self.more_rect) {
            (Some(open), _) if open < shown => {
                if let (Some((_, items)), Some(anchor)) = (self.resolved.get(open), self.bar_rects.get(open).copied()) {
                    nodes = Some((self.nodes(items), anchor));
                }
            }
            (Some(open), Some(anchor)) => {
                if let Some((_, items)) = self.resolved.get(open) {
                    let mut v = vec![menu_ui::Node::Back];
                    v.extend(self.nodes(items));
                    nodes = Some((v, anchor));
                }
            }
            (None, Some(anchor)) if self.menu.more => {
                let v: Vec<menu_ui::Node> = self.resolved.iter().enumerate().skip(shown).map(|(i, (m, _))| menu_ui::Node::Folded { label: m.title().to_string(), index: i }).collect();
                nodes = Some((v, anchor));
            }
            _ => {}
        }
        if let Some((nodes, anchor)) = nodes {
            let bar = self.bar_rects.iter().copied().chain(self.more_rect).collect::<Vec<_>>();
            let out = menu_ui::dropdown(ctx, &mut self.menu, anchor, &nodes, &pal, look, &mut self.icons, &bar);
            self.after_menu(out);
        }
        // The list of workspaces, hung from the switcher on the bar.
        if let Some(anchor) = self.ws_list {
            let mut rows: Vec<menu_ui::Node> = self.ws_link.list.iter().map(|w| menu_ui::Node::Command { id: format!("ws:{}", w.id), label: w.name.clone(), caps: vec![], enabled: true, checked: w.id == self.ws_link.current, why: None }).collect();
            rows.push(menu_ui::Node::Separator);
            rows.push(menu_ui::Node::Command { id: "view.saveWorkspace".into(), label: "Save layout as a workspace...".into(), caps: vec![], enabled: true, checked: false, why: None });
            rows.push(menu_ui::Node::Command { id: "ws.manage".into(), label: "Manage workspaces...".into(), caps: vec![], enabled: true, checked: false, why: None });
            let mut st = std::mem::take(&mut self.ws_list_state);
            st.open = Some(0);
            let out = menu_ui::dropdown(ctx, &mut st, anchor, &rows, &pal, look, &mut self.icons, &[anchor]);
            let closed = st.open.is_none() || out.run.is_some();
            self.ws_list_state = st;
            if let Some(id) = out.run {
                match id.strip_prefix("ws:") {
                    Some(w) => self.ws_link.acts.push(crate::app::prefs::workspaces_page::WsAct::Use(w.to_string())),
                    None if id == "ws.manage" => self.open_prefs("workspaces", None),
                    None => self.request(&id),
                }
            }
            if closed {
                self.ws_list = None;
                self.ws_list_state = Default::default();
            }
        }
        // The palette and the question sheet blur what is behind them: the first pass is kept back while a photo of the window is taken.
        let stage = self.frost.update(ctx, self.palette.open || self.asks.has_sheet());
        if stage == frost::Stage::Waiting && self.palette.open {
            // Anything typed in the meantime still lands in the search box.
            let typed: String = ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None }).collect());
            if !typed.is_empty() {
                self.palette.query.push_str(&typed);
                self.rank();
            }
        }
        if self.palette.open && stage != frost::Stage::Waiting {
            let rows = self.palette_rows();
            let out = palette_ui::show(ctx, &mut self.palette, &rows, &pal, look, &mut self.icons);
            if out.query_changed {
                self.rank();
                ctx.request_repaint();
            }
            if out.close {
                self.palette.open = false;
            }
            if let Some(i) = out.choose {
                self.choose_hit(i);
            }
        }
        if self.help.open {
            let waiting_for = self.asks.front().map(|f| f.0.title.clone());
            let mode = self.mode();
            let mut model = crate::app::help::Model { registry: &self.registry, pal: &pal, look, icons: &mut self.icons, mode, reduce_motion: self.prefs.reduce_motion, show_quill: self.prefs.show_quill, waiting_for };
            let out = self.help.show(ctx, &mut model);
            if let Some(id) = out.command {
                self.request(&id);
            }
        }
        if self.prefs_win.open {
            // The menus, for the Menus page: as they are now, with what each came as.
            let shape = self.menu_shape();
            let mut built_in: std::collections::HashMap<String, String> = self.base_menus.0.iter().map(|m| (m.label.clone(), m.title().to_string())).collect();
            built_in.extend(self.base_menus.1.iter().map(|(k, s)| (menu_edits::sub_key(k), s.label.clone())));
            let mut link = crate::app::prefs::menus_page::Link::new(shape, self.menu_edits.clone(), self.workspace_name.clone(), built_in);
            let plugins_rc = self.plugins_link.clone();
            let mode = self.mode();
            let mut plugins_ref = plugins_rc.borrow_mut();
            let mut model = PrefsModel { prefs: &mut self.prefs, registry: &self.registry, themes: &self.themes, mode, pal: &pal, look, icons: &mut self.icons, mac: self.mac, menus: &mut link, pen: &mut self.pen_link, plugins: &mut plugins_ref, perf: &mut self.perf_link, snap: &mut self.snap_link, ws: &mut self.ws_link };
            let out = self.prefs_win.show(ctx, &mut model);
            if let Some((next, undo)) = link.change.take() {
                self.set_menu_edits(next);
                if let Some((before, msg)) = undo {
                    let slot = self.menu_undo.clone();
                    self.asks.toast(&msg, crate::app::ask::ToastOpts { kind: Some(crate::app::ask::Kind::Success), action: Some(crate::app::ask::Action::new("Undo", move || *slot.borrow_mut() = Some(before.clone()))), ..Default::default() });
                }
            }
            if out.changed {
                self.save_prefs = true;
            }
            if let Some(say) = out.say {
                self.say(say);
            }
            if let Some(q) = out.help_for {
                self.open_help(None, None, Some(&q));
            }
            if let Some(t) = out.help_topic {
                self.open_help(Some(&t), None, None);
            }
        }
        // The question sheet comes over everything else, unless the help is open: then it waits (the help says so) and comes back.
        if !self.help.open && stage != frost::Stage::Waiting {
            crate::app::ask::sheet::show(ctx, &self.asks, &self.prefs_win.choices, &pal, look, &mut self.icons);
        }
        crate::app::ask::toast::show(ctx, &self.asks, &pal, look, &mut self.icons, &mut self.quill, self.prefs.show_quill);
        for r in self.asks.take_requests() {
            match r {
                // "page@words" opens the page and lights the row with those words (the OBS settings command).
                crate::app::ask::Request::OpenPrefs(page) => match page.split_once('@') {
                    Some((p, words)) => self.open_prefs_lit(p, words),
                    None => self.open_prefs(&page, None),
                },
                crate::app::ask::Request::Help { topic, anchor } => self.open_help(Some(&topic), anchor.as_deref(), None),
            }
        }
        if let Some((msg, _)) = self.notice.clone() {
            self.draw_notice(ctx, &msg);
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn after_menu(&mut self, out: menu_ui::Outcome) {
        if let Some(i) = out.open_folded {
            let shown = self.menu.shown;
            self.menu = menu_ui::State { open: Some(i), more: true, shown, ..Default::default() };
        } else if out.back {
            let shown = self.menu.shown;
            self.menu = menu_ui::State { more: true, shown, ..Default::default() };
        } else if let Some(id) = out.run {
            self.menu.close();
            self.request(&id);
        } else if let Some(id) = out.explain {
            if let Some(c) = self.registry.get_command(&id) {
                self.explain(&c);
            }
        }
    }

    fn choose_hit(&mut self, i: usize) {
        let Some(slot) = self.slots.get(i).copied() else { return };
        let h = match slot {
            Slot::Hit(n) => match self.hits.get(n) {
                Some(h) => h,
                None => return,
            },
            // Preferences takes over from the palette, opened with this row already picked out.
            Slot::Setting { row, .. } => {
                if let Some(r) = self.prefs_win.palette_row(row).cloned() {
                    self.palette.open = false;
                    self.prefs_win.open_row(&r);
                }
                return;
            }
        };
        let (id, cmd) = (h.item.id.clone(), h.item.command.clone());
        let Some(c) = cmd else {
            // A help row: its page opens, with the question sheet that was waiting stepping aside.
            self.palette.open = false;
            self.prefs.note_recent(&id);
            self.save_prefs = true;
            self.open_help(Some(&id), None, None);
            return;
        };
        if !self.enabled(&c) {
            self.explain(&c);
            return;
        }
        self.palette.open = false;
        self.prefs.note_recent(&id);
        self.save_prefs = true;
        self.request(&id);
    }

    fn draw_notice(&self, ctx: &Context, msg: &str) {
        let screen = ctx.content_rect();
        let pal = &self.pal;
        let look = self.look();
        let m = look.metrics();
        egui::Area::new(egui::Id::unique("shell-notice")).order(egui::Order::Tooltip).fixed_pos(egui::pos2(screen.center().x, screen.bottom() - 48.0)).pivot(egui::Align2::CENTER_CENTER).interactable(false).show(ctx, |ui| {
            let g = widgets::layout_fit(ui.painter(), msg, theme::font(look, 600, m.fs_small), pal.tip_fg, (screen.width() - 80.0).min(640.0), false);
            let (r, _) = ui.allocate_exact_size(g.size() + vec2(40.0, 26.0), Sense::hover());
            ui.painter().add(widgets::shadow_shape(r, m.radius_small, &pal.shadow_small));
            ui.painter().rect_filled(r, m.radius_small, pal.tip_bg);
            ui.painter().rect_stroke(r, m.radius_small, egui::Stroke::new(1.0, pal.tip_line), egui::StrokeKind::Inside);
            ui.painter().galley(r.min + vec2(20.0, 13.0), g, Color32::PLACEHOLDER);
        });
    }

    /// Makes a few commands do something (say so), so a picture of the shell shows enabled rows next to greyed ones. For the
    /// screenshot harness only (`FRAMELING_SHELL_DEMO=1`): the real handlers come from the features.
    pub fn register_demo(&mut self, all: bool, say: impl Fn(&str) + Clone + 'static) {
        if all {
            for c in self.registry.all_commands() {
                if self.commands.has(&c.id) {
                    continue;
                }
                let (s, name) = (say.clone(), c.id.clone());
                self.commands.register(&c.id, Handler::new(move || s(&name)));
            }
            return;
        }
        for (id, enabled) in [("file.new", true), ("file.open", true), ("file.save", true), ("file.saveAs", true), ("file.close", true), ("edit.undo", true), ("edit.redo", false), ("edit.copy", true), ("edit.paste", true), ("select.all", true), ("view.zoomIn", true), ("view.zoomOut", true), ("view.fit", true), ("view.pixelGrid", true), ("view.rulers", true), ("timeline.toggleOnion", true), ("help.contents", true)] {
            let s = say.clone();
            let name = id.to_string();
            let h = Handler::new(move || s(&name)).enabled(move || enabled);
            let h = if id == "view.rulers" { h.checked(|| true) } else { h };
            self.commands.register(id, h);
        }
    }

    /// Opens a menu by its title (for a harness).
    pub fn open_menu(&mut self, title: &str) {
        self.refresh_menus();
        if let Some(i) = self.resolved.iter().position(|(m, _)| m.title() == title || m.label == title) {
            self.palette.open = false;
            self.menu = menu_ui::State { open: Some(i), ..Default::default() };
        }
    }

    /// Opens a submenu of the open menu (for a harness).
    pub fn open_submenu(&mut self, label: &str) {
        self.menu.sub = Some(label.to_string());
    }

    pub fn close_overlays(&mut self) {
        self.menu.close();
        self.palette.open = false;
        self.prefs_win.close();
        self.help.close();
    }

    /// Opens the help on a topic (and a heading in it), or on the contents; `query` starts a search. Whatever was open steps aside.
    pub fn open_help(&mut self, topic: Option<&str>, anchor: Option<&str>, query: Option<&str>) {
        self.menu.close();
        self.palette.open = false;
        self.help.open_at(&self.registry, topic, anchor, query);
    }

    /// Opens Preferences at a page (by its id), with something typed in the search box if given (for a harness).
    pub fn open_prefs(&mut self, page: &str, search: Option<&str>) {
        self.menu.close();
        self.palette.open = false;
        self.prefs_win.open_at(PrefsPage::from_id(page).unwrap_or(PrefsPage::General), None, None);
        if let Some(q) = search {
            self.prefs_win.set_query(q);
        }
    }

    /// Opens Preferences on a page scrolled to the row with these words and lit (the same as picking it in the search, for pictures).
    pub fn open_prefs_lit(&mut self, page: &str, words: &str) {
        self.menu.close();
        self.palette.open = false;
        self.prefs_win.open_at(PrefsPage::from_id(page).unwrap_or(PrefsPage::General), None, Some(words));
    }

    /// For tests: the place of the first setting among the palette's rows.
    #[cfg(test)]
    pub fn palette_setting_slot(&self) -> Option<usize> {
        self.slots.iter().position(|s| matches!(s, Slot::Setting { .. }))
    }

    /// For tests: the words of the open menu's rows, as drawn.
    #[cfg(test)]
    pub fn menu_labels(&mut self) -> Vec<String> {
        self.refresh_menus();
        fn walk(rows: &[menu_ui::Node], out: &mut Vec<String>) {
            for r in rows {
                match r {
                    menu_ui::Node::Command { label, .. } => out.push(label.clone()),
                    menu_ui::Node::Submenu { rows, .. } => walk(rows, out),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        if let Some(i) = self.menu.open {
            if let Some((_, items)) = self.resolved.get(i) {
                walk(&self.nodes(items), &mut out);
            }
        }
        out
    }

    /// For tests: the words of the palette's rows, as drawn.
    #[cfg(test)]
    pub fn palette_labels(&self) -> Vec<String> {
        self.palette_rows().into_iter().map(|r| r.label).collect()
    }

    #[cfg(test)]
    pub fn choose_slot_for_test(&mut self, i: usize) {
        self.choose_hit(i);
    }

    /// The shortcuts as they are now: the picked set with the person's own changes on top. The canvas reads keys through these.
    pub fn layered_overrides(&self) -> &Overrides {
        &self.overrides
    }
}

fn clipboard_key(key: &str, code: &str, mac: bool) -> KeyEvent {
    KeyEvent { key: key.into(), code: code.into(), ctrl: !mac, meta: mac, alt: false, shift: false }
}

fn load_logo(ctx: &Context) -> Option<TextureHandle> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(&include_bytes!("../../../assets/logo.png")[..]));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    let img = egui::ColorImage::from_rgba_unmultiplied([info.width as usize, info.height as usize], &buf[..info.buffer_size()]);
    Some(ctx.load_texture("frameling-logo", img, TextureOptions::NEAREST))
}

/// The registry's command for an id (for callers outside the shell).
pub fn command(shell: &Shell, id: &str) -> Option<Rc<Command>> {
    shell.registry.get_command(id)
}

/// A text box has the keyboard (not just any control): what it types must not also run shortcuts.
pub fn text_box_has_keyboard(ctx: &Context) -> bool {
    let area: Option<egui::Id> = ctx.data(|d| d.get_temp(typing_area_key()));
    // While words on the page are typed, a slider or font button with the keyboard still leaves every key to them (Delete must not delete
    // the text).
    crate::app::controls::has_the_keyboard(ctx) || ctx.memory(|m| m.focused()).is_some_and(|id| Some(id) == area || egui::text_edit::TextEditState::load(ctx, id).is_some())
}

fn row_menu_key() -> egui::Id {
    egui::Id::NULL.with("frameling row menu")
}

/// Says that a right-click menu of a panel's row is open, each pass it is: Escape shuts it and does nothing else (Deselect used to take
/// the key first, and the menu stayed).
pub fn mark_row_menu(ctx: &Context) {
    // The pass is read first: egui is locked while its data is open.
    let now = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(row_menu_key(), now));
}

fn row_menu_up(ctx: &Context) -> bool {
    let now = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(row_menu_key())).is_some_and(|at| at + 1 >= now)
}

fn typing_area_key() -> egui::Id {
    egui::Id::NULL.with("frameling typing area")
}

/// Says that `id` is a place you type into that is not an egui text box (text on the page): while it has the keyboard, it keeps every
/// key, as a text box does, and the shortcuts leave the letters alone.
pub fn mark_typing_area(ctx: &Context, id: egui::Id) {
    ctx.data_mut(|d| d.insert_temp(typing_area_key(), id));
}

/// The keys a focused control works with itself: a slider's arrows, a button's Space and Enter, Tab to move on.
pub fn control_key(key: Key) -> bool {
    matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Space | Key::Enter | Key::Tab | Key::Home | Key::End | Key::PageUp | Key::PageDown)
}

#[cfg(test)]
mod focus_key_tests {
    use super::{control_key, text_box_has_keyboard};
    use egui::{Context, Key, RawInput};

    #[test]
    fn an_open_row_menu_is_known_for_the_pass_after_it_was_drawn_and_no_longer() {
        let ctx = Context::default();
        let pass = |mark: bool| {
            let mut up = false;
            ctx.run_ui(RawInput::default(), |ui| {
                up = super::row_menu_up(ui.ctx());
                if mark {
                    super::mark_row_menu(ui.ctx());
                }
            })
            .textures_delta
            .clear();
            up
        };
        assert!(!pass(true));
        assert!(pass(false), "it was open when last drawn");
        assert!(!pass(false), "and is gone now");
    }

    /// The report: Ctrl+Z did nothing once a slider or button had been clicked. Only a text box takes every key; a focused control
    /// takes just the keys it works with, and Z is not one of them.
    #[test]
    fn only_a_text_box_holds_back_the_shortcuts() {
        let ctx = Context::default();
        let mut text = String::from("abc");
        let mut v = 3.0f32;
        let mut frame = |focus_text: bool| {
            let mut got = false;
            for _ in 0..2 {
                let mut out = ctx.run_ui(RawInput::default(), |ui| {
                    let t = ui.text_edit_singleline(&mut text);
                    let s = ui.add(egui::Slider::new(&mut v, 0.0..=10.0));
                    if focus_text { t.request_focus() } else { s.request_focus() }
                });
                out.textures_delta.clear();
                got = text_box_has_keyboard(&ctx);
            }
            got
        };
        assert!(!frame(false), "a slider has the keyboard: shortcuts still work");
        assert!(frame(true), "a text box has it: they don't");
        assert!(!control_key(Key::Z) && control_key(Key::ArrowLeft) && control_key(Key::Space));
    }

    /// The report: typing into text on the page broke whenever a letter was also a shortcut (B took the brush). The page's typing spot
    /// is not an egui text box, so it says it is one.
    #[test]
    fn the_typing_spot_for_text_on_the_page_keeps_every_key() {
        let ctx = Context::default();
        let id = egui::Id::new("typing spot");
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            ui.ctx().memory_mut(|m| m.request_focus(id));
        });
        out.textures_delta.clear();
        assert!(!text_box_has_keyboard(&ctx), "a plain focused spot is a control");
        super::mark_typing_area(&ctx, id);
        assert!(text_box_has_keyboard(&ctx), "marked as typing, it keeps the letters");
    }
}

/// Whether a command is meant for the layer you're on: one with no list of layers is meant for all of them.
pub fn fits_layer(on: Option<&str>, layers: Option<&[String]>) -> bool {
    match (on, layers) {
        (Some(k), Some(ls)) if !ls.is_empty() => ls.iter().any(|l| l == k),
        _ => true,
    }
}

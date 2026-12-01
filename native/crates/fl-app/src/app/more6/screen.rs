//! The screen and the interface (`src/ui/screenSize.ts`, `screenFit.ts`): Quill offers a better interface size for the screen Frameling is
//! on (and again when the window lands on another screen), and on a small screen the layout tightens up by itself, with smaller tool
//! buttons and panels that start a little smaller. Both answers are remembered for each screen (the choices system). The decisions are
//! plain functions, so they can be tested; the watching is at the bottom.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use fl_doc::choices::{AskOpts, ChoiceDef, ChoiceOption, Choices, Gently};
use fl_doc::edit_ops::js_round;

use crate::app::ask::{Queue, ToastOpts};
use crate::app::dock::model::Zone;
use crate::app::prefs::fields::{ToolSize, UI_SCALE_MAX, UI_SCALE_MIN};
use crate::app::shell::commands::{CommandTable, Handler};

/// A screen as the computer reports it: its size in the computer's own units (after its own scaling), and the part a window can use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    pub work_width: f64,
    pub work_height: f64,
}

/// A screen is "dense" when its short side holds at least this many units. A 1440p monitor (1440) is not.
pub const DENSE_SHORT_SIDE: f64 = 1800.0;
/// What a comfortable screen holds across and down, in units. The interface is sized to feel like this.
const COMFY: (f64, f64) = (1920.0, 1080.0);
/// The smallest layout (in units, after the interface size) the window should still have room for.
const MIN_LAYOUT: (f64, f64) = (1100.0, 700.0);
/// A difference smaller than this is not worth a question.
pub const WORTH_ASKING: f64 = 0.1;

/// A stable name for one screen: its size and scale, so the same panel on the same setting is the same screen. (The computer gives
/// egui no screen number, so two screens of exactly one size and scale count as one.)
pub fn screen_key(d: &Display) -> String {
    format!("0-{}x{}@{}", d.width, d.height, js_round(d.scale * 100.0) / 100.0)
}

/// The screen's size in real pixels, for words like "3840 x 2160".
pub fn screen_pixels(d: &Display) -> (f64, f64) {
    (js_round(d.width * d.scale), js_round(d.height * d.scale))
}

/// The interface size this screen wants, on the slider's scale (75% to 200%, in steps of 25% that the slider can land on). 1 for an
/// ordinary screen. Never so big the window can't hold a usable layout.
pub fn suggest_ui_scale(d: &Display) -> f64 {
    let short = d.width.min(d.height);
    if short.is_nan() || short < DENSE_SHORT_SIDE {
        return 1.0;
    }
    // How many times a comfortable screen this one holds, then three quarters of the way to matching it.
    let ratio = (d.width / COMFY.0).min(d.height / COMFY.1);
    let want = 1.0 + (ratio - 1.0) * 0.75;
    // The window can't be bigger than the usable part of the screen: keep room for a real layout inside it.
    let room = (d.work_width / MIN_LAYOUT.0).min(d.work_height / MIN_LAYOUT.1);
    let mut stepped = js_round(want * 4.0) / 4.0;
    if stepped > room {
        stepped = (room * 4.0).floor() / 4.0;
    }
    stepped.clamp(1.0, UI_SCALE_MAX)
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScreenAction {
    None,
    Keep,
    Ask(f64),
    Apply(f64),
}

/// What to do about a screen. `remembered` is the answer already given for this screen ("yes" or "no"). `at_start` is the check made
/// when Frameling opens: a size the person set themselves is left alone then, but on arriving at a new screen Quill still offers.
pub fn screen_action(wanted: f64, current: f64, remembered: Option<&str>, at_start: bool) -> ScreenAction {
    if (wanted - current).abs() < WORTH_ASKING {
        return ScreenAction::None;
    }
    if remembered == Some("no") {
        return ScreenAction::None;
    }
    // They said yes to this size here before: back on this screen it comes back (but never on top of a size set since).
    if remembered == Some("yes") {
        return if at_start { ScreenAction::None } else { ScreenAction::Apply(wanted) };
    }
    // A size they set by hand before Quill ever looked here is their answer: record it, don't ask.
    if at_start && current != 1.0 {
        return ScreenAction::Keep;
    }
    ScreenAction::Ask(wanted)
}

fn pct(n: f64) -> String {
    format!("{}%", js_round(n * 100.0))
}

/// Quill's words for the offer: which way it goes, and the numbers.
pub struct OfferWords {
    pub title: String,
    pub question: String,
    pub yes: String,
    pub yes_detail: String,
    pub no: String,
    pub no_detail: String,
}

pub fn offer_words(d: &Display, wanted: f64, current: f64) -> OfferWords {
    let (w, h) = screen_pixels(d);
    let bigger = wanted > current;
    OfferWords {
        title: format!("Interface size on the {w} x {h} screen"),
        question: if bigger {
            format!("Ooh, a big, sharp screen! Everything looks quite small on it. Shall I draw Frameling at {}?", pct(wanted))
        } else {
            format!("This screen doesn't need everything drawn at {}. Shall I use {} here?", pct(current), pct(wanted))
        },
        yes: format!("Yes, use {}", pct(wanted)),
        yes_detail: format!("Menus, panels and the timeline are drawn at {}, and it comes back whenever Frameling is on this screen.", pct(wanted)),
        no: "No thanks".into(),
        no_detail: format!("Keep it at {}. The slider in Preferences, General changes it any time.", pct(current)),
    }
}

// ---------------------------------------------------------------- fitting the layout to a small screen

/// A screen is small when it is under this many units across or down. Worked out from the real interface: the tool rail with names
/// showing needs 902 px, plus the top bar, status bar and gaps (84), so under about 990 units of height it scrolls; and the usual side
/// panels take 552 px across, so under about 1450 the canvas is narrower than 900.
pub const SMALL_BELOW: (f64, f64) = (1450.0, 990.0);

/// True when a screen of this many units (across, down) is small enough to tighten up for. Unknown sizes are not small.
pub fn is_small_screen(units: (f64, f64)) -> bool {
    if !(units.0 > 0.0 && units.1 > 0.0) {
        return false;
    }
    units.0 < SMALL_BELOW.0 || units.1 < SMALL_BELOW.1
}

/// The screen's size in the interface's own units: what the computer reports, divided by Frameling's interface size.
pub fn interface_units(width: f64, height: f64, ui_scale: f64) -> (f64, f64) {
    let s = if ui_scale > 0.0 { ui_scale } else { 1.0 };
    (js_round(width / s), js_round(height / s))
}

/// Medium tool buttons (the usual) become small on a small screen. A size you picked (small or large) is kept.
pub fn fit_tool_size(size: ToolSize, compact: bool) -> ToolSize {
    if compact && size == ToolSize::Medium { ToolSize::Small } else { size }
}

/// How many buttons across the rail starts with on a small screen, so every group is a row or two and the rail does not scroll.
pub const COMPACT_ACROSS: f64 = 4.0;

/// The rail's starting width on a small screen: four buttons across, and never less than the Pixels | Vectors switch needs. A width you
/// pulled to yourself is kept.
pub fn compact_rail_width(s: &crate::app::dock::toolrail::width::RailSizes) -> f64 {
    (s.tool * COMPACT_ACROSS + s.gap * (COMPACT_ACROSS - 1.0) + s.pad).max(crate::app::dock::toolrail::width::switch_room(s.look))
}

/// The sizes the built-in workspaces start their panels at, the only ones that give way on a small screen, and how much of its size a
/// zone keeps there.
fn starting(zone: Zone) -> (&'static [f64], f64) {
    match zone {
        Zone::Left => (&[260.0, 280.0], 0.9),
        Zone::Right => (&[316.0, 264.0], 0.86),
        Zone::Bottom => (&[230.0, 260.0, 330.0], 0.94),
        Zone::Top => (&[160.0], 0.9),
    }
}

/// The size a zone is shown at. On a small screen a zone still at a size a workspace starts with gets a bit smaller; a size you dragged
/// it to is yours and is kept as it is.
pub fn fit_zone_size(zone: Zone, size: f64, compact: bool) -> f64 {
    let (starts, share) = starting(zone);
    if !compact || !starts.contains(&size) {
        return size;
    }
    zone.min_size().max(js_round(size * share))
}

/// Quill's words for the screen's choice.
pub fn fit_words(units: (f64, f64)) -> (String, String, String) {
    let size = format!("{} x {}", units.0, units.1);
    (
        format!("Tight layout on the {size} screen"),
        format!("This screen is on the small side ({size}). Shall I tighten Frameling up a little, with smaller tool buttons and slimmer panels, so your drawing gets the room?"),
        "This screen is on the small side, so Frameling is tightened up to give your drawing the room.".into(),
    )
}

/// True while the interface is tightened for a small screen: the screen is small and its answer is not "keep it roomy".
static COMPACT: AtomicBool = AtomicBool::new(false);

pub fn is_compact() -> bool {
    COMPACT.load(Ordering::Relaxed)
}

fn fit_choice_id(key: &str) -> String {
    format!("ui.screenFit.{key}")
}

fn offer_choice_id(key: &str) -> String {
    format!("ui.screenSize.{key}")
}

// ---------------------------------------------------------------- the watching

/// What the window gives this: the screen it is on, in the computer's units, and the interface size now.
pub fn display_from(ctx: &egui::Context, ui_scale: f64) -> Option<Display> {
    let m = ctx.input(|i| i.viewport().monitor_size)?;
    if !(m.x > 0.0 && m.y > 0.0) {
        return None;
    }
    // egui counts in points of the interface, which the interface size has already stretched: the computer's own units are those times it.
    let (w, h) = ((m.x as f64 * ui_scale).round(), (m.y as f64 * ui_scale).round());
    let native = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0) as f64;
    Some(Display { width: w, height: h, scale: native, work_width: w, work_height: h })
}

pub struct Screen {
    choices: Choices,
    asks: Queue,
    started: Instant,
    seen: Option<String>,
    first_done: bool,
    scale_was: f64,
    /// The screen the fit decision is about (none while the screen is roomy).
    fit: Option<String>,
    last: Option<Display>,
    /// Commands ask; the window does it at the start of the next frame (it holds the preferences).
    pub ask_now: Rc<Cell<bool>>,
    pub toggle_fit: Rc<Cell<bool>>,
    /// A size the person said yes to.
    pub set_scale: Rc<Cell<Option<f64>>>,
}

impl Screen {
    pub fn new(choices: Choices, asks: Queue) -> Screen {
        Screen { choices, asks, started: Instant::now(), seen: None, first_done: false, scale_was: 1.0, fit: None, last: None, ask_now: Rc::default(), toggle_fit: Rc::default(), set_scale: Rc::default() }
    }

    pub fn register(&self, table: &mut CommandTable) {
        let (a, t) = (self.ask_now.clone(), self.toggle_fit.clone());
        table.register("view.interfaceSize", Handler::new(move || a.set(true)));
        table.register("view.tightLayout", Handler::new(move || t.set(true)));
    }

    fn register_offer(&self, d: &Display, wanted: f64, current: f64) -> String {
        let id = offer_choice_id(&screen_key(d));
        let w = offer_words(d, wanted, current);
        let mut def = ChoiceDef::new(&id, &w.title, &w.question, vec![ChoiceOption { detail: Some(w.yes_detail), ..ChoiceOption::new("yes", &w.yes) }, ChoiceOption { detail: Some(w.no_detail), ..ChoiceOption::new("no", &w.no) }], "no", "Interface size");
        def.quill = Some(true);
        def.dismiss = Some("no".into());
        def.highlight = Some("yes".into());
        def.help = Some("interface-size".into());
        self.choices.register_choice(def);
        id
    }

    fn register_fit(&self, key: &str, units: (f64, f64)) -> String {
        let id = fit_choice_id(key);
        let (title, question, did) = fit_words(units);
        let mut tight = ChoiceOption::new("tight", "Yes, tighten up");
        tight.detail = Some("Smaller tool buttons, slimmer panels and bars. Your own sizes are left alone, and a bigger screen gets the roomy layout back.".into());
        tight.did = Some(did);
        let mut roomy = ChoiceOption::new("roomy", "No, keep it roomy");
        roomy.detail = Some("The usual layout, even if it is a squeeze here.".into());
        roomy.did = Some("Kept the roomy layout for this screen.".into());
        let mut def = ChoiceDef::new(&id, &title, &question, vec![tight, roomy], "tight", "Interface size");
        def.quill = Some(true);
        def.dismiss = Some("tight".into());
        def.help = Some("small-screens".into());
        self.choices.register_choice(def);
        id
    }

    /// Looks at a screen about its layout: works out whether it is small, registers its choice, and (the first time) says so in a toast
    /// with a Change button. `quiet` leaves the toast out.
    fn consider_fit(&mut self, d: &Display, ui_scale: f64, quiet: bool) {
        let units = interface_units(d.width, d.height, ui_scale);
        if !is_small_screen(units) {
            self.fit = None;
            return;
        }
        let id = self.register_fit(&screen_key(d), units);
        self.fit = Some(id.clone());
        if !quiet {
            let _ = self.choices.with_choice(&id, |_| {}, &AskOpts { gently: Some(Gently::Undo(None)), matters: None });
        }
    }

    /// Looks at a screen about its interface size, and does what `screen_action` says. `force` ignores what was answered before.
    fn consider_screen(&mut self, d: &Display, current: f64, at_start: bool, force: bool) {
        let wanted = suggest_ui_scale(d);
        let id = offer_choice_id(&screen_key(d));
        if force {
            self.choices.set_choice(&id, None);
        }
        let remembered = self.choices.remembered_choice(&id);
        match screen_action(wanted, current, remembered.as_deref(), at_start) {
            ScreenAction::Keep => {
                self.register_offer(d, wanted, current);
                self.choices.set_choice(&id, Some("no"));
            }
            ScreenAction::None => {
                if force {
                    self.asks.toast(&format!("This screen is already at a good size ({}). You can change it on the slider in Preferences, General.", pct(current)), ToastOpts::default());
                }
            }
            ScreenAction::Apply(w) => {
                self.set_scale.set(Some(w));
                self.asks.toast(&format!("Welcome back: the interface is at {} again for this screen.", pct(w)), ToastOpts::default());
            }
            ScreenAction::Ask(w) => {
                let id = self.register_offer(d, w, current);
                let out = self.set_scale.clone();
                let _ = self.choices.choose(&id, move |v| {
                    if v == "yes" {
                        out.set(Some(w));
                    }
                });
            }
        }
    }

    /// Every frame: the first look a little after Frameling opens (when Quill's hello is done), a new look when the window lands on
    /// another screen or the interface size changes, and the commands. Returns the size to change to, if one was agreed.
    pub fn frame(&mut self, ctx: &egui::Context, ui_scale: f64, onboarded: bool, busy: bool) -> Option<f64> {
        let d = display_from(ctx, ui_scale);
        if let Some(d) = d {
            self.last = Some(d);
            let key = screen_key(&d);
            if !self.first_done {
                if self.started.elapsed() >= Duration::from_millis(2500) && onboarded && !busy {
                    self.first_done = true;
                    self.seen = Some(key.clone());
                    self.scale_was = ui_scale;
                    self.consider_fit(&d, ui_scale, false);
                    self.consider_screen(&d, ui_scale, true, false);
                } else {
                    // Not yet: a first guess at once from what is known, so nothing jumps later.
                    if self.fit.is_none() && is_small_screen(interface_units(d.width, d.height, ui_scale)) {
                        self.fit = Some(String::new());
                    }
                    ctx.request_repaint_after(Duration::from_millis(500));
                }
            } else if self.seen.as_deref() != Some(key.as_str()) {
                self.seen = Some(key);
                self.consider_fit(&d, ui_scale, false);
                self.consider_screen(&d, ui_scale, false, false);
            } else if (ui_scale - self.scale_was).abs() > f64::EPSILON {
                self.consider_fit(&d, ui_scale, true);
            }
            self.scale_was = ui_scale;
        }
        if self.ask_now.take() {
            if let Some(d) = self.last {
                self.consider_screen(&d, ui_scale, false, true);
            }
        }
        if self.toggle_fit.take() {
            self.toggle(ui_scale);
        }
        // The state the rest of the window reads.
        let compact = self.fit.as_ref().is_some_and(|id| id.is_empty() || self.choices.current_choice(id).as_deref() != Some("roomy"));
        COMPACT.store(compact, Ordering::Relaxed);
        self.set_scale.take().map(|n| n.clamp(UI_SCALE_MIN, UI_SCALE_MAX))
    }

    /// The command: tighten up or relax for this screen, whichever it is not now.
    fn toggle(&mut self, ui_scale: f64) {
        let Some(d) = self.last.filter(|d| is_small_screen(interface_units(d.width, d.height, ui_scale))) else {
            self.asks.toast("This screen is roomy already, so there is nothing to tighten.", ToastOpts::default());
            return;
        };
        let units = interface_units(d.width, d.height, ui_scale);
        let id = self.register_fit(&screen_key(&d), units);
        let was = is_compact();
        self.fit = Some(id.clone());
        self.choices.set_choice(&id, Some(if was { "roomy" } else { "tight" }));
        self.asks.toast(if was { "Back to the roomy layout." } else { "Tightened up for this screen." }, ToastOpts::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(w: f64, h: f64, work_h: f64, scale: f64) -> Display {
        Display { width: w, height: h, scale, work_width: w, work_height: work_h }
    }

    #[test]
    fn ordinary_screens_are_left_alone() {
        assert_eq!(suggest_ui_scale(&screen(1920.0, 1080.0, 1040.0, 1.0)), 1.0);
        assert_eq!(suggest_ui_scale(&screen(2560.0, 1440.0, 1400.0, 1.0)), 1.0);
        assert_eq!(suggest_ui_scale(&screen(1440.0, 900.0, 860.0, 1.0)), 1.0);
        assert_eq!(suggest_ui_scale(&screen(0.0, 0.0, 0.0, 1.0)), 1.0);
    }

    #[test]
    fn a_4k_panel_at_100_percent_gets_a_bigger_interface() {
        assert_eq!(suggest_ui_scale(&screen(3840.0, 2160.0, 2100.0, 1.0)), 1.75);
        assert_eq!(suggest_ui_scale(&screen(3000.0, 2000.0, 1960.0, 1.0)), 1.5);
        // The computer already scales it to 200%: nothing to say.
        assert_eq!(suggest_ui_scale(&screen(1920.0, 1080.0, 1040.0, 2.0)), 1.0);
    }

    #[test]
    fn the_suggestion_stays_on_the_slider_and_leaves_room_for_a_layout() {
        for (w, h) in [(2880.0, 1800.0), (3440.0, 1800.0), (5120.0, 2880.0), (7680.0, 4320.0)] {
            let n = suggest_ui_scale(&screen(w, h, h - 40.0, 1.0));
            assert!((UI_SCALE_MIN..=UI_SCALE_MAX).contains(&n), "{n}");
            assert_eq!(n * 4.0 % 1.0, 0.0);
        }
        let n = suggest_ui_scale(&screen(3840.0, 1800.0, 800.0, 1.0));
        assert!(800.0 / n >= 700.0 - 1e-9);
        assert!(n >= 1.0);
    }

    #[test]
    fn the_same_screen_has_the_same_key() {
        let four_k = screen(3840.0, 2160.0, 2100.0, 1.0);
        assert_eq!(screen_key(&four_k), screen_key(&Display { work_height: 5.0, ..four_k }));
        assert_ne!(screen_key(&four_k), screen_key(&Display { scale: 2.0, ..four_k }));
        assert_ne!(screen_key(&four_k), screen_key(&Display { width: 3000.0, ..four_k }));
        assert_eq!(screen_pixels(&screen(1920.0, 1080.0, 1040.0, 2.0)), (3840.0, 2160.0));
    }

    #[test]
    fn what_to_do_about_a_screen() {
        assert_eq!(screen_action(1.75, 1.0, None, true), ScreenAction::Ask(1.75));
        assert_eq!(screen_action(1.0, 1.75, None, false), ScreenAction::Ask(1.0));
        assert_eq!(screen_action(1.75, 1.75, None, false), ScreenAction::None);
        assert_eq!(screen_action(1.75, 1.7, None, false), ScreenAction::None);
        assert_eq!(screen_action(1.75, 1.0, Some("no"), false), ScreenAction::None);
        assert_eq!(screen_action(1.75, 1.0, Some("yes"), false), ScreenAction::Apply(1.75));
        assert_eq!(screen_action(1.75, 1.0, Some("yes"), true), ScreenAction::None);
        // A size set by hand before Quill ever looked is the answer.
        assert_eq!(screen_action(1.75, 1.25, None, true), ScreenAction::Keep);
    }

    #[test]
    fn the_offer_says_which_way_it_goes() {
        let d = screen(3840.0, 2160.0, 2100.0, 1.0);
        let up = offer_words(&d, 1.75, 1.0);
        assert!(up.question.contains("Ooh, a big, sharp screen") && up.question.contains("175%"));
        assert_eq!(up.title, "Interface size on the 3840 x 2160 screen");
        let down = offer_words(&d, 1.0, 1.75);
        assert!(down.question.contains("doesn't need everything drawn at 175%"));
        assert_eq!(down.yes, "Yes, use 100%");
    }

    #[test]
    fn small_screens() {
        for (w, h) in [(1280.0, 720.0), (1366.0, 768.0), (1440.0, 900.0), (1536.0, 864.0), (1600.0, 900.0), (1280.0, 800.0), (1024.0, 600.0)] {
            assert!(is_small_screen((w, h)), "{w}x{h}");
        }
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1680.0, 1050.0), (1920.0, 1200.0), (3840.0, 2160.0)] {
            assert!(!is_small_screen((w, h)), "{w}x{h}");
        }
        assert!(!is_small_screen(SMALL_BELOW));
        assert!(is_small_screen((SMALL_BELOW.0 - 1.0, 2000.0)));
        assert!(is_small_screen((3000.0, SMALL_BELOW.1 - 1.0)));
        assert!(!is_small_screen((0.0, 0.0)));
        assert!(!is_small_screen((f64::NAN, 1080.0)));
    }

    #[test]
    fn a_bigger_interface_makes_a_screen_smaller_in_its_own_units() {
        assert_eq!(interface_units(1920.0, 1080.0, 1.5), (1280.0, 720.0));
        assert!(!is_small_screen(interface_units(1920.0, 1080.0, 1.0)));
        assert!(is_small_screen(interface_units(1920.0, 1080.0, 1.5)));
        assert_eq!(interface_units(1000.0, 500.0, 0.0), (1000.0, 500.0));
    }

    #[test]
    fn a_small_screen_shrinks_what_started_roomy_and_leaves_what_you_chose() {
        assert_eq!(fit_tool_size(ToolSize::Medium, true), ToolSize::Small);
        assert_eq!(fit_tool_size(ToolSize::Large, true), ToolSize::Large);
        assert_eq!(fit_tool_size(ToolSize::Medium, false), ToolSize::Medium);
        assert_eq!(fit_zone_size(Zone::Left, 260.0, true), 234.0);
        assert_eq!(fit_zone_size(Zone::Left, 300.0, true), 300.0);
        assert_eq!(fit_zone_size(Zone::Left, 260.0, false), 260.0);
        assert_eq!(fit_zone_size(Zone::Bottom, 230.0, true), 216.0);
    }
}

//! What the app remembers between runs, in the same fields the Electron app's preferences use (`src/ui/prefs.ts`: every field,
//! its default, and how a saved value is read and repaired), plus the recent commands the palette lists. One small JSON file,
//! written to a temporary name and renamed so a crash never leaves half a file.
//!
//! Reading is forgiving on purpose: `Prefs::from_json` is `migratePrefs`, so a file that is old, hand-edited or damaged comes out
//! as good preferences, field by field. It is held to the TypeScript's own answers (`goldens/prefs/prefs.json.gz`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::LazyLock;

use fl_doc::keymap_sets::{DEFAULT_KEYMAP_SET, is_keymap_set};
use fl_doc::keys::Overrides;
use serde_json::{Map, Value, json};

use super::theme::{Look, Mode};
use crate::app::prefs::fields::*;

/// The mode: follow the computer, or always dark, or always light (`prefs.theme`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModePref {
    System,
    Dark,
    Light,
}

/// A theme someone made, as it was saved. Its colours stay as they were written, and are worked out in full when the theme is used
/// (`theme_model::model::complete_tokens`, as the Electron app does when it reads the file).
#[derive(Clone, Debug, PartialEq)]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    pub mode: Mode,
    pub based_on: Option<String>,
    pub tokens: Value,
}

impl CustomTheme {
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("name".into(), json!(self.name));
        m.insert("mode".into(), json!(self.mode.name()));
        m.insert("builtIn".into(), json!(false));
        m.insert("tokens".into(), self.tokens.clone());
        if let Some(b) = &self.based_on {
            m.insert("basedOn".into(), json!(b));
        }
        Value::Object(m)
    }
}

#[derive(Clone, Debug)]
pub struct Prefs {
    /// The mode.
    pub theme: ModePref,
    /// The theme for dark mode (and for System when the computer is dark).
    pub dark_theme: String,
    pub light_theme: String,
    pub custom_themes: Vec<CustomTheme>,
    /// The dock's layout, as the Electron dock saves it (`frameling.dock.v1`): kept as it is here, and read and tidied by the dock.
    pub dock: Option<Value>,
    pub look: Look,
    pub sounds: bool,
    /// How loud the sounds are, 0 to 1.
    pub sound_volume: f64,
    pub reduce_motion: bool,
    pub show_welcome: bool,
    pub show_tips: bool,
    pub show_explanations: bool,
    pub workspace_switcher: SwitcherLook,
    pub show_textures: bool,
    /// The tool bar along the top of the canvas (native only). On unless turned off.
    pub tool_bar: bool,
    /// The thin bar along the bottom: zoom, size, speed, frame, snap, and a tip (the native app's own switch; today's always has it).
    pub status_bar: bool,
    pub show_quill: bool,
    pub mascot: String,
    pub beta_reports: bool,
    pub update_check: bool,
    pub update_skipped: String,
    pub beta_contact: String,
    pub beta_machine: bool,
    pub right_side: RightSide,
    pub tool_rail: ToolRail,
    pub tool_size: ToolSize,
    pub tool_names: bool,
    /// How floating windows look (`frameling.dock.chrome` in the Electron app, which keeps it apart from its preferences).
    pub float_chrome: FloatChrome,
    pub tools_off_layer: OffLayer,
    pub fade_tile_copies: bool,
    /// Every tool with a size shares one: change it on one and the others follow. Off keeps each tool's own.
    pub tools_share_size: bool,
    /// Vector lines drawn with a mouse get thinner the faster you go. Off (the usual), they are as wide as the size says.
    pub mouse_thins: bool,
    /// How sizes are shown: the word `core/units.ts` saves (`px`, `mm`, `cm`, `in`, `pt`).
    pub units: String,
    pub onboarded: bool,
    pub first_drawn: bool,
    pub keymap: Overrides,
    pub keymap_set: String,
    pub clean_timeline: bool,
    pub pixel_thick_outlines: bool,
    pub pixel_outline_width: f64,
    pub new_pixel_size: f64,
    pub history_steps: f64,
    pub ui_scale: f64,
    pub theme_picking: ThemePicking,
    /// The pair of colours A and B at a fresh start and after Shift+D (native only).
    pub start_colours: StartColours,
    /// The Tool options panel has been closed once for a layout that still had the app's own arrangement (native only).
    pub tool_options_tidied: bool,
    /// The timeline was put away because the drawing was a still picture, so it comes back when one is animated (native only).
    pub timeline_put_away: bool,
    pub plugin_diagnostics: bool,
    pub stream_safe: bool,
    pub obs_link: bool,
    pub obs_address: String,
    /// The last few commands, newest first (the palette's Recent list; not a field of the Electron app's preferences).
    pub recent: Vec<String>,
}

/// The built-in themes' ids and the two defaults, which a saved pick is checked against.
struct Known {
    ids: HashSet<String>,
    default_dark: String,
    default_light: String,
}

static KNOWN: LazyLock<Known> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(super::data::THEMES).expect("themes.json");
    Known {
        ids: v["themes"].as_array().into_iter().flatten().filter_map(|t| t["id"].as_str().map(str::to_string)).collect(),
        default_dark: v["defaultDark"].as_str().unwrap_or("").to_string(),
        default_light: v["defaultLight"].as_str().unwrap_or("").to_string(),
    }
});

/// `betaReports` starts on only in a build that has a key to send with (`canSend()`, from `FRAMELING_INGEST_KEY` at build time).
pub const BETA_REPORTS_DEFAULT: bool = crate::app::release::report::KEY_AT_BUILD;
pub const MAX_CUSTOM_THEMES: usize = 50;
pub const MAX_THEME_NAME: usize = 40;

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            theme: ModePref::System,
            dark_theme: KNOWN.default_dark.clone(),
            light_theme: KNOWN.default_light.clone(),
            custom_themes: Vec::new(),
            dock: None,
            look: Look::Cosy,
            sounds: true,
            sound_volume: 0.6,
            reduce_motion: false,
            show_welcome: true,
            show_tips: true,
            show_explanations: false,
            workspace_switcher: SwitcherLook::Tabs,
            show_textures: true,
            tool_bar: true,
            status_bar: true,
            show_quill: true,
            mascot: "quill".into(),
            beta_reports: BETA_REPORTS_DEFAULT,
            update_check: true,
            update_skipped: String::new(),
            beta_contact: String::new(),
            beta_machine: true,
            right_side: RightSide::Inspector,
            tool_rail: ToolRail::Two,
            tool_size: ToolSize::Medium,
            tool_names: true,
            float_chrome: FloatChrome::Compact,
            tools_off_layer: OffLayer::Hide,
            fade_tile_copies: false,
            tools_share_size: true,
            mouse_thins: false,
            units: DEFAULT_UNIT.into(),
            onboarded: false,
            first_drawn: false,
            keymap: Overrides::new(),
            keymap_set: DEFAULT_KEYMAP_SET.into(),
            clean_timeline: false,
            pixel_thick_outlines: false,
            pixel_outline_width: OUTLINE_DEFAULT,
            new_pixel_size: NEW_PIXEL_DEFAULT,
            history_steps: HISTORY_DEFAULT,
            ui_scale: 1.0,
            theme_picking: ThemePicking::Basic,
            start_colours: StartColours::BlackWhite,
            tool_options_tidied: false,
            timeline_put_away: false,
            plugin_diagnostics: false,
            stream_safe: false,
            obs_link: false,
            obs_address: "localhost:4455".into(),
            recent: Vec::new(),
        }
    }
}

/// `cleanName`: control characters become spaces, runs of white space one space, trimmed and cut to 40.
pub fn clean_name(n: &Value, fallback: &str) -> String {
    let s = n.as_str().map(|s| {
        let spaced: String = s.chars().map(|c| if c < ' ' { ' ' } else { c }).collect();
        let joined = spaced.split(js_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        slice_utf16(&joined, MAX_THEME_NAME)
    });
    match s {
        Some(s) if !js_trim(&s).is_empty() => js_trim(&s).to_string(),
        _ => fallback.to_string(),
    }
}

/// `/^[a-z0-9][a-z0-9-]{0,60}$/i`
fn is_theme_id(s: &str) -> bool {
    let n = s.chars().count();
    (1..=61).contains(&n) && s.chars().enumerate().all(|(i, c)| c.is_ascii_alphanumeric() || (i > 0 && c == '-'))
}

/// `sanitizeTheme`, as far as the shape goes: a mode, an id, an object of colours; the name cleaned; `basedOn` kept only when it is a built-in.
fn sanitize_theme(raw: &Value) -> Option<CustomTheme> {
    let r = raw.as_object()?;
    let mode = match r.get("mode").and_then(Value::as_str) {
        Some("dark") => Mode::Dark,
        Some("light") => Mode::Light,
        _ => return None,
    };
    let id = r.get("id").and_then(Value::as_str).filter(|s| is_theme_id(s))?;
    let tokens = r.get("tokens").filter(|t| t.is_object())?;
    let based_on = r.get("basedOn").and_then(Value::as_str).filter(|b| KNOWN.ids.contains(*b)).map(str::to_string);
    Some(CustomTheme { id: id.into(), name: clean_name(r.get("name").unwrap_or(&Value::Null), "My theme"), mode, based_on, tokens: tokens.clone() })
}

/// `sanitizeCustomThemes`: sane ones only, no duplicate ids, none that clash with a built-in, at most 50.
pub fn sanitize_custom_themes(raw: &Value) -> Vec<CustomTheme> {
    let Some(list) = raw.as_array() else { return Vec::new() };
    let mut seen: HashSet<String> = KNOWN.ids.clone();
    let mut out = Vec::new();
    for item in list {
        let Some(t) = sanitize_theme(item) else { continue };
        if !seen.insert(t.id.clone()) {
            continue;
        }
        out.push(t);
        if out.len() >= MAX_CUSTOM_THEMES {
            break;
        }
    }
    out
}

impl Prefs {
    /// `migratePrefs`: whatever was saved (older versions, hand-edited, damaged) made into good preferences.
    pub fn from_json(v: &Value) -> Prefs {
        let d = Prefs::default();
        let empty = Map::new();
        let r = v.as_object().unwrap_or(&empty);
        let get = |k: &str| r.get(k).unwrap_or(&Value::Null);
        let flag = |k: &str, fallback: bool| get(k).as_bool().unwrap_or(fallback);
        let text = |k: &str| get(k).as_str();
        let custom_themes = sanitize_custom_themes(get("customThemes"));
        let mut keymap = Overrides::new();
        if let Some(o) = get("keymap").as_object() {
            for (id, keys) in o {
                if let Some(a) = keys.as_array() {
                    keymap.insert(id.clone(), a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect());
                }
            }
        }
        // The theme picked for a slot: any theme we know, whatever mode it says it is for, else the slot's own default.
        let pick = |id: Option<&str>, fallback: &str| match id {
            Some(id) if KNOWN.ids.contains(id) || custom_themes.iter().any(|t| t.id == id) => id.to_string(),
            _ => fallback.to_string(),
        };
        let num = |k: &str| number(get(k));
        Prefs {
            theme: match text("theme") {
                Some("dark") => ModePref::Dark,
                Some("light") => ModePref::Light,
                _ => d.theme,
            },
            dark_theme: pick(text("darkTheme"), &KNOWN.default_dark),
            light_theme: pick(text("lightTheme"), &KNOWN.default_light),
            look: match text("look") {
                Some("crisp") => Look::Crisp,
                _ => Look::Cosy,
            },
            sounds: flag("sounds", d.sounds),
            sound_volume: num("soundVolume").map(|n| clamp(n, 0.0, 1.0)).unwrap_or(d.sound_volume),
            reduce_motion: flag("reduceMotion", d.reduce_motion),
            show_welcome: flag("showWelcome", d.show_welcome),
            show_tips: flag("showTips", d.show_tips),
            show_explanations: flag("showExplanations", d.show_explanations),
            workspace_switcher: text("workspaceSwitcher").and_then(SwitcherLook::from_id).unwrap_or(d.workspace_switcher),
            show_textures: flag("showTextures", d.show_textures),
            tool_bar: flag("toolBar", d.tool_bar),
            status_bar: flag("statusBar", d.status_bar),
            show_quill: flag("showQuill", d.show_quill),
            mascot: text("mascot").filter(|s| !s.is_empty()).map(|s| slice_utf16(s, 40)).unwrap_or(d.mascot),
            beta_reports: flag("betaReports", d.beta_reports),
            update_check: flag("updateCheck", d.update_check),
            update_skipped: text("updateSkipped").map(|s| slice_utf16(s, 40)).unwrap_or(d.update_skipped),
            beta_machine: flag("betaMachine", d.beta_machine),
            beta_contact: text("betaContact").map(|s| slice_utf16(s, 200)).unwrap_or(d.beta_contact),
            right_side: text("rightSide").and_then(RightSide::from_id).unwrap_or(d.right_side),
            tool_rail: text("toolRail").and_then(ToolRail::from_id).unwrap_or(d.tool_rail),
            tool_size: text("toolSize").and_then(ToolSize::from_id).unwrap_or(d.tool_size),
            tool_names: flag("toolNames", d.tool_names),
            float_chrome: text("floatChrome").and_then(FloatChrome::from_id).unwrap_or(d.float_chrome),
            tools_off_layer: text("toolsOffLayer").and_then(OffLayer::from_id).unwrap_or(d.tools_off_layer),
            fade_tile_copies: flag("fadeTileCopies", d.fade_tile_copies),
            tools_share_size: flag("toolsShareSize", d.tools_share_size),
            mouse_thins: flag("mouseSpeedThins", d.mouse_thins),
            units: text("units").filter(|u| is_unit(u)).map(str::to_string).unwrap_or(d.units),
            tool_options_tidied: flag("toolOptionsTidied", d.tool_options_tidied),
            timeline_put_away: flag("timelinePutAway", d.timeline_put_away),
            start_colours: text("startColours").and_then(StartColours::from_id).unwrap_or(d.start_colours),
            theme_picking: if text("themePicking") == Some("advanced") { ThemePicking::Advanced } else { ThemePicking::Basic },
            ui_scale: num("uiScale").map(|n| clamp(n, UI_SCALE_MIN, UI_SCALE_MAX)).unwrap_or(d.ui_scale),
            history_steps: num("historySteps").map(|n| js_round(clamp(n, HISTORY_MIN, HISTORY_MAX))).unwrap_or(d.history_steps),
            onboarded: flag("onboarded", d.onboarded),
            // Someone who got past the first hello before this existed is not new any more.
            first_drawn: flag("firstDrawn", get("onboarded").as_bool() == Some(true)),
            keymap,
            keymap_set: text("keymapSet").filter(|k| is_keymap_set(k)).unwrap_or(DEFAULT_KEYMAP_SET).to_string(),
            clean_timeline: flag("cleanTimeline", d.clean_timeline),
            pixel_thick_outlines: flag("pixelThickOutlines", d.pixel_thick_outlines),
            plugin_diagnostics: flag("pluginDiagnostics", d.plugin_diagnostics),
            stream_safe: flag("streamSafe", d.stream_safe),
            obs_link: flag("obsLink", d.obs_link),
            obs_address: text("obsAddress").filter(|s| !js_trim(s).is_empty()).map(|s| slice_utf16(s, 200)).unwrap_or(d.obs_address),
            pixel_outline_width: clamp_outline(num("pixelOutlineWidth")),
            // Saved before a pixel layer was raster by default (no `newPixelSizeRaster`), an 8 is the old default written out, not a
            // choice: it becomes today's default. Anything else, or anything saved since, is kept.
            new_pixel_size: num("newPixelSize").map(|n| clamp(js_round(n), NEW_PIXEL_MIN, NEW_PIXEL_MAX)).filter(|n| get("newPixelSizeRaster").as_bool() == Some(true) || *n != 8.0).unwrap_or(d.new_pixel_size),
            recent: get("recentCommands").as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).take(8).collect()).unwrap_or_default(),
            custom_themes,
            dock: v.get("dock").filter(|d| d.is_object()).cloned(),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("theme".into(), json!(match self.theme { ModePref::System => "system", ModePref::Dark => "dark", ModePref::Light => "light" }));
        m.insert("darkTheme".into(), json!(self.dark_theme));
        m.insert("lightTheme".into(), json!(self.light_theme));
        if let Some(d) = &self.dock {
            m.insert("dock".into(), d.clone());
        }
        m.insert("customThemes".into(), json!(self.custom_themes.iter().map(CustomTheme::to_json).collect::<Vec<_>>()));
        m.insert("look".into(), json!(self.look.name()));
        m.insert("sounds".into(), json!(self.sounds));
        m.insert("soundVolume".into(), json!(self.sound_volume));
        m.insert("reduceMotion".into(), json!(self.reduce_motion));
        m.insert("showWelcome".into(), json!(self.show_welcome));
        m.insert("showTips".into(), json!(self.show_tips));
        m.insert("showExplanations".into(), json!(self.show_explanations));
        m.insert("workspaceSwitcher".into(), json!(self.workspace_switcher.id()));
        m.insert("showTextures".into(), json!(self.show_textures));
        m.insert("toolBar".into(), json!(self.tool_bar));
        m.insert("statusBar".into(), json!(self.status_bar));
        m.insert("showQuill".into(), json!(self.show_quill));
        m.insert("mascot".into(), json!(self.mascot));
        m.insert("betaReports".into(), json!(self.beta_reports));
        m.insert("updateCheck".into(), json!(self.update_check));
        m.insert("updateSkipped".into(), json!(self.update_skipped));
        m.insert("betaMachine".into(), json!(self.beta_machine));
        m.insert("betaContact".into(), json!(self.beta_contact));
        m.insert("rightSide".into(), json!(self.right_side.id()));
        m.insert("toolRail".into(), json!(self.tool_rail.id()));
        m.insert("toolSize".into(), json!(self.tool_size.id()));
        m.insert("toolNames".into(), json!(self.tool_names));
        m.insert("floatChrome".into(), json!(self.float_chrome.id()));
        m.insert("toolsOffLayer".into(), json!(self.tools_off_layer.id()));
        m.insert("fadeTileCopies".into(), json!(self.fade_tile_copies));
        m.insert("toolsShareSize".into(), json!(self.tools_share_size));
        m.insert("mouseSpeedThins".into(), json!(self.mouse_thins));
        m.insert("units".into(), json!(self.units));
        m.insert("themePicking".into(), json!(self.theme_picking.id()));
        m.insert("startColours".into(), json!(self.start_colours.id()));
        m.insert("toolOptionsTidied".into(), json!(self.tool_options_tidied));
        m.insert("timelinePutAway".into(), json!(self.timeline_put_away));
        m.insert("uiScale".into(), json!(self.ui_scale));
        m.insert("historySteps".into(), json!(self.history_steps));
        m.insert("onboarded".into(), json!(self.onboarded));
        m.insert("firstDrawn".into(), json!(self.first_drawn));
        m.insert("keymap".into(), json!(self.keymap));
        m.insert("keymapSet".into(), json!(self.keymap_set));
        m.insert("cleanTimeline".into(), json!(self.clean_timeline));
        m.insert("pixelThickOutlines".into(), json!(self.pixel_thick_outlines));
        m.insert("pluginDiagnostics".into(), json!(self.plugin_diagnostics));
        m.insert("streamSafe".into(), json!(self.stream_safe));
        m.insert("obsLink".into(), json!(self.obs_link));
        m.insert("obsAddress".into(), json!(self.obs_address));
        m.insert("pixelOutlineWidth".into(), json!(self.pixel_outline_width));
        m.insert("newPixelSize".into(), json!(self.new_pixel_size));
        m.insert("newPixelSizeRaster".into(), json!(true));
        m.insert("recentCommands".into(), json!(self.recent));
        Value::Object(m)
    }

    /// The mode in use: the pick, or the computer's when it is left on System.
    pub fn mode(&self, system: Option<Mode>) -> Mode {
        match self.theme {
            ModePref::Dark => Mode::Dark,
            ModePref::Light => Mode::Light,
            ModePref::System => system.unwrap_or(Mode::Dark),
        }
    }

    /// The last few commands, newest first, for the palette's Recent list.
    pub fn note_recent(&mut self, id: &str) {
        self.recent.retain(|x| x != id);
        self.recent.insert(0, id.to_string());
        self.recent.truncate(8);
    }
}

/// Where the files live: `FRAMELING_CONFIG_DIR` if set (the screenshot harness uses it), else the platform's config folder.
pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("FRAMELING_CONFIG_DIR").map(PathBuf::from).or_else(|| {
        // Tests never read or write the settings of whoever runs them: without a folder of their own they have none.
        if cfg!(test) {
            return None;
        }
        if cfg!(target_os = "windows") {
            std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("frameling"))
        } else if cfg!(target_os = "macos") {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/frameling"))
        } else {
            std::env::var_os("XDG_CONFIG_HOME").map(|x| PathBuf::from(x).join("frameling")).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/frameling")))
        }
    })
}

pub fn config_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("shell.json"))
}

pub fn load() -> Prefs {
    config_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str::<Value>(&s).ok()).map(|v| Prefs::from_json(&v)).unwrap_or_default()
}

pub fn save(p: &Prefs) {
    let Some(path) = config_path() else { return };
    write_atomic(&path, &serde_json::to_vec_pretty(&p.to_json()).unwrap_or_default());
}

/// Writes to a temporary name and renames it over the real one, so a crash never leaves half a file.
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) {
    let Some(dir) = path.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

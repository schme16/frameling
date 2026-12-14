//! Preferences > General (`GeneralPage` in `PrefsModal.tsx`): every row it has, in its order, with the words it has. Each row says how to read its control from the preferences
//! and how to write a change back, so a page is a table and the same table serves the tests.

use crate::app::shell::prefs::{ModePref, Prefs};
use crate::app::shell::theme::Look;

use super::fields::*;
use super::page::PageCx;
use super::widgets::{Btn, Change, Control, Opt};

type Get<T> = fn(&Prefs) -> T;
type Set<T> = fn(&mut Prefs, T);

/// How a row's control reads and writes the preference.
pub enum Ctl {
    Switch(Get<bool>, Set<bool>),
    /// Options (word, name, icon), and the current word and how to set one.
    Seg(Vec<Opt>, Get<String>, fn(&mut Prefs, &str)),
    Slider { min: f64, max: f64, step: f64, get: Get<f64>, set: Set<f64>, text: fn(f64) -> String },
}

pub struct GRow {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub ctl: Ctl,
    /// Why it is greyed, or `None` when it works.
    pub later: Option<&'static str>,
    /// Only shown when this says so (the volume under Sounds).
    pub when: Option<Get<bool>>,
}

fn seg<T: Copy + 'static>(options: &[(&str, &str, Option<&'static str>)]) -> Vec<Opt> {
    options.iter().map(|(id, label, icon)| Opt { id: (*id).into(), label: (*label).into(), icon: *icon }).collect()
}

fn pct(v: f64) -> String {
    format!("{}%", v.round())
}

/// The rows of the General page, in order.
pub fn rows() -> Vec<GRow> {
    use Ctl::*;
    vec![
        GRow {
            key: "mode",
            label: "Mode",
            hint: "System follows your computer, and uses your dark and light themes to match.",
            ctl: Seg(
                seg::<()>(&[("system", "System", Some("settings")), ("dark", "Dark", Some("moon")), ("light", "Light", Some("sun"))]),
                |p| match p.theme { ModePref::System => "system", ModePref::Dark => "dark", ModePref::Light => "light" }.to_string(),
                |p, v| p.theme = match v { "dark" => ModePref::Dark, "light" => ModePref::Light, _ => ModePref::System },
            ),
            later: None,
            when: None,
        },
        // "Theme" is the button to the Themes page: the page draws it (it moves the window).
        GRow {
            key: "look",
            label: "Look",
            hint: "Cosy is soft and rounded. Crisp is tighter and sharper.",
            ctl: Seg(seg::<()>(&[("cosy", "Cosy", Some("heart")), ("crisp", "Crisp", Some("grid"))]), |p| p.look.name().to_string(), |p, v| p.look = if v == "crisp" { Look::Crisp } else { Look::Cosy }),
            later: None,
            when: None,
        },
        GRow {
            key: "textures",
            label: "Textures",
            hint: "The faint pattern some themes scatter round the page: strawberry seeds, camo, sock stripes and paw prints. Off leaves the area around your drawing plain.",
            ctl: Switch(|p| p.show_textures, |p, v| p.show_textures = v),
            later: None,
            when: None,
        },
        GRow {
            key: "toolBar",
            label: "Tool bar",
            hint: "A row along the top of the canvas with the few settings you change most for the tool you are using: the brush and its size, how far the bucket closes gaps, and so on. The Tool options panel keeps every setting either way.",
            ctl: Switch(|p| p.tool_bar, |p, v| p.tool_bar = v),
            later: None,
            when: None,
        },
        GRow {
            key: "statusBar",
            label: "Status bar",
            hint: "A thin bar along the bottom with the zoom, the page size, the speed, the frame and snapping, and a friendly tip. Pressing a part opens what it is telling you about.",
            ctl: Switch(|p| p.status_bar, |p, v| p.status_bar = v),
            later: None,
            when: None,
        },
        GRow {
            key: "startColours",
            label: "Starting colours",
            hint: "The pair of colours you start with, and the pair Shift+D brings back. Black and white is colour A black and colour B white. Ink and highlight is a dark ink and your theme's highlight colour. Colours you have already picked stay as they are.",
            ctl: Seg(seg::<()>(&[("blackWhite", "Black and white", None), ("classic", "Ink and highlight", None)]), |p| p.start_colours.id().to_string(), |p, v| p.start_colours = StartColours::from_id(v).unwrap_or(StartColours::BlackWhite)),
            later: None,
            when: None,
        },
        GRow {
            key: "cleanTimeline",
            label: "Clean timeline",
            hint: "Off shows the detailed timeline: keys as diamonds, tweens with their easing, and rows for what changes on each layer. On shows one plain block per drawing.",
            ctl: Switch(|p| p.clean_timeline, |p, v| p.clean_timeline = v),
            later: None,
            when: None,
        },
        GRow {
            key: "uiScale",
            label: "Interface size",
            hint: "How big everything is drawn: menus, panels, the timeline and the page itself. Handy on a big, dense screen like a 4k drawing tablet, where the usual size can be hard to read.",
            ctl: Slider { min: UI_SCALE_MIN * 100.0, max: UI_SCALE_MAX * 100.0, step: UI_SCALE_STEP * 100.0, get: |p| (p.ui_scale * 100.0).round(), set: |p, v| p.ui_scale = clamp(v / 100.0, UI_SCALE_MIN, UI_SCALE_MAX), text: pct },
            later: None,
            when: None,
        },
        GRow {
            key: "historySteps",
            label: "Undo steps",
            hint: "How many steps Frameling keeps so you can undo them. A long history of pixel art gets heavy, so it stops growing once it is holding a lot, keeping the newest steps.",
            ctl: Slider { min: HISTORY_MIN, max: HISTORY_MAX, step: 10.0, get: |p| p.history_steps, set: |p, v| p.history_steps = js_round(clamp(v, HISTORY_MIN, HISTORY_MAX)), text: |v| format!("{v}") },
            later: None,
            when: None,
        },
        GRow {
            key: "units",
            label: "Units",
            hint: "How sizes are shown. Pixels suit screens and games; mm, cm, inches and points suit print.",
            ctl: Seg(UNITS.iter().map(|u| Opt::new(u.0, u.0)).collect(), |p| p.units.clone(), |p, v| p.units = v.to_string()),
            later: None,
            when: None,
        },
        GRow {
            key: "sounds",
            label: "Sounds",
            hint: "Soft little sounds: a quest step done, an export finished, a no. Turn them off here if you like it quiet.",
            ctl: Switch(|p| p.sounds, |p, v| p.sounds = v),
            later: None,
            when: None,
        },
        GRow {
            key: "volume",
            label: "Volume",
            hint: "How loud the sounds are. Press Try to hear them.",
            ctl: Slider { min: 0.0, max: 100.0, step: 5.0, get: |p| (p.sound_volume * 100.0).round(), set: |p, v| p.sound_volume = clamp(v / 100.0, 0.0, 1.0), text: pct },
            later: None,
            when: Some(|p| p.sounds),
        },
        GRow {
            key: "reduceMotion",
            label: "Reduce motion",
            hint: "Stops the bouncing and fading. Frameling also does this when your computer asks for calm.",
            ctl: Switch(|p| p.reduce_motion, |p, v| p.reduce_motion = v),
            later: None,
            when: None,
        },
        GRow {
            key: "welcome",
            label: "Welcome sheet",
            hint: "Show the start page when Frameling opens.",
            ctl: Switch(|p| p.show_welcome, |p, v| p.show_welcome = v),
            later: None,
            when: None,
        },
        GRow { key: "tips", label: "Tips", hint: "A friendly tip in the status bar.", ctl: Switch(|p| p.show_tips, |p, v| p.show_tips = v), later: None, when: None },
        GRow {
            key: "explanations",
            label: "Explanations",
            hint: "The little lines that say what a panel or a setting is for. Off (the usual) tucks them behind the ? icons: point at one to read it. On keeps them in view.",
            ctl: Switch(|p| p.show_explanations, |p, v| p.show_explanations = v),
            later: None,
            when: None,
        },
        GRow {
            key: "switcher",
            label: "Workspace switcher",
            hint: "Which workspace you are in, beside the drawing's name. Tabs show them all at once, Chip shows just the one you are in, and Hidden leaves it to the View menu. A narrow window uses the chip.",
            ctl: Seg(seg::<()>(&[("tabs", "Tabs", None), ("chip", "Chip", None), ("off", "Hidden", None)]), |p| p.workspace_switcher.id().to_string(), |p, v| p.workspace_switcher = SwitcherLook::from_id(v).unwrap_or(SwitcherLook::Tabs)),
            later: None,
            when: None,
        },
        GRow {
            key: "rightSide",
            label: "Right side",
            hint: "Properties shows the settings for what you're doing, with the other panels on a labelled rail. Rail puts every panel on the rail. Tabs is the older row of tabs.",
            ctl: Seg(seg::<()>(&[("inspector", "Properties", None), ("rail", "Rail", None), ("tabs", "Tabs", None)]), |p| p.right_side.id().to_string(), |p, v| p.right_side = RightSide::from_id(v).unwrap_or(RightSide::Inspector)),
            later: None,
            when: None,
        },
        GRow {
            key: "toolRail",
            label: "Tool rail style",
            hint: "Two wide shows every tool, two across, in groups you can drag around. Stacked shows one button per group; press and hold it, or right-click, for the rest.",
            ctl: Seg(seg::<()>(&[("two", "Two wide", None), ("stacked", "Stacked", None)]), |p| p.tool_rail.id().to_string(), |p, v| p.tool_rail = ToolRail::from_id(v).unwrap_or(ToolRail::Two)),
            later: None,
            when: None,
        },
        GRow {
            key: "toolNames",
            label: "Tool group names",
            hint: "Each group of tools gets its name above it, and the rail starts wide enough to read them. Turn them off for a slimmer rail. A group you made and never named is just a divider either way.",
            ctl: Switch(|p| p.tool_names, |p, v| p.tool_names = v),
            later: None,
            when: None,
        },
        GRow {
            key: "toolSize",
            label: "Tool button size",
            hint: "How big the buttons on the tool rail are. Change the tools, in the View menu, has this too.",
            ctl: Seg(seg::<()>(&[("small", "Small", None), ("medium", "Medium", None), ("large", "Large", None)]), |p| p.tool_size.id().to_string(), |p, v| p.tool_size = ToolSize::from_id(v).unwrap_or(ToolSize::Medium)),
            later: None,
            when: None,
        },
        GRow {
            key: "toolsOffLayer",
            label: "Tools that do not work here",
            hint: "A tool that only works on vector layers has nothing to do on a pixel layer, and the other way round. Hide them leaves them off the rail, so it is shorter. Grey them out keeps every tool in its place.",
            ctl: Seg(seg::<()>(&[("hide", "Hide them", None), ("grey", "Grey them out", None)]), |p| p.tools_off_layer.id().to_string(), |p, v| p.tools_off_layer = OffLayer::from_id(v).unwrap_or(OffLayer::Hide)),
            later: None,
            when: None,
        },
        GRow { key: "quill", label: "Show Quill", hint: "Quill the hedgehog shows you round and cheers you on. Off hides him; his words still show.", ctl: Switch(|p| p.show_quill, |p, v| p.show_quill = v), later: None, when: None },
        GRow {
            key: "fadeTiles",
            label: "Fade tile copies",
            hint: "In tile mode, fade the copies round the tile you're drawing so it stands out. Off shows them exactly as a game would.",
            ctl: Switch(|p| p.fade_tile_copies, |p, v| p.fade_tile_copies = v),
            later: None,
            when: None,
        },
        GRow {
            key: "shareSize",
            label: "Tools share one size",
            hint: "Change the size of one tool and every other tool with a size gets it too, so the brush, pencil and eraser always match. Off gives each tool its own size.",
            ctl: Switch(|p| p.tools_share_size, |p, v| p.tools_share_size = v),
            later: None,
            when: None,
        },
        GRow {
            key: "mouseThins",
            label: "Mouse speed thins lines",
            hint: "With a mouse, vector lines get thinner the faster you draw, the way a pen gets thinner the lighter you press. Off, every line is as wide as its size says, so the brush and the pencil match.",
            ctl: Switch(|p| p.mouse_thins, |p, v| p.mouse_thins = v),
            later: None,
            when: None,
        },
        GRow {
            key: "thickOutlines",
            label: "Thicker pixel outlines",
            hint: "Pixel shapes (rectangle, ellipse, line, polygon, star) get an outline thicker than one pixel. Off keeps the classic one pixel line.",
            ctl: Switch(|p| p.pixel_thick_outlines, |p, v| p.pixel_thick_outlines = v),
            later: None,
            when: None,
        },
        GRow {
            key: "newPixelSize",
            label: "New pixel layer size",
            hint: "How wide each square is on a pixel layer you make from the Pixels and Vectors switch, when no other pixel layer is there to copy. Bigger squares, chunkier art.",
            ctl: Seg(["1", "2", "4", "8", "16", "32"].iter().map(|s| Opt::new(s, s)).collect(), |p| format!("{}", p.new_pixel_size), |p, v| p.new_pixel_size = v.parse().unwrap_or(NEW_PIXEL_DEFAULT)),
            later: None,
            when: None,
        },
        GRow {
            key: "outlineWidth",
            label: "Outline thickness",
            hint: "How many pixels thick the outline is. A filled shape keeps its fill; only the outline gets thicker.",
            ctl: Slider { min: OUTLINE_MIN, max: OUTLINE_MAX, step: 1.0, get: |p| p.pixel_outline_width, set: |p, v| p.pixel_outline_width = clamp_outline(Some(v)), text: |v| format!("{v} px") },
            later: None,
            when: Some(|p| p.pixel_thick_outlines),
        },
    ]
}

/// The control a row shows now.
pub fn control_for(r: &GRow, p: &Prefs) -> Control {
    match &r.ctl {
        Ctl::Switch(get, _) => Control::Switch { on: get(p) },
        Ctl::Seg(opts, get, _) => Control::Seg { options: opts.clone(), value: get(p) },
        Ctl::Slider { min, max, step, get, text, .. } => {
            let v = get(p);
            Control::Slider { value: v, min: *min, max: *max, step: *step, text: text(v) }
        }
    }
}

/// Writes what the person did into the preferences. True when something changed.
pub fn apply(r: &GRow, p: &mut Prefs, c: &Change) -> bool {
    match (&r.ctl, c) {
        (Ctl::Switch(_, set), Change::Switch(v)) => set(p, *v),
        (Ctl::Seg(opts, _, set), Change::Seg(id)) => match opts.iter().find(|o| &o.id == id) {
            Some(o) => set(p, &o.id),
            None => return false,
        },
        (Ctl::Slider { set, .. }, Change::Slider(v)) => set(p, *v),
        _ => return false,
    }
    true
}

/// Plays every sound once, a moment apart.
fn try_sounds(volume: f64) {
    std::thread::spawn(move || {
        for cue in crate::app::edit::cue::Cue::ALL {
            crate::app::edit::cue::play(cue, volume);
            std::thread::sleep(std::time::Duration::from_millis(900));
        }
    });
}

/// What the page asked the window to do.
#[derive(Default)]
pub struct PageOut {
    pub changed: bool,
    pub go: Option<super::pages::Page>,
    pub say: Option<String>,
    /// A help topic to open (a page's "How do I...?" button).
    pub help: Option<String>,
}

/// Draws the page.
pub fn show(pc: &mut PageCx, p: &mut Prefs) -> PageOut {
    let mut out = PageOut::default();
    pc.title("General");
    for r in rows() {
        if r.when.is_some_and(|w| !w(p)) {
            continue;
        }
        // The Theme row sits second, a button to the Themes page.
        let ctl = control_for(&r, p);
        if let Some(c) = pc.row(r.key, r.label, Some(r.hint), Some(ctl), r.later) {
            let changed = apply(&r, p, &c);
            out.changed |= changed;
            // A tick on Sounds, or a slide on Volume, lets you hear it.
            if changed && p.sounds && matches!((r.key, &c), ("sounds", Change::Switch(true)) | ("volume", Change::Slider(_))) {
                crate::app::edit::cue::play(crate::app::edit::cue::Cue::Step, p.sound_volume);
            }
        }
        if r.key == "uiScale" && p.ui_scale != 1.0 {
            let b = Control::Buttons(vec![Btn::new("Usual size").small()]);
            if let Some(Change::Button(_)) = pc.row("uiScaleUsual", "Usual size", Some("Back to 100%."), Some(b), None) {
                p.ui_scale = 1.0;
                out.changed = true;
            }
        }
        if r.key == "volume" {
            let b = Control::Buttons(vec![Btn::new("Try").small()]);
            if let Some(Change::Button(_)) = pc.row("soundsTry", "Try the sounds", Some("Plays each of them once, so you know what to expect."), Some(b), None) {
                try_sounds(p.sound_volume);
            }
        }
        if r.key == "newPixelSize" {
            let b = Control::Buttons(vec![Btn::new("Backup").small(), Btn::new("Restore").small()]);
            if let Some(Change::Button(i)) = pc.row("backup", "Your settings", Some("Everything you have set: themes, shortcuts, pen settings, workspaces and the answers you have given. Keep a copy, or put one back on another computer."), Some(b), None) {
                super::settings_file::ask(if i == 0 { super::settings_file::Ask::Backup } else { super::settings_file::Ask::Restore });
            }
        }
        if r.key == "mode" {
            let b = Control::Buttons(vec![Btn::new("Choose themes...").icon("palette")]);
            if let Some(Change::Button(_)) = pc.row("theme", "Theme", Some("Pick a theme for dark mode and one for light mode, or make your own."), Some(b), None) {
                out.go = Some(super::pages::Page::Themes);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str) -> GRow {
        rows().into_iter().find(|r| r.key == key).expect("a row")
    }

    #[test]
    fn what_a_row_reads_is_what_it_wrote() {
        let mut p = Prefs::default();
        assert!(apply(&row("mode"), &mut p, &Change::Seg("light".into())));
        assert_eq!(p.theme, ModePref::Light);
        assert!(apply(&row("look"), &mut p, &Change::Seg("crisp".into())));
        assert_eq!(p.look, Look::Crisp);
        assert!(apply(&row("uiScale"), &mut p, &Change::Slider(150.0)));
        assert_eq!(p.ui_scale, 1.5);
        assert!(apply(&row("uiScale"), &mut p, &Change::Slider(900.0)), "a slider can't go past its end");
        assert_eq!(p.ui_scale, 2.0);
        assert!(apply(&row("historySteps"), &mut p, &Change::Slider(1234.0)));
        assert_eq!(p.history_steps, 1234.0);
        assert!(apply(&row("explanations"), &mut p, &Change::Switch(true)));
        assert!(p.show_explanations);
        assert!(!apply(&row("look"), &mut p, &Change::Seg("wobbly".into())), "an answer that isn't an option does nothing");
        for key in ["mode", "look", "uiScale", "historySteps", "explanations"] {
            let r = row(key);
            assert!(r.later.is_none(), "{key} works in the native app");
            let _ = control_for(&r, &p);
        }
    }

    #[test]
    fn what_does_nothing_yet_says_so() {
        let all = rows();
        let live: Vec<_> = all.iter().filter(|r| r.later.is_none()).map(|r| r.key).collect();
        assert!(all.iter().all(|r| r.later.is_none()), "every setting works in the native app now");
        assert!(live.contains(&"mode") && live.contains(&"units") && live.contains(&"cleanTimeline"));
        assert!(all.iter().filter(|r| r.later.is_some()).all(|r| r.later.unwrap().ends_with('.')));
    }

    #[test]
    fn the_volume_only_shows_with_sounds_and_the_thickness_with_thick_outlines() {
        let mut p = Prefs::default();
        let all = rows();
        let shown = |p: &Prefs| all.iter().filter(|r| r.when.is_none_or(|w| w(p))).map(|r| r.key).collect::<Vec<_>>();
        assert!(shown(&p).contains(&"volume") && !shown(&p).contains(&"outlineWidth"));
        p.sounds = false;
        p.pixel_thick_outlines = true;
        assert!(!shown(&p).contains(&"volume") && shown(&p).contains(&"outlineWidth"));
    }
}

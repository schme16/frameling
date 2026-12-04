//! The commands that flip one preference and say so (`src/ui/commands.ts`, `explain/commands.ts`, `dockCommands.ts`,
//! `streamsafe/commands.ts`, `ui/sounds/commands.ts`): Show the explanations, Sounds on or off, Textures on or off, the workspace
//! switcher's look, Stream-safe mode and the shortcut sets. The shell owns the preferences, so these run as built-ins, and the menus
//! read their ticks from the same place.

use super::prefs::Prefs;
use crate::app::prefs::fields::SwitcherLook;
use fl_doc::keymap_sets::{keymap_set, KEYMAP_SETS};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrefCmd {
    Explanations,
    Sounds,
    Textures,
    ToolBar,
    StatusBar,
    StreamSafe,
    Switcher(&'static str),
    KeySet(&'static str),
}

/// Every one of these, with the command id it answers to.
pub fn all() -> Vec<(String, PrefCmd)> {
    let mut v = vec![
        ("view.explanations".to_string(), PrefCmd::Explanations),
        ("view.toggleSounds".to_string(), PrefCmd::Sounds),
        ("view.toggleTextures".to_string(), PrefCmd::Textures),
        ("view.toolBar".to_string(), PrefCmd::ToolBar),
        ("view.statusBar".to_string(), PrefCmd::StatusBar),
        ("view.streamSafe".to_string(), PrefCmd::StreamSafe),
    ];
    for look in ["tabs", "chip", "off"] {
        v.push((format!("view.workspaceSwitcher.{look}"), PrefCmd::Switcher(look)));
    }
    for s in KEYMAP_SETS {
        v.push((format!("keys.set.{}", s.id), PrefCmd::KeySet(s.id)));
    }
    v
}

impl PrefCmd {
    /// Is the box ticked in the menu?
    pub fn on(self, p: &Prefs) -> bool {
        match self {
            PrefCmd::Explanations => p.show_explanations,
            PrefCmd::Sounds => p.sounds,
            PrefCmd::Textures => p.show_textures,
            PrefCmd::ToolBar => p.tool_bar,
            PrefCmd::StatusBar => p.status_bar,
            PrefCmd::StreamSafe => p.stream_safe,
            PrefCmd::Switcher(look) => p.workspace_switcher.id() == look,
            PrefCmd::KeySet(id) => keymap_set(Some(&p.keymap_set)).id == id,
        }
    }

    /// Flips it, and gives the words for the toast.
    pub fn run(self, p: &mut Prefs) -> String {
        match self {
            PrefCmd::Explanations => {
                p.show_explanations = !p.show_explanations;
                if p.show_explanations { "The explanations are on show." } else { "The explanations are tucked behind the ? icons. Point at one to read it." }.into()
            }
            PrefCmd::Sounds => {
                p.sounds = !p.sounds;
                if p.sounds { "Sounds are on." } else { "Sounds are off." }.into()
            }
            PrefCmd::Textures => {
                p.show_textures = !p.show_textures;
                if p.show_textures { "Textures are on." } else { "Textures are off." }.into()
            }
            PrefCmd::ToolBar => {
                p.tool_bar = !p.tool_bar;
                if p.tool_bar { "The tool bar is on, above the canvas." } else { "The tool bar is hidden. The Tool options panel still has every setting." }.into()
            }
            PrefCmd::StatusBar => {
                p.status_bar = !p.status_bar;
                if p.status_bar { "The status bar is on, along the bottom." } else { "The status bar is hidden. Zoom, size and the rest are in their own places." }.into()
            }
            PrefCmd::StreamSafe => {
                p.stream_safe = !p.stream_safe;
                if p.stream_safe { "Stream-safe is on. File paths, names and keys show as stand-ins until you turn it off." } else { "Stream-safe is off. Everything shows as it really is." }.into()
            }
            PrefCmd::Switcher(look) => {
                p.workspace_switcher = SwitcherLook::from_id(look).unwrap_or(SwitcherLook::Tabs);
                String::new()
            }
            PrefCmd::KeySet(id) => {
                p.keymap_set = id.to_string();
                format!("Now using {} shortcuts.{}", keymap_set(Some(id)).label, if p.keymap.is_empty() { "" } else { " Your own changes are kept." })
            }
        }
    }
}

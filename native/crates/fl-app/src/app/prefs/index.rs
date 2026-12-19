//! The rows of Preferences, for the search box (`src/ui/prefsIndex.ts`). Each carries a few other names: what Photoshop, Aseprite,
//! Krita, Procreate, Flash and Clip Studio call the same thing, and what people say when they half remember it.
//!
//! Fixed rows, the other names for choices and features, and the switchable features come from the TypeScript as data
//! (`data/prefs/tables.json`; the native app has no feature host yet). The rest is built here from what the registry
//! holds: a row for each remembered answer, each feature, and each command the Keyboard page lists. The whole list is held to
//! `goldens/prefs/rows.json`.

use std::collections::HashMap;
use std::sync::LazyLock;

use fl_doc::choices::ChoiceDef;
use fl_doc::keys::{self, Overrides};
use fl_doc::registry::Command;
use serde_json::Value;

use super::pages::Page;
use crate::app::shell::data;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Setting,
    Choice,
    Feature,
    Command,
}

impl Kind {
    #[allow(dead_code)]
    pub fn id(self) -> &'static str {
        match self {
            Kind::Setting => "setting",
            Kind::Choice => "choice",
            Kind::Feature => "feature",
            Kind::Command => "command",
        }
    }
    fn from_id(s: &str) -> Kind {
        match s {
            "choice" => Kind::Choice,
            "feature" => Kind::Feature,
            "command" => Kind::Command,
            _ => Kind::Setting,
        }
    }
}

/// One row of one page, as the search sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct PrefRow {
    pub id: String,
    pub page: Page,
    /// The name on the row, as the page shows it.
    pub label: String,
    /// One short line about it, shown under the name and searched.
    pub hint: Option<String>,
    /// What other apps call it, and what people say.
    pub also: Vec<String>,
    /// The part of the page it sits under (a heading), searched like the page name.
    pub group: Option<String>,
    /// The words to look for on the page to light the row, when they are not the label.
    pub find: Option<String>,
    pub kind: Kind,
    /// A command's id, so the Keyboard page can scroll to it.
    pub command_id: Option<String>,
}

impl PrefRow {
    /// Reads a row from the TypeScript's own shape (the goldens).
    pub fn from_json(v: &Value) -> Option<PrefRow> {
        let s = |k: &str| v[k].as_str().map(str::to_string);
        Some(PrefRow {
            id: s("id")?,
            page: Page::from_id(v["page"].as_str()?)?,
            label: s("label")?,
            hint: s("hint"),
            also: v["also"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            group: s("group"),
            find: s("find"),
            kind: Kind::from_id(v["kind"].as_str().unwrap_or("setting")),
            command_id: s("commandId"),
        })
    }
}

/// A feature the Features page lists (`switchableFeatures()`): its name and what it is for.
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub id: String,
    pub name: String,
    pub about: String,
    /// One of the streaming ones, which live on the Streaming page.
    pub streaming: bool,
}

pub struct Tables {
    pub setting_rows: Vec<PrefRow>,
    pub choice_also: HashMap<String, Vec<String>>,
    pub feature_also: HashMap<String, Vec<String>>,
    pub features: Vec<Feature>,
    /// The groups of remembered answers that sit on the Streaming page, not Behaviour.
    pub stream_choice_groups: Vec<String>,
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(data::PREFS_TABLES).expect("tables.json");
    let also = |k: &str| -> HashMap<String, Vec<String>> { v[k].as_object().into_iter().flatten().map(|(id, a)| (id.clone(), strings(a))).collect() };
    Tables {
        setting_rows: v["settingRows"].as_array().into_iter().flatten().filter_map(PrefRow::from_json).collect(),
        choice_also: also("choiceAlso"),
        feature_also: also("featureAlso"),
        features: v["features"].as_array().into_iter().flatten().map(|f| Feature { id: f["id"].as_str().unwrap_or("").into(), name: f["name"].as_str().unwrap_or("").into(), about: f["about"].as_str().unwrap_or("").into(), streaming: f["streaming"].as_bool().unwrap_or(false) }).collect(),
        stream_choice_groups: strings(&v["streamChoiceGroups"]),
    }
});

pub fn tables() -> &'static Tables {
    &TABLES
}

/// The fixed rows, page by page, in the order the pages show them (`SETTING_ROWS`).
pub fn setting_rows() -> Vec<PrefRow> {
    TABLES.setting_rows.clone()
}

/// A row for each remembered answer (`choiceRows`).
pub fn choice_rows(choices: &[ChoiceDef]) -> Vec<PrefRow> {
    choices
        .iter()
        .map(|c| PrefRow {
            id: format!("behaviour.{}", c.id),
            page: if TABLES.stream_choice_groups.contains(&c.category) { Page::Streaming } else { Page::Behaviour },
            label: c.title.clone(),
            hint: Some(c.question.clone()),
            also: TABLES.choice_also.get(&c.id).cloned().unwrap_or_default(),
            group: Some(c.category.clone()),
            find: None,
            kind: Kind::Choice,
            command_id: None,
        })
        .collect()
}

/// A row for each feature that can be switched (`featureRows`).
pub fn feature_rows() -> Vec<PrefRow> {
    TABLES
        .features
        .iter()
        .map(|f| PrefRow {
            id: format!("features.{}", f.id),
            page: if f.streaming { Page::Streaming } else { Page::Features },
            label: f.name.clone(),
            hint: Some(f.about.clone()),
            also: TABLES.feature_also.get(&f.id).cloned().unwrap_or_default(),
            group: None,
            find: None,
            kind: Kind::Feature,
            command_id: None,
        })
        .collect()
}

/// The commands the Keyboard page lists, so a command can be found by name and the page scrolls to it (`commandRows`).
pub fn command_rows(commands: &[std::rc::Rc<Command>], overrides: &Overrides) -> Vec<PrefRow> {
    commands
        .iter()
        .filter(|c| c.hidden != Some(true))
        .map(|c| {
            let mut also = c.keywords.clone().unwrap_or_default();
            also.extend(keys::effective_keys(c.as_ref(), overrides));
            PrefRow {
                id: format!("keyboard.cmd.{}", c.id),
                page: Page::Keyboard,
                label: c.label.strip_suffix("...").unwrap_or(&c.label).to_string(),
                hint: None,
                also,
                group: Some(c.category.clone()),
                find: None,
                kind: Kind::Command,
                command_id: Some(c.id.clone()),
            }
        })
        .collect()
}

/// The rows of what only the native app has: the tablet's buttons and dials on the Pen and tablet page.
pub fn native_rows() -> Vec<PrefRow> {
    let row = |id: &str, label: &str, hint: &str, also: &[&str], find: &str| PrefRow {
        id: id.into(),
        page: Page::Pen,
        label: label.into(),
        hint: Some(hint.into()),
        also: also.iter().map(|s| s.to_string()).collect(),
        group: Some("Your tablet's buttons and dials".into()),
        find: Some(find.into()),
        kind: Kind::Setting,
        command_id: None,
    };
    vec![
        row("pen.tablet", "Your tablet's buttons and dials", "Teach Frameling what your tablet's buttons, keys and dials send, then say what each does.", &["kamvas", "huion", "wacom", "express keys", "pad", "dial", "wheel", "learn", "driver", "shortcut keys"], "Your tablet's buttons and dials"),
        PrefRow {
            id: "pen.wheel".into(),
            page: Page::Pen,
            label: "Tool wheel".into(),
            hint: Some("A ring of twelve places round your pointer, opened by holding the ` key or a pen button. Choose what each place does.".into()),
            also: ["radial", "pie menu", "quick menu", "ring", "flick", "backtick", "pen button", "barrel", "tools", "swap tools"].iter().map(|s| s.to_string()).collect(),
            group: Some("Tool wheel".into()),
            find: Some("Tool wheel".into()),
            kind: Kind::Setting,
            command_id: None,
        },
        PrefRow {
            id: "pen.colourwheel".into(),
            page: Page::Pen,
            label: "Colour wheel".into(),
            hint: Some("A ring of your colours round your pointer, opened by holding Shift and the ` key or a pen button. Flick toward one and let go.".into()),
            also: ["radial", "pie menu", "quick menu", "ring", "flick", "backtick", "pen button", "barrel", "colours", "swatches", "recent colours", "palette"].iter().map(|s| s.to_string()).collect(),
            group: Some("Colour wheel".into()),
            find: Some("Colour wheel".into()),
            kind: Kind::Setting,
            command_id: None,
        },
        PrefRow {
            id: "general.starting-colours".into(),
            page: Page::General,
            label: "Starting colours".into(),
            hint: Some("The pair of colours A and B you start with, and the pair Shift+D brings back: black and white, or a dark ink and your theme's highlight.".into()),
            also: ["colour a", "colour b", "default colours", "black and white", "reset colours", "shift d", "stroke", "fill", "ink", "first colours"].iter().map(|s| s.to_string()).collect(),
            group: None,
            find: Some("Starting colours".into()),
            kind: Kind::Setting,
            command_id: None,
        },
        row("pen.tablet.also", "Also do what a key normally does", "Keep a tablet key's usual job as well as the action you gave it.", &["tablet key", "pad", "shortcut"], "Also do what a key normally does"),
    ]
}

/// Every row there is right now: the fixed ones, the choices, the features, and the commands (`allPrefRows`). The guide picker
/// only has a row once there is more than one mascot to pick from, and there is one.
pub fn all_rows(commands: &[std::rc::Rc<Command>], choices: &[ChoiceDef], overrides: &Overrides) -> Vec<PrefRow> {
    let mut rows = setting_rows();
    rows.extend(choice_rows(choices));
    rows.extend(feature_rows());
    rows.extend(command_rows(commands, overrides));
    rows
}

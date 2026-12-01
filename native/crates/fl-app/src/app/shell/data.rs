//! The data the shell is built from: the registry's catalogue (every command, help topic, panel and tool as the Electron app
//! registers them), the themes, the menus and the icons. All of it is written by TypeScript (`test/native/registry.gen.test.ts`
//! and `shell.gen.test.ts`) into `native/goldens`, and is embedded here, so the native app and the goldens it is held to
//! can never drift apart.

use std::io::Read;

use fl_doc::choices::ChoiceDef;
use fl_doc::owners::Owners;
use fl_doc::registry::{Command, HelpTopic, PanelDef, Registry, Tool};
use serde_json::Value;

pub static CATALOGUE: &[u8] = include_bytes!("../../../../../goldens/registry/catalogue.json.gz");
/// The words of every help topic, by topic id (`help-bodies.json.gz`): in the program, read when the help is first opened.
pub static HELP_BODIES: &[u8] = include_bytes!("../../../../../goldens/registry/help-bodies.json.gz");
pub static THEMES: &str = include_str!("../../../../../goldens/shell/themes.json");
pub static MENUS: &str = include_str!("../../../../../goldens/shell/menus.json");
pub static PREFS_TABLES: &str = include_str!("../../../../../goldens/prefs/tables.json");
pub static ICONS: &str = include_str!("../../../../../goldens/shell/icons.json");

pub fn gunzip_json(bytes: &[u8]) -> Value {
    let mut s = String::new();
    flate2::read::GzDecoder::new(bytes).read_to_string(&mut s).expect("a gzip file");
    serde_json::from_str(&s).expect("json")
}

/// The registry with everything the Electron app registers in it, as data. A command has no `run` yet: the handler table
/// (`commands.rs`) says which ones the native app can do.
pub fn load_registry() -> Registry {
    load_catalogue().0
}

/// The registry, and the remembered-answer definitions beside it (what Preferences > Behaviour lists).
pub fn load_catalogue() -> (Registry, Vec<ChoiceDef>) {
    let cat = gunzip_json(CATALOGUE);
    let reg = Registry::new(Owners::new());
    for v in cat["commands"].as_array().into_iter().flatten() {
        if let Some(c) = Command::from_json(v) {
            reg.register_command(c);
        }
    }
    for v in cat["help"].as_array().into_iter().flatten() {
        if let Some(t) = HelpTopic::from_json(v) {
            reg.register_help(t);
        }
    }
    for v in cat["panels"].as_array().into_iter().flatten() {
        if let Some(p) = PanelDef::from_json(v) {
            reg.register_panel(p);
        }
    }
    for v in cat["tools"].as_array().into_iter().flatten() {
        if let Some(t) = Tool::from_json(v) {
            reg.register_tool(t);
        }
    }
    let choices = cat["choices"].as_array().into_iter().flatten().filter_map(ChoiceDef::from_json).collect();
    (reg, choices)
}

/// The help words as the registry takes them (`loadHelpBodies`).
pub fn help_bodies() -> std::collections::HashMap<String, String> {
    gunzip_json(HELP_BODIES).as_object().into_iter().flatten().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect()
}

//! The data the shell is built from: the registry's catalogue (every command, help topic, panel, tool and remembered-answer
//! question), the help words, the themes, the menus and the icons. It lives as plain files in `native/data/` (the catalogue in
//! `data/registry/`, one Markdown file a help topic in `data/help/`) and is embedded here. To add a command or a help topic, edit
//! those files; `cargo test` holds them to the rules (keys that clash, help that is too long, links that go nowhere).

use std::io::Read;

use fl_doc::choices::ChoiceDef;
use fl_doc::owners::Owners;
use fl_doc::registry::{Command, HelpTopic, PanelDef, Registry, Tool};
use serde_json::Value;

/// The catalogue, a file a kind, in the order the registry takes them.
pub static CATALOGUE: [(&str, &str); 5] = [
    ("commands", include_str!("../../../../../data/registry/commands.json")),
    ("help", include_str!("../../../../../data/registry/help.json")),
    ("panels", include_str!("../../../../../data/registry/panels.json")),
    ("tools", include_str!("../../../../../data/registry/tools.json")),
    ("choices", include_str!("../../../../../data/registry/choices.json")),
];
// The words of every help topic, by topic id, one `data/help/<id>.md` each (listed by build.rs): read when the help is first opened.
include!(concat!(env!("OUT_DIR"), "/help_bodies.rs"));

/// The whole catalogue as one object: `{commands, help, panels, tools, choices}`.
pub fn catalogue_json() -> Value {
    Value::Object(CATALOGUE.iter().map(|(k, text)| (k.to_string(), serde_json::from_str(text).unwrap_or_else(|e| panic!("data/registry/{k}.json: {e}")))).collect())
}
pub static THEMES: &str = include_str!("../../../../../data/shell/themes.json");
pub static MENUS: &str = include_str!("../../../../../data/shell/menus.json");
pub static PREFS_TABLES: &str = include_str!("../../../../../data/prefs/tables.json");
pub static ICONS: &str = include_str!("../../../../../data/shell/icons.json");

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
    let cat = catalogue_json();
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
    HELP_BODIES.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// The help words the native app shows: today's, with `QUILL_MORE` added to the end of the Quill topics that have more to point to.
pub fn help_bodies_native() -> std::collections::HashMap<String, String> {
    let mut words = help_bodies();
    for (topic, more) in QUILL_MORE {
        if let Some(body) = words.get_mut(*topic) {
            // The line of related topics a body ends with stays last.
            match body.rfind("\n\n").filter(|at| body[at + 2..].split_whitespace().all(|w| w.starts_with("help:"))) {
                Some(at) => body.insert_str(at, more),
                None => body.push_str(more),
            }
        }
    }
    words
}

/// What only the native Quill has, added to the end of today's Quill topics so each one points to the topics about it. Those topics
/// aren't in today's app, so the words are added here and not in `src/quillpet/help.bodies.ts`.
pub const QUILL_MORE: &[(&str, &str)] = &[
    (
        "quill-pet",
        "\n\n**More about Quill:** [he keeps you company](help:quill-company), [play with him](help:quill-play), [his window and lamp](help:quill-window), [doodling and new presents](help:quill-doodle), [his room items](help:quill-room-items), [a focus sprint](help:quill-focus), [who he grows into](help:quill-personality) and [his own window](help:quill-house-window).",
    ),
    (
        "quill-presents",
        "\n\n**New kinds:** as you two get closer he learns rainbow, ink stamp, sticker and postcard presents. See [Doodle together, and new presents](help:quill-doodle).",
    ),
];

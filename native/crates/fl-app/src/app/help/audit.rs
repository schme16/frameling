//! The rules the help and the shortcuts are held to, over the whole native app (the catalogue in `native/data/` and what
//! `extras.rs` adds): no two commands share a key in the same place, in any shortcut set; every command has a name and a
//! help topic; every topic has a picture or clip that is in `native/help` in both themes, and every file there is used;
//! every `help:` link goes to a topic (and heading) that exists; every shortcut a topic names is a real one; and no topic
//! rambles on. `cargo test -p fl-app audit -- --nocapture` prints the long-topics list as well.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use fl_doc::keymap_sets::KEYMAP_SETS;
use fl_doc::keys::{all_conflicts, layered_overrides, normalise_combo, Overrides};
use fl_doc::registry::Registry;
use regex::Regex;

use super::markdown::slug;
use super::media::media_files;

/// Words in a body before it shows in the long list; past `TOO_LONG` it fails.
const LONG: usize = 400;
const TOO_LONG: usize = 500;

/// The whole registry the app runs with, help words included.
fn registry() -> Registry {
    let (reg, _) = crate::app::shell::data::load_catalogue();
    crate::app::extras::add(&reg);
    reg.set_help_bodies(crate::app::shell::data::help_bodies_native());
    reg
}

fn help_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../help")
}

static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)```.*?```").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\]\(help:([^)\s]+)\)").unwrap());
static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^#{1,4}\s+(.*)$").unwrap());
// Ctrl+Shift+Z, Alt+2, Shift+comma. A gesture word after the plus (Shift+drag, Alt+click) isn't a key.
static COMBO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b((?:(?:Ctrl|Cmd|Mod|Alt|Option|Shift)\+)+(?:F\d{1,2}\b|[A-Za-z]+\b|[0-9]\b|[,./;'\[\]\\=`-]|\+))").unwrap());
// A lone key someone is told to press: "press **G**", "key `b`", "**F9**", "(B)" after a tool name.
static LONE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:[Pp]ress (?:\*\*|`)([A-Z0-9]|F\d{1,2})(?:\*\*|`)|key `([a-z0-9])`|\*\*(F\d{1,2})\*\*|\(([A-Z])\)(?:[\s,.:;)]|$))").unwrap());
const KEY_WORDS: &[&str] = &[
    "space", "enter", "tab", "esc", "escape", "delete", "del", "backspace", "home", "end", "pageup", "pagedown", "plus", "comma", "up", "down", "left", "right",
    "arrowup", "arrowdown", "arrowleft", "arrowright",
];

fn word_count(md: &str) -> usize {
    CODE.replace_all(md, "").split_whitespace().filter(|w| w.chars().any(|c| c.is_ascii_alphanumeric())).count()
}

/// The shortcuts named in a Markdown body, as written.
pub fn shortcuts_in(md: &str) -> Vec<String> {
    let mut out = Vec::new();
    for m in COMBO.captures_iter(md) {
        let all = &m[1];
        let cut = all[..all.len() - 1].rfind('+').map_or(0, |i| i + 1);
        let key = &all[cut..];
        let wordy = key.len() >= 2 && key.chars().all(|c| c.is_ascii_alphabetic());
        if wordy && !(key.starts_with('F') && key[1..].chars().all(|c| c.is_ascii_digit())) && !KEY_WORDS.contains(&key.to_lowercase().as_str()) {
            continue;
        }
        out.push(all.to_string());
    }
    for m in LONE.captures_iter(md) {
        if let Some(k) = (1..=4).find_map(|i| m.get(i)) {
            out.push(k.as_str().to_string());
        }
    }
    out
}

/// The `help:` links in a body, as `topic` or `topic#anchor`.
pub fn help_links_in(md: &str) -> Vec<String> {
    LINK.captures_iter(md).map(|m| m[1].to_string()).collect()
}

#[test]
fn reads_shortcuts_and_links_as_the_typescript_did() {
    assert_eq!(shortcuts_in("Press **Ctrl+Shift+Z**, or Shift+drag, or Alt+click. Press **G**. Then **F9**. The key `b`. Brush (B)."), ["Ctrl+Shift+Z", "G", "F9", "b", "B"]);
    assert_eq!(shortcuts_in("**Ctrl+=** and **Ctrl+-**, **Ctrl+]** and Shift+comma"), ["Ctrl+=", "Ctrl+-", "Ctrl+]", "Shift+comma"]);
    assert_eq!(help_links_in("See [a](help:undo) and [b](help:fill#tips) and [c](https://x.y)."), ["undo", "fill#tips"]);
    assert_eq!(word_count("one two\n```\nnot these\n```\nthree -"), 3);
}

#[test]
fn every_command_has_a_name_and_no_two_share_a_key_in_the_same_place() {
    let reg = registry();
    let cmds = reg.all_commands();
    for c in &cmds {
        assert!(!c.label.trim().is_empty(), "{} has no name", c.id);
    }
    for set in KEYMAP_SETS {
        let layered = layered_overrides(set.id, &cmds, &Overrides::new());
        let clashes: Vec<String> = all_conflicts(&cmds, &layered).into_iter().map(|(k, list)| format!("{k}: {}", list.iter().map(|c| c.id.as_str()).collect::<Vec<_>>().join(", "))).collect();
        assert!(clashes.is_empty(), "{} shortcuts clash:\n{}", set.label, clashes.join("\n"));
        let ids: HashSet<&str> = cmds.iter().map(|c| c.id.as_str()).collect();
        for (id, keys) in set.keys {
            assert!(ids.contains(id), "{}: {id} is not a command", set.label);
            for k in *keys {
                assert!(!normalise_combo(k).is_empty(), "{}: {id} {k}", set.label);
            }
        }
    }
}

/// Every id a menu lists is a real command (the catalogue plus what `extras.rs` adds), or a separator, a heading, a
/// `group:` the menus fill in, or a `sub:` that names a submenu that exists. (`file.quit` is added by `files/ctl.rs` when the app starts, off the Mac.)
#[test]
fn every_menu_entry_is_a_command_or_a_real_submenu() {
    let reg = registry();
    let menus: serde_json::Value = serde_json::from_str(crate::app::shell::data::MENUS).expect("menus.json");
    let subs = menus["submenus"].as_object().expect("submenus");
    let groups = ["group:tools", "group:panels", "group:workspaces"];
    let mut lists: Vec<(String, Vec<String>)> = Vec::new();
    let strings = |v: &serde_json::Value| -> Vec<String> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
    for m in menus["menus"].as_array().expect("menus") {
        lists.push((format!("menu {}", m["label"].as_str().unwrap_or("?")), strings(&m["items"])));
    }
    for (k, v) in subs {
        lists.push((format!("submenu {k}"), strings(&v["items"])));
    }
    for (k, v) in menus["contributed"].as_object().expect("contributed") {
        lists.push((format!("contributed to {k}"), strings(v)));
    }
    lists.push(("leftOut".into(), strings(&menus["leftOut"])));
    let mut problems: Vec<String> = Vec::new();
    for (where_, ids) in &lists {
        for id in ids {
            if id == "-" || id.starts_with("heading:") || groups.contains(&id.as_str()) {
                continue;
            }
            if let Some(key) = id.strip_prefix("sub:") {
                if !subs.contains_key(key) && !menus["contributed"].get(id).is_some() {
                    problems.push(format!("{where_}: {id} is not a submenu"));
                }
            } else if reg.get_command(id).is_none() && id != "file.quit" {
                problems.push(format!("{where_}: {id} is not a command"));
            }
        }
    }
    assert!(problems.is_empty(), "menus.json names things that don't exist:\n{}", problems.join("\n"));
}

#[test]
fn the_help_audit() {
    let reg = registry();
    let topics = reg.all_help();
    let bodies: HashMap<String, String> = topics.iter().map(|t| (t.id.clone(), reg.help_body(t))).collect();
    let slugs: HashMap<&str, HashSet<String>> = topics.iter().map(|t| (t.id.as_str(), HEADING.captures_iter(&bodies[&t.id]).map(|m| slug(&m[1])).collect())).collect();
    let mut problems: Vec<String> = Vec::new();

    // Every command has a topic.
    for c in reg.all_commands() {
        if c.help.is_none() {
            problems.push(format!("command {} has no help topic", c.id));
        }
    }

    // Every link goes somewhere.
    let mut check = |where_: &str, target: &str, problems: &mut Vec<String>| {
        let (id, anchor) = target.split_once('#').map_or((target, None), |(a, b)| (a, Some(b)));
        let ok = slugs.get(id).is_some_and(|s| anchor.is_none_or(|a| s.contains(a)));
        if !ok {
            problems.push(format!("{where_} -> help:{target} goes nowhere"));
        }
    };
    for t in &topics {
        for l in help_links_in(&bodies[&t.id]) {
            check(&t.id, &l, &mut problems);
        }
    }
    for c in reg.all_commands() {
        if let Some(h) = &c.help {
            check(&format!("command {}", c.id), h, &mut problems);
        }
    }
    for p in reg.all_panels() {
        if let Some(h) = &p.help {
            check(&format!("panel {}", p.id), h, &mut problems);
        }
    }

    // Every topic has a picture or clip, in both themes, and every file in native/help is used.
    let files: BTreeSet<String> = std::fs::read_dir(help_dir()).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|f| !f.starts_with('.')).collect();
    // The pictures of features kept out of sight for good (Interactives and the Godot add-on): kept, but no topic shows them.
    let mut used: HashSet<String> = ["edit-in-frameling", "export-interactives", "godot-addon"].iter().flat_map(|n| media_files(&format!("{n}.png"))).collect();
    for t in &topics {
        let Some(media) = &t.media else {
            problems.push(format!("topic {} has no picture or clip", t.id));
            continue;
        };
        for f in media_files(media) {
            if !files.contains(&f) {
                problems.push(format!("topic {} -> {f} is not in native/help", t.id));
            }
            used.insert(f);
        }
    }
    for f in &files {
        if !used.contains(f) {
            problems.push(format!("native/help/{f} is used by no topic"));
        }
    }

    // Every shortcut a topic names is a real one.
    let mut known: HashSet<String> = HashSet::new();
    for c in reg.all_commands() {
        for k in c.keys.iter().flatten() {
            known.insert(normalise_combo(k));
        }
    }
    for t in reg.all_tools() {
        if let Some(k) = &t.key {
            known.insert(normalise_combo(k));
        }
    }
    // Keys the window keeps, renaming a tile, and every key a shortcut set gives (the shortcut-sets topic names them).
    for k in ["Mod+W", "Mod+T", "F2"].into_iter().chain(KEYMAP_SETS.iter().flat_map(|s| s.keys.iter().flat_map(|(_, ks)| ks.iter().copied()))) {
        known.insert(normalise_combo(k));
    }
    for t in &topics {
        let mut seen = HashSet::new();
        for k in shortcuts_in(&bodies[&t.id]) {
            let n = normalise_combo(&k.replace("Option", "Alt"));
            if seen.insert(k.clone()) && !n.is_empty() && !known.contains(&n) {
                problems.push(format!("topic {} names {k}, which no command has", t.id));
            }
        }
    }

    // Nothing rambles on.
    let mut long = Vec::new();
    for t in &topics {
        let n = word_count(&bodies[&t.id]);
        if n > LONG {
            long.push(format!("{} ({n} words)", t.id));
        }
        if n > TOO_LONG {
            problems.push(format!("topic {} is {n} words: over {TOO_LONG}", t.id));
        }
    }
    if !long.is_empty() {
        println!("Long topics (over {LONG} words):\n  {}", long.join("\n  "));
    }

    assert!(problems.is_empty(), "{} help problems:\n{}", problems.len(), problems.join("\n"));
}

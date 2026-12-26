//! The shell held to what today's TypeScript does: the fuzzy matcher, the palette's ranking, the menus, the themes and the icons,
//! against `native/goldens/shell` (written by `test/native/shell.gen.test.ts`), and the keys and commands against the registry.

use std::collections::HashSet;
use std::io::Read;
use std::path::PathBuf;

use egui::{Key, Modifiers};
use fl_doc::keys::KeyEvent;
use fl_doc::registry::Command;
use serde_json::Value;

use super::commands::{CommandTable, Env, Handler};
use super::keyboard::{self, KeyCx, Keymap};
use super::localecmp::locale_compare;
use super::matcher;
use super::menus::{MenuData, MenuItem, ResolveCtx};
use super::palette::{self, Item, Kind, RankCtx};
use super::prefs::Prefs;
use super::theme::{self, Look, Mode, Palette, Themes};
use super::{data, icons};

fn goldens() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/shell")
}

fn load(name: &str) -> Value {
    // What the program embeds is in `native/data/shell`; the rest are checks in `native/goldens/shell`.
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/shell").join(name);
    let p = if data.exists() { data } else { goldens().join(name) };
    let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    if name.ends_with(".gz") {
        let mut s = String::new();
        flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut s).unwrap();
        serde_json::from_str(&s).unwrap()
    } else {
        serde_json::from_slice(&bytes).unwrap()
    }
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()
}

// ---------------------------------------------------------------- the matcher

#[test]
fn matcher_matches_match_ts() {
    let g = load("match.json.gz");
    for c in g["wordsOf"].as_array().unwrap() {
        assert_eq!(matcher::words_of(c["text"].as_str().unwrap()), strs(&c["out"]), "wordsOf {:?}", c["text"]);
    }
    for c in g["editDistance"].as_array().unwrap() {
        let (a, b, max) = (c["a"].as_str().unwrap(), c["b"].as_str().unwrap(), c["max"].as_u64().unwrap() as usize);
        assert_eq!(matcher::edit_distance(a, b, max) as u64, c["out"].as_u64().unwrap(), "editDistance {a} {b} {max}");
    }
    for c in g["inOrder"].as_array().unwrap() {
        assert_eq!(matcher::in_order(c["needle"].as_str().unwrap(), c["hay"].as_str().unwrap()), c["out"].as_bool().unwrap(), "inOrder {c}");
    }
    for c in g["scoreWord"].as_array().unwrap() {
        let q = c["q"].as_str().unwrap();
        assert_eq!(matcher::score_word(q, &strs(&c["words"])), c["out"].as_f64().unwrap(), "scoreWord {q} {}", c["words"]);
    }
    for c in g["sameSpelling"].as_array().unwrap() {
        let w = c["w"].as_str().unwrap();
        assert_eq!(matcher::same_spelling(w), c["out"].as_str().unwrap(), "sameSpelling {w}");
    }
    for p in g["typoBudget"].as_array().unwrap() {
        assert_eq!(matcher::typo_budget(p[0].as_u64().unwrap() as usize) as u64, p[1].as_u64().unwrap());
    }
}

// ---------------------------------------------------------------- the order words sort in

#[test]
fn locale_compare_matches_localecompare() {
    let g = load("palette.json.gz");
    for c in g["compare"].as_array().unwrap() {
        let (a, b) = (c["a"].as_str().unwrap(), c["b"].as_str().unwrap());
        let want = c["out"].as_i64().unwrap();
        let got = match locale_compare(a, b) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        };
        assert_eq!(got, want, "compare {a:?} {b:?}");
    }
    let mut labels = strs(&g["sortedLabels"]);
    let want = labels.clone();
    labels.reverse();
    labels.sort_by(|a, b| locale_compare(a, b));
    // The same order, except where two names compare equal (the sort is stable, so they keep the order they came in).
    for (a, b) in labels.iter().zip(want.iter()) {
        assert!(a == b || locale_compare(a, b).is_eq(), "sorted order differs: {a:?} vs {b:?}");
    }
}

// ---------------------------------------------------------------- the palette

fn items_for(shell_reg: &fl_doc::registry::Registry, sit: &Value) -> (Vec<Item>, HashSet<String>) {
    let enabled: HashSet<String> = strs(&sit["enabled"]).into_iter().collect();
    let on = |c: &Command| enabled.contains(&c.id);
    let items = palette::palette_items(shell_reg.all_commands(), &shell_reg.all_help(), &[], &on);
    (items, enabled)
}

#[test]
fn palette_items_and_ranking_match_palette_ts() {
    let g = load("palette.json.gz");
    let reg = data::load_registry();
    assert_eq!(g["constants"]["quietKeeps"].as_f64().unwrap(), palette::QUIET_KEEPS);
    assert_eq!(g["constants"]["commandEdge"].as_f64().unwrap(), palette::COMMAND_EDGE);
    assert_eq!(g["constants"]["namedBoost"].as_f64().unwrap(), palette::NAMED_BOOST);
    assert_eq!(g["constants"]["homeBoost"].as_f64().unwrap(), palette::HOME_BOOST);
    assert_eq!(g["constants"]["doorBoost"].as_f64().unwrap(), palette::DOOR_BOOST);
    assert_eq!(strs(&g["constants"]["starters"]), palette::STARTER_COMMANDS);
    for sit in g["situations"].as_array().unwrap() {
        let id = sit["id"].as_str().unwrap();
        let (items, _) = items_for(&reg, sit);
        let want: Vec<String> = sit["items"].as_array().unwrap().iter().map(|p| format!("{}:{}", p[0].as_str().unwrap(), p[1].as_str().unwrap())).collect();
        let got: Vec<String> = items.iter().map(Item::key).collect();
        assert_eq!(got, want, "palette items in {id}");
        let ctx = RankCtx { animated: sit["animated"].as_bool().unwrap(), families: palette::quiet_families(false) };
        let mut worst = 0usize;
        for c in sit["ranked"].as_array().unwrap() {
            let q = c["q"].as_str().unwrap();
            let hits = palette::rank_palette(q, &items, &["file.save".to_string()], 60, &ctx);
            let want = c["hits"].as_array().unwrap();
            assert_eq!(hits.len(), want.len(), "{id}: result count for {q:?}");
            for (n, (h, w)) in hits.iter().zip(want.iter()).enumerate() {
                let (kind, wid, score) = (w[0].as_str().unwrap(), w[1].as_str().unwrap(), w[2].as_f64().unwrap());
                assert!(h.item.kind.name() == kind && h.item.id == wid, "{id}: {q:?} place {n}: got {} {}, want {kind} {wid}", h.item.kind.name(), h.item.id);
                assert!((h.score - score).abs() < 1e-9, "{id}: {q:?} {wid}: score {} want {score}", h.score);
                assert_eq!(h.group, w[3].as_str(), "{id}: {q:?} {wid}: group");
            }
            worst = worst.max(hits.len());
        }
        assert!(worst > 0);
        for c in sit["empty"].as_array().unwrap() {
            let recent = strs(&c["recent"]);
            let hits = palette::rank_palette("", &items, &recent, 60, &ctx);
            let want = c["hits"].as_array().unwrap();
            assert_eq!(hits.len(), want.len(), "{id}: empty list with recent {recent:?}");
            for (n, (h, w)) in hits.iter().zip(want.iter()).enumerate() {
                assert!(h.item.id == w[1].as_str().unwrap() && h.group == w[3].as_str() && h.score == w[2].as_f64().unwrap(), "{id}: empty {recent:?} place {n}: got {} {:?}, want {}", h.item.id, h.group, w[1]);
            }
        }
    }
}

#[test]
fn quiet_families_hold_back_and_come_forward() {
    let reg = data::load_registry();
    let obs = reg.get_command("stream.obsLink").map(|c| Item::of_command(&c));
    let Some(obs) = obs else { return };
    let quiet = RankCtx { animated: true, families: palette::quiet_families(false) };
    let none = RankCtx { animated: true, families: Vec::new() };
    let plain = palette::score_item("link", &obs, &quiet);
    assert_eq!(plain, palette::score_item("link", &obs, &none) * palette::QUIET_KEEPS);
    // A streamer's word lifts it.
    assert!(palette::score_item("obs link", &obs, &quiet) > 0.0);
}

// ---------------------------------------------------------------- the menus

fn tree(items: &[MenuItem]) -> Value {
    Value::Array(
        items
            .iter()
            .map(|i| match i {
                MenuItem::Command(c) => Value::from(c.id.clone()),
                MenuItem::Separator => Value::from("-"),
                MenuItem::Heading(h) => Value::from(format!("heading:{h}")),
                MenuItem::Submenu { label, items } => serde_json::json!({ "sub": label, "items": tree(items) }),
            })
            .collect(),
    )
}

#[test]
fn menus_match_menus_ts() {
    let g = load("menus.json");
    let md = MenuData::from_json(&g);
    let reg = data::load_registry();
    assert_eq!(md.menus.len(), g["menus"].as_array().unwrap().len());
    for sit in g["situations"].as_array().unwrap() {
        let id = sit["id"].as_str().unwrap();
        let tool_enabled: std::collections::HashMap<String, bool> = sit["toolEnabled"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_bool().unwrap())).collect();
        // The golden knows which tools work on the picked layer; the tests ask the registry's tools by their layers.
        let layer_kind = reg.all_tools().iter().find_map(|t| (!tool_enabled[&t.id]).then(|| t.layers.clone())).map(|_| ());
        let _ = layer_kind;
        let by_layers = |layers: &[String]| reg.all_tools().iter().find(|t| t.layers == layers).map(|t| tool_enabled[&t.id]).unwrap_or(true);
        let dynamic: HashSet<String> = strs(&sit["dynamic"]).into_iter().collect();
        let ctx = ResolveCtx { data: &md, registry: &reg, tool_enabled: &by_layers, workspaces: strs(&sit["workspaces"]), dynamic: &dynamic, hidden: HashSet::new() };
        // Tools with the same layers must agree, or `by_layers` could not tell them apart.
        for t in reg.all_tools() {
            assert_eq!(by_layers(&t.layers), tool_enabled[&t.id], "tool {} in {id}", t.id);
        }
        let all = reg.all_commands();
        let named = ctx.listed_ids(&md.menus);
        let full: Vec<Value> = md.menus.iter().map(|m| (m.label.clone(), ctx.resolve_menu(m, &md.menus, &all, &named))).filter(|(l, items)| !items.is_empty() || l.starts_with("my-")).map(|(l, items)| serde_json::json!({ "label": l, "items": tree(&items) })).collect();
        assert_eq!(Value::Array(full), sit["full"], "menus before the still drawing trims them, in {id}");
        let still = !sit["animated"].as_bool().unwrap();
        let resolved: Vec<Value> = ctx.resolve_menus(still).into_iter().map(|(m, items)| serde_json::json!({ "label": m.label, "title": m.title(), "items": tree(&items) })).collect();
        assert_eq!(Value::Array(resolved), sit["resolved"], "the menu bar in {id}");
    }
}

#[test]
fn animation_kinds_match_the_gate() {
    let g = load("menus.json");
    let md = MenuData::from_json(&g);
    let reg = data::load_registry();
    for sit in g["situations"].as_array().unwrap() {
        for (id, kind) in sit["animationKinds"].as_object().unwrap() {
            let c = reg.get_command(id).unwrap();
            let k = match md.animation_kind(&c) {
                super::menus::AnimationKind::Open => "open",
                super::menus::AnimationKind::Makes => "makes",
                super::menus::AnimationKind::Offers => "offers",
                super::menus::AnimationKind::Needs => "needs",
            };
            assert_eq!(k, kind.as_str().unwrap(), "{id}");
        }
    }
}

// ---------------------------------------------------------------- the themes

#[test]
fn every_theme_parses_into_a_palette() {
    let themes = Themes::from_json(&load("themes.json"));
    assert_eq!(themes.list.len(), 24);
    assert_eq!(themes.pick(Mode::Dark, "nope").id, "midnight-sketchbook");
    // A dark theme in the light slot shows (the Advanced theme picking).
    assert_eq!(themes.pick(Mode::Light, "midnight-sketchbook").id, "midnight-sketchbook");
    assert_eq!(themes.pick(Mode::Light, "nope").id, "paper-and-honey");
    for t in &themes.list {
        for (k, v) in &t.tokens {
            if k.ends_with("shadow") || k == "shadow-small" {
                assert!(theme::parse_shadow(v).is_some(), "{} {k}: {v}", t.id);
            } else {
                assert!(theme::parse_hex(v).is_some(), "{} {k}: {v}", t.id);
            }
        }
        let p = Palette::from_theme(t);
        assert_ne!(p.panel, egui::Color32::MAGENTA, "{}", t.id);
        assert_eq!(p.mode, t.mode);
    }
}

#[test]
fn the_two_default_themes_are_the_css_ones() {
    // Midnight Sketchbook and Paper and Honey, as src/renderer/theme.css writes them.
    let themes = Themes::from_json(&load("themes.json"));
    let dark = Palette::from_theme(themes.get("midnight-sketchbook").unwrap());
    let light = Palette::from_theme(themes.get("paper-and-honey").unwrap());
    let hex = |s: &str| theme::parse_hex(s).unwrap();
    assert_eq!((dark.bg, dark.panel, dark.raised, dark.line, dark.text, dark.muted, dark.faint, dark.canvas_bg), (hex("#17151f"), hex("#211e2c"), hex("#322d43"), hex("#3a3550"), hex("#f4efe6"), hex("#b3aac4"), hex("#9d97b0"), hex("#121019")));
    assert_eq!((dark.chosen_bg, dark.chosen_fg, dark.accent, dark.danger), (hex("#ffc94a"), hex("#1d1b26"), hex("#9b7bff"), hex("#ff7b7b")));
    assert_eq!((light.bg, light.panel, light.raised, light.line, light.text, light.muted, light.faint, light.canvas_bg), (hex("#f3eee6"), hex("#fffaf2"), hex("#ffffff"), hex("#e2d8c7"), hex("#2a2533"), hex("#665e73"), hex("#71697c"), hex("#e8e1d5")));
    assert_eq!((light.accent, light.focus, light.danger, light.hover_bg), (hex("#b04f22"), hex("#a86200"), hex("#c93d3d"), hex("#f0e7d8")));
    assert_eq!(dark.shadow, theme::Drop { x: 0.0, y: 8.0, blur: 28.0, color: egui::Color32::from_rgba_unmultiplied(0, 0, 0, 89) });
    let cosy = Look::Cosy.metrics();
    let crisp = Look::Crisp.metrics();
    assert_eq!((cosy.radius, cosy.radius_small, cosy.gap, cosy.bar_h, cosy.control_h), (12.0, 8.0, 8.0, 46.0, 30.0));
    assert_eq!((crisp.radius, crisp.radius_small, crisp.gap, crisp.bar_h, crisp.control_h), (6.0, 4.0, 0.0, 38.0, 26.0));
}

#[test]
fn next_theme_goes_round_the_mode() {
    let themes = Themes::from_json(&load("themes.json"));
    let darks: Vec<&str> = themes.list.iter().filter(|t| t.mode == Mode::Dark).map(|t| t.id.as_str()).collect();
    assert_eq!(themes.next(Mode::Dark, darks[0]).unwrap().id, darks[1]);
    assert_eq!(themes.next(Mode::Dark, darks[darks.len() - 1]).unwrap().id, darks[0]);
    assert_eq!(themes.next(Mode::Dark, "unknown").unwrap().id, darks[0]);
}

#[test]
fn fonts_register_every_weight() {
    let defs = super::fonts::definitions();
    for look in [Look::Cosy, Look::Crisp] {
        for w in theme::WEIGHTS {
            let name = theme::family_name(look, w);
            assert!(defs.families.contains_key(&egui::FontFamily::Name(name.clone().into())), "{name}");
            assert!(defs.font_data.contains_key(&name), "{name}");
        }
    }
    assert_eq!(theme::family_name(Look::Cosy, 500), "nunito-400");
    assert_eq!(theme::family_name(Look::Crisp, 900), "inter-800");
}

/// Every script the interface looks for a font for, the letters a person might type, and an emoji.
const SAMPLES: &[(&str, &str)] = &[
    ("Japanese", "日本語のひらがなカタカナ"),
    ("Chinese", "中文简体字"),
    ("Korean", "한국어를씁니다"),
    ("Arabic", "العربية"),
    ("Hebrew", "עברית"),
    ("Thai", "ภาษาไทย"),
    ("Devanagari", "हिन्दी"),
    ("Emoji", "😀🎉👍"),
];

#[test]
fn the_fallback_chain_covers_what_the_computer_can_draw() {
    let found = fl_text::interface_fonts::find(&fl_text::interface_fonts::order_for(""));
    let defs = super::fonts::definitions_with(&found);
    // The frame that takes the fonts in, with and without the computer's: what the first frame after they arrive costs.
    for (label, d) in [("ours only", super::fonts::definitions()), ("with the computer's", defs.clone())] {
        let ctx = egui::Context::default();
        ctx.set_fonts(d);
        let t = std::time::Instant::now();
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        eprintln!("first frame, {label}: {:?}", t.elapsed());
    }
    let ctx = egui::Context::default();
    ctx.set_fonts(defs.clone());
    // Fonts load on the first frame.
    let mut out = ctx.run_ui(Default::default(), |_| {});
    out.textures_delta.clear();
    let mut covered = Vec::new();
    for (name, text) in SAMPLES {
        let have = found.iter().any(|f| fl_text::interface_fonts::maps(f.bytes.as_ref(), f.index, text));
        let mut all = true;
        for look in [Look::Cosy, Look::Crisp] {
            for w in theme::WEIGHTS {
                let id = egui::FontId::new(14.0, egui::FontFamily::Name(theme::family_name(look, w).into()));
                all &= ctx.fonts_mut(|f| f.has_glyphs(&id, text));
            }
        }
        let plain = ctx.fonts_mut(|f| f.has_glyphs(&egui::FontId::proportional(14.0), text));
        if have {
            assert!(all && plain, "{name} should draw as letters in every family");
            covered.push(*name);
        }
    }
    eprintln!("covered here: {covered:?}");
}

#[test]
fn the_computers_fonts_sit_behind_ours() {
    let found = fl_text::interface_fonts::find(&fl_text::interface_fonts::order_for(""));
    let defs = super::fonts::definitions_with(&found);
    let plain = super::fonts::definitions();
    for (family, chain) in &plain.families {
        let with = &defs.families[family];
        assert_eq!(&with[..chain.len()], &chain[..], "{family:?}: the letters we already had keep their fonts");
    }
    assert_eq!(defs.families[&egui::FontFamily::Name("nunito-400".into())][0], "nunito-400");
}

// ---------------------------------------------------------------- the icons

#[test]
fn every_icon_draws_something() {
    let g = load("icons.json");
    let ic = icons::Icons::from_json(&g);
    assert!(g.as_object().unwrap().len() >= 160);
    for name in g.as_object().unwrap().keys() {
        for px in [14u32, 18, 36] {
            let img = ic.rasterise(name, px).unwrap_or_else(|| panic!("{name} would not draw at {px}"));
            assert!(img.pixels.iter().any(|p| p.a() > 0), "{name} is blank at {px}");
            assert!(img.pixels.iter().all(|p| p.r() == p.a() || p.a() == 0 || p.r() > 0), "{name} is white with alpha");
        }
    }
    // An icon nobody drew is the plain dot.
    let dot = ic.rasterise("no-such-icon", 24).unwrap();
    assert!(dot.pixels[12 * 24 + 12].a() > 200);
}

#[test]
fn every_icon_the_registry_names_exists() {
    let g = load("icons.json");
    let ic = icons::Icons::from_json(&g);
    let reg = data::load_registry();
    for p in reg.all_panels() {
        assert!(ic.has(&p.icon), "panel {} wants icon {}", p.id, p.icon);
    }
    for t in reg.all_tools() {
        assert!(ic.has(&t.icon), "tool {} wants icon {}", t.id, t.icon);
    }
    for name in ["search", "check", "chevron-right", "help"] {
        assert!(ic.has(name), "{name}");
    }
}

// ---------------------------------------------------------------- the keys

fn ev(key: Key, physical: Option<Key>, m: Modifiers) -> KeyEvent {
    keyboard::key_event(key, physical, m)
}

fn combo(e: &KeyEvent, mac: bool) -> String {
    fl_doc::keys::combo_to_string(&fl_doc::keys::combo_from_event(e, mac).unwrap())
}

#[test]
fn egui_keys_become_the_same_combos_as_a_browsers() {
    let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
    let ctrl_shift = Modifiers { ctrl: true, command: true, shift: true, ..Default::default() };
    let shift = Modifiers { shift: true, ..Default::default() };
    let alt = Modifiers { alt: true, ..Default::default() };
    assert_eq!(combo(&ev(Key::Z, Some(Key::Z), ctrl), false), "Mod+z");
    assert_eq!(combo(&ev(Key::Z, Some(Key::Z), ctrl_shift), false), "Mod+Shift+z");
    assert_eq!(combo(&ev(Key::B, Some(Key::B), Modifiers::NONE), false), "b");
    assert_eq!(combo(&ev(Key::K, Some(Key::K), ctrl), false), "Mod+k");
    assert_eq!(combo(&ev(Key::F1, Some(Key::F1), Modifiers::NONE), false), "F1");
    assert_eq!(combo(&ev(Key::Tab, Some(Key::Tab), Modifiers::NONE), false), "Tab");
    assert_eq!(combo(&ev(Key::ArrowLeft, Some(Key::ArrowLeft), alt), false), "Alt+ArrowLeft");
    assert_eq!(combo(&ev(Key::Num0, Some(Key::Num0), ctrl), false), "Mod+0");
    // Shift and a symbol key: the character it makes is the combo, wherever the letter came from.
    assert_eq!(combo(&ev(Key::Comma, Some(Key::Comma), shift), false), "<");
    assert_eq!(combo(&ev(Key::Questionmark, Some(Key::Slash), shift), false), "?");
    assert_eq!(combo(&ev(Key::Exclamationmark, Some(Key::Num1), shift), false), "Shift+1");
    assert_eq!(combo(&ev(Key::Backslash, Some(Key::Backslash), ctrl), false), "Mod+\\");
    // Alt on a Mac changes the letter, so the key under the finger is read.
    let mac_alt = Modifiers { alt: true, mac_cmd: false, ..Default::default() };
    assert_eq!(combo(&ev(Key::Z, Some(Key::Z), mac_alt), true), "Alt+z");
    // Command on a Mac is Mod.
    let cmd = Modifiers { mac_cmd: true, command: true, ..Default::default() };
    assert_eq!(combo(&ev(Key::S, Some(Key::S), cmd), true), "Mod+s");
    // A letter with Shift is a capital to a browser, and the same shortcut to us.
    assert_eq!(ev(Key::A, Some(Key::A), shift).key, "A");
    assert_eq!(combo(&ev(Key::A, Some(Key::A), shift), false), "Shift+a");
}

fn table_with(ids: &[&str]) -> CommandTable {
    let mut t = CommandTable::with_builtins();
    for id in ids {
        t.register(id, Handler::new(|| {}));
    }
    t
}

#[test]
fn a_press_resolves_to_the_same_command_in_every_set() {
    let reg = data::load_registry();
    let table = table_with(&["edit.undo", "edit.redo", "file.save", "tools.brush"]);
    let enabled = |c: &Command| table.has(&c.id);
    for set in fl_doc::keymap_sets::KEYMAP_SETS {
        let km = Keymap::build(&reg, set.id, &Default::default());
        let layered = fl_doc::keys::layered_overrides(set.id, &reg.all_commands(), &Default::default());
        for c in reg.all_commands() {
            if !table.has(&c.id) {
                continue;
            }
            for k in fl_doc::keys::effective_keys(&c, &layered) {
                // Make the browser event the combo comes from, press it, and the command (or another that shares the key) answers.
                let combo = fl_doc::keys::parse_combo(&k).unwrap();
                let e = KeyEvent { key: combo.key.clone(), code: String::new(), ctrl: combo.mod_key, meta: false, alt: combo.alt, shift: combo.shift };
                let cx = KeyCx { pointer_over_canvas: true, ..Default::default() };
                let got = keyboard::resolve(&km, &e, false, cx, &enabled).unwrap_or_else(|| panic!("{} {k} in {}", c.id, set.id));
                assert!(km.get(&k).iter().any(|x| x.id == got.id), "{k} in {}", set.id);
            }
        }
    }
}

#[test]
fn the_rules_around_a_key_press() {
    let reg = data::load_registry();
    let table = table_with(&["edit.undo", "view.commandPalette", "tools.brush"]);
    let enabled = |c: &Command| table.has(&c.id);
    let km = Keymap::build(&reg, "frameling", &Default::default());
    let ctrl_z = KeyEvent { key: "z".into(), ctrl: true, ..Default::default() };
    let ctrl_k = KeyEvent { key: "k".into(), ctrl: true, ..Default::default() };
    let tab = KeyEvent { key: "Tab".into(), ..Default::default() };
    let b = KeyEvent { key: "b".into(), ..Default::default() };
    let r = |e: &KeyEvent, cx: KeyCx| keyboard::resolve(&km, e, false, cx, &enabled).map(|c| c.id.clone());
    let free = KeyCx::default();
    assert_eq!(r(&ctrl_z, free).as_deref(), Some("edit.undo"));
    // Typing in a text box: only a global command goes through. Undo is not global, the palette is.
    let typing = KeyCx { typing: true, ..free };
    assert_eq!(r(&ctrl_z, typing), None);
    assert_eq!(r(&ctrl_k, typing).as_deref(), Some("view.commandPalette"));
    // A big overlay is open: the same.
    let over = KeyCx { overlay: true, ..free };
    assert_eq!(r(&ctrl_z, over), None);
    assert_eq!(r(&ctrl_k, over).as_deref(), Some("view.commandPalette"));
    // Space is held: it is the pan key, and nothing else fires.
    assert_eq!(r(&ctrl_z, KeyCx { space_held: true, ..free }), None);
    assert_eq!(r(&KeyEvent { key: " ".into(), ..Default::default() }, free), None);
    // A command the native app doesn't do yet doesn't take the key.
    let none = CommandTable::with_builtins();
    let off = |c: &Command| none.has(&c.id);
    assert!(keyboard::resolve(&km, &ctrl_z, false, free, &off).is_none());
    // A bare Tab is a shortcut only over the canvas.
    let hide = reg.all_commands().iter().any(|c| c.keys.as_ref().is_some_and(|k| k.iter().any(|x| x == "Tab")));
    if hide {
        let t2 = table_with(&["view.hidePanels"]);
        let en2 = |c: &Command| t2.has(&c.id);
        assert!(keyboard::resolve(&km, &tab, false, KeyCx { pointer_over_canvas: false, ..free }, &en2).is_none());
        assert!(keyboard::resolve(&km, &tab, false, KeyCx { pointer_over_canvas: true, ..free }, &en2).is_some());
    }
    // A modifier on its own is no shortcut.
    assert_eq!(r(&KeyEvent { key: "Control".into(), ctrl: true, ..Default::default() }, free), None);
    let _ = b;
}

#[test]
fn a_different_set_changes_what_a_key_does() {
    let reg = data::load_registry();
    let table = table_with(&["tools.brush", "view.fit"]);
    let enabled = |c: &Command| table.has(&c.id);
    let own = Keymap::build(&reg, "frameling", &Default::default());
    let b = KeyEvent { key: "b".into(), ..Default::default() };
    assert_eq!(keyboard::resolve(&own, &b, false, KeyCx::default(), &enabled).map(|c| c.id.clone()).as_deref(), Some("tools.brush"));
    // The person's own change wins over the set.
    let mut personal = fl_doc::keys::Overrides::new();
    personal.insert("tools.brush".into(), vec!["j".into()]);
    let mine = Keymap::build(&reg, "frameling", &personal);
    assert!(keyboard::resolve(&mine, &b, false, KeyCx::default(), &enabled).is_none());
    let j = KeyEvent { key: "j".into(), ..Default::default() };
    assert_eq!(keyboard::resolve(&mine, &j, false, KeyCx::default(), &enabled).map(|c| c.id.clone()).as_deref(), Some("tools.brush"));
}

// ---------------------------------------------------------------- the handler table and what a command is now

#[test]
fn the_table_says_what_the_native_app_does() {
    let mut t = CommandTable::with_builtins();
    assert!(t.has("view.commandPalette") && t.has("view.toggleTheme") && t.has("view.nextTheme") && t.has("view.toggleLook"));
    assert!(!t.has("edit.undo"));
    t.register("edit.undo", Handler::new(|| {}).enabled(|| false));
    assert!(t.has("edit.undo"));
    t.unregister("edit.undo");
    assert!(!t.has("edit.undo"));
}

#[test]
fn tool_enabled_follows_the_layer_kind() {
    let mut env = Env::default();
    assert!(env.tool_enabled(&["pixel".to_string()]));
    env.layer_kind = Some("vector".into());
    assert!(env.tool_enabled(&["vector".to_string(), "pixel".to_string()]));
    assert!(!env.tool_enabled(&["pixel".to_string()]));
}

// ---------------------------------------------------------------- what is remembered

#[test]
fn prefs_round_trip_in_the_same_fields_as_the_electron_app() {
    let mut p = Prefs::default();
    p.theme = super::prefs::ModePref::Light;
    p.look = Look::Crisp;
    p.keymap_set = "flash".into();
    p.keymap.insert("edit.undo".into(), vec!["Mod+Y".into()]);
    p.note_recent("file.save");
    p.note_recent("edit.undo");
    p.note_recent("file.save");
    assert_eq!(p.recent, vec!["file.save".to_string(), "edit.undo".to_string()]);
    let j = p.to_json();
    for k in ["theme", "darkTheme", "lightTheme", "look", "keymapSet", "keymap"] {
        assert!(j.get(k).is_some(), "{k}");
    }
    let q = Prefs::from_json(&j);
    assert_eq!((q.theme, q.look, q.keymap_set.as_str(), q.keymap.len(), q.recent.len()), (p.theme, Look::Crisp, "flash", 1, 2));
    // Rubbish falls back to the defaults.
    let d = Prefs::from_json(&serde_json::json!({ "theme": 7, "look": "wobbly", "keymapSet": "nope" }));
    assert_eq!((d.look, d.keymap_set.as_str()), (Look::Cosy, "frameling"));
    let mut many = Prefs::default();
    for i in 0..20 {
        many.note_recent(&format!("a.{i}"));
    }
    assert_eq!(many.recent.len(), 8);
}

#[test]
fn the_registry_loads_what_the_electron_app_registers() {
    let reg = data::load_registry();
    assert_eq!(reg.all_commands().len(), 1070);
    assert_eq!(reg.all_help().len(), 343);
    assert_eq!(reg.all_panels().len(), 32);
    assert_eq!(reg.all_tools().len(), 60);
    let _ = Kind::Command;
}

/// What people would type to find the font maker, and what each must bring up in the first three.
#[test]
fn the_font_maker_is_found_by_plain_words() {
    let reg = data::load_registry();
    let items = palette::palette_items(reg.all_commands(), &reg.all_help(), &[], &|_| true);
    let ctx = RankCtx { animated: false, families: palette::quiet_families(false) };
    for (typed, id) in [("make a font", "font.new"), ("how do i make my own typeface", "font.new"), ("export font", "font.export"), ("ttf", "font.export"), ("bitmap font", "font.export"), ("kerning", "view.panel.font"), ("font panel", "view.panel.font")] {
        let top: Vec<String> = palette::rank_palette(typed, &items, &[], 3, &ctx).iter().map(|h| h.item.id.clone()).collect();
        assert!(top.iter().any(|t| t == id), "{typed}: {top:?}");
    }
}

/// What people would type to get their drawings working with git, and what each must bring up in the first three.
#[test]
fn the_git_set_up_is_found_by_plain_words() {
    let reg = data::load_registry();
    let items = palette::palette_items(reg.all_commands(), &reg.all_help(), &[], &|_| true);
    let ctx = RankCtx { animated: false, families: palette::quiet_families(false) };
    for typed in ["git", "github", "set up git", "how do i use git with my drawings", "version control", "merge conflict", "gitattributes", "git diff"] {
        let top: Vec<String> = palette::rank_palette(typed, &items, &[], 3, &ctx).iter().map(|h| h.item.id.clone()).collect();
        assert!(top.iter().any(|t| t == "file.gitSetUp"), "{typed}: {top:?}");
    }
}

// ---------------------------------------------------------------- the whole shell, driven by egui events

mod driven {
    use std::cell::Cell;
    use std::rc::Rc;

    use egui::{Event, Key, Modifiers, RawInput, Rect, pos2};

    use super::super::{Handler, Shell};
    use super::Prefs;
    use super::{Look, Mode};

    fn setup() -> (egui::Context, Shell) {
        let ctx = egui::Context::default();
        let shell = Shell::with_prefs(&ctx, Prefs::default(), false);
        (ctx, shell)
    }

    fn frame(ctx: &egui::Context, shell: &mut Shell, mut events: Vec<Event>) {
        // Every key but Space is let go in the same frame: egui marks a second press of a key still down as a repeat. Space stays held,
        // as the pan-key test wants.
        let ups: Vec<Event> = events.iter().filter_map(|e| match e {
            Event::Key { key, physical_key, pressed: true, modifiers, .. } if *key != Key::Space => Some(Event::Key { key: *key, physical_key: *physical_key, pressed: false, repeat: false, modifiers: *modifiers }),
            _ => None,
        }).collect();
        events.extend(ups);
        let raw = RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1400.0, 900.0))), events, ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            shell.begin(&ctx);
            shell.top_bar(ui);
            shell.overlays(&ctx);
        });
        // Nothing paints these, so the texture uploads are let go.
        out.textures_delta.clear();
    }

    fn press(key: Key, m: Modifiers) -> Event {
        Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: m }
    }

    /// The app's Mod key: Cmd on a Mac, Ctrl elsewhere.
    fn ctrl() -> Modifiers {
        if cfg!(target_os = "macos") { Modifiers { mac_cmd: true, command: true, ..Default::default() } } else { Modifiers { ctrl: true, command: true, ..Default::default() } }
    }

    fn counter() -> (Rc<Cell<u32>>, Handler) {
        let n = Rc::new(Cell::new(0));
        let m = n.clone();
        (n, Handler::new(move || m.set(m.get() + 1)))
    }

    #[test]
    fn ctrl_k_and_ctrl_shift_p_open_and_close_the_palette() {
        let (ctx, mut shell) = setup();
        frame(&ctx, &mut shell, vec![]);
        assert!(!shell.palette_open());
        frame(&ctx, &mut shell, vec![press(Key::K, ctrl())]);
        frame(&ctx, &mut shell, vec![]);
        assert!(shell.palette_open(), "Ctrl+K opens it");
        frame(&ctx, &mut shell, vec![press(Key::K, ctrl())]);
        assert!(!shell.palette_open(), "and Ctrl+K again puts it away, even though a text box has the keyboard");
        frame(&ctx, &mut shell, vec![press(Key::P, Modifiers { shift: true, ..ctrl() })]);
        assert!(shell.palette_open(), "Ctrl+Shift+P is the other way in");
        frame(&ctx, &mut shell, vec![press(Key::Escape, Modifiers::NONE)]);
        assert!(!shell.palette_open(), "Escape closes it");
    }

    #[test]
    fn a_question_from_the_file_side_takes_the_keys_so_escape_does_not_also_let_go_of_the_selection() {
        let (ctx, mut shell) = setup();
        let (n, h) = counter();
        shell.commands.register("select.none", h);
        frame(&ctx, &mut shell, vec![]);
        // Nothing is up: Escape is Deselect.
        frame(&ctx, &mut shell, vec![press(Key::Escape, Modifiers::NONE)]);
        assert_eq!(n.get(), 1, "Escape is Deselect when nothing is in the way");
        // A question or sheet is up (the file side draws it, and the shell is told): no shortcut runs behind it.
        shell.env.modal_up = true;
        frame(&ctx, &mut shell, vec![press(Key::Escape, Modifiers::NONE)]);
        assert_eq!(n.get(), 1, "Escape belongs to the question, which closes on it");
        shell.env.modal_up = false;
        frame(&ctx, &mut shell, vec![press(Key::Escape, Modifiers::NONE)]);
        assert_eq!(n.get(), 2, "and once it is gone Escape is Deselect again");
    }

    #[test]
    fn a_key_runs_its_command_once_and_only_when_the_native_app_does_it() {
        let (ctx, mut shell) = setup();
        let (n, h) = counter();
        frame(&ctx, &mut shell, vec![press(Key::Z, ctrl())]);
        assert_eq!(n.get(), 0, "nothing is registered, so nothing runs");
        shell.commands.register("edit.undo", h);
        frame(&ctx, &mut shell, vec![press(Key::Z, ctrl())]);
        assert_eq!(n.get(), 1);
        // Greyed by its own rule: the key is left alone.
        let (m, h2) = counter();
        shell.commands.register("edit.redo", h2.enabled(|| false));
        frame(&ctx, &mut shell, vec![press(Key::Z, Modifiers { shift: true, ..ctrl() })]);
        assert_eq!(m.get(), 0);
        // Ctrl+C arrives as a clipboard event, and is still the Copy command.
        let (c, h3) = counter();
        shell.commands.register("edit.copy", h3);
        frame(&ctx, &mut shell, vec![Event::Copy]);
        assert_eq!(c.get(), 1);
    }

    #[test]
    fn copy_cut_and_paste_go_where_a_part_of_the_window_sends_them() {
        let (ctx, mut shell) = setup();
        shell.env.animated = true;
        let (shapes, h) = counter();
        shell.commands.register("edit.copy", h);
        let (keys, hk) = counter();
        shell.commands.register("timeline.copyKeys", hk);
        let (pasted, hp) = counter();
        shell.commands.register("timeline.pasteKeys", hp);
        let over = std::rc::Rc::new(std::cell::Cell::new(false));
        let o = over.clone();
        shell.clipboard_route = Some(std::rc::Rc::new(move |id| if !o.get() { None } else { match id { "edit.copy" => Some("timeline.copyKeys"), "edit.paste" => Some("timeline.pasteKeys"), _ => None } }));
        frame(&ctx, &mut shell, vec![Event::Copy]);
        assert_eq!((shapes.get(), keys.get()), (1, 0), "away from the timeline it copies shapes");
        over.set(true);
        frame(&ctx, &mut shell, vec![Event::Copy]);
        assert_eq!((shapes.get(), keys.get()), (1, 1), "over the timeline it copies keys");
        frame(&ctx, &mut shell, vec![Event::Paste("a note".into())]);
        assert_eq!(pasted.get(), 1, "and pastes them");
    }

    #[test]
    fn pasting_the_picture_copy_left_is_the_paste_command_and_another_apps_picture_is_not() {
        let (ctx, mut shell) = setup();
        let (pasted, h) = counter();
        shell.commands.register("edit.paste", h);
        let pic = |w: usize| Event::PasteImage(std::sync::Arc::new(egui::ColorImage::filled([w, 4], egui::Color32::RED)));
        shell.copied_picture = Some([6, 4]);
        frame(&ctx, &mut shell, vec![pic(6)]);
        assert_eq!(pasted.get(), 1);
        frame(&ctx, &mut shell, vec![pic(9)]);
        assert_eq!(pasted.get(), 1, "a picture from another app doesn't paste the old copy");
        // On a vector or pixel layer, it is pasted in itself: Paste runs and finds it waiting.
        shell.key_layer = Some("pixel".into());
        frame(&ctx, &mut shell, vec![pic(9)]);
        assert_eq!(pasted.get(), 2);
        assert!(crate::app::draw::paste_in::outside_waiting());
        // Frameling's own copy is newer again: the waiting picture is let go.
        frame(&ctx, &mut shell, vec![pic(6)]);
        assert!(!crate::app::draw::paste_in::outside_waiting());
    }

    #[test]
    fn a_menu_key_does_nothing_while_the_palette_is_open_unless_it_is_global() {
        let (ctx, mut shell) = setup();
        let (n, h) = counter();
        shell.commands.register("edit.undo", h);
        frame(&ctx, &mut shell, vec![press(Key::K, ctrl())]);
        frame(&ctx, &mut shell, vec![]);
        frame(&ctx, &mut shell, vec![press(Key::Z, ctrl())]);
        assert_eq!(n.get(), 0);
    }

    #[test]
    fn the_palette_runs_the_command_it_is_pointed_at() {
        let (ctx, mut shell) = setup();
        let (n, h) = counter();
        shell.commands.register("file.save", h);
        frame(&ctx, &mut shell, vec![press(Key::K, ctrl())]);
        frame(&ctx, &mut shell, vec![]);
        shell.set_palette_query("save");
        frame(&ctx, &mut shell, vec![]);
        frame(&ctx, &mut shell, vec![press(Key::Enter, Modifiers::NONE)]);
        frame(&ctx, &mut shell, vec![]);
        assert!(!shell.palette_open(), "it puts itself away");
        assert_eq!(n.get(), 1, "and the command ran");
        assert_eq!(shell.prefs.recent.first().map(String::as_str), Some("file.save"), "and is the first in Recent");
    }

    #[test]
    fn a_greyed_row_explains_instead_of_running() {
        let (ctx, mut shell) = setup();
        frame(&ctx, &mut shell, vec![press(Key::K, ctrl())]);
        frame(&ctx, &mut shell, vec![]);
        shell.set_palette_query("onion");
        frame(&ctx, &mut shell, vec![]);
        frame(&ctx, &mut shell, vec![press(Key::Enter, Modifiers::NONE)]);
        assert!(shell.palette_open(), "a greyed command leaves the palette open");
    }

    #[test]
    fn the_theme_and_look_commands_change_the_style() {
        let (ctx, mut shell) = setup();
        frame(&ctx, &mut shell, vec![]);
        assert_eq!(shell.mode(), Mode::Dark);
        let dark_panel = ctx.global_style().visuals.panel_fill;
        shell.request("view.toggleTheme");
        frame(&ctx, &mut shell, vec![]);
        frame(&ctx, &mut shell, vec![]);
        assert_eq!(shell.mode(), Mode::Light);
        let light_panel = ctx.global_style().visuals.panel_fill;
        assert_ne!(dark_panel, light_panel);
        assert_eq!(light_panel, super::theme::parse_hex("#f3eee6").unwrap(), "Paper and Honey's page colour");
        assert!(!ctx.global_style().visuals.dark_mode);
        shell.request("view.nextTheme");
        frame(&ctx, &mut shell, vec![]);
        frame(&ctx, &mut shell, vec![]);
        assert_ne!(ctx.global_style().visuals.panel_fill, light_panel, "the next light theme looks different");
        assert_eq!(shell.look(), Look::Cosy);
        shell.request("view.toggleLook");
        frame(&ctx, &mut shell, vec![]);
        frame(&ctx, &mut shell, vec![]);
        assert_eq!(shell.look(), Look::Crisp);
        assert_eq!(ctx.global_style().visuals.menu_corner_radius, egui::CornerRadius::same(6));
    }

    #[test]
    fn a_menu_opens_and_lists_the_same_rows_as_the_bar_says() {
        let (ctx, mut shell) = setup();
        frame(&ctx, &mut shell, vec![]);
        shell.open_menu("File");
        frame(&ctx, &mut shell, vec![]);
        let menus = shell.resolve_menus();
        let titles: Vec<&str> = menus.iter().map(|(m, _)| m.title()).collect();
        assert_eq!(titles, ["File", "Edit", "View", "Tools", "Layers and artboards", "Animation", "Rigging", "Effects", "Streaming", "Help"]);
        // A key press for a command in an open menu is left alone unless it is global.
        let (n, h) = counter();
        shell.commands.register("edit.undo", h);
        frame(&ctx, &mut shell, vec![press(Key::Z, ctrl())]);
        assert_eq!(n.get(), 0);
        frame(&ctx, &mut shell, vec![press(Key::Escape, Modifiers::NONE)]);
        frame(&ctx, &mut shell, vec![press(Key::Z, ctrl())]);
        assert_eq!(n.get(), 1, "with the menu shut it runs");
    }

    #[test]
    fn a_held_space_is_the_pan_key_and_fires_nothing() {
        let (ctx, mut shell) = setup();
        let (n, h) = counter();
        shell.commands.register("edit.undo", h);
        frame(&ctx, &mut shell, vec![press(Key::Space, Modifiers::NONE)]);
        frame(&ctx, &mut shell, vec![press(Key::Z, ctrl())]);
        assert_eq!(n.get(), 0);
        frame(&ctx, &mut shell, vec![Event::Key { key: Key::Space, physical_key: Some(Key::Space), pressed: false, repeat: false, modifiers: Modifiers::NONE }]);
        frame(&ctx, &mut shell, vec![press(Key::Z, ctrl())]);
        assert_eq!(n.get(), 1);
    }

    /// The names on the bar, as the shell shows them after a frame.
    fn bar_titles(shell: &mut Shell) -> Vec<String> {
        shell.resolve_menus().iter().map(|(m, _)| m.title().to_string()).collect()
    }

    #[test]
    fn menu_changes_are_laid_over_the_menus_and_taken_back() {
        use super::super::menu_edits::{self as me, MenuEdits};
        let (ctx, mut shell) = setup();
        // The commands the first entries name need handlers to be listed, so give File a few.
        for id in ["file.new", "file.open", "file.save", "file.saveAs"] {
            shell.commands.register(id, Handler::new(|| {}));
        }
        frame(&ctx, &mut shell, vec![]);
        let plain = bar_titles(&mut shell);
        assert_eq!(plain.first().map(String::as_str), Some("File"));
        // Take file.save out of File and make a menu of your own with Undo in it.
        let shape = shell.menu_shape();
        let items = shape.lists["File"].clone();
        let at = items.iter().position(|e| e == "file.save").unwrap();
        let built = shape.defaults["File"].clone();
        let mut e = me::set_list(&MenuEdits::default(), "File", &me::remove_entry(&items, at as i64), &built);
        let (e2, id) = me::add_custom_menu(&e, "Mine", &shape.lists["bar"], &shape.defaults["bar"]);
        e = me::set_list(&e2, &id, &["edit.undo".to_string()], &[]);
        shell.commands.register("edit.undo", Handler::new(|| {}));
        shell.set_menu_edits(e);
        assert!(shell.menu_edits_dirty, "a change waits to be kept with the workspace");
        frame(&ctx, &mut shell, vec![]);
        let after = bar_titles(&mut shell);
        assert_eq!(after.last().map(String::as_str), Some("Mine"), "a menu of your own sits at the end of the bar: {after:?}");
        shell.open_menu("File");
        let labels = shell.menu_labels();
        assert!(labels.iter().any(|l| l == "Save as..."), "{labels:?}");
        assert!(!labels.iter().any(|l| l == "Save"), "Save is out of File, and does not come back at the bottom: {labels:?}");
        // And back.
        shell.set_menu_edits(MenuEdits::default());
        frame(&ctx, &mut shell, vec![]);
        assert_eq!(bar_titles(&mut shell), plain);
    }

    #[test]
    fn a_workspace_that_brings_changes_is_followed_but_ours_wait_to_be_kept() {
        use super::super::menu_edits::{self as me, MenuEdits};
        let (_ctx, mut shell) = setup();
        let brought = me::rename_key(&MenuEdits::default(), "File", "Drawing", "File");
        shell.sync_menu_edits(brought.clone());
        assert_eq!(shell.menu_edits, brought);
        assert!(bar_titles(&mut shell).iter().any(|t| t == "Drawing"));
        // Our own change is not overwritten by the dock's older state before it has been kept there.
        shell.set_menu_edits(MenuEdits::default());
        shell.sync_menu_edits(brought);
        assert!(shell.menu_edits.is_unchanged());
    }
}

#[test]
fn every_quill_remembered_answer_is_listed_on_the_behaviour_page_with_plain_words() {
    let ctx = egui::Context::default();
    let mut shell = super::Shell::with_prefs(&ctx, crate::app::shell::prefs::Prefs::default(), false);
    shell.add_native_features();
    let listed = shell.prefs_win.def_ids();
    for id in ["quill.presents", "quill.yours", "quill.lately", "quill.cowork", "quill.sounds", "quill.weather", "quill.personality"] {
        assert!(listed.iter().any(|l| l == id), "{id} is not on Preferences > Behaviour");
        let d = shell.prefs_win.choices.get_choice_def(id).unwrap_or_else(|| panic!("{id} has no definition"));
        assert_eq!(d.category, "Quill", "{id}");
        assert!(d.options.len() >= 2 && d.options.iter().all(|o| o.detail.is_some()), "{id} needs a plain sentence for each answer");
        for text in std::iter::once(&d.title).chain(std::iter::once(&d.question)).chain(d.options.iter().map(|o| &o.label)).chain(d.options.iter().filter_map(|o| o.detail.as_ref())) {
            assert!(!text.contains('\u{2014}') && !text.contains('\u{2013}'), "{id}: {text}");
        }
        assert!(shell.registry.get_help(d.help.as_deref().unwrap_or("")).is_some(), "{id} has no help topic");
    }
}

// ---------------------------------------------------------------- re-recording (FL_BLESS=1, see `app/bless.rs`)

/// Rewrites what the palette golden records about the registry (which commands it knows are on, its items, and the ranked answers),
/// leaving the situations as the TypeScript recorded them.
#[test]
fn bless_shell_palette() {
    if !crate::app::bless::on() {
        return;
    }
    let mut g = load("palette.json.gz");
    let reg = data::load_registry();
    let ids: Vec<String> = reg.all_commands().iter().map(|c| c.id.clone()).collect();
    let n_sits = g["situations"].as_array().unwrap().len();
    for si in 0..n_sits {
        let enabled = crate::app::bless::enabled(&g["situations"][si]["enabled"], &g["situations"][si]["items"], &ids);
        g["situations"][si]["enabled"] = enabled;
        let sit = g["situations"][si].clone();
        let (items, _) = items_for(&reg, &sit);
        g["situations"][si]["items"] = Value::Array(items.iter().map(|i| serde_json::json!([i.kind.name(), i.id])).collect());
        let ctx = RankCtx { animated: sit["animated"].as_bool().unwrap(), families: palette::quiet_families(false) };
        let same = |new: &[Value], old: &Value| {
            let old = old.as_array().unwrap();
            new.len() == old.len() && new.iter().zip(old).all(|(n, o)| n[0] == o[0] && n[1] == o[1] && n[3] == o[3] && (n[2].as_f64().unwrap() - o[2].as_f64().unwrap()).abs() < 1e-9)
        };
        for (key, queries) in [("ranked", true), ("empty", false)] {
            for (ci, c) in sit[key].as_array().unwrap().iter().enumerate() {
                let hits = if queries {
                    palette::rank_palette(c["q"].as_str().unwrap(), &items, &["file.save".to_string()], 60, &ctx)
                } else {
                    let recent: Vec<String> = c["recent"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
                    palette::rank_palette("", &items, &recent, 60, &ctx)
                };
                let new: Vec<Value> = hits.iter().map(|h| serde_json::json!([h.item.kind.name(), h.item.id, h.score, h.group])).collect();
                if !same(&new, &c["hits"]) {
                    g["situations"][si][key][ci]["hits"] = Value::Array(new);
                }
            }
        }
    }
    crate::app::bless::write("shell/palette.json.gz", &g);
}

/// Rewrites the menus' recorded situations (the menu bar as it resolves) in `data/shell/menus.json`.
#[test]
fn bless_menus() {
    if !crate::app::bless::on() {
        return;
    }
    let mut g = load("menus.json");
    let md = MenuData::from_json(&g);
    let reg = data::load_registry();
    let n = g["situations"].as_array().unwrap().len();
    for si in 0..n {
        let sit = g["situations"][si].clone();
        let tool_enabled: std::collections::HashMap<String, bool> = sit["toolEnabled"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_bool().unwrap())).collect();
        let by_layers = |layers: &[String]| reg.all_tools().iter().find(|t| t.layers == layers).map(|t| tool_enabled.get(&t.id).copied().unwrap_or(true)).unwrap_or(true);
        let dynamic: HashSet<String> = strs(&sit["dynamic"]).into_iter().collect();
        let ctx = ResolveCtx { data: &md, registry: &reg, tool_enabled: &by_layers, workspaces: strs(&sit["workspaces"]), dynamic: &dynamic, hidden: HashSet::new() };
        let all = reg.all_commands();
        let named = ctx.listed_ids(&md.menus);
        let full: Vec<Value> = md.menus.iter().map(|m| (m.label.clone(), ctx.resolve_menu(m, &md.menus, &all, &named))).filter(|(l, items)| !items.is_empty() || l.starts_with("my-")).map(|(l, items)| serde_json::json!({ "label": l, "items": tree(&items) })).collect();
        let still = !sit["animated"].as_bool().unwrap();
        let resolved: Vec<Value> = ctx.resolve_menus(still).into_iter().map(|(m, items)| serde_json::json!({ "label": m.label, "title": m.title(), "items": tree(&items) })).collect();
        g["situations"][si]["full"] = Value::Array(full);
        g["situations"][si]["resolved"] = Value::Array(resolved);
    }
    crate::app::bless::write_data("shell/menus.json", &g);
}

/// V is Select on every kind of layer: the key takes the Select for the layer you're on, where it always took the vector one.
#[test]
fn v_takes_the_select_for_the_layer_you_are_on() {
    let reg = data::load_registry();
    let table = table_with(&["tools.select", "tools.pixel-select", "tools.tile-select", "tools.brush"]);
    let km = Keymap::build(&reg, "frameling", &Default::default());
    let press = |key: &str, on: Option<&str>| {
        let e = KeyEvent { key: key.into(), code: String::new(), ctrl: false, meta: false, alt: false, shift: false };
        let cx = KeyCx { pointer_over_canvas: true, ..Default::default() };
        let can = |c: &Command| table.has(&c.id);
        keyboard::resolve(&km, &e, false, cx, &|c| can(c) && super::fits_layer(on, c.layers.as_deref()))
            .or_else(|| keyboard::resolve(&km, &e, false, cx, &can))
            .map(|c| c.id.clone())
    };
    assert_eq!(press("v", Some("vector")).as_deref(), Some("tools.select"));
    assert_eq!(press("v", Some("pixel")).as_deref(), Some("tools.pixel-select"));
    assert_eq!(press("v", Some("tilemap")).as_deref(), Some("tools.tile-select"));
    // No layer: the first, as before. A key with nothing for this layer still works.
    assert_eq!(press("v", None).as_deref(), Some("tools.select"));
    assert_eq!(press("b", Some("tilemap")).as_deref(), Some("tools.brush"));
}

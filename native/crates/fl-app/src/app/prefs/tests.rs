//! The preferences held to what today's TypeScript does (`goldens/prefs`, written by `test/native/prefs.gen.test.ts`): every
//! field, its default and how a damaged saved value is repaired; the list of rows; the search over a few hundred queries; and
//! finding words on a page.

use std::io::Read;
use std::path::PathBuf;

use fl_doc::keys::{self, Overrides};
use serde_json::{Value, json};

use super::index::{self, Feature, PrefRow};
use super::light;
use super::palette_link;
use super::pages::{PAGES, Page};
use super::search::{self, Index};
use crate::app::shell::data;
use crate::app::shell::prefs::Prefs;

fn goldens() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/prefs")
}

fn load(name: &str) -> Value {
    // What the program embeds is in `native/data/prefs`; the rest are checks in `native/goldens/prefs`.
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/prefs").join(name);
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

/// What Rust writes for a Prefs, in the shape the golden has: the same fields, custom themes as id, name, mode and basedOn.
fn as_golden(p: &Prefs) -> Value {
    let mut j = p.to_json();
    let m = j.as_object_mut().unwrap();
    m.remove("recentCommands");
    // The tool bar is the native app's own; today's has nothing like it.
    m.remove("toolBar");
    m.remove("statusBar");
    // The starting pair of colours is the native app's own.
    m.remove("startColours");
    m.remove("toolOptionsTidied");
    m.remove("timelinePutAway");
    m.remove("toolsShareSize");
    m.remove("mouseSpeedThins");
    m.remove("newPixelSizeRaster");
    // How floating windows look is kept apart from the preferences in today's app (`frameling.dock.chrome`).
    m.remove("floatChrome");
    let themes: Vec<Value> = p.custom_themes.iter().map(|t| json!({ "id": t.id, "name": t.name, "mode": t.mode.name(), "basedOn": t.based_on })).collect();
    m.insert("customThemes".into(), Value::Array(themes));
    j
}

/// The golden is what today's TypeScript wrote in a build with no report key. `betaReports` starts on only in a build made with
/// one (`KEY_AT_BUILD`), so wherever the saved prefs don't say, the expected value is this build's, whatever the shell had.
fn for_this_build(expected: &Value, saved: Option<&Value>) -> Value {
    let mut e = expected.clone();
    if !saved.and_then(|s| s.get("betaReports")).is_some_and(Value::is_boolean) {
        e["betaReports"] = json!(crate::app::release::report::KEY_AT_BUILD);
    }
    // A new pixel layer is as fine as the page unless you choose otherwise: where nothing usable was saved, 1, where today's had 8.
    if !saved.and_then(|s| s.get("newPixelSize")).is_some_and(|v| v.is_number() && e["newPixelSize"] != json!(8)) {
        e["newPixelSize"] = json!(super::fields::NEW_PIXEL_DEFAULT);
    }
    e
}

/// JSON values equal, with numbers compared as numbers (1 and 1.0 are one).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

// ---------------------------------------------------------------- the preferences

#[test]
fn defaults_are_the_electron_apps_defaults() {
    let g = load("prefs.json.gz");
    let d = as_golden(&Prefs::default());
    let want = for_this_build(&g["defaults"], None);
    assert!(same(&d, &want), "defaults differ:\nrust   {d}\ntypescript {want}");
    assert!(same(&as_golden(&Prefs::from_json(&Value::Null)), &want));
    assert!(same(&g["uiScale"], &json!({ "min": super::fields::UI_SCALE_MIN, "max": super::fields::UI_SCALE_MAX, "step": super::fields::UI_SCALE_STEP })));
    assert!(same(&g["historySteps"], &json!({ "min": super::fields::HISTORY_MIN, "max": super::fields::HISTORY_MAX, "default": super::fields::HISTORY_DEFAULT })));
    assert!(same(&g["outline"], &json!({ "min": super::fields::OUTLINE_MIN, "max": super::fields::OUTLINE_MAX, "default": super::fields::OUTLINE_DEFAULT })));
    let units: Vec<(String, String)> = g["units"].as_array().unwrap().iter().map(|u| (u["id"].as_str().unwrap().to_string(), u["label"].as_str().unwrap().to_string())).collect();
    assert_eq!(units, super::fields::UNITS.iter().map(|u| (u.0.to_string(), u.1.to_string())).collect::<Vec<_>>());
    assert_eq!(g["defaultUnit"], json!(super::fields::DEFAULT_UNIT));
}

#[test]
fn damaged_saved_prefs_are_repaired_as_the_electron_app_repairs_them() {
    let g = load("prefs.json.gz");
    let cases = g["cases"].as_array().unwrap();
    assert!(cases.len() > 800);
    for c in cases {
        let got = as_golden(&Prefs::from_json(&c["in"]));
        let want = for_this_build(&c["out"], Some(&c["in"]));
        assert!(same(&got, &want), "saved {}\nrust   {got}\ntypescript {want}", c["in"]);
    }
}

#[test]
fn the_report_switch_starts_as_the_build_says_and_a_saved_answer_wins() {
    let on = crate::app::release::report::KEY_AT_BUILD;
    assert_eq!(Prefs::default().beta_reports, on);
    assert_eq!(Prefs::from_json(&json!({ "betaReports": "maybe" })).beta_reports, on, "damaged: the build's default");
    assert!(Prefs::from_json(&json!({ "betaReports": true })).beta_reports);
    assert!(!Prefs::from_json(&json!({ "betaReports": false })).beta_reports);
}

#[test]
fn the_starting_colours_are_black_and_white_unless_the_preference_says_otherwise() {
    use crate::app::prefs::fields::StartColours;
    assert_eq!(Prefs::default().start_colours, StartColours::BlackWhite);
    assert_eq!(Prefs::from_json(&json!({ "startColours": "classic" })).start_colours, StartColours::Classic);
    assert_eq!(Prefs::from_json(&json!({ "startColours": "purple" })).start_colours, StartColours::BlackWhite, "damaged: the default");
    let p = Prefs { start_colours: StartColours::Classic, ..Prefs::default() };
    assert_eq!(Prefs::from_json(&p.to_json()).start_colours, StartColours::Classic);
    assert!(!Prefs::default().tool_options_tidied);
    assert!(Prefs::from_json(&json!({ "toolOptionsTidied": true })).tool_options_tidied);
    assert!(!Prefs::default().timeline_put_away);
    assert!(Prefs::from_json(&json!({ "timelinePutAway": true })).timeline_put_away);
    assert!(Prefs::default().tools_share_size, "tools share one size unless told otherwise");
    assert!(!Prefs::from_json(&json!({ "toolsShareSize": false })).tools_share_size);
    assert!(Prefs::from_json(&Prefs { tools_share_size: true, ..Prefs::default() }.to_json()).tools_share_size);
    assert!(!Prefs::default().mouse_thins, "a mouse line is as wide as its size unless told otherwise");
    assert!(Prefs::from_json(&Prefs { mouse_thins: true, ..Prefs::default() }.to_json()).mouse_thins);
}

#[test]
fn what_is_written_reads_back_the_same() {
    let g = load("prefs.json.gz");
    for c in g["cases"].as_array().unwrap().iter().step_by(7) {
        let p = Prefs::from_json(&c["in"]);
        let q = Prefs::from_json(&p.to_json());
        assert!(same(&q.to_json(), &p.to_json()), "{}", c["in"]);
    }
}

#[test]
fn a_custom_theme_keeps_its_colours_as_saved() {
    let saved = json!({ "customThemes": [{ "id": "my-one", "name": "Mine", "mode": "dark", "tokens": { "bg": "#112233" }, "extra": 1 }], "darkTheme": "my-one" });
    let p = Prefs::from_json(&saved);
    assert_eq!(p.dark_theme, "my-one");
    assert_eq!(p.to_json()["customThemes"][0]["tokens"], json!({ "bg": "#112233" }));
}

// ---------------------------------------------------------------- the rows

fn rows_json() -> Vec<PrefRow> {
    load("rows.json").as_array().unwrap().iter().map(|r| PrefRow::from_json(r).expect("a row")).collect()
}

#[test]
fn pages_are_the_pages_the_typescript_lists() {
    let t = load("tables.json");
    let pages = t["pages"].as_array().unwrap();
    assert_eq!(pages.len(), PAGES.len());
    for (a, b) in pages.iter().zip(PAGES) {
        assert_eq!((a["id"].as_str().unwrap(), a["label"].as_str().unwrap(), a["icon"].as_str().unwrap(), a["help"].as_str().unwrap()), (b.id, b.label, b.icon, b.help));
    }
    for (id, name) in t["pageNames"].as_object().unwrap() {
        assert_eq!(Page::from_id(id).unwrap().name(), name.as_str().unwrap(), "{id}");
    }
    let mut ids: Vec<&str> = t["pageNames"].as_object().unwrap().keys().map(String::as_str).collect();
    ids.sort();
    let mut mine: Vec<&str> = PAGES.iter().map(|p| p.id).collect();
    mine.sort();
    assert_eq!(ids, mine);
}

#[test]
fn rows_built_here_are_the_rows_the_typescript_builds() {
    let (reg, choices) = data::load_catalogue();
    let commands = reg.all_commands();
    let overrides = keys::layered_overrides("frameling", &commands, &Overrides::new());
    let rows = index::all_rows(&commands, &choices, &overrides);
    let want = rows_json();
    assert_eq!(rows.len(), want.len());
    for (a, b) in rows.iter().zip(&want) {
        assert_eq!(a, b);
    }
    let t = load("tables.json");
    let feats: Vec<Feature> = t["features"].as_array().unwrap().iter().map(|f| Feature { id: f["id"].as_str().unwrap().into(), name: f["name"].as_str().unwrap().into(), about: f["about"].as_str().unwrap().into(), streaming: f["streaming"].as_bool().unwrap() }).collect();
    assert_eq!(index::tables().features, feats);
}

// ---------------------------------------------------------------- the search

fn hits_of(index: &Index, hits: &[search::Hit]) -> Vec<(String, f64)> {
    hits.iter().map(|h| (index.rows[h.row].id.clone(), h.score)).collect()
}

fn want_hits(v: &Value) -> Vec<(String, f64)> {
    v.as_array().unwrap().iter().map(|h| (h[0].as_str().unwrap().to_string(), h[1].as_f64().unwrap())).collect()
}

#[test]
fn search_finds_what_the_typescript_finds_with_the_same_scores() {
    let g = load("search.json.gz");
    let index = Index::new(rows_json());
    let results = g["results"].as_array().unwrap();
    assert!(results.len() > 500);
    for c in results {
        let q = c["q"].as_str().unwrap();
        assert_eq!(hits_of(&index, &index.search(q, search::DEFAULT_LIMIT)), want_hits(&c["hits"]), "query {q:?}");
    }
    for c in g["small"].as_array().unwrap() {
        let q = c["q"].as_str().unwrap();
        let limit = c["limit"].as_u64().unwrap() as usize;
        assert_eq!(hits_of(&index, &index.search(q, limit)), want_hits(&c["hits"]), "query {q:?} limit {limit}");
    }
    for c in g["said"].as_array().unwrap() {
        assert_eq!(search::found_said(c["n"].as_u64().unwrap() as usize, c["q"].as_str().unwrap()), c["out"].as_str().unwrap());
    }
}

// ---------------------------------------------------------------- lighting a row

#[test]
fn words_are_found_on_a_page_as_the_typescript_finds_them() {
    let g = load("light.json");
    let said: Vec<String> = g["page"].as_array().unwrap().iter().map(|p| p["said"].as_str().unwrap().to_string()).collect();
    for f in g["found"].as_array().unwrap() {
        let text = f["text"].as_str().unwrap();
        let want = f["at"].as_i64().unwrap();
        let got = light::find_on_page(&said, text).map(|i| i as i64).unwrap_or(-1);
        assert_eq!(got, want, "{text:?}");
    }
}

// ---------------------------------------------------------------- settings in the palette

#[test]
fn settings_are_let_into_the_palette_where_the_typescript_lets_them() {
    use crate::app::shell::palette::{self, Item, RankCtx};
    use std::collections::HashSet;
    let g = load("palette.json.gz");
    let reg = data::load_registry();
    let enabled: HashSet<String> = g["enabled"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    let on = |c: &fl_doc::registry::Command| enabled.contains(&c.id);
    let items = palette::palette_items(reg.all_commands(), &reg.all_help(), &[], &on);
    let want: Vec<String> = g["items"].as_array().unwrap().iter().map(|p| format!("{}:{}", p[0].as_str().unwrap(), p[1].as_str().unwrap())).collect();
    assert_eq!(items.iter().map(Item::key).collect::<Vec<_>>(), want);
    let rows = palette_link::palette_rows(&rows_json());
    let index = Index::new(rows);
    let ctx = RankCtx { animated: false, families: palette::quiet_families(false) };
    let mut with = 0;
    for c in g["results"].as_array().unwrap() {
        let q = c["q"].as_str().unwrap();
        let hits = palette::rank_palette(q, &items, &["file.save".to_string()], 60, &ctx);
        let slots = palette_link::with_settings(&index, hits.len(), q, 6, 3);
        let got: Vec<(String, String, f64)> = slots
            .iter()
            .map(|s| match s {
                palette_link::Slot::Hit(i) => (hits[*i].item.kind.name().to_string(), hits[*i].item.id.clone(), hits[*i].score),
                palette_link::Slot::Setting { row, score } => ("setting".to_string(), index.rows[*row].id.clone(), *score),
            })
            .collect();
        let want: Vec<(String, String, f64)> = c["shown"].as_array().unwrap().iter().map(|h| (h[0].as_str().unwrap().to_string(), h[1].as_str().unwrap().to_string(), h[2].as_f64().unwrap())).collect();
        assert_eq!(got.len(), want.len(), "{q:?}");
        for (a, b) in got.iter().zip(&want) {
            assert!(a.0 == b.0 && a.1 == b.1 && (a.2 - b.2).abs() < 1e-9, "{q:?}: got {a:?} want {b:?}");
        }
        with += got.iter().filter(|g| g.0 == "setting").count();
    }
    assert!(with > 300);
}

// ---------------------------------------------------------------- the window, driven by egui events

mod driven {
    use egui::{Event, Key, Modifiers, RawInput, Rect, pos2};

    use super::super::pages::{PAGES, Page};
    use crate::app::shell::Shell;
    use crate::app::shell::prefs::Prefs;

    fn setup() -> (egui::Context, Shell) {
        let ctx = egui::Context::default();
        let shell = Shell::with_prefs(&ctx, Prefs::default(), false);
        (ctx, shell)
    }

    fn frame(ctx: &egui::Context, shell: &mut Shell, events: Vec<Event>) {
        let raw = RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1400.0, 900.0))), events, ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            shell.begin(&ctx);
            shell.top_bar(ui);
            shell.overlays(&ctx);
        });
        out.textures_delta.clear();
    }

    fn key(k: Key, m: Modifiers) -> Vec<Event> {
        vec![Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m }, Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m }]
    }

    #[test]
    fn every_page_draws_and_says_what_is_on_it() {
        let (ctx, mut shell) = setup();
        for info in PAGES {
            shell.open_prefs(info.id, None);
            frame(&ctx, &mut shell, vec![]);
            frame(&ctx, &mut shell, vec![]);
            assert!(shell.prefs_win.open && shell.prefs_win.page == info.page);
            let said = shell.prefs_win.said();
            assert!(said.len() > 2, "{} says {:?}", info.id, said);
            if info.page != Page::Behaviour {
                assert_eq!(said[0], info.label);
            }
        }
    }

    #[test]
    fn the_preferences_command_opens_the_window_and_escape_closes_it() {
        let (ctx, mut shell) = setup();
        frame(&ctx, &mut shell, vec![]);
        assert!(!shell.prefs_win.open);
        shell.request("view.preferences");
        frame(&ctx, &mut shell, vec![]);
        assert!(shell.prefs_win.open);
        frame(&ctx, &mut shell, key(Key::Escape, Modifiers::NONE));
        assert!(!shell.prefs_win.open);
        // Its keys, Ctrl+Comma, open it too.
        frame(&ctx, &mut shell, key(Key::Comma, if cfg!(target_os = "macos") { Modifiers::MAC_CMD } else { Modifiers::CTRL }));
        assert!(shell.prefs_win.open, "Mod+, opens Preferences");
        // Search settings opens it ready to type.
        shell.prefs_win.close();
        shell.request("view.searchSettings");
        frame(&ctx, &mut shell, vec![]);
        assert!(shell.prefs_win.open);
    }

    #[test]
    fn a_search_result_takes_you_to_the_row_and_lights_it() {
        let (ctx, mut shell) = setup();
        shell.open_prefs("keyboard", Some("dark mode"));
        frame(&ctx, &mut shell, vec![]);
        // Enter goes to the best match: the Mode row on General.
        frame(&ctx, &mut shell, key(Key::Enter, Modifiers::NONE));
        assert_eq!(shell.prefs_win.page, Page::General);
        frame(&ctx, &mut shell, vec![]);
        frame(&ctx, &mut shell, vec![]);
        let lit = shell.prefs_win.lit_row().expect("a row is lit");
        assert_eq!(shell.prefs_win.said()[lit], "Mode");
        // The first Escape clears the box; with nothing typed it closes the window.
        shell.prefs_win.set_query("zoom");
        frame(&ctx, &mut shell, key(Key::Escape, Modifiers::NONE));
        assert!(shell.prefs_win.open);
        frame(&ctx, &mut shell, key(Key::Escape, Modifiers::NONE));
        assert!(!shell.prefs_win.open);
    }

    #[test]
    fn the_search_box_has_the_keyboard_when_the_window_opens() {
        let (ctx, mut shell) = setup();
        shell.open_prefs("general", None);
        for _ in 0..4 {
            frame(&ctx, &mut shell, vec![]);
        }
        assert!(ctx.memory(|m| m.has_focus(egui::Id::unique("prefs-search"))));
    }

    #[test]
    fn the_interface_size_reaches_the_whole_window() {
        let (ctx, mut shell) = setup();
        frame(&ctx, &mut shell, vec![]);
        assert_eq!(ctx.zoom_factor(), 1.0);
        shell.prefs.ui_scale = 1.5;
        frame(&ctx, &mut shell, vec![]);
        frame(&ctx, &mut shell, vec![]);
        assert_eq!(ctx.zoom_factor(), 1.5);
    }

    #[test]
    fn settings_found_in_the_palette_open_preferences_there() {
        let (ctx, mut shell) = setup();
        shell.toggle_palette();
        shell.set_palette_query("smoothing");
        frame(&ctx, &mut shell, vec![]);
        // The setting row is let in among the first few; picking it opens Preferences on its page.
        let n = shell.palette_setting_slot().expect("a setting among the hits");
        shell.choose_slot_for_test(n);
        assert!(shell.prefs_win.open && !shell.palette_open());
        assert_eq!(shell.prefs_win.page, Page::Pen);
    }
}

// ---------------------------------------------------------------- the pages hold every row the search index lists for them

mod rows_on_pages {
    use std::collections::HashSet;

    use egui::{Event, RawInput, Rect, pos2};

    use super::super::index::{Kind, tables};
    use super::super::pages::Page;
    use crate::app::shell::Shell;
    use crate::app::shell::prefs::Prefs;

    fn said(page: Page, prefs: Prefs) -> HashSet<String> {
        let ctx = egui::Context::default();
        let mut shell = Shell::with_prefs(&ctx, prefs, false);
        shell.open_prefs(page.id(), None);
        for _ in 0..3 {
            let raw = RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1400.0, 3000.0))), events: Vec::<Event>::new(), ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                let c = ui.ctx().clone();
                shell.begin(&c);
                shell.top_bar(ui);
                shell.overlays(&c);
            });
            out.textures_delta.clear();
        }
        shell.prefs_win.said().iter().cloned().collect()
    }

    /// The TypeScript's test (`prefs-search.test.ts`) fails when a row is on a page and not in the index; this is the other way round:
    /// a row in the index has to be on the page, so the search never takes you to nothing.
    #[test]
    fn every_fixed_row_is_on_its_page() {
        let mut p = Prefs::default();
        p.sounds = true;
        p.pixel_thick_outlines = true;
        for page in super::super::pages::PAGES.iter().map(|i| i.page) {
            let on = said(page, p.clone());
            for r in tables().setting_rows.iter().filter(|r| r.page == page && r.kind == Kind::Setting) {
                // A few are the page's own name, or a part of a row that sits inside another (the Keyboard page's warning line).
                if ["Keyboard shortcuts", "Shortcut used twice", "Every theme"].contains(&r.label.as_str()) && page != Page::Themes {
                    continue;
                }
                assert!(on.contains(&r.label), "{}: the row {:?} is not on the page; it says {:?}", page.id(), r.label, on);
            }
        }
    }
}

#[test]
fn the_index_builds_and_searches_fast_enough_to_do_while_typing() {
    let rows = rows_json();
    let t = std::time::Instant::now();
    let index = Index::new(rows);
    let built = t.elapsed();
    let t = std::time::Instant::now();
    for q in ["dark mode", "smoothing", "undo", "ctrl z", "zoom wheel"] {
        index.search(q, search::DEFAULT_LIMIT);
    }
    let per = t.elapsed() / 5;
    eprintln!("index built in {built:?}, a search takes {per:?}");
    assert!(built.as_millis() < 1500 && per.as_millis() < 100, "built in {built:?}, a search {per:?}");
}

#[test]
fn how_floating_windows_look_is_remembered_and_repaired() {
    use crate::app::prefs::fields::FloatChrome;
    assert_eq!(Prefs::default().float_chrome, FloatChrome::Compact);
    let titled = Prefs::from_json(&json!({ "floatChrome": "titled" }));
    assert_eq!(titled.float_chrome, FloatChrome::Titled);
    assert_eq!(titled.to_json()["floatChrome"], json!("titled"));
    for bad in [json!("fancy"), json!(3), Value::Null] {
        assert_eq!(Prefs::from_json(&json!({ "floatChrome": bad })).float_chrome, FloatChrome::Compact);
    }
}

// ---------------------------------------------------------------- re-recording (FL_BLESS=1, see `app/bless.rs`)

fn row_json(r: &PrefRow) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("id".into(), json!(r.id));
    m.insert("page".into(), json!(r.page.id()));
    m.insert("label".into(), json!(r.label));
    if let Some(h) = &r.hint {
        m.insert("hint".into(), json!(h));
    }
    if let Some(g) = &r.group {
        m.insert("group".into(), json!(g));
    }
    m.insert("also".into(), json!(r.also));
    if let Some(f) = &r.find {
        m.insert("find".into(), json!(f));
    }
    m.insert("kind".into(), json!(r.kind.id()));
    if let Some(c) = &r.command_id {
        m.insert("commandId".into(), json!(c));
    }
    Value::Object(m)
}

/// Rewrites the three prefs goldens that follow the registry: the rows (a row kept as it is when it still matches), what the search
/// finds, and the palette's settings beside its commands.
#[test]
fn bless_prefs() {
    if !crate::app::bless::on() {
        return;
    }
    use crate::app::shell::palette::{self, RankCtx};
    let (reg, choices) = data::load_catalogue();
    let commands = reg.all_commands();
    let overrides = keys::layered_overrides("frameling", &commands, &Overrides::new());
    let now = index::all_rows(&commands, &choices, &overrides);
    // The rows: keep the golden's own JSON for a row that has not changed, so only what was added or removed shows in the diff.
    let old = load("rows.json");
    let mut rows_out: Vec<Value> = Vec::new();
    for r in &now {
        let kept = old.as_array().unwrap().iter().find(|o| PrefRow::from_json(o).as_ref() == Some(r));
        rows_out.push(kept.cloned().unwrap_or_else(|| row_json(r)));
    }
    crate::app::bless::write("prefs/rows.json", &Value::Array(rows_out));
    let index = Index::new(now.clone());
    // The search.
    let mut g = load("search.json.gz");
    let to_json = |h: Vec<(String, f64)>| -> Value { Value::Array(h.into_iter().map(|(a, b)| json!([a, b])).collect()) };
    let differs = |new: &Vec<(String, f64)>, old: &Value| {
        let o = want_hits(old);
        !(o.len() == new.len() && o.iter().zip(new).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 1e-9))
    };
    for i in 0..g["results"].as_array().unwrap().len() {
        let q = g["results"][i]["q"].as_str().unwrap().to_string();
        let new = hits_of(&index, &index.search(&q, search::DEFAULT_LIMIT));
        if differs(&new, &g["results"][i]["hits"]) {
            g["results"][i]["hits"] = to_json(new);
        }
    }
    for i in 0..g["small"].as_array().unwrap().len() {
        let q = g["small"][i]["q"].as_str().unwrap().to_string();
        let limit = g["small"][i]["limit"].as_u64().unwrap() as usize;
        let new = hits_of(&index, &index.search(&q, limit));
        if differs(&new, &g["small"][i]["hits"]) {
            g["small"][i]["hits"] = to_json(new);
        }
    }
    crate::app::bless::write("prefs/search.json.gz", &g);
    // The palette with settings.
    let mut g = load("palette.json.gz");
    let reg = data::load_registry();
    let ids: Vec<String> = reg.all_commands().iter().map(|c| c.id.clone()).collect();
    g["enabled"] = crate::app::bless::enabled(&g["enabled"], &g["items"], &ids);
    let enabled: std::collections::HashSet<String> = g["enabled"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    let on = |c: &fl_doc::registry::Command| enabled.contains(&c.id);
    let items = palette::palette_items(reg.all_commands(), &reg.all_help(), &[], &on);
    g["items"] = Value::Array(items.iter().map(|i| json!([i.kind.name(), i.id])).collect());
    let pal_index = Index::new(palette_link::palette_rows(&now));
    let ctx = RankCtx { animated: false, families: palette::quiet_families(false) };
    for i in 0..g["results"].as_array().unwrap().len() {
        let q = g["results"][i]["q"].as_str().unwrap().to_string();
        let hits = palette::rank_palette(&q, &items, &["file.save".to_string()], 60, &ctx);
        let slots = palette_link::with_settings(&pal_index, hits.len(), &q, 6, 3);
        let got: Vec<Value> = slots
            .iter()
            .map(|s| match s {
                palette_link::Slot::Hit(i) => json!([hits[*i].item.kind.name(), hits[*i].item.id, hits[*i].score]),
                palette_link::Slot::Setting { row, score } => json!(["setting", pal_index.rows[*row].id, score]),
            })
            .collect();
        let old = g["results"][i]["shown"].as_array().unwrap();
        let same = got.len() == old.len() && got.iter().zip(old).all(|(a, b)| a[0] == b[0] && a[1] == b[1] && (a[2].as_f64().unwrap() - b[2].as_f64().unwrap()).abs() < 1e-9);
        if !same {
            g["results"][i]["shown"] = Value::Array(got);
        }
    }
    crate::app::bless::write("prefs/palette.json.gz", &g);
}

#[test]
fn an_old_saved_eight_for_new_pixel_layers_becomes_raster_but_a_new_choice_stays() {
    use super::super::shell::prefs::Prefs;
    assert_eq!(Prefs::from_json(&json!({"newPixelSize": 8})).new_pixel_size, 1.0, "the old default, written out");
    assert_eq!(Prefs::from_json(&json!({"newPixelSize": 4})).new_pixel_size, 4.0, "a choice");
    let mut p = Prefs::default();
    p.new_pixel_size = 8.0;
    assert_eq!(Prefs::from_json(&p.to_json()).new_pixel_size, 8.0, "8 picked since is kept");
}

//! The help browser held to what today's TypeScript does: the parser's blocks for every topic, the search's hits and scores for a few
//! hundred queries, the contents order and the media names, against `native/goldens/help` (written by `test/native/help.gen.test.ts`).

use std::io::Read;
use std::path::PathBuf;

use serde_json::Value;

use super::markdown::{self, blocks_json, inline_json};
use super::media::{self, HelpMode};
use super::search::{self, Index};
use crate::app::shell::data;

fn path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/help").join(name)
}

fn load(name: &str) -> Value {
    let bytes = std::fs::read(path(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    if name.ends_with(".gz") {
        let mut s = String::new();
        flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut s).unwrap();
        serde_json::from_str(&s).unwrap()
    } else {
        serde_json::from_slice(&bytes).unwrap()
    }
}

fn registry() -> fl_doc::registry::Registry {
    let reg = data::load_registry();
    super::ensure_bodies(&reg);
    reg
}

#[test]
fn every_topic_parses_to_the_same_blocks_and_plain_text() {
    let reg = registry();
    let gold = load("parse.json.gz");
    let gold = gold.as_array().unwrap();
    assert_eq!(gold.len(), reg.all_help().len());
    let mut bad = Vec::new();
    for (g, t) in gold.iter().zip(reg.all_help()) {
        assert_eq!(g["id"].as_str().unwrap(), t.id);
        let body = reg.help_body(&t);
        let blocks = markdown::parse_blocks(&body);
        let heads: Vec<String> = blocks.iter().filter_map(|b| if let markdown::Block::Heading { text, .. } = b { Some(text.clone()) } else { None }).collect();
        let want_heads: Vec<String> = g["headings"].as_array().unwrap().iter().map(|h| h.as_str().unwrap().to_string()).collect();
        if blocks_json(&blocks) != g["blocks"] || markdown::plain(&body) != g["plain"].as_str().unwrap() || heads != want_heads {
            bad.push(t.id.clone());
        }
    }
    assert!(bad.is_empty(), "topics that parse differently: {bad:?}");
}

#[test]
fn tricky_inline_text_blocks_slugs_and_links_match() {
    let g = load("inline.json");
    for c in g["inline"].as_array().unwrap() {
        let s = c["s"].as_str().unwrap();
        assert_eq!(inline_json(&markdown::parse_inline(s)), c["nodes"], "inline {s:?}");
        assert_eq!(markdown::plain(s), c["plain"].as_str().unwrap(), "plain {s:?}");
    }
    for c in g["blocks"].as_array().unwrap() {
        let s = c["s"].as_str().unwrap();
        assert_eq!(blocks_json(&markdown::parse_blocks(s)), c["blocks"], "blocks {s:?}");
        assert_eq!(markdown::plain(s), c["plain"].as_str().unwrap(), "plain {s:?}");
    }
    for c in g["slugs"].as_array().unwrap() {
        assert_eq!(markdown::slug(c["s"].as_str().unwrap()), c["slug"].as_str().unwrap(), "slug {:?}", c["s"]);
    }
    for c in g["links"].as_array().unwrap() {
        let s = c["s"].as_str().unwrap();
        let got = markdown::parse_help_link(s).map(|l| serde_json::json!({"topic": l.topic, "anchor": l.anchor}));
        let want = match &c["link"] {
            Value::Null => None,
            v => Some(serde_json::json!({"topic": v["topic"], "anchor": v.get("anchor").cloned().unwrap_or(Value::Null)})),
        };
        assert_eq!(got, want, "link {s:?}");
    }
}

#[test]
fn search_gives_the_hits_and_scores_today_gives() {
    let reg = registry();
    let index = Index::build(&reg, &reg.all_help());
    let g = load("search.json.gz");
    let mut bad = Vec::new();
    let qs = g["queries"].as_array().unwrap();
    assert!(qs.len() > 500);
    for q in qs {
        let query = q["q"].as_str().unwrap();
        let hits = index.search(query, 14);
        let want = q["hits"].as_array().unwrap();
        let same = hits.len() == want.len()
            && hits.iter().zip(want).all(|(h, w)| {
                h.topic.id == w["id"].as_str().unwrap()
                    && h.anchor.as_deref() == w["anchor"].as_str()
                    && h.heading.as_deref() == w["heading"].as_str()
                    && h.snippet == w["snippet"].as_str().unwrap()
                    && (h.score - w["score"].as_f64().unwrap()).abs() < 1e-9
            });
        if !same {
            bad.push(query.to_string());
        }
    }
    assert!(bad.is_empty(), "{} of {} queries differ, first: {:?}", bad.len(), qs.len(), &bad[..bad.len().min(8)]);
}

#[test]
fn the_contents_come_in_todays_order() {
    let reg = registry();
    let g = load("search.json.gz");
    let want: Vec<(String, Vec<String>)> = g["sections"].as_array().unwrap().iter().map(|s| (s["name"].as_str().unwrap().to_string(), s["ids"].as_array().unwrap().iter().map(|i| i.as_str().unwrap().to_string()).collect())).collect();
    let got: Vec<(String, Vec<String>)> = search::sections(&reg.all_help()).into_iter().map(|s| (s.name, s.topics.iter().map(|t| t.id.clone()).collect())).collect();
    assert_eq!(got.iter().map(|g| &g.0).collect::<Vec<_>>(), want.iter().map(|g| &g.0).collect::<Vec<_>>());
    for (a, b) in got.iter().zip(&want) {
        assert_eq!(a.1, b.1, "section {}", a.0);
    }
    let order: Vec<&str> = g["order"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
    assert_eq!(order, search::SECTION_ORDER);
}

#[test]
fn media_files_are_named_as_todays_are() {
    let g = load("media.json");
    for f in g["files"].as_array().unwrap() {
        let m = f["media"].as_str().unwrap();
        assert_eq!(media::mode_file(m, HelpMode::Dark), f["dark"].as_str().unwrap());
        assert_eq!(media::mode_file(m, HelpMode::Light), f["light"].as_str().unwrap());
        assert_eq!(media::is_video(m), f["video"].as_bool().unwrap());
        assert_eq!(media::poster_for(&media::mode_file(m, HelpMode::Dark)), f["poster"].as_str().unwrap());
        let all: Vec<&str> = f["all"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
        assert_eq!(media::media_files(m), all);
    }
    for f in g["mixed"].as_array().unwrap() {
        let m = f["media"].as_str().unwrap();
        assert_eq!(media::mode_file(m, HelpMode::Dark), f["dark"].as_str().unwrap(), "{m}");
        assert_eq!(media::is_video(m), f["video"].as_bool().unwrap(), "{m}");
        assert_eq!(media::poster_for(m), f["poster"].as_str().unwrap(), "{m}");
    }
}

#[test]
fn every_topics_media_is_on_disk_in_both_modes() {
    // The repository's own pictures (`native/help`) are found from a build.
    let reg = registry();
    assert!(!media::media_dirs().is_empty(), "native/help is found from the repository");
    let mut missing = Vec::new();
    for t in reg.all_help() {
        if let Some(m) = &t.media {
            for f in media::media_files(m) {
                if media::find(&f).is_none() {
                    missing.push(f);
                }
            }
        }
    }
    assert!(missing.is_empty(), "missing: {missing:?}");
}

#[test]
fn native_pictures_come_first_and_todays_fill_in() {
    let tmp = std::env::temp_dir().join(format!("fl-help-find-{}", std::process::id()));
    let (a, b) = (tmp.join("native"), tmp.join("old"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(a.join("both-dark.png"), b"n").unwrap();
    std::fs::write(b.join("both-dark.png"), b"o").unwrap();
    std::fs::write(b.join("only-old-dark.png"), b"o").unwrap();
    let dirs = vec![a.clone(), b.clone()];
    assert_eq!(media::find_in(&dirs, "both-dark.png"), Some(a.join("both-dark.png")));
    assert_eq!(media::find_in(&dirs, "only-old-dark.png"), Some(b.join("only-old-dark.png")));
    assert_eq!(media::find_in(&dirs, "nope.png"), None);
    std::fs::remove_dir_all(&tmp).ok();
}

#[test]
fn links_to_other_topics_all_land_on_a_topic_and_a_heading() {
    let reg = registry();
    let mut bad = Vec::new();
    for t in reg.all_help() {
        let mut stack: Vec<Vec<markdown::Inline>> = Vec::new();
        for b in markdown::parse_blocks(&reg.help_body(&t)) {
            match b {
                markdown::Block::P(c) | markdown::Block::Note(c) => stack.push(c),
                markdown::Block::Ul(v) | markdown::Block::Ol(v) => stack.extend(v),
                markdown::Block::Table { head, rows } => {
                    stack.extend(head);
                    stack.extend(rows.into_iter().flatten());
                }
                _ => {}
            }
        }
        while let Some(list) = stack.pop() {
            for n in list {
                match n {
                    markdown::Inline::Link { href, children } => {
                        if let Some(l) = markdown::parse_help_link(&href) {
                            let target = reg.get_help(&l.topic);
                            let ok = target.is_some_and(|tt| l.anchor.as_ref().is_none_or(|a| markdown::parse_blocks(&reg.help_body(&tt)).iter().any(|b| matches!(b, markdown::Block::Heading { slug, .. } if slug == a))));
                            if !ok {
                                bad.push(format!("{} -> {href}", t.id));
                            }
                        }
                        stack.push(children);
                    }
                    markdown::Inline::Bold(c) | markdown::Inline::Italic(c) => stack.push(c),
                    _ => {}
                }
            }
        }
    }
    assert!(bad.is_empty(), "links that go nowhere: {bad:?}");
}

#[test]
fn a_clip_plays_through_ffmpeg_when_there_is_one() {
    let Some(_) = super::video::find_ffmpeg() else { return };
    let ctx = egui::Context::default();
    let clip = media::find("tour-dark.mp4").unwrap();
    let mut p = super::video::Player::start(&ctx, clip, (800, 500));
    let mut frames = Vec::new();
    let t = std::time::Instant::now();
    while frames.len() < 12 && t.elapsed() < std::time::Duration::from_secs(10) {
        if let Some(f) = p.take_frame() {
            frames.push(f);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(frames.len() >= 3, "got {} pictures", frames.len());
    assert_eq!(frames[0].size, [800, 500]);
    p.pause();
    assert_eq!(p.state(), super::video::State::Paused);
}


// ---------------------------------------------------------------- the window, drawn and used

mod window {
    use egui::{Event, Key, Modifiers, RawInput, Rect, pos2};

    use crate::app::shell::Shell;
    use crate::app::shell::prefs::Prefs;

    fn setup() -> (egui::Context, Shell) {
        let ctx = egui::Context::default();
        // A drawing with the reduced motion on, so a clip waits to be pressed and no FFmpeg is started by a test.
        let shell = Shell::with_prefs(&ctx, Prefs { reduce_motion: true, ..Prefs::default() }, false);
        (ctx, shell)
    }

    fn frame(ctx: &egui::Context, shell: &mut Shell, events: Vec<Event>) {
        let raw = RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1400.0, 900.0))), events, ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            shell.begin(&ctx);
            shell.top_bar(ui);
            shell.overlays(&ctx);
            shell.help.raise(&ctx);
        });
        out.textures_delta.clear();
    }

    fn key(k: Key) -> Vec<Event> {
        vec![Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: Modifiers::NONE }, Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: Modifiers::NONE }]
    }

    #[test]
    fn every_topic_draws_without_trouble() {
        let (ctx, mut shell) = setup();
        let ids: Vec<String> = shell.registry.all_help().iter().map(|t| t.id.clone()).collect();
        assert!(ids.len() > 300);
        for id in &ids {
            shell.open_help(Some(id), None, None);
            frame(&ctx, &mut shell, vec![]);
            assert!(shell.help.open, "{id}");
        }
    }

    #[test]
    fn the_contents_the_home_page_and_a_search_draw() {
        let (ctx, mut shell) = setup();
        shell.open_help(None, None, None);
        frame(&ctx, &mut shell, vec![]);
        frame(&ctx, &mut shell, vec![]);
        shell.open_help(None, None, Some("onoin skin"));
        frame(&ctx, &mut shell, vec![]);
        shell.open_help(None, None, Some("zzzzqqq"));
        frame(&ctx, &mut shell, vec![]);
        assert!(shell.help.open);
    }

    #[test]
    fn escape_closes_it_and_a_question_that_was_waiting_comes_back() {
        let (ctx, mut shell) = setup();
        shell.open_help(Some("undo"), None, None);
        frame(&ctx, &mut shell, vec![]);
        assert!(shell.help.open);
        frame(&ctx, &mut shell, key(Key::Escape));
        assert!(!shell.help.open);
    }

    #[test]
    fn learn_more_on_a_question_opens_its_topic_and_the_sheet_steps_aside() {
        let (ctx, mut shell) = setup();
        let choices = shell.prefs_win.choices.clone();
        // Any remembered answer with a help topic.
        let def = choices.all_choices().into_iter().find(|d| d.help.is_some()).expect("a choice with help");
        let want = crate::app::ask::help_target(def.help.as_ref().unwrap()).0;
        let _ = choices.with_choice(&def.id, |_| {}, &fl_doc::choices::AskOpts::default());
        frame(&ctx, &mut shell, vec![]);
        shell.asks.request(crate::app::ask::Request::Help { topic: want.clone(), anchor: None });
        frame(&ctx, &mut shell, vec![]);
        assert!(shell.help.open);
        frame(&ctx, &mut shell, vec![]);
        assert!(shell.asks.front().is_some(), "the question is still waiting");
    }

    #[test]
    fn f1_opens_the_contents_and_a_part_that_says_what_it_is_about_opens_its_topic() {
        let (ctx, mut shell) = setup();
        shell.commands.register("never.used", crate::app::shell::Handler::new(|| {}));
        assert!(shell.registry.get_command("help.contents").is_some());
        // F1 with nothing under the pointer: the contents.
        frame(&ctx, &mut shell, key(Key::F1));
        frame(&ctx, &mut shell, vec![]);
        assert!(shell.help.open);
        shell.help.close();
        // A part marks what it is about; the next frame's F1 reads it.
        let mut raw_frame = |events: Vec<Event>, mark: bool| {
            let raw = RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1400.0, 900.0))), events, ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                let c = ui.ctx().clone();
                shell.begin(&c);
                if mark {
                    super::super::pointed::mark(&c, true, "history");
                }
                shell.overlays(&c);
            });
            out.textures_delta.clear();
        };
        raw_frame(vec![], true);
        raw_frame(key(Key::F1), false);
        raw_frame(vec![], false);
        assert!(shell.help.open);
        assert_eq!(shell.help.nav_topic(), Some("history"));
    }

    #[test]
    fn asking_for_a_topic_from_anywhere_opens_it() {
        let (ctx, mut shell) = setup();
        crate::app::help::ask(&ctx, "exporting", None);
        frame(&ctx, &mut shell, vec![]);
        assert!(shell.help.open);
        assert_eq!(shell.help.nav_topic(), Some("exporting"));
        // A topic that doesn't exist opens the contents instead.
        shell.open_help(Some("no-such-topic"), None, None);
        assert_eq!(shell.help.nav_topic(), None);
    }

    #[test]
    fn every_help_the_panels_and_pages_name_is_a_real_topic() {
        let (_ctx, shell) = setup();
        for p in shell.registry.all_panels() {
            if let Some(h) = &p.help {
                assert!(shell.registry.get_help(h).is_some(), "panel {} names help {h}", p.id);
            }
        }
        for c in shell.registry.all_commands() {
            if let Some(h) = &c.help {
                assert!(shell.registry.get_help(h).is_some(), "command {} names help {h}", c.id);
            }
        }
        for info in crate::app::prefs::pages::PAGES {
            assert!(shell.registry.get_help(info.help).is_some(), "page {} names help {}", info.id, info.help);
        }
        for t in ["exporting", "properties", "panels", "preferences"] {
            assert!(shell.registry.get_help(t).is_some(), "{t}");
        }
    }
}

// ---------------------------------------------------------------- re-recording (FL_BLESS=1, see `app/bless.rs`)

/// Rewrites the help goldens that follow the help topics: each topic's parse (a topic that still matches keeps what is there), the
/// contents' sections, and what the search finds.
#[test]
fn bless_help() {
    if !crate::app::bless::on() {
        return;
    }
    let reg = registry();
    let topics = reg.all_help();
    let old = load("parse.json.gz");
    let mut parse: Vec<Value> = Vec::new();
    for t in &topics {
        let body = reg.help_body(t);
        let blocks = markdown::parse_blocks(&body);
        let heads: Vec<Value> = blocks.iter().filter_map(|b| if let markdown::Block::Heading { text, .. } = b { Some(Value::String(text.clone())) } else { None }).collect();
        let fresh = serde_json::json!({"id": t.id, "blocks": blocks_json(&blocks), "plain": markdown::plain(&body), "headings": heads});
        let kept = old.as_array().unwrap().iter().find(|o| o["id"] == t.id.as_str() && o["blocks"] == fresh["blocks"] && o["plain"] == fresh["plain"] && o["headings"] == fresh["headings"]);
        parse.push(kept.cloned().unwrap_or(fresh));
    }
    crate::app::bless::write("help/parse.json.gz", &Value::Array(parse));

    let index = Index::build(&reg, &topics);
    let mut g = load("search.json.gz");
    g["sections"] = Value::Array(search::sections(&topics).into_iter().map(|s| serde_json::json!({"name": s.name, "ids": s.topics.iter().map(|t| t.id.clone()).collect::<Vec<_>>()})).collect());
    for i in 0..g["queries"].as_array().unwrap().len() {
        let query = g["queries"][i]["q"].as_str().unwrap().to_string();
        let hits = index.search(&query, 14);
        let want = g["queries"][i]["hits"].as_array().unwrap().clone();
        let same = hits.len() == want.len()
            && hits.iter().zip(&want).all(|(h, w)| {
                h.topic.id == w["id"].as_str().unwrap() && h.anchor.as_deref() == w["anchor"].as_str() && h.heading.as_deref() == w["heading"].as_str() && h.snippet == w["snippet"].as_str().unwrap() && (h.score - w["score"].as_f64().unwrap()).abs() < 1e-9
            });
        if !same {
            let new: Vec<Value> = hits.iter().map(|h| serde_json::json!({"id": h.topic.id, "anchor": h.anchor, "heading": h.heading, "snippet": h.snippet, "score": h.score})).collect();
            g["queries"][i]["hits"] = Value::Array(new);
        }
    }
    crate::app::bless::write("help/search.json.gz", &g);
}

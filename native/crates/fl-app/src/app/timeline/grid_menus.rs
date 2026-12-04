//! The menus the frames area pops up on a right-click (`celMenu`, `keyMenu`, `clipMenu` and the marker and ruler menus in
//! `Grid.tsx`), with today's items and words. An item that cannot work here is greyed with the reason, not left out.

use std::rc::Rc;

use egui::Pos2;
use fl_doc::doc::{cel_at, find_layer};
use fl_doc::jv::{f, has, list, s, s_or_empty};
use fl_doc::shared_drawings::places_of;
use fl_doc::store::{LightTable, Store};
use fl_doc::tl::edit::{Clash, Repeat};
use fl_doc::tl::motions::MOTION_IDS;
use fl_doc::tl::ops::{cut_refs, KeysOutcome};
use fl_doc::tl::{clip_direction_word, clean_repeat_count, id_of};
use serde_json::Value;

use super::edit::commands::copy_keys;
use super::edit::commands::paste_keys;
use super::edit::menu::{Entry, Item, Menu};
use super::edit::Hub;
use super::geometry::hold_words;
use super::state::{EditKind, Editing};

const NOT_DRAWN: &str = "This layer holds no drawings to move";
const NO_DRAWING: &str = "There is no drawing on this frame";

/// The shortcut shown beside an item, as today's menus show it (the keys the command has by default).
pub fn key_hint(shortcut: &str) -> Option<String> {
    Some(fl_doc::keys::combo_label(shortcut, cfg!(target_os = "macos")))
}

fn item(label: &str, run: impl Fn(&mut Store, &Rc<Hub>) + 'static) -> Entry {
    Entry::Item(Item::new(label, run))
}

fn hinted(label: &str, shortcut: &str, run: impl Fn(&mut Store, &Rc<Hub>) + 'static) -> Entry {
    Entry::Item(Item::new(label, run).hint(key_hint(shortcut).unwrap_or_default()))
}

fn greyed(label: &str, shortcut: Option<&str>, why: &str) -> Entry {
    let mut i = Item::new(label, |_, _| {}).disabled(why);
    i.hint = shortcut.and_then(key_hint);
    Entry::Item(i)
}

/// Runs a key edit and settles what it says (the keys picked after, or why not).
fn after_keys(hub: &Rc<Hub>, o: KeysOutcome) {
    match o {
        Ok(refs) => hub.pick_keys(refs, false),
        Err(why) if !why.is_empty() => hub.say(&why),
        Err(_) => {}
    }
}

/// Cut: copy the keys, then take them away.
fn cut_keys(store: &mut Store, hub: &Rc<Hub>, refs: &[String]) {
    let Some(made) = copy_keys(store, hub, refs) else { return };
    let gone = cut_refs(store.doc(), &made);
    let r: Vec<&str> = gone.iter().map(String::as_str).collect();
    match hub.run(store, |ops| ops.delete_keys(&r)) {
        Ok(_) => hub.clear_picked_keys(),
        Err(why) if !why.is_empty() => hub.warn(&why),
        Err(_) => {}
    }
}

/// What you can do to a cell, in plain words (`celMenu`). The layer and frame were picked by the press that opened the menu, so the
/// copy and paste items work on them.
pub fn cel_entries(store: &Store, hub: &Hub, layer_id: &str, frame: f64) -> Vec<Entry> {
    let doc = store.doc();
    let Some(layer) = find_layer(doc, Some(layer_id)) else { return Vec::new() };
    let (name, kind) = (s_or_empty(layer, "name").to_string(), s_or_empty(layer, "kind").to_string());
    let ci = cel_at(layer, frame);
    let cel = ci.map(|i| &list(layer, "cels")[i]);
    let none = cel.is_none();
    let length = cel.map(|c| f(c, "length"));
    let cel_id = cel.map(|c| s_or_empty(c, "id").to_string());
    let drawable = kind == "vector" || kind == "pixel";
    let lid = layer_id.to_string();
    let mut out: Vec<Entry> = vec![Entry::Heading(format!(
        "{name}, frame {}{}",
        fl_geom::js::num_to_string(frame + 1.0),
        match length {
            Some(n) => format!(" (drawing held for {})", hold_words(n)),
            None => " (empty)".to_string(),
        }
    ))];
    let (l, fr) = (lid.clone(), frame);
    out.push(hinted("New blank drawing here", "N", move |st, h| {
        h.run_say(st, |o| o.new_blank_key(Some(&l), Some(fr), false));
    }));
    let (l, fr) = (lid.clone(), frame);
    out.push(if none {
        greyed("Copy this drawing to the next frame", Some("D"), NO_DRAWING)
    } else {
        hinted("Copy this drawing to the next frame", "D", move |st, h| {
            h.run_say(st, |o| o.duplicate_key(Some(&l), Some(fr)));
        })
    });
    if cel.is_some_and(|c| places_of(doc, s_or_empty(c, "drawingId")) > 1) {
        let (l, fr) = (lid.clone(), frame);
        out.push(item("Make this drawing its own (stop sharing it)", move |st, h| {
            h.run_say(st, |o| o.make_own_drawing(Some(&l), Some(fr)));
        }));
    }
    out.push(if none {
        greyed("Copy this drawing", Some("Mod+C"), NO_DRAWING)
    } else {
        hinted("Copy this drawing", "Mod+C", |st, h| {
            copy_keys(st, h, &[]);
        })
    });
    out.push(if hub.clip.borrow().is_none() {
        greyed("Paste keys here", Some("Mod+V"), "Copy some keys first")
    } else {
        hinted("Paste keys here", "Mod+V", |st, h| paste_keys(st, h, false, false))
    });
    let (l, fr) = (lid.clone(), frame);
    out.push(if none {
        greyed("Clear this drawing", None, NO_DRAWING)
    } else {
        item("Clear this drawing", move |st, h| {
            h.run_say(st, |o| o.clear_key(Some(&l), Some(fr)));
        })
    });
    let (l, fr) = (lid.clone(), frame);
    out.push(if none {
        greyed("Make these frames empty", None, NO_DRAWING)
    } else {
        item("Make these frames empty", move |st, h| {
            h.run_say(st, |o| o.delete_key(Some(&l), Some(fr)));
        })
    });
    let named = cel.is_some_and(|c| !s_or_empty(c, "name").is_empty());
    let label = if named { "Rename this drawing" } else { "Name this drawing" };
    out.push(match cel_id.clone() {
        Some(id) => hinted(label, "F2", move |_, h| h.open_name_box(Editing { kind: EditKind::Cel, id: id.clone() })),
        None => greyed(label, Some("F2"), NO_DRAWING),
    });
    out.push(Entry::Sep);
    let tweened = cel.is_some_and(|c| fl_doc::jv::truthy(c.get("tween")));
    let (l, fr) = (lid.clone(), frame);
    if tweened {
        out.push(item("Remove in-betweens", move |st, h| {
            if let Err(why) = h.run(st, |o| o.remove_tween(Some(&l), Some(fr))) {
                h.warn(&why);
            }
        }));
    } else if none {
        out.push(greyed("Make in-betweens (tween)", Some("Mod+Shift+T"), NO_DRAWING));
    } else if !drawable {
        out.push(greyed("Make in-betweens (tween)", Some("Mod+Shift+T"), NOT_DRAWN));
    } else {
        out.push(hinted("Make in-betweens (tween)", "Mod+Shift+T", move |st, h| super::edit::anywhere::make_tween_asking(st, h, Some(&l), Some(fr))));
    }
    let l = lid.clone();
    out.push(if !drawable || list(layer, "cels").is_empty() {
        greyed("Make a symbol from the whole animation", Some("Shift+F8"), NOT_DRAWN)
    } else {
        hinted("Make a symbol from the whole animation", "Shift+F8", move |st, h| {
            super::edit::symbols::make_frames(st, h, Some(&l), &[]);
        })
    });
    out.push(Entry::Heading("One-click motions".into()));
    for m in MOTION_IDS {
        let label = format!("Make it {}", m.label().to_lowercase());
        let id = format!("motion.{}", m.id());
        out.push(if none {
            greyed(&label, None, NO_DRAWING)
        } else if !drawable {
            greyed(&label, None, NOT_DRAWN)
        } else if tweened {
            greyed(&label, None, "This drawing already has in-betweens. Take them off first.")
        } else {
            Entry::Item(Item::command(label, &id, None))
        });
    }
    out.push(Entry::Sep);
    for n in 1..=4u32 {
        let (l, fr) = (lid.clone(), frame);
        let label = format!("Hold for {}", hold_words(n as f64));
        let mut e = if none {
            Item::new(&label, |_, _| {}).disabled(NO_DRAWING)
        } else {
            Item::new(&label, move |st, h| {
                h.run_say(st, |o| o.set_exposure(n as f64, Some(&l), Some(fr), Clash::Push));
            })
        };
        e.checked = length == Some(n as f64);
        e.hint = key_hint(&format!("Alt+{n}"));
        out.push(Entry::Item(e));
    }
    out.push(Entry::Sep);
    let (l, fr) = (lid.clone(), frame);
    out.push(hinted("Add a frame (hold one longer)", "=", move |st, h| {
        h.run_say(st, |o| o.insert_frame(Some(&l), Some(fr)));
    }));
    let (l, fr) = (lid.clone(), frame);
    out.push(hinted("Remove a frame", "-", move |st, h| {
        h.run_say(st, |o| o.remove_frame(Some(&l), Some(fr)));
    }));
    out.push(Entry::Sep);
    let fr = frame;
    out.push(item("Add a marker here", move |st, h| {
        h.run_say(st, |o| o.add_marker(Some(fr), None));
    }));
    let on_table = store.ui().light_table.as_ref().is_some_and(|t| t.frame == frame && t.layer_id.as_deref() == Some(layer_id));
    let (l, fr) = (lid, frame);
    let mut lt = if none || !drawable {
        Item::new("Put this drawing on the light table", |_, _| {}).disabled(if none { NO_DRAWING } else { "Only drawing layers can go on the light table" })
    } else {
        Item::new("Put this drawing on the light table", move |st, _| {
            st.set_ui_with(|ui| {
                let cur = ui.light_table.clone();
                ui.light_table = match &cur {
                    Some(t) if t.frame == fr && t.layer_id.as_deref() == Some(l.as_str()) => None,
                    _ => Some(LightTable { frame: fr, layer_id: Some(l.clone()), opacity: cur.map_or(crate::app::canvas::onion::LIGHT_TABLE_OPACITY, |t| t.opacity) }),
                };
            });
        })
    };
    lt.checked = on_table;
    out.push(Entry::Item(lt));
    out
}

pub fn cel_menu(store: &Store, hub: &Hub, layer_id: &str, frame: f64, at: Pos2) -> Menu {
    Menu { at, entries: cel_entries(store, hub, layer_id, frame) }
}

/// What you can do to picked keys (`keyMenu`), then (on a layer row) what you can do to the cell under them.
pub fn key_menu(refs: Vec<String>, extra: Vec<Entry>, hub: &Hub, at: Pos2) -> Menu {
    let n = refs.len();
    let mut e: Vec<Entry> = vec![Entry::Heading(if n == 1 { "Key".to_string() } else { format!("{n} keys") })];
    let r = refs.clone();
    e.push(hinted(&if n == 1 { "Copy this key".to_string() } else { format!("Copy {n} keys") }, "Mod+C", move |st, h| {
        copy_keys(st, h, &r);
    }));
    let r = refs.clone();
    e.push(hinted(&if n == 1 { "Cut this key".to_string() } else { format!("Cut {n} keys") }, "Mod+X", move |st, h| cut_keys(st, h, &r)));
    e.push(if hub.clip.borrow().is_none() {
        greyed("Paste keys at the playhead", Some("Mod+V"), "Copy some keys first")
    } else {
        hinted("Paste keys at the playhead", "Mod+V", |st, h| paste_keys(st, h, false, false))
    });
    let r = refs.clone();
    let mut del = Item::new(if n == 1 { "Delete this key".to_string() } else { format!("Delete {n} keys") }, move |st, h| {
        let rr: Vec<&str> = r.iter().map(String::as_str).collect();
        match h.run(st, |o| o.delete_keys(&rr)) {
            Ok(_) => h.clear_picked_keys(),
            Err(why) if !why.is_empty() => h.say(&why),
            Err(_) => {}
        }
    })
    .danger();
    del.hint = Some("Delete".into());
    e.push(Entry::Item(del));
    for (label, hint, by) in [("Move one frame later", "Alt+\u{2192}", 1.0), ("Move one frame earlier", "Alt+\u{2190}", -1.0)] {
        let r = refs.clone();
        e.push(Entry::Item(
            Item::new(label, move |st, h| {
                let rr: Vec<&str> = r.iter().map(String::as_str).collect();
                after_keys(h, h.run(st, |o| o.move_keys(&rr, by, None)));
            })
            .hint(hint),
        ));
    }
    if n > 1 {
        for (label, factor) in [("Spread out (twice as long)", 2.0), ("Squeeze together (half as long)", 0.5)] {
            let r = refs.clone();
            e.push(item(label, move |st, h| {
                let rr: Vec<&str> = r.iter().map(String::as_str).collect();
                after_keys(h, h.run(st, |o| o.scale_keys(&rr, factor, None)));
            }));
        }
    }
    if !extra.is_empty() {
        e.push(Entry::Sep);
        e.extend(extra);
    }
    Menu { at, entries: e }
}

/// The menu on a marker, or on empty space in the markers lane.
pub fn marker_menu(marker: Option<&Value>, frame: f64, at: Pos2) -> Menu {
    let entries = match marker {
        Some(m) => {
            let (id, name) = (id_of(m).to_string(), s_or_empty(m, "name").to_string());
            let id2 = id.clone();
            vec![
                Entry::Heading(format!("Marker: {name}")),
                item("Rename", move |_, h| h.open_name_box(Editing { kind: EditKind::Marker, id: id.clone() })),
                Entry::Item(Item::new("Delete marker", move |st, h| {
                    h.run_say(st, |o| o.remove_marker(&id2));
                })
                .danger()),
            ]
        }
        None => vec![item("Add a marker here", move |st, h| add_marker_at(st, h, frame))],
    };
    Menu { at, entries }
}

/// Adds a marker and opens its name box, so it can be named at once.
pub fn add_marker_at(st: &mut Store, h: &Rc<Hub>, frame: f64) {
    let o = h.run_say(st, |ops| ops.add_marker(Some(frame), None));
    if let Some(id) = o.id.filter(|_| o.ok) {
        h.open_name_box(Editing { kind: EditKind::Marker, id });
    }
}

/// The words for each way a clip can play.
pub const DIRECTIONS: [(&str, &str); 4] = [("forward", "Forward"), ("reverse", "Backward (reverse)"), ("pingpong", "Back and forth"), ("pingpong-reverse", "Back and forth, backward first")];

/// How many passes a clip plays: infinity when it loops.
pub fn clip_plays(c: &Value) -> f64 {
    if has(c, "loop") {
        return f64::INFINITY;
    }
    c.get("repeat").and_then(Value::as_f64).and_then(clean_repeat_count).unwrap_or(1.0)
}

/// The menu on a clip (`clipMenu`).
pub fn clip_menu(c: &Value, picked: bool, at: Pos2) -> Menu {
    let id = id_of(c).to_string();
    let (start, end) = (f(c, "start"), f(c, "end"));
    let dir = clip_direction_word(c).to_string();
    let plays = clip_plays(c);
    let bounce = dir == "pingpong" || dir == "pingpong-reverse";
    let mut e: Vec<Entry> = vec![Entry::Heading(format!("Clip: {} (frames {} to {})", s_or_empty(c, "name"), fl_geom::js::num_to_string(start + 1.0), fl_geom::js::num_to_string(end + 1.0)))];
    let i = id.clone();
    e.push(item("Show how it plays in Properties", move |_, h| {
        h.pick_clip(Some(i.clone()));
        h.run_command("view.panel.clip-play");
    }));
    let i = id.clone();
    e.push(item(if picked { "Play everything again" } else { "Play just this clip" }, move |_, h| h.pick_clip(if picked { None } else { Some(i.clone()) })));
    let i = id.clone();
    e.push(item("Rename", move |_, h| h.open_name_box(Editing { kind: EditKind::Clip, id: i.clone() })));
    let i = id.clone();
    e.push(item("Duplicate clip", move |st, h| duplicate_and_pick(st, h, &i)));
    e.push(Entry::Sep);
    e.push(Entry::Heading("Plays".into()));
    for (d, words) in DIRECTIONS {
        let i = id.clone();
        e.push(Entry::Item(
            Item::new(words, move |st, h| {
                h.run_say(st, |o| o.set_clip_direction(&i, d));
            })
            .checked(dir == d),
        ));
    }
    e.push(Entry::Heading(if bounce { "Repeat 3 = there, back, there".to_string() } else { "Repeat".to_string() }));
    let i = id.clone();
    e.push(Entry::Item(
        Item::new("Forever (loops)", move |st, h| {
            h.run_say(st, |o| o.set_clip_repeat(&i, Repeat::Forever));
        })
        .checked(plays == f64::INFINITY),
    ));
    let i = id.clone();
    e.push(Entry::Item(
        Item::new(if bounce { "There only (then holds the last frame)" } else { "Once (then holds the last frame)" }, move |st, h| {
            h.run_say(st, |o| o.set_clip_repeat(&i, Repeat::Times(1.0)));
        })
        .checked(plays == 1.0),
    ));
    for n in [2.0, 3.0, 4.0] {
        let i = id.clone();
        e.push(Entry::Item(
            Item::new(format!("{} {}", fl_geom::js::num_to_string(n), if bounce { "ways" } else { "times" }), move |st, h| {
                h.run_say(st, |o| o.set_clip_repeat(&i, Repeat::Times(n)));
            })
            .checked(plays == n),
        ));
    }
    e.push(Entry::Sep);
    let i = id;
    e.push(Entry::Item(
        Item::new("Delete clip", move |st, h| {
            if picked {
                h.pick_clip(None);
            }
            h.run_say(st, |o| o.remove_clip(&i));
        })
        .danger(),
    ));
    Menu { at, entries: e }
}

/// Copies a clip onto the end and picks the copy (`duplicateClipAndPick`).
pub fn duplicate_and_pick(st: &mut Store, h: &Rc<Hub>, id: &str) {
    let before = list(st.doc(), "clips").iter().find(|c| id_of(c) == id).map(|c| s_or_empty(c, "name").to_string());
    let o = h.run_say(st, |ops| ops.duplicate_clip(id));
    if let Some(made_id) = o.id.filter(|_| o.ok) {
        h.pick_clip(Some(made_id.clone()));
        if let Some(made) = list(st.doc(), "clips").iter().find(|c| id_of(c) == made_id).map(|c| s_or_empty(c, "name").to_string()) {
            h.say(&format!("Copied {} as {made}, after the last frame.", before.as_deref().unwrap_or("the clip")));
        }
    }
}

/// The menu on the ruler.
pub fn ruler_menu(frame: f64, has_range: bool, at: Pos2) -> Menu {
    let mut e: Vec<Entry> = vec![
        item("Add a marker here", move |st, h| add_marker_at(st, h, frame)),
        hinted("Start the play range here (in)", "Alt+[", move |st, h| {
            h.run(st, |o| o.set_in(Some(frame)));
            if has(st.doc(), "inOut") {
                h.pick_clip(None);
            }
        }),
        hinted("End the play range here (out)", "Alt+]", move |st, h| {
            h.run(st, |o| o.set_out(Some(frame)));
            if has(st.doc(), "inOut") {
                h.pick_clip(None);
            }
        }),
    ];
    if has_range {
        e.push(item("Play everything again (clear the play range)", |st, h| {
            if !h.run(st, |o| o.clear_in_out()) {
                h.say("There is no play range to clear. Everything plays.");
            }
        }));
    }
    Menu { at, entries: e }
}

/// Which clip is under a menu press, found by id in the document.
pub fn clip_by_id<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    list(doc, "clips").iter().find(|c| s(c, "id") == Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn labels(m: &Menu) -> Vec<String> {
        m.entries
            .iter()
            .filter_map(|e| match e {
                Entry::Item(i) => Some(i.label.clone()),
                _ => None,
            })
            .collect()
    }

    fn item_of<'a>(m: &'a Menu, label: &str) -> &'a Item {
        m.entries
            .iter()
            .find_map(|e| match e {
                Entry::Item(i) if i.label == label => Some(i),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no item {label}"))
    }

    #[test]
    fn a_clip_menu_has_todays_items_and_ticks_how_it_plays_now() {
        let c = json!({ "id": "c1", "name": "run", "start": 2, "end": 7, "direction": "pingpong", "loop": true });
        let m = clip_menu(&c, true, Pos2::ZERO);
        match &m.entries[0] {
            Entry::Heading(t) => assert_eq!(t, "Clip: run (frames 3 to 8)"),
            _ => panic!("heading first"),
        }
        let l = labels(&m);
        assert!(l.contains(&"Play everything again".to_string()), "it is picked");
        assert!(l.contains(&"Duplicate clip".to_string()) && l.contains(&"Rename".to_string()) && l.contains(&"Delete clip".to_string()));
        assert!(item_of(&m, "Back and forth").checked && !item_of(&m, "Forward").checked);
        assert!(item_of(&m, "Forever (loops)").checked && !item_of(&m, "There only (then holds the last frame)").checked);
        assert!(item_of(&m, "Delete clip").danger);
        let once = json!({ "id": "c2", "name": "idle", "start": 0, "end": 3 });
        let m = clip_menu(&once, false, Pos2::ZERO);
        assert!(labels(&m).contains(&"Play just this clip".to_string()));
        assert!(item_of(&m, "Once (then holds the last frame)").checked && item_of(&m, "Forward").checked);
        let times = json!({ "id": "c3", "name": "walk", "start": 0, "end": 3, "repeat": 3 });
        assert!(item_of(&clip_menu(&times, false, Pos2::ZERO), "3 times").checked);
    }

    #[test]
    fn the_ruler_menu_only_offers_to_clear_a_range_that_is_there() {
        assert_eq!(labels(&ruler_menu(4.0, false, Pos2::ZERO)).len(), 3);
        let m = ruler_menu(4.0, true, Pos2::ZERO);
        assert_eq!(labels(&m).last().unwrap(), "Play everything again (clear the play range)");
        assert_eq!(item_of(&m, "Start the play range here (in)").hint.as_deref(), Some(if cfg!(target_os = "macos") { "⌥[" } else { "Alt+[" }));
    }

    #[test]
    fn a_marker_menu_renames_and_deletes_and_empty_space_adds() {
        let m = json!({ "id": "m1", "name": "footstep", "frame": 3 });
        let menu = marker_menu(Some(&m), 3.0, Pos2::ZERO);
        assert_eq!(labels(&menu), vec!["Rename", "Delete marker"]);
        assert!(item_of(&menu, "Delete marker").danger);
        assert_eq!(labels(&marker_menu(None, 3.0, Pos2::ZERO)), vec!["Add a marker here"]);
    }

    #[test]
    fn clip_plays_reads_loops_and_counts() {
        assert_eq!(clip_plays(&json!({ "loop": true })), f64::INFINITY);
        assert_eq!(clip_plays(&json!({})), 1.0);
        assert_eq!(clip_plays(&json!({ "repeat": 4 })), 4.0);
        assert_eq!(clip_plays(&json!({ "repeat": 0 })), 1.0);
    }

    #[test]
    fn a_drawings_menu_has_in_betweens_symbols_and_motions_that_work() {
        use crate::app::ask::Queue;
        use fl_doc::choices::Choices;
        use fl_doc::owners::Owners;
        let doc = super::super::testutil::doc("tweens");
        let layer = list(&doc, "layers").iter().find(|l| s(l, "kind") == Some("vector") && !list(l, "cels").is_empty()).expect("a drawn layer").clone();
        let (lid, cel) = (s_or_empty(&layer, "id").to_string(), &list(&layer, "cels")[0]);
        let frame = f(cel, "start");
        let tweened = fl_doc::jv::truthy(cel.get("tween"));
        let store = Store::new(doc.clone());
        let hub = Hub::new(Choices::new(Owners::new(), None), Queue::new(false));
        let menu = cel_entries(&store, &hub, &lid, frame);
        let find = |label: &str| menu.iter().find_map(|e| match e { Entry::Item(i) if i.label == label => Some(i.clone()), _ => None });
        // Nothing waits on a part that is not here: a greyed row says what to do, never that the app lacks it.
        for e in &menu {
            if let Entry::Item(i) = e {
                assert!(!i.why.as_deref().unwrap_or("").contains("native"), "{}: {:?}", i.label, i.why);
            }
        }
        if tweened {
            assert!(find("Remove in-betweens").is_some_and(|i| i.enabled));
        } else {
            assert!(find("Make in-betweens (tween)").is_some_and(|i| i.enabled));
        }
        assert!(find("Make a symbol from the whole animation").is_some_and(|i| i.enabled));
        for m in ["bounce", "wobble", "float", "pop in", "shake", "fade in"] {
            let i = find(&format!("Make it {m}")).unwrap_or_else(|| panic!("no Make it {m}"));
            assert_eq!(i.enabled, !tweened, "{m}");
        }
        // Making a symbol of the animation is one undo step.
        let mut store = Store::new(doc);
        (find("Make a symbol from the whole animation").unwrap().run.unwrap())(&mut store, &hub);
        assert!(store.undo_label().is_some());
    }
}

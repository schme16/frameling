//! Every layer action goes back with Undo: each one is run on the sample documents, and Undo has to bring back the same document, the same
//! pixels, the layers that were picked and the one being drawn on.

use super::merge;
use crate::app::ask::Queue;
use crate::app::timeline::edit::Hub;
use crate::app::timeline::testutil::{doc, same};
use fl_doc::choices::Choices;
use fl_doc::doc::layers;
use fl_doc::jv::{s, s_or_empty};
use fl_doc::owners::Owners;
use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::effects_edit::{Drop, Node};
use fl_doc::tl::blend::Target;
use serde_json::Value;
use std::rc::Rc;

type Action = (&'static str, fn(&Rc<Hub>, &mut Store, &str, &[String]));

const ACTIONS: &[Action] = &[
    ("merge down", |_, st, id, _| {
        if let Some(under) = merge::below(st.doc(), id) {
            if let Ok(p) = merge::plan(st.doc(), &[under, id.to_string()], true) {
                merge::merge(st, &p, "Merge down");
            }
        }
    }),
    ("merge picked", |_, st, _, ids| {
        if let Ok(p) = merge::plan(st.doc(), ids, false) {
            merge::merge(st, &p, "Merge layers");
        }
    }),
    ("delete", |h, st, id, _| drop(h.run(st, |o| o.delete_layer(Some(id))))),
    ("delete picked", |h, st, _, ids| drop(h.run(st, |o| o.delete_layers(ids)))),
    ("duplicate", |h, st, id, _| drop(h.run(st, |o| o.duplicate_layer(Some(id))))),
    ("duplicate picked", |h, st, _, ids| drop(h.run(st, |o| o.duplicate_layers(ids)))),
    ("add vector", |h, st, id, _| drop(h.run(st, |o| o.add_vector_layer(Some(Some(id)))))),
    ("add pixel", |h, st, id, _| drop(h.run(st, |o| o.add_raster_layer(Some(Some(id)), 1.0)))),
    ("rename", |h, st, id, _| drop(h.run(st, |o| o.rename_layer(id, "Another name")))),
    ("up", |h, st, id, _| drop(h.run(st, |o| o.step_layer(true, Some(id))))),
    ("down picked", |h, st, _, ids| drop(h.run(st, |o| o.step_layers(ids, false)))),
    ("hide", |h, st, id, _| drop(h.run(st, |o| o.set_layer_visible(id, false)))),
    ("lock picked", |h, st, _, ids| drop(h.run(st, |o| o.set_layers_locked(ids, true)))),
    ("see-through", |h, st, id, _| drop(h.run(st, |o| o.set_layer_opacity(id, 0.3)))),
    ("blend", |h, st, id, _| {
        h.run(st, |o| o.set_blend(Target::Layer(id), "multiply"));
    }),
    ("solo", |h, st, id, _| h.run(st, |o| o.toggle_solo(id, &mut h.solo.borrow_mut()))),
    ("new folder", |h, st, id, _| drop(h.run(st, |o| o.make_folder(&[id.to_string()])))),
    ("folder of picked", |h, st, _, ids| drop(h.run(st, |o| o.make_folder(ids)))),
    ("into folder", |h, st, id, _| {
        h.run(st, |o| o.nest_node(&Node::Layer(id.into())));
    }),
    ("remove folder", |h, st, id, _| {
        let f = layers(st.doc()).iter().find(|l| s(l, "id") == Some(id)).map(|l| s_or_empty(l, "folder").to_string()).unwrap_or_default();
        h.run(st, |o| o.ungroup_folder(&f));
    }),
    ("add mask", |h, st, id, _| drop(h.run(st, |o| o.add_mask(id, "show")))),
    ("mask", |h, st, id, _| {
        h.run(st, |o| o.use_as_mask(id, false, "show"));
    }),
    ("effect", |h, st, id, _| crate::app::effects::menu::toggle(st, h, id, "shadow")),
    ("move", |h, st, id, ids| {
        if let Some(to) = ids.iter().find(|i| *i != id) {
            h.run(st, |o| o.move_node(&Node::Layer(id.into()), &Node::Layer(to.clone()), Drop::Above));
        }
    }),
    ("split pair", |h, st, id, _| drop(h.run(st, |o| o.unpair_layers(Some(id))))),
    ("delete pair", |h, st, id, _| drop(h.run(st, |o| o.delete_pair(Some(id))))),
];

const DOCS: &[&str] = &["kitchen-sink", "kinds", "nested", "offsets", "deep", "template-hero-sprites", "template-title-card", "template-tileset", "template-puppet", "template-camera-parallax", "template-walk-cycle"];

fn two_boards(mut d: Value) -> Value {
    fl_doc::boards::ensure_artboards(&mut d);
    let id = fl_doc::boards::active_id(&d);
    fl_doc::boards::duplicate_artboard(&mut d, &id, &mut Vec::new());
    d
}

/// The first drawing layer and pixel layer that sit together, made a pair.
fn paired(mut d: Value) -> Value {
    let at = layers(&d).windows(2).position(|w| s(&w[0], "kind") != s(&w[1], "kind") && w.iter().all(|l| matches!(s(l, "kind"), Some("vector" | "pixel"))));
    if let Some(i) = at {
        let (a, b) = (d["layers"][i]["id"].clone(), d["layers"][i + 1]["id"].clone());
        d["layers"][i]["pair"] = b;
        d["layers"][i + 1]["pair"] = a;
    }
    d
}

#[test]
fn every_layer_action_goes_back_with_undo() {
    let mut wrong: Vec<String> = Vec::new();
    let mut did: std::collections::BTreeMap<&str, usize> = Default::default();
    for name in DOCS {
        for (boards, pair) in [(false, false), (true, false), (false, true)] {
            let d = if boards { two_boards(doc(name)) } else if pair { paired(doc(name)) } else { doc(name) };
            let ids: Vec<String> = layers(&d).iter().map(|l| s_or_empty(l, "id").to_string()).collect();
            for (i, id) in ids.iter().enumerate().take(6) {
                for (what, run) in ACTIONS {
                    let mut st = Store::new(d.clone());
                    fl_doc::settle::add_app_settlers(&mut st);
                    let picks: Vec<String> = ids.iter().skip(i.saturating_sub(1)).take(2).cloned().collect();
                    st.set_ui(UiPatch { active_layer_id: Some(Some(id.clone())), layer_picks: Some(picks.clone()), ..Default::default() });
                    let hub = Hub::new(Choices::new(Owners::new(), None), Queue::new(false));
                    let (before, blobs) = (st.doc().clone(), st.blobs.clone());
                    run(&hub, &mut st, id, &picks);
                    let after = st.doc().clone();
                    if same(&before, &after) {
                        continue;
                    }
                    *did.entry(what).or_default() += 1;
                    let mut say = |why: &str| wrong.push(format!("{name}{} {what} on {id}: {why}", if boards { " (two artboards)" } else { "" }));
                    if st.history_list().0.len() != 1 {
                        say(&format!("made {} steps", st.history_list().0.len()));
                    }
                    st.undo();
                    if !same(st.doc(), &before) {
                        say("Undo left something changed");
                    }
                    if blobs.iter().any(|(k, b)| st.blobs.get(k) != Some(b)) {
                        say("pixels were changed in place");
                    }
                    if st.ui().active_layer_id.as_deref() != Some(id) || st.ui().layer_picks != picks {
                        say(&format!("the picked layers did not come back: {:?} {:?}", st.ui().active_layer_id, st.ui().layer_picks));
                    }
                    st.redo();
                    if !same(st.doc(), &after) {
                        say("Redo did not bring it back");
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong, such as:\n{}", wrong.len(), wrong.iter().take(60).cloned().collect::<Vec<_>>().join("\n"));
    for (what, _) in ACTIONS {
        assert!(did.contains_key(what), "{what} never did anything: {did:?}");
    }
}

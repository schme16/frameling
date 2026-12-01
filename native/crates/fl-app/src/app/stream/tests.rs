//! What the streaming parts do together, with the gate in front: a vote counted through the door's own request, one vote each, the
//! word of a round never in its view while it runs, Stop putting everything back, dares that put the view and the pen back, and
//! the prompt jar's pace and cap. The rules themselves are held to today's TypeScript in `fl-stream`.

use super::actions;
use super::core::{Core, Resource, ViewOp};
use fl_doc::choices::Choices;
use fl_doc::owners::Owners;
use fl_stream::gate::{Gate, Host, RejectReason, Verdict};
use serde_json::{Value, json};

fn rig() -> (Gate, Core) {
    let mut core = Core::new(Choices::new(Owners::new(), None));
    let mut gate = Gate::new();
    for d in actions::all_defs() {
        gate.register_action(d).unwrap();
    }
    gate.set_on(true, &mut core);
    (gate, core)
}

fn at(core: &mut Core, now: f64) {
    core.tick(now);
}

fn refused(v: &Verdict) -> (RejectReason, Option<String>) {
    match v {
        Verdict::Refused { reason, detail, .. } => (*reason, detail.clone()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_vote_counts_one_each_and_the_door_hears_why_not() {
    let (mut gate, mut core) = rig();
    let mut t = 1_000_000.0;
    // No vote yet: turned away, and told why.
    assert_eq!(refused(&gate.submit("vote.cast", &json!({"option": 1, "voter": "a"}), t, &mut core)), (RejectReason::Invalid, Some("closed".into())));
    core.now = t;
    core.start_vote(&json!({"question": "Which colour?", "options": ["Red", "Blue"], "seconds": 60})).unwrap();
    assert!(gate.submit("vote.cast", &json!({"option": 1, "voter": "a"}), t, &mut core).ok());
    assert!(gate.submit("vote.cast", &json!({"option": "blue", "voter": "b"}), t, &mut core).ok());
    // The same person again: the first stands.
    assert_eq!(refused(&gate.submit("vote.cast", &json!({"option": 2, "voter": "a"}), t, &mut core)), (RejectReason::Invalid, Some("again".into())));
    assert_eq!(refused(&gate.submit("vote.cast", &json!({"option": 9, "voter": "c"}), t, &mut core)).1, Some("no-option".into()));
    assert_eq!(refused(&gate.submit("vote.cast", &json!({"option": 1}), t, &mut core)).1, Some("no-voter".into()));
    let v = core.vote.as_ref().unwrap().view();
    assert_eq!((v.counts.clone(), v.total), (vec![1, 1], 2));
    // The vote ends by itself when its time is up, and what was kept to tell people apart is gone.
    t += 61_000.0;
    at(&mut core, t);
    assert!(!core.vote_open());
    assert_eq!(core.vote.as_ref().unwrap().held(), (None, vec![]));
    // It never acts on the result: the document is not here to touch. A new vote waits for the result to be closed.
    assert!(core.start_vote(&json!({"question": "Again?", "options": ["a", "b"]})).is_err());
    core.close_vote();
    assert!(core.start_vote(&json!({"question": "Again?", "options": ["a", "b"]})).is_ok());
}

#[test]
fn the_word_never_leaves_the_round_while_it_runs() {
    let (mut gate, mut core) = rig();
    let t = 5_000_000.0;
    core.now = t;
    core.start_round(&json!({"word": "elephant", "seconds": 60, "ending": "first"})).unwrap();
    let view = core.round.as_ref().unwrap().view().to_json().to_string();
    assert!(!view.contains("elephant"), "{view}");
    // A wrong guess is only counted; a right one ends the round, and the door says "ran" for both.
    assert!(gate.submit("guess.send", &json!({"guess": "a house", "player": "p1"}), t, &mut core).ok());
    assert!(gate.submit("guess.send", &json!({"guess": "an Elephant!", "player": "p2", "name": "Ann"}), t, &mut core).ok());
    let v = core.round.as_ref().unwrap().view();
    assert!(!v.open, "a right guess ends a first-wins round");
    assert_eq!(v.answer.as_deref(), Some("elephant"));
    // Names are shown only when the streamer chose that.
    assert_eq!(v.winner.unwrap().name, None);
    // Another guess after the end is turned away, never saying it was right or wrong.
    assert_eq!(refused(&gate.submit("guess.send", &json!({"guess": "cat", "player": "p3"}), t, &mut core)).1, Some("closed".into()));
    core.close_round();
    assert!(core.round.is_none());
}

#[test]
fn stop_puts_everything_back() {
    let (mut gate, mut core) = rig();
    gate.set_drawing_allowed(true, 0.0, &mut core);
    let t = 9_000_000.0;
    core.now = t;
    core.start_vote(&json!({"question": "Q?", "options": ["a", "b"]})).unwrap();
    core.start_round(&json!({"word": "cat"})).unwrap();
    // A dare that holds the view, and a pen modifier, both lasting.
    assert!(gate.submit("dare.flip", &Value::Null, t, &mut core).ok());
    assert!(gate.submit("penmod.shaky", &Value::Null, t + 4_000.0, &mut core).ok());
    assert!(core.claims.contains_key(&Resource::View) && core.claims.contains_key(&Resource::Pen));
    assert_eq!(core.view_ops, vec![ViewOp::Save, ViewOp::Flip]);
    assert!(super::pen::active().is_some());
    core.view_ops.clear();
    gate.kill(&mut core);
    core.stop_everything();
    assert!(core.vote.is_none() && core.round.is_none());
    assert!(core.claims.is_empty());
    assert_eq!(core.view_ops, vec![ViewOp::Restore]);
    assert!(super::pen::active().is_none());
    assert!(!gate.is_on());
    assert_eq!(gate.counts().kills, 1);
    // Nothing is taken after Stop.
    assert_eq!(refused(&gate.submit("quill.cheer", &Value::Null, t + 9_000.0, &mut core)).0, RejectReason::Off);
}

#[test]
fn the_greyscale_dare_drains_the_colour_and_gives_it_back() {
    let (mut gate, mut core) = rig();
    gate.set_drawing_allowed(true, 0.0, &mut core);
    let t = 9_000_000.0;
    core.now = t;
    assert!(gate.submit("dare.grey", &Value::Null, t, &mut core).ok());
    assert_eq!(core.view_ops, vec![ViewOp::Grey(true)]);
    assert_eq!(core.claims.get(&Resource::View).map(|c| c.label.as_str()), Some("Greyscale view"));
    core.view_ops.clear();
    // It ends by itself when its time is up, and puts the colour back.
    core.now = t + 10.0 * 60_000.0;
    core.tick(core.now);
    assert!(core.claims.is_empty());
    assert_eq!(core.view_ops, vec![ViewOp::Restore]);
}

#[test]
fn what_reaches_the_drawing_waits_for_the_switch() {
    let (mut gate, mut core) = rig();
    let t = 1.0e7;
    // Off after install: a dare that adds to the drawing, and every pen modifier, are turned away outright.
    assert_eq!(refused(&gate.submit("dare.googly", &Value::Null, t, &mut core)).0, RejectReason::Unavailable);
    assert_eq!(refused(&gate.submit("penmod.thin", &Value::Null, t, &mut core)).0, RejectReason::Unavailable);
    // A dare that only changes the view works with nothing else switched on.
    assert!(gate.submit("dare.zoom", &Value::Null, t, &mut core).ok());
    gate.set_drawing_allowed(true, t, &mut core);
    assert!(gate.submit("dare.googly", &Value::Null, t + 1.0, &mut core).ok());
    // Budge and jelly wobble move what is drawn, so they wait for the same switch as the rest.
    assert!(gate.submit("dare.budge", &Value::Null, t + 30_000.0, &mut core).ok());
    assert!(gate.submit("dare.jelly", &Value::Null, t + 60_000.0, &mut core).ok());
}

#[test]
fn the_jar_takes_words_at_a_pace_and_holds_a_few() {
    let (mut gate, mut core) = rig();
    let mut t = 2.0e7;
    core.now = t;
    assert!(gate.submit("jar.add", &json!("a frog in a teacup"), t, &mut core).ok());
    // The next one from anybody has to wait the usual pause (3 seconds), which is said.
    let (reason, detail) = refused(&gate.submit("jar.add", &json!("a hedgehog"), t + 500.0, &mut core));
    assert_eq!((reason, detail), (RejectReason::Cooldown, Some("channel-wait".into())));
    t += 4_000.0;
    core.now = t;
    // A repeat is quietly ignored; a link is stripped; nothing is kept but the words.
    assert!(gate.submit("jar.add", &json!("A  Frog in a teacup"), t, &mut core).ok());
    t += 4_000.0;
    core.now = t;
    assert!(gate.submit("jar.add", &json!("https://example.com draw a dragon"), t, &mut core).ok());
    let words: Vec<&str> = core.jar.slips.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(words, vec!["a frog in a teacup", "draw a dragon"]);
    // Nothing a viewer sends can pull a prompt out or show one: only the streamer's own pull has a hand.
    assert!(core.jar.hand.is_none());
    assert_eq!(refused(&gate.submit("jar.pull", &Value::Null, t, &mut core)).0, RejectReason::Unknown);
}

#[test]
fn a_welcome_is_a_number_not_a_pile() {
    let (mut gate, mut core) = rig();
    let t = 3.0e7;
    core.now = t;
    for i in 0..30 {
        assert!(gate.submit("quill.welcome.follow", &json!({"name": format!("Fan{i}")}), t, &mut core).ok());
    }
    // One turn takes them all, and says a few names and a number.
    core.tick(t + 10.0);
    let m = core.moment.clone().expect("Quill is welcoming");
    assert!(m.words.len() > 3);
    assert!(core.pile.size() == 0);
    // The same person following again is not welcomed twice.
    assert!(gate.submit("quill.welcome.follow", &json!({"name": "Fan0"}), t + 20.0, &mut core).ok());
    assert_eq!(core.pile.size(), 0);
}

#[test]
fn quill_asks_before_a_sign_goes_up() {
    let (mut gate, mut core) = rig();
    let t = 4.0e7;
    core.now = t;
    assert!(gate.submit("quill.sign", &json!("hello chat"), t, &mut core).ok());
    // A question is on screen, with the words covered until read; nothing is on the overlay's Quill yet.
    let q = core.question.clone().expect("a question");
    assert!(q.covered.is_some());
    assert!(core.moment.is_none());
    core.answer(Some(true));
    let m = core.moment.clone().expect("the sign is up");
    assert!(m.sign && m.words == "hello chat");
    // A no puts nothing up, and the streamer saying never means never.
    core.moment = None;
    assert!(gate.submit("quill.sign", &json!("another"), t + 40_000.0, &mut core).ok());
    core.answer(Some(false));
    assert!(core.moment.is_none());
}

#[test]
fn the_host_trait_is_what_the_gate_calls() {
    let (_gate, mut core) = rig();
    // Not ready until a vote runs, so a bot can ask first.
    assert!(!core.ready("vote.cast"));
    core.start_vote(&json!({"question": "Q?", "options": ["a", "b"]})).unwrap();
    assert!(core.ready("vote.cast"));
}

#[test]
fn budge_and_jelly_wobble_are_one_undo_step_each() {
    use fl_doc::store::Store;
    let doc = json!({
        "width": 800, "height": 600, "fps": 12, "length": 4,
        "layers": [{"id": "l1", "kind": "vector", "visible": true, "locked": false, "cels": [{"id": "c1", "start": 0, "length": 4, "drawingId": "d1"}]}],
        "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [{"id": "s1", "type": "stroke", "points": [{"x": 10.0, "y": 20.0}, {"x": 40.0, "y": 80.0}]}]}},
    });
    let mut store = Store::new(doc.clone());
    // Jelly wobble moves the points and Undo puts them back exactly.
    let target = fl_stream::dares::wobble_target(store.doc(), Some("l1"), 0.0).expect("a stroke to wobble");
    let setup = fl_stream::dares::wobble_setup(800.0, 600.0, &mut fl_stream::dares::seeded(4));
    super::wobble_step(&mut store, &target, &setup);
    assert_ne!(store.doc()["drawings"]["d1"], doc["drawings"]["d1"]);
    assert_eq!(store.doc()["drawings"]["d1"]["shapes"][0]["points"].as_array().unwrap().len(), 2, "nothing is lost");
    assert_eq!(store.undo_label(), Some("Audience dare: jelly wobble"));
    store.undo();
    assert_eq!(store.doc(), &doc);
    // Budge sets a key offset, leaves the drawing alone, and Undo takes the offset away.
    let t = fl_stream::dares::nudge_target(store.doc(), Some("l1"), 0.0).expect("a key to budge");
    super::budge_step(&mut store, 0, &t.cel_id, (12.0, -7.0));
    assert_eq!(store.doc()["layers"][0]["cels"][0]["offset"], json!({"x": 12.0, "y": -7.0}));
    assert_eq!(store.doc()["drawings"], doc["drawings"]);
    store.undo();
    assert_eq!(store.doc(), &doc);
    // Nothing to move on a locked or hidden layer.
    let mut locked = doc.clone();
    locked["layers"][0]["locked"] = json!(true);
    assert!(fl_stream::dares::wobble_target(&locked, Some("l1"), 0.0).is_none());
    assert!(fl_stream::dares::nudge_target(&locked, Some("l1"), 0.0).is_none());
}

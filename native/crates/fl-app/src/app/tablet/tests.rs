use super::trigger::*;
use super::*;
use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Vec2};

fn key(k: Key, m: Modifiers, pressed: bool) -> Event {
    Event::Key { key: k, physical_key: Some(k), pressed, repeat: false, modifiers: m }
}

fn ctrl_alt() -> Modifiers {
    Modifiers { ctrl: true, alt: true, ..Default::default() }
}

fn wheel(dy: f32) -> Event {
    Event::MouseWheel { unit: MouseWheelUnit::Line, delta: Vec2::new(0.0, dy), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Modifiers::NONE }
}

fn click(b: PointerButton, pressed: bool) -> Event {
    Event::PointerButton { pos: Pos2::ZERO, button: b, pressed, modifiers: Modifiers::NONE }
}

fn bound(control: &str, t: Trigger, command: &str) -> Tablet {
    let mut tb = Tablet::default();
    tb.learned(control, t);
    tb.set_command(control, Some(command.into()));
    tb
}

#[test]
fn a_key_with_modifiers_is_named_the_way_a_person_would() {
    assert_eq!(key_combo(Key::N, ctrl_alt()), "Ctrl+Alt+N");
    assert_eq!(key_combo(Key::B, Modifiers::NONE), "B");
    assert_eq!(key_combo(Key::Z, Modifiers { ctrl: true, shift: true, ..Default::default() }), "Ctrl+Shift+Z");
    assert_eq!(key_combo(Key::Space, Modifiers::NONE), "Space");
    assert_eq!(key_combo(Key::CloseBracket, Modifiers::NONE), "]");
}

#[test]
fn what_a_tablet_sends_reads_from_the_events_and_the_left_button_is_never_one_of_them() {
    let ev = vec![key(Key::Z, Modifiers { ctrl: true, ..Default::default() }, true), wheel(1.0), wheel(-2.0), click(PointerButton::Middle, true), click(PointerButton::Primary, true), Event::PointerMoved(Pos2::ZERO)];
    let seen = seen_in(&ev);
    let got: Vec<&Trigger> = seen.iter().map(|s| &s.trigger).collect();
    assert_eq!(got.len(), 4);
    assert_eq!(*got[1], Trigger::Scroll(Dir::Up));
    assert_eq!(*got[2], Trigger::Scroll(Dir::Down));
    assert_eq!(*got[3], Trigger::Mouse(MouseKey::Middle));
}

#[test]
fn a_trigger_is_saved_as_short_text_and_read_back() {
    for t in [Trigger::Key("Ctrl+Alt+N".into()), Trigger::Key("[".into()), Trigger::Scroll(Dir::Left), Trigger::Mouse(MouseKey::Forward), Trigger::Pad(7)] {
        assert_eq!(Trigger::from_text(&t.to_text()), Some(t.clone()), "{}", t.to_text());
    }
    for bad in ["", "key:", "scroll:sideways", "pad:0", "pad:x", "mouse:left", "wat"] {
        assert_eq!(Trigger::from_text(bad), None, "{bad}");
    }
    assert_eq!(Trigger::Scroll(Dir::Up).words(), "Scroll up");
    assert_eq!(Trigger::Pad(3).words(), "Tablet button 3");
}

#[test]
fn learning_takes_the_first_thing_that_arrives_and_keeps_it_from_doing_its_usual_job() {
    let mut t = Tablet::default();
    t.start_learning("pen1");
    let mut ev = vec![key(Key::Z, Modifiers { ctrl: true, ..Default::default() }, true), key(Key::Z, Modifiers { ctrl: true, ..Default::default() }, false)];
    let run = t.intercept(&mut ev, &[]);
    assert!(run.is_empty());
    assert!(ev.is_empty(), "the undo the pen button would have done never happens");
    assert_eq!(t.binding("pen1").unwrap().trigger, Some(Trigger::Key(key_combo(Key::Z, Modifiers { ctrl: true, ..Default::default() }))));
    assert_eq!(t.learn.waiting, None);
    assert_eq!(t.learn.last.as_deref(), Some("Ctrl+Z"));
}

#[test]
fn while_waiting_the_other_controls_do_nothing_either() {
    let mut t = Tablet::default();
    t.start_learning("dial1-up");
    let mut ev = vec![wheel(1.0), wheel(1.0), wheel(1.0)];
    t.intercept(&mut ev, &[]);
    assert!(ev.is_empty());
    assert_eq!(t.binding("dial1-up").unwrap().trigger, Some(Trigger::Scroll(Dir::Up)));
    // Nothing is waiting any more, so the next scroll is an ordinary one.
    let mut ev = vec![wheel(1.0)];
    t.intercept(&mut ev, &[]);
    assert_eq!(ev.len(), 1);
}

#[test]
fn the_left_button_and_the_pointer_still_work_while_waiting() {
    let mut t = Tablet::default();
    t.start_learning("key1");
    let mut ev = vec![click(PointerButton::Primary, true), Event::PointerMoved(Pos2::new(3.0, 4.0))];
    t.intercept(&mut ev, &[]);
    assert_eq!(ev.len(), 2);
    assert_eq!(t.learn.waiting.as_deref(), Some("key1"));
    // Escape is not taken for a control either.
    let mut ev = vec![key(Key::Escape, Modifiers::NONE, true)];
    t.intercept(&mut ev, &[]);
    assert_eq!(t.learn.waiting.as_deref(), Some("key1"));
}

#[test]
fn a_pad_button_the_system_reports_can_be_learned_and_then_runs_its_action() {
    let mut t = Tablet::default();
    t.start_learning("key2");
    t.intercept(&mut Vec::new(), &[3]);
    assert_eq!(t.binding("key2").unwrap().trigger, Some(Trigger::Pad(3)));
    t.set_command("key2", Some("edit.undo".into()));
    assert_eq!(t.intercept(&mut Vec::new(), &[3]), ["edit.undo"]);
    assert!(t.intercept(&mut Vec::new(), &[4]).is_empty());
}

#[test]
fn a_learned_key_runs_its_action_and_takes_its_letter_and_release_with_it() {
    let mut t = bound("key1", Trigger::Key("B".into()), "tools.brush");
    let mut ev = vec![key(Key::B, Modifiers::NONE, true), Event::Text("b".into()), Event::PointerMoved(Pos2::ZERO)];
    assert_eq!(t.intercept(&mut ev, &[]), ["tools.brush"]);
    assert_eq!(ev.len(), 1, "the key and its letter are gone, the pointer stays");
    // The release comes a frame later and goes too.
    let mut ev = vec![key(Key::B, Modifiers::NONE, false)];
    assert!(t.intercept(&mut ev, &[]).is_empty());
    assert!(ev.is_empty());
    // After that a B is a plain B again only if nothing is bound to it; here it still is.
    let mut ev = vec![key(Key::C, Modifiers::NONE, true), Event::Text("c".into())];
    assert!(t.intercept(&mut ev, &[]).is_empty());
    assert_eq!(ev.len(), 2);
}

#[test]
fn a_dial_turn_runs_its_action_once_a_click_and_does_not_also_zoom() {
    let mut t = bound("dial1-up", Trigger::Scroll(Dir::Up), "pixel.sizeUp");
    let mut ev = vec![wheel(1.0), wheel(-1.0), wheel(1.0)];
    assert_eq!(t.intercept(&mut ev, &[]), ["pixel.sizeUp", "pixel.sizeUp"]);
    assert_eq!(ev.len(), 1, "only the other way round is left for the canvas");
}

#[test]
fn a_pen_button_that_sends_a_mouse_button_takes_its_press_and_release() {
    let mut t = bound("pen3", Trigger::Mouse(MouseKey::Middle), "tools.hand");
    let mut ev = vec![click(PointerButton::Middle, true), click(PointerButton::Middle, false)];
    assert_eq!(t.intercept(&mut ev, &[]), ["tools.hand"]);
    assert!(ev.is_empty());
}

#[test]
fn a_held_key_that_repeats_runs_its_action_once() {
    let mut t = bound("key3", Trigger::Key("Ctrl+S".into()), "file.save");
    let mut press = key(Key::S, Modifiers { ctrl: true, ..Default::default() }, true);
    let mut repeat = key(Key::S, Modifiers { ctrl: true, ..Default::default() }, true);
    if let Event::Key { repeat: r, .. } = &mut repeat {
        *r = true;
    }
    if let Event::Key { repeat: r, .. } = &mut press {
        *r = false;
    }
    let mut ev = vec![press, repeat.clone(), repeat];
    assert_eq!(t.intercept(&mut ev, &[]), ["file.save"]);
}

#[test]
fn with_also_do_its_usual_job_nothing_is_taken_away() {
    let mut t = bound("key1", Trigger::Key("Space".into()), "timeline.play");
    t.also_usual = true;
    let mut ev = vec![key(Key::Space, Modifiers::NONE, true), key(Key::Space, Modifiers::NONE, false)];
    assert_eq!(t.intercept(&mut ev, &[]), ["timeline.play"]);
    assert_eq!(ev.len(), 2);
}

#[test]
fn a_control_with_no_action_yet_lets_everything_through() {
    let mut t = Tablet::default();
    t.learned("key1", Trigger::Key("B".into()));
    let mut ev = vec![key(Key::B, Modifiers::NONE, true), Event::Text("b".into())];
    assert!(t.intercept(&mut ev, &[]).is_empty());
    assert_eq!(ev.len(), 2);
}

#[test]
fn two_controls_cannot_both_own_one_trigger() {
    let mut t = bound("key1", Trigger::Key("B".into()), "tools.brush");
    t.learned("key2", Trigger::Key("B".into()));
    assert_eq!(t.binding("key1").unwrap().trigger, None);
    assert_eq!(t.binding("key2").unwrap().trigger, Some(Trigger::Key("B".into())));
}

#[test]
fn clearing_a_row_forgets_it_and_stops_it_waiting() {
    let mut t = bound("key1", Trigger::Key("B".into()), "tools.brush");
    t.start_learning("key1");
    t.clear("key1");
    assert!(t.binding("key1").is_none());
    assert_eq!(t.learn.waiting, None);
}

#[test]
fn the_map_is_saved_and_read_back_and_an_action_that_is_gone_is_dropped() {
    let mut t = bound("pen1", Trigger::Key("Ctrl+Alt+Z".into()), "edit.redo");
    t.learned("dial2-down", Trigger::Scroll(Dir::Down));
    t.set_command("dial2-down", Some("view.zoomOut".into()));
    t.also_usual = true;
    t.add_key_row();
    let back = Tablet::from_json(&t.to_json());
    assert_eq!(back.bindings, t.bindings);
    assert_eq!((back.also_usual, back.extra_keys), (true, 1));
    let odd = Tablet::from_json(&serde_json::json!({"controls": [{"control": "key1", "sends": "key:B", "does": "not.a.command"}, {"sends": "key:C"}, {"control": "key2"}]}));
    assert_eq!(odd.bindings.len(), 1);
    assert_eq!(odd.bindings[0].command, None);
    assert!(odd.bindings[0].trigger.is_some());
}

#[test]
fn every_action_offered_is_a_real_command() {
    let cat = crate::app::shell::data::load_registry();
    crate::app::extras::add(&cat);
    for (id, label) in ACTIONS {
        assert!(cat.get_command(id).is_some(), "{id} is not a command");
        assert!(!label.contains('\u{2014}'));
    }
    let mut ids: Vec<&str> = ACTIONS.iter().map(|(i, _)| *i).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), ACTIONS.len());
}

#[test]
fn the_rows_are_three_pen_buttons_five_keys_and_two_dials_and_can_grow() {
    let rows = controls(0);
    assert_eq!(rows.iter().filter(|c| c.group == "Pen").count(), 3);
    assert_eq!(rows.iter().filter(|c| c.group == "Keys").count(), 5);
    assert_eq!(rows.iter().filter(|c| c.group == "Dials").count(), 4);
    assert_eq!(controls(2).iter().filter(|c| c.group == "Keys").count(), 7);
}

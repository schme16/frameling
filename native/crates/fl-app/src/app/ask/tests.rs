use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fl_doc::choices::{AskOpts, Choices, Gently};
use fl_doc::owners::Owners;

use super::*;
use crate::app::shell::data;

fn store() -> (Choices, Queue) {
    let (_, defs) = data::load_catalogue();
    let c = Choices::new(Owners::new(), None);
    for d in defs {
        c.register_choice(d);
    }
    let q = Queue::new(false);
    q.install(&c);
    (c, q)
}

/// A choice that asks, and has more than one answer.
fn asking(c: &Choices) -> fl_doc::choices::ChoiceDef {
    c.all_choices().iter().map(|d| (**d).clone()).find(|d| d.silent != Some(true) && d.must_ask != Some(true) && d.options.len() > 1).expect("a question")
}

#[test]
fn a_choice_with_no_answer_puts_a_sheet_and_the_answer_is_remembered() {
    let (c, q) = store();
    let def = asking(&c);
    let got = Rc::new(RefCell::new(None));
    let g = got.clone();
    c.with_choice(&def.id, move |v| *g.borrow_mut() = Some(v.to_string()), &AskOpts::default()).unwrap();
    assert!(q.has_sheet());
    assert!(got.borrow().is_none(), "nothing happens until it is answered");
    let (shown, value, remember, _) = q.front().unwrap();
    assert_eq!(shown.id, def.id);
    assert_eq!(value, def.highlight.clone().unwrap_or(def.default.clone()));
    assert!(remember);
    let other = def.options.iter().find(|o| o.value != value && o.once != Some(true)).unwrap().value.clone();
    q.pick(&other);
    q.ok();
    assert_eq!(got.borrow().as_deref(), Some(other.as_str()));
    assert_eq!(c.remembered_choice(&def.id).as_deref(), Some(other.as_str()));
    assert!(!q.has_sheet());
    // Asked again: nothing to ask, it acts at once.
    let again = Rc::new(Cell::new(false));
    let a = again.clone();
    c.with_choice(&def.id, move |_| a.set(true), &AskOpts::default()).unwrap();
    assert!(again.get() && !q.has_sheet());
}

#[test]
fn not_remembering_asks_again_and_closing_uses_the_dismiss_or_usual_answer() {
    let (c, q) = store();
    let def = asking(&c);
    let got = Rc::new(RefCell::new(Vec::new()));
    let g = got.clone();
    c.with_choice(&def.id, move |v| g.borrow_mut().push(v.to_string()), &AskOpts::default()).unwrap();
    q.set_remember(false);
    q.ok();
    assert_eq!(c.remembered_choice(&def.id), None);
    let g = got.clone();
    c.with_choice(&def.id, move |v| g.borrow_mut().push(v.to_string()), &AskOpts::default()).unwrap();
    assert!(q.has_sheet());
    q.finish(None);
    assert_eq!(got.borrow().len(), 2);
    assert_eq!(got.borrow()[1], def.dismiss.clone().unwrap_or(def.default.clone()));
}

#[test]
fn a_question_that_comes_while_another_is_up_waits_its_turn() {
    let (c, q) = store();
    let ids: Vec<String> = c.all_choices().iter().filter(|d| d.silent != Some(true)).take(2).map(|d| d.id.clone()).collect();
    for id in &ids {
        c.with_choice(id, |_| {}, &AskOpts::default()).unwrap();
    }
    assert_eq!(q.front().unwrap().0.id, ids[0]);
    q.ok();
    assert_eq!(q.front().unwrap().0.id, ids[1]);
}

#[test]
fn the_first_sheet_is_the_only_one_that_carries_the_answer_all_button() {
    let (c, q) = store();
    let ids: Vec<String> = c.all_choices().iter().filter(|d| d.silent != Some(true)).take(2).map(|d| d.id.clone()).collect();
    for id in &ids {
        c.with_choice(id, |_| {}, &AskOpts::default()).unwrap();
    }
    assert!(q.front().unwrap().3);
    q.finish(None);
    assert!(!q.front().unwrap().3);
}

#[test]
fn a_one_off_pick_never_counts_as_the_first_sheet() {
    use fl_doc::choices::{ChoiceDef, ChoiceOption};
    let (c, q) = store();
    let opts = vec![ChoiceOption { once: Some(true), ..ChoiceOption::new("a", "Run") }, ChoiceOption { once: Some(true), ..ChoiceOption::new("b", "Jump") }];
    q.put_question(&ChoiceDef::new("layers.copyToArtboard", "Copy to artboard", "Which artboard?", opts, "a", "Layers"), Box::new(|_| {}));
    assert!(!q.front().unwrap().3, "no answer-all button on a pick");
    q.finish(None);
    // The next real question is still the first one met.
    let id = c.all_choices().iter().find(|d| d.silent != Some(true)).map(|d| d.id.clone()).unwrap();
    c.with_choice(&id, |_| {}, &AskOpts::default()).unwrap();
    assert!(q.front().unwrap().3);
}

#[test]
fn a_gentle_choice_does_the_usual_thing_says_so_and_change_asks_after_the_fact() {
    let (c, q) = store();
    let def = c.all_choices().iter().map(|d| (**d).clone()).find(|d| d.silent != Some(true) && d.must_ask != Some(true) && d.options.len() > 1 && d.options.iter().any(|o| o.value != d.default && o.once != Some(true))).unwrap();
    let ran = Rc::new(RefCell::new(Vec::new()));
    let undone = Rc::new(Cell::new(0));
    let (r, u) = (ran.clone(), undone.clone());
    c.with_choice(&def.id, move |v| r.borrow_mut().push(v.to_string()), &AskOpts { matters: None, gently: Some(Gently::Undo(Some(Rc::new(move || u.set(u.get() + 1))))) }).unwrap();
    assert_eq!(*ran.borrow(), vec![def.default.clone()]);
    assert!(!q.has_sheet(), "a toast, not a sheet");
    // Remembered, so it is a one-off.
    assert_eq!(c.remembered_choice(&def.id), Some(def.default.clone()));
    let toasts = q.toasts();
    assert_eq!(toasts.len(), 1);
    let change = toasts[0].action.clone().expect("a Change button");
    assert_eq!(change.label, "Change");
    (change.run)();
    assert!(q.has_sheet(), "Change puts the question");
    assert_eq!(q.front().unwrap().1, def.default, "on what was done");
    let other = def.options.iter().find(|o| o.value != def.default && o.once != Some(true)).unwrap().value.clone();
    q.pick(&other);
    q.ok();
    assert_eq!(undone.get(), 1, "the usual thing was taken back");
    assert_eq!(*ran.borrow(), vec![def.default.clone(), other.clone()]);
    assert_eq!(c.remembered_choice(&def.id), Some(other));
}

#[test]
fn a_gentle_choice_that_changed_nothing_is_forgotten_and_says_nothing() {
    let (c, q) = store();
    let def = asking(&c);
    q.set_history(Some(History { marker: Rc::new(|| 7), undo: Rc::new(|| {}) }));
    c.with_choice(&def.id, |_| {}, &AskOpts { matters: None, gently: Some(Gently::Yes) }).unwrap();
    assert!(q.toasts().is_empty());
    assert_eq!(c.remembered_choice(&def.id), None);
}

#[test]
fn answering_them_all_has_an_undo_and_a_way_to_behaviour() {
    let (c, q) = store();
    let before = c.usual_answer_ids().len();
    assert!(before > 50);
    assert_eq!(q.answer_usual(&c), before);
    assert!(c.usual_answer_ids().is_empty());
    let t = q.toasts().pop().unwrap();
    assert_eq!(t.kind, Kind::Success);
    assert_eq!(t.msg, format!("Answered {before} questions the usual way. Nothing will ask now."));
    assert_eq!(t.duration, std::time::Duration::from_millis(12000));
    (t.decline.unwrap().run)();
    assert_eq!(q.take_requests(), vec![Request::OpenPrefs("behaviour".into())]);
    (t.action.unwrap().run)();
    assert_eq!(c.usual_answer_ids().len(), before);
    assert!(q.toasts().iter().any(|t| t.msg.starts_with("Put back. Those")));
}

#[test]
fn a_question_closed_twice_stops_asking_and_says_so_with_a_way_back() {
    let (c, q) = store();
    let def = asking(&c);
    for _ in 0..2 {
        c.with_choice(&def.id, |_| {}, &AskOpts::default()).unwrap();
        q.finish(None);
    }
    let got = Rc::new(RefCell::new(None));
    let g = got.clone();
    c.with_choice(&def.id, move |v| *g.borrow_mut() = Some(v.to_string()), &AskOpts::default()).unwrap();
    assert!(!q.has_sheet());
    assert!(got.borrow().is_some());
    let t = q.toasts().pop().unwrap();
    assert!(t.msg.contains("twice") && t.msg.contains(&def.title));
    (t.action.unwrap().run)();
    c.with_choice(&def.id, |_| {}, &AskOpts::default()).unwrap();
    assert!(q.has_sheet(), "Ask me again puts it back");
}

#[test]
fn toasts_go_on_their_own_and_only_four_show() {
    let q = Queue::new(false);
    for i in 0..6 {
        q.toast(&format!("note {i}"), ToastOpts { duration_ms: Some(30), ..Default::default() });
    }
    assert_eq!(q.toasts().len(), 4);
    assert_eq!(q.toasts()[0].msg, "note 2");
    std::thread::sleep(std::time::Duration::from_millis(60));
    q.sweep();
    assert!(q.toasts().is_empty());
    let kept = q.toast("stays", ToastOpts { duration_ms: Some(0), ..Default::default() });
    q.sweep();
    assert_eq!(q.toasts().len(), 1);
    q.dismiss(kept);
    assert!(q.toasts().is_empty());
}

#[test]
fn a_choices_help_says_which_part_of_a_topic() {
    assert_eq!(help_target("behaviour#dialogs"), ("behaviour".to_string(), Some("dialogs".to_string())));
    assert_eq!(help_target("behaviour"), ("behaviour".to_string(), None));
}

#[test]
fn a_question_that_says_so_starts_with_remember_unticked() {
    let (_, q) = store();
    let mut def = fl_doc::choices::ChoiceDef::new("x.y", "X", "Which?", vec![fl_doc::choices::ChoiceOption::new("a", "A"), fl_doc::choices::ChoiceOption::new("b", "B")], "a", "Drawing");
    q.put_question(&def, Box::new(|_| {}));
    assert!(q.front().unwrap().2, "ticked as usual");
    q.finish(None);
    def.remember_off = Some(true);
    q.put_question(&def, Box::new(|_| {}));
    assert!(!q.front().unwrap().2, "unticked when the question asks for it");
}

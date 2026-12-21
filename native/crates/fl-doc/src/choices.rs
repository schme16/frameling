//! "Ask the first time, then remember" (`src/core/choices.ts`): behaviours where people reasonably differ. The first time it
//! matters, the person is asked; the answer is remembered and can be changed any time.
//!
//! Differences from TypeScript, all forced by it being a different language:
//! - No globals: one `Choices` handle (clones share the same book), made with `Choices::new`.
//! - Promises are continuations. The asker is given the choice plus a one-shot `Reply` it calls when the person answers
//!   (now or later), and `choose` takes the function to run with the answer. A second `choose` for a choice that is already
//!   being asked waits on the same answer: its function is kept in a list and run after the first, in order.
//! - Where TypeScript's promise would run a function one tick later (an answer that is already known), the function runs
//!   straight away. Nothing else happens in between, so the order of everything people can see is the same.
//! - Remembered answers are loaded from and saved as a JSON string, the shape localStorage's `frameling.choices.v1` holds
//!   (a flat object of id to answer). Saving goes through `set_save_hook`. Answers that are not strings are dropped on load.
//! - React hooks (`useChoice`, `useChoices`) are the screen's. `subscribe` and `answers` are what they would be built on.
//! - A `with_choice` for an id nobody has defined or answered, with no asker, runs nothing (TypeScript runs it with
//!   `undefined`); with an asker it says `Err`, as `choose` does (TypeScript throws).
//!
//! Nothing is borrowed while a callback runs, so a callback may call straight back in (a listener that changes a choice).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use serde_json::{Map, Value};

use crate::jsmap::JsMap;
use crate::owners::Owners;

#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceOption {
    pub value: String,
    pub label: String,
    pub detail: Option<String>,
    /// An answer for this time only ("Not now"): never remembered, and not offered in Preferences.
    pub once: Option<bool>,
    /// What was done when this answer was used without asking, in the past tense, for the toast.
    pub did: Option<String>,
}

impl ChoiceOption {
    pub fn new(value: &str, label: &str) -> ChoiceOption {
        ChoiceOption { value: value.into(), label: label.into(), detail: None, once: None, did: None }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceDef {
    pub id: String,
    /// Short name for Preferences.
    pub title: String,
    /// The question in the dialog, in plain words.
    pub question: String,
    pub options: Vec<ChoiceOption>,
    /// Used when nobody has answered yet and there's no way to ask.
    pub default: String,
    /// Used instead of the default when the dialog is closed without picking.
    pub dismiss: Option<String>,
    /// The option the dialog starts on, when that should differ from the default.
    pub highlight: Option<String>,
    /// Groups it in Preferences.
    pub category: String,
    pub help: Option<String>,
    pub quill: Option<bool>,
    /// Never ask: just use the remembered answer or the default.
    pub silent: Option<bool>,
    /// Always a sheet that stops and asks, never a toast, and left alone by "answer all the usual way".
    pub must_ask: Option<bool>,
    /// The sheet starts with "Remember my choice" unticked, for an answer that is better made on purpose (it changes or covers work).
    pub remember_off: Option<bool>,
}

impl ChoiceDef {
    pub fn new(id: &str, title: &str, question: &str, options: Vec<ChoiceOption>, default: &str, category: &str) -> ChoiceDef {
        ChoiceDef { id: id.into(), title: title.into(), question: question.into(), options, default: default.into(), dismiss: None, highlight: None, category: category.into(), help: None, quill: None, silent: None, must_ask: None, remember_off: None }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), self.id.clone().into());
        m.insert("title".into(), self.title.clone().into());
        m.insert("question".into(), self.question.clone().into());
        let options: Vec<Value> = self.options.iter().map(|o| {
            let mut m = Map::new();
            m.insert("value".into(), o.value.clone().into());
            m.insert("label".into(), o.label.clone().into());
            if let Some(d) = &o.detail { m.insert("detail".into(), d.clone().into()); }
            if let Some(d) = o.once { m.insert("once".into(), d.into()); }
            if let Some(d) = &o.did { m.insert("did".into(), d.clone().into()); }
            Value::Object(m)
        }).collect();
        m.insert("options".into(), Value::Array(options));
        m.insert("default".into(), self.default.clone().into());
        if let Some(d) = &self.dismiss { m.insert("dismiss".into(), d.clone().into()); }
        if let Some(d) = &self.highlight { m.insert("highlight".into(), d.clone().into()); }
        m.insert("category".into(), self.category.clone().into());
        if let Some(d) = &self.help { m.insert("help".into(), d.clone().into()); }
        if let Some(d) = self.quill { m.insert("quill".into(), d.into()); }
        if let Some(d) = self.silent { m.insert("silent".into(), d.into()); }
        if let Some(d) = self.must_ask { m.insert("mustAsk".into(), d.into()); }
        if let Some(d) = self.remember_off { m.insert("rememberOff".into(), d.into()); }
        Value::Object(m)
    }

    pub fn from_json(v: &Value) -> Option<ChoiceDef> {
        let o = v.as_object()?;
        let st = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_string);
        let bo = |k: &str| o.get(k).and_then(Value::as_bool);
        let options = o.get("options")?.as_array()?.iter().map(|p| {
            let p = p.as_object()?;
            let st = |k: &str| p.get(k).and_then(Value::as_str).map(str::to_string);
            Some(ChoiceOption { value: st("value")?, label: st("label")?, detail: st("detail"), once: p.get("once").and_then(Value::as_bool), did: st("did") })
        }).collect::<Option<Vec<_>>>()?;
        Some(ChoiceDef { id: st("id")?, title: st("title")?, question: st("question")?, options, default: st("default")?, dismiss: st("dismiss"), highlight: st("highlight"), category: st("category")?, help: st("help"), quill: bo("quill"), silent: bo("silent"), must_ask: bo("mustAsk"), remember_off: bo("rememberOff") })
    }

    fn silent(&self) -> bool {
        self.silent == Some(true)
    }
    fn must_ask(&self) -> bool {
        self.must_ask == Some(true)
    }
}

/// How a call is put: what to say about the moment it is asked in.
#[derive(Clone, Default)]
pub struct AskOpts {
    /// False when every answer would do the same thing right now: nothing is asked, nothing is remembered. None means true.
    pub matters: Option<bool>,
    /// Do the usual thing and say so in a toast with a Change button, instead of a sheet that stops the hand.
    pub gently: Option<Gently>,
}

/// TypeScript's `gently?: boolean | { undo?: () => void }`, with `false` and missing both as `None` in `AskOpts`.
#[derive(Clone)]
pub enum Gently {
    /// `true`.
    Yes,
    /// `{ undo }`: takes the thing back so another answer can be applied.
    Undo(Option<Rc<dyn Fn()>>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskPlan {
    Remembered,
    Usual,
    Weary,
    Toast,
    Sheet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AskFacts {
    pub remembered: bool,
    /// There is a way to ask at all.
    pub can_ask: bool,
    /// A preference rather than a question, or questions are being held back.
    pub silent: bool,
    pub matters: bool,
    pub gently: bool,
    pub must_ask: bool,
    /// There is a way to show a toast with a Change button.
    pub can_tell: bool,
    /// The sheet has been closed without an answer enough times this session.
    pub weary: bool,
}

/// The part of a call that decides how a choice is put. A pure function of what is known.
pub fn plan_ask(f: &AskFacts) -> AskPlan {
    if f.remembered {
        return AskPlan::Remembered;
    }
    if f.silent || !f.can_ask || !f.matters {
        return AskPlan::Usual;
    }
    if f.weary && !f.must_ask {
        return AskPlan::Weary;
    }
    if f.gently && f.can_tell && !f.must_ask {
        return AskPlan::Toast;
    }
    AskPlan::Sheet
}

/// How many times the sheet for a choice can be closed without an answer, in one session, before Frameling stops putting it.
pub const WEARY_AFTER: u32 = 2;

/// True once `closed` closes without an answer is enough, for a choice that is allowed to stop asking.
pub fn is_weary(closed: u32, def: Option<&ChoiceDef>) -> bool {
    closed >= WEARY_AFTER && def.is_some_and(|d| !d.must_ask() && !d.silent())
}

/// The answer used once Frameling stops asking: what closing the sheet did anyway.
pub fn weary_answer(def: &ChoiceDef) -> String {
    def.dismiss.clone().unwrap_or_else(|| def.default.clone())
}

/// What the person picked, and whether to remember it.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub value: String,
    pub remember: bool,
}

/// What the asker calls when the person answers, once. None means the dialog was closed without picking.
pub type Reply = Box<dyn FnOnce(Option<Answer>)>;
/// Puts a choice to the person. Provided by the screen; given the choice and the way to answer it.
pub type Asker = Rc<dyn Fn(&ChoiceDef, Reply)>;
/// Tells the person what was done the usual way and lets them change it: the choice, the value used, `run` (to apply another
/// value), `undo` (to take the thing back), and whether it was left unremembered (a weary choice).
pub type GentleTeller = Rc<dyn Fn(&ChoiceDef, &str, Rc<dyn Fn(&str)>, Option<Rc<dyn Fn()>>, bool)>;
/// Says that a question was not put because it was closed twice.
pub type WearyNotice = Rc<dyn Fn(&ChoiceDef, &str)>;
/// While it says true for a choice id (a lesson is playing), a choice nobody answered takes its default without a question.
pub type Deferral = Rc<dyn Fn(&str) -> bool>;

/// A sheet for this time only: the answers left out, and nothing in it is remembered.
#[derive(Debug, Clone, Default)]
pub struct AskOnly {
    pub without: Vec<String>,
}

/// Which listener to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListenerId(u64);

type Listener = Rc<dyn Fn(&Choices)>;

struct Inner {
    defs: JsMap<Rc<ChoiceDef>>,
    answers: JsMap<String>,
    asker: Option<Asker>,
    teller: Option<GentleTeller>,
    weary_notice: Option<WearyNotice>,
    deferral: Option<Deferral>,
    save_hook: Option<Rc<dyn Fn(&str)>>,
    listeners: Vec<(u64, Listener)>,
    next_listener: u64,
    // One question at a time: the functions waiting on the answer to a choice that is being asked.
    pending: HashMap<String, Vec<Box<dyn FnOnce(String)>>>,
    // Times each sheet was closed without an answer this session.
    closed: HashMap<String, u32>,
}

#[derive(Clone)]
pub struct Choices {
    inner: Rc<RefCell<Inner>>,
    owners: Owners,
}

impl Choices {
    /// `saved` is what localStorage held under `frameling.choices.v1`, if anything.
    pub fn new(owners: Owners, saved: Option<&str>) -> Choices {
        let mut answers = JsMap::new();
        if let Some(Value::Object(o)) = saved.filter(|s| !s.is_empty()).and_then(|s| serde_json::from_str::<Value>(s).ok()) {
            for (k, v) in o {
                if let Value::String(v) = v {
                    answers.set(&k, v);
                }
            }
        }
        let inner = Inner { defs: JsMap::new(), answers, asker: None, teller: None, weary_notice: None, deferral: None, save_hook: None, listeners: Vec::new(), next_listener: 0, pending: HashMap::new(), closed: HashMap::new() };
        Choices { inner: Rc::new(RefCell::new(inner)), owners }
    }

    // ---- saving and listening

    /// Called with the JSON text of every answer, each time one changes (what `localStorage.setItem` got).
    pub fn set_save_hook(&self, hook: Option<Rc<dyn Fn(&str)>>) {
        self.inner.borrow_mut().save_hook = hook;
    }

    /// The remembered answers as JSON text, exactly what is saved.
    pub fn to_json(&self) -> String {
        let m: Map<String, Value> = self.inner.borrow().answers.iter().map(|(k, v)| (k.to_string(), Value::from(v.clone()))).collect();
        serde_json::to_string(&Value::Object(m)).expect("answers are strings")
    }

    /// The remembered answers, in order.
    pub fn answers(&self) -> Vec<(String, String)> {
        self.inner.borrow().answers.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn save(&self) {
        let hook = self.inner.borrow().save_hook.clone();
        if let Some(h) = hook {
            h(&self.to_json());
        }
    }

    /// Runs every listener, in the order they were added, including ones added while this runs, and skipping ones removed.
    fn emit(&self) {
        let mut last = 0;
        loop {
            let next = self.inner.borrow().listeners.iter().find(|(id, _)| *id > last).map(|(id, f)| (*id, f.clone()));
            let Some((id, f)) = next else { break };
            last = id;
            f(self);
        }
    }

    fn add_listener(&self, f: Listener) -> ListenerId {
        let mut i = self.inner.borrow_mut();
        i.next_listener += 1;
        let id = i.next_listener;
        i.listeners.push((id, f));
        ListenerId(id)
    }

    /// Told whenever a choice or its answer changes (what React's `useSyncExternalStore` listens to).
    pub fn subscribe(&self, f: impl Fn() + 'static) -> ListenerId {
        self.add_listener(Rc::new(move |_| f()))
    }

    pub fn unsubscribe(&self, id: ListenerId) {
        self.inner.borrow_mut().listeners.retain(|(i, _)| *i != id.0);
    }

    /// Calls `f` whenever a remembered answer changes, with the choice and its new value (None = forgotten).
    pub fn on_choice_change(&self, f: impl Fn(&str, Option<&str>) + 'static) -> ListenerId {
        let seen = Rc::new(RefCell::new(self.inner.borrow().answers.clone()));
        // What has been seen is noted before `f` runs: an `f` that changes a choice itself makes a nested check, which must
        // not hear the same change again.
        let check = move |c: &Choices| {
            let before = seen.borrow().clone();
            let now = c.inner.borrow().answers.clone();
            *seen.borrow_mut() = now.clone();
            let mut ids: Vec<String> = Vec::new();
            for k in before.keys().chain(now.keys()) {
                if !ids.iter().any(|i| i == k) {
                    ids.push(k.to_string());
                }
            }
            for id in ids {
                if before.get(&id) != now.get(&id) {
                    f(&id, now.get(&id).map(String::as_str));
                }
            }
        };
        self.add_listener(Rc::new(check))
    }

    // ---- the parts the screen provides

    pub fn set_asker(&self, asker: Option<Asker>) {
        self.inner.borrow_mut().asker = asker;
    }
    pub fn set_gentle_teller(&self, teller: Option<GentleTeller>) {
        self.inner.borrow_mut().teller = teller;
    }
    pub fn set_weary_notice(&self, notice: Option<WearyNotice>) {
        self.inner.borrow_mut().weary_notice = notice;
    }
    /// While `deferral` says true for a choice, one nobody has answered yet takes its default without a question and without
    /// remembering it.
    pub fn set_choice_deferral(&self, deferral: Option<Deferral>) {
        self.inner.borrow_mut().deferral = deferral;
    }

    fn deferred(&self, id: &str) -> bool {
        let d = self.inner.borrow().deferral.clone();
        d.is_some_and(|d| d(id))
    }

    // ---- the choices and their answers

    /// Adds a choice (a feature's, inside `owners.with_owner`). Taking the feature away puts back the choice it replaced.
    pub fn register_choice(&self, def: ChoiceDef) {
        let id = def.id.clone();
        let mine = Rc::new(def);
        let before = self.inner.borrow_mut().defs.get(&id).cloned();
        self.inner.borrow_mut().defs.set(&id, mine.clone());
        let weak: Weak<RefCell<Inner>> = Rc::downgrade(&self.inner);
        let owners = self.owners.clone();
        self.owners.owned_undo(move || {
            let Some(inner) = weak.upgrade() else { return };
            let c = Choices { inner, owners };
            let same = c.inner.borrow().defs.get(&id).is_some_and(|d| Rc::ptr_eq(d, &mine));
            if !same {
                return;
            }
            match before {
                Some(b) => c.inner.borrow_mut().defs.set(&id, b),
                None => {
                    c.inner.borrow_mut().defs.delete(&id);
                }
            }
            c.emit();
        });
    }

    pub fn get_choice_def(&self, id: &str) -> Option<Rc<ChoiceDef>> {
        self.inner.borrow().defs.get(id).cloned()
    }

    pub fn all_choices(&self) -> Vec<Rc<ChoiceDef>> {
        self.inner.borrow().defs.values().cloned().collect()
    }

    /// The remembered answer, if there is one.
    pub fn remembered_choice(&self, id: &str) -> Option<String> {
        self.inner.borrow().answers.get(id).cloned()
    }

    /// The answer to use right now without asking: remembered, or the default (None for a choice nobody defined or answered).
    pub fn current_choice(&self, id: &str) -> Option<String> {
        let i = self.inner.borrow();
        i.answers.get(id).cloned().or_else(|| i.defs.get(id).map(|d| d.default.clone()))
    }

    /// Sets (or with None, forgets, so it will be asked again) the remembered answer.
    pub fn set_choice(&self, id: &str, value: Option<&str>) {
        {
            let mut i = self.inner.borrow_mut();
            match value {
                Some(v) => i.answers.set(id, v.to_string()),
                None => {
                    i.answers.delete(id);
                }
            }
        }
        self.save();
        self.emit();
    }

    /// Folds the remembered answers of retired choices into a new one: `pick` gets the old answers (in the order of `olds`, None
    /// where there was none) and returns the new answer, or None for none. Does nothing once the new choice has an answer.
    /// The old answers are always dropped.
    pub fn migrate_choices(&self, new_id: &str, olds: &[&str], pick: impl FnOnce(&[Option<String>]) -> Option<String>) {
        let (any, has_new, old_values) = {
            let i = self.inner.borrow();
            (olds.iter().any(|o| i.answers.contains(o)), i.answers.contains(new_id), olds.iter().map(|o| i.answers.get(o).cloned()).collect::<Vec<_>>())
        };
        if !any {
            return;
        }
        let next = if has_new { None } else { pick(&old_values) };
        {
            let mut i = self.inner.borrow_mut();
            for o in olds {
                i.answers.delete(o);
            }
            if let Some(v) = next {
                i.answers.set(new_id, v);
            }
        }
        self.save();
        self.emit();
    }

    /// Forgets every answer, so each will be asked again.
    pub fn reset_choices(&self) {
        {
            let mut i = self.inner.borrow_mut();
            i.answers.clear();
            i.closed.clear();
        }
        self.save();
        self.emit();
    }

    /// Puts a question that stopped asking back, for the rest of the session.
    pub fn ask_me_again(&self, id: &str) {
        self.inner.borrow_mut().closed.remove(id);
    }

    /// Puts one choice to the person with its sheet, whatever is remembered (the Change button on a toast). `done` gets what
    /// they picked, or None (also when nothing can be asked). Nothing is remembered here: the caller decides.
    pub fn ask_again(&self, id: &str, start_on: Option<&str>, only: Option<&AskOnly>, done: impl FnOnce(Option<Answer>) + 'static) {
        let (found, asker) = {
            let i = self.inner.borrow();
            (i.defs.get(id).cloned(), i.asker.clone())
        };
        let (Some(found), Some(asker)) = (found, asker) else { return done(None) };
        let mut def = (*found).clone();
        if let Some(only) = only {
            def.options = def.options.iter().filter(|o| !only.without.contains(&o.value)).map(|o| ChoiceOption { once: Some(true), ..o.clone() }).collect();
        }
        if let Some(s) = start_on.filter(|s| !s.is_empty()) {
            def.highlight = Some(s.to_string());
        }
        let me = self.clone();
        let id = id.to_string();
        asker(&def, Box::new(move |r| {
            if r.is_some() {
                me.inner.borrow_mut().closed.remove(&id);
            }
            done(r);
        }));
    }

    /// Puts a question that is not one of the registered choices to the person with its sheet, every time, and remembers nothing.
    /// `done` gets what they picked, or None when the sheet is closed (and when nothing can be asked).
    pub fn ask_now(&self, def: &ChoiceDef, done: impl FnOnce(Option<Answer>) + 'static) {
        let asker = self.inner.borrow().asker.clone();
        match asker {
            Some(asker) => asker(def, Box::new(done)),
            None => done(None),
        }
    }

    /// The choices "Answer them all the usual way" would set: not the ones that must always ask, nor the already answered.
    pub fn usual_answer_ids(&self) -> Vec<String> {
        let i = self.inner.borrow();
        i.defs.values().filter(|d| !d.must_ask() && !d.silent() && !i.answers.contains(&d.id)).map(|d| d.id.clone()).collect()
    }

    /// Sets every choice to its usual answer, so nothing asks again. Returns the ids it set, which `forget_answers` takes back.
    pub fn set_usual_answers(&self) -> Vec<String> {
        let ids = self.usual_answer_ids();
        {
            let mut i = self.inner.borrow_mut();
            for id in &ids {
                let d = i.defs.get(id).expect("a listed choice").default.clone();
                i.answers.set(id, d);
            }
        }
        self.save();
        self.emit();
        ids
    }

    /// Forgets just these answers, so they are asked again (the Undo of `set_usual_answers`).
    pub fn forget_answers(&self, ids: &[String]) {
        {
            let mut i = self.inner.borrow_mut();
            for id in ids {
                i.answers.delete(id);
            }
        }
        self.save();
        self.emit();
    }

    /// Whether a question can be put to the person at all right now (there is an asker, and nothing is holding questions).
    pub fn can_ask(&self, id: &str) -> bool {
        let (asker, silent) = {
            let i = self.inner.borrow();
            (i.asker.is_some(), i.defs.get(id).is_some_and(|d| d.silent()))
        };
        asker && !silent && !self.deferred(id)
    }

    fn closed_count(&self, id: &str) -> u32 {
        self.inner.borrow().closed.get(id).copied().unwrap_or(0)
    }

    /// The answer for a choice, asking the person the first time: `then` runs with it, straight away when it is known or can't be
    /// asked, otherwise when the person answers. Closing the dialog without picking gives `dismiss` or the default, and isn't
    /// remembered. A second call while the first is being asked waits for the same answer. `Err` for a choice nobody defined.
    pub fn choose(&self, id: &str, then: impl FnOnce(String) + 'static) -> Result<(), String> {
        let then: Box<dyn FnOnce(String)> = Box::new(then);
        let Some(def) = self.get_choice_def(id) else { return Err(format!("Unknown choice {id}")) };
        if let Some(known) = self.remembered_choice(id) {
            then(known);
            return Ok(());
        }
        let asker = self.inner.borrow().asker.clone();
        let Some(asker) = asker.filter(|_| !def.silent() && !self.deferred(id)) else {
            then(def.default.clone());
            return Ok(());
        };
        if is_weary(self.closed_count(id), Some(&def)) {
            // Closed twice already: do what closing does, and say so, without a sheet.
            let notice = self.inner.borrow().weary_notice.clone();
            let value = weary_answer(&def);
            if let Some(n) = notice {
                n(&def, &value);
            }
            then(value);
            return Ok(());
        }
        {
            let mut i = self.inner.borrow_mut();
            if let Some(waiting) = i.pending.get_mut(id) {
                waiting.push(then);
                return Ok(());
            }
            i.pending.insert(id.to_string(), vec![then]);
        }
        let me = self.clone();
        let id2 = id.to_string();
        let def2 = def.clone();
        asker(&def, Box::new(move |r| {
            let value = match r {
                None => {
                    *me.inner.borrow_mut().closed.entry(id2.clone()).or_insert(0) += 1;
                    def2.dismiss.clone().unwrap_or_else(|| def2.default.clone())
                }
                Some(r) => {
                    me.inner.borrow_mut().closed.remove(&id2);
                    let once = def2.options.iter().find(|o| o.value == r.value).is_some_and(|o| o.once == Some(true));
                    if r.remember && !once {
                        me.set_choice(&id2, Some(&r.value));
                    }
                    r.value
                }
            };
            let waiting = me.inner.borrow_mut().pending.remove(&id2).unwrap_or_default();
            for w in waiting {
                w(value.clone());
            }
        }));
        Ok(())
    }

    /// Runs `f` with the answer: straight away when it's already known or can't be asked, otherwise after the person answers.
    /// Prefer this over `choose` in event handlers, so remembered choices act instantly.
    pub fn with_choice(&self, id: &str, f: impl Fn(&str) + 'static, opts: &AskOpts) -> Result<(), String> {
        let f: Rc<dyn Fn(&str)> = Rc::new(f);
        let def = self.get_choice_def(id);
        let gently = opts.gently.is_some();
        let remembered = self.inner.borrow().answers.contains(id);
        let can_ask = self.inner.borrow().asker.is_some();
        let silent = def.as_ref().is_some_and(|d| d.silent()) || self.deferred(id);
        let can_tell = self.inner.borrow().teller.is_some();
        let plan = plan_ask(&AskFacts {
            remembered,
            can_ask,
            silent,
            matters: opts.matters != Some(false),
            gently,
            must_ask: def.as_ref().is_some_and(|d| d.must_ask()),
            can_tell,
            weary: is_weary(self.closed_count(id), def.as_deref()),
        });
        let undo = match &opts.gently {
            Some(Gently::Undo(u)) => u.clone(),
            _ => None,
        };
        match (plan, def) {
            (AskPlan::Remembered | AskPlan::Usual, _) => {
                if let Some(v) = self.current_choice(id) {
                    f(&v);
                }
            }
            (AskPlan::Weary, Some(def)) => {
                // Closed twice already: do what closing does, say so with a Change button, and remember nothing.
                let value = weary_answer(&def);
                let teller = self.inner.borrow().teller.clone();
                match teller {
                    Some(t) => t(&def, &value, f, undo, true),
                    None => f(&value),
                }
            }
            (AskPlan::Toast, Some(def)) => {
                // Do the usual thing now, say so, and remember it so the toast is a one-off.
                let teller = self.inner.borrow().teller.clone().expect("a toast needs a teller");
                self.set_choice(id, Some(&def.default));
                teller(&def, &def.default, f, undo, false);
            }
            _ => self.choose(id, move |v| f(&v))?,
        }
        Ok(())
    }
}

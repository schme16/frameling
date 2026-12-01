//! An edit that has to ask first. Drawing on a held frame, on an in-between, or in a drawing shown in several places asks a question
//! (`draw.heldFrame`, `draw.tweenFrame`, `draw.sharedDrawing`) the first time, as a sheet over the window (`app/ask`). Today's tools
//! hand `editActiveDrawing` a recipe and carry on; the change lands when the answer comes. The same here: the recipe waits in the
//! editor, the question goes to the choices store (which answers at once when it is remembered, or cannot be asked), and each frame
//! `pump` takes the answers that came and lets the edits go ahead, in the order they were made.

use super::edit::{edit_active_drawing, next_question, prepare, Answers, EditCx, EditOpts, EditResult, Target, Tracing};
use fl_doc::choices::Choices;
use fl_doc::draft::Draft;
use fl_doc::store::Store;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

pub type Recipe = Box<dyn FnOnce(&mut Draft, &Target)>;

/// What the tool that made the edit wants done once it has landed (or failed).
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Then {
    #[default]
    Nothing,
    /// A line ended here: Shift+click starts the next one from it.
    StrokeEnd(super::End),
    /// These shapes are what is selected.
    Select(Vec<String>),
    /// A paste landed: the shapes are selected and the next paste steps along from this drawing.
    Pasted(Vec<String>),
    /// The bucket poured this colour here: a little ring pops out.
    Pop { x: f64, y: f64, color: String },
    /// A symbol was made from the drawing: when it lands, its name and the instance to pick (the recipe fills this in).
    Symbol(std::rc::Rc<std::cell::RefCell<Option<(String, String)>>>),
}

/// An edit that is finished: what came of it, and what the tool wanted next.
pub struct Done {
    pub result: EditResult,
    pub then: Then,
}

struct Pending {
    label: String,
    coalesce: Option<String>,
    adds: bool,
    pixel: bool,
    recipe: Option<Recipe>,
    got: Answers,
    then: Then,
    /// The question out now, and where its answer will be left.
    asking: Option<(&'static str, Rc<RefCell<Option<String>>>)>,
}

/// The edits waiting for an answer (usually none).
#[derive(Default)]
pub struct Editor {
    queue: VecDeque<Pending>,
}

impl Editor {
    /// Makes the edit: now when nothing needs asking, otherwise once the answers are in (`None` until then).
    pub fn submit(&mut self, store: &mut Store, choices: &Choices, tracing: &mut Option<Tracing>, label: &str, opts: EditOpts, recipe: Recipe, then: Then) -> Option<Done> {
        let mut p = Pending { label: label.to_string(), coalesce: opts.coalesce.map(String::from), adds: opts.adds, pixel: opts.pixel, recipe: Some(recipe), got: Answers::new(), then, asking: None };
        match advance(&mut p, store, choices, tracing) {
            Some(d) => Some(d),
            None => {
                self.queue.push_back(p);
                None
            }
        }
    }

    /// Takes the answers that came since the last frame and lets the edits they unblock go ahead.
    pub fn pump(&mut self, store: &mut Store, choices: &Choices, tracing: &mut Option<Tracing>) -> Vec<Done> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.queue.len() {
            let p = &mut self.queue[i];
            if let Some((q, slot)) = &p.asking {
                let answer = slot.borrow_mut().take();
                match answer {
                    Some(v) => {
                        p.got.insert(q.to_string(), v);
                        p.asking = None;
                    }
                    None => {
                        i += 1;
                        continue;
                    }
                }
            }
            match advance(p, store, choices, tracing) {
                Some(d) => {
                    self.queue.remove(i);
                    out.push(d);
                }
                None => i += 1,
            }
        }
        out
    }
}

/// Goes as far as the answers allow: asks the next question, or makes the edit. None means it is waiting for an answer.
fn advance(p: &mut Pending, store: &mut Store, choices: &Choices, tracing: &mut Option<Tracing>) -> Option<Done> {
    loop {
        let opts = EditOpts { coalesce: p.coalesce.as_deref(), adds: p.adds, pixel: p.pixel };
        let prep = match prepare(store, &opts) {
            Ok(prep) => prep,
            Err(result) => return Some(Done { result, then: std::mem::take(&mut p.then) }),
        };
        match next_question(store, &prep, &p.got) {
            Some(q) => {
                // A remembered answer (or none to ask) comes back before `choose` returns; a sheet answers later.
                let slot: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
                let s = slot.clone();
                if choices.choose(q, move |v| *s.borrow_mut() = Some(v)).is_err() {
                    p.got.insert(q.to_string(), String::new());
                    continue;
                }
                let answer = slot.borrow_mut().take();
                match answer {
                    Some(v) => {
                        p.got.insert(q.to_string(), v);
                    }
                    None => {
                        p.asking = Some((q, slot));
                        return None;
                    }
                }
            }
            None => {
                let recipe = p.recipe.take().expect("an edit is made once");
                let mut cx = EditCx { choices, tracing, answers: Some(&p.got) };
                let result = edit_active_drawing(store, &mut cx, &p.label, EditOpts { coalesce: p.coalesce.as_deref(), adds: p.adds, pixel: p.pixel }, recipe);
                return Some(Done { result, then: std::mem::take(&mut p.then) });
            }
        }
    }
}

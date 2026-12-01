//! Preferences > Behaviour, and the answers on Streaming (`BehaviourPage`, `ChoiceRows` in `ChoiceDialog.tsx`): every question
//! the app would otherwise ask the first time, each with a list of answers. "Ask me" leaves it unanswered; a choice that never asks
//! shows its usual answer as "(default)" until you pick one.

use fl_doc::choices::{ChoiceDef, Choices};

use super::index::tables;
use super::page::PageCx;
use super::widgets::{Change, Control, Opt};
use crate::app::shell::widgets::select_width;

/// The words on the button that answers them all (`usualAnswersLabel`).
pub fn usual_label(n: usize) -> String {
    format!("Answer all {} the usual way and stop asking", questions(n))
}

fn questions(n: usize) -> String {
    if n == 1 { "1 question".into() } else { format!("{n} questions") }
}

/// What the list for a choice offers (`ChoiceRows`'s `<select>`): "Ask me" first unless it never asks, then each answer worth keeping.
pub fn options_for(c: &ChoiceDef, answered: bool) -> Vec<Opt> {
    let mut out = Vec::new();
    if c.silent != Some(true) {
        out.push(Opt::new("", "Ask me"));
    } else if !answered {
        let usual = c.options.iter().find(|o| o.value == c.default).map(|o| o.label.clone()).unwrap_or_default();
        out.push(Opt::new("", &format!("{usual} (default)")));
    }
    out.extend(c.options.iter().filter(|o| o.once != Some(true)).map(|o| Opt::new(&o.value, &o.label)));
    out
}

/// Is this one of the answers kept on the Streaming page?
pub fn on_streaming(c: &ChoiceDef) -> bool {
    tables().stream_choice_groups.contains(&c.category)
}

/// The widest a drop-down on this page grows. A longer answer is cut with dots rather than push the words off the row.
const EVEN_MAX: f32 = 300.0;

/// One width for every drop-down in a list: the longest answer of any of them, so the boxes line up and no answer is cut. The test
/// is the longest each can show (the "(default)" wording counts, as it shows until an answer is picked).
fn even_width(pc: &PageCx, defs: &[&ChoiceDef]) -> f32 {
    even_width_of(pc.ui.painter(), pc.cx.look, defs)
}

fn even_width_of(p: &egui::Painter, look: crate::app::shell::theme::Look, defs: &[&ChoiceDef]) -> f32 {
    let longest = defs
        .iter()
        .flat_map(|c| [options_for(c, false), options_for(c, true)])
        .map(|o| {
            let labels: Vec<&str> = o.iter().map(|x| x.label.as_str()).collect();
            select_width(p, look, &labels, 1000.0)
        })
        .fold(0.0, f32::max);
    longest.min(EVEN_MAX)
}

/// The rows for a list of choices, grouped by category. Returns what the person answered, if anything.
pub fn rows(pc: &mut PageCx, defs: &[&ChoiceDef], choices: &Choices, heading: bool) -> Option<(String, Option<String>)> {
    let mut changed = None;
    let mut last = String::new();
    // Each question stays in view under its name: they are what the answers are for.
    let was = pc.show_words;
    pc.show_words = true;
    let even = even_width(pc, defs);
    for c in defs {
        if heading && c.category != last {
            pc.group(&c.category);
            last = c.category.clone();
        }
        let answer = choices.remembered_choice(&c.id);
        let ctl = Control::Select { options: options_for(c, answer.is_some()), value: answer.clone().unwrap_or_default(), max: even, min: even };
        if let Some(Change::Select(v)) = pc.row(&format!("choice.{}", c.id), &c.title, Some(&c.question), Some(ctl), None) {
            changed = Some((c.id.clone(), if v.is_empty() { None } else { Some(v) }));
        }
    }
    pc.show_words = was;
    changed
}

/// The questions this page lists, one section per category, sections in the order each category first shows up and
/// the questions inside each in registration order (`BehaviourPage` groups them into a `Map`).
pub fn grouped(defs: &[std::rc::Rc<ChoiceDef>]) -> Vec<&ChoiceDef> {
    let mut cats: Vec<&str> = Vec::new();
    for c in defs.iter().filter(|c| !on_streaming(c)) {
        if !cats.contains(&c.category.as_str()) {
            cats.push(&c.category);
        }
    }
    cats.iter().flat_map(|cat| defs.iter().map(|d| d.as_ref()).filter(move |c| !on_streaming(c) && c.category == *cat)).collect()
}

/// The page. Returns a note to show when something happened.
pub fn show(pc: &mut PageCx, defs: &[std::rc::Rc<ChoiceDef>], choices: &Choices, asks: Option<&crate::app::ask::Queue>) -> Option<String> {
    let mut say = None;
    pc.title("Behaviour");
    pc.intro("How Frameling behaves where people like different things. Anything set to \"Ask me\" asks the first time it comes up.");
    let left = choices.usual_answer_ids().len();
    if left > 0 {
        if pc.button("usual-all", &usual_label(left), Some("Answer all the questions the usual way")) {
            // With a toast to say so (and an Undo); without one, a plain note.
            match asks {
                Some(q) => {
                    q.answer_usual(choices);
                }
                None => {
                    let ids = choices.set_usual_answers();
                    say = Some(format!("Answered {} the usual way. Nothing will ask now.", questions(ids.len())));
                }
            }
        }
    } else {
        pc.intro("Every question already has an answer.");
    }
    let list = grouped(defs);
    if let Some((id, v)) = rows(pc, &list, choices, true) {
        choices.set_choice(&id, v.as_deref());
    }
    say
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shell::data;

    #[test]
    fn a_silent_choice_shows_its_usual_answer_until_picked_and_never_offers_ask_me() {
        let (_, defs) = data::load_catalogue();
        let wheel = defs.iter().find(|d| d.id == "canvas.wheel").unwrap();
        let o = options_for(wheel, false);
        assert!(o[0].label.ends_with("(default)") && o[0].id.is_empty());
        let o = options_for(wheel, true);
        assert!(o.iter().all(|x| !x.id.is_empty()));
        let tap = defs.iter().find(|d| d.id == "canvas.spaceTap").unwrap();
        assert_eq!(options_for(tap, false)[0].label, "Ask me");
    }

    #[test]
    fn the_page_is_in_registration_order_one_section_per_category_like_todays() {
        let (_, defs) = data::load_catalogue();
        let defs: Vec<_> = defs.into_iter().map(std::rc::Rc::new).collect();
        let list = grouped(&defs);
        // Today's page starts at Drawing (the first thing the app registers), and Export comes after it.
        assert_eq!(list[0].id, "draw.heldFrame");
        assert_eq!(list[0].category, "Drawing");
        let mut seen: Vec<&str> = Vec::new();
        for c in &list {
            if seen.last() != Some(&c.category.as_str()) {
                assert!(!seen.contains(&c.category.as_str()), "{} is split in two", c.category);
                seen.push(&c.category);
            }
        }
        assert!(seen.iter().position(|c| *c == "Drawing") < seen.iter().position(|c| *c == "Export"));
        assert_eq!(list.len(), 147 - 28);
    }

    #[test]
    fn every_drop_down_is_as_wide_as_the_longest_answer_on_the_page() {
        let (_, defs) = data::load_catalogue();
        let defs: Vec<_> = defs.into_iter().map(std::rc::Rc::new).collect();
        let list = grouped(&defs);
        let ctx = egui::Context::default();
        let look = crate::app::shell::theme::Look::Cosy;
        let mut w = 0.0;
        let mut each = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            w = even_width_of(ui.painter(), look, &list);
            each = list.iter().map(|c| {
                let o = options_for(c, false);
                let labels: Vec<&str> = o.iter().map(|x| x.label.as_str()).collect();
                select_width(ui.painter(), look, &labels, 1000.0)
            }).collect();
        });
        out.textures_delta.clear();
        assert!(w <= EVEN_MAX && w >= 100.0, "{w}");
        // Nobody needs more than the shared width unless it is past the cap.
        assert!(each.iter().all(|x| *x <= w || w == EVEN_MAX), "a list is wider than the shared width {w}");
    }

    #[test]
    fn the_button_counts_the_questions() {
        assert_eq!(usual_label(1), "Answer all 1 question the usual way and stop asking");
        assert_eq!(usual_label(12), "Answer all 12 questions the usual way and stop asking");
    }

    #[test]
    fn streaming_answers_are_kept_for_the_streaming_page() {
        let (_, defs) = data::load_catalogue();
        let on: Vec<_> = defs.iter().filter(|c| on_streaming(c)).collect();
        assert_eq!(on.len(), 28);
    }
}

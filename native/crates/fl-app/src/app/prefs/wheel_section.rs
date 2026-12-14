//! The part of Preferences > Pen and tablet for the tool wheel: which place is where, for vector layers and for pixel layers. Which pen
//! button opens it is in the Pen buttons rows above ("Open the tool wheel"); the key is the backtick (`). The colour wheel's note is at the end.

use super::page::PageCx;
use super::pen_page::PenLink;
use super::widgets::{Change, Control, Opt};
use crate::app::wheel::places::{Kind, Place, Prefs};
use crate::app::wheel::ring::SLOTS;

const NONE: &str = "none";

/// What this part and the app say to each other: the wheel's places in, a changed set out.
#[derive(Default)]
pub struct WheelLink {
    pub prefs: Prefs,
    pub changed: Option<Prefs>,
    /// What each place can be, filled in by the app while Preferences is open.
    pub vector: Vec<Place>,
    pub pixel: Vec<Place>,
    pub editing: Option<Kind>,
}

/// Where place `s` is, in words.
pub fn place_name(s: usize) -> &'static str {
    ["Top", "Upper right", "Right, high", "Right", "Right, low", "Lower right", "Bottom", "Lower left", "Left, low", "Left", "Left, high", "Upper left"][s % SLOTS]
}

/// The choices for one place's drop-down: Empty, what can go there, and the current one if it is not in the list (a plugin's tool, a
/// command from a newer version) so it is shown and kept rather than swapped quietly.
pub fn options_for(candidates: &[Place], current: Option<&str>) -> Vec<Opt> {
    let mut v = vec![Opt::new(NONE, "Empty")];
    v.extend(candidates.iter().map(|p| Opt::new(&p.id, &p.label)));
    if let Some(c) = current {
        if !candidates.iter().any(|p| p.id == c) {
            v.push(Opt::new(c, c));
        }
    }
    v
}

pub fn show(pc: &mut PageCx, link: &mut PenLink) {
    let w = &mut link.wheel;
    pc.group("Tool wheel");
    super::pen_page::note(pc, "Hold the ` key (the one under Esc) and a ring of twelve places opens round your pointer. Flick toward one and let go to take it. Tap the key to leave the ring open, then click one. Esc puts it away. To use a pen button instead, set one of the pen buttons above to Open the tool wheel.");
    let which = w.editing.unwrap_or(Kind::Vector);
    let seg = Control::Seg { options: vec![Opt::new("vector", "Vector layers"), Opt::new("pixel", "Pixel layers")], value: which.word().to_string() };
    if let Some(Change::Seg(v)) = pc.row("wheel.which", "Which wheel", Some("Each kind of layer has its own twelve places, and the wheel shows the set for the layer you are on."), Some(seg), None) {
        w.editing = Some(if v == "pixel" { Kind::Pixel } else { Kind::Vector });
    }
    let which = w.editing.unwrap_or(Kind::Vector);
    let mut next = w.prefs.clone();
    for s in 0..SLOTS {
        let current = next.id(which, s).map(str::to_owned);
        let cands = if which == Kind::Pixel { &w.pixel } else { &w.vector };
        let ctl = Control::Select { options: options_for(cands, current.as_deref()), value: current.clone().unwrap_or_else(|| NONE.to_string()), max: 220.0, min: 0.0 };
        if let Some(Change::Select(v)) = pc.row(&format!("wheel.{}.{s}", which.word()), place_name(s), None, Some(ctl), None) {
            next.slots_mut(which)[s] = (v != NONE).then_some(v);
        }
    }
    if pc.button("wheel-reset", "Put the usual twelve back", Some("Put the usual twelve back")) {
        next.put_usual_back(which);
    }
    if next != w.prefs {
        w.prefs = next.clone();
        w.changed = Some(next);
    }
    pc.group("Colour wheel");
    super::pen_page::note(pc, "Hold Shift and the ` key and a ring of colours opens round your pointer: the ones you used lately first, then your drawing's own. Flick toward one and let go to make it colour A. Tap to leave the ring open, then click one. To use a pen button instead, set one of the pen buttons above to Open the colour wheel.");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(id: &str) -> Place {
        Place { id: id.into(), label: id.into(), tip: String::new() }
    }

    #[test]
    fn the_list_starts_with_empty_and_keeps_an_unknown_current_choice() {
        let c = [p("tools.pen"), p("edit.undo")];
        let o = options_for(&c, Some("tools.pen"));
        assert_eq!(o.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), vec!["none", "tools.pen", "edit.undo"]);
        let o = options_for(&c, Some("plugin.thing"));
        assert_eq!(o.last().map(|x| x.id.as_str()), Some("plugin.thing"));
        assert_eq!(options_for(&c, None).len(), 3);
    }

    #[test]
    fn there_is_a_name_for_each_place() {
        let names: std::collections::HashSet<&str> = (0..SLOTS).map(place_name).collect();
        assert_eq!(names.len(), SLOTS);
    }
}

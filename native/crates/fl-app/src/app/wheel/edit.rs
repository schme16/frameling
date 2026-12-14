//! Setting the wheels yourself by dragging: pick up a tool (from the tool rail) or a colour (a swatch, a recent colour, a palette colour)
//! and carry it toward the page, and the right wheel opens in the middle of it. Drop onto a place and it sits there, kept between runs.
//! Right-click a place on a wheel that is left open to empty it. This file is the small, pure part: what is being carried, which place is
//! under the pointer, and what dropping does to the places.

use egui::{Context, Id, Pos2};

use super::paint::TOOL_R;
use super::places::{Kind, Place, Prefs};
use super::ring::{slot_at, SLOTS};

/// What is being carried toward a wheel.
#[derive(Clone, PartialEq, Debug)]
pub enum Payload {
    /// A tool, by its id (`brush`).
    Tool(String),
    /// A colour, as the hex it was picked up as.
    Colour(String),
}

/// The ring's places are this much easier to hit than they are to see: the circle and a margin.
pub const HIT_R: f32 = TOOL_R + 9.0;

/// The place under `at` for a ring drawn round `centre`, if any.
pub fn slot_under(centre: Pos2, at: Pos2) -> Option<usize> {
    (0..SLOTS).map(|s| (s, (centre + slot_at(s) - at).length())).filter(|(_, d)| *d <= HIT_R).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(s, _)| s)
}

/// What dropping a tool on place `slot` does: the tool goes there. A tool already on the ring changes places with whatever was where
/// it dropped, so nothing is lost and nothing is on twice. `None` when the tool is not one for this kind of layer (nothing changes).
pub fn put_tool(prefs: &mut Prefs, kind: Kind, slot: usize, tool: &str, allowed: &[Place]) -> Option<()> {
    let id = format!("tools.{tool}");
    if slot >= SLOTS || !allowed.iter().any(|p| p.id == id) {
        return None;
    }
    let places = prefs.slots_mut(kind);
    places.resize(SLOTS, None);
    if let Some(from) = places.iter().position(|p| p.as_deref() == Some(id.as_str())) {
        places.swap(from, slot);
    } else {
        places[slot] = Some(id);
    }
    Some(())
}

/// Right-click on a place empties it. `true` when there was something there.
pub fn empty_place(prefs: &mut Prefs, kind: Kind, slot: usize) -> bool {
    let places = prefs.slots_mut(kind);
    match places.get_mut(slot) {
        Some(p) if p.is_some() => {
            *p = None;
            true
        }
        _ => false,
    }
}

// ---- what is being carried, shared between the part that picks it up and the wheel. Kept in the egui context.

fn current_id() -> Id {
    Id::NULL.with("wheel carry")
}
fn dropped_id() -> Id {
    Id::NULL.with("wheel dropped")
}

fn put(ctx: &Context, id: Id, p: Option<Payload>) {
    ctx.data_mut(|d| d.insert_temp(id, p));
}

fn take(ctx: &Context, id: Id) -> Option<Payload> {
    ctx.data_mut(|d| d.get_temp::<Option<Payload>>(id)).flatten().inspect(|_| put(ctx, id, None))
}

/// Something was picked up.
pub fn start(ctx: &Context, p: Payload) {
    put(ctx, current_id(), Some(p));
    ctx.request_repaint();
}

/// What is being carried now.
pub fn carrying(ctx: &Context) -> Option<Payload> {
    ctx.data(|d| d.get_temp::<Option<Payload>>(current_id())).flatten()
}

/// It was let go: the wheel decides what that means (once).
pub fn finish(ctx: &Context) {
    if let Some(p) = take(ctx, current_id()) {
        put(ctx, dropped_id(), Some(p));
        ctx.request_repaint();
    }
}

/// It was put down with Esc, or nowhere.
pub fn cancel(ctx: &Context) {
    put(ctx, current_id(), None);
}

/// What was let go this frame or just before, once.
pub fn take_dropped(ctx: &Context) -> Option<Payload> {
    take(ctx, dropped_id())
}

/// For a widget that can be picked up: call it with the widget's response (which needs `Sense::click_and_drag`) and what it holds.
pub fn source(resp: &egui::Response, payload: impl FnOnce() -> Payload) {
    if resp.drag_started() {
        start(&resp.ctx, payload());
    }
    if resp.drag_stopped() {
        finish(&resp.ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(id: &str) -> Place {
        Place { id: id.into(), label: id.into(), tip: String::new() }
    }

    #[test]
    fn the_place_under_the_pointer_is_the_one_its_circle_is_over() {
        let c = Pos2::new(400.0, 300.0);
        for s in 0..SLOTS {
            assert_eq!(slot_under(c, c + slot_at(s)), Some(s));
            // Off its middle, still on its circle.
            assert_eq!(slot_under(c, c + slot_at(s) + slot_at(s).normalized() * 25.0), Some(s));
        }
        assert_eq!(slot_under(c, c), None, "the middle is no place");
        assert_eq!(slot_under(c, c + egui::vec2(600.0, 0.0)), None, "far away");
    }

    #[test]
    fn a_tool_dropped_on_a_place_takes_it() {
        let mut p = Prefs::default();
        let allowed = [place("tools.brush"), place("tools.hand"), place("tools.pencil")];
        assert!(put_tool(&mut p, Kind::Vector, 5, "hand", &allowed).is_some());
        assert_eq!(p.id(Kind::Vector, 5), Some("tools.hand"));
        // The pixel set is its own.
        assert_eq!(p.id(Kind::Pixel, 5), Prefs::default().id(Kind::Pixel, 5));
    }

    #[test]
    fn a_tool_already_on_the_ring_swaps_with_the_place_it_is_dropped_on() {
        let mut p = Prefs::default();
        let allowed = [place("tools.brush"), place("tools.pencil")];
        // Vector: the brush is first, the pencil second.
        put_tool(&mut p, Kind::Vector, 1, "brush", &allowed).unwrap();
        assert_eq!(p.id(Kind::Vector, 0), Some("tools.pencil"));
        assert_eq!(p.id(Kind::Vector, 1), Some("tools.brush"));
        let n = p.vector.iter().filter(|x| x.as_deref() == Some("tools.brush")).count();
        assert_eq!(n, 1, "never on twice");
        // Dropped on itself changes nothing.
        let before = p.clone();
        put_tool(&mut p, Kind::Vector, 1, "brush", &allowed).unwrap();
        assert_eq!(p, before);
    }

    #[test]
    fn a_tool_that_does_not_suit_the_layer_changes_nothing() {
        let mut p = Prefs::default();
        let before = p.clone();
        assert!(put_tool(&mut p, Kind::Pixel, 2, "pen", &[place("tools.pencil")]).is_none());
        assert!(put_tool(&mut p, Kind::Pixel, 40, "pencil", &[place("tools.pencil")]).is_none(), "no such place");
        assert_eq!(p, before);
    }

    #[test]
    fn right_click_empties_a_place_once() {
        let mut p = Prefs::default();
        assert!(empty_place(&mut p, Kind::Vector, 3));
        assert_eq!(p.id(Kind::Vector, 3), None);
        assert!(!empty_place(&mut p, Kind::Vector, 3), "already empty");
        assert!(!empty_place(&mut p, Kind::Vector, 99));
    }

    #[test]
    fn what_is_carried_is_kept_until_it_is_let_go_and_then_dropped_once() {
        let ctx = Context::default();
        assert_eq!(carrying(&ctx), None);
        start(&ctx, Payload::Colour("#ff0000".into()));
        assert_eq!(carrying(&ctx), Some(Payload::Colour("#ff0000".into())));
        assert_eq!(take_dropped(&ctx), None);
        finish(&ctx);
        assert_eq!(carrying(&ctx), None);
        assert_eq!(take_dropped(&ctx), Some(Payload::Colour("#ff0000".into())));
        assert_eq!(take_dropped(&ctx), None, "once");
        start(&ctx, Payload::Tool("brush".into()));
        cancel(&ctx);
        finish(&ctx);
        assert_eq!(take_dropped(&ctx), None);
    }
}

//! Highlighting in a box of one line goes by how far along the pointer is, never by how high.
//!
//! egui takes a pointer more than 5 px above the letters as "the start" and more than 5 px under them as "the end". In a box of one line
//! that drops the highlight the moment a hand drifts off the line on the way from right to left. So while a one line box is held, the
//! pointer's height is kept on its line before egui reads it. The canvas and the pen read the true position elsewhere.

use egui::{Context, Event, Id, PointerButton, RawInput, Ui, ViewportId};
use std::collections::HashMap;

/// A box shorter than this has one line in it, unless it has said (`one_line`).
const ONE_LINE_H: f32 = 36.0;

/// Says whether a text box holds one line, for a box whose height doesn't tell.
pub fn one_line(ctx: &Context, id: Id, yes: bool) {
    ctx.data_mut(|d| d.insert_temp(id.with("one-line"), yes));
}

#[derive(Default)]
pub struct OneLine {
    /// The one line box under the pointer in each window, and the height of its line.
    over: HashMap<ViewportId, (Id, f32)>,
    /// The one being held, until the button comes up.
    held: HashMap<ViewportId, (Id, f32)>,
}

fn line_of(ctx: &Context, id: Id) -> Option<(Id, f32)> {
    egui::text_edit::TextEditState::load(ctx, id)?;
    let r = ctx.read_response(id)?.rect;
    let one = ctx.data(|d| d.get_temp::<bool>(id.with("one-line"))).unwrap_or(r.height() < ONE_LINE_H);
    one.then_some((id, r.center().y))
}

impl egui::Plugin for OneLine {
    fn debug_name(&self) -> &'static str {
        "one line boxes"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx();
        let at = ctx.viewport_id();
        let hovered: Vec<Id> = ctx.interaction_snapshot(|i| i.hovered.iter().copied().collect());
        match hovered.into_iter().find_map(|id| line_of(ctx, id)) {
            Some(o) => self.over.insert(at, o),
            None => self.over.remove(&at),
        };
        // The box can move under the hand, when its panel scrolls.
        if let Some((id, _)) = self.held.get(&at).copied() {
            match line_of(ctx, id) {
                Some(h) => self.held.insert(at, h),
                None => self.held.remove(&at),
            };
        }
    }

    fn input_hook(&mut self, _ctx: &Context, input: &mut RawInput) {
        let at = input.viewport_id;
        for e in &mut input.events {
            match e {
                Event::PointerMoved(pos) => {
                    if let Some((_, y)) = self.held.get(&at) {
                        pos.y = *y;
                    }
                }
                Event::PointerButton { pos, button: PointerButton::Primary, pressed, .. } => {
                    if *pressed {
                        match self.over.get(&at) {
                            Some(o) => self.held.insert(at, *o),
                            None => self.held.remove(&at),
                        };
                    }
                    if let Some((_, y)) = self.held.get(&at) {
                        pos.y = *y;
                    }
                    if !*pressed {
                        self.held.remove(&at);
                    }
                }
                Event::PointerGone => {
                    self.held.remove(&at);
                }
                _ => {}
            }
        }
    }
}

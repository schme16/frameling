//! The box round what is picked, as the X, Y, Width and Height boxes show it and change it. The Position and size section and the tool bar
//! both draw from here, so they always say the same thing and a number typed in either lands the same way. The drawing tools say what is
//! picked once a frame (`Draw::picked_box`), also while it is being dragged, so the numbers follow the pointer.

use super::cmds::{EditCmd, NumChange};
use super::state::EditState;
use super::widgets::{shown, NumOut};
use fl_doc::edit_ops::{self as eo, Rect};
use serde_json::Value;

/// What is picked, with the box round it in the page's pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Picked {
    #[default]
    Nothing,
    /// Pixels on a pixel layer. `size` is how many page pixels one of the art's takes.
    Pixels { rect: Rect, size: f64 },
    Shapes(Rect),
    /// One symbol on its own, with its transform (it remembers its scale and angle).
    Symbol { rect: Rect, transform: Value },
}

impl Picked {
    pub fn rect(&self) -> Option<Rect> {
        match self {
            Picked::Nothing => None,
            Picked::Pixels { rect, .. } | Picked::Shapes(rect) | Picked::Symbol { rect, .. } => Some(*rect),
        }
    }
}

/// Which things a number is for. Clicking on the page finishes a box, but the click has by then picked something else (or nothing), so a
/// number goes to what was picked while it was typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Who {
    pub layer: Option<String>,
    pub frame: f64,
    pub selection: Vec<String>,
    pub mask: Option<fl_pixel::mask::Mask>,
}

/// While box `id` has the keyboard and nothing is being pressed, what is picked now is what its number is for.
pub fn hold(ui: &egui::Ui, id: egui::Id, state: &EditState) {
    if !ui.memory(|m| m.has_focus(id)) {
        return;
    }
    state.typing.set(true);
    state.typing_in.set(Some(id));
    if !ui.input(|i| i.pointer.any_down() || i.pointer.any_pressed() || i.pointer.any_released()) {
        if let Some(w) = state.who.borrow_mut().take() {
            *state.held.borrow_mut() = Some(w);
            *state.held_box.borrow_mut() = state.picked.borrow().clone();
        }
    }
}

/// What the boxes show: what is picked, or while there are typed digits not yet finished, what they are for (so the box is still there to
/// finish when a click on the page has let go of everything).
pub fn to_show(ui: &egui::Ui, state: &EditState) -> Picked {
    let open = state.typing_in.get().is_some_and(|id| super::widgets::has_draft(ui.ctx(), id));
    if open { state.held_box.borrow().clone() } else { state.picked.borrow().clone() }
}

/// A change from one of the boxes, for what was picked as it was typed. An arrow key's step goes to what is picked as it is.
pub fn aimed(state: &EditState, o: NumOut, c: EditCmd) -> EditCmd {
    match state.held.borrow().clone().filter(|_| matches!(o, NumOut::Set(_))) {
        Some(w) => EditCmd::On(Box::new(w), Box::new(c)),
        None => c,
    }
}

/// One of the four boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    X,
    Y,
    Width,
    Height,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::X, Side::Y, Side::Width, Side::Height];

    pub fn label(self) -> &'static str {
        match self {
            Side::X => "X",
            Side::Y => "Y",
            Side::Width => "Width",
            Side::Height => "Height",
        }
    }

    /// One letter, for the bar.
    pub fn letter(self) -> &'static str {
        match self {
            Side::Width => "W",
            Side::Height => "H",
            _ => self.label(),
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Side::X => "How far from the left of the page the pick starts",
            Side::Y => "How far from the top of the page the pick starts",
            Side::Width => "How wide the pick is",
            Side::Height => "How tall the pick is",
        }
    }

    pub fn of(self, r: &Rect) -> f64 {
        match self {
            Side::X => r.x,
            Side::Y => r.y,
            Side::Width => r.w,
            Side::Height => r.h,
        }
    }

    /// The change that puts this side at `px` page pixels.
    pub fn change(self, px: f64, keep: bool) -> NumChange {
        match self {
            Side::X => NumChange::Move { x: Some(px), y: None },
            Side::Y => NumChange::Move { x: None, y: Some(px) },
            Side::Width => NumChange::Size { w: Some(px), h: None, keep },
            Side::Height => NumChange::Size { w: None, h: Some(px), keep },
        }
    }
}

/// How lengths are written: the unit from Preferences, or whole pixels of the art when pixels are picked.
#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    unit: String,
    dpi: f64,
    art: Option<f64>,
}

impl Scale {
    pub fn new(picked: &Picked, unit: &str, dpi: f64) -> Scale {
        let art = if let Picked::Pixels { size, .. } = picked { Some(size.max(1.0)) } else { None };
        Scale { unit: if art.is_some() { "px".into() } else { unit.into() }, dpi, art }
    }

    pub fn text(&self, px: f64) -> String {
        let t = match self.art {
            Some(size) => shown((px / size).round()),
            None => shown(eo::px_to(px, &self.unit, self.dpi)),
        };
        if t == "-0" { "0".into() } else { t }
    }

    /// `text` for the bar's narrower boxes: a long number keeps one place.
    pub fn short(&self, px: f64) -> String {
        let t = self.text(px);
        match t.split_once('.') {
            Some((_, places)) if places.len() > 1 && t.len() > 6 => t.parse::<f64>().map_or(t, |v| shown((v * 10.0).round() / 10.0)),
            _ => t,
        }
    }

    /// What was typed or stepped, in page pixels.
    pub fn px(&self, o: NumOut) -> f64 {
        let (NumOut::Set(v) | NumOut::Step(v)) = o;
        match self.art {
            Some(size) => v.round() * size,
            None => eo::to_px(v, &self.unit, self.dpi),
        }
    }

    /// Written after the number: nothing for pixels.
    pub fn suffix(&self) -> &str {
        if self.unit == "px" { "" } else { &self.unit }
    }

    /// What one press of an arrow key adds.
    pub fn step(&self) -> f64 {
        if self.unit == "px" { 1.0 } else { 10f64.powi(-(eo::unit_places(&self.unit) as i32)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect { x: 24.0, y: 8.0, w: 80.0, h: 40.0 };

    #[test]
    fn pixels_count_in_whole_pixels_of_the_art() {
        let s = Scale::new(&Picked::Pixels { rect: R, size: 8.0 }, "mm", 96.0);
        assert_eq!(Side::ALL.map(|f| s.text(f.of(&R))), ["3", "1", "10", "5"], "whatever the units are");
        assert_eq!(s.px(NumOut::Set(4.4)), 32.0, "half a pixel isn't a thing");
        assert_eq!((s.suffix(), s.step()), ("", 1.0));
    }

    #[test]
    fn shapes_go_by_the_units_from_preferences() {
        let s = Scale::new(&Picked::Shapes(R), "px", 96.0);
        assert_eq!((s.text(12.345), s.text(-0.001), s.suffix(), s.px(NumOut::Step(7.5))), ("12.35".into(), "0".into(), "", 7.5));
        assert_eq!((s.short(481.987), s.short(1234.56), s.short(1234.0), s.short(-210.25)), ("481.99".into(), "1234.6".into(), "1234".into(), "-210.3".into()));
        let s = Scale::new(&Picked::Shapes(R), "in", 96.0);
        assert_eq!((s.text(48.0), s.suffix(), s.px(NumOut::Set(2.0))), ("0.5".into(), "in", 192.0));
    }

    #[test]
    fn each_box_changes_its_own_side() {
        assert_eq!(Side::X.change(5.0, true), NumChange::Move { x: Some(5.0), y: None });
        assert_eq!(Side::Height.change(5.0, true), NumChange::Size { w: None, h: Some(5.0), keep: true });
    }
}

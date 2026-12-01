//! The Marks tool (`src/notes/marksTool.ts`): drag to draw an arrow, a circle or a quick sketch over the picture, click to write a few words, or
//! rub a mark out. What it draws is shown by `app/marks` (over the page, never part of the picture). The pen's state and the sums are
//! `fl_doc::marks`; the changes to the file are `Ops::keep_mark`, `erase_at`, held to today's.

use crate::app::draw::{Cx, Draw};
use fl_doc::marks::Place;
use fl_doc::tl::ops::{Behave, Ops};
use fl_pen::stream::ToolPointer;

#[derive(Default)]
pub struct MarksTool {
    rubbing: bool,
    pressed: bool,
}

impl MarksTool {
    pub fn pressed(&self) -> bool {
        self.pressed
    }
}

impl Draw {
    fn marks_erase(&mut self, x: f64, y: f64, cx: &mut Cx) {
        let mut ops = Ops::new(cx.store, Behave::from_choices(cx.choices));
        ops.erase_at(x, y, cx.zoom);
    }

    /// The words being typed are done: they are kept (asking where they belong, the first time) when they have some.
    pub fn marks_finish_text(&mut self) {
        if let Some(m) = self.marks.borrow_mut().finish_text() {
            self.marks_done.push(m);
        }
    }

    pub(super) fn marks_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.gest.marks.pressed = true;
        let shape = self.marks.borrow().shape.clone();
        if shape == "erase" {
            self.gest.marks.rubbing = true;
            self.marks_erase(e.x, e.y, cx);
            return;
        }
        let at = Place::now(cx.store);
        if shape == "text" {
            // A box already open is done with: clicking away keeps the words.
            self.marks_finish_text();
            self.marks.borrow_mut().begin_text(&fl_doc::doc::uid("m"), e.x, e.y, &at);
        } else {
            self.marks.borrow_mut().begin_stroke(&fl_doc::doc::uid("m"), &shape, e.x, e.y, &at);
        }
    }

    pub(super) fn marks_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if self.gest.marks.rubbing {
            self.marks_erase(e.x, e.y, cx);
        } else {
            self.marks.borrow_mut().move_stroke(e.x, e.y, e.shift, cx.zoom);
        }
    }

    pub(super) fn marks_up(&mut self, cx: &mut Cx) {
        self.gest.marks.pressed = false;
        if std::mem::take(&mut self.gest.marks.rubbing) {
            return;
        }
        let kept = self.marks.borrow_mut().finish_stroke(cx.zoom);
        if let Some(m) = kept {
            self.marks_done.push(m);
        }
    }

    /// Esc, or the tool was switched: the stroke in hand is dropped.
    pub(super) fn marks_cancel(&mut self) {
        self.gest.marks.pressed = false;
        self.gest.marks.rubbing = false;
        self.marks.borrow_mut().cancel_stroke();
    }

    /// The tool in hand changed away from Marks: a stroke is dropped and words half typed are kept.
    pub(super) fn marks_left(&mut self) {
        self.marks_cancel();
        self.marks_finish_text();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_doc::choices::Choices;
    use fl_doc::owners::Owners;
    use fl_doc::store::Store;
    use fl_pen::buttons::PointerType;
    use fl_pen::settings::PenSettings;
    use serde_json::{json, Value};

    fn doc() -> Value {
        json!({"format": "frameling", "version": 5, "id": "d1", "name": "Marks", "width": 200, "height": 100, "fps": 12, "length": 6,
            "layers": [{"id": "L1", "name": "Ink", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 6, "drawingId": "d"}]}],
            "drawings": {"d": {"id": "d", "kind": "vector", "shapes": []}}, "clips": [], "markers": [], "swatches": []})
    }

    fn ptr(x: f64, y: f64) -> ToolPointer {
        ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: 0.0, tilt_x: None, tilt_y: None, twist: None }
    }

    fn choices() -> Choices {
        let (_, defs) = crate::app::shell::data::load_catalogue();
        let c = Choices::new(Owners::new(), None);
        for d in defs {
            c.register_choice(d);
        }
        c
    }

    /// A pen that draws one thing with the Marks tool: down, a few moves, up. What it finished is left in `marks_done`.
    fn draw_one(shape: &str, from: (f64, f64), to: (f64, f64)) -> (Store, Draw) {
        let mut store = Store::new(doc());
        store.set_ui(fl_doc::store::UiPatch { tool: Some("marks".into()), active_layer_id: Some(Some("L1".into())), ..Default::default() });
        let mut draw = Draw::new();
        draw.marks.borrow_mut().shape = shape.into();
        let (ch, pen) = (choices(), PenSettings::default());
        let mut cx = Cx { store: &mut store, choices: &ch, pen: &pen, zoom: 1.0, camera: false };
        let t = Tool::of("marks").expect("the Marks tool");
        draw.down(t, &ptr(from.0, from.1), &mut cx);
        for i in 1..=4 {
            let f = i as f64 / 4.0;
            draw.move_to(&ptr(from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f), &mut cx);
        }
        draw.up(&ptr(to.0, to.1), &mut cx);
        (store, draw)
    }

    use crate::app::draw::Tool;

    #[test]
    fn a_drag_with_the_arrow_pen_is_an_arrow_waiting_to_be_kept() {
        let (_, draw) = draw_one("arrow", (10.0, 10.0), (80.0, 40.0));
        assert_eq!(draw.marks_done.len(), 1);
        let m = &draw.marks_done[0];
        assert_eq!(m["kind"], "arrow");
        assert_eq!(m["pts"], json!([10, 10, 80, 40]));
        assert!(draw.marks.borrow().draft.is_none(), "the pen is empty again");
    }

    #[test]
    fn a_tap_leaves_no_speck() {
        let (_, draw) = draw_one("circle", (10.0, 10.0), (11.0, 11.0));
        assert!(draw.marks_done.is_empty());
    }

    #[test]
    fn the_rubber_takes_a_mark_the_pen_is_on() {
        let mut store = Store::new(doc());
        store.update("Mark", |d| {
            d.set(&fl_doc::path!(), "marks", json!([{"id": "m1", "kind": "arrow", "pts": [10, 10, 80, 10]}]));
        }, Default::default());
        store.set_ui(fl_doc::store::UiPatch { tool: Some("marks".into()), active_layer_id: Some(Some("L1".into())), ..Default::default() });
        let mut draw = Draw::new();
        draw.marks.borrow_mut().shape = "erase".into();
        let (ch, pen) = (choices(), PenSettings::default());
        let mut cx = Cx { store: &mut store, choices: &ch, pen: &pen, zoom: 1.0, camera: false };
        draw.down(Tool::of("marks").unwrap(), &ptr(40.0, 12.0), &mut cx);
        draw.up(&ptr(40.0, 12.0), &mut cx);
        assert!(fl_doc::jv::list(store.doc(), "marks").is_empty());
        assert_eq!(store.undo_label(), Some("Rub out a mark"));
    }

    #[test]
    fn words_are_kept_when_they_have_some_and_an_empty_box_just_goes_away() {
        let (_, mut draw) = draw_one("text", (20.0, 20.0), (20.0, 20.0));
        assert!(draw.marks_done.is_empty(), "the box is open, not kept");
        assert!(draw.marks.borrow().typing.is_some());
        draw.marks.borrow_mut().type_text("  Too stiff here ");
        draw.marks_finish_text();
        assert_eq!(draw.marks_done.len(), 1);
        assert_eq!(draw.marks_done[0]["text"], "Too stiff here");
        let (_, mut empty) = draw_one("text", (20.0, 20.0), (20.0, 20.0));
        empty.marks_finish_text();
        assert!(empty.marks_done.is_empty());
    }

    #[test]
    fn leaving_the_tool_drops_a_stroke_and_keeps_the_words() {
        let mut store = Store::new(doc());
        store.set_ui(fl_doc::store::UiPatch { tool: Some("marks".into()), active_layer_id: Some(Some("L1".into())), ..Default::default() });
        let mut draw = Draw::new();
        draw.marks.borrow_mut().begin_text("m1", 5.0, 5.0, &Place::now(&store));
        draw.marks.borrow_mut().type_text("hello");
        draw.marks.borrow_mut().draft = Some(json!({"id": "m2", "kind": "arrow", "pts": [0, 0, 5, 5]}));
        store.set_ui(fl_doc::store::UiPatch { tool: Some("select".into()), ..Default::default() });
        let (ch, pen) = (choices(), PenSettings::default());
        let mut cx = Cx { store: &mut store, choices: &ch, pen: &pen, zoom: 1.0, camera: false };
        draw.frame(&mut cx);
        assert!(draw.marks.borrow().draft.is_none());
        assert_eq!(draw.marks_done.len(), 1);
        assert_eq!(draw.marks_done[0]["text"], "hello");
    }
}

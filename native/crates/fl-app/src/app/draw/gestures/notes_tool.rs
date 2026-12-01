//! The Notes tool (`src/notes/tool.ts`): click the canvas to leave a note, then type. The tool only says where; the host starts the note
//! (it has the notes' own state, and asks once whether notes belong to the frame or the page).

use crate::app::draw::Draw;
use fl_pen::stream::ToolPointer;

/// Screen pixels a press may wander and still be a click.
const CLICK_PX: f64 = 5.0;

#[derive(Default)]
pub struct NotesTool {
    start: Option<(f64, f64, f64)>,
}

impl NotesTool {
    pub fn pressed(&self) -> bool {
        self.start.is_some()
    }
}

impl Draw {
    pub(super) fn notes_down(&mut self, e: &ToolPointer, zoom: f64) {
        self.gest.notes.start = Some((e.x, e.y, zoom));
    }

    pub(super) fn notes_up(&mut self, e: &ToolPointer) {
        let Some((x, y, zoom)) = self.gest.notes.start.take() else { return };
        if (e.x - x).hypot(e.y - y) * zoom > CLICK_PX {
            return;
        }
        self.note_clicks.push((x, y));
    }

    pub(super) fn notes_cancel(&mut self) {
        self.gest.notes.start = None;
    }
}

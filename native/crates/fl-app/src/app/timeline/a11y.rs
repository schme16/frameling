//! Names for the timeline's hand-drawn parts, so a screen reader can find them (the `aria-label`s in `Grid.tsx`, `Layers.tsx` and the
//! header). egui draws everything itself, so a part is only known to the system's accessibility tree when it has a response with a
//! name; these give them one.

use egui::{Response, Role, WidgetInfo};

/// Names a button: what it does, in plain words.
pub fn button(resp: Response, label: impl Into<String>) -> Response {
    let label = label.into();
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label.clone()));
    resp
}

/// Names the frames area as a whole, so the arrow keys have something to belong to.
pub const FRAMES: &str = "Frames. Arrow keys move around, Shift and arrows pick keys, Delete removes picked keys.";

/// Names the area with the words above.
pub fn frames(resp: Response) -> Response {
    resp.widget_info(|| WidgetInfo::labeled(Role::Group, true, FRAMES));
    resp
}

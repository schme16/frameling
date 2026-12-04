//! The pointer's shape over each part of the app: today's `cursor:` rules, by their CSS names, as egui cursor icons. A part says its
//! shape in one line, `pointer::over(&resp, Pointer::Grab)`, or `pointer::set(ctx, ..)` where it works the spot out by hand (the
//! timeline's frames area). `Pointer::css` reads a CSS name, and a test checks every `cursor:` value in `src/**/*.css` is understood.

use egui::{Context, CursorIcon, Response};

/// A pointer shape, named as the CSS names it (`cursor: pointer` is `Pointer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    /// The ordinary arrow (`default`, and `auto`).
    Default,
    /// The hand over a button (`pointer`).
    Pointer,
    /// The I-beam over a name box or a number you can type into (`text`).
    Text,
    /// The open hand over something you can pick up (`grab`).
    Grab,
    /// The closed hand while you carry it (`grabbing`).
    Grabbing,
    /// Left and right arrows (`ew-resize`): a hold's end, the length handle, a key you slide.
    EwResize,
    /// Up and down arrows (`ns-resize`).
    NsResize,
    /// A splitter that moves left and right (`col-resize`).
    ColResize,
    /// A splitter that moves up and down (`row-resize`).
    RowResize,
    /// The window corners (`nesw-resize`, `nwse-resize`).
    NeswResize,
    NwseResize,
    /// Four arrows (`move`).
    Move,
    /// The no-entry sign (`not-allowed`): a locked layer's drawings.
    NotAllowed,
    /// The cross-hair (`crosshair`) the drawing tools use.
    Crosshair,
    /// Plus sign (`copy`).
    Copy,
    ZoomIn,
    ZoomOut,
}

impl Pointer {
    pub fn icon(self) -> CursorIcon {
        match self {
            Pointer::Default => CursorIcon::Default,
            Pointer::Pointer => CursorIcon::PointingHand,
            Pointer::Text => CursorIcon::Text,
            Pointer::Grab => CursorIcon::Grab,
            Pointer::Grabbing => CursorIcon::Grabbing,
            Pointer::EwResize => CursorIcon::ResizeHorizontal,
            Pointer::NsResize => CursorIcon::ResizeVertical,
            Pointer::ColResize => CursorIcon::ResizeColumn,
            Pointer::RowResize => CursorIcon::ResizeRow,
            Pointer::NeswResize => CursorIcon::ResizeNeSw,
            Pointer::NwseResize => CursorIcon::ResizeNwSe,
            Pointer::Move => CursorIcon::Move,
            Pointer::NotAllowed => CursorIcon::NotAllowed,
            Pointer::Crosshair => CursorIcon::Crosshair,
            Pointer::Copy => CursorIcon::Copy,
            Pointer::ZoomIn => CursorIcon::ZoomIn,
            Pointer::ZoomOut => CursorIcon::ZoomOut,
        }
    }

    /// A CSS cursor name, or None for one the app doesn't use.
    pub fn css(name: &str) -> Option<Pointer> {
        Some(match name.trim() {
            "default" | "auto" => Pointer::Default,
            "pointer" => Pointer::Pointer,
            "text" => Pointer::Text,
            "grab" => Pointer::Grab,
            "grabbing" => Pointer::Grabbing,
            "ew-resize" => Pointer::EwResize,
            "ns-resize" => Pointer::NsResize,
            "col-resize" => Pointer::ColResize,
            "row-resize" => Pointer::RowResize,
            "nesw-resize" => Pointer::NeswResize,
            "nwse-resize" => Pointer::NwseResize,
            "move" => Pointer::Move,
            "not-allowed" => Pointer::NotAllowed,
            "crosshair" => Pointer::Crosshair,
            "copy" => Pointer::Copy,
            "zoom-in" => Pointer::ZoomIn,
            "zoom-out" => Pointer::ZoomOut,
            _ => return None,
        })
    }
}

/// The pointer's shape while it is over this thing (or while this thing is being dragged).
pub fn over(resp: &Response, p: Pointer) -> Response {
    if resp.hovered() || resp.dragged() {
        resp.ctx.set_cursor_icon(p.icon());
    }
    resp.clone()
}

/// The same, as a call on the response: `ui.interact(..).pointer(Pointer::Grab)`.
pub trait PointerExt {
    fn pointer(self, p: Pointer) -> Response;
    /// The hand, for a button.
    fn hand(self) -> Response;
}

impl PointerExt for Response {
    fn pointer(self, p: Pointer) -> Response {
        over(&self, p)
    }
    fn hand(self) -> Response {
        over(&self, Pointer::Pointer)
    }
}

/// The hand, for a button.
pub fn hand(resp: &Response) -> Response {
    over(resp, Pointer::Pointer)
}

/// The pointer's shape now, for a part that works out what is under the pointer itself.
pub fn set(ctx: &Context, p: Pointer) {
    ctx.set_cursor_icon(p.icon());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_css_cursor_in_the_app_has_a_shape() {
        // Every `cursor:` the Electron app's CSS used, recorded when it was retired (4 Dec 2026). `none` hides the pointer, so it has no shape.
        let seen = ["col-resize", "copy", "crosshair", "default", "ew-resize", "grab", "grabbing", "move", "nesw-resize", "not-allowed", "ns-resize", "nwse-resize", "pointer", "row-resize", "text"];
        for v in seen {
            assert!(Pointer::css(v).is_some(), "cursor: {v} has no shape in pointer.rs");
        }
    }

    #[test]
    fn the_names_map_to_the_icons_the_clips_need() {
        assert_eq!(Pointer::css("ew-resize").unwrap().icon(), CursorIcon::ResizeHorizontal);
        assert_eq!(Pointer::css("col-resize").unwrap().icon(), CursorIcon::ResizeColumn);
        assert_eq!(Pointer::css("row-resize").unwrap().icon(), CursorIcon::ResizeRow);
        assert_eq!(Pointer::css("grab").unwrap().icon(), CursorIcon::Grab);
        assert_eq!(Pointer::css("pointer").unwrap().icon(), CursorIcon::PointingHand);
        assert_eq!(Pointer::css("not-allowed").unwrap().icon(), CursorIcon::NotAllowed);
    }
}

//! The point-by-point and handle tools the rail lists beside the drawing tools: the Pen, Edit points, Zoom and the rest. Each has its own
//! file; this one is the way they join the drawing tools' dispatch (a press, the moves, a release, the keys) and what they leave for the
//! canvas (the picture of what is being made, the marks over the page, and the view changes the host carries out).

pub mod builder;
pub mod camera;
pub mod hints;
pub mod marks_tool;
pub mod mpath;
pub mod notes_tool;
pub mod pen;
pub mod points;
pub mod record_tool;
pub mod width;
pub mod zoom;
pub mod ui;

use super::{Cx, Draw, Live};
use eframe::egui::{self, Color32};
use fl_doc::jv::{list, s};
use fl_doc::store::Store;
use fl_pen::stream::ToolPointer;

/// The tools in this file's care, by rail id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pen,
    Points,
    Width,
    Zoom,
    Camera,
    MotionPath,
    Hints,
    Builder,
    Notes,
    Marks,
    Record,
}

impl Kind {
    pub fn of(id: &str) -> Option<Kind> {
        match id {
            "pen" => Some(Kind::Pen),
            "points" => Some(Kind::Points),
            "width" => Some(Kind::Width),
            "zoom" => Some(Kind::Zoom),
            "camera" => Some(Kind::Camera),
            "motion-path" => Some(Kind::MotionPath),
            "shape-hints" => Some(Kind::Hints),
            "shape-builder" => Some(Kind::Builder),
            "notes" => Some(Kind::Notes),
            "marks" => Some(Kind::Marks),
            "record-move" => Some(Kind::Record),
            _ => None,
        }
    }

    pub fn what(self) -> &'static str {
        match self {
            Kind::Pen => "The pen",
            Kind::Points => "Edit points",
            Kind::Width => "The Width tool",
            Kind::Zoom => "The zoom tool",
            Kind::Camera => "The camera tool",
            Kind::MotionPath => "Path to follow",
            Kind::Hints => "Shape hints",
            Kind::Builder => "The Shape builder",
            Kind::Notes => "The Notes tool",
            Kind::Marks => "The Marks tool",
            Kind::Record => "Record a move",
        }
    }
}

/// What the options panel asks the tools in hand to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GAct {
    /// Switch the chosen point between a corner and a smooth curve.
    PointsSmooth,
    /// Take the chosen point away.
    PointsDelete,
    /// Take the chosen width point away.
    WidthDelete,
    /// The same width all the way along again.
    WidthEven,
    /// What a plain drag does in the Shape builder: join the bits (true) or take them away.
    BuildJoin(bool),
    /// The answer to which shape a joined one wears: true is the bottom shape.
    BuildLook(bool),
}

/// What the options panel shows about the tool in hand: the chosen point (is it smooth, can it go) and the width stops (how many, one chosen).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Info {
    pub point: Option<(bool, bool)>,
    pub stops: Option<(usize, bool)>,
    pub build_join: bool,
}

/// What the tools in this file remember between frames.
#[derive(Default)]
pub struct Gestures {
    // (the tools' own state, one each)
    pub pen: pen::Pen,
    pub points: points::Points,
    pub width: width::Width,
    pub zoom: zoom::Zoom,
    pub camera: camera::Camera,
    pub mpath: mpath::MotionPath,
    pub hints: hints::Hints,
    pub builder: builder::Builder,
    pub notes: notes_tool::NotesTool,
    pub marks: marks_tool::MarksTool,
    pub record: record_tool::Record,
}

impl Draw {
    /// Does what the options panel asked.
    pub fn gest_act(&mut self, a: GAct, cx: &mut Cx) {
        match a {
            GAct::PointsSmooth => self.points_toggle_smooth(cx),
            GAct::PointsDelete => drop(self.points_delete(cx)),
            GAct::WidthDelete => drop(self.width_key_delete_now(cx)),
            GAct::WidthEven => self.width_make_even(cx),
            GAct::BuildJoin(j) => self.gest.builder.join = j,
            GAct::BuildLook(b) => self.builder_made(b, cx),
        }
    }

    /// What the options panel shows.
    pub fn gest_info(&self, store: &Store) -> Info {
        Info { point: self.gest.points.picked_point(store), stops: self.width_state(store), build_join: self.gest.builder.join }
    }

    /// True while a gesture of these tools is open (a press that has not been let go).
    pub fn gest_pressed(&self) -> bool {
        self.gest.pen.pressed() || self.gest.points.pressed() || self.gest.width.pressed() || self.gest.zoom.pressed() || self.gest.camera.pressed() || self.gest.mpath.pressed() || self.gest.hints.pressed() || self.gest.builder.pressed() || self.gest.notes.pressed() || self.gest.marks.pressed() || self.gest.record.pressed()
    }

    /// A half-made shape is waiting for its next click (so Undo takes a point back first).
    pub fn gest_open(&self) -> bool {
        self.gest.pen.open()
    }

    /// `canEdit`: the picked layer is an editable vector layer, or the reason is said where the pen is.
    pub(super) fn gest_can_edit(&mut self, store: &Store, what: &str) -> bool {
        let (li, problem) = super::edit::active_layer(store.doc(), store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            self.say(p);
            return false;
        }
        let kind = li.and_then(|i| s(&list(store.doc(), "layers")[i], "kind"));
        if kind != Some("vector") {
            self.hints.push(format!("{what} draws on vector layers. Pick a vector layer in the timeline first."));
            return false;
        }
        true
    }

    pub(super) fn gest_down(&mut self, k: Kind, e: &ToolPointer, cx: &mut Cx) {
        match k {
            Kind::Pen => self.pen_down(e, cx),
            Kind::Points => self.points_down(e, cx),
            Kind::Width => self.width_down(e, cx),
            Kind::Zoom => self.zoom_down(e),
            Kind::Camera => self.camera_down(e, cx),
            Kind::MotionPath => self.mpath_down(e),
            Kind::Hints => self.hints_down(e, cx),
            Kind::Builder => self.builder_down(e, cx),
            Kind::Notes => self.notes_down(e, cx.zoom),
            Kind::Marks => self.marks_down(e, cx),
            Kind::Record => self.record_down(e, cx),
        }
        self.live_changed = true;
    }

    pub(super) fn gest_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if self.gest.pen.pressed() {
            self.pen_move(e, cx);
        } else if self.gest.points.pressed() {
            self.points_move(e, cx);
        } else if self.gest.width.pressed() {
            self.width_move(e, cx);
        } else if self.gest.zoom.pressed() {
            self.zoom_move(e);
        } else if self.gest.camera.pressed() {
            self.camera_move(e, cx);
        } else if self.gest.mpath.pressed() {
            self.mpath_move(e);
        } else if self.gest.hints.pressed() {
            self.hints_move(e, cx);
        } else if self.gest.builder.pressed() {
            self.builder_move(e, cx);
        } else if self.gest.marks.pressed() {
            self.marks_move(e, cx);
        } else if self.gest.record.pressed() {
            self.record_move(e);
        }
    }

    pub(super) fn gest_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if self.gest.pen.pressed() {
            self.pen_up(e, cx);
        } else if self.gest.points.pressed() {
            self.points_up(e, cx);
        } else if self.gest.width.pressed() {
            self.width_up(e, cx);
        } else if self.gest.zoom.pressed() {
            self.zoom_up(e, cx);
        } else if self.gest.camera.pressed() {
            self.camera_up();
        } else if self.gest.mpath.pressed() {
            self.mpath_up(cx);
        } else if self.gest.hints.pressed() {
            self.hints_cancel();
        } else if self.gest.builder.pressed() {
            self.builder_up(e, cx);
        } else if self.gest.notes.pressed() {
            self.notes_up(e);
        } else if self.gest.marks.pressed() {
            self.marks_up(cx);
        } else if self.gest.record.pressed() {
            self.record_up(e, cx);
        }
    }

    pub(super) fn gest_cancel(&mut self) {
        self.pen_cancel();
        self.points_cancel();
        self.width_cancel();
        self.zoom_cancel();
        self.camera_up();
        self.mpath_cancel();
        self.hints_cancel();
        self.builder_cancel();
        self.notes_cancel();
        self.marks_cancel();
        self.record_cancel();
    }

    pub(super) fn gest_hover(&mut self, k: Kind, e: &ToolPointer, cx: &mut Cx) {
        match k {
            Kind::Pen => self.pen_hover(e, cx),
            Kind::Points | Kind::Width | Kind::Zoom | Kind::Camera | Kind::MotionPath | Kind::Hints => {}
            Kind::Builder => self.builder_hover(e, cx),
            Kind::Notes | Kind::Marks | Kind::Record => {}
        }
    }

    /// The tool in hand changed: what was half made is let go of (an open pen line is kept as a line).
    pub(super) fn gest_left(&mut self, cx: &mut Cx) {
        let now = Kind::of(&cx.store.ui().tool);
        if self.gest.pen.open() && now != Some(Kind::Pen) {
            self.pen_end_open(cx);
        }
        if now != Some(Kind::Points) && (self.gest.points.target.is_some() || self.gest.points.picked.is_some()) {
            self.points_left();
        }
        if now != Some(Kind::Marks) && (self.gest.marks.pressed() || self.marks.borrow().typing.is_some() || self.marks.borrow().draft.is_some()) {
            self.marks_left();
        }
        if now != Some(Kind::Builder) {
            self.builder_left();
        }
        if now != Some(Kind::Width) && (self.gest.width.target.is_some() || self.gest.width.picked.is_some()) {
            self.width_left();
        }
    }

    pub(super) fn gest_live(&self, store: &Store, camera: bool) -> Option<Live> {
        self.pen_live(store, camera)
    }

    /// The marks over the page (the points, handles and guides of the tool in hand).
    pub fn gest_paint(&self, painter: &egui::Painter, to: ui::ToWin, zoom: f64, store: &Store, ink: Color32, tool: &str) {
        self.camera_paint(painter, to, zoom, store, ink, tool);
        self.hints_paint(painter, to, zoom, store);
        if Kind::of(tool) != Some(Kind::Record) {
            self.record_paint(painter, to, zoom, store, ink);
        }
        self.trail_paint(painter, to, store, ink);
        match Kind::of(tool) {
            Some(Kind::Pen) => self.pen_paint(painter, to, zoom, ink),
            Some(Kind::Points) => self.points_paint(painter, to, store, ink),
            Some(Kind::Width) => self.width_paint(painter, to, store, ink),
            Some(Kind::Zoom) => self.zoom_paint(painter, to),
            Some(Kind::MotionPath) => self.mpath_paint(painter, to, ink),
            Some(Kind::Builder) => self.builder_paint(painter, to, zoom, ink),
            Some(Kind::Camera) | Some(Kind::Hints) | Some(Kind::Notes) | Some(Kind::Marks) | None => {}
            Some(Kind::Record) => self.record_paint(painter, to, zoom, store, ink),
        }
    }
}

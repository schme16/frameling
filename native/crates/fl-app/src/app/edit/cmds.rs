//! What the Edit menu's placing commands ask the drawing tools to do on their next frame (`ToolCmd::Edit`). The shell's table and the
//! Properties panels only put one of these in the queue; `draw/edit_cmds.rs` lands it as one undo step, the way a drag lands.

use fl_doc::edit_ops::{AlignKind, AlignTo, Axis};

/// A number typed in a Position and size box, or a button in one of the pickers.
#[derive(Clone, Debug, PartialEq)]
pub enum NumChange {
    /// The left and top of the selection's box, in page pixels.
    Move { x: Option<f64>, y: Option<f64> },
    /// The size from the box's top left corner.
    Size { w: Option<f64>, h: Option<f64>, keep: bool },
    /// Turn by this many degrees about the middle.
    Turn(f64),
    /// Slant by this many degrees about the middle.
    Slant(f64),
}

impl NumChange {
    /// The undo step's name and the key that joins a run of them (the arrows held down) into one step.
    pub fn label_key(&self) -> (&'static str, &'static str) {
        match self {
            NumChange::Move { x: Some(_), .. } => ("Move", "x"),
            NumChange::Move { .. } => ("Move", "y"),
            NumChange::Size { w: Some(_), .. } => ("Resize", "w"),
            NumChange::Size { .. } => ("Resize", "h"),
            NumChange::Turn(_) => ("Turn", "turn"),
            NumChange::Slant(_) => ("Slant", "slant"),
        }
    }
}

/// A lone symbol keeps its scale and angle, so its boxes change those fields (`SymbolNumbers`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstanceField {
    X,
    Y,
    ScaleX,
    ScaleY,
    Rotation,
    Skew,
}

impl InstanceField {
    pub fn key(self) -> &'static str {
        match self {
            InstanceField::X => "x",
            InstanceField::Y => "y",
            InstanceField::ScaleX => "scaleX",
            InstanceField::ScaleY => "scaleY",
            InstanceField::Rotation => "rotation",
            InstanceField::Skew => "skew",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            InstanceField::X | InstanceField::Y => "Move",
            InstanceField::ScaleX | InstanceField::ScaleY => "Resize",
            InstanceField::Rotation => "Turn",
            InstanceField::Skew => "Slant",
        }
    }
}

/// How the grow, shrink and feather commands change what is picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeWay {
    Grow,
    Shrink,
    Feather,
}

/// A change to a repeat that is already on the picked shapes (the Repeat panel's boxes and buttons).
#[derive(Clone, Debug, PartialEq)]
pub enum RepeatEdit {
    /// A whole number or a distance: `cols`, `rows`, `count`, `dx`, `dy`, `cx`, `cy`, `x` or `y`.
    Num { key: &'static str, value: f64 },
    /// Degrees a ring goes through (360 is all the way round).
    Sweep(f64),
    /// Whether a ring's copies turn with it.
    Turn(bool),
    /// Which way a mirror's line runs.
    Angle(f64),
    /// A mirror through a line or through a point.
    Point(bool),
    /// A ring's centre, or a mirror's point, at a place on the page.
    Centre { x: f64, y: f64 },
    /// The grid's steps set to the shape's own size, so the copies touch.
    EdgeToEdge,
    /// Change what it repeats as, with sensible numbers to start from.
    SwitchTo(String),
    /// A handle of it taken to a place on the page (the Repeat tool): the grid's step, a ring's centre, a mirror line's point or turning end.
    /// `from` is the middle of what is repeated, `steps` turns a line in 15 degree steps, `gesture` joins one drag into one undo step.
    Drag { id: fl_geom::repeat::HandleId, to: (f64, f64), from: (f64, f64), steps: bool, gesture: u64 },
}

impl RepeatEdit {
    /// The step's name and the key that joins a run (a number being typed, a slider being dragged) into one step.
    pub fn label_key(&self) -> (&'static str, Option<String>) {
        match self {
            RepeatEdit::Num { key, .. } => (
                match *key {
                    "cols" => "Repeat: across",
                    "rows" => "Repeat: down",
                    "count" => "Repeat: how many",
                    "dx" => "Repeat: step across",
                    "dy" => "Repeat: step down",
                    "cx" | "cy" => "Repeat: centre",
                    _ => "Repeat: mirror",
                },
                Some(format!("repeat-{key}")),
            ),
            RepeatEdit::Sweep(_) => ("Repeat: how far round", Some("repeat-sweep".into())),
            RepeatEdit::Turn(_) => ("Repeat: turn with the ring", Some("repeat-turn".into())),
            RepeatEdit::Angle(_) => ("Repeat: mirror angle", Some("repeat-mirror-angle".into())),
            RepeatEdit::Point(_) => ("Repeat: line or point", Some("repeat-mirror".into())),
            RepeatEdit::Centre { .. } => ("Repeat: centre", None),
            RepeatEdit::EdgeToEdge => ("Repeat: edge to edge", None),
            RepeatEdit::SwitchTo(_) => ("Repeat: change how", None),
            RepeatEdit::Drag { gesture, .. } => ("Move the repeat", Some(format!("repeat-drag-{gesture}"))),
        }
    }
}

/// One thing for the drawing tools to do.
#[derive(Clone, Debug, PartialEq)]
pub enum EditCmd {
    Align { kind: AlignKind, wanted: AlignTo },
    Spread { axis: Axis, gap: Option<f64> },
    Number(NumChange),
    Instance { field: InstanceField, value: f64 },
    /// A new copy of a symbol on the picked layer (the Library's Place button, or a symbol dropped on the canvas): at this spot, or at the
    /// symbol's own registration point (`placeInstance`).
    PlaceSymbol { id: String, at: Option<(f64, f64)> },
    /// "Reset size and turn" on a lone symbol: back to full size and straight, staying where it is (`resetTransform`).
    ResetInstance,
    RepeatGrid,
    /// A ring, with whether the copies turn with it (`repeat.ringTurn`: upright is the other answer).
    RepeatRing { upright: Option<bool> },
    RepeatMirror,
    RepeatChange(RepeatEdit),
    RepeatOff,
    RepeatExpand,
    Edge { way: EdgeWay, px: f64 },
    /// Offset path from the card: a copy `d` px out (above 0) or in (below 0), kept or replacing by the remembered answer.
    Offset { d: f64, corners: super::offset_path::Corners, replace: Option<bool> },
    /// "Turn into an editable line" from the card: these brush lines as shapes with a few smooth points, and how many points that came to.
    StrokeLine { smooth: f64, ids: Vec<String>, after: usize },
    /// Hold to tidy, afterwards: the line with this id becomes the clean shape (once someone says yes).
    TidyStroke { id: String, shape: fl_geom::quickshape::QuickShape },
    /// "Tidy into a shape": every picked brush line that clearly is one.
    TidySelected,
    /// Keep the pixel selection under this name (empty = a name of its own).
    SavePixels(String),
    /// Make a brush from the selected pixels (the pixel half of `makeBrushFromSelection`).
    BrushFromSelection,
    /// The answer to "own colours or mine": make the brush that way.
    BrushStampKeep(bool),
    /// Bring a saved pixel selection back.
    LoadPixels { id: String, how: super::saved::How },
    /// Group, Ungroup and Break apart (`arrange.group` and the others). `keep` is the answer to whether pieces keep their effects.
    Group,
    Ungroup,
    BreakApart { keep: Option<bool> },
    /// Join, Cut out, Keep the overlap or Punch a hole (`shapes.<op>`); `look` is the answer to whose colours it wears (true: the top shape's).
    Combine { op: String, look: Option<bool> },
    /// Takes the last step back (what the "Change" button on a remembered answer does).
    Undo,
}

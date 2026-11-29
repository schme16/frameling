//! Clips, symbols, tweens, the clip flow and bone rigs.

use super::*;
use serde::{Deserialize, Serialize};

crate::str_enum! {
    /// Which way a clip plays.
    pub enum ClipDirection { Forward = "forward", Reverse = "reverse", Pingpong = "pingpong", PingpongReverse = "pingpong-reverse" }
}

/// A named frame range.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// First frame, inclusive.
    pub start: f64,
    /// Last frame, inclusive.
    pub end: f64,
    /// Repeats forever. Required in the TS type, but a version 1 file can lack it (read as false), so it is optional here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#loop: Option<bool>,
    /// Which way it plays (missing = forward).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<ClipDirection>,
    /// How many times it plays when `loop` is false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A symbol: a reusable drawing with its own timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolDef {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// Its layers.
    pub layers: Vec<Layer>,
    /// Length of its own timeline, in frames.
    pub length: f64,
    /// The registration point in symbol space.
    pub origin: Vec2,
    /// Names for its frames.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_labels: Option<Vec<String>>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// The named easing presets.
    pub enum EasePreset {
        Linear = "linear", EaseIn = "easeIn", EaseOut = "easeOut", EaseInOut = "easeInOut", BackIn = "backIn", BackOut = "backOut",
        ElasticOut = "elasticOut", BounceOut = "bounceOut"
    }
}

/// An easing: a named preset or a custom cubic bezier `[x1, y1, x2, y2]`.
///
/// Untagged: a string is a preset (any word is kept), an array of four numbers is a bezier, anything else is kept as it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Easing {
    /// A named preset.
    Preset(EasePreset),
    /// A custom cubic bezier.
    Bezier([f64; 4]),
    /// Anything else, kept as written.
    Other(serde_json::Value),
}

crate::str_enum! {
    /// What a tween does.
    pub enum TweenKind { Classic = "classic", Shape = "shape" }
}

/// A shape hint: the point near `from` on the start key's drawing travels to the point near `to` on the end key's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShapeHint {
    /// Its id.
    pub id: Id,
    /// A point on the start drawing.
    pub from: Vec2,
    /// A point on the end drawing.
    pub to: Vec2,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A line a tween follows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionPath {
    /// Its points, packed or as objects.
    pub points: PathPoints,
    /// Turn to face along the line.
    pub orient: bool,
    #[serde(flatten)]
    pub rest: Rest,
}

/// In-betweens on a key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tween {
    /// Classic or shape (missing = classic).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<TweenKind>,
    /// Its easing.
    pub ease: Easing,
    /// Which part of the easing curve this span plays, `[from, to]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slice: Option<[f64; 2]>,
    /// Extra whole turns on the way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spin: Option<f64>,
    /// A fraction of a turn that keeps a cut motion path facing the way it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing: Option<f64>,
    /// Follow this line on the way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<MotionPath>,
    /// Shape tweens only: paired markers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hints: Option<Vec<ShapeHint>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One level of editing in place (in memory only, never in a file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditFrame {
    /// The symbol being edited.
    pub symbol_id: Id,
    /// The instance that was double-clicked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<Id>,
    /// What `layers` held before entering.
    pub layers: Vec<Layer>,
    /// What `length` held before entering.
    pub length: f64,
    /// The playhead outside.
    pub frame: f64,
    /// The active layer outside, or null.
    pub active_layer_id: Option<Id>,
    /// Instance space to outer space, as `[a, b, c, d, e, f]`.
    pub matrix: [f64; 6],
    #[serde(flatten)]
    pub rest: Rest,
}

// ---------------------------------------------------------------- clip flow

/// Which clip plays first and what follows what.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipFlow {
    /// The clip that plays first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Id>,
    /// The arrows between clips.
    pub transitions: Vec<ClipTransition>,
    /// Where each clip's box sits in the flow panel, by clip id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions: Option<Record<Vec2>>,
    /// Named values the game sets while it plays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs: Option<Vec<FlowInput>>,
    /// Which arrow goes first when an "Any clip" arrow and the clip's own are both ready.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub any_first: Option<bool>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// What kind of value a flow input is.
    pub enum FlowInputKind { Toggle = "toggle", Number = "number" }
}
crate::str_enum! {
    /// How a check compares.
    pub enum FlowOp { Gt = ">", Ge = ">=", Lt = "<", Le = "<=", Eq = "==", Ne = "!=" }
}
crate::str_enum! {
    /// When an arrow is taken.
    pub enum FlowWhen { End = "end", Trigger = "trigger", Now = "now" }
}

/// A named value the flow can check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowInput {
    /// Its name.
    pub name: String,
    /// On/off or a number.
    pub kind: FlowInputKind,
    /// What it starts as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<BoolOrNum>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One check on an arrow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowCondition {
    /// The input checked.
    pub input: String,
    /// How it compares.
    pub op: FlowOp,
    /// What it is compared with.
    pub value: BoolOrNum,
    #[serde(flatten)]
    pub rest: Rest,
}

/// Go from one clip to another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipTransition {
    /// Its id.
    pub id: Id,
    /// The clip it leaves, or `FLOW_ANY`.
    pub from: Id,
    /// The clip it goes to.
    pub to: Id,
    /// When it is taken.
    pub when: FlowWhen,
    /// The trigger's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    /// Checks that must all hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conditions: Option<Vec<FlowCondition>>,
    /// Seconds to fade into the next clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

// ---------------------------------------------------------------- bones and rigs

/// A skeleton.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rig {
    /// Bones, parents before children.
    pub bones: Vec<Bone>,
    /// The pose library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poses: Option<Vec<SavedPose>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One bone, in its rest position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bone {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// The bone it hangs from: absent and null both mean a root, and are kept apart.
    #[serde(default, deserialize_with = "double_option", skip_serializing_if = "Option::is_none")]
    pub parent: Option<Option<Id>>,
    /// Where the bone starts, across.
    pub x: f64,
    /// Where the bone starts, down.
    pub y: f64,
    /// Degrees, 0 pointing right.
    pub angle: f64,
    /// Its length.
    pub length: f64,
    /// Pinned: its tip stays where it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<bool>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// How one bone differs from rest at a key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BonePose {
    /// Turned by this many degrees.
    pub r: f64,
    /// Its joint moved across.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    /// Its joint moved down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// Squash and stretch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s: Option<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// How each bone is turned and moved, by bone id.
pub type Pose = Record<BonePose>;

/// A named pose in the library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedPose {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// The pose.
    pub pose: Pose,
    #[serde(flatten)]
    pub rest: Rest,
}

//! Shapes: strokes, fills, paths, instances, text and particles, with brushes, gradients, trims and repeats.

use super::*;
use serde::{Deserialize, Serialize};

/// A shape, tagged by `type`. An unknown type is an error here: inside a vector drawing such a shape goes to
/// `VectorDrawing::kept` before this is tried.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Shape {
    /// A brush or pencil stroke.
    #[serde(rename = "stroke")]
    Stroke(StrokeShape),
    /// A filled area.
    #[serde(rename = "fill")]
    Fill(FillShape),
    /// A geometric shape.
    #[serde(rename = "path")]
    Path(PathShape),
    /// A placed copy of a symbol.
    #[serde(rename = "instance")]
    Instance(InstanceShape),
    /// Text.
    #[serde(rename = "text")]
    Text(TextShape),
    /// A particle emitter.
    #[serde(rename = "particles")]
    Particles(ParticlesShape),
}

// ---------------------------------------------------------------- repeats

/// More of a shape, tagged by `kind`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Repeat {
    /// Rows and columns.
    #[serde(rename = "grid")]
    Grid(GridRepeat),
    /// A ring or a fan.
    #[serde(rename = "ring")]
    Ring(RingRepeat),
    /// A mirror image.
    #[serde(rename = "mirror")]
    Mirror(MirrorRepeat),
}

/// Rows and columns of copies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GridRepeat {
    /// Copies across.
    pub cols: f64,
    /// Copies down.
    pub rows: f64,
    /// Step between columns.
    pub dx: f64,
    /// Step between rows.
    pub dy: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// Copies round a centre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RingRepeat {
    /// How many in all.
    pub count: f64,
    /// Centre across.
    pub cx: f64,
    /// Centre down.
    pub cy: f64,
    /// Degrees the copies spread through (missing = 360).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep: Option<f64>,
    /// Each copy turns to follow the ring (missing = yes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<bool>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A mirror image across a line or a point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorRepeat {
    /// A point on the line, across.
    pub x: f64,
    /// A point on the line, down.
    pub y: f64,
    /// The line's angle in degrees (missing = 90).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    /// Reflect through the point itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<bool>,
    #[serde(flatten)]
    pub rest: Rest,
}

// ---------------------------------------------------------------- points

/// A point of a hand-drawn stroke: position and pen pressure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StrokePoint {
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
    /// Pen pressure, 0 to 1.
    pub p: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A point of a curve, optionally a cubic bezier from the previous point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathPoint {
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
    /// Control point of the curve arriving at this point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c1: Option<Vec2>,
    /// The second control point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c2: Option<Vec2>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A stroke's points: packed `x, y, p, ...` or a list of objects.
pub type StrokePoints = Points<StrokePoint>;
/// A curve's points: packed (tag, x, y, controls) or a list of objects.
pub type PathPoints = Points<PathPoint>;

/// One closed or open outline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubPath {
    /// Its points.
    pub points: PathPoints,
    /// Whether the outline is closed.
    pub closed: bool,
    #[serde(flatten)]
    pub rest: Rest,
}

// ---------------------------------------------------------------- brushes

crate::str_enum! {
    /// The kinds of tip a brush can have besides plain.
    pub enum TipKind { Chalk = "chalk", Charcoal = "charcoal", Watercolour = "watercolour", Stamp = "stamp", Nib = "nib", Along = "along", Edged = "edged", Bristle = "bristle" }
}
crate::str_enum! {
    /// The built-in stamps, and `custom`.
    pub enum StampShape { Dot = "dot", Leaf = "leaf", Star = "star", Diamond = "diamond", Dash = "dash", Heart = "heart", Paw = "paw", Custom = "custom" }
}
crate::str_enum! {
    /// How stamps turn.
    pub enum StampAngle { Follow = "follow", Upright = "upright", Random = "random" }
}
crate::str_enum! {
    /// A paper a brush keeps for itself.
    pub enum PaperKind { Smooth = "smooth", Fine = "fine", Medium = "medium", Laid = "laid", Rough = "rough" }
}
crate::str_enum! {
    /// A dry medium.
    pub enum DryMedium {
        VineCharcoal = "vine-charcoal", CompressedCharcoal = "compressed-charcoal", Chalk = "chalk", SoftPastel = "soft-pastel",
        OilPastel = "oil-pastel", Crayon = "crayon", SketchPencil = "sketch-pencil", SoftPencil = "soft-pencil", ColourPencil = "colour-pencil"
    }
}
crate::str_enum! {
    /// How an along-the-stroke drawing fits the line.
    pub enum TipFit { Stretch = "stretch", Repeat = "repeat" }
}

/// The extra drawings of an edged brush.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TipPieces {
    /// The start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Vec<Vec<f64>>>,
    /// The end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Vec<Vec<f64>>>,
    /// The inner corner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<Vec<Vec<f64>>>,
    /// The outer corner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer: Option<Vec<Vec<f64>>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A brush tip: what the line is made of instead of a smooth solid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrushTip {
    /// The kind of tip.
    pub kind: TipKind,
    /// How much grain or how strong the edge, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<f64>,
    /// How coarse the grain is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grain: Option<f64>,
    /// On a dry medium: the brush size `grain` is as written at, so the grain follows the brush's size. Missing: the grain is the same at every size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grain_at: Option<f64>,
    /// A paper this brush keeps for itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper: Option<PaperKind>,
    /// The dry medium whose paper tooth the line catches on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dry: Option<DryMedium>,
    /// How much the stick's bumps streak the line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streak: Option<f64>,
    /// Stamp: which shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<StampShape>,
    /// Stamp: how far apart the stamps are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
    /// Stamp: how much the size varies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jitter: Option<f64>,
    /// Stamp or nib: how it turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<StampAngle>,
    /// Stamp: how far stamps wander off the line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scatter: Option<f64>,
    /// A custom stamp: closed outlines as flat lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<Vec<Vec<f64>>>,
    /// Keeps the random parts the same every time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<f64>,
    /// Stamp: how far each stamp may spin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<f64>,
    /// Stamp: keep every stamp the same size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_size: Option<bool>,
    /// Stamp: how much the gap varies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_vary: Option<f64>,
    /// Nib: how thin it is next to its length.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roundness: Option<f64>,
    /// Nib: its angle in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nib_angle: Option<f64>,
    /// Nib: a flat (rectangle) end instead of an oval one. Square when `roundness` is 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat: Option<bool>,
    /// Along the stroke: stretch or repeat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<TipFit>,
    /// Edged: the drawings for the ends and corners.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pieces: Option<TipPieces>,
    /// Bristle: how many bristles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<f64>,
    /// Bristle: how stiff they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stiffness: Option<f64>,
    /// Bristle: how fat each bristle is next to its gap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<f64>,
    /// Bristle: how much lighter and darker the bristles run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<f64>,
    /// How matte the paint is, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matte: Option<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// How a stroke is shaped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrushSettings {
    /// Diameter at full pressure, in document pixels.
    pub size: f64,
    /// How much pressure thins the line, -1 to 1.
    pub thinning: f64,
    /// Softens the outline's edges, 0 to 1.
    pub smoothing: f64,
    /// Evens out the hand's wobble, 0 to 1.
    pub streamline: f64,
    /// Taper length at the start.
    pub taper_start: f64,
    /// Taper length at the end.
    pub taper_end: f64,
    /// Round or flat start.
    pub cap_start: bool,
    /// Round or flat end.
    pub cap_end: bool,
    /// What the line is made of instead of a smooth solid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip: Option<BrushTip>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// How several outlines are trimmed.
    pub enum TrimOrder { Together = "together", InOrder = "inOrder" }
}

/// Which part of an outline shows, for a line that draws itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trim {
    /// Where the visible part starts, a percent.
    pub start: f64,
    /// Where it ends, a percent.
    pub end: f64,
    /// How far the window slides.
    pub offset: f64,
    /// Several lines: together or in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<TrimOrder>,
    #[serde(flatten)]
    pub rest: Rest,
}

// ---------------------------------------------------------------- stroke, fill, path

/// A brush or pencil stroke, kept as its input points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StrokeShape {
    /// Its id.
    pub id: Id,
    /// The id of the shape this one was copied from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Id>,
    /// Shapes sharing a group id select and move together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Id>,
    /// Data kept for features and plugins, by feature id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<Ext>,
    /// More of this shape, made as it is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// Effects on this shape alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<Vec<LayerEffect>>,
    /// The line's points, packed or as objects.
    pub points: StrokePoints,
    /// How it is shaped.
    pub brush: BrushSettings,
    /// The widths came from a real pen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub real_pressure: Option<bool>,
    /// Its colour.
    pub color: Color,
    /// 0 to 1.
    pub opacity: f64,
    /// Shows only part of the line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim: Option<Trim>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// The ways a gradient can run.
    pub enum GradientKind { Linear = "linear", Radial = "radial", Angular = "angular", Diamond = "diamond" }
}

/// One colour along a gradient.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GradientStop {
    /// From 0 (start) to 1 (end).
    pub at: f64,
    /// Its colour.
    pub color: Color,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A colour blend, in document pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gradient {
    /// How it runs.
    pub kind: GradientKind,
    /// The colours along it.
    pub stops: Vec<GradientStop>,
    /// Where it starts.
    pub from: Vec2,
    /// Where it ends.
    pub to: Vec2,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A filled area, as made by the paint bucket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FillShape {
    /// Its id.
    pub id: Id,
    /// The id of the shape this one was copied from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Id>,
    /// Shapes sharing a group id select and move together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Id>,
    /// Data kept for features and plugins, by feature id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<Ext>,
    /// More of this shape, made as it is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// Effects on this shape alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<Vec<LayerEffect>>,
    /// Its outlines, filled even-odd.
    pub paths: Vec<SubPath>,
    /// Its colour.
    pub color: Color,
    /// 0 to 1.
    pub opacity: f64,
    /// Paints with this instead of `color` when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Gradient>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// The head on the end of an open line.
    pub enum ArrowHead { Triangle = "triangle", Open = "open", Dot = "dot", Bar = "bar" }
}
crate::str_enum! {
    /// How the corners of a line are joined.
    pub enum LineJoin { Round = "round", Miter = "miter", Bevel = "bevel" }
}
crate::str_enum! {
    /// How the ends of a line are capped.
    pub enum LineCap { Round = "round", Butt = "butt", Square = "square" }
}

/// How wide a line is at one place along it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidthStop {
    /// From 0 (start) to 1 (end).
    pub at: f64,
    /// Times the line's width.
    pub w: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A shape's outline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathStroke {
    /// Its colour.
    pub color: Color,
    /// Its width.
    pub width: f64,
    /// How corners are joined.
    pub join: LineJoin,
    /// How ends are capped.
    pub cap: LineCap,
    /// Dashes and gaps, in line widths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash: Option<Vec<f64>>,
    /// Where in the pattern the line starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash_offset: Option<f64>,
    /// A head on the start of every open line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow_start: Option<ArrowHead>,
    /// A head on the end of every open line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow_end: Option<ArrowHead>,
    /// How long the heads are, in line widths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow_size: Option<f64>,
    /// Width along the line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widths: Option<Vec<WidthStop>>,
    /// Shows only part of the outline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim: Option<Trim>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A geometric shape (rectangle, ellipse, line, polygon, pen path), with an optional fill and stroke.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathShape {
    /// Its id.
    pub id: Id,
    /// The id of the shape this one was copied from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Id>,
    /// Shapes sharing a group id select and move together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Id>,
    /// Data kept for features and plugins, by feature id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<Ext>,
    /// More of this shape, made as it is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// Effects on this shape alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<Vec<LayerEffect>>,
    /// Its outlines.
    pub paths: Vec<SubPath>,
    /// The fill colour, or null.
    pub fill: Option<Color>,
    /// The outline, or null.
    pub stroke: Option<PathStroke>,
    /// 0 to 1.
    pub opacity: f64,
    /// A gradient for the inside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_gradient: Option<Gradient>,
    /// A gradient for the outline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_gradient: Option<Gradient>,
    #[serde(flatten)]
    pub rest: Rest,
}

// ---------------------------------------------------------------- instances

/// Where an instance sits. Angles are degrees.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transform2D {
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
    /// Horizontal scale.
    pub scale_x: f64,
    /// Vertical scale.
    pub scale_y: f64,
    /// Rotation.
    pub rotation: f64,
    /// Horizontal skew.
    pub skew: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// How an instance plays its symbol's timeline.
    pub enum PlayMode { Loop = "loop", Once = "once", Single = "single" }
}

/// A colour wash over a whole instance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tint {
    /// The colour.
    pub color: Color,
    /// 0 to 1.
    pub amount: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A placed copy of a symbol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceShape {
    /// Its id.
    pub id: Id,
    /// The id of the shape this one was copied from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Id>,
    /// Shapes sharing a group id select and move together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Id>,
    /// Data kept for features and plugins, by feature id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<Ext>,
    /// More of this shape, made as it is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// Effects on this shape alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<Vec<LayerEffect>>,
    /// The symbol it shows.
    pub symbol_id: Id,
    /// Where it sits.
    pub transform: Transform2D,
    /// 0 to 1.
    pub opacity: f64,
    /// Colour wash over the whole instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<Tint>,
    /// How it plays its symbol.
    pub play: PlayMode,
    /// The symbol frame it starts on.
    pub first_frame: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

// ---------------------------------------------------------------- text

crate::str_enum! {
    /// How a text animator splits the text.
    pub enum TextUnit { Letter = "letter", Word = "word", Line = "line" }
}
crate::str_enum! {
    /// What a text animator does to each piece.
    pub enum TextAnimKind { Fade = "fade", Slide = "slide", Scale = "scale", Rotate = "rotate", Typewriter = "typewriter", Wave = "wave" }
}
crate::str_enum! {
    /// Whether an animator animates in or out.
    pub enum AnimDirection { In = "in", Out = "out" }
}
crate::str_enum! {
    /// Which piece goes first.
    pub enum AnimOrder { Forward = "forward", Backward = "backward", Middle = "middle", Random = "random" }
}

/// One text animator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextAnimator {
    /// Its id.
    pub id: Id,
    /// What it does.
    pub kind: TextAnimKind,
    /// How it splits the text.
    pub by: TextUnit,
    /// In or out (missing = in).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<AnimDirection>,
    /// Frames after the key begins.
    pub start: f64,
    /// Frames each piece takes.
    pub duration: f64,
    /// Frames between pieces.
    pub stagger: f64,
    /// Which piece goes first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<AnimOrder>,
    /// Distance, size or angle.
    pub amount: f64,
    /// Slide direction in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    /// Its easing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ease: Option<Easing>,
    /// Random seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<f64>,
    /// On or off (missing = on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// Which side of a curve the letters stand on.
    pub enum PathSide { Outside = "outside", Inside = "inside" }
}

/// Words running along a curve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextOnPath {
    /// The line or shape in this drawing the words follow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Id>,
    /// The curve, in the text's own space.
    pub curve: SubPath,
    /// Which side the letters stand on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<PathSide>,
    /// Turns the words the other way round.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip: Option<bool>,
    /// Where the words begin, as a fraction of the curve's length.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    /// Distance of the baseline from the curve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// How lines of text line up.
    pub enum TextAlign { Left = "left", Center = "center", Right = "right" }
}

/// Text as one shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextShape {
    /// Its id.
    pub id: Id,
    /// The id of the shape this one was copied from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Id>,
    /// Shapes sharing a group id select and move together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Id>,
    /// Data kept for features and plugins, by feature id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<Ext>,
    /// More of this shape, made as it is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// Effects on this shape alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<Vec<LayerEffect>>,
    /// The words.
    pub text: String,
    /// Font family name.
    pub font: String,
    /// Size.
    pub size: f64,
    /// 100 to 900.
    pub weight: f64,
    /// Italic or not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    /// Its colour.
    pub color: Color,
    /// How lines line up.
    pub align: TextAlign,
    /// Line spacing as a multiple of the size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    /// Extra space between letters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f64>,
    /// 0 to 1.
    pub opacity: f64,
    /// Where it sits.
    pub transform: Transform2D,
    /// Text animators.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animators: Option<Vec<TextAnimator>>,
    /// Runs the words along a curve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_path: Option<TextOnPath>,
    /// Stretches of the words with a font, size or weight of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<TextPart>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A stretch of a text's letters with a look of its own; what is missing is as the rest of the text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextPart {
    /// The first letter, counting from 0 (a line break counts as one).
    pub from: f64,
    /// One past the last letter.
    pub to: f64,
    /// Font family name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// 100 to 900.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    /// Italic or not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(flatten)]
    pub rest: Rest,
}

// ---------------------------------------------------------------- particles

crate::str_enum! {
    /// What each particle looks like.
    pub enum ParticleSprite { Dot = "dot", Soft = "soft", Square = "square", Star = "star", Spark = "spark", Streak = "streak", Confetti = "confetti", Flake = "flake", Symbol = "symbol" }
}
crate::str_enum! {
    /// Where particles start.
    pub enum Emitter { Point = "point", Line = "line", Area = "area" }
}
crate::str_enum! {
    /// How particle colour is chosen.
    pub enum ColorBy { Life = "life", Random = "random" }
}

/// A particle emitter. It has no `repeat`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParticlesShape {
    /// Its id.
    pub id: Id,
    /// The id of the shape this one was copied from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Id>,
    /// Shapes sharing a group id select and move together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Id>,
    /// Data kept for features and plugins, by feature id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<Ext>,
    /// Effects on this shape alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<Vec<LayerEffect>>,
    /// Where the emitter sits.
    pub transform: Transform2D,
    /// Where particles start.
    pub emitter: Emitter,
    /// Width of a line or box emitter.
    pub width: f64,
    /// Height of a box emitter.
    pub height: f64,
    /// Particles per second.
    pub rate: f64,
    /// Particles all at once at the start.
    pub burst: f64,
    /// Stop making new ones after this many seconds.
    pub emit_for: f64,
    /// Start as if it had already been running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prewarm: Option<bool>,
    /// The spray stretches and turns with the emitter (set the first time it is stretched or turned; missing = the flight stays in
    /// stage pixels, as files from before December 2026 have it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stretch_flight: Option<bool>,
    /// How long each lives.
    pub life: f64,
    /// 0 to 1: how much particles differ.
    pub variance: f64,
    /// Speed in pixels per second.
    pub speed: f64,
    /// Degrees: 0 = right, -90 = up.
    pub direction: f64,
    /// Degrees either side of `direction`.
    pub spread: f64,
    /// Pull down.
    pub gravity: f64,
    /// Push right.
    pub wind: f64,
    /// Slows particles down.
    pub drag: f64,
    /// A gentle wander, in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wobble: Option<f64>,
    /// Size at the start.
    pub size_start: f64,
    /// Size at the end.
    pub size_end: f64,
    /// Colour at the start.
    pub color_start: Color,
    /// Colour at the end.
    pub color_end: Color,
    /// How colour is chosen (missing = by life).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_by: Option<ColorBy>,
    /// Opacity at the start.
    pub opacity_start: f64,
    /// Opacity at the end.
    pub opacity_end: f64,
    /// Degrees per second.
    pub spin: f64,
    /// What each particle looks like.
    pub sprite: ParticleSprite,
    /// The symbol drawn when the sprite is `symbol`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol_id: Option<Id>,
    /// Random seed.
    pub seed: f64,
    /// At most this many alive at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// 0 to 1.
    pub opacity: f64,
    /// The preset it started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(flatten)]
    pub rest: Rest,
}

//! Layers, cels, slices, reference pictures, effects, folders and bone binding.

use super::*;
use serde::{Deserialize, Serialize};

crate::str_enum! {
    /// A colour label a layer can wear on the timeline (see `LAYER_LABELS`).
    pub enum LayerLabel { Red = "red", Orange = "orange", Yellow = "yellow", Green = "green", Teal = "teal", Blue = "blue", Purple = "purple", Pink = "pink" }
}

crate::str_enum! {
    /// How a layer mixes with what is under it.
    pub enum BlendMode {
        Normal = "normal", Multiply = "multiply", Screen = "screen", Overlay = "overlay", Darken = "darken", Lighten = "lighten",
        ColorDodge = "color-dodge", ColorBurn = "color-burn", HardLight = "hard-light", SoftLight = "soft-light",
        Difference = "difference", Exclusion = "exclusion", Hue = "hue", Saturation = "saturation", Color = "color", Luminosity = "luminosity",
        Add = "add", LinearDodge = "linear-dodge", Subtract = "subtract", Divide = "divide"
    }
}

crate::str_enum! {
    /// Whether a mask layer shows or hides what is under it.
    pub enum MaskMode { Show = "show", Hide = "hide" }
}

crate::str_enum! {
    /// How new shapes meet old ones on a vector layer.
    pub enum DrawMode { Object = "object", Merge = "merge" }
}

/// A layer, tagged by `kind`. An unknown kind is an error: the file reader refuses such a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Layer {
    /// Shapes.
    #[serde(rename = "vector")]
    Vector(VectorLayer),
    /// Pixels.
    #[serde(rename = "pixel")]
    Pixel(PixelLayer),
    /// A grid of tiles.
    #[serde(rename = "tilemap")]
    Tilemap(TilemapLayer),
    /// The camera.
    #[serde(rename = "camera")]
    Camera(CameraLayer),
}

/// What every layer has. Flattened into each kind, which holds the `rest` (so this has none).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseLayer {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// Shown or hidden.
    pub visible: bool,
    /// Locked or not.
    pub locked: bool,
    /// 0 to 1.
    pub opacity: f64,
    /// Data kept for features and plugins, by feature id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<Ext>,
    /// Show this layer's frames in the onion skin (missing = yes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onion: Option<bool>,
    /// A reference layer: shown while drawing, left out of every export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<bool>,
    /// A picture this reference layer shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<LayerPicture>,
    /// Attached to a bone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bind: Option<LayerBind>,
    /// How the layer mixes with what is under it (missing = normal).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<BlendMode>,
    /// Effects on the layer as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<Vec<LayerEffect>>,
    /// Clip to the layer below.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip_to_below: Option<bool>,
    /// A mask layer: its drawing shows or hides the layers under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<MaskMode>,
    /// The folder it sits in (a key of `doc.folders`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<Id>,
    /// How far it is from the camera, for parallax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    /// A colour label for the timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<LayerLabel>,
    /// The other half of a vector and pixel pair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair: Option<Id>,
    /// Cels on this layer, sorted by `start`.
    pub cels: Vec<Cel>,
}

/// A vector layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorLayer {
    #[serde(flatten)]
    pub base: BaseLayer,
    /// How new shapes meet old ones (missing = object).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_mode: Option<DrawMode>,
    /// Makes this a bones layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rig: Option<Rig>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A pixel layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PixelLayer {
    #[serde(flatten)]
    pub base: BaseLayer,
    /// Document pixels per art pixel.
    pub pixel_size: f64,
    /// Palette lock: painting snaps to the palette (missing = off).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette_lock: Option<bool>,
    /// Named rectangles cut out of the sprite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slices: Option<Vec<Slice>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A grid of tiles from the document's tileset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TilemapLayer {
    #[serde(flatten)]
    pub base: BaseLayer,
    /// Document pixels per tile pixel.
    pub pixel_size: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// The camera layer: draws nothing, frames every export and playback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraLayer {
    #[serde(flatten)]
    pub base: BaseLayer,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A named rectangle on a pixel layer, in the layer's art pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Slice {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
    /// The stretchy middle of a 9-patch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<Rect>,
    /// The pivot, a point on the pixel grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot: Option<Vec2>,
    /// The colour it is drawn in on the canvas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// For a slice that moves or changes between frames.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<SliceKey>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One frame's look of a slice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SliceKey {
    /// The timeline frame it starts on.
    pub frame: f64,
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
    /// The 9-patch middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<Rect>,
    /// The pivot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot: Option<Vec2>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One drawing held on a layer for `length` frames.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cel {
    /// Its id.
    pub id: Id,
    /// The frame it starts on.
    pub start: f64,
    /// How many frames it is held for.
    pub length: f64,
    /// The drawing it shows.
    pub drawing_id: Id,
    /// In-betweens from this key to the next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tween: Option<Tween>,
    /// Held automatically (missing = no).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_hold: Option<bool>,
    /// A name for this drawing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Where the drawing sits on this key, in document pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<Vec2>,
    /// How many frames its emitters had already run when it began (a key cut out of a hold carries on). Missing = 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_from: Option<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One picture of a picture layer: which picture shows from which frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PictureShot {
    /// An id in `Doc.pictures`.
    pub picture: Id,
    /// The first frame it shows on.
    pub start: f64,
    /// How many frames it shows for (missing = until the next shot).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// What a reference layer shows and where it sits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerPicture {
    /// The middle of the picture, across.
    pub x: f64,
    /// The middle of the picture, down.
    pub y: f64,
    /// Stage pixels per picture pixel.
    pub scale: f64,
    /// Turned this many degrees clockwise (missing = 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<f64>,
    /// Which picture is on which frame, in order of `start`.
    pub shots: Vec<PictureShot>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// The kinds of layer effect.
    pub enum EffectKind {
        Blur = "blur", Glow = "glow", Shadow = "shadow", Adjust = "adjust", Outline = "outline", Pixelate = "pixelate", Grain = "grain",
        Wave = "wave", Fringe = "fringe", Vignette = "vignette", Motionblur = "motionblur", Tooth = "tooth"
    }
}

/// One effect in a layer's stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerEffect {
    /// Its id.
    pub id: Id,
    /// What it does.
    pub kind: EffectKind,
    /// On or off (missing = on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// Every setting: numbers, and colours as hex.
    pub values: Record<NumOrStr>,
    /// Animation keys for the numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<EffectKey>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One keyed frame of an effect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectKey {
    /// The frame.
    pub frame: f64,
    /// The settings at that frame.
    pub values: Record<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A layer folder: its layers fade, blend and take effects together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerFolder {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// Shown or hidden.
    pub visible: bool,
    /// 0 to 1.
    pub opacity: f64,
    /// How it mixes with what is under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<BlendMode>,
    /// Effects on the folder as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<Vec<LayerEffect>>,
    /// The folder this one sits in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Id>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// How a layer follows a skeleton.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerBind {
    /// The bones layer.
    pub rig: Id,
    /// The bone.
    pub bone: Id,
    /// A mesh that bends by bone weights.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<SkinMesh>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A triangle mesh over a layer's art in rest position, with bone weights per point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkinMesh {
    /// Point positions, flat: x0, y0, x1, y1...
    pub points: Vec<f64>,
    /// Point indices, three per triangle.
    pub triangles: Vec<f64>,
    /// Bone ids the weights refer to by index.
    pub bones: Vec<Id>,
    /// Per point: flat pairs of bone index and weight.
    pub weights: Vec<Vec<f64>>,
    #[serde(flatten)]
    pub rest: Rest,
}

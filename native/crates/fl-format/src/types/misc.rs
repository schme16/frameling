//! Small shared pieces: points, notes and marks, guides, saved selections, markers, swatches, the palette, sound.

use super::*;
use serde::{Deserialize, Serialize};

/// A point or a size in document pixels (`{ x, y }`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Vec2 {
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A rectangle (`{ x, y, w, h }`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A note's answer to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteReply {
    /// Its id.
    pub id: Id,
    /// What it says.
    pub text: String,
    /// Who wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// When, as milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// Where a note or mark belongs: the page, one frame, or one layer.
    pub enum Pin { Page = "page", Frame = "frame", Layer = "layer" }
}

/// A note left on the canvas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasNote {
    /// Its id.
    pub id: Id,
    /// Where its marker sits, across.
    pub x: f64,
    /// Where its marker sits, down.
    pub y: f64,
    /// What it says.
    pub text: String,
    /// Where it belongs (missing = the page).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<Pin>,
    /// The frame a frame note belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<f64>,
    /// The layer a layer note belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<Id>,
    /// The artboard it was left on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<Id>,
    /// Who left it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// When, as milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    /// Ticked off as done (`done?: true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<bool>,
    /// Answers, oldest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replies: Option<Vec<NoteReply>>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// What a mark is.
    pub enum MarkKind { Arrow = "arrow", Circle = "circle", Scribble = "scribble", Text = "text" }
}

/// A mark drawn over the picture: an arrow, a circle, a scribble or a few words.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasMark {
    /// Its id.
    pub id: Id,
    /// What it is.
    pub kind: MarkKind,
    /// A flat list of stage pixels, x then y.
    pub pts: Vec<f64>,
    /// CSS hex colour (missing = the default red).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Line thickness in screen pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
    /// The words of a text mark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Where it belongs (missing = the page).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<Pin>,
    /// The frame a frame mark belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<f64>,
    /// The layer a layer mark belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<Id>,
    /// The artboard it was drawn on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<Id>,
    /// Who drew it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// When, as milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// Which way a guide runs.
    pub enum Axis { X = "x", Y = "y" }
}

/// A guide line across the stage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Guide {
    /// Its id.
    pub id: Id,
    /// `x` is an up-and-down line, `y` a sideways one.
    pub axis: Axis,
    /// Stage pixels from the left or top edge.
    pub at: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A selection saved under a name, tagged by `kind`. An unknown kind is an error here (the TS reader drops it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum SavedSelection {
    /// The mask over a pixel layer's art grid.
    #[serde(rename = "pixels")]
    Pixels(SavedPixelSelection),
    /// The ids of the picked shapes on a vector layer.
    #[serde(rename = "shapes")]
    Shapes(SavedShapeSelection),
}

/// A saved pixel selection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedPixelSelection {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// Grid width.
    pub width: f64,
    /// Grid height.
    pub height: f64,
    /// The mask as runs of cover, base64.
    pub cover: String,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A saved shape selection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedShapeSelection {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// The vector layer the shapes are on, or null.
    pub layer_id: Option<Id>,
    /// The ids of the picked shapes.
    pub ids: Vec<Id>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A named moment (footstep, hit).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// The frame it sits on.
    pub frame: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A colour swatch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Swatch {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// Its colour.
    pub color: Color,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A pixel art palette: colours in order, with ramps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocPalette {
    /// Its name.
    pub name: String,
    /// The colours, in order.
    pub colors: Vec<Color>,
    /// Where each ramp starts (an index into `colors`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramps: Option<Vec<f64>>,
    /// A name for each colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<String>>,
    /// A name for a ramp, by the index of its first colour (the key is the number as text).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp_names: Option<Record<String>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A sound placed on the timeline. In a file `data` is the name of the `audio/` entry, not the bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioClip {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// The frame it starts on (can be negative).
    pub start: f64,
    /// 0 to 1 (missing = 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
    /// Muted (missing = no).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    /// The entry name of the file as imported.
    pub data: String,
    /// Its media type.
    pub mime: String,
    /// Length in seconds, once known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One picture a reference layer can show. In a file `data` is the name of the `pictures/` entry, not the bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferencePicture {
    /// Its id.
    pub id: Id,
    /// What it was called.
    pub name: String,
    /// The entry name of the file as it came.
    pub data: String,
    /// `image/jpeg` or `image/png`.
    pub mime: String,
    /// Its width in pixels as it shows.
    pub width: f64,
    /// Its height in pixels as it shows.
    pub height: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

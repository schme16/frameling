//! Drawings: vector, pixel, tilemap and camera keys.

use super::*;
use serde::de::{Deserializer, Error as _};
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A drawing, tagged by `kind`. An unknown kind is an error here (the TS reader leaves such a drawing out).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Drawing {
    /// Shapes.
    #[serde(rename = "vector")]
    Vector(VectorDrawing),
    /// RGBA pixels, held as a PNG entry in the file.
    #[serde(rename = "pixel")]
    Pixel(PixelDrawing),
    /// Which tile sits in each slot.
    #[serde(rename = "tilemap")]
    Tilemap(TilemapDrawing),
    /// Where the camera looks.
    #[serde(rename = "camera")]
    Camera(CameraDrawing),
}

/// Where the camera looks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraView {
    /// Centre across, in stage pixels.
    pub x: f64,
    /// Centre down, in stage pixels.
    pub y: f64,
    /// How many times closer (2 shows half as much).
    pub zoom: f64,
    /// Degrees clockwise.
    pub rotation: f64,
    /// Only on a film joined from shots of different sizes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<CameraFit>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// How a view was scaled to fit a shot of another size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraFit {
    /// The scale.
    pub k: f64,
    /// The shot's width.
    pub w: f64,
    /// The shot's height.
    pub h: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One key of a camera layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraDrawing {
    /// Its id.
    pub id: Id,
    /// Data kept for features and plugins, by feature id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<Ext>,
    /// Where the camera looks.
    pub view: CameraView,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A pixel drawing. In a file `pixels` is the name of the PNG entry (empty for a blank drawing), not the bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PixelDrawing {
    /// Its id.
    pub id: Id,
    /// Data kept for features and plugins, by feature id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<Ext>,
    /// Where the held block starts across (missing = 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    /// Where the held block starts down (missing = 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// Width of the held block, in art pixels.
    pub width: f64,
    /// Height of the held block, in art pixels.
    pub height: f64,
    /// The PNG entry name.
    pub pixels: String,
    /// Pixel text kept as words, drawn over the pixels (later ones on top): `{ id, text, x, y, color, style }`, where `x` and `y` are
    /// the layer's art pixels and `style` is the pixel text look (font, scale, size, bold, italic, spacing, lineGap, align).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texts: Option<Vec<serde_json::Value>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A tilemap drawing: which tile sits in each slot, row by row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TilemapDrawing {
    /// Its id.
    pub id: Id,
    /// Data kept for features and plugins, by feature id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<Ext>,
    /// Slots across.
    pub columns: f64,
    /// Slots down.
    pub rows: f64,
    /// A tile key in the low 28 bits plus the flip flags; 0 is empty. A plain number list in the file.
    pub cells: Vec<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A shape of an unknown type, held untouched.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptShape {
    /// How many known shapes came before it.
    pub at: f64,
    /// The shape as read.
    pub shape: Map<String, Value>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A vector drawing.
///
/// In a file the unknown shapes sit in `shapes` among the known ones and there is no `kept` key: reading moves them
/// into `kept` (with `at` = how many known shapes came before) and writing puts them back in place, as `shapesForSave`
/// does. A shape of a known `type` that is malformed is an error; a shape with no known `type` is kept as an object.
#[derive(Debug, Clone, PartialEq)]
pub struct VectorDrawing {
    /// Its id.
    pub id: Id,
    /// Data kept for features and plugins, by feature id.
    pub ext: Option<Ext>,
    /// The shapes this build knows, painted in order (index 0 at the back).
    pub shapes: Vec<Shape>,
    /// On a bones layer: how each bone is turned and moved at this key.
    pub pose: Option<Pose>,
    /// Shapes of a type this build does not know, put back where they were on writing.
    pub kept: Vec<KeptShape>,
    /// Keys from a newer Frameling, kept as read.
    pub rest: Rest,
}

/// A shape as the file lists it: a known one, or an object of a type this build does not know.
enum ShapeEntry {
    Known(Shape),
    Unknown(Map<String, Value>),
}

/// The shape types this build knows.
const KNOWN_SHAPE_TYPES: [&str; 6] = ["stroke", "fill", "path", "instance", "text", "particles"];

impl<'de> Deserialize<'de> for ShapeEntry {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        let known = v.get("type").and_then(Value::as_str).is_some_and(|t| KNOWN_SHAPE_TYPES.contains(&t));
        if known {
            return Shape::deserialize(v).map(ShapeEntry::Known).map_err(D::Error::custom);
        }
        match v {
            Value::Object(m) => Ok(ShapeEntry::Unknown(m)),
            _ => Err(D::Error::custom("a shape must be an object")),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VectorDrawingRead {
    id: Id,
    #[serde(default)]
    ext: Option<Ext>,
    shapes: Vec<ShapeEntry>,
    #[serde(default)]
    pose: Option<Pose>,
    #[serde(flatten)]
    rest: Rest,
}

impl<'de> Deserialize<'de> for VectorDrawing {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let w = VectorDrawingRead::deserialize(d)?;
        let mut shapes = Vec::with_capacity(w.shapes.len());
        let mut kept = Vec::new();
        for e in w.shapes {
            match e {
                ShapeEntry::Known(s) => shapes.push(s),
                ShapeEntry::Unknown(shape) => kept.push(KeptShape { at: shapes.len() as f64, shape, rest: Rest::new() }),
            }
        }
        Ok(VectorDrawing { id: w.id, ext: w.ext, shapes, pose: w.pose, kept, rest: w.rest })
    }
}

/// A shape to write: a known one or a kept object.
#[derive(Serialize)]
#[serde(untagged)]
enum ShapeOut<'a> {
    Known(&'a Shape),
    Unknown(&'a Map<String, Value>),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VectorDrawingWrite<'a> {
    id: &'a Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    ext: &'a Option<Ext>,
    shapes: Vec<ShapeOut<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pose: &'a Option<Pose>,
    #[serde(flatten)]
    rest: &'a Rest,
}

impl VectorDrawing {
    /// The shapes as the file writes them: the known ones with the kept ones put back where they were.
    fn shapes_for_save(&self) -> Vec<ShapeOut<'_>> {
        let mut out: Vec<ShapeOut<'_>> = self.shapes.iter().map(ShapeOut::Known).collect();
        if self.kept.is_empty() {
            return out;
        }
        let mut order: Vec<(usize, &KeptShape)> = self.kept.iter().enumerate().collect();
        order.sort_by(|a, b| a.1.at.partial_cmp(&b.1.at).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
        let mut added = 0usize;
        for (_, k) in order {
            let at = (k.at.max(0.0) as usize).saturating_add(added).min(out.len());
            out.insert(at, ShapeOut::Unknown(&k.shape));
            added += 1;
        }
        out
    }
}

impl Serialize for VectorDrawing {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        VectorDrawingWrite { id: &self.id, ext: &self.ext, shapes: self.shapes_for_save(), pose: &self.pose, rest: &self.rest }.serialize(s)
    }
}

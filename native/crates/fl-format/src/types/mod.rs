//! The document types, a port of `src/core/format.ts`, as the file holds them.
//!
//! The model is lossless: a `doc.json` read into these types and written back with [`crate::json::to_vec`] is the same
//! JSON value (key order may differ, but every key, value and absence is kept). To make that hold:
//!
//! - An optional field (`foo?: T`) is `Option<T>` and is left out of the output when it is `None`.
//! - A required field that can be null (`background: Color | null`) is a plain `Option<T>`, written as `null`.
//! - An optional field that can also be null (`parent?: Id | null`) is `Option<Option<T>>` (see [`double_option`]):
//!   `None` is absent, `Some(None)` is null.
//! - Every struct ends with `rest`, the keys this build does not know (from a newer Frameling), written back as read.
//!   The structs that are flattened into others (`BaseLayer`) have no `rest` of their own: the one that holds them does.
//! - String choices are `str_enum!` enums that keep a word they do not know (`Other`).
//! - A union with a key that says which it is (`kind` on layers and drawings, `type` on shapes) is an internally tagged
//!   enum. An unknown layer, drawing or shape kind is an error here, as the file reader refuses (layers) or repairs
//!   (the rest) them: that is the loader's job. The one exception is shapes inside a vector drawing: a shape of a kind
//!   this build does not know goes to `VectorDrawing::kept` and is put back in its place on writing, as the TS reader does.
//! - Point lists are either flat numbers (packed, file version 5) or lists of objects: see [`Points`].
//! - Binary parts are the entry names the file holds, not bytes: `PixelDrawing::pixels`, `AudioClip::data` and
//!   `ReferencePicture::data` are the zip entry names.
//! - Numbers are `f64`, as in JavaScript, even the counts.
//!
//! Strict on purpose: a missing required key is an error. Repairs (defaults, clamps, dropped junk) belong to the loader.

use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::marker::PhantomData;

mod anim;
mod doc;
mod drawing;
mod layer;
mod misc;
mod shape;
mod tiles;

#[cfg(test)]
mod tests;

pub use anim::*;
pub use doc::*;
pub use drawing::*;
pub use layer::*;
pub use misc::*;
pub use shape::*;
pub use tiles::*;

/// The document format this build writes by default.
pub const FORMAT_VERSION: u32 = 3;
/// What a file that uses a key's `offset` is saved as, so an older Frameling refuses it.
pub const OFFSET_FORMAT_VERSION: u32 = 4;
/// How far a key can be moved, in document pixels (`OFFSET_LIMIT` in `src/core/offset.ts`). Far past any stage, so a
/// typo can't fling a part into space.
pub const OFFSET_LIMIT: f64 = 16384.0;
/// What a file whose points are packed is saved as.
pub const PACKED_POINTS_FORMAT_VERSION: u32 = 5;
/// The newest version this build can open.
pub const NEWEST_FORMAT_VERSION: u32 = PACKED_POINTS_FORMAT_VERSION;
/// Colour labels a layer can wear on the timeline.
pub const LAYER_LABELS: [&str; 8] = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"];
/// Mirror a tile left to right (the same bits as Tiled).
pub const TILE_FLIP_X: u32 = 0x8000_0000;
/// Mirror a tile top to bottom.
pub const TILE_FLIP_Y: u32 = 0x4000_0000;
/// Swap x and y (a diagonal mirror).
pub const TILE_FLIP_D: u32 = 0x2000_0000;
/// The bits of a cell that hold the tile's key.
pub const TILE_KEY_MASK: u32 = 0x0fff_ffff;
/// The `from` of an arrow that starts from every clip ("Any clip").
pub const FLOW_ANY: &str = "*";
/// The longest fade between two clips, in seconds.
pub const MAX_FLOW_BLEND: f64 = 5.0;
/// The least a bone can squash.
pub const BONE_STRETCH_MIN: f64 = 0.25;
/// The most a bone can stretch.
pub const BONE_STRETCH_MAX: f64 = 3.0;

/// An id: a string.
pub type Id = String;
/// A colour as CSS hex (`#rrggbb` or `#rrggbbaa`).
pub type Color = String;
/// Data kept for a feature or plugin Frameling does not know, by feature id. Plain JSON, kept as written.
pub type Ext = serde_json::Map<String, serde_json::Value>;
/// The keys a struct does not know, kept so a newer file saves back whole.
pub type Rest = serde_json::Map<String, serde_json::Value>;
/// `Record<Id, T>`, in file order.
pub type Record<T> = indexmap::IndexMap<String, T>;

/// Reads a field that may be absent, null or a value: absent stays `None` (via `default`), null is `Some(None)`.
pub fn double_option<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Ok(Some(Option::<T>::deserialize(d)?))
}

/// A list of points as the file holds it: flat numbers (packed) or a list of objects (the older way).
///
/// A list whose first item is a number is packed, anything else is a list of objects (as `src/io/packPoints.ts` reads
/// it). A stroke packs to `x, y, p, ...`; a curve point to a tag (0 none, 1 `c1`, 2 `c2`, 3 both), `x`, `y` and its
/// controls. Turning the numbers into points is the loader's job. An empty list is `Objects(vec![])`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Points<T> {
    /// Flat numbers.
    Packed(Vec<f64>),
    /// One object a point.
    Objects(Vec<T>),
}

impl<T> Default for Points<T> {
    fn default() -> Self {
        Points::Objects(Vec::new())
    }
}

/// One item of a point list: a number (packed) or an object.
enum Item<T> {
    Num(f64),
    Obj(T),
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Item<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Item<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a number or a point object")
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(Item::Num(v as f64))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(Item::Num(v as f64))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                Ok(Item::Num(v))
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(de::value::MapAccessDeserializer::new(map)).map(Item::Obj)
            }
        }
        d.deserialize_any(V(PhantomData))
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Points<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Points<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list of numbers or of point objects")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let cap = seq.size_hint().unwrap_or(0).min(1 << 20);
                match seq.next_element::<Item<T>>()? {
                    None => Ok(Points::Objects(Vec::new())),
                    Some(Item::Num(first)) => {
                        let mut out = Vec::with_capacity(cap.max(1));
                        out.push(first);
                        while let Some(n) = seq.next_element::<f64>()? {
                            out.push(n);
                        }
                        Ok(Points::Packed(out))
                    }
                    Some(Item::Obj(first)) => {
                        let mut out = Vec::with_capacity(cap.max(1));
                        out.push(first);
                        while let Some(p) = seq.next_element::<T>()? {
                            out.push(p);
                        }
                        Ok(Points::Objects(out))
                    }
                }
            }
        }
        d.deserialize_seq(V(PhantomData))
    }
}

/// A number or a word (an effect's setting).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NumOrStr {
    /// A number.
    Num(f64),
    /// A word or a hex colour.
    Str(String),
}

/// A yes or no, or a number (a flow input's start, a check's value).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BoolOrNum {
    /// A yes or no.
    Bool(bool),
    /// A number.
    Num(f64),
}

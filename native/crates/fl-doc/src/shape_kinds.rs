//! Kinds of shape that are not the drawing basics (strokes, fills, paths and symbol instances), as the registry the
//! renderer, posing and selection ask (`src/core/shapeKinds.ts`). Text and particles are the first: each registers a
//! kind. A kind stays registered for good, even while its feature is switched off, so a drawing that holds one still
//! looks right, exports and saves.
//!
//! What a kind can do here is what the pure code needs: its box, moving it about by a matrix, whether it moves by
//! itself and how it looks `local` frames after its key began. Drawing it, hit testing and reading it from a file belong
//! to the parts that do those jobs and are left out (a kind that needs them registers them there).

use std::collections::HashMap;

use serde_json::Value;

use crate::symbols::Mat;

/// The box a shape covers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A symbol as one posed instance at each of its frames, and how long it is.
pub struct SymbolSprite<'a> {
    pub length: f64,
    /// The instance at a frame of the symbol, or None.
    pub at: Box<dyn Fn(f64) -> Option<Value> + 'a>,
}

/// What posing a moving shape can ask for: the pictures of a symbol, frame by frame.
pub trait PoseEnv {
    /// The symbol's drawings as one posed instance at each of its frames, and how long it is. None when there is no such
    /// symbol (or it is too deep).
    fn symbol(&self, symbol_id: &str) -> Option<SymbolSprite<'_>>;
}

/// Its box, for selecting and moving it.
pub type BoundsFn = Box<dyn Fn(&Value) -> ShapeBox>;
/// A new shape moved about by the matrix `[a, b, c, d, e, f]`.
pub type TransformFn = Box<dyn Fn(&Value, &Mat) -> Value>;
/// Its own box and the matrix that turns that box onto the page: for a shape that sits by a transform of its own (text, particles),
/// so the box round it can lie at the shape's own angle. None when it has no such box.
pub type OwnBoxFn = Box<dyn Fn(&Value) -> Option<(ShapeBox, Mat)>>;
/// True when it changes from frame to frame by itself (animated text, particles).
pub type MovingFn = Box<dyn Fn(&Value) -> bool>;
/// The shape as it looks `local` frames after its key began: `(doc, shape, local, env)`. Called for every shape of the kind.
pub type PoseFn = Box<dyn Fn(&Value, &Value, f64, &dyn PoseEnv) -> Value>;

/// One kind of shape.
pub struct ShapeKind {
    /// The `type` of the shapes it handles.
    pub type_name: String,
    pub bounds: BoundsFn,
    pub transform: TransformFn,
    /// The box it covers before its own transform, and that transform (for a turned selection box). None for a kind that has none.
    pub own_box: Option<OwnBoxFn>,
    pub moving: Option<MovingFn>,
    pub pose: Option<PoseFn>,
}

/// The registry: plain lookups by type name.
#[derive(Default)]
pub struct ShapeKinds {
    kinds: HashMap<String, ShapeKind>,
}

impl ShapeKinds {
    /// An empty registry.
    pub fn new() -> ShapeKinds {
        ShapeKinds::default()
    }

    /// `registerShapeKind`: a later one with the same type replaces the earlier.
    pub fn register(&mut self, k: ShapeKind) {
        self.kinds.insert(k.type_name.clone(), k);
    }

    /// `shapeKind`: the kind for a type of shape, or None for the drawing basics and for a type nobody registered.
    pub fn shape_kind(&self, type_name: &str) -> Option<&ShapeKind> {
        self.kinds.get(type_name)
    }

    /// `hasShapeKind`.
    pub fn has(&self, type_name: &str) -> bool {
        self.kinds.contains_key(type_name)
    }

    /// `_resetShapeKindsForTests`: forget every kind.
    pub fn reset(&mut self) {
        self.kinds.clear();
    }

    /// `kindOf`: the shape's kind, for a shape that is none of the drawing basics.
    pub fn kind_of(&self, shape: &Value) -> Option<&ShapeKind> {
        match shape.get("type").and_then(Value::as_str) {
            Some("stroke") | Some("fill") | Some("path") | Some("instance") => None,
            Some(t) => self.kinds.get(t),
            None => None,
        }
    }

    /// `isKindShape`: a shape of a registered kind (not a stroke, fill, path or instance).
    pub fn is_kind_shape(&self, shape: &Value) -> bool {
        self.kind_of(shape).is_some()
    }
}

//! What the renderer asks for when a layer is attached to something (a bone) (`src/core/layerKinds.ts`). Rig registers
//! its part when its folder loads; core only looks it up, so it never imports it. Like shape kinds it stays registered
//! for good, even while the feature is switched off: a file that holds bone-attached layers still draws and saves.
//!
//! The other half of the TypeScript file, how a drawing that is not a plain vector or pixel one (a tilemap) draws and
//! flattens, is the renderer's and is left out here.

use serde_json::Value;

/// The mesh a posed layer is drawn through: rest points, posed points and triangles. Runtime only.
#[derive(Debug, Clone, PartialEq)]
pub struct PosedMesh {
    pub src: Vec<f64>,
    pub dst: Vec<f64>,
    pub triangles: Vec<f64>,
}

/// What a layer attached to something shows: its drawing moved by (or bent by) the thing it is attached to.
/// Arguments: the document, the layer, the frame and the drawing.
pub type LayerBinder = Box<dyn Fn(&Value, &Value, f64, &Value) -> Value>;

/// The same, for a binder that can say "no change" (`None`): a layer attached to a bone at rest shows its drawing as it is, and the
/// caller keeps the drawing it has rather than copying every shape in it, every frame.
pub type LayerBinderLean = Box<dyn Fn(&Value, &Value, f64, &Value) -> Option<Value>>;

/// The registry of one binder.
#[derive(Default)]
pub struct LayerKinds {
    binder: Option<LayerBinder>,
    lean: Option<LayerBinderLean>,
}

impl LayerKinds {
    /// Nothing registered: every layer shows its drawing as it is.
    pub fn new() -> LayerKinds {
        LayerKinds::default()
    }

    /// `registerLayerBinder`.
    pub fn register_binder(&mut self, f: LayerBinder) {
        self.binder = Some(f);
        // A new plain binder replaces the lean one that went with the old.
        self.lean = None;
    }

    /// The lean form of the binder (`bind_layer_lean` uses it when it is there, and the plain one when it is not).
    pub fn register_lean_binder(&mut self, f: LayerBinderLean) {
        self.lean = Some(f);
    }

    /// True when a binder is registered.
    pub fn has_binder(&self) -> bool {
        self.binder.is_some()
    }

    /// `bindLayer`: the drawing a layer shows at `frame`. Layers that are not attached (and every layer, when nothing is
    /// registered) show `d` as it is.
    pub fn bind_layer(&self, doc: &Value, layer: &Value, frame: f64, d: &Value) -> Value {
        match &self.binder {
            Some(b) => b(doc, layer, frame, d),
            None => d.clone(),
        }
    }
}

impl LayerKinds {
    /// `bindLayer`, handing the drawing back untouched when the layer's attachment changes nothing (no copy of the drawing is made).
    pub fn bind_layer_lean<'a>(&self, doc: &Value, layer: &Value, frame: f64, d: fl_format::packed::Drawing<'a>) -> fl_format::packed::Drawing<'a> {
        use fl_format::packed::Drawing;
        match &self.lean {
            Some(f) => match f(doc, layer, frame, &d) {
                Some(v) => Drawing::Owned(v),
                None => d,
            },
            None => Drawing::Owned(self.bind_layer(doc, layer, frame, &d)),
        }
    }
}

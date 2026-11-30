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

/// The registry of one binder.
#[derive(Default)]
pub struct LayerKinds {
    binder: Option<LayerBinder>,
}

impl LayerKinds {
    /// Nothing registered: every layer shows its drawing as it is.
    pub fn new() -> LayerKinds {
        LayerKinds::default()
    }

    /// `registerLayerBinder`.
    pub fn register_binder(&mut self, f: LayerBinder) {
        self.binder = Some(f);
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

//! The picture of what is being drawn: the stroke in progress as a tiny document of its own (one layer, one drawing, the one
//! stroke), so the renderer's own code draws it, the same outline the finished stroke will have. The canvas draws it on top of the
//! page every frame without building the page's picture again.

use serde_json::{json, Value};

/// A one-frame document the size of `doc`'s page holding just these shapes, for the renderer.
pub fn shapes_doc(doc: &Value, shapes: Vec<Value>) -> Value {
    let n = |k: &str, d: f64| doc.get(k).and_then(Value::as_f64).unwrap_or(d);
    json!({
        "format": "frameling", "version": 5, "id": "live", "name": "live", "width": n("width", 1.0), "height": n("height", 1.0), "fps": 12, "length": 1,
        "background": "", "layers": [{"id": "live", "name": "live", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "live"}]}],
        "drawings": {"live": {"id": "live", "kind": "vector", "shapes": shapes}}, "clips": [], "markers": [], "swatches": []
    })
}

/// A freehand line being drawn, as the canvas draws it without making a document of it every frame: its outline is kept (see
/// `fl_geom::outline::LiveOutline`) and only laid down as a fill. `meta` is the stroke's shape without its points, the rest of what
/// the shape would be, so a copy of it as the document would have it can be made when something wants one (`shapes`).
pub struct LiveLine {
    pub meta: Value,
    /// The points as the outline was made from them (the pulled tip and the lone click's second point included).
    pub input: Vec<[f64; 3]>,
    pub outline: Vec<[f64; 2]>,
    /// The box round the points, in the line's own space: left, top, right, bottom.
    pub bounds: (f64, f64, f64, f64),
    /// How far the line reaches past its points, in the line's own space.
    pub reach: f64,
    /// Which parts of the outline are settled, and the pieces the canvas has cut them into, kept from frame to frame.
    pub layout: Option<fl_geom::outline::Layout>,
    pub flat: std::rc::Rc<std::cell::RefCell<fl_render::LiveFlat>>,
    /// A stamp line is laid from its stamps, not an outline (`outline`, `layout` and `flat` are then empty): the stamps' pieces, kept from frame to frame.
    pub stamps: Option<std::rc::Rc<std::cell::RefCell<fl_render::LiveStampFlat>>>,
    /// A bristle line is laid from its hairs, not an outline either: their outlines, kept from frame to frame.
    pub bristles: Option<std::rc::Rc<std::cell::RefCell<fl_render::LiveBristleFlat>>>,
    /// With mirror drawing on, the reflections, each a line of its own with its own kept work (and none of its own copies). The line's
    /// `bounds` then take in all of them.
    pub copies: Vec<LiveLine>,
}

impl LiveLine {
    /// The stroke shape this stands for, points and all, and its reflections after it.
    pub fn shapes(&self) -> Vec<Value> {
        use fl_doc::jv::num;
        let mut shape = self.meta.clone();
        shape["points"] = Value::Array(self.input.iter().map(|p| json!({"x": num(p[0]), "y": num(p[1]), "p": num(p[2])})).collect());
        std::iter::once(shape).chain(self.copies.iter().flat_map(LiveLine::shapes)).collect()
    }

    /// This line and then its reflections, in the order they are drawn.
    pub fn all(&self) -> impl Iterator<Item = &LiveLine> {
        std::iter::once(self).chain(self.copies.iter())
    }
}

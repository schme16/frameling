//! The pixel tools' own settings: what `ToolSettings` (`pixelBrushSize`, `pixelBrushShape`, `pixelPerfect`, `eraserPixelSize`) and
//! `PixelSettings` (`src/pixel/settings.ts`) keep, with today's field names so a file from one reads in the other.

use fl_pixel::dither::{DitherPattern, GradientDither};
use fl_pixel::ink::Symmetry;
use fl_pixel::px::{BrushShape, EvenAnchor};
use serde_json::{json, Map, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct PixelOpts {
    /// The pencil and the Brush on a pixel layer: size in art pixels, shape, and the corner clean-up.
    pub brush_size: f64,
    pub brush_shape: BrushShape,
    pub perfect: bool,
    /// The drawing tools hold a pencil over a pixel layer, its tip where they would paint (off: the system's crosshair).
    pub pencil_cursor: bool,
    /// Which of its four middle pixels an even sized brush puts under the pointer (Aseprite and Piskel: lower right).
    pub even_anchor: EvenAnchor,
    /// The eraser's size in art pixels.
    pub eraser_size: f64,
    /// Mirror drawing: off, left-right, top-bottom or both, and where the lines sit (art pixels from the left and top; none is the centre).
    pub symmetry: Symmetry,
    pub axis_x: Option<f64>,
    pub axis_y: Option<f64>,
    /// The shading brush makes pixels lighter (true) or darker.
    pub shade_lighter: bool,
    pub dither_pattern: DitherPattern,
    pub dither_size: f64,
    pub spray_size: f64,
    /// Jumble: how many pixels across the brush is, how many of the pixels under it move each time (percent), and whether empty ones move too.
    pub jumble_size: f64,
    pub jumble_strength: f64,
    pub jumble_empty: bool,
    /// The Gradient tool: how its steps are dithered, which colours it steps through, and its shape.
    pub gradient_dither: GradientDither,
    pub gradient_colours: String,
    pub gradient_shape: String,
    /// Where a gradient colour is see-through the pixel under it stays as it was (off: it is cleared). On by default.
    pub gradient_keep_under: bool,
    /// Pixel shapes are filled in Paint (false: outline only). Only in the Pixel workspace, where shapes use Paint.
    pub shape_filled: bool,
    /// Slices (named rectangles) are drawn over the picture (`showSlices`).
    pub show_slices: bool,
    /// Outlines of pixel shapes as thick as the brush (preferences `pixelThickOutlines` and `pixelOutlineWidth`).
    pub thick_outlines: bool,
    pub outline_width: f64,
    /// The Pixel workspace's Paint and Back wells are in use (the Pixel workspace switches this on).
    pub paint_wells: bool,
    /// Stage length per unit of tool size: the camera's, times the pen modifier's (`viewSizeFactor`).
    pub view_factor: f64,
    /// Tile mode is on: the bucket and the pixel brush wrap round the edges, for seamless tiles (`tileModeOn`). Set from the view, not saved.
    pub tile_mode: bool,
}

impl Default for PixelOpts {
    fn default() -> PixelOpts {
        PixelOpts {
            brush_size: 1.0,
            brush_shape: BrushShape::Square,
            perfect: true,
            pencil_cursor: true,
            even_anchor: EvenAnchor::default(),
            eraser_size: 1.0,
            symmetry: Symmetry::Off,
            axis_x: None,
            axis_y: None,
            shade_lighter: true,
            dither_pattern: DitherPattern::Checker,
            dither_size: 4.0,
            spray_size: 8.0,
            jumble_size: fl_pixel::jumble::DEFAULT_SIZE,
            jumble_strength: fl_pixel::jumble::DEFAULT_STRENGTH,
            jumble_empty: true,
            gradient_dither: GradientDither::Classic,
            gradient_colours: "palette".into(),
            gradient_shape: "linear".into(),
            gradient_keep_under: true,
            shape_filled: false,
            show_slices: true,
            thick_outlines: false,
            outline_width: 2.0,
            paint_wells: false,
            view_factor: 1.0,
            tile_mode: false,
        }
    }
}

impl PixelOpts {
    /// Read from what `tools.json` holds (`pixelSettings` is the nested object `PixelSettings` keeps). A value of the wrong kind takes the default.
    pub fn from_json(v: &Value) -> PixelOpts {
        let d = PixelOpts::default();
        let num = |o: &Value, k: &str, d: f64| o.get(k).and_then(Value::as_f64).unwrap_or(d);
        let flag = |o: &Value, k: &str, d: bool| o.get(k).and_then(Value::as_bool).unwrap_or(d);
        let word = |o: &Value, k: &str, d: &str| o.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
        let ps = v.get("pixelSettings").cloned().unwrap_or(Value::Null);
        let opt = |o: &Value, k: &str| o.get(k).and_then(Value::as_f64);
        PixelOpts {
            brush_size: num(v, "pixelBrushSize", d.brush_size),
            brush_shape: BrushShape::of(&word(v, "pixelBrushShape", "square")),
            perfect: flag(v, "pixelPerfect", d.perfect),
            eraser_size: num(v, "eraserPixelSize", d.eraser_size),
            // Mirror drawing starts off every time, so a mirror left on last week never doubles a stroke today.
            symmetry: Symmetry::Off,
            axis_x: opt(&ps, "axisX"),
            axis_y: opt(&ps, "axisY"),
            pencil_cursor: flag(&ps, "pencilCursor", d.pencil_cursor),
            even_anchor: EvenAnchor::of(&word(&ps, "evenBrushAnchor", "")).unwrap_or(d.even_anchor),
            shade_lighter: flag(&ps, "shadeLighter", d.shade_lighter),
            dither_pattern: DitherPattern::of(&word(&ps, "ditherPattern", "checker")).unwrap_or(d.dither_pattern),
            dither_size: num(&ps, "ditherSize", d.dither_size),
            spray_size: num(&ps, "spraySize", d.spray_size),
            jumble_size: num(&ps, "jumbleSize", d.jumble_size).clamp(1.0, fl_pixel::jumble::MAX_SIZE),
            jumble_strength: num(&ps, "jumbleStrength", d.jumble_strength).clamp(1.0, 100.0),
            jumble_empty: ps.get("jumbleEmpty").and_then(Value::as_bool).unwrap_or(d.jumble_empty),
            gradient_dither: GradientDither::of(&word(&ps, "gradientDither", "classic")).unwrap_or(d.gradient_dither),
            gradient_colours: word(&ps, "gradientColours", "palette"),
            gradient_shape: word(&ps, "gradientShape", "linear"),
            gradient_keep_under: flag(&ps, "gradientKeepUnder", d.gradient_keep_under),
            shape_filled: flag(&ps, "shapeFilled", d.shape_filled),
            show_slices: flag(&ps, "showSlices", d.show_slices),
            ..d
        }
    }

    /// Written with today's field names; what the file held that this app does not own is kept.
    pub fn to_json(&self, into: &Value) -> Value {
        let mut o: Map<String, Value> = into.as_object().cloned().unwrap_or_default();
        o.insert("pixelBrushSize".into(), json!(self.brush_size));
        o.insert("pixelBrushShape".into(), json!(self.brush_shape.id()));
        o.insert("pixelPerfect".into(), json!(self.perfect));
        o.insert("eraserPixelSize".into(), json!(self.eraser_size));
        let mut ps: Map<String, Value> = o.get("pixelSettings").and_then(Value::as_object).cloned().unwrap_or_default();
        ps.insert("axisX".into(), json!(self.axis_x));
        ps.insert("axisY".into(), json!(self.axis_y));
        ps.insert("pencilCursor".into(), json!(self.pencil_cursor));
        ps.insert("evenBrushAnchor".into(), json!(self.even_anchor.id()));
        ps.insert("shadeLighter".into(), json!(self.shade_lighter));
        ps.insert("ditherPattern".into(), json!(self.dither_pattern.id()));
        ps.insert("ditherSize".into(), json!(self.dither_size));
        ps.insert("spraySize".into(), json!(self.spray_size));
        ps.insert("jumbleSize".into(), json!(self.jumble_size));
        ps.insert("jumbleStrength".into(), json!(self.jumble_strength));
        ps.insert("jumbleEmpty".into(), json!(self.jumble_empty));
        ps.insert("gradientDither".into(), json!(self.gradient_dither.id()));
        ps.insert("gradientColours".into(), json!(self.gradient_colours));
        ps.insert("gradientShape".into(), json!(self.gradient_shape));
        ps.insert("gradientKeepUnder".into(), json!(self.gradient_keep_under));
        ps.insert("shapeFilled".into(), json!(self.shape_filled));
        ps.insert("showSlices".into(), json!(self.show_slices));
        o.insert("pixelSettings".into(), Value::Object(ps));
        Value::Object(o)
    }
}

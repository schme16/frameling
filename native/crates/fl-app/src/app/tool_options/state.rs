//! The tool settings the Tool options panel changes and the rest of the app reads: the pencil's and eraser's sizes (`ToolSettings`, kept in
//! `tools.json` with the Electron app's field names), and each tool's pen options and stabilizer (`PenSettings`, kept in `pen.json`, see
//! `pen/prefs.rs`). The panel writes here; the window copies what changed into the drawing tools and the pen path once a frame.

use crate::app::draw::bucket::FillOptions;
use crate::app::draw::dab::starters;
use crate::app::draw::pixel::settings::PixelOpts;
use crate::app::pen::prefs as pen_prefs;
use crate::app::shell::prefs::{config_dir, write_atomic};
use fl_doc::tool_options::ToolSettings;
use fl_pen::settings::{PenSettings, StabMode};
use serde_json::Value;
use std::path::PathBuf;

/// A change to one tool's pen options (`setToolPen`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PenPatch {
    pub size: Option<bool>,
    pub opacity: Option<bool>,
    pub flow: Option<bool>,
    pub tilt: Option<bool>,
    pub stabilizer: Option<f64>,
    pub stab_mode: Option<StabMode>,
}

/// `setToolPen`: choosing a stabilizer amount, even 0, is a choice: from here on the number is theirs.
pub fn set_tool_pen(p: &mut PenSettings, tool: &str, patch: PenPatch) {
    let Some(t) = p.tool_mut(tool) else { return };
    if let Some(v) = patch.size {
        t.size = v;
    }
    if let Some(v) = patch.opacity {
        t.opacity = v;
    }
    if let Some(v) = patch.flow {
        t.flow = v;
    }
    if let Some(v) = patch.tilt {
        t.tilt = v;
    }
    if let Some(v) = patch.stabilizer {
        t.stabilizer = (v.clamp(0.0, 100.0) + 0.5).floor();
        t.stab_set = true;
    }
    if let Some(v) = patch.stab_mode {
        t.stab_mode = v;
    }
}

pub struct ToolState {
    pub settings: ToolSettings,
    pub pen: PenSettings,
    /// The paint bucket's options (today's are not saved between launches either).
    pub fill: FillOptions,
    /// The pixel tools' options (pencil size and shape, pixel perfect, eraser, shading, dither, spray, mirror drawing).
    pub pixel: PixelOpts,
    /// The pixel brush in hand, as saved (`frameling.pixelBrush.v1`): the dab brush's own fields.
    pub brush: Value,
    /// What a new pick does on a pixel layer, and the wand's settings.
    pub select: crate::app::draw::pixel::select::SelectOpts,
    /// How many pixels are selected right now (the window keeps it current, for the Select options to say).
    pub sel_count: usize,
    /// Moves when either changed, so the window copies them over.
    pub version: u64,
    file: Option<PathBuf>,
    brush_file: Option<PathBuf>,
    /// What the file held, so fields this app does not own are written back as they were.
    kept: Value,
    save_pen: bool,
}

impl ToolState {
    pub fn load() -> ToolState {
        let file = config_dir().map(|d| d.join("tools.json"));
        let kept = file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
        let brush_file = config_dir().map(|d| d.join("pixel_brush.json"));
        let saved = brush_file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).filter(Value::is_object);
        ToolState { settings: ToolSettings::from_json(&kept), pen: pen_prefs::load(), fill: FillOptions::default(), pixel: PixelOpts::from_json(&kept), brush: saved.unwrap_or_else(|| starters::all().default_dab.clone()), select: Default::default(), sel_count: 0, version: 1, file, brush_file, kept, save_pen: true }
    }

    #[cfg(test)]
    /// Settings that are not saved (tests, pictures).
    pub fn unsaved() -> ToolState {
        ToolState { settings: ToolSettings::default(), pen: PenSettings::default(), fill: FillOptions::default(), pixel: PixelOpts::default(), brush: starters::all().default_dab.clone(), select: Default::default(), sel_count: 0, version: 1, file: None, brush_file: None, kept: Value::Null, save_pen: false }
    }

    pub fn set_settings(&mut self, f: impl FnOnce(&mut ToolSettings)) {
        let was = self.settings.clone();
        f(&mut self.settings);
        if self.settings == was {
            return;
        }
        self.version += 1;
        if let Some(file) = &self.file {
            self.kept = self.settings.to_json(&self.kept);
            write_atomic(file, serde_json::to_string(&self.kept).unwrap_or_default().as_bytes());
        }
    }

    /// Changes the pixel tools' options and keeps them (today's field names, beside the rest of `tools.json`).
    pub fn set_pixel(&mut self, f: impl FnOnce(&mut PixelOpts)) {
        let was = self.pixel.clone();
        f(&mut self.pixel);
        if self.pixel == was {
            return;
        }
        self.version += 1;
        if let Some(file) = &self.file {
            self.kept = self.pixel.to_json(&self.settings.to_json(&self.kept));
            write_atomic(file, serde_json::to_string(&self.kept).unwrap_or_default().as_bytes());
        }
    }

    pub fn set_select(&mut self, f: impl FnOnce(&mut crate::app::draw::pixel::select::SelectOpts)) {
        let was = self.select;
        f(&mut self.select);
        if self.select != was {
            self.version += 1;
        }
    }

    /// Changes some fields of the pixel brush in hand (they are cleaned the way a saved brush is, so every number stays in range).
    pub fn set_brush_fields(&mut self, fields: &[(&str, Value)]) {
        let mut b = self.brush.clone();
        for (k, v) in fields {
            b[*k] = v.clone();
        }
        self.set_brush(b);
    }

    /// Swaps in a whole brush (a starter picked from the list).
    pub fn set_brush(&mut self, brush: Value) {
        let next = brush_value(&brush, &self.brush);
        if next == self.brush {
            return;
        }
        self.brush = next;
        self.version += 1;
        if let Some(file) = &self.brush_file {
            write_atomic(file, serde_json::to_string(&self.brush).unwrap_or_default().as_bytes());
        }
    }

    pub fn set_fill(&mut self, f: impl FnOnce(&mut FillOptions)) {
        let was = self.fill;
        f(&mut self.fill);
        if self.fill != was {
            self.version += 1;
        }
    }

    pub fn set_pen(&mut self, tool: &str, patch: PenPatch) {
        let was = self.pen.clone();
        set_tool_pen(&mut self.pen, tool, patch);
        if self.pen == was {
            return;
        }
        self.version += 1;
        if self.save_pen {
            pen_prefs::save(&self.pen);
        }
    }

    /// A pen was used: the pen switches show from now on (`markPenSeen`). Once only.
    pub fn mark_pen_seen(&mut self) {
        if self.pen.seen {
            return;
        }
        self.pen.seen = true;
        self.version += 1;
        if self.save_pen {
            pen_prefs::save(&self.pen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choosing_a_stabilizer_is_a_choice_and_the_number_is_kept_to_a_whole_percent() {
        let mut s = ToolState::unsaved();
        s.set_pen("brush", PenPatch { stabilizer: Some(33.6), ..Default::default() });
        let t = *s.pen.tool("brush").unwrap();
        assert_eq!((t.stabilizer, t.stab_set), (34.0, true));
        s.set_pen("brush", PenPatch { stabilizer: Some(150.0), ..Default::default() });
        assert_eq!(s.pen.tool("brush").unwrap().stabilizer, 100.0);
        s.set_pen("brush", PenPatch { stabilizer: Some(0.0), ..Default::default() });
        assert_eq!(s.pen.tool("brush").unwrap().stabilizer, 0.0);
        assert!(s.pen.tool("brush").unwrap().stab_set);
    }

    #[test]
    fn a_change_that_changes_nothing_does_not_move_the_version() {
        let mut s = ToolState::unsaved();
        let v = s.version;
        s.set_settings(|t| t.pencil_size = 2.0);
        s.set_pen("pencil", PenPatch { tilt: Some(false), ..Default::default() });
        assert_eq!(s.version, v);
        s.set_settings(|t| t.pencil_size = 3.0);
        assert!(s.version > v);
    }
}

#[cfg(test)]
mod golden {
    use super::*;

    /// The pen options held to what today's `setToolPen` then `cleanPen` make (`native/goldens/panels/tool-options.json`).
    #[test]
    fn the_pen_options_match_today() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/panels/tool-options.json");
        let g: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("the golden is there")).unwrap();
        for m in g["penMoves"].as_array().unwrap() {
            let id = m["id"].as_str().unwrap();
            let patch = &m["patch"];
            let mut p = PenSettings::default();
            set_tool_pen(
                &mut p,
                id,
                PenPatch {
                    size: patch["size"].as_bool(),
                    opacity: patch["opacity"].as_bool(),
                    flow: patch["flow"].as_bool(),
                    tilt: patch["tilt"].as_bool(),
                    stabilizer: patch["stabilizer"].as_f64(),
                    stab_mode: patch["stabMode"].as_str().and_then(StabMode::from_id),
                },
            );
            let got = p.tool(id).unwrap().to_json();
            let want = &m["tool"];
            for (k, v) in want.as_object().unwrap() {
                match (got[k].as_f64(), v.as_f64()) {
                    (Some(a), Some(b)) => assert_eq!(a, b, "{id} {patch}: {k}"),
                    _ => assert_eq!(&got[k], v, "{id} {patch}: {k}"),
                }
            }
        }
    }
}

/// A brush as the file keeps it: every field of `raw` laid over `base`, then read the way a saved brush is read (so numbers stay in range
/// and the whole brush is spelled out). The fields are held to the ranges `cleanDab` holds them to.
pub fn brush_value(raw: &Value, base: &Value) -> Value {
    let merged = {
        let mut m = base.as_object().cloned().unwrap_or_default();
        for (k, v) in raw.as_object().into_iter().flatten() {
            m.insert(k.clone(), v.clone());
        }
        Value::Object(m)
    };
    let b = fl_dab::spec::DabBrush::clean(&merged);
    // Spelled out the way `cleanDab` writes it, for the fields the options change; the rest (picture, dynamics, grain...) stay as given.
    let mut out = merged.as_object().cloned().unwrap_or_default();
    let num = |k: &str, v: f64| out_num(k, v);
    let mut set = |k: &str, v: Value| {
        out.insert(k.into(), v);
    };
    set("size", num("size", b.size));
    set("hardness", num("hardness", b.hardness));
    set("angle", num("angle", b.angle));
    set("roundness", num("roundness", b.roundness));
    set("follow", b.follow.into());
    set("spacing", num("spacing", b.spacing));
    set("scatter", num("scatter", b.scatter));
    set("sizeJitter", num("sizeJitter", b.size_jitter));
    set("angleJitter", num("angleJitter", b.angle_jitter));
    set("flow", num("flow", b.flow));
    set("opacity", num("opacity", b.opacity));
    set("aliased", b.aliased.into());
    Value::Object(out)
}

/// A number the way JSON spells it: whole numbers without a point.
fn out_num(_k: &str, v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 1e15 { serde_json::json!(v as i64) } else { serde_json::json!(v) }
}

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
    /// The soft paint tools' options and the chalk and charcoal tool's (`soft-paint.json`, `dry-media.json`).
    pub soft: fl_media::settings::SoftSettings,
    pub dry: fl_media::settings::DrySettings,
    /// The clone stamp's own brush and where it copies from (`clone-stamp.json`).
    pub clone_stamp: fl_dab::retouch::CloneSettings,
    /// The blur and sharpen brushes' own brushes and how strong each is, kept between launches (`blur-brush.json`, `sharpen-brush.json`).
    pub blur: fl_dab::retouch::AmountSettings,
    pub sharpen: fl_dab::retouch::AmountSettings,
    clone_file: Option<PathBuf>,
    /// The spot the clone stamp copies from, in art pixels (the window keeps it current, for the options to say), and a wish to forget it.
    pub clone_source: Option<(f64, f64)>,
    pub clone_forget: bool,
    /// The pixel tools' options (pencil size and shape, pixel perfect, eraser, shading, dither, spray).
    pub pixel: PixelOpts,
    /// The pixel brush in hand, as saved (`frameling.pixelBrush.v1`): the dab brush's own fields.
    pub brush: Value,
    /// What a new pick does on a pixel layer, and the wand's settings.
    pub select: crate::app::draw::pixel::select::SelectOpts,
    /// How many pixels are selected right now (the window keeps it current, for the Select options to say).
    pub sel_count: usize,
    brush_file: Option<PathBuf>,
    /// Moves when either changed, so the window copies them over.
    pub version: u64,
    file: Option<PathBuf>,
    media_files: Option<(PathBuf, PathBuf)>,
    /// What the file held, so fields this app does not own are written back as they were.
    kept: Value,
    save_pen: bool,
    /// Dashes, arrow heads and widths chosen since the window last looked: the picked shapes get them too.
    pub style_reqs: Vec<crate::app::draw::restyle::StyleReq>,
    /// What the Edit points and Width options asked for, and what the tools in hand show for them.
    pub gest_acts: Vec<crate::app::draw::gestures::GAct>,
    pub gest_info: crate::app::draw::gestures::Info,
    /// What the Transform tool shows: the box in numbers and whether something is open.
    pub xf_info: crate::app::draw::transform::Info,
    /// Mirror drawing: starts off every time, as today's does, so a mirror left on last week does not quietly double a stroke today.
    pub mirror: crate::app::draw::mirror::MirrorSettings,
    /// How strongly the magnetic lasso clings to an edge, 1 to 10 (today's `select.cling`).
    pub cling: f64,
}

impl ToolState {
    pub fn load() -> ToolState {
        let file = config_dir().map(|d| d.join("tools.json"));
        let kept = file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
        let brush_file = config_dir().map(|d| d.join("pixel_brush.json"));
        let saved = brush_file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).filter(Value::is_object);
        let media_files = config_dir().map(|d| (d.join("soft-paint.json"), d.join("dry-media.json")));
        let read = |p: Option<&PathBuf>| p.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
        let (soft, dry) = (fl_media::settings::clean_soft(&read(media_files.as_ref().map(|f| &f.0))), fl_media::settings::clean_dry(&read(media_files.as_ref().map(|f| &f.1))));
        let clone_file = config_dir().map(|d| d.join("clone-stamp.json"));
        let clone_stamp = fl_dab::retouch::CloneSettings::clean(&read(clone_file.as_ref()));
        let blur = fl_dab::retouch::AmountSettings::clean(fl_dab::retouch::RetouchKind::Blur, &read(config_dir().map(|d| d.join("blur-brush.json")).as_ref()));
        let sharpen = fl_dab::retouch::AmountSettings::clean(fl_dab::retouch::RetouchKind::Sharpen, &read(config_dir().map(|d| d.join("sharpen-brush.json")).as_ref()));
        ToolState { settings: ToolSettings::from_json(&kept), pen: pen_prefs::load(), fill: FillOptions::default(), pixel: PixelOpts::from_json(&kept), brush: saved.unwrap_or_else(|| starters::all().default_dab.clone()), select: Default::default(), sel_count: 0, brush_file, soft, dry, clone_stamp, clone_file, clone_source: None, clone_forget: false, version: 1, file, media_files, kept, save_pen: true, style_reqs: Vec::new(), gest_acts: Vec::new(), gest_info: Default::default(), mirror: Default::default(), cling: 5.0, xf_info: Default::default(), blur, sharpen }
    }

#[cfg(test)]
    /// Settings that are not saved (tests, pictures).
    pub fn unsaved() -> ToolState {
        ToolState { settings: ToolSettings::default(), pen: PenSettings::default(), fill: FillOptions::default(), pixel: PixelOpts::default(), brush: starters::all().default_dab.clone(), select: Default::default(), sel_count: 0, brush_file: None, soft: Default::default(), dry: Default::default(), clone_stamp: Default::default(), clone_file: None, clone_source: None, clone_forget: false, version: 1, file: None, media_files: None, kept: Value::Null, save_pen: false, style_reqs: Vec::new(), gest_acts: Vec::new(), gest_info: Default::default(), mirror: Default::default(), cling: 5.0, xf_info: Default::default(), blur: fl_dab::retouch::AmountSettings::start(fl_dab::retouch::RetouchKind::Blur), sharpen: fl_dab::retouch::AmountSettings::start(fl_dab::retouch::RetouchKind::Sharpen) }
    }

    /// What was remembered of the brush, colours, looping and onion skin (`remembered` in `tools.json`).
    pub fn remembered(&self) -> Value {
        self.kept.get("remembered").cloned().unwrap_or(Value::Null)
    }

    /// Keeps what the UI has to remember for the next launch; none forgets it all.
    pub fn set_remembered(&mut self, v: Option<Value>) {
        if self.kept.is_null() {
            self.kept = Value::Object(Default::default());
        }
        let Some(o) = self.kept.as_object_mut() else { return };
        match v {
            Some(v) => o.insert("remembered".into(), v),
            None => o.remove("remembered"),
        };
        if let Some(file) = &self.file {
            write_atomic(file, serde_json::to_string(&self.kept).unwrap_or_default().as_bytes());
        }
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

    /// A dash, arrow head or width chosen (in the options or by a command): it is kept for the next shapes, and asked of the picked ones
    /// too (`lineStyle.ts` `chooseDash`, `chooseWidth`, `chooseArrow`).
    pub fn choose_style(&mut self, req: crate::app::draw::restyle::StyleReq) {
        use crate::app::draw::restyle::StyleReq;
        let r = req.clone();
        self.set_settings(move |t| match r {
            StyleReq::Dash(w) => t.line_dash = w,
            StyleReq::Width(w) => t.line_width = w,
            StyleReq::Arrow { start: true, head } => t.arrow_start = head,
            StyleReq::Arrow { start: false, head } => t.arrow_end = head,
        });
        self.style_reqs.push(req);
    }

    pub fn set_cling(&mut self, v: f64) {
        let v = v.round().clamp(1.0, 10.0);
        if self.cling != v {
            self.cling = v;
            self.version += 1;
        }
    }

    pub fn set_mirror(&mut self, f: impl FnOnce(&mut crate::app::draw::mirror::MirrorSettings)) {
        let was = self.mirror;
        f(&mut self.mirror);
        if self.mirror != was {
            self.version += 1;
        }
    }

    /// A change to the soft paint tools' options, kept between launches.
    pub fn set_soft(&mut self, f: impl FnOnce(&mut fl_media::settings::SoftSettings)) {
        let was = self.soft.clone();
        f(&mut self.soft);
        if self.soft != was {
            self.version += 1;
            if let Some((p, _)) = &self.media_files {
                write_atomic(p, self.soft.to_json().to_string().as_bytes());
            }
        }
    }

    /// A change to the clone stamp's brush or where it copies from, kept between launches.
    pub fn set_clone(&mut self, f: impl FnOnce(&mut fl_dab::retouch::CloneSettings)) {
        let was = self.clone_stamp.clone();
        f(&mut self.clone_stamp);
        self.clone_stamp = fl_dab::retouch::CloneSettings::clean(&self.clone_stamp.to_json());
        if self.clone_stamp != was {
            self.version += 1;
            if let Some(p) = &self.clone_file {
                write_atomic(p, self.clone_stamp.to_json().to_string().as_bytes());
            }
        }
    }

    /// A change to the blur or the sharpen brush, kept between launches.
    pub fn set_amount(&mut self, kind: fl_dab::retouch::RetouchKind, f: impl FnOnce(&mut fl_dab::retouch::AmountSettings)) {
        let slot = if kind == fl_dab::retouch::RetouchKind::Sharpen { &mut self.sharpen } else { &mut self.blur };
        let was = slot.clone();
        f(slot);
        *slot = fl_dab::retouch::AmountSettings::clean(kind, &slot.to_json());
        if *slot != was {
            let json = slot.to_json().to_string();
            self.version += 1;
            if self.save_pen {
                if let Some(d) = config_dir() {
                    write_atomic(&d.join(format!("{}.json", kind.tool())), json.as_bytes());
                }
            }
        }
    }

    /// A change to the chalk and charcoal tool's options (the medium, the paper, each medium's own), kept between launches.
    pub fn set_dry(&mut self, f: impl FnOnce(&mut fl_media::settings::DrySettings)) {
        let was = self.dry.clone();
        f(&mut self.dry);
        if self.dry != was {
            self.version += 1;
            if let Some((_, p)) = &self.media_files {
                write_atomic(p, self.dry.to_json().to_string().as_bytes());
            }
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

    /// Uses a starter from the pixel brush list. A dab brush swaps the pixel brush in hand and leaves the tool alone (None); a soft paint tool or
    /// a dry medium puts its settings where that tool keeps them and says which tool to pick (`putSpec`, `specTool`).
    pub fn use_starter(&mut self, s: &starters::Starter) -> Option<&'static str> {
        match s.kind {
            starters::Kind::Dab => {
                self.set_brush(s.spec.clone());
                None
            }
            starters::Kind::Soft => {
                let k = s.spec["tool"].as_str().and_then(fl_media::soft::SoftKind::of)?;
                let (size, hardness, flow) = (s.spec["size"].as_f64()?, s.spec["hardness"].as_f64()?, s.spec["flow"].as_f64()?);
                self.set_soft(|st| st.set_tool(k, |o| (o.size, o.hardness, o.flow) = (size, hardness, flow)));
                Some(k.id())
            }
            starters::Kind::Dry => {
                let m = s.spec["medium"].as_str().and_then(fl_media::dry::medium_of)?;
                let (size, hardness, press) = (s.spec["size"].as_f64()?, s.spec["hardness"].as_f64()?, s.spec["press"].as_f64()?);
                // The grain is as it always was at the width the brush comes in, and grows and shrinks with the width from there.
                let grain_at = s.spec["grainAt"].as_f64().unwrap_or(size);
                let follow = s.spec["grainFollow"] != Value::Bool(false);
                self.set_dry(|d| {
                    d.medium = m.id;
                    d.set_tool(m.id, |o| {
                        (o.size, o.hardness, o.press) = (size, hardness, press);
                        o.grain_at = Some(grain_at);
                        o.grain_follow = follow;
                    });
                });
                Some("charcoal")
            }
        }
    }

    /// Puts a saved pixel brush where it lives: a dab swaps the pixel brush in hand (None: the tool stays), a soft paint tool or a stick puts its
    /// settings where that tool keeps them and says which tool it is (`putSpec`, `specTool`).
    pub fn use_spec(&mut self, spec: &Value) -> Option<&'static str> {
        match spec["kind"].as_str() {
            Some("soft") => {
                let k = spec["tool"].as_str().and_then(fl_media::soft::SoftKind::of)?;
                let (size, hardness, flow) = (spec["size"].as_f64()?, spec["hardness"].as_f64()?, spec["flow"].as_f64()?);
                self.set_soft(|st| st.set_tool(k, |o| (o.size, o.hardness, o.flow) = (size, hardness, flow)));
                Some(k.id())
            }
            Some("dry") => {
                let m = spec["medium"].as_str().and_then(fl_media::dry::medium_of)?;
                let (size, hardness, press) = (spec["size"].as_f64()?, spec["hardness"].as_f64()?, spec["press"].as_f64()?);
                // The grain is as it always was at the width the brush comes in, and grows and shrinks with the width from there.
                let grain_at = spec["grainAt"].as_f64().unwrap_or(size);
                let follow = spec["grainFollow"] != Value::Bool(false);
                self.set_dry(|d| {
                    d.medium = m.id;
                    d.set_tool(m.id, |o| {
                        (o.size, o.hardness, o.press) = (size, hardness, press);
                        o.grain_at = Some(grain_at);
                        o.grain_follow = follow;
                    });
                });
                Some("charcoal")
            }
            _ => {
                if spec["dab"].is_object() {
                    self.set_brush(crate::app::brush_import::library::as_brush_in_hand(&spec["dab"]));
                }
                None
            }
        }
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

    /// The Pen and tablet page changed the settings: the pen path takes them on the next frame, and they are kept.
    pub fn set_pen_settings(&mut self, next: PenSettings) {
        if self.pen == next {
            return;
        }
        self.pen = next;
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

    #[test]
    fn the_soft_and_dry_starters_set_their_own_tools_up() {
        let all = starters::all();
        assert_eq!(all.list.iter().filter(|b| b.kind != starters::Kind::Dab && ["Soft paint", "Dry media"].contains(&b.group.as_str())).count(), 9);
        assert_eq!(all.list.iter().filter(|b| b.kind != starters::Kind::Dab).count(), 14, "the fourteen soft and dry starters");
        let mut s = ToolState::unsaved();
        let air = all.list.iter().find(|b| b.id == "starter:px-airbrush").unwrap();
        assert_eq!(s.use_starter(air), Some("airbrush"));
        assert_eq!(all.matching_media("airbrush", &s.soft, &s.dry).map(|b| b.id.as_str()), Some("starter:px-airbrush"));
        let chalk = all.list.iter().find(|b| b.id == "starter:px-chalk").unwrap();
        assert_eq!(s.use_starter(chalk), Some("charcoal"));
        assert_eq!(s.dry.medium, fl_media::dry::DryId::Chalk);
        assert_eq!(all.matching_media("charcoal", &s.soft, &s.dry).map(|b| b.id.as_str()), Some("starter:px-chalk"));
        assert!(all.matching_media("pencil", &s.soft, &s.dry).is_none());
        let before = s.brush.clone();
        let pencil = all.list.iter().find(|b| b.id == "starter:px-pencil").unwrap();
        assert_eq!(s.use_starter(pencil), None);
        assert_ne!(s.brush, before);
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

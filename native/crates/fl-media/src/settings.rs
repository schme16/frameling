//! The options of the soft paint tools and the chalk and charcoal tool (`src/soft/settings.ts`, `src/dry/settings.ts`): one set per tool
//! or medium, and the cleaners that make anything saved safe to use.

use crate::dry::{medium_of, DryId, MEDIA};
use crate::soft::{SoftKind, SOFT_KINDS};
use fl_dab::paper::PaperKind;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn num(v: Option<&Value>, lo: f64, hi: f64, fallback: f64) -> f64 {
    match v.and_then(Value::as_f64) {
        Some(n) if n.is_finite() => n.clamp(lo, hi),
        _ => fallback,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoftOptions {
    /// Width in art pixels.
    pub size: f64,
    /// 0 (soft all the way in) to 1 (a hard edge). Smudge keeps a fixed soft edge.
    pub hardness: f64,
    /// 0.05 to 1. How much paint a pass lays down; for the highlighter and smudge, how strong it is.
    pub flow: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoftSettings {
    pub tools: BTreeMap<&'static str, SoftOptions>,
    /// The airbrush keeps building up while you hold still.
    pub hold_builds: bool,
}

pub const SOFT_SIZE: (f64, f64) = (1.0, 120.0);
pub const FLOW_RANGE: (f64, f64) = (0.05, 1.0);

fn soft_default(k: SoftKind) -> SoftOptions {
    let (size, hardness, flow) = match k {
        SoftKind::Airbrush => (28.0, 0.0, 0.3),
        SoftKind::SoftBrush => (16.0, 0.5, 1.0),
        SoftKind::SoftEraser => (16.0, 0.3, 1.0),
        SoftKind::Highlighter => (20.0, 0.9, 0.8),
        SoftKind::Smudge => (16.0, 0.3, 0.6),
    };
    SoftOptions { size, hardness, flow }
}

impl Default for SoftSettings {
    fn default() -> SoftSettings {
        clean_soft(&Value::Null)
    }
}

impl SoftSettings {
    pub fn tool(&self, k: SoftKind) -> SoftOptions {
        self.tools.get(k.id()).copied().unwrap_or_else(|| soft_default(k))
    }
    pub fn set_tool(&mut self, k: SoftKind, f: impl FnOnce(&mut SoftOptions)) {
        let mut o = self.tool(k);
        f(&mut o);
        self.tools.insert(k.id(), clean_soft_options(k, &json!({"size": o.size, "hardness": o.hardness, "flow": o.flow})));
    }
    pub fn to_json(&self) -> Value {
        let tools: serde_json::Map<String, Value> = SOFT_KINDS.iter().map(|k| (k.id().to_string(), json!({"size": self.tool(*k).size, "hardness": self.tool(*k).hardness, "flow": self.tool(*k).flow}))).collect();
        json!({"tools": tools, "holdBuilds": self.hold_builds})
    }
}

fn clean_soft_options(k: SoftKind, s: &Value) -> SoftOptions {
    let d = soft_default(k);
    SoftOptions {
        size: crate::js_round(num(s.get("size"), SOFT_SIZE.0, SOFT_SIZE.1, d.size)),
        hardness: num(s.get("hardness"), 0.0, 1.0, d.hardness),
        flow: num(s.get("flow"), FLOW_RANGE.0, FLOW_RANGE.1, d.flow),
    }
}

/// Saved settings made safe: anything missing or odd takes its default (`cleanSoft`).
pub fn clean_soft(raw: &Value) -> SoftSettings {
    let tools = SOFT_KINDS.iter().map(|k| (k.id(), clean_soft_options(*k, raw.get("tools").and_then(|t| t.get(k.id())).unwrap_or(&Value::Null)))).collect();
    SoftSettings { tools, hold_builds: raw.get("holdBuilds").and_then(Value::as_bool).unwrap_or(true) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DryOptions {
    /// Width in art pixels.
    pub size: f64,
    /// 0 (soft all the way in) to 1 (a hard edge).
    pub hardness: f64,
    /// 0.05 to 1. How hard you press, for a mouse; with a pen, the pen's pressure scales it.
    pub press: f64,
    /// The width the paper's grain is as it comes: a stick's grain grows and shrinks with its width from there, as chalk's does on a
    /// vector line. Left out, it is the medium's own width.
    pub grain_at: Option<f64>,
    /// Whether the grain grows and shrinks with the width at all. Off keeps it one size, as it was before it learned to follow. Only
    /// this app writes it (as `grainFollow`); left out it is on.
    pub grain_follow: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DrySettings {
    pub medium: DryId,
    pub paper: PaperKind,
    pub tools: BTreeMap<&'static str, DryOptions>,
}

pub const DRY_SIZE: (f64, f64) = (1.0, 80.0);
pub const PRESS_RANGE: (f64, f64) = (0.05, 1.0);

fn dry_default(m: &crate::dry::Medium) -> DryOptions {
    DryOptions { size: m.size, hardness: m.hardness, press: m.press, grain_at: None, grain_follow: true }
}

fn clean_dry_options(m: &crate::dry::Medium, s: &Value) -> DryOptions {
    let d = dry_default(m);
    DryOptions {
        size: crate::js_round(num(s.get("size"), DRY_SIZE.0, DRY_SIZE.1, d.size)),
        hardness: num(s.get("hardness"), 0.0, 1.0, d.hardness),
        press: num(s.get("press"), PRESS_RANGE.0, PRESS_RANGE.1, d.press),
        grain_at: s.get("grainAt").and_then(Value::as_f64).filter(|v| v.is_finite()).map(|v| v.clamp(1.0, 500.0)),
        grain_follow: s.get("grainFollow") != Some(&Value::Bool(false)),
    }
}

fn dry_options_json(o: &DryOptions) -> Value {
    let mut v = json!({"size": o.size, "hardness": o.hardness, "press": o.press});
    if let Some(a) = o.grain_at {
        v["grainAt"] = json!(a);
    }
    if !o.grain_follow {
        v["grainFollow"] = json!(false);
    }
    v
}

impl Default for DrySettings {
    fn default() -> DrySettings {
        clean_dry(&Value::Null)
    }
}

impl DrySettings {
    pub fn tool(&self, id: DryId) -> DryOptions {
        let m = crate::dry::medium_info(id);
        self.tools.get(m.name).copied().unwrap_or_else(|| dry_default(&m))
    }
    pub fn set_tool(&mut self, id: DryId, f: impl FnOnce(&mut DryOptions)) {
        let m = crate::dry::medium_info(id);
        let mut o = self.tool(id);
        f(&mut o);
        self.tools.insert(m.name, clean_dry_options(&m, &dry_options_json(&o)));
    }
    pub fn to_json(&self) -> Value {
        let tools: serde_json::Map<String, Value> = MEDIA.iter().map(|m| (m.name.to_string(), dry_options_json(&self.tool(m.id)))).collect();
        json!({"medium": crate::dry::medium_info(self.medium).name, "paper": self.paper.name(), "tools": tools})
    }
}

/// Saved settings made safe (`cleanDry`).
pub fn clean_dry(raw: &Value) -> DrySettings {
    let tools = MEDIA.iter().map(|m| (m.name, clean_dry_options(m, raw.get("tools").and_then(|t| t.get(m.name)).unwrap_or(&Value::Null)))).collect();
    DrySettings {
        medium: raw.get("medium").and_then(Value::as_str).and_then(medium_of).map(|m| m.id).unwrap_or(DryId::CompressedCharcoal),
        paper: PaperKind::parse(raw.get("paper")).unwrap_or(PaperKind::Medium),
        tools,
    }
}

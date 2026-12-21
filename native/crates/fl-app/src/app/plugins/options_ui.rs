//! The controls for what a plugin described (`OptionField` in `PluginExportDialog.tsx`, `Setting` in `PluginShapePanel.tsx`): a number, a choice, a
//! switch or a text box, drawn by Frameling in its own style. Used by the Export with a plugin window and by the plugin shape's settings.

use std::collections::HashMap;

use egui::{Id, Ui};
use serde_json::{json, Value};

use crate::app::files::ui;
use crate::app::prefs::widgets::{Change, Control, Cx, Opt};

/// When a typed number or word counts as the person's answer.
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    /// With every change (the Export window reads them when you press Export).
    Live,
    /// When Enter is pressed or the box is left, so typing "12" is one step, not two (a shape's settings).
    OnLeave,
}

/// The words a value is shown as in a box: a whole number without a ".0".
fn shown(v: &Value) -> String {
    match v {
        Value::Number(_) => fl_plugins::js::string_of(v),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

/// A drop-down list of `(value, label)` pairs, `w` wide. Gives the value picked.
pub fn select(ui: &mut Ui, cx: &mut Cx, id: Id, options: &[(String, String)], value: &str, w: f32, enabled: bool) -> Option<String> {
    let c = Control::Select { options: options.iter().map(|(v, l)| Opt::new(v, l)).collect(), value: value.to_string(), max: w, min: 0.0 };
    let size = c.size(ui, cx);
    let (r, _) = ui.allocate_exact_size(egui::vec2(w.max(size.x), size.y), egui::Sense::hover());
    match crate::app::prefs::widgets::control(ui, cx, id, r, &c, enabled) {
        Some(Change::Select(v)) => Some(v),
        _ => None,
    }
}

/// One control for one option. `key` keeps what is half typed (by option, so another shape starts afresh). Gives the new value when the person
/// changed it.
pub fn field(ui: &mut Ui, cx: &mut Cx, key: &str, o: &Value, value: &Value, drafts: &mut HashMap<String, String>, mode: Mode, width: f32) -> Option<Value> {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let oid = o["id"].as_str().unwrap_or("");
    let label = o["label"].as_str().unwrap_or(oid);
    let eid = Id::unique(("plugin-option", key, oid));
    let mut out = None;
    match o["type"].as_str().unwrap_or("") {
        "choice" => {
            ui::words(ui, label, 700, m.fs, pal.text, look, width);
            ui::gap(ui, 4.0);
            let options: Vec<(String, String)> = o["choices"].as_array().map(|a| a.iter().map(|c| (c["value"].as_str().unwrap_or("").to_string(), c["label"].as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
            if let Some(v) = select(ui, cx, eid, &options, value.as_str().unwrap_or(""), width, true) {
                out = Some(json!(v));
            }
        }
        "switch" => {
            let mut on = value.as_bool().unwrap_or(false);
            if ui::tick(ui, cx, eid, &mut on, label, 400, pal.text, m.fs) {
                out = Some(json!(on));
            }
        }
        t @ ("number" | "text") => {
            ui::words(ui, label, 700, m.fs, pal.text, look, width);
            ui::gap(ui, 4.0);
            let draft = drafts.entry(format!("{key}:{oid}")).or_insert_with(|| shown(value));
            let resp = ui::input(ui, cx, eid, draft, width.min(260.0), "");
            let maxlen = o["maxLength"].as_u64().unwrap_or(100) as usize;
            if t == "text" && draft.chars().count() > maxlen {
                *draft = draft.chars().take(maxlen).collect();
            }
            let leave = resp.lost_focus() && (ui.input(|i| i.key_pressed(egui::Key::Enter)) || crate::app::controls::away_keeps());
            if resp.lost_focus() && !leave && mode == Mode::OnLeave {
                *draft = shown(value);
            }
            if (mode == Mode::Live && resp.changed()) || (mode == Mode::OnLeave && leave) {
                if t == "number" {
                    match draft.trim().parse::<f64>() {
                        Ok(n) if n.is_finite() => {
                            if json!(n) != *value || mode == Mode::Live {
                                out = Some(fl_plugins::js::num(n));
                            }
                        }
                        _ => {
                            if mode == Mode::OnLeave {
                                *draft = shown(value);
                            }
                        }
                    }
                } else if *draft != shown(value) {
                    out = Some(json!(draft.clone()));
                }
            }
        }
        _ => {}
    }
    if let Some(h) = o.get("hint").and_then(Value::as_str) {
        ui::words(ui, h, 400, m.fs - 1.0, pal.faint, look, width);
    }
    ui::gap(ui, 10.0);
    out
}

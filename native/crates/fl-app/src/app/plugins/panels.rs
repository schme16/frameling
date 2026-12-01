//! A plugin's panel (`src/plugins/PluginPanel.tsx`): a tree of known parts (text, buttons, sliders...) drawn by Frameling, never by the plugin.
//! Each one is a small window you open from its command; pressing or changing a part tells the plugin.

use std::rc::Rc;

use egui::{Context, Id};
use serde_json::{json, Value};

use super::Plugins;
use crate::app::shell::Shell;

/// Draws one node and says what the person did: the part's id and its new value.
fn node(ui: &mut egui::Ui, n: &mut Value, pal: &crate::app::shell::theme::Palette, did: &mut Option<(String, Value)>) {
    let kind = n["type"].as_str().unwrap_or("").to_string();
    let id = n["id"].as_str().unwrap_or("").to_string();
    let label = n["label"].as_str().unwrap_or("").to_string();
    match kind.as_str() {
        "column" | "row" => {
            let list: Vec<usize> = (0..n["children"].as_array().map_or(0, Vec::len)).collect();
            let draw = |ui: &mut egui::Ui| {
                for i in list.iter().copied() {
                    node(ui, &mut n["children"][i], pal, did);
                }
            };
            if kind == "row" {
                ui.horizontal_wrapped(draw);
            } else {
                ui.vertical(draw);
            }
        }
        "text" => {
            let text = n["text"].as_str().unwrap_or("");
            let rt = egui::RichText::new(text);
            let rt = match n["style"].as_str() {
                Some("title") => rt.strong().size(15.0).color(pal.text),
                Some("muted") => rt.color(pal.faint),
                _ => rt.color(pal.text),
            };
            ui.label(rt);
        }
        "divider" => {
            ui.separator();
        }
        "button" => {
            let b = egui::Button::new(egui::RichText::new(&label).color(if n["primary"] == true { pal.chosen_fg } else { pal.text }));
            let b = if n["primary"] == true { b.fill(pal.chosen_bg) } else { b };
            if ui.add(b).clicked() {
                *did = Some((id, Value::Null));
            }
        }
        "checkbox" => {
            let mut v = n["value"].as_bool().unwrap_or(false);
            if ui.checkbox(&mut v, &label).changed() {
                n["value"] = json!(v);
                *did = Some((id, json!(v)));
            }
        }
        "slider" => {
            let (min, max, step) = (n["min"].as_f64().unwrap_or(0.0), n["max"].as_f64().unwrap_or(100.0), n["step"].as_f64().unwrap_or(1.0));
            let mut v = n["value"].as_f64().unwrap_or(min);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&label).color(pal.text));
                let mut s = egui::Slider::new(&mut v, min..=max.max(min + f64::EPSILON));
                if step > 0.0 {
                    s = s.step_by(step);
                }
                if ui.add(s).changed() {
                    n["value"] = fl_plugins::js::num(v);
                    *did = Some((id.clone(), fl_plugins::js::num(v)));
                }
            });
        }
        "number" => {
            let mut v = n["value"].as_f64().unwrap_or(0.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&label).color(pal.text));
                let mut d = egui::DragValue::new(&mut v).speed(n["step"].as_f64().unwrap_or(1.0));
                if let (Some(a), Some(b)) = (n["min"].as_f64(), n["max"].as_f64()) {
                    d = d.range(a..=b);
                }
                if ui.add(d).changed() {
                    n["value"] = fl_plugins::js::num(v);
                    *did = Some((id.clone(), fl_plugins::js::num(v)));
                }
            });
        }
        "text-input" => {
            let mut v = n["value"].as_str().unwrap_or("").to_string();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&label).color(pal.text));
                if ui.text_edit_singleline(&mut v).changed() {
                    n["value"] = json!(v);
                    *did = Some((id.clone(), json!(v)));
                }
            });
        }
        "select" => {
            let cur = n["value"].as_str().unwrap_or("").to_string();
            let options: Vec<(String, String)> = n["options"].as_array().map(|a| a.iter().map(|o| (o["value"].as_str().unwrap_or("").to_string(), o["label"].as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&label).color(pal.text));
                let shown = options.iter().find(|o| o.0 == cur).map(|o| o.1.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt(("plugin-select", &id)).selected_text(shown).show_ui(ui, |ui| {
                    for (v, l) in &options {
                        if ui.selectable_label(*v == cur, l).clicked() {
                            n["value"] = json!(v);
                            *did = Some((id.clone(), json!(v)));
                        }
                    }
                });
            });
        }
        "color" => {
            let hex = n["value"].as_str().unwrap_or("#000000").to_string();
            let mut c = parse_hex(&hex);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&label).color(pal.text));
                if ui.color_edit_button_srgb(&mut c).changed() {
                    let h = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
                    n["value"] = json!(h);
                    *did = Some((id.clone(), json!(h)));
                }
            });
        }
        _ => {}
    }
}

fn parse_hex(h: &str) -> [u8; 3] {
    let b = h.trim_start_matches('#');
    let n = |i: usize| u8::from_str_radix(b.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    [n(0), n(2), n(4)]
}

pub fn show(p: &Rc<Plugins>, ctx: &Context, shell: &mut Shell) {
    let (pal, look) = (shell.palette().clone(), shell.look());
    let m = look.metrics();
    let mut did: Vec<(String, String, String, Value)> = Vec::new();
    let mut closed: Vec<String> = Vec::new();
    {
        let mut panels = p.shared.panels.borrow_mut();
        for (i, pan) in panels.iter_mut().enumerate() {
            if !pan.open {
                continue;
            }
            let mut open = true;
            egui::Window::new(egui::RichText::new(&pan.title).strong().color(pal.text))
                .id(Id::unique(("plugin-panel", &pan.full_id)))
                .open(&mut open)
                .default_pos(egui::pos2(ctx.content_rect().right() - 340.0, 80.0 + i as f32 * 30.0))
                .default_width(300.0)
                .frame(egui::Frame::new().fill(pal.panel).stroke(egui::Stroke::new(1.0, pal.line)).corner_radius(egui::CornerRadius::same(m.radius as u8)).inner_margin(egui::Margin::same(12)).shadow(pal.shadow.egui()))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    let mut d = None;
                    node(ui, &mut pan.tree, &pal, &mut d);
                    if let Some((id, v)) = d {
                        did.push((pan.plugin_id.clone(), pan.local_id.clone(), id, v));
                    }
                });
            if !open {
                closed.push(pan.full_id.clone());
            }
        }
        for c in closed {
            if let Some(pan) = panels.iter_mut().find(|x| x.full_id == c) {
                pan.open = false;
            }
        }
    }
    for (pid, local, id, v) in did {
        if let Some(rt) = p.mgr.borrow_mut().runtimes.get_mut(&pid) {
            rt.panel_event(&local, &id, v);
        }
    }
}

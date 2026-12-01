//! The two windows of lip sync: Auto lip sync's question when there is more than one sound or mouth (`Picker` in `commands.tsx`), and
//! "Name the frames of a symbol" (`NameFrames.tsx`), which is what makes a symbol a mouth.

use egui::{pos2, vec2, Context, Id, Key, Modifiers, Rect, Sense, Ui};
use fl_doc::store::UpdateOpts;
use fl_lipsync::apply::mouth_layers;
use fl_lipsync::chart::CHART;
use serde_json::Value;

use super::LipSync;
use crate::app::files::ui;
use crate::app::prefs::widgets::{cr, Cx};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{select, select_height, Select};
use crate::app::shell::Shell;

/// What the question is set to.
pub struct Picker {
    pub clip_id: String,
    pub layer_id: String,
    pub text: String,
}

/// Name the frames: which symbol, and the name typed for each frame.
pub struct Names {
    pub symbol: String,
    pub names: Vec<String>,
}

pub enum Dialog {
    Picker(Picker),
    Names(Names),
}

/// The labels to save for a symbol: trailing blanks dropped, nothing at all when every name is empty.
pub fn clean_labels(labels: &[String]) -> Option<Vec<String>> {
    let mut out: Vec<String> = labels.iter().map(|l| fl_format::load::js::trim(l).to_string()).collect();
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    if out.is_empty() { None } else { Some(out) }
}

fn names_for(doc: &Value, symbol: &str) -> Vec<String> {
    let n = fl_doc::symbols::symbol_content(doc, symbol).map(|c| c.length as usize).unwrap_or(1).max(1);
    let labels = doc["symbols"][symbol]["frameLabels"].as_array();
    (0..n).map(|i| labels.and_then(|l| l.get(i)).and_then(Value::as_str).unwrap_or("").to_string()).collect()
}

/// Opens "Name the frames of a symbol", or says why there is nothing to name.
pub fn open_name_frames(lip: &LipSync) {
    let (doc, picked) = {
        let Ok(st) = lip.store.try_borrow() else { return };
        let first = crate::app::draw::clip::selected_shapes(&st).iter().find(|s| s["type"] == "instance").and_then(|s| s["symbolId"].as_str().map(String::from));
        (st.doc().clone(), first)
    };
    let ids: Vec<String> = doc.get("symbols").and_then(Value::as_object).map(|o| o.keys().cloned().collect()).unwrap_or_default();
    if ids.is_empty() {
        lip.hub.warn("There are no symbols yet. Draw a mouth, select it and press F8 to make a symbol, give it one frame per mouth, then name the frames.");
        return;
    }
    let symbol = picked.filter(|p| ids.contains(p)).unwrap_or_else(|| ids[0].clone());
    let names = names_for(&doc, &symbol);
    *lip.dialog.borrow_mut() = Some(Dialog::Names(Names { symbol, names }));
}

enum Do {
    Close,
    Go,
    Save,
    ChartNames,
}

impl LipSync {
    /// Draws the open window, if any, and does what it was asked.
    pub fn show(&self, ctx: &Context, shell: &mut Shell) {
        let Some(mut dialog) = self.dialog.borrow_mut().take() else { return };
        let (pal, look) = (shell.palette().clone(), shell.look());
        let doc = match self.store.try_borrow() {
            Ok(s) => s.doc().clone(),
            Err(_) => {
                *self.dialog.borrow_mut() = Some(dialog);
                return;
            }
        };
        let mut act: Option<Do> = None;
        let id = match dialog {
            Dialog::Picker(_) => "lipsync-picker",
            Dialog::Names(_) => "lipsync-names",
        };
        ui::raise(ctx, id);
        if ui::backdrop(ctx, &pal, id) || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            act = Some(Do::Close);
        }
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        match &mut dialog {
            Dialog::Picker(p) => {
                ui::window(ctx, &mut cx, id, 440.0, true, |ui, cx| picker_body(ui, cx, p, &doc, &mut act));
            }
            Dialog::Names(n) => {
                ui::window(ctx, &mut cx, id, 520.0, true, |ui, cx| names_body(ui, cx, n, &doc, &mut act));
            }
        }
        let mut keep = true;
        match (act, &dialog) {
            (None, _) => {}
            (Some(Do::Close), _) => keep = false,
            (Some(Do::Go), Dialog::Picker(p)) => {
                self.typed.borrow_mut().insert(p.clip_id.clone(), p.text.clone());
                self.go(&p.clip_id, &p.layer_id, &p.text);
                keep = false;
            }
            (Some(Do::ChartNames), Dialog::Names(n)) => {
                let len = n.names.len();
                if let Dialog::Names(n) = &mut dialog {
                    n.names = (0..len).map(|i| CHART.get(i).map(|m| m.label.to_string()).unwrap_or_default()).collect();
                }
            }
            (Some(Do::Save), Dialog::Names(n)) => {
                let (symbol, labels) = (n.symbol.clone(), clean_labels(&n.names));
                let had = labels.is_some();
                if let Ok(mut st) = self.store.try_borrow_mut() {
                    let l2 = labels.clone();
                    st.update(
                        "Name symbol frames",
                        move |d| {
                            if d.get(&fl_doc::path!["symbols", symbol.as_str()]).is_none() {
                                return;
                            }
                            if let Some(def) = d.at(&fl_doc::path!["symbols", symbol.as_str()]) {
                                match l2 {
                                    Some(l) => def["frameLabels"] = Value::Array(l.into_iter().map(Value::String).collect()),
                                    None => {
                                        def.as_object_mut().map(|o| o.shift_remove("frameLabels"));
                                    }
                                }
                            }
                        },
                        UpdateOpts::default(),
                    );
                }
                self.hub.say(if had { "Frames named. If this symbol is on a layer, Auto lip sync can use it now." } else { "Frame names cleared." });
                keep = false;
            }
            _ => {}
        }
        if keep {
            *self.dialog.borrow_mut() = Some(dialog);
        }
    }
}

fn field_label(ui: &mut Ui, cx: &Cx, text: &str, width: f32) {
    ui::words(ui, text, 700, cx.look.metrics().fs_small + 1.0, cx.pal.text, cx.look, width);
    ui::gap(ui, 4.0);
}

fn dropdown(ui: &mut Ui, cx: &Cx, id: &str, labels: &[String], selected: usize, width: f32) -> Option<usize> {
    let h = select_height(cx.look);
    let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    select(ui, cx.look, cx.pal, &Select { id: Id::unique(("lipsync-select", id)), labels: &refs, selected, enabled: !labels.is_empty() }, r)
}

fn picker_body(ui: &mut Ui, cx: &mut Cx, p: &mut Picker, doc: &Value, act: &mut Option<Do>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = 440.0 - 44.0;
    let clips: Vec<(String, String)> = fl_doc::jv::list(doc, "audio").iter().map(|c| (c["id"].as_str().unwrap_or("").to_string(), c["name"].as_str().unwrap_or("Sound").to_string())).collect();
    let layers: Vec<(String, String)> = mouth_layers(doc).iter().map(|l| (l["id"].as_str().unwrap_or("").to_string(), l["name"].as_str().unwrap_or("Layer").to_string())).collect();
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Lip sync", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 12.0);
        field_label(ui, cx, "Which sound should the mouth follow?", inner);
        let labels: Vec<String> = clips.iter().map(|c| c.1.clone()).collect();
        let at = clips.iter().position(|c| c.0 == p.clip_id).unwrap_or(0);
        if let Some(i) = dropdown(ui, cx, "sound", &labels, at, inner) {
            p.clip_id = clips[i].0.clone();
        }
        ui::gap(ui, 12.0);
        field_label(ui, cx, "Which layer has the mouth?", inner);
        let labels: Vec<String> = layers.iter().map(|c| c.1.clone()).collect();
        let at = layers.iter().position(|c| c.0 == p.layer_id).unwrap_or(0);
        if let Some(i) = dropdown(ui, cx, "layer", &labels, at, inner) {
            p.layer_id = layers[i].0.clone();
        }
        ui::gap(ui, 12.0);
        field_label(ui, cx, "What do they say? (optional)", inner);
        let (r, _) = ui.allocate_exact_size(vec2(inner, 60.0), Sense::hover());
        ui.painter().rect_filled(r, cr(m.radius_small), pal.bg);
        let te = egui::TextEdit::multiline(&mut p.text)
            .id(Id::unique("lipsync-say"))
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .desired_rows(2)
            .font(font(look, 400, m.fs))
            .text_color(pal.text)
            .hint_text(egui::RichText::new("Type the words here and the mouths line up with them more exactly.").color(pal.faint));
        let resp = ui.put(Rect::from_min_max(pos2(r.left() + 10.0, r.top() + 8.0), pos2(r.right() - 10.0, r.bottom() - 6.0)), te);
        ui.painter().rect_stroke(r, cr(m.radius_small), egui::Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
        if resp.has_focus() {
            ui.painter().rect_stroke(r, cr(m.radius_small), egui::Stroke::new(2.0, pal.focus), egui::StrokeKind::Outside);
        }
        ui::gap(ui, 12.0);
        ui::words(ui, "Frameling listens to the sound and puts a mouth on each frame. It replaces the mouth keys under the sound, and you can undo it in one step.", 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 6.0);
    });
    ui::line(ui, &pal, 440.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            if ui::io_btn(ui, cx, Id::unique("lipsync-go"), "Lip sync it", true, false) && !clips.is_empty() && !layers.is_empty() {
                *act = Some(Do::Go);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("lipsync-cancel"), "Cancel", false, false) {
                *act = Some(Do::Close);
            }
        });
    });
}

fn names_body(ui: &mut Ui, cx: &mut Cx, n: &mut Names, doc: &Value, act: &mut Option<Do>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = 520.0 - 44.0;
    let symbols: Vec<(String, String)> = doc.get("symbols").and_then(Value::as_object).map(|o| o.iter().map(|(k, v)| (k.clone(), v["name"].as_str().unwrap_or("Symbol").to_string())).collect()).unwrap_or_default();
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Name the frames of a symbol", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 12.0);
        field_label(ui, cx, "Symbol", inner);
        let labels: Vec<String> = symbols.iter().map(|s| s.1.clone()).collect();
        let at = symbols.iter().position(|s| s.0 == n.symbol).unwrap_or(0);
        if let Some(i) = dropdown(ui, cx, "symbol", &labels, at, inner) {
            n.symbol = symbols[i].0.clone();
            n.names = names_for(doc, &n.symbol);
        }
        ui::gap(ui, 10.0);
        let chart = CHART.iter().map(|c| c.label).collect::<Vec<_>>().join(", ");
        ui::words(ui, &format!("Give each frame the name of the mouth it shows: {chart}. Capital letters and spaces don't matter."), 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 10.0);
        egui::ScrollArea::vertical().max_height(260.0).id_salt("lipsync-names-scroll").show(ui, |ui| {
            ui.set_width(inner);
            let col = (inner - 12.0) / 2.0;
            let count = n.names.len();
            let rows = count.div_ceil(2);
            for row in 0..rows {
                let (r, _) = ui.allocate_exact_size(vec2(inner, m.control_h + 2.0), Sense::hover());
                for c in 0..2 {
                    let i = row * 2 + c;
                    if i >= count {
                        continue;
                    }
                    let x0 = r.left() + c as f32 * (col + 12.0);
                    let num = ui.painter().layout_no_wrap(format!("{}", i + 1), font(look, 400, m.fs_small), pal.muted);
                    ui.painter().galley(pos2(x0 + 18.0 - num.size().x, r.center().y - num.size().y / 2.0), num, egui::Color32::PLACEHOLDER);
                    let box_r = Rect::from_min_max(pos2(x0 + 24.0, r.top()), pos2(x0 + col, r.bottom()));
                    ui.painter().rect_filled(box_r, cr(m.radius_small), pal.panel_2);
                    let hint = CHART.get(i).map(|m| m.label).unwrap_or("");
                    let te = egui::TextEdit::singleline(&mut n.names[i])
                        .id(Id::unique(("lipsync-name", i)))
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .font(font(look, 400, m.fs))
                        .text_color(pal.text)
                        .align(egui::Align2::LEFT_CENTER)
                        .hint_text(egui::RichText::new(hint).color(pal.faint));
                    let resp = ui.put(Rect::from_min_max(pos2(box_r.left() + 8.0, box_r.top() + 1.0), pos2(box_r.right() - 8.0, box_r.bottom() - 1.0)), te);
                    ui.painter().rect_stroke(box_r, cr(m.radius_small), egui::Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
                    if resp.has_focus() {
                        ui.painter().rect_stroke(box_r, cr(m.radius_small), egui::Stroke::new(2.0, pal.focus), egui::StrokeKind::Outside);
                    }
                }
                ui::gap(ui, 6.0);
            }
        });
        ui::gap(ui, 6.0);
    });
    ui::line(ui, &pal, 520.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            if ui::io_btn(ui, cx, Id::unique("lipsync-names-save"), "Save names", true, false) {
                *act = Some(Do::Save);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("lipsync-names-cancel"), "Cancel", false, false) {
                *act = Some(Do::Close);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("lipsync-names-chart"), "Use the chart names", false, false) {
                *act = Some(Do::ChartNames);
            }
        });
    });
}

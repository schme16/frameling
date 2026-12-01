//! The Lip sync panel (`src/lipsync/LipSyncPanel.tsx`, `lipsync.css`): the mouth on each frame around the playhead as a strip, and a
//! button for every mouth to change it by hand.

use std::rc::Rc;

use egui::{pos2, vec2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::store::{UiPatch, UpdateOpts};
use fl_lipsync::apply::{layer_labels, layer_mouth_symbol, mouth_frame_at, mouth_layers, pick_mouth_layer, set_mouth_at};
use fl_lipsync::chart::{mouth_for_label, mouth_info, norm_label};
use serde_json::Value;

use super::thumbs::Thumbs;
use super::LipSync;
use crate::app::ask::Request;
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout_fit, themed_scroll, with_alpha};
use crate::app::timeline::style::mix;

const PAD: f32 = 10.0;
const REACH: i64 = 5;

/// A colour for each mouth frame, spread round the wheel so neighbours differ.
pub fn mouth_hue(index: usize) -> f32 {
    ((index * 47 + 12) % 360) as f32
}

/// The short text on a strip cell: "A I" is "AI", "M B P" is "MBP", a long name is cut short.
pub fn short_label(label: &str) -> String {
    let n: String = label.split_whitespace().collect();
    n.chars().take(3).collect()
}

/// `hsl(h 70% 60%)`-style colour.
pub fn hsl(h: f32, s: f32, l: f32) -> Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let q = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(q(r), q(g), q(b))
}

pub struct LipSyncPanel {
    lip: Rc<LipSync>,
    thumbs: Thumbs,
    /// The mouth layer picked from the list when there is more than one.
    chosen: Option<String>,
    height: f32,
}

impl LipSyncPanel {
    pub fn new(lip: Rc<LipSync>) -> LipSyncPanel {
        LipSyncPanel { lip, thumbs: Thumbs::default(), chosen: None, height: 360.0 }
    }
}

impl Panel for LipSyncPanel {
    fn id(&self) -> &str {
        "lipsync"
    }
    fn title(&self) -> &str {
        "Lip sync"
    }
    fn icon(&self) -> &str {
        "mouth"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let before = self.height;
        let mut used = 0.0;
        themed_scroll(ui, &pal, "lipsync-panel-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                self.body(ui, cx);
            });
            used = ui.min_rect().bottom() - top;
        });
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
    }
}

impl LipSyncPanel {
    fn body(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let (pal, look) = (cx.pal.clone(), cx.look);
        let skin = Skin::new(&pal, look);
        let m = look.metrics();
        let w = ui.available_width();
        ui.spacing_mut().item_spacing = vec2(0.0, 8.0);
        let st = cx.store.borrow();
        let doc = st.doc().clone();
        let (frame, active, version) = (st.ui().frame, st.ui().active_layer_id.clone(), st.doc_version);
        if doc.get("editing").and_then(Value::as_array).is_some_and(|e| !e.is_empty()) {
            drop(st);
            plain(ui, "Press Done at the top of the canvas to go back to the scene, then lip sync.", pal.muted, look, w);
            return;
        }
        let layers = mouth_layers(&doc);
        if layers.is_empty() {
            drop(st);
            self.empty(ui, cx, skin, w);
            return;
        }
        let layer = layers.iter().find(|l| l["id"].as_str() == self.chosen.as_deref()).copied().or_else(|| pick_mouth_layer(&doc, active.as_deref())).expect("there is a mouth layer").clone();
        let labels = layer_labels(&doc, &layer);
        let mouth_id = layer_mouth_symbol(&doc, &layer);
        let length = doc["length"].as_f64().unwrap_or(1.0);
        let here = mouth_frame_at(&doc, &layer, frame);
        let has_sound = doc.get("audio").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
        let layer_id = layer["id"].as_str().unwrap_or("").to_string();
        let blobs_ctx = ui.ctx().clone();
        // Draw the pictures (made here while the store is borrowed for reading).
        let thumbs: Vec<Option<egui::TextureHandle>> = match &mouth_id {
            Some(sym) => (0..labels.len()).map(|i| if norm_label(&labels[i]).is_empty() { None } else { self.thumbs.get(&blobs_ctx, &doc, &st.blobs, version, sym, i, 40.0) }).collect(),
            None => vec![None; labels.len()],
        };
        drop(st);

        // The head: which mouth layer, and Auto lip sync.
        let mut go_auto = false;
        ui.horizontal(|ui| {
            if layers.len() > 1 {
                let names: Vec<String> = layers.iter().map(|l| l["name"].as_str().unwrap_or("Layer").to_string()).collect();
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                let at = layers.iter().position(|l| l["id"] == layer_id.as_str()).unwrap_or(0);
                let sw = crate::app::shell::widgets::select_width(ui.painter(), look, &refs, (w - 130.0).max(80.0));
                let (r, _) = ui.allocate_exact_size(vec2(sw, crate::app::shell::widgets::select_height(look)), Sense::hover());
                if let Some(i) = crate::app::shell::widgets::select(ui, look, &pal, &crate::app::shell::widgets::Select { id: Id::unique("lipsync-layer"), labels: &refs, selected: at, enabled: true }, r) {
                    self.chosen = Some(layers[i]["id"].as_str().unwrap_or("").to_string());
                }
            } else {
                let auto_w = ui.painter().layout_no_wrap("Auto lip sync".to_string(), font(look, 600, m.fs), pal.text).size().x + 22.0;
                let g = layout_fit(ui.painter(), layer["name"].as_str().unwrap_or("Layer"), font(look, 700, m.fs_small), pal.text, (w - auto_w - 8.0 - 20.0).max(20.0), false);
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 24.0), Sense::hover());
                cx.shell.icons_mut().paint(ui, "mouth", Rect::from_center_size(pos2(r.left() + 7.0, r.center().y), vec2(14.0, 14.0)), pal.text);
                ui.painter().galley(pos2(r.left() + 18.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                crate::app::shell::tip::TipExt::tip(resp, "The layer with the mouth");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let resp = controls::button(ui, skin, "lipsync-auto", "Auto lip sync", false, has_sound);
                let resp = crate::app::shell::tip::TipExt::tip(resp, if has_sound { "Listen to the sound and put a mouth on every frame" } else { "Add a sound first (File > Import sound)" });
                go_auto = has_sound && resp.clicked();
            });
        });

        // The strip: the mouth on each frame around the playhead.
        let gap = 2.0;
        let cell_w = ((w - gap * (2 * REACH) as f32) / (2 * REACH + 1) as f32).max(8.0);
        let (strip, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
        let radius = CornerRadius::same(m.radius_small.round() as u8);
        let mut go_to: Option<f64> = None;
        for (k, f) in ((frame as i64 - REACH)..=(frame as i64 + REACH)).enumerate() {
            let r = Rect::from_min_size(pos2(strip.left() + k as f32 * (cell_w + gap), strip.top()), vec2(cell_w, 40.0));
            let inside = f >= 0 && (f as f64) < length;
            let idx = if inside { mouth_frame_at(&doc, &layer, f as f64) } else { -1.0 };
            let label = if idx >= 0.0 { labels.get(idx as usize).cloned().unwrap_or_else(|| format!("{}", idx as i64 + 1)) } else { String::new() };
            let fade = if inside { 1.0 } else { 0.3 };
            let bg = if idx >= 0.0 { mix(with_alpha(hsl(mouth_hue(idx as usize), 0.7, 0.6), 1.0), pal.panel_2, 0.28) } else { pal.panel_2 };
            let p = ui.painter();
            p.rect_filled(r, radius, with_alpha(bg, fade));
            p.rect_stroke(r, radius, Stroke::new(1.0, with_alpha(pal.line_soft, fade)), StrokeKind::Inside);
            if inside {
                // What does not fit its cell is cut (a narrow panel has narrow cells), never run into the next one.
                let n = layout_fit(p, &format!("{}", f + 1), font(look, 400, 9.0), pal.muted, r.width() - 2.0, false);
                p.galley(pos2(r.center().x - n.size().x / 2.0, r.top() + 6.0), n, Color32::PLACEHOLDER);
                let b = layout_fit(p, &short_label(&label), font(look, 700, 11.0), pal.text, r.width() - 2.0, false);
                p.galley(pos2(r.center().x - b.size().x / 2.0, r.top() + 19.0), b, Color32::PLACEHOLDER);
            }
            if f == frame as i64 {
                p.rect_stroke(r, radius, Stroke::new(2.0, pal.playhead), StrokeKind::Inside);
            }
            if inside {
                let resp = ui.interact(r, Id::unique(("lipsync-cell", k)), Sense::click());
                crate::app::shell::pointer::hand(&resp);
                let tip = format!("Frame {}: {}", f + 1, if label.is_empty() { "no mouth" } else { label.as_str() });
                let resp = crate::app::shell::tip::TipExt::tip(resp, tip);
                if resp.clicked() {
                    go_to = Some(f as f64);
                }
            }
        }

        // What is on this frame.
        {
            let name = if here >= 0.0 { labels.get(here as usize).cloned().unwrap_or_else(|| format!("frame {}", here as i64 + 1)) } else { "no mouth".to_string() };
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = w;
            let fmt = |weight: u16, c: Color32| egui::text::TextFormat { font_id: font(look, weight, m.fs_small), color: c, ..Default::default() };
            job.append(&format!("Frame {}: ", frame as i64 + 1), 0.0, fmt(400, pal.text));
            job.append(&name, 0.0, fmt(700, pal.text));
            if here >= 0.0 {
                if let Some(mm) = labels.get(here as usize).and_then(|l| mouth_for_label(l)) {
                    job.append(&format!(" ({})", mouth_info(mm).sounds), 0.0, fmt(400, pal.muted));
                }
            }
            let g = ui.painter().layout_job(job);
            let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
        }

        // A button for every mouth.
        let mut pick: Option<usize> = None;
        {
            let mut x = 0.0f32;
            let mut y = 0.0f32;
            let mut row_h = 0.0f32;
            let items: Vec<usize> = (0..labels.len()).filter(|i| !norm_label(&labels[*i]).is_empty()).collect();
            // Work out the sizes first, so the whole block is one allocation.
            let mut placed: Vec<(usize, Rect)> = Vec::new();
            let origin = ui.cursor().min;
            let sizes: Vec<egui::Vec2> = items
                .iter()
                .map(|&i| {
                    let g = ui.painter().layout_no_wrap(labels[i].clone(), font(look, 700, if thumbs[i].is_some() { 10.0 } else { m.fs_small }), pal.text);
                    if thumbs[i].is_some() { vec2((g.size().x.min(60.0) + 12.0).max(54.0), 4.0 + 40.0 + 2.0 + g.size().y + 3.0) } else { vec2(g.size().x + 24.0, g.size().y + 12.0) }
                })
                .collect();
            for (n, &i) in items.iter().enumerate() {
                let s = sizes[n];
                if x > 0.0 && x + s.x > w {
                    x = 0.0;
                    y += row_h + 6.0;
                    row_h = 0.0;
                }
                placed.push((i, Rect::from_min_size(pos2(origin.x + x, origin.y + y), s)));
                x += s.x + 6.0;
                row_h = row_h.max(s.y);
            }
            let total_h = if placed.is_empty() { 0.0 } else { y + row_h };
            let (_, _) = ui.allocate_exact_size(vec2(w, total_h), Sense::hover());
            for (i, r) in placed {
                let label = &labels[i];
                let on = here as i64 == i as i64 && here >= 0.0;
                let resp = ui.interact(r, Id::unique(("lipsync-mouth", i)), Sense::click());
                crate::app::shell::pointer::hand(&resp);
                let mm = mouth_for_label(label);
                let tip = match mm {
                    Some(mm) => format!("{label}: {}", mouth_info(mm).sounds),
                    None => format!("{label}: frame {} of the mouth", i + 1),
                };
                let resp = crate::app::shell::tip::TipExt::tip(resp, tip);
                let hue = hsl(mouth_hue(i), 0.7, 0.6);
                let has_pic = thumbs[i].is_some();
                let bg = if on { pal.chosen_bg } else { mix(hue, pal.raised, 0.30) };
                let p = ui.painter();
                let rad = if has_pic { radius } else { CornerRadius::same(if look == crate::app::shell::theme::Look::Cosy { (r.height() / 2.0) as u8 } else { m.radius_small.round() as u8 }) };
                let bg = if resp.hovered() && !on { mix(bg, Color32::WHITE, 0.92) } else { bg };
                p.rect_filled(r, rad, bg);
                p.rect_stroke(r, rad, Stroke::new(1.0, if on { Color32::TRANSPARENT } else { pal.line }), StrokeKind::Inside);
                let ink = if on { pal.chosen_fg } else { pal.text };
                if let Some(t) = &thumbs[i] {
                    let pic = Rect::from_center_size(pos2(r.center().x, r.top() + 4.0 + 20.0), vec2(40.0, 40.0));
                    p.rect_filled(pic, CornerRadius::same(4), with_alpha(Color32::WHITE, 0.82));
                    p.image(t.id(), pic, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    let g = layout_fit(p, label, font(look, 700, 10.0), ink, 60.0, false);
                    p.galley(pos2(r.center().x - g.size().x / 2.0, pic.bottom() + 2.0), g, Color32::PLACEHOLDER);
                } else {
                    let g = p.layout_no_wrap(label.clone(), font(look, 700, m.fs_small), ink);
                    p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                }
                if resp.clicked() {
                    pick = Some(i);
                }
            }
        }

        // Go to the next frame after each pick; the tip; and typing the words.
        let mut next = self.lip.next_after_pick.get();
        {
            let tcx = crate::app::prefs::widgets::Cx { pal: &pal, look, icons: cx.shell.icons_mut() };
            if crate::app::files::ui::tick(ui, &tcx, Id::unique("lipsync-next"), &mut next, "Go to the next frame after each pick", 400, pal.muted, m.fs_small) {
                self.lip.next_after_pick.set(next);
            }
        }
        plain(ui, "Click a frame in the strip, then a mouth. Playing the animation shows how it reads.", pal.muted, look, w);
        let mut go_words = false;
        {
            let g = ui.painter().layout("Know what they say? Type the words...".to_string(), font(look, 400, m.fs_small), if has_sound { pal.accent } else { with_alpha(pal.accent, 0.5) }, w);
            let (r, resp) = ui.allocate_exact_size(g.size() + vec2(0.0, 4.0), Sense::click());
            let resp = crate::app::shell::tip::TipExt::tip(resp, "Type what is said, and the mouths line up with the words");
            let colr = if has_sound { pal.accent } else { with_alpha(pal.accent, 0.5) };
            ui.painter().galley(pos2(r.left(), r.top() + 2.0), g.clone(), Color32::PLACEHOLDER);
            // The underline goes under the last line, as far as it reaches.
            let last = g.rows.last().map_or(g.size().x, |row| row.rect().right());
            ui.painter().line_segment([pos2(r.left(), r.bottom() - 1.0), pos2(r.left() + last, r.bottom() - 1.0)], Stroke::new(1.0, colr));
            if has_sound {
                crate::app::shell::pointer::hand(&resp);
                go_words = resp.clicked();
            }
        }

        // What was asked.
        if let Some(f) = go_to {
            cx.store.borrow_mut().set_ui(UiPatch { frame: Some(f), ..Default::default() });
        }
        if let Some(i) = pick {
            let mut st = cx.store.borrow_mut();
            let lid = layer_id.clone();
            st.update(&format!("Mouth on frame {}", frame as i64 + 1), move |d| void(set_mouth_at(d, &lid, frame, i)), UpdateOpts::default());
            if next && frame + 1.0 < length {
                st.set_ui(UiPatch { frame: Some(frame + 1.0), ..Default::default() });
            }
        }
        if go_auto {
            self.lip.hub.run_command("lipsync.auto");
        }
        if go_words {
            self.lip.hub.run_command("lipsync.autoWords");
        }
    }

    fn empty(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, skin: Skin, w: f32) {
        let (pal, look) = (skin.pal, skin.look);
        let m = look.metrics();
        let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
        cx.shell.icons_mut().paint(ui, "mouth", r, pal.muted);
        let fmt = |weight: u16| egui::text::TextFormat { font_id: font(look, weight, m.fs_small), color: pal.muted, ..Default::default() };
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = w;
        job.append("No mouth yet.", 0.0, fmt(700));
        job.append(" A mouth is a symbol whose frames have names, like A, E, O and M B P. The quickest way to get one is the Lip sync template.", 0.0, fmt(400));
        let g = ui.painter().layout_job(job);
        let (r2, _) = ui.allocate_exact_size(g.size(), Sense::hover());
        ui.painter().galley(r2.min, g, Color32::PLACEHOLDER);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if controls::button(ui, skin, "lipsync-template", "Start from the template", false, true).clicked() {
                self.lip.hub.run_command("file.new");
            }
            if controls::button(ui, skin, "lipsync-how", "How it works", false, true).clicked() {
                self.lip.hub.asks.request(Request::Help { topic: "lip-sync".into(), anchor: None });
            }
        });
    }
}

fn void(_: bool) {}

fn plain(ui: &mut Ui, text: &str, color: Color32, look: crate::app::shell::theme::Look, w: f32) {
    let g = ui.painter().layout(text.to_string(), font(look, 400, look.metrics().fs_small), color, w);
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
}

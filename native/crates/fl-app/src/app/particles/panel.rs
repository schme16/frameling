//! The Particles panel (`src/particles/ParticlesPanel.tsx`): pick a ready-made effect, then change the selected emitter in plain words.
//! With nothing selected it is a row of effects to add; with one emitter selected it is that emitter's settings, each change one undo step
//! named as today's names it, and a run of drags on one slider one step.

use egui::{pos2, vec2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::jv::{f_or, list, s, truthy};
use fl_particles::model::{preset_by_id, PARTICLE_PRESETS, SPRITES};
use serde_json::{json, Value};

use super::ops;
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{layout, themed_scroll, with_alpha};

const PAD: f32 = 12.0;

/// One number the panel changes: its key in the shape, what it is called and how it slides.
struct Field {
    key: &'static str,
    label: &'static str,
    min: f64,
    max: f64,
    step: f64,
    unit: &'static str,
    /// A percentage of 0 to 1.
    pct: bool,
}

const fn field(key: &'static str, label: &'static str, min: f64, max: f64, step: f64, unit: &'static str, pct: bool) -> Field {
    Field { key, label, min, max, step, unit, pct }
}

const AMOUNT: [Field; 4] = [
    field("rate", "How many each second", 0.0, 400.0, 1.0, "", false),
    field("burst", "Burst at the start", 0.0, 500.0, 1.0, "", false),
    field("life", "How long each lives", 0.1, 12.0, 0.1, " s", false),
    field("emitFor", "Stop after", 0.0, 30.0, 0.5, " s", false),
];

const MOTION: [Field; 7] = [
    field("speed", "Speed", 0.0, 1200.0, 1.0, " px/s", false),
    field("direction", "Direction", -180.0, 180.0, 1.0, "\u{b0}", false),
    field("spread", "Spread", 0.0, 180.0, 1.0, "\u{b0}", false),
    field("gravity", "Gravity", -800.0, 1200.0, 1.0, "", false),
    field("wind", "Wind", -600.0, 600.0, 1.0, "", false),
    field("drag", "Slow down", 0.0, 6.0, 0.1, "", false),
    field("wobble", "Wander", 0.0, 60.0, 1.0, " px", false),
];

const LOOKS: [Field; 5] = [
    field("sizeStart", "Size at the start", 0.0, 200.0, 1.0, " px", false),
    field("sizeEnd", "Size at the end", 0.0, 200.0, 1.0, " px", false),
    field("opacityStart", "Solid at the start", 0.0, 100.0, 1.0, "%", true),
    field("opacityEnd", "Solid at the end", 0.0, 100.0, 1.0, "%", true),
    field("spin", "Spin", -1080.0, 1080.0, 10.0, "\u{b0}/s", false),
];

const VARIETY: [Field; 1] = [field("variance", "Variety", 0.0, 100.0, 1.0, "%", true)];

/// What a control asked for this frame, done once the drawing is over.
enum Act {
    /// A preset button: adds one when nothing is picked, otherwise gives the picked emitter its settings.
    Preset(&'static str),
    Set { key: String, value: Value, label: String },
    Remove(&'static str),
    Shuffle,
}

pub struct ParticlesPanel {
    height: f32,
}

impl ParticlesPanel {
    pub fn new() -> ParticlesPanel {
        ParticlesPanel { height: 420.0 }
    }
}

impl Default for ParticlesPanel {
    fn default() -> Self {
        ParticlesPanel::new()
    }
}

impl Panel for ParticlesPanel {
    fn id(&self) -> &str {
        "particles"
    }
    fn title(&self) -> &str {
        "Particles"
    }
    fn icon(&self) -> &str {
        "particles"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let (picked, symbols) = {
            let st = cx.store.borrow();
            let symbols: Vec<(String, String)> = match st.doc().get("symbols").and_then(Value::as_object) {
                Some(m) => {
                    let mut v: Vec<(String, String)> = m.iter().map(|(k, d)| (k.clone(), s(d, "name").unwrap_or("").to_string())).collect();
                    v.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
                    v
                }
                None => Vec::new(),
            };
            (ops::selected_particles(&st), symbols)
        };
        let before = self.height;
        let mut used = 0.0;
        let mut acts: Vec<Act> = Vec::new();
        themed_scroll(ui, &pal, "particles-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let skin = Skin::new(&pal, cx.look);
                match picked.as_slice() {
                    [one] => editor(ui, cx, skin, one, &symbols, &mut acts),
                    many => {
                        let text = if many.len() > 1 { format!("{} particle emitters selected. Pick just one to change it here.", many.len()) } else { "Click one to add it to your animation. Select particles on the canvas to change them.".to_string() };
                        controls::tip(ui, skin, &text);
                        ui.add_space(8.0);
                        presets(ui, cx, skin, None, &mut acts);
                        ui.add_space(8.0);
                        if controls::button(ui, skin, "pt-add", "Add particles", false, true).tip("Adds a sparkle burst in the middle of the stage").clicked() {
                            acts.push(Act::Preset("sparkle"));
                        }
                    }
                }
            });
            used = ui.min_rect().bottom() - top;
        });
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
        self.apply(acts, cx, picked.first().and_then(|p| s(p, "id")).map(String::from));
    }
}

fn heading(ui: &mut Ui, s: Skin, text: &str) {
    ui.add_space(controls::FIELD_GAP * 0.5);
    let g = layout(ui.painter(), text, font(s.look, 700, s.look.metrics().fs_small), s.pal.text);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
    ui.add_space(4.0);
}

/// The effects as a grid of tiles with their pictures. `current` is the picked emitter's preset (lit).
fn presets(ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, current: Option<&str>, acts: &mut Vec<Act>) {
    let gap = 6.0;
    // Bigger tiles to add one from; small ones, three across, to change the picked one.
    let compact = current.is_some();
    let per = if compact { 3 } else { 2 };
    let (h, icon) = if compact { (28.0, 16.0) } else { (34.0, 20.0) };
    let w = (ui.available_width() - gap * (per as f32 - 1.0)) / per as f32;
    for pair in PARTICLE_PRESETS.chunks(per) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for p in pair {
                let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                let resp = ui.interact(r, Id::unique(("pt-preset", p.id)), Sense::click());
                crate::app::shell::pointer::hand(&resp);
                let on = current == Some(p.id);
                let paint = ui.painter();
                let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
                paint.rect_filled(r, rad, if on { with_alpha(s.pal.chosen_bg, 0.9) } else if resp.hovered() { s.pal.hover_bg } else { s.pal.raised });
                paint.rect_stroke(r, rad, Stroke::new(1.0, if on { s.pal.chosen_bg } else { s.pal.line }), StrokeKind::Inside);
                let ink = if on { s.pal.chosen_fg } else { s.pal.text };
                cx.shell.icons_mut().paint(ui, p.icon, Rect::from_center_size(pos2(r.left() + 6.0 + icon / 2.0, r.center().y), vec2(icon, icon)), ink);
                let g = layout(ui.painter(), p.label, font(s.look, 600, s.look.metrics().fs_small), ink);
                ui.painter().galley(pos2(r.left() + 12.0 + icon, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                let tip = if current.is_some() { format!("{} Click to use these settings on the selected particles.", p.description) } else { format!("{} Click to add it.", p.description) };
                if resp.tip(tip).clicked() {
                    acts.push(Act::Preset(p.id));
                }
            }
        });
        ui.add_space(gap);
    }
}

fn shown(v: f64, step: f64, unit: &str) -> String {
    let decimals = if step < 1.0 { 1 } else { 0 };
    format!("{v:.decimals$}{unit}")
}

fn group(ui: &mut Ui, s: Skin, shape: &Value, fields: &[Field], acts: &mut Vec<Act>) {
    for fd in fields {
        let raw = f_or(shape, fd.key, 0.0);
        let value = if fd.pct { (raw * 100.0).round() } else { raw };
        let o = slider(ui, s, ("pt-field", s_id(shape), fd.key), fd.label, value.clamp(fd.min, fd.max), &SliderSpec::new(fd.min, fd.max).step(fd.step), &shown(value, fd.step, fd.unit), true);
        if let Some(v) = o.value {
            acts.push(Act::Set { key: fd.key.to_string(), value: fl_doc::jv::num(if fd.pct { v / 100.0 } else { v }), label: format!("Particles: {}", fd.label.to_lowercase()) });
        }
        ui.add_space(6.0);
    }
}

fn s_id(shape: &Value) -> String {
    s(shape, "id").unwrap_or("").to_string()
}

/// A colour well and its name; says the new colour (kept see-through if it was) when it was changed.
fn colour_well(ui: &mut Ui, s: Skin, label: &str, current: &str, key: &str, acts: &mut Vec<Act>) {
    let parsed = fl_doc::colour::parse_hex(current).unwrap_or([255, 255, 255, 255]);
    let mut rgb = [parsed[0], parsed[1], parsed[2]];
    if ui.color_edit_button_srgb(&mut rgb).changed() {
        let hex = format!("#{:02x}{:02x}{:02x}{}", rgb[0], rgb[1], rgb[2], if parsed[3] < 255 { format!("{:02x}", parsed[3]) } else { String::new() });
        acts.push(Act::Set { key: key.to_string(), value: Value::String(hex), label: "Particle colour".to_string() });
    }
    let g = layout(ui.painter(), label, font(s.look, 600, s.look.metrics().fs_small), s.pal.text);
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
}

fn editor(ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, shape: &Value, symbols: &[(String, String)], acts: &mut Vec<Act>) {
    let preset = preset_by_id(self::s(shape, "preset"));
    ui.horizontal(|ui| {
        cx.shell.icons_mut().paint(ui, preset.map_or("particles", |p| p.icon), Rect::from_min_size(ui.cursor().min, vec2(20.0, 20.0)), s.pal.text);
        ui.add_space(24.0);
        let g = layout(ui.painter(), preset.map_or("Particles", |p| p.label), font(s.look, 800, s.look.metrics().fs), s.pal.text);
        let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
        ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
        ui.add_space(8.0);
        if controls::button(ui, s, "pt-shuffle", "Shuffle", false, true).tip("Same settings, a new random spread of particles (new seed)").clicked() {
            acts.push(Act::Shuffle);
        }
    });
    heading(ui, s, "Start from");
    presets(ui, cx, s, self::s(shape, "preset"), acts);

    heading(ui, s, "How they look");
    let sprites: Vec<(&str, &str)> = SPRITES.iter().copied().filter(|(v, _)| *v != "symbol" || !symbols.is_empty()).collect();
    let labels: Vec<&str> = sprites.iter().map(|x| x.1).collect();
    let at = sprites.iter().position(|x| Some(x.0) == self::s(shape, "sprite")).unwrap_or(0);
    if let Some(i) = controls::choice_rows(ui, s, "pt-sprite", "Each particle is", &labels, at, true, 3) {
        acts.push(Act::Set { key: "sprite".into(), value: json!(sprites[i].0), label: "Particle look".into() });
        if sprites[i].0 == "symbol" && self::s(shape, "symbolId").is_none() {
            if let Some(first) = symbols.first() {
                acts.push(Act::Set { key: "symbolId".into(), value: json!(first.0), label: "Particle symbol".into() });
            }
        }
    }
    ui.add_space(6.0);
    let is_symbol = self::s(shape, "sprite") == Some("symbol");
    if is_symbol {
        let names: Vec<&str> = symbols.iter().map(|x| x.1.as_str()).collect();
        let cur = symbols.iter().position(|x| Some(x.0.as_str()) == self::s(shape, "symbolId")).unwrap_or(0);
        if let Some(i) = controls::choice_rows(ui, s, "pt-symbol", "Symbol", &names, cur, true, 2) {
            acts.push(Act::Set { key: "symbolId".into(), value: json!(symbols[i].0), label: "Particle symbol".into() });
        }
        ui.add_space(6.0);
    } else {
        let random = self::s(shape, "colorBy") == Some("random");
        ui.horizontal(|ui| {
            colour_well(ui, s, if random { "Colours between" } else { "Colour at the start" }, self::s(shape, "colorStart").unwrap_or("#ffffff"), "colorStart", acts);
            ui.add_space(8.0);
            colour_well(ui, s, if random { "and" } else { "at the end" }, self::s(shape, "colorEnd").unwrap_or("#ffffff"), "colorEnd", acts);
        });
        ui.add_space(6.0);
        if let Some(i) = controls::choice_rows(ui, s, "pt-colorby", "Colours", &["Change as they age", "A mix for each"], usize::from(random), true, 2) {
            if i == 1 {
                acts.push(Act::Set { key: "colorBy".into(), value: json!("random"), label: "Particle colours".into() });
            } else {
                acts.push(Act::Remove("colorBy"));
            }
        }
        ui.add_space(6.0);
    }
    group(ui, s, shape, &LOOKS, acts);

    heading(ui, s, "How many");
    group(ui, s, shape, &AMOUNT, acts);
    if controls::toggle(ui, s, "pt-prewarm", "Already going when it starts", truthy(shape.get("prewarm")), true) {
        if truthy(shape.get("prewarm")) {
            acts.push(Act::Remove("prewarm"));
        } else {
            acts.push(Act::Set { key: "prewarm".into(), value: json!(true), label: "Prewarm".into() });
        }
    }
    ui.add_space(8.0);

    controls::fold(ui, s, "pt-move", "How they move", "Speed, direction, gravity and wind", |ui| group(ui, s, shape, &MOTION, acts));
    ui.add_space(4.0);
    controls::fold(ui, s, "pt-where", "Where they come from", "A point, a line or a box", |ui| {
        let kinds = ["A point", "A line", "A box"];
        let at = match self::s(shape, "emitter") {
            Some("line") => 1,
            Some("area") => 2,
            _ => 0,
        };
        if let Some(i) = controls::choice_rows(ui, s, "pt-emitter", "Start from", &kinds, at, true, 3) {
            let name = ["point", "line", "area"][i];
            acts.push(Act::Set { key: "emitter".into(), value: json!(name), label: "Emitter shape".into() });
            if i > 0 && f_or(shape, "width", 0.0) < 10.0 {
                acts.push(Act::Set { key: "width".into(), value: json!(200), label: "Emitter shape".into() });
            }
            if i == 2 && f_or(shape, "height", 0.0) < 10.0 {
                acts.push(Act::Set { key: "height".into(), value: json!(200), label: "Emitter shape".into() });
            }
        }
        ui.add_space(6.0);
        let wide = [field("width", if at == 1 { "Line length" } else { "Box width" }, 0.0, 2000.0, 1.0, " px", false), field("height", "Box height", 0.0, 2000.0, 1.0, " px", false)];
        if at > 0 {
            group(ui, s, shape, if at == 2 { &wide[..] } else { &wide[..1] }, acts);
        }
    });
    ui.add_space(4.0);
    controls::fold(ui, s, "pt-variety", "Variety", "How much each one differs, and the seed", |ui| {
        group(ui, s, shape, &VARIETY, acts);
        let seed = f_or(shape, "seed", 1.0);
        let o = slider(ui, s, ("pt-seed", s_id(shape)), "Seed", seed.clamp(0.0, 999999.0), &SliderSpec::new(0.0, 999999.0), &format!("{}", seed as i64), true);
        if let Some(v) = o.value {
            acts.push(Act::Set { key: "seed".into(), value: fl_doc::jv::num(v.round()), label: "Particle seed".into() });
        }
        controls::tip(ui, s, "The number every random choice comes from. The same seed always gives the same particles.");
    });
    let _ = list;
}

impl ParticlesPanel {
    fn apply(&mut self, acts: Vec<Act>, cx: &mut PanelCx<'_>, picked: Option<String>) {
        for a in acts {
            match a {
                Act::Preset(id) => {
                    if picked.is_some() {
                        let mut st = cx.store.borrow_mut();
                        let _ = ops::apply_preset(&mut st, id);
                    } else {
                        cx.shell.request(&format!("particles.add.{id}"));
                    }
                }
                Act::Shuffle => cx.shell.request("particles.shuffle"),
                Act::Set { key, value, label } => {
                    let Some(id) = &picked else { continue };
                    let mut st = cx.store.borrow_mut();
                    let coalesce = Some(format!("pt-{key}-{id}"));
                    let _ = ops::update_particles(&mut st, &label, coalesce, Some(id), move |sh| sh[key.as_str()] = value.clone());
                }
                Act::Remove(key) => {
                    let Some(id) = &picked else { continue };
                    let mut st = cx.store.borrow_mut();
                    let label = match key {
                        "prewarm" => "Prewarm",
                        _ => "Particle colours",
                    };
                    let _ = ops::update_particles(&mut st, label, Some(format!("pt-{key}-{id}")), Some(id), move |sh| {
                        if let Some(o) = sh.as_object_mut() {
                            o.shift_remove(key);
                        }
                    });
                }
            }
        }
    }
}

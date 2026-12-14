//! The Symbol and motion panel (`src/symbols/PropertiesPanel.tsx`): for the one symbol picked, what it shows (swap it for another),
//! how see-through it is, its colour wash and how its own animation plays; and for the key at the playhead, its in-betweens: move or
//! morph, the easing, spins, the path, and taking them off. Every change is one undo step (a run on one control is one), made through
//! `fl_doc::tl::symbol_ops`, which is held to today's.

use super::widgets::{chip, note};
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::widgets::{select, select_height, themed_scroll, Select};
use crate::app::timeline::edit::Hub;
use egui::{vec2, Id, Ui};
use fl_doc::doc::{cel_at, find_layer, layers};
use fl_doc::ease::{preset_of, PRESETS};
use fl_doc::jv::{f, has, list, s, s_or_empty};
use fl_doc::store::Store;
use fl_doc::symbols::{next_key, symbol_content};
use fl_doc::tl::symbol_ops::selected_instances;
use fl_doc::tl::symbols_make::TweenKind;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

const PAD: f32 = 12.0;

pub struct SymbolPanel {
    store: Rc<RefCell<Store>>,
    hub: Rc<Hub>,
    height: f32,
}

impl SymbolPanel {
    pub fn new(store: Rc<RefCell<Store>>, hub: Rc<Hub>) -> SymbolPanel {
        SymbolPanel { store, hub, height: 260.0 }
    }
}

/// The picked symbol, as the panel shows it.
struct InstSeen {
    id: String,
    symbol_id: String,
    opacity: f64,
    tint: Option<(String, f64)>,
    play: String,
    first: f64,
    /// The symbol's own length in frames (None when it is missing).
    length: Option<f64>,
    frame_label: Option<String>,
    /// You are between two keys: the key the changes go to.
    between: Option<f64>,
}

pub(crate) struct TweenSeen {
    pub(crate) camera: bool,
    pub(crate) cel_start: f64,
    pub(crate) tween: Option<Value>,
    next_start: Option<f64>,
    notes: Vec<String>,
}

struct Seen {
    inst: Option<InstSeen>,
    picked: usize,
    selected: usize,
    /// Every symbol: id, name, and whether it can't go here (it would sit inside itself).
    symbols: Vec<(String, String, bool)>,
    tween: Option<TweenSeen>,
}

pub(crate) enum Act {
    Swap(String),
    DrawInside(String),
    SeeThrough(f64),
    TintColour(String),
    TintAmount(f64),
    Play(&'static str),
    FirstFrame(f64),
    MakeSymbol,
    Kind(bool),
    Ease(String),
    /// The easing curve's handles: the new curve, and the drag it belongs to (None for an arrow key).
    Curve(Value, Option<u64>),
    Spin(f64),
    Orient(bool),
    Remove,
    Make,
    Morph,
}

/// The in-betweens of the key under the playhead on the picked layer, for a section that shows them on their own (the Camera's).
pub(crate) fn tween_seen(store: &Store) -> Option<TweenSeen> {
    read_with(store, true).tween
}

fn read(store: &Store) -> Seen {
    read_with(store, false)
}

fn read_with(store: &Store, camera_too: bool) -> Seen {
    let (doc, ui) = (store.doc(), store.ui());
    let layer = find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| layers(doc).last());
    let cel_i = layer.and_then(|l| cel_at(l, ui.frame));
    let cel = layer.zip(cel_i).map(|(l, i)| &list(l, "cels")[i]);
    let drawing = cel.and_then(|c| fl_format::packed::drawing(doc, s_or_empty(c, "drawingId"))).filter(|d| s(d, "kind") == Some("vector"));
    let picked = selected_instances(store);
    let mut symbols: Vec<(String, String, bool)> = doc["symbols"].as_object().map(|m| m.iter().map(|(id, d)| (id.clone(), s_or_empty(d, "name").to_string(), false)).collect()).unwrap_or_default();
    symbols.sort_by(|a, b| crate::app::shell::localecmp::locale_compare(&a.1, &b.1));
    let open: Vec<&str> = list(doc, "editing").iter().filter_map(|fr| s(fr, "symbolId")).collect();
    for sy in symbols.iter_mut() {
        sy.2 = !open.is_empty() && (open.contains(&sy.0.as_str()) || {
            let mut inside = Vec::new();
            fl_doc::symbols::symbols_inside(doc, &sy.0, &mut inside);
            inside.iter().any(|i| open.contains(&i.as_str()))
        });
    }
    let inst = (picked.len() == 1).then(|| picked[0].clone()).and_then(|id| {
        let drawn = drawing.as_deref()?;
        let sh = list(drawn, "shapes").iter().find(|x| s(x, "id") == Some(id.as_str()))?;
        let c = symbol_content(doc, s_or_empty(sh, "symbolId"));
        let first = f(sh, "firstFrame");
        let between = (|| {
            let (l, cel) = (layer?, cel?);
            if !has(cel, "tween") || ui.frame <= f(cel, "start") {
                return None;
            }
            let now = fl_doc::pose::instance_at(doc, l, ui.frame, &id)?;
            (now != *sh).then(|| f(cel, "start"))
        })();
        Some(InstSeen {
            id: id.clone(),
            symbol_id: s_or_empty(sh, "symbolId").to_string(),
            opacity: sh.get("opacity").and_then(Value::as_f64).unwrap_or(1.0),
            tint: sh.get("tint").filter(|t| !t.is_null()).map(|t| (s(t, "color").unwrap_or("#ff6f91").to_string(), f(t, "amount"))),
            play: s(sh, "play").unwrap_or("loop").to_string(),
            first,
            length: c.as_ref().map(|c| c.length),
            frame_label: c.as_ref().and_then(|c| c.def.get("frameLabels").and_then(|fl| fl.get(first as usize)).and_then(Value::as_str).filter(|x| !x.is_empty()).map(String::from)),
            between,
        })
    });
    let tween = (|| {
        let (l, ci) = (layer?, cel_i?);
        let kind = s(l, "kind")?;
        // A camera layer's in-betweens are in the Camera section (`camera::panel`), which uses the same section.
        if kind != "vector" && !(camera_too && kind == "camera") {
            return None;
        }
        let cel = &list(l, "cels")[ci];
        let next = next_key(l, ci).map(|n| &list(l, "cels")[n]);
        let tw = cel.get("tween").filter(|t| !t.is_null()).cloned();
        let mut notes = Vec::new();
        if let (Some(t), Some(nx)) = (&tw, next) {
            if s(t, "kind") == Some("shape") {
                if let (Some(a), Some(b)) = (fl_format::packed::drawing(doc, s_or_empty(cel, "drawingId")), fl_format::packed::drawing(doc, s_or_empty(nx, "drawingId"))) {
                    if s(&a, "kind") == Some("vector") && s(&b, "kind") == Some("vector") {
                        notes = fl_doc::shape_tween::morph_notes(&a, &b);
                    }
                }
            }
        }
        Some(TweenSeen { camera: kind == "camera", cel_start: f(cel, "start"), tween: tw, next_start: next.map(|n| f(n, "start")), notes })
    })();
    Seen { inst, picked: picked.len(), selected: ui.selection.len(), symbols, tween }
}

impl Panel for SymbolPanel {
    fn id(&self) -> &str {
        "symbol-props"
    }
    fn title(&self) -> &str {
        "Symbol and motion"
    }
    fn icon(&self) -> &str {
        "tween"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let seen = match self.store.try_borrow() {
            Ok(st) => read(&st),
            Err(_) => return,
        };
        let (pal, before, mut used) = (cx.pal.clone(), self.height, 0.0);
        let mut acts: Vec<Act> = Vec::new();
        themed_scroll(ui, &pal, "symbol-props-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let sk = Skin::new(&pal, cx.look);
                body(ui, sk, &seen, &mut acts);
            });
            used = ui.min_rect().bottom() - top;
        });
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
        if !acts.is_empty() {
            if let Ok(mut st) = self.store.try_borrow_mut() {
                for a in acts {
                    apply(&mut st, &self.hub, seen.inst.as_ref(), seen.tween.as_ref(), a);
                }
            }
        }
    }
}

fn body(ui: &mut Ui, sk: Skin, seen: &Seen, acts: &mut Vec<Act>) {
    match &seen.inst {
        Some(i) => instance_section(ui, sk, seen, i, acts),
        None => {
            let text = if seen.picked > 1 {
                format!("{} symbols selected. Pick just one to change it here.", seen.picked)
            } else if seen.selected > 0 {
                "What you picked isn't a symbol. Make it one to fade it, wash it in a colour or give it an animation of its own.".to_string()
            } else {
                "Select a symbol on the canvas to fade it, wash it in a colour or change how it plays.".to_string()
            };
            note(ui, sk, &text);
            if seen.picked == 0 && seen.selected > 0 {
                ui.add_space(4.0);
                if chip(ui, sk, Id::unique("sy-make-symbol"), "Make the selection a symbol", false, true).clicked() {
                    acts.push(Act::MakeSymbol);
                }
            }
        }
    }
    if let Some(t) = &seen.tween {
        ui.add_space(controls::FIELD_GAP);
        tween_section(ui, sk, t, seen.selected > 0, acts);
    }
}

fn instance_section(ui: &mut Ui, sk: Skin, seen: &Seen, i: &InstSeen, acts: &mut Vec<Act>) {
    controls::head(ui, sk, "Symbol", None);
    ui.add_space(4.0);
    controls::head(ui, sk, "Shows", None);
    let mut labels: Vec<String> = seen.symbols.iter().map(|x| x.1.clone()).collect();
    let mut at = seen.symbols.iter().position(|x| x.0 == i.symbol_id);
    if at.is_none() {
        labels.push("(missing symbol)".into());
        at = Some(labels.len() - 1);
    }
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(240.0), select_height(sk.look)), egui::Sense::hover());
    if let Some(n) = select(ui, sk.look, sk.pal, &Select { id: Id::unique("sy-shows"), labels: &refs, selected: at.unwrap_or(0), enabled: true }, rect) {
        if let Some((id, _, nests)) = seen.symbols.get(n) {
            if !nests {
                acts.push(Act::Swap(id.clone()));
            }
        }
    }
    ui.add_space(6.0);
    if chip(ui, sk, Id::unique("sy-inside"), "Draw inside", false, true).on_hover_text("Open it to draw inside (or double-click it on the canvas)").clicked() {
        acts.push(Act::DrawInside(i.id.clone()));
    }
    ui.add_space(6.0);
    if let Some(b) = i.between {
        note(ui, sk, &format!("You're between two keys, looking at an in-between. Changes go to the key on frame {}.", fl_geom::js::num_to_string(b + 1.0)));
    }
    let see = ((1.0 - i.opacity) * 100.0).round();
    if let Some(v) = slider(ui, sk, "sy-see", "See-through", see, &SliderSpec::new(0.0, 100.0), &format!("{see}%"), true).value {
        acts.push(Act::SeeThrough(v));
    }
    ui.add_space(8.0);
    let amount = i.tint.as_ref().map_or(0.0, |t| t.1);
    controls::head(ui, sk, "Colour wash (tint)", Some(&format!("{}%", (amount * 100.0).round())));
    ui.horizontal(|ui| {
        let hex = i.tint.as_ref().map_or("#ff6f91".to_string(), |t| t.0.clone());
        let field = controls::ColourField { id: egui::Id::unique("sy-tint-colour"), label: "Colour wash", value: &hex, alpha: false, why: "", size: 26.0, ring: false, square: false, edge: 1.0, quick: true };
        if let Some(v) = controls::colour_field(ui, sk, &field).changed {
            acts.push(Act::TintColour(fl_doc::colour::solid_of(&v)));
        }
    });
    if let Some(v) = slider(ui, sk, "sy-tint", "Amount", (amount * 100.0).round(), &SliderSpec::new(0.0, 100.0), &format!("{}%", (amount * 100.0).round()), true).value {
        acts.push(Act::TintAmount(v / 100.0));
    }
    ui.add_space(8.0);
    match i.length.filter(|l| *l > 1.0) {
        Some(len) => {
            let at = ["loop", "once", "single"].iter().position(|p| *p == i.play).unwrap_or(0);
            if let Some(n) = controls::choice(ui, sk, "sy-play", &format!("Its own animation ({} frames)", fl_geom::js::num_to_string(len)), &["Loop", "Play once", "One frame"], at, true) {
                acts.push(Act::Play(["loop", "once", "single"][n]));
            }
            ui.add_space(8.0);
            let label = if i.play == "single" { "Frame" } else { "Starts on" };
            let (a, _) = super::widgets::two_cells(ui, sk);
            if let Some(o) = super::widgets::num_box(ui, sk, Id::unique("sy-first"), label, &super::widgets::shown(i.first + 1.0), "", a, 1.0, false) {
                let (super::widgets::NumOut::Set(x) | super::widgets::NumOut::Step(x)) = o;
                acts.push(Act::FirstFrame(x));
            }
            if let Some(name) = &i.frame_label {
                note(ui, sk, &format!("Frame {} is named \"{name}\".", fl_geom::js::num_to_string(i.first + 1.0)));
            }
        }
        None => note(ui, sk, "Its drawing has one frame. Draw inside it and add frames to give it its own animation, like a flapping wing."),
    }
}

pub(crate) fn tween_section(ui: &mut Ui, sk: Skin, t: &TweenSeen, has_selection: bool, acts: &mut Vec<Act>) {
    let _ = has_selection;
    let Some(tw) = &t.tween else {
        if t.camera {
            controls::head(ui, sk, "Camera in-betweens", None);
            if chip(ui, sk, Id::unique("sy-make-camera"), "Make in-betweens", false, true).on_hover_text("Make in-betweens (Ctrl+Shift+T)").clicked() {
                acts.push(Act::Make);
            }
        } else {
            controls::head(ui, sk, "In-betweens (tween)", None);
            ui.horizontal_wrapped(|ui| {
                if chip(ui, sk, Id::unique("sy-make"), "Make in-betweens", false, true).on_hover_text("Make in-betweens (Ctrl+Shift+T)").clicked() {
                    acts.push(Act::Make);
                }
                if chip(ui, sk, Id::unique("sy-morph"), "Morph between shapes", false, true).on_hover_text("Outlines and colours melt into the next key's drawing (shape tween)").clicked() {
                    acts.push(Act::Morph);
                }
            });
        }
        return;
    };
    let shape = s(tw, "kind") == Some("shape");
    controls::head(ui, sk, if t.camera { "Camera in-betweens" } else if shape { "In-betweens: morph (shape tween)" } else { "In-betweens (tween)" }, None);
    ui.add_space(4.0);
    if !t.camera {
        if let Some(n) = controls::choice(ui, sk, "sy-kind", "How it changes", &["Move", "Morph"], shape as usize, true) {
            acts.push(Act::Kind(n == 1));
        }
        ui.add_space(6.0);
    }
    let ease = tw.get("ease").cloned().unwrap_or(Value::Null);
    let custom = ease.is_array();
    let preset = preset_of(&ease);
    match t.next_start {
        Some(n) => note(ui, sk, &format!("From frame {} to frame {}. {}", fl_geom::js::num_to_string(t.cel_start + 1.0), fl_geom::js::num_to_string(n + 1.0), preset.map_or("Your own curve.", |p| p.description))),
        None => note(ui, sk, "The next key doesn't start straight after this one, so nothing moves. Drag them together in the timeline."),
    }
    ui.add_space(4.0);
    controls::head(ui, sk, "Easing", None);
    let mut labels: Vec<String> = PRESETS.iter().map(|p| format!("{} ({})", p.label, p.term)).collect();
    if custom {
        labels.push("Custom curve".into());
    }
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let at = if custom { PRESETS.len() } else { PRESETS.iter().position(|p| Some(p.id) == ease.as_str()).unwrap_or(0) };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(260.0), select_height(sk.look)), egui::Sense::hover());
    if let Some(n) = select(ui, sk.look, sk.pal, &Select { id: Id::unique("sy-ease"), labels: &refs, selected: at, enabled: true }, rect) {
        if let Some(p) = PRESETS.get(n) {
            acts.push(Act::Ease(p.id.to_string()));
        }
    }
    ui.add_space(6.0);
    match super::curve_editor::curve_editor(ui, sk, &ease) {
        Some(super::curve_editor::CurveOut::Drag(v, n)) => acts.push(Act::Curve(v, Some(n))),
        Some(super::curve_editor::CurveOut::Key(v)) => acts.push(Act::Curve(v, None)),
        None => {}
    }
    for n in &t.notes {
        ui.add_space(4.0);
        note(ui, sk, n);
    }
    ui.add_space(8.0);
    let spin = tw.get("spin").and_then(Value::as_f64).unwrap_or(0.0).round();
    let (a, _) = super::widgets::two_cells(ui, sk);
    if let Some(o) = super::widgets::num_box(ui, sk, Id::unique("sy-spin"), "Extra spins", &super::widgets::shown(spin), "", a, 1.0, false) {
        let (super::widgets::NumOut::Set(x) | super::widgets::NumOut::Step(x)) = o;
        acts.push(Act::Spin(x));
    }
    if let Some(p) = tw.get("path").filter(|p| !p.is_null()) {
        ui.add_space(8.0);
        if controls::toggle(ui, sk, "sy-orient", "Turn to face along the path", p.get("orient").and_then(Value::as_bool).unwrap_or(false), true) {
            acts.push(Act::Orient(!p.get("orient").and_then(Value::as_bool).unwrap_or(false)));
        }
    }
    ui.add_space(8.0);
    if chip(ui, sk, Id::unique("sy-remove"), "Remove in-betweens", false, true).clicked() {
        acts.push(Act::Remove);
    }
}

/// Applies one change made in the in-betweens section (the Camera section's too).
pub(crate) fn apply_tween(store: &mut Store, hub: &Rc<Hub>, tw: Option<&TweenSeen>, a: Act) {
    apply(store, hub, None, tw, a)
}

fn apply(store: &mut Store, hub: &Rc<Hub>, inst: Option<&InstSeen>, tw: Option<&TweenSeen>, a: Act) {
    let kinds = crate::app::draw::kinds::kinds();
    let morph = hub.choices.current_choice("tween.plainDrawing").as_deref() == Some("morph");
    let key = |k: &str| inst.map(|i| format!("inst-{k}-{}", i.id));
    let say = |r: Result<(), String>| {
        if let Err(why) = r {
            hub.warn(&why);
        }
    };
    let cel_key = |k: &str| tw.map(|t| format!("{k}-{}", t.cel_start));
    match a {
        Act::Swap(to) => say(hub.run(store, |ops| ops.swap_symbol(&to))),
        Act::DrawInside(id) => {
            let r = hub.run(store, |ops| ops.edit_instance(&kinds, Some(&id)));
            match r {
                Ok(Some(n)) => hub.warn(&n),
                Ok(None) => {}
                Err(why) => hub.warn(&why),
            }
        }
        Act::SeeThrough(v) => say(hub.run(store, |ops| ops.update_instances("See-through", key("op"), None, |sh| sh["opacity"] = json!(1.0 - v / 100.0)))),
        Act::TintColour(c) => say(hub.run(store, |ops| {
            ops.update_instances("Tint", key("tintc"), None, |sh| {
                let amount = sh.get("tint").map_or(0.0, |t| f(t, "amount"));
                sh["tint"] = json!({"color": c, "amount": if amount == 0.0 { 0.5 } else { amount }});
            })
        })),
        Act::TintAmount(v) => say(hub.run(store, |ops| {
            ops.update_instances("Tint", key("tinta"), None, |sh| {
                if v <= 0.0 {
                    if let Value::Object(m) = sh {
                        m.shift_remove("tint");
                    }
                } else {
                    let colour = sh.get("tint").and_then(|t| s(t, "color")).unwrap_or("#ff6f91").to_string();
                    sh["tint"] = json!({"color": colour, "amount": v});
                }
            })
        })),
        Act::Play(p) => say(hub.run(store, |ops| ops.update_instances("Playback", key("play"), None, |sh| sh["play"] = json!(p)))),
        Act::FirstFrame(v) => {
            let len = inst.and_then(|i| i.length).unwrap_or(1.0);
            say(hub.run(store, |ops| ops.update_instances("First frame", key("first"), None, |sh| sh["firstFrame"] = json!((v.round() - 1.0).clamp(0.0, len - 1.0).max(0.0)))))
        }
        Act::MakeSymbol => hub.run_command("symbols.make"),
        Act::Kind(shape) => crate::app::timeline::edit::anywhere::set_kind(store, hub, shape),
        Act::Ease(id) => say(hub.run(store, |ops| ops.set_ease(&kinds, json!(id), morph, cel_key("ease").as_deref()))),
        // One drag is one undo step: each drag has its own key, and an arrow key shares a short one.
        Act::Curve(v, drag) => {
            let key = tw.map(|t| match drag {
                Some(n) => format!("ease-curve-{}-{n}", t.cel_start),
                None => format!("ease-curve-{}-keys", t.cel_start),
            });
            say(hub.run(store, |ops| ops.set_ease(&kinds, v, morph, key.as_deref())))
        }
        Act::Spin(v) => {
            let n = v.round();
            say(hub.run(store, |ops| {
                ops.update_tween(&kinds, "Extra spins", cel_key("spin").as_deref(), morph, |t| {
                    if let Value::Object(m) = t {
                        if n != 0.0 {
                            m.insert("spin".into(), json!(n));
                        } else {
                            m.shift_remove("spin");
                        }
                    }
                })
            }))
        }
        Act::Orient(on) => say(hub.run(store, |ops| {
            ops.update_tween(&kinds, "Turn along the path", None, morph, |t| {
                if let Value::Object(m) = t {
                    if let Some(p) = m.get_mut("path").filter(|p| !p.is_null()) {
                        p["orient"] = Value::Bool(on);
                        m.shift_remove("facing");
                    }
                }
            })
        })),
        Act::Remove => say(hub.run(store, |ops| ops.remove_tween(None, None))),
        Act::Make => crate::app::timeline::edit::anywhere::make_tween_asking(store, hub, None, None),
        Act::Morph => {
            crate::app::timeline::edit::anywhere::make_tween(store, hub, None, None, TweenKind::Shape);
        }
    }
}

/// What a test needs to know the panel saw: the picked symbol, how many symbols there are, the easing of the key's in-betweens.
#[cfg(test)]
pub fn read_for_tests(store: &Store) -> (Option<String>, usize, Option<String>) {
    let seen = read(store);
    (seen.inst.map(|i| i.symbol_id), seen.symbols.len(), seen.tween.and_then(|t| t.tween).and_then(|t| s(&t, "ease").map(String::from)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ask::Queue;
    use fl_doc::choices::Choices;
    use fl_doc::owners::Owners;

    fn store() -> Store {
        let inst = |id: &str| json!({"id": id, "type": "instance", "symbolId": "a", "transform": {"x": 5, "y": 6, "rotation": 30, "scaleX": 2, "scaleY": 2, "skew": 0}, "opacity": 1, "play": "loop", "firstFrame": 0});
        let sym = |id: &str, name: &str| json!({"id": id, "name": name, "length": 4, "origin": {"x": 0, "y": 0}, "layers": []});
        let doc = json!({
            "format": "frameling", "version": 1, "id": "d", "name": "t", "width": 64, "height": 48, "fps": 12, "length": 4, "background": "#ffffff",
            "layers": [{"id": "L", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 4, "drawingId": "d1"}]}],
            "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [inst("i1")]}},
            "symbols": {"a": sym("a", "Zed"), "b": sym("b", "Bee")}, "clips": [], "markers": [], "swatches": []
        });
        let mut s = Store::new(doc);
        s.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("L".into())), selection: Some(vec!["i1".into()]), frame: Some(0.0), ..Default::default() });
        s
    }

    fn hub() -> Rc<Hub> {
        Hub::new(Choices::new(Owners::new(), None), Queue::new(false))
    }

    #[test]
    fn the_symbols_are_listed_by_name_and_the_picked_one_is_found() {
        let s = store();
        let seen = read(&s);
        assert_eq!(seen.symbols.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["Bee", "Zed"]);
        let i = seen.inst.expect("one symbol is picked");
        assert_eq!((i.symbol_id.as_str(), i.length, i.play.as_str()), ("a", Some(4.0), "loop"));
        assert!(seen.tween.is_some_and(|t| t.tween.is_none()), "no in-betweens yet, so the panel offers to make some");
    }

    #[test]
    fn swapping_keeps_where_it_is_and_is_one_step() {
        let mut s = store();
        apply(&mut s, &hub(), None, None, Act::Swap("b".into()));
        let sh = &s.doc()["drawings"]["d1"]["shapes"][0];
        assert_eq!((sh["symbolId"].as_str(), sh["transform"]["rotation"].as_f64()), (Some("b"), Some(30.0)));
        assert_eq!(s.undo_label(), Some("Swap to \"Bee\""));
    }

    #[test]
    fn the_tint_and_the_see_through_and_the_playback_change_the_picked_symbol() {
        let mut s = store();
        let h = hub();
        let seen = read(&s);
        let i = seen.inst.as_ref();
        apply(&mut s, &h, i, None, Act::SeeThrough(25.0));
        apply(&mut s, &h, i, None, Act::TintColour("#ff0000".into()));
        apply(&mut s, &h, i, None, Act::Play("once"));
        apply(&mut s, &h, i, None, Act::FirstFrame(3.0));
        let sh = &s.doc()["drawings"]["d1"]["shapes"][0];
        assert_eq!(sh["opacity"].as_f64(), Some(0.75));
        assert_eq!((sh["tint"]["color"].as_str(), sh["tint"]["amount"].as_f64()), (Some("#ff0000"), Some(0.5)), "a new wash starts half strength");
        assert_eq!((sh["play"].as_str(), sh["firstFrame"].as_f64()), (Some("once"), Some(2.0)));
        apply(&mut s, &h, i, None, Act::TintAmount(0.0));
        assert!(s.doc()["drawings"]["d1"]["shapes"][0].get("tint").is_none(), "a wash of nothing is no wash");
    }

    /// A store with a span of in-betweens on the layer, easing in and out.
    fn tweened() -> Store {
        let inst = |id: &str, x: f64| json!({"id": id, "type": "instance", "symbolId": "a", "transform": {"x": x, "y": 0, "rotation": 0, "scaleX": 1, "scaleY": 1, "skew": 0}, "opacity": 1, "play": "loop", "firstFrame": 0});
        let doc = json!({
            "format": "frameling", "version": 1, "id": "d", "name": "t", "width": 64, "height": 48, "fps": 12, "length": 8, "background": "#ffffff",
            "layers": [{"id": "L", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [
                {"id": "c", "start": 0, "length": 4, "drawingId": "d1", "tween": {"ease": "easeInOut"}},
                {"id": "c2", "start": 4, "length": 4, "drawingId": "d2"}]}],
            "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [inst("i1", 0.0)]}, "d2": {"id": "d2", "kind": "vector", "shapes": [inst("i1", 40.0)]}},
            "symbols": {"a": {"id": "a", "name": "Zed", "length": 4, "origin": {"x": 0, "y": 0}, "layers": []}}, "clips": [], "markers": [], "swatches": []
        });
        let mut s = Store::new(doc);
        s.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("L".into())), frame: Some(0.0), ..Default::default() });
        s
    }

    fn ease_of(s: &Store) -> Value {
        s.doc()["layers"][0]["cels"][0]["tween"]["ease"].clone()
    }

    #[test]
    fn one_drag_of_a_handle_is_one_undo_step_however_far_it_travels() {
        let mut s = tweened();
        let h = hub();
        let seen = read(&s);
        let tw = seen.tween.as_ref();
        let before = s.history_list().0.len();
        for x in [0.3, 0.35, 0.4, 0.5] {
            apply(&mut s, &h, None, tw, Act::Curve(json!([x, 0.9, 0.58, 1]), Some(1)));
        }
        assert_eq!(ease_of(&s), json!([0.5, 0.9, 0.58, 1]));
        assert_eq!(s.history_list().0.len(), before + 1, "the whole drag is one step");
        s.undo();
        assert_eq!(ease_of(&s), json!("easeInOut"), "and one undo puts the old easing back");
    }

    #[test]
    fn a_second_drag_is_a_second_step() {
        let mut s = tweened();
        let h = hub();
        let seen = read(&s);
        let tw = seen.tween.as_ref();
        apply(&mut s, &h, None, tw, Act::Curve(json!([0.3, 0.9, 0.58, 1]), Some(1)));
        apply(&mut s, &h, None, tw, Act::Curve(json!([0.3, 0.9, 0.7, 1.4]), Some(2)));
        s.undo();
        assert_eq!(ease_of(&s), json!([0.3, 0.9, 0.58, 1]), "undo takes back only the last drag");
        s.undo();
        assert_eq!(ease_of(&s), json!("easeInOut"));
    }

    #[test]
    fn a_dragged_curve_is_read_back_as_a_custom_curve_and_a_preset_replaces_it() {
        let mut s = tweened();
        let h = hub();
        let seen = read(&s);
        apply(&mut s, &h, None, seen.tween.as_ref(), Act::Curve(json!([0.2, 1.5, 0.4, 1]), Some(1)));
        let seen = read(&s);
        let tw = seen.tween.as_ref().and_then(|t| t.tween.as_ref()).expect("still in-betweens");
        assert!(tw["ease"].is_array(), "stored as four numbers, like today's");
        assert_eq!(fl_doc::ease::ease_label(&tw["ease"]), "Custom curve");
        apply(&mut s, &h, None, seen.tween.as_ref(), Act::Ease("bounceOut".into()));
        assert_eq!(ease_of(&s), json!("bounceOut"));
    }

    #[test]
    fn arrow_keys_on_a_handle_share_one_step_while_they_come_quickly() {
        let mut s = tweened();
        let h = hub();
        let seen = read(&s);
        let tw = seen.tween.as_ref();
        let before = s.history_list().0.len();
        apply(&mut s, &h, None, tw, Act::Curve(json!([0.44, 0, 0.58, 1]), None));
        apply(&mut s, &h, None, tw, Act::Curve(json!([0.46, 0, 0.58, 1]), None));
        assert_eq!(s.history_list().0.len(), before + 1);
    }

    /// What the panel says with `store` and the id clash warnings egui paints over a doubled widget id (none, when each is its own).
    fn clashes_in(store: &Store) -> Vec<String> {
        use crate::app::shell::{prefs::Prefs, Shell};
        let ctx = egui::Context::default();
        let shell = Shell::with_prefs(&ctx, Prefs::default(), false);
        let (pal, look) = (shell.palette().clone(), shell.look());
        let seen = read(store);
        let mut found = Vec::new();
        for _ in 0..3 {
            let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(400.0, 900.0))), ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                let mut acts = Vec::new();
                body(ui, Skin::new(&pal, look), &seen, &mut acts);
            });
            found = crate::app::dock::idcheck::clashes(&out.shapes);
            out.textures_delta.clear();
        }
        found
    }

    #[test]
    fn no_state_of_the_panel_uses_a_widget_id_twice() {
        // A symbol picked, with and without in-betweens.
        assert_eq!(clashes_in(&store()), Vec::<String>::new());
        assert_eq!(clashes_in(&tweened_with_symbol_picked()), Vec::<String>::new());
        // Something that is not a symbol picked, on a span that could have in-betweens: the panel offers to make the pick a symbol
        // and to make in-betweens, side by side (this was the red boxed text).
        let mut plain = store();
        plain.set_ui(fl_doc::store::UiPatch { selection: Some(vec!["not-a-symbol".into()]), ..Default::default() });
        assert!(read(&plain).inst.is_none() && read(&plain).tween.is_some());
        assert_eq!(clashes_in(&plain), Vec::<String>::new());
        // Nothing picked at all.
        plain.set_ui(fl_doc::store::UiPatch { selection: Some(vec![]), ..Default::default() });
        assert_eq!(clashes_in(&plain), Vec::<String>::new());
        // In-betweens on the span, a non-symbol picked.
        let mut tw = tweened();
        tw.set_ui(fl_doc::store::UiPatch { selection: Some(vec!["not-a-symbol".into()]), ..Default::default() });
        assert_eq!(clashes_in(&tw), Vec::<String>::new());
    }

    fn tweened_with_symbol_picked() -> Store {
        let mut s = tweened();
        s.set_ui(fl_doc::store::UiPatch { selection: Some(vec!["i1".into()]), ..Default::default() });
        s
    }
}

//! The Clip flow panel (`src/flow/FlowPanel.tsx`): a box for every clip, arrows for what follows what. Drag a box's dot onto another
//! box to connect them, click an arrow to say when it happens, and Try it to watch the flow play.

use std::collections::HashMap;
use std::rc::Rc;

use egui::{pos2, vec2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use fl_doc::flow::{arrow_short, arrow_words, clean_flow, flow_layout, flow_problems, trigger_names, FlowValue, FLOW_ANY, MAX_FLOW_BLEND};
use fl_doc::flow::InputPatch;
use fl_doc::jv::{f, has, list, s, s_or_empty};
use serde_json::{json, Map, Value};

use super::Flow;
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::pointer::PointerExt;
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{layout, themed_scroll, with_alpha};

const BOX_W: f32 = 132.0;
const BOX_H: f32 = 44.0;

#[derive(Clone, PartialEq)]
enum Pick {
    Clip(String),
    Link(String),
}

pub struct FlowPanel {
    flow: Rc<Flow>,
    picked: Option<Pick>,
    link: Option<(String, Pos2)>,
    drag: Option<(String, Pos2)>,
    /// What is typed into the boxes below, by box, so "0." can be typed on the way to "0.5".
    typed: HashMap<String, String>,
    stamp: u64,
}

impl FlowPanel {
    pub fn new(flow: Rc<Flow>) -> FlowPanel {
        FlowPanel { flow, picked: None, link: None, drag: None, typed: HashMap::new(), stamp: 0 }
    }
}

/// `arrowEnds`: where a line from box `a` to box `b` leaves a and meets b (on their edges), nudged sideways for a two-way pair.
fn arrow_ends(a: Pos2, b: Pos2, bend: f32) -> (Pos2, Pos2, Pos2, f32) {
    let ca = pos2(a.x + BOX_W / 2.0, a.y + BOX_H / 2.0);
    let cb = pos2(b.x + BOX_W / 2.0, b.y + BOX_H / 2.0);
    let (dx, dy) = (cb.x - ca.x, cb.y - ca.y);
    let len = dx.hypot(dy).max(1e-6);
    let (nx, ny) = (-dy / len, dx / len);
    let edge = |c: Pos2, sx: f32, sy: f32| {
        let tx = if sx != 0.0 { BOX_W / 2.0 / sx.abs() } else { f32::INFINITY };
        let ty = if sy != 0.0 { BOX_H / 2.0 / sy.abs() } else { f32::INFINITY };
        let t = tx.min(ty);
        pos2(c.x + sx * t + nx * bend, c.y + sy * t + ny * bend)
    };
    let (ux, uy) = (dx / len, dy / len);
    let (from, to) = (edge(ca, ux, uy), edge(cb, -ux, -uy));
    let off = if bend != 0.0 { bend + 8.0 } else { 0.0 };
    (from, to, pos2((from.x + to.x) / 2.0 + nx * off, (from.y + to.y) / 2.0 + ny * off), nx)
}

fn short_name(n: &str, max: usize) -> String {
    if n.chars().count() > max { format!("{}\u{2026}", n.chars().take(max - 1).collect::<String>()) } else { n.to_string() }
}

impl Panel for FlowPanel {
    fn id(&self) -> &str {
        "clip-flow"
    }
    fn title(&self) -> &str {
        "Clip flow"
    }
    fn icon(&self) -> &str {
        "flow"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let sk = Skin::new(&pal, cx.look);
        let doc = cx.store.borrow().doc().clone();
        let full = ui.max_rect();
        ui.allocate_rect(full, Sense::hover());
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(full.shrink2(vec2(8.0, 6.0))).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut inner;
        ui.spacing_mut().item_spacing = vec2(6.0, 8.0);
        if !list(&doc, "editing").is_empty() {
            controls::tip(ui, sk, "The clip flow belongs to the main scene. Go back out of the symbol to see it.");
            return;
        }
        if list(&doc, "clips").is_empty() {
            controls::tip(ui, sk, "Clip flow decides which clip plays first and what follows what: idle until jump, jump then land, land back to idle. Make some clips first: drag across the clip row at the top of the timeline.");
            return;
        }
        themed_scroll(ui, &pal, "flow-scroll", |ui| self.body(ui, cx, sk, &doc));
    }
}

impl FlowPanel {
    fn body(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin, doc: &Value) {
        let flow = self.flow.clone();
        let pal = cx.pal.clone();
        let small = cx.look.metrics().fs_small;
        let clean = clean_flow(doc);
        let clips = list(doc, "clips").to_vec();
        let pos = flow_layout(doc, 520.0);
        let at = |id: &str| pos.iter().find(|(k, _)| k == id).map(|(_, p)| pos2(p.0 as f32, p.1 as f32)).unwrap_or(pos2(20.0, 20.0));
        let start = s(&clean, "start").map(str::to_string).unwrap_or_else(|| s_or_empty(&clips[0], "id").to_string());
        let any_shown = list(&clean, "transitions").iter().any(|t| s_or_empty(t, "from") == FLOW_ANY);
        let shown: Vec<Pos2> = pos.iter().filter(|(id, _)| id != FLOW_ANY || any_shown).map(|(_, p)| pos2(p.0 as f32, p.1 as f32)).collect();
        let width = shown.iter().fold(280.0f32, |m, p| m.max(p.x + BOX_W + 20.0));
        let height = shown.iter().fold(120.0f32, |m, p| m.max(p.y + BOX_H + 20.0));
        let inputs = list(&clean, "inputs").to_vec();
        let trying = flow.trying();
        let name_of = |id: &str| if id == FLOW_ANY { "Any clip".to_string() } else { clips.iter().find(|c| s_or_empty(c, "id") == id).map(|c| s_or_empty(c, "name").to_string()).unwrap_or_else(|| "?".into()) };

        // The bar: Try it, or what is playing and the triggers to fire.
        ui.horizontal_wrapped(|ui| {
            if let Some(cur) = &trying {
                ui.label(egui::RichText::new(format!("Playing {}", name_of(cur))).font(font(cx.look, 700, cx.look.metrics().fs)).color(pal.text));
                let mut names: Vec<String> = list(&clean, "transitions").iter().filter(|t| (s_or_empty(t, "from") == cur || (s_or_empty(t, "from") == FLOW_ANY && s_or_empty(t, "to") != cur)) && s(t, "when") == Some("trigger")).map(|t| s(t, "trigger").unwrap_or("go").to_string()).collect();
                names.dedup();
                for n in names {
                    if controls::button(ui, sk, ("fl-fire", &n), &n, false, true).on_hover_text(format!("Fire \"{n}\"")).clicked() {
                        flow.fire(&n);
                    }
                }
                if controls::button(ui, sk, "fl-stop", "Stop", false, true).clicked() {
                    flow.stop();
                }
            } else if controls::button(ui, sk, "fl-try", "Try it", false, true).tip("Plays the first clip, then follows the arrows as clips end. Trigger buttons appear while it plays.").clicked() {
                if let Err(why) = flow.start() {
                    flow.tried.borrow_mut().says.push(why);
                }
            }
        });
        if trying.is_some() && !inputs.is_empty() {
            let values = flow.tried.borrow().values.clone();
            ui.horizontal_wrapped(|ui| {
                for i in &inputs {
                    let name = s_or_empty(i, "name").to_string();
                    if s(i, "kind") == Some("toggle") {
                        let on = matches!(values.get(&name), Some(FlowValue::On(true)));
                        if controls::button(ui, sk, ("fl-sw", &name), &format!("{name}: {}", if on { "on" } else { "off" }), false, true).tip(format!("Turn {name} {}", if on { "off" } else { "on" })).clicked() {
                            flow.set_input(&name, FlowValue::On(!on));
                        }
                    } else {
                        let cur = match values.get(&name) {
                            Some(FlowValue::Number(n)) => *n,
                            _ => 0.0,
                        };
                        if let Some(v) = self.number_box(ui, sk, &format!("try-{name}"), &name, cur, 80.0) {
                            flow.set_input(&name, FlowValue::Number(v));
                        }
                    }
                }
            });
        }

        // The graph, scaled down to fit a narrow panel.
        let avail = ui.available_width();
        let scale = (avail / width).min(1.0);
        let (area, _) = ui.allocate_exact_size(vec2(width * scale, height * scale), Sense::hover());
        let to_screen = |p: Pos2| pos2(area.left() + p.x * scale, area.top() + p.y * scale);
        let from_screen = |p: Pos2| pos2((p.x - area.left()) / scale, (p.y - area.top()) / scale);
        let p = ui.painter().with_clip_rect(area.expand(2.0).intersect(ui.clip_rect()));
        p.rect_filled(area, CornerRadius::same(cx.look.metrics().radius_small.round() as u8), with_alpha(pal.panel_2, 0.6));
        let line_col = pal.muted;
        // The arrows, under the boxes.
        let mut acts: Vec<Act> = Vec::new();
        let mut labels: Vec<(Pos2, std::sync::Arc<egui::Galley>)> = Vec::new();
        for t in list(&clean, "transitions") {
            let (tf, tt) = (s_or_empty(t, "from"), s_or_empty(t, "to"));
            let two_way = list(&clean, "transitions").iter().any(|u| s_or_empty(u, "from") == tt && s_or_empty(u, "to") == tf);
            let (from, to, mid, nx) = arrow_ends(at(tf), at(tt), if two_way { 7.0 } else { 0.0 });
            let (a, b) = (to_screen(from), to_screen(to));
            let id = s_or_empty(t, "id").to_string();
            let on = self.picked == Some(Pick::Link(id.clone()));
            let col = if on { pal.accent } else { line_col };
            let w = if on { 2.5 } else { 1.6 };
            if s(t, "when") == Some("end") {
                p.line_segment([a, b], Stroke::new(w, col));
            } else {
                p.extend(Shape::dashed_line(&[a, b], Stroke::new(w, col), 5.0 * scale.max(0.6), 4.0 * scale.max(0.6)));
            }
            arrow_head(&p, a, b, col, 7.0);
            let label = short_name(&arrow_short(t), 26);
            let g = layout(&p, &label, font(cx.look, 400, small), if on { pal.text } else { pal.muted });
            let m = to_screen(mid);
            let lp = if two_way && nx > 0.3 { pos2(m.x, m.y - g.size().y / 2.0 + 4.0) } else if two_way && nx < -0.3 { pos2(m.x - g.size().x, m.y - g.size().y / 2.0 + 4.0) } else { pos2(m.x - g.size().x / 2.0, m.y - g.size().y - 3.0) };
            labels.push((lp, g));
            // The hit: a fat line.
            let hit = Rect::from_two_pos(a, b).expand(6.0);
            let resp = ui.interact(hit, Id::unique(("fl-link", &id)), Sense::click());
            let near = resp.interact_pointer_pos().or(ui.input(|i| i.pointer.hover_pos())).is_some_and(|pt| dist_to_segment(pt, a, b) < 7.0);
            if near {
                resp.clone().hand().tip(format!("{} to {}, {}", name_of(tf), name_of(tt), arrow_words(t)));
                if resp.clicked() {
                    acts.push(Act::Pick(Some(Pick::Link(id.clone()))));
                }
            }
        }
        // The line being drawn.
        if let Some((from, to)) = &self.link {
            let a = to_screen(pos2(at(from).x + BOX_W, at(from).y + BOX_H / 2.0));
            p.line_segment([a, to_screen(*to)], Stroke::new(1.6, pal.accent));
            arrow_head(&p, a, to_screen(*to), pal.accent, 7.0);
        }
        // The boxes.
        let mut boxes: Vec<(String, bool)> = clips.iter().map(|c| (s_or_empty(c, "id").to_string(), false)).collect();
        if any_shown {
            boxes.push((FLOW_ANY.to_string(), true));
        }
        for (id, is_any) in &boxes {
            let origin = at(id);
            let r = Rect::from_min_size(to_screen(origin), vec2(BOX_W * scale, BOX_H * scale));
            let on = self.picked == Some(Pick::Clip(id.clone()));
            let playing = trying.as_deref() == Some(id.as_str());
            let resp = ui.interact(r, Id::unique(("fl-box", id)), Sense::click_and_drag()).hand();
            let rad = CornerRadius::same((10.0 * scale).round().max(3.0) as u8);
            p.rect_filled(r, rad, if playing { pal.chosen_bg } else { pal.raised });
            let edge = if on { pal.accent } else if playing { pal.focus } else { pal.line };
            if *is_any {
                p.extend(Shape::dashed_line(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()], Stroke::new(1.5, edge), 6.0 * scale, 4.0 * scale));
            } else {
                p.rect_stroke(r, rad, Stroke::new(if on { 2.0 } else { 1.0 }, edge), StrokeKind::Inside);
            }
            let (name, sub) = if *is_any {
                ("Any clip".to_string(), "from every clip".to_string())
            } else {
                let c = clips.iter().find(|c| s_or_empty(c, "id") == id).unwrap();
                let frames = (f(c, "end") - f(c, "start")).abs() + 1.0;
                (short_name(s_or_empty(c, "name"), 14), format!("{} frames{}", frames, if has(c, "loop") { ", loops" } else { "" }))
            };
            let mut tx = r.left() + 12.0 * scale;
            if !*is_any && *id == start {
                // The star that says this clip plays first.
                let c = pos2(r.left() + 15.0 * scale, r.top() + 13.0 * scale);
                let pts: Vec<Pos2> = (0..10).map(|k| {
                    let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::PI / 5.0;
                    let rad = if k % 2 == 0 { 7.0 } else { 3.0 } * scale.max(0.7);
                    pos2(c.x + rad * a.cos(), c.y + rad * a.sin())
                }).collect();
                p.add(Shape::convex_polygon(pts, pal.sunny, Stroke::new(1.0, pal.sunny_deep)));
                tx = r.left() + 26.0 * scale;
            }
            let g = layout(&p, &name, font(cx.look, 700, small * scale.max(0.75)), if playing { pal.chosen_fg } else { pal.text });
            p.galley(pos2(tx, r.top() + 6.0 * scale), g, Color32::PLACEHOLDER);
            let g = layout(&p, &sub, font(cx.look, 400, (small - 1.0) * scale.max(0.75)), if playing { with_alpha(pal.chosen_fg, 0.75) } else { pal.muted });
            p.galley(pos2(r.left() + 12.0 * scale, r.top() + 25.0 * scale), g, Color32::PLACEHOLDER);
            // The port: drag it onto another box.
            let port = Rect::from_center_size(pos2(r.right(), r.center().y), vec2(16.0, 16.0));
            p.circle_filled(port.center(), 6.0, pal.accent);
            p.circle_stroke(port.center(), 6.0, Stroke::new(1.5, pal.panel));
            let port_resp = ui.interact(port, Id::unique(("fl-port", id)), Sense::drag()).hand().tip(if *is_any { "Drag onto a clip to play it from any clip" } else { "Drag onto another clip to go there next" });
            if port_resp.drag_started() {
                self.link = Some((id.clone(), origin));
            }
            if port_resp.dragged() {
                if let (Some((from, _)), Some(pt)) = (self.link.clone(), port_resp.interact_pointer_pos()) {
                    self.link = Some((from, from_screen(pt)));
                }
            }
            if port_resp.drag_stopped() {
                if let Some((from, to)) = self.link.take() {
                    let target = clips.iter().find(|c| {
                        let o = at(s_or_empty(c, "id"));
                        to.x >= o.x && to.x <= o.x + BOX_W && to.y >= o.y && to.y <= o.y + BOX_H
                    });
                    if let Some(t) = target.filter(|t| s_or_empty(t, "id") != from) {
                        acts.push(Act::Connect(from, s_or_empty(t, "id").to_string()));
                    }
                }
            }
            // The box itself: click to pick, drag to move.
            if resp.clicked() || resp.drag_started() {
                acts.push(Act::Pick(Some(Pick::Clip(id.clone()))));
            }
            if resp.drag_started() {
                if let Some(pt) = resp.interact_pointer_pos() {
                    let q = from_screen(pt);
                    self.drag = Some((id.clone(), pos2(q.x - origin.x, q.y - origin.y)));
                    self.stamp += 1;
                }
            }
            if resp.dragged() {
                if let (Some((did, d)), Some(pt)) = (self.drag.clone(), resp.interact_pointer_pos()) {
                    if did == *id {
                        let q = from_screen(pt);
                        acts.push(Act::Place(did.clone(), (q.x - d.x) as f64, (q.y - d.y) as f64, format!("flow-box-{did}-{}", self.stamp)));
                    }
                }
            }
            if resp.drag_stopped() {
                self.drag = None;
            }
            if resp.hovered() && !*is_any {
                if let Some(c) = clips.iter().find(|c| s_or_empty(c, "id") == id) {
                    resp.clone().tip(format!("{}, {} frames{}{}", s_or_empty(c, "name"), (f(c, "end") - f(c, "start")).abs() + 1.0, if has(c, "loop") { ", loops" } else { "" }, if *id == start { ", plays first" } else { "" }));
                }
            }
        }
        // The words on the arrows, over everything so a box never hides one.
        for (lp, g) in labels {
            let r = Rect::from_min_size(lp, g.size()).expand2(vec2(3.0, 1.0));
            p.rect_filled(r, CornerRadius::same(3), with_alpha(pal.panel, 0.85));
            p.galley(lp, g, Color32::PLACEHOLDER);
        }
        if ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.hover_pos()).is_some_and(|pt| area.contains(pt)) && !acts.iter().any(|a| matches!(a, Act::Pick(_))) {
            let over_box = boxes.iter().any(|(id, _)| Rect::from_min_size(to_screen(at(id)), vec2(BOX_W * scale, BOX_H * scale)).contains(ui.input(|i| i.pointer.hover_pos()).unwrap_or(Pos2::ZERO)));
            if !over_box && self.link.is_none() {
                acts.push(Act::Pick(None));
            }
        }

        // What is picked: an arrow or a clip.
        let sel = if let Some(Pick::Link(id)) = &self.picked { list(&clean, "transitions").iter().find(|t| s_or_empty(t, "id") == id).cloned() } else { None };
        let sel_clip = if let Some(Pick::Clip(id)) = &self.picked { clips.iter().find(|c| s_or_empty(c, "id") == id).cloned() } else { None };
        if let Some(t) = sel {
            self.arrow_editor(ui, cx, sk, doc, &t, &inputs, &name_of);
        } else if let Some(c) = sel_clip {
            let id = s_or_empty(&c, "id").to_string();
            controls::head(ui, sk, &s_or_empty(&c, "name").to_string(), None);
            if id != start {
                if controls::button(ui, sk, "fl-first", "Play this one first", false, true).clicked() {
                    flow.ops.make_start(&id);
                }
            } else {
                controls::tip(ui, sk, "This clip plays first (the star).");
            }
            if controls::button(ui, sk, "fl-fromany", "Play this from any clip", false, true).tip("Draws an arrow from Any clip to this one, so it can play from anywhere (a hurt clip)").clicked() {
                acts.push(Act::Connect(FLOW_ANY.to_string(), id.clone()));
            }
            let others: Vec<&Value> = clips.iter().filter(|x| s_or_empty(x, "id") != id).collect();
            if !others.is_empty() {
                let names: Vec<&str> = std::iter::once("Pick a clip...").chain(others.iter().map(|c| s_or_empty(c, "name"))).collect();
                if let Some(i) = controls::choice_rows(ui, sk, ("fl-then", &id), "Then go to", &names, 0, true, 2).filter(|i| *i > 0) {
                    acts.push(Act::Connect(id.clone(), s_or_empty(others[i - 1], "id").to_string()));
                }
            }
            controls::tip(ui, sk, "Drag its dot onto another clip to say what comes next, or pick one in Then go to.");
        } else if self.picked == Some(Pick::Clip(FLOW_ANY.to_string())) {
            controls::head(ui, sk, "Any clip", None);
            controls::tip(ui, sk, "Arrows from here play from whichever clip is playing, like a hurt clip. Drag its dot onto a clip, or click an arrow to say when.");
            if list(&clean, "transitions").iter().any(|t| s_or_empty(t, "from") != FLOW_ANY) {
                let cur = if clean.get("anyFirst") == Some(&Value::Bool(false)) { 1 } else { 0 };
                if let Some(i) = controls::choice(ui, sk, "fl-anyfirst", "If a clip's own arrow is ready too", &["Any clip goes first", "The clip's own goes first"], cur, true) {
                    flow.ops.set_any_first_now(i == 0);
                }
            }
        } else {
            controls::tip(ui, sk, "Drag a clip's dot onto another clip to say what comes next. Click an arrow to choose when: at the end, on a trigger like \"jump\", or as soon as an input says so. The star plays first.");
        }

        // The inputs.
        controls::head(ui, sk, "Inputs", None);
        if inputs.is_empty() {
            controls::tip(ui, sk, "Inputs are values your game sets while it plays, like speed or grounded. Arrows can check them.");
        }
        for i in &inputs {
            let name = s_or_empty(i, "name").to_string();
            let toggle = s(i, "kind") == Some("toggle");
            let mut txt = self.typed.get(&format!("in-{name}")).cloned().unwrap_or_else(|| name.clone());
            ui.horizontal(|ui| {
                let resp = controls::text_box(ui, sk, Id::unique(("fl-in-name", &name)), &mut txt, 110.0, false, false, true);
                self.typed.insert(format!("in-{name}"), txt.clone());
                if resp.lost_focus() && !txt.trim().is_empty() && txt != name {
                    acts.push(Act::EditInput(name.clone(), InputPatch { name: Some(txt.clone()), ..Default::default() }, None));
                    self.typed.remove(&format!("in-{name}"));
                }
                if toggle {
                    let on = i.get("start") == Some(&Value::Bool(true));
                    if controls::toggle(ui, sk, ("fl-start", &name), "starts on", on, true) {
                        acts.push(Act::EditInput(name.clone(), InputPatch { start: Some(Some(json!(!on))), ..Default::default() }, None));
                    }
                } else {
                    let cur = i.get("start").and_then(Value::as_f64).unwrap_or(0.0);
                    if let Some(v) = self.number_box(ui, sk, &format!("start-{name}"), "starts at", cur, 70.0) {
                        acts.push(Act::EditInput(name.clone(), InputPatch { start: Some(Some(json!(v))), ..Default::default() }, Some(format!("start-{name}"))));
                    }
                }
                if x_button(ui, cx, sk, &format!("Remove input {name}")) {
                    acts.push(Act::DeleteInput(name.clone()));
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if controls::button(ui, sk, "fl-add-toggle", "Add on/off", false, true).tip("A switch the game sets: grounded, hurt, crouching").clicked() {
                acts.push(Act::AddInput("toggle"));
            }
            if controls::button(ui, sk, "fl-add-number", "Add number", false, true).tip("A number the game sets: speed, health").clicked() {
                acts.push(Act::AddInput("number"));
            }
        });
        for w in flow_problems(doc) {
            controls::tip(ui, sk, &w);
        }
        self.apply(acts);
    }

    /// A number the person can type "0." into on the way to "0.5": it only says so when what is typed is a number.
    fn number_box(&mut self, ui: &mut Ui, sk: Skin, key: &str, label: &str, value: f64, width: f32) -> Option<f64> {
        let id = Id::unique(("fl-num", key));
        let focused = ui.memory(|m| m.has_focus(id));
        let shown = fmt_num(value);
        let entry = self.typed.entry(key.to_string()).or_insert_with(|| shown.clone());
        if !focused && entry.parse::<f64>().ok() != Some(value) {
            *entry = shown;
        }
        let mut text = entry.clone();
        let out = ui.vertical(|ui| {
            controls::head(ui, sk, label, None);
            controls::text_box(ui, sk, id, &mut text, width, false, false, true)
        });
        *entry = text.clone();
        if out.inner.changed() {
            return text.trim().parse::<f64>().ok().filter(|n| n.is_finite());
        }
        None
    }

    fn arrow_editor(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin, doc: &Value, t: &Value, inputs: &[Value], name_of: &dyn Fn(&str) -> String) {
        let flow = self.flow.clone();
        let id = s_or_empty(t, "id").to_string();
        let (tf, tt) = (s_or_empty(t, "from").to_string(), s_or_empty(t, "to").to_string());
        controls::head(ui, sk, &format!("{} to {}", name_of(&tf), name_of(&tt)), None);
        let when = s_or_empty(t, "when");
        let mut opts: Vec<(&str, &str)> = Vec::new();
        if tf != FLOW_ANY {
            opts.push(("end", "At the end"));
        }
        opts.push(("trigger", "On a trigger"));
        opts.push(("now", "As soon as"));
        let labels: Vec<&str> = opts.iter().map(|o| o.1).collect();
        let cur = opts.iter().position(|o| o.0 == when).unwrap_or(0);
        if let Some(i) = controls::choice(ui, sk, ("fl-when", &id), "Goes there", &labels, cur, true) {
            let mut m = Map::new();
            m.insert("when".into(), opts[i].0.into());
            flow.ops.edit_transition(&id, &m, None);
        }
        if when == "trigger" {
            let key = format!("trig-{id}");
            let now = s(t, "trigger").unwrap_or("").to_string();
            let mut text = self.typed.entry(key.clone()).or_insert_with(|| now.clone()).clone();
            if !ui.memory(|m| m.has_focus(Id::unique(("fl-trig", &id)))) && text != now {
                text = now.clone();
            }
            controls::head(ui, sk, "Trigger name", None);
            let resp = controls::text_box(ui, sk, Id::unique(("fl-trig", &id)), &mut text, ui.available_width(), false, false, true);
            self.typed.insert(key, text.clone());
            if resp.changed() {
                let mut m = Map::new();
                m.insert("trigger".into(), text.clone().into());
                flow.ops.edit_transition(&id, &m, Some(&format!("trigger-{id}")));
            }
            let names = trigger_names(doc);
            if !names.is_empty() {
                controls::tip(ui, sk, &format!("Triggers in use: {}", names.join(", ")));
            }
        }
        controls::head(ui, sk, if when == "now" { "When" } else { "Only if" }, None);
        let checks = list(t, "conditions").to_vec();
        if checks.is_empty() {
            controls::tip(ui, sk, if when == "now" { "Add a check, like speed is above 0.5. With none, this arrow never goes." } else { "No checks: it always goes." });
        }
        for (i, c) in checks.iter().enumerate() {
            let inp = s_or_empty(c, "input").to_string();
            let known = inputs.iter().any(|x| s_or_empty(x, "name") == inp);
            let kind = inputs.iter().find(|x| s_or_empty(x, "name") == inp).map(|x| s_or_empty(x, "kind").to_string()).unwrap_or_else(|| if matches!(c.get("value"), Some(Value::Bool(_))) { "toggle".into() } else { "number".into() });
            let mut names: Vec<String> = inputs.iter().map(|x| s_or_empty(x, "name").to_string()).collect();
            if !known {
                names.insert(0, format!("{inp} (gone)"));
            }
            let sel = if known { names.iter().position(|n| *n == inp).unwrap_or(0) } else { 0 };
            let nr: Vec<&str> = names.iter().map(String::as_str).collect();
            ui.horizontal_wrapped(|ui| {
                if let Some(k) = controls::choice_rows(ui, sk, ("fl-cin", &id, i), &format!("Check {}", i + 1), &nr, sel, true, 3) {
                    let pick = if known { names[k].clone() } else if k == 0 { inp.clone() } else { names[k].clone() };
                    let mut m = Map::new();
                    m.insert("input".into(), pick.into());
                    flow.ops.edit_condition(&id, i, &m, None);
                }
                if x_button(ui, cx, sk, &format!("Remove check {}", i + 1)) {
                    flow.ops.delete_condition(&id, i);
                }
            });
            if kind == "toggle" {
                let on = match c.get("value") {
                    Some(Value::Bool(v)) => if s(c, "op") == Some("!=") { !v } else { *v },
                    _ => true,
                };
                if let Some(k) = controls::choice(ui, sk, ("fl-cval", &id, i), "On or off", &["is on", "is off"], if on { 0 } else { 1 }, true) {
                    let mut m = Map::new();
                    m.insert("op".into(), "==".into());
                    m.insert("value".into(), Value::Bool(k == 0));
                    flow.ops.edit_condition(&id, i, &m, None);
                }
            } else {
                const OPS: [(&str, &str); 6] = [(">", "is above"), (">=", "is at least"), ("<", "is below"), ("<=", "is at most"), ("==", "is"), ("!=", "is not")];
                let cur = OPS.iter().position(|o| o.0 == s_or_empty(c, "op")).unwrap_or(0);
                let labels: Vec<&str> = OPS.iter().map(|o| o.1).collect();
                if let Some(k) = controls::choice_rows(ui, sk, ("fl-cop", &id, i), "How it compares", &labels, cur, true, 3) {
                    let mut m = Map::new();
                    m.insert("op".into(), OPS[k].0.into());
                    flow.ops.edit_condition(&id, i, &m, None);
                }
                let cur = c.get("value").and_then(Value::as_f64).unwrap_or(0.0);
                if let Some(v) = self.number_box(ui, sk, &format!("cond-{id}-{i}"), "The number to compare with", cur, 90.0) {
                    let mut m = Map::new();
                    m.insert("value".into(), json!(v));
                    flow.ops.edit_condition(&id, i, &m, Some(&format!("cond-{id}-{i}")));
                }
            }
        }
        if controls::button(ui, sk, ("fl-addcheck", &id), "Add a check", false, !inputs.is_empty()).tip(if inputs.is_empty() { "Add an input first (below the graph)" } else { "Add a check on one of your inputs" }).clicked() {
            flow.ops.add_condition(&id);
        }
        let blend = t.get("blend").and_then(Value::as_f64).unwrap_or(0.0);
        if let Some(v) = self.number_box(ui, sk, &format!("blend-{id}"), "Fade (seconds)", blend, 90.0) {
            let mut m = Map::new();
            m.insert("blend".into(), json!(v.clamp(0.0, MAX_FLOW_BLEND)));
            flow.ops.edit_transition(&id, &m, Some(&format!("blend-{id}")));
        }
        controls::tip(ui, sk, "0 is a straight cut. A fade mixes the old clip into the new one. Godot and Interactives fade; Try it cuts.");
        if controls::button(ui, sk, ("fl-remove", &id), "Remove this arrow", false, true).clicked() {
            flow.ops.delete_transition(&id);
            self.picked = None;
        }
    }

    fn apply(&mut self, acts: Vec<Act>) {
        let flow = self.flow.clone();
        for a in acts {
            match a {
                Act::Pick(p) => self.picked = p,
                Act::Connect(from, to) => {
                    if let Some(id) = flow.ops.connect_clips(&from, &to) {
                        self.picked = Some(Pick::Link(id));
                    }
                }
                Act::Place(id, x, y, key) => flow.ops.place_box(&id, x, y, &key),
                Act::EditInput(name, patch, key) => flow.ops.edit_input(&name, &patch, key.as_deref()),
                Act::DeleteInput(name) => flow.ops.delete_input(&name),
                Act::AddInput(kind) => {
                    flow.ops.add_input(kind);
                }
            }
        }
    }
}

enum Act {
    Pick(Option<Pick>),
    Connect(String, String),
    Place(String, f64, f64, String),
    EditInput(String, InputPatch, Option<String>),
    DeleteInput(String),
    AddInput(&'static str),
}

fn fmt_num(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }
}

fn arrow_head(p: &egui::Painter, from: Pos2, to: Pos2, col: Color32, size: f32) {
    let d = (to - from).normalized();
    if !d.x.is_finite() {
        return;
    }
    let n = vec2(-d.y, d.x);
    p.add(Shape::convex_polygon(vec![to, to - d * size + n * size * 0.5, to - d * size - n * size * 0.5], col, Stroke::NONE));
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() < 1e-6 { 0.0 } else { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) };
    (a + ab * t - p).length()
}

fn x_button(ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin, tip: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
    let resp = ui.interact(r, Id::unique(("fl-x", tip)), Sense::click()).hand().tip(tip);
    if resp.hovered() {
        ui.painter().rect_filled(r, crate::app::shell::theme::control_radius(), sk.pal.hover_bg);
    }
    cx.shell.icons_mut().paint_at(ui, "close", r.center(), 12.0, sk.pal.muted);
    resp.clicked()
}

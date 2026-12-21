//! The Text options (`src/text/TextPanel.tsx`): what new text starts with, and the selected text's words' font and look, its
//! animations, Put on a curve and Convert to shapes. Changing a field changes the picked text in one undo step (a slider's drag is
//! one step) and what the next new text starts with, as today's does.

use super::{fmt, GAP};
use crate::app::ask::ToastOpts;
use crate::app::controls::font_picker::{font_entries, font_picker_live, Entry, Picked};
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::PanelCx;
use crate::app::draw::text::{defaults, set_defaults};
use crate::app::draw::text_look::{highlighted, set_pixel_look, shown, shown_style, try_look};
use crate::app::draw::text_ops as ops;
use egui::Ui;
use fl_doc::jv::{f_or, s};
use fl_text::parts::Look;
use fl_text::anim::{anim_info, Kind, TEXT_ANIMS};
use serde_json::{json, Value};

const WEIGHTS: [(f64, &str); 5] = [(300.0, "Light"), (400.0, "Regular"), (600.0, "Semi-bold"), (700.0, "Bold"), (900.0, "Black")];
const ALIGNS: [(&str, &str); 3] = [("left", "Left"), ("center", "Middle"), ("right", "Right")];
const UNITS: [(&str, &str); 3] = [("letter", "Letters"), ("word", "Words"), ("line", "Lines")];
const ORDERS: [(&str, &str); 4] = [("forward", "In order"), ("backward", "Backwards"), ("middle", "From the middle"), ("random", "Shuffled")];
const WAYS: [(&str, &str); 2] = [("in", "In"), ("out", "Out")];

fn at(list: &[(&str, &str)], word: &str) -> usize {
    list.iter().position(|(w, _)| *w == word).unwrap_or(0)
}

fn weight_at(w: f64) -> usize {
    WEIGHTS.iter().enumerate().min_by(|a, b| (a.1 .0 - w).abs().partial_cmp(&(b.1 .0 - w).abs()).unwrap()).map(|(i, _)| i).unwrap_or(1)
}

/// What a text field of the options (or of the tool bar) does: the next new text starts with it, and the picked text takes it in one undo step.
pub(super) mod apply {
    use super::*;

    fn say(cx: &mut PanelCx<'_>, r: Result<(), &'static str>) {
        if let Err(why) = r {
            cx.shell.asks.toast(why, ToastOpts::default());
        }
    }

    /// Some letters highlighted change by themselves, and what new text starts with stays as it was.
    fn look(cx: &mut PanelCx<'_>, label: &str, key: Option<String>, picked: Option<&Value>, look: Look, start: impl FnOnce(&mut crate::app::draw::text::TextDefaults)) {
        let part = highlighted(picked.and_then(|t| s(t, "id")));
        if part.is_none() {
            set_defaults(start);
        }
        // A run of the same change to the same letters is one undo step.
        let key = key.and_then(|k| picked.and_then(|t| s(t, "id")).map(|id| format!("{k}-{id}-{part:?}")));
        say(cx, ops::change_look(&mut cx.store.borrow_mut(), label, key, &look));
    }

    /// The font button's answer: `stepped` to with the arrows, a run of fonts is one undo step.
    pub fn font(cx: &mut PanelCx<'_>, picked: Option<&Value>, f: Picked) {
        try_look(f.trying.clone().map(|f| Look { font: Some(f), ..Default::default() }));
        let stepped = f.stepped;
        if let Some(f) = f.pick {
            let key = stepped.then(|| "text-font".to_string());
            look(cx, "Text font", key, picked, Look { font: Some(f.clone()), ..Default::default() }, |t| t.font = f);
        }
    }

    pub fn size(cx: &mut PanelCx<'_>, picked: Option<&Value>, v: f64) {
        let v = v.round().max(1.0);
        look(cx, "Text size", Some("text-size".into()), picked, Look { size: Some(v), ..Default::default() }, |t| t.size = v);
    }

    pub fn weight(cx: &mut PanelCx<'_>, picked: Option<&Value>, w: f64) {
        look(cx, "Text weight", None, picked, Look { weight: Some(w), ..Default::default() }, |t| t.weight = w);
    }

    /// A narrower or wider face of the family (condensed, expanded), where it has one.
    pub fn width(cx: &mut PanelCx<'_>, picked: Option<&Value>, w: f64) {
        look(cx, "Text width", None, picked, Look { stretch: Some(w), ..Default::default() }, |_| {});
    }

    pub fn italic(cx: &mut PanelCx<'_>, picked: Option<&Value>, on: bool) {
        look(cx, "Text italic", None, picked, Look { italic: Some(on), ..Default::default() }, |_| {});
    }

    pub fn align(cx: &mut PanelCx<'_>, a: String) {
        set_defaults(|t| t.align = a.clone());
        say(cx, ops::update_texts(&mut cx.store.borrow_mut(), "Text alignment", None, None, move |t| t["align"] = json!(a)));
    }
}

/// The widths the Width box offers for a family: those it has here, and the one the text has now even when the family lacks it.
pub(super) fn width_choices(font: &str, now: f64) -> Vec<f64> {
    let mut list = fl_text::fonts::widths(font);
    if !list.contains(&now) {
        list.push(now);
        list.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    }
    list
}

/// What a size says when the letters have more than one.
pub(super) const MIXED: &str = "Mixed";

/// The font button's words for text in this font, or in several.
pub(super) fn font_now(font: &str, several: bool) -> Entry {
    let e = Entry::font(font);
    if several { Entry::several(e) } else { e }
}

pub(super) fn size_words(size: f64, several: bool) -> String {
    if several { MIXED.into() } else { format!("{}px", fmt(size)) }
}

/// The same for pixel text.
pub(super) fn pixel_font_now(t: &fl_text::pixel::PixelTextStyle, mixed: fl_text::parts::Mixed) -> Entry {
    let e = crate::app::draw::pixel_text::font_entry(&t.font);
    if mixed.font { Entry::several(e) } else { e }
}

/// The pixel text font button's answer.
pub(super) fn pixel_font(f: Picked) {
    try_look(f.trying.map(|f| Look { font: Some(f), ..Default::default() }));
    if let Some(f) = f.pick {
        set_pixel_look(Look { font: Some(f), ..Default::default() });
    }
}

/// The weights and alignments the text fields offer, with the word for each.
pub(super) fn weights() -> &'static [(f64, &'static str)] {
    &WEIGHTS
}

pub(super) fn aligns() -> &'static [(&'static str, &'static str)] {
    &ALIGNS
}

pub(super) fn weight_index(w: f64) -> usize {
    weight_at(w)
}

pub(super) fn align_index(a: &str) -> usize {
    at(&ALIGNS, a)
}

impl super::ToolOptionsPanel {
    /// The Text tool's options on a pixel layer (`PixelTextOptions.tsx`): the font, the size in whole pixels, bold, spacing and line up.
    pub(super) fn pixel_text(&mut self, ui: &mut Ui, sk: Skin) {
        use crate::app::draw::pixel_text::{font_choices, set_style};
        use fl_text::pixel::{PixelAlign, MAX_LINE_GAP, SLIDER_SCALE, MAX_SIZE, MAX_SPACING, MIN_LINE_GAP, MIN_SCALE, MIN_SIZE};
        let (t, mixed) = shown_style();
        controls::tip(ui, sk, "Click on the picture and type. Press Esc when you're done.");
        ui.add_space(GAP);
        if !controls::is_hidden(&"pxt-font") {
            controls::head(ui, sk, "Font", None);
            ui.add_space(4.0);
            let w = ui.available_width();
            let f = font_picker_live(ui, sk, "pxt-font", w, &pixel_font_now(&t, mixed), || font_choices(&t.font));
            pixel_font(f);
            ui.add_space(GAP);
        }
        if t.font.is_builtin() {
            let shown = if mixed.size { MIXED.to_string() } else if t.scale == 1 { "Normal".to_string() } else { format!("{} times bigger", t.scale) };
            if let Some(v) = slider(ui, sk, "pxt-size", "Size", t.scale as f64, &SliderSpec::new(MIN_SCALE as f64, (t.scale.max(SLIDER_SCALE)) as f64).step(1.0), &shown, true).value {
                set_pixel_look(Look { scale: Some(v.round()), ..Default::default() });
            }
        } else {
            let shown = if mixed.size { MIXED.to_string() } else { format!("{} pixels tall", t.size) };
            if let Some(v) = slider(ui, sk, "pxt-px", "Size", t.size as f64, &SliderSpec::new(MIN_SIZE as f64, MAX_SIZE as f64).step(1.0), &shown, true).value {
                set_pixel_look(Look { size: Some(v.round()), ..Default::default() });
            }
        }
        ui.add_space(GAP);
        if controls::toggle(ui, sk, "pxt-bold", "Bold", t.bold, true) {
            set_pixel_look(Look { bold: Some(!t.bold), ..Default::default() });
        }
        if !t.font.is_builtin() {
            ui.add_space(GAP);
            if controls::toggle(ui, sk, "pxt-italic", "Italic", t.italic, true) {
                set_pixel_look(Look { italic: Some(!t.italic), ..Default::default() });
            }
        }
        ui.add_space(GAP);
        let shown = format!("{} pixel{} extra", t.spacing, if t.spacing == 1 { "" } else { "s" });
        if let Some(v) = slider(ui, sk, "pxt-spacing", "Letter spacing", t.spacing as f64, &SliderSpec::new(0.0, MAX_SPACING as f64).step(1.0), &shown, true).value {
            set_style(|s| s.spacing = v.round() as i64);
        }
        ui.add_space(GAP);
        let g = t.line_gap;
        let shown = match g {
            0 => "Usual".to_string(),
            g if g > 0 => format!("{g} row{} extra", if g == 1 { "" } else { "s" }),
            g => format!("{} row{} closer", -g, if g == -1 { "" } else { "s" }),
        };
        if let Some(v) = slider(ui, sk, "pxt-linegap", "Line spacing", g as f64, &SliderSpec::new(MIN_LINE_GAP as f64, MAX_LINE_GAP as f64).step(1.0), &shown, true).value {
            set_style(|s| s.line_gap = v.round() as i64);
        }
        ui.add_space(GAP);
        let at = match t.align {
            PixelAlign::Left => 0,
            PixelAlign::Center => 1,
            PixelAlign::Right => 2,
        };
        if let Some(i) = controls::choice(ui, sk, "pxt-align", "Line up", &["Left", "Middle", "Right"], at, true) {
            set_style(|s| s.align = [PixelAlign::Left, PixelAlign::Center, PixelAlign::Right][i]);
        }
        ui.add_space(4.0);
        controls::tip(ui, sk, "Alt and the arrow keys nudge the words one pixel. Click finished words to type into them again.");
    }

    /// The Text tool's options, and the picked text's.
    pub(super) fn text(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin) {
        let picked = ops::selected_texts(&cx.store.borrow());
        let one = picked.first().cloned();
        let d = defaults();
        let say = |cx: &mut PanelCx<'_>, r: Result<(), &'static str>| {
            if let Err(why) = r {
                cx.shell.asks.toast(why, ToastOpts::default());
            }
        };
        if !self.in_text_panel {
            controls::tip(ui, sk, if one.is_some() { "These change the picked text, and what the next new text starts with." } else { "Click the page and type. These are what the new text starts with; pick some text to change it." });
            ui.add_space(GAP);
        }
        // Font.
        let (now, mixed) = one.as_ref().map(shown).unwrap_or_default();
        let font = now.font.clone().unwrap_or_else(|| d.font.clone());
        if !controls::is_hidden(&"text-font") {
            controls::head(ui, sk, "Font", None);
            ui.add_space(4.0);
            let w = ui.available_width();
            let f = font_picker_live(ui, sk, "text-font", w, &font_now(&font, mixed.font), || font_entries(&font));
            apply::font(cx, one.as_ref(), f);
        }
        ui.add_space(GAP);
        // Size.
        let size = now.size.unwrap_or(d.size);
        let o = slider(ui, sk, "text-size", "Size", size, &SliderSpec::new(6.0, 400.0).curved(400.0).step(1.0), &size_words(size, mixed.size), true);
        if let Some(v) = o.value {
            apply::size(cx, one.as_ref(), v);
        }
        ui.add_space(GAP);
        // Weight and italic.
        let weight = now.weight.unwrap_or(d.weight);
        let labels: Vec<&str> = WEIGHTS.iter().map(|w| w.1).collect();
        if let Some(i) = controls::choice(ui, sk, "text-weight", "Weight", &labels, weight_at(weight), true) {
            apply::weight(cx, one.as_ref(), WEIGHTS[i].0);
        }
        ui.add_space(GAP);
        // Width: only for a family that comes in more than one (or text already set to another).
        if one.is_some() {
            let stretch = now.stretch.unwrap_or(100.0);
            let list = width_choices(&font, stretch);
            if list.len() > 1 {
                let labels: Vec<String> = list.iter().map(|w| fl_text::fonts::width_name(*w)).collect();
                let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                let at = list.iter().position(|w| *w == stretch).unwrap_or(0);
                if let Some(i) = controls::choice(ui, sk, "text-width", "Width", &labels, at, true) {
                    apply::width(cx, one.as_ref(), list[i]);
                }
                ui.add_space(GAP);
            }
        }
        if one.is_some() {
            let italic = now.italic.unwrap_or(false);
            if controls::toggle(ui, sk, "text-italic", "Italic", italic, true) {
                apply::italic(cx, one.as_ref(), !italic);
            }
            ui.add_space(GAP);
        }
        // Alignment.
        let align = one.as_ref().and_then(|t| s(t, "align")).unwrap_or(&d.align).to_string();
        let labels: Vec<&str> = ALIGNS.iter().map(|a| a.1).collect();
        if let Some(i) = controls::choice(ui, sk, "text-align", "Line up", &labels, at(&ALIGNS, &align), true) {
            apply::align(cx, ALIGNS[i].0.to_string());
        }
        ui.add_space(GAP);
        let Some(t) = one else { return };
        let id = s(&t, "id").unwrap_or("").to_string();
        // Line height and letter spacing.
        let lh = f_or(&t, "lineHeight", 1.2);
        let o = slider(ui, sk, "text-lh", "Line height", lh, &SliderSpec::new(0.5, 3.0).step(0.05), &format!("{:.2}", lh), true);
        if let Some(v) = o.value {
            let v = (v * 100.0).round() / 100.0;
            say(cx, ops::update_texts(&mut cx.store.borrow_mut(), "Text line height", Some(format!("text-lh-{id}")), None, move |t| t["lineHeight"] = json!(v)));
        }
        ui.add_space(GAP);
        let ls = f_or(&t, "letterSpacing", 0.0);
        let o = slider(ui, sk, "text-ls", "Letter spacing", ls, &SliderSpec::new(-10.0, 60.0).step(0.5), &format!("{}px", fmt(ls)), true);
        if let Some(v) = o.value {
            say(cx, ops::update_texts(&mut cx.store.borrow_mut(), "Text letter spacing", Some(format!("text-ls-{id}")), None, move |t| t["letterSpacing"] = json!(v)));
        }
        ui.add_space(GAP);
        // An outline round the letters (a stroke): how thick, and in what colour.
        let ow = f_or(&t, "outlineWidth", 0.0);
        let shown = if ow > 0.0 { format!("{}px", fmt(ow)) } else { "None".to_string() };
        let o = slider(ui, sk, "text-outline", "Outline", ow, &SliderSpec::new(0.0, 40.0).step(0.5), &shown, true);
        if let Some(v) = o.value {
            let v = (v * 2.0).round() / 2.0;
            say(
                cx,
                ops::update_texts(&mut cx.store.borrow_mut(), "Text outline", Some(format!("text-ow-{id}")), None, move |t| {
                    if v > 0.0 {
                        t["outlineWidth"] = json!(v);
                        if t.get("outlineColor").and_then(Value::as_str).is_none() {
                            t["outlineColor"] = json!("#000000");
                        }
                    } else if let Some(o) = t.as_object_mut() {
                        o.remove("outlineWidth");
                    }
                }),
            );
        }
        if ow > 0.0 {
            ui.add_space(4.0);
            let hex = s(&t, "outlineColor").unwrap_or("#000000").to_string();
            controls::head(ui, sk, "Outline colour", Some(&hex));
            ui.add_space(2.0);
            let field = controls::ColourField { id: egui::Id::unique(("text-outline-colour", &id)), label: "Outline colour", value: &hex, alpha: false, why: "", size: 26.0, ring: false, square: false, edge: 1.0, quick: true };
            if let Some(v) = controls::colour_field(ui, sk, &field).changed {
                let v = fl_doc::colour::solid_of(&v);
                say(cx, ops::update_texts(&mut cx.store.borrow_mut(), "Text outline colour", None, None, move |t| t["outlineColor"] = json!(v)));
            }
        }
        ui.add_space(GAP);
        self.text_path_fields(ui, cx, sk, &t);
        // Letter animations only play with frames, so a still drawing leaves them out until Add animation.
        if cx.shell.env.animated {
            self.text_animators(ui, cx, sk, &t);
        }
        if controls::button(ui, sk, "text-convert", "Convert to shapes", true, true).clicked() {
            cx.shell.request("text.toShapes");
        }
        ui.add_space(4.0);
        controls::tip(ui, sk, "Turns the letters into shapes you can reshape. The words stop being editable.");
    }

    /// Words on a curve: which side, flipped, where they start and how far off the curve.
    fn text_path_fields(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin, t: &Value) {
        let id = s(t, "id").unwrap_or("").to_string();
        let Some(p) = t.get("onPath").filter(|p| p.is_object()) else {
            if controls::button(ui, sk, "text-oncurve", "Put on a curve", true, true).clicked() {
                cx.shell.request("text.onPath");
            }
            ui.add_space(4.0);
            controls::tip(ui, sk, "Pick this text and a line or shape, then put the words along it.");
            ui.add_space(GAP);
            return;
        };
        controls::head(ui, sk, "On a curve", None);
        ui.add_space(4.0);
        let closed = p.get("curve").and_then(|c| c.get("closed")).and_then(Value::as_bool).unwrap_or(false);
        let inside = s(p, "side") == Some("inside");
        let ways = if closed { ["Outside", "Inside"] } else { ["On top", "Underneath"] };
        if let Some(i) = controls::choice(ui, sk, "text-side", "Which side", &ways, usize::from(inside), true) {
            let _ = ops::update_texts(&mut cx.store.borrow_mut(), "Words on the other side", None, Some(&id), move |t| t["onPath"] = ops::turned_on_path(&t["onPath"], Some(i == 1), None));
        }
        ui.add_space(GAP);
        let flip = p.get("flip").and_then(Value::as_bool).unwrap_or(false);
        if controls::toggle(ui, sk, "text-flip", "Turn the words round", flip, true) {
            let _ = ops::update_texts(&mut cx.store.borrow_mut(), "Turn the words round the curve", None, Some(&id), move |t| t["onPath"] = ops::turned_on_path(&t["onPath"], None, Some(!flip)));
        }
        ui.add_space(GAP);
        let start = f_or(p, "start", 0.0);
        let o = slider(ui, sk, "text-start", "Where they start", start * 100.0, &SliderSpec::new(0.0, 100.0).step(0.5), &format!("{}%", fmt((start * 1000.0).round() / 10.0)), true);
        if let Some(v) = o.value {
            let f = (v / 100.0).clamp(0.0, 1.0);
            let _ = ops::update_texts(&mut cx.store.borrow_mut(), "Move where the words start", Some(format!("path-start-{id}")), Some(&id), move |t| t["onPath"]["start"] = json!((f * 1000.0).round() / 1000.0));
        }
        ui.add_space(GAP);
        let off = f_or(p, "offset", 0.0);
        let o = slider(ui, sk, "text-offset", "Off the curve", off, &SliderSpec::new(-200.0, 200.0).step(0.5), &format!("{}px", fmt(off)), true);
        if let Some(v) = o.value {
            let _ = ops::update_texts(&mut cx.store.borrow_mut(), "Move the words off the curve", Some(format!("path-off-{id}")), Some(&id), move |t| {
                if (v * 10.0).round() == 0.0 {
                    t["onPath"].as_object_mut().map(|o| o.remove("offset"));
                } else {
                    t["onPath"]["offset"] = json!((v * 10.0).round() / 10.0);
                }
            });
        }
        ui.add_space(GAP);
        if controls::button(ui, sk, "text-offcurve", "Take off the curve", true, true).clicked() {
            cx.shell.request("text.offPath");
        }
        ui.add_space(GAP);
    }

    /// The animations: add one, and each one's timing.
    fn text_animators(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin, t: &Value) {
        let id = s(t, "id").unwrap_or("").to_string();
        controls::head(ui, sk, "Animate the letters", None);
        ui.add_space(4.0);
        let labels: Vec<&str> = TEXT_ANIMS.iter().map(|a| a.label).collect();
        if let Some(i) = controls::choice_rows(ui, sk, "text-add-anim", "Add one", &labels, usize::MAX, true, 3) {
            let _ = ops::add_animator(&mut cx.store.borrow_mut(), TEXT_ANIMS[i].kind, Some(&id));
        }
        ui.add_space(4.0);
        controls::tip(ui, sk, "Pick one to add it. Each plays from the frame this text's key starts on.");
        ui.add_space(GAP);
        let list: Vec<Value> = t.get("animators").and_then(Value::as_array).cloned().unwrap_or_default();
        for a in list {
            let Some(kind) = s(&a, "kind").and_then(Kind::of) else { continue };
            let aid = s(&a, "id").unwrap_or("").to_string();
            let info = anim_info(kind);
            let title = format!("{}  ({})", info.label, info.term);
            let on = a.get("on").and_then(Value::as_bool) != Some(false);
            controls::fold(ui, sk, ("text-anim", &aid), &title, info.description, |ui| {
                let store = cx.store;
                let set = |label: &str, f: Box<dyn Fn(&mut Value)>| {
                    let _ = ops::update_animator(&mut store.borrow_mut(), &id, &aid, label, f);
                };
                if controls::toggle(ui, sk, ("text-anim-on", &aid), "On", on, true) {
                    set("Turn a text animation on or off", Box::new(move |a| a["on"] = json!(!on)));
                }
                ui.add_space(4.0);
                let units: Vec<&str> = UNITS.iter().map(|u| u.1).collect();
                if let Some(i) = controls::choice(ui, sk, ("text-anim-by", &aid), "Moves", &units, at(&UNITS, s(&a, "by").unwrap_or("letter")), true) {
                    let by = UNITS[i].0;
                    set("Change what a text animation moves", Box::new(move |a| a["by"] = json!(by)));
                }
                ui.add_space(4.0);
                if info.directional {
                    let ways: Vec<&str> = WAYS.iter().map(|w| w.1).collect();
                    if let Some(i) = controls::choice(ui, sk, ("text-anim-dir", &aid), "Goes", &ways, at(&WAYS, s(&a, "direction").unwrap_or("in")), true) {
                        let out = i == 1;
                        set(
                            "Change the way a text animation goes",
                            Box::new(move |a| {
                                if out {
                                    a["direction"] = json!("out");
                                } else {
                                    a.as_object_mut().map(|o| o.remove("direction"));
                                }
                            }),
                        );
                    }
                    ui.add_space(4.0);
                }
                for (field, label, lo, hi, step) in [("start", "Starts at frame", -50.0, 500.0, 1.0), ("duration", "Each takes (frames)", 1.0, 200.0, 1.0), ("stagger", "Gap between (frames)", 0.0, 60.0, 0.5)] {
                    let v = f_or(&a, field, 0.0);
                    let o = slider(ui, sk, ("text-anim-f", &aid, field), label, v, &SliderSpec::new(lo, hi).step(step), &fmt(v), true);
                    if let Some(n) = o.value {
                        let n = if field == "stagger" { n } else { n.round() };
                        set(&format!("Text animation {field}"), Box::new(move |a| a[field] = json!(n)));
                    }
                    ui.add_space(4.0);
                }
                if let Some(am) = info.amount {
                    let v = f_or(&a, "amount", am.default);
                    let o = slider(ui, sk, ("text-anim-amount", &aid), am.label, v, &SliderSpec::new(am.min, am.max).step(am.step), &format!("{}{}", fmt(v), am.unit), true);
                    if let Some(n) = o.value {
                        set("Text animation amount", Box::new(move |a| a["amount"] = json!(n)));
                    }
                    ui.add_space(4.0);
                }
                let orders: Vec<&str> = ORDERS.iter().map(|o| o.1).collect();
                if let Some(i) = controls::choice(ui, sk, ("text-anim-order", &aid), "Order", &orders, at(&ORDERS, s(&a, "order").unwrap_or("forward")), true) {
                    let word = ORDERS[i].0;
                    set(
                        "Change the order of a text animation",
                        Box::new(move |a| {
                            if word == "forward" {
                                a.as_object_mut().map(|o| o.remove("order"));
                            } else {
                                a["order"] = json!(word);
                            }
                        }),
                    );
                }
                ui.add_space(6.0);
                if controls::button(ui, sk, ("text-anim-remove", &aid), "Remove this animation", true, true).clicked() {
                    let _ = ops::remove_animator(&mut store.borrow_mut(), &id, &aid);
                }
            });
            ui.add_space(4.0);
        }
        ui.add_space(GAP);
    }
}

//! "Recolour the whole drawing" (`src/tools/RecolourDialog.tsx`): pick a colour the drawing uses, pick what it becomes with your own palette
//! beside the picker, see this frame before and after, then swap it everywhere in one undo step. Where it reaches (everything, this layer,
//! this frame, the selection), how close a colour must be to change too, and the stage colour are all as today's. The sums are
//! `fl_pixel::recolour`, held to goldens from today's TypeScript. The new colour is picked from the swatches, the palette and the colours
//! used lately beside the square and strips (the point of `fb-recolour-palette`).
//!
//! On a variation that is open the same window changes its colourway instead (`variation.rs`, `artboards.recolourVariation`): every colour it shows,
//! on every frame, only in the variation, as one line each in its Differences with a Reset. The original and the other variations keep theirs.

use crate::app::colours::picker_paint as paint;
use crate::app::colours::Recent;
use crate::app::controls::{self, paint_chip, SliderSpec, Skin};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::Shell;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, themed_scroll_fit};
use egui::{pos2, vec2, Color32, ColorImage, Context, CornerRadius, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui};
use fl_doc::choices::Choices;
use fl_doc::colour::{self as c, Picker};
use fl_doc::jv::{list, s};
use fl_doc::store::{Store, UpdateOpts};
use fl_format::blobs::Blobs;
use fl_pixel::mask::Mask;
use fl_pixel::recolour::{self as rc, Options, Place, Recoloured, Scope, Where};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// The size the Now and After pictures are fitted into.
const PREVIEW: f32 = 200.0;
/// How long the controls sit still before the After picture is drawn again, so dragging the picker stays smooth.
const SETTLE: f64 = 0.12;
const WIDTH: f32 = 700.0;

const ALL: [(Where, &str, &str, &str); 4] = [
    (Where::All, "Everything", "Recolour the whole drawing", "Every frame and every layer"),
    (Where::Layer, "This layer", "Recolour this layer", "Every frame of the layer you are on"),
    (Where::Frame, "This frame", "Recolour this frame", "The drawing showing on this frame, on every layer"),
    (Where::Selection, "The selection", "Recolour the selection", "Only the shapes or pixels you have selected"),
];

pub struct RecolourWindow {
    store: Rc<RefCell<Store>>,
    recent: Rc<RefCell<Recent>>,
    /// What a command asked for: the window opens on this.
    ask: Rc<Cell<Option<Where>>>,
    open: Option<Form>,
}

struct Form {
    which: Where,
    from: String,
    to: String,
    closeness: f64,
    stage: bool,
    picker: Picker,
    hex: String,
    /// The drawing as it was when the window opened (it cannot change while the window is up).
    doc: Value,
    blobs: Blobs,
    place: Place,
    frame: i64,
    animated: bool,
    variation: bool,
    /// On a variation: what the swap makes of it, for the After picture and for Recolour.
    vresult: Option<super::variation::Recoloured>,
    /// The scope, the colours the scope uses and what the recolour would make, redone when one of the settings moves.
    scope: Option<Scope>,
    used: Vec<String>,
    result: Option<Recoloured>,
    /// The swatches, palette and recently used colours, by name.
    swatches: Vec<(String, String)>,
    palette: Vec<String>,
    now_pic: Option<TextureHandle>,
    after_pic: Option<TextureHandle>,
    /// What `result` and the After picture were last made for, and when the settings last moved.
    made_for: Option<(Where, String, String, i64, bool)>,
    drawn_for: Option<(Where, String, String, i64, bool)>,
    moved_at: f64,
}

impl RecolourWindow {
    pub fn new(store: Rc<RefCell<Store>>, recent: Rc<RefCell<Recent>>) -> RecolourWindow {
        RecolourWindow { store, recent, ask: Rc::new(Cell::new(None)), open: None }
    }

    /// The four recolour commands (`colors.recolourAll`, `Layer`, `Frame` and `Selection`).
    pub fn register(&self, table: &mut CommandTable) {
        for (id, which) in [("colors.recolourAll", Where::All), ("colors.recolourLayer", Where::Layer), ("colors.recolourFrame", Where::Frame), ("colors.recolourSelection", Where::Selection)] {
            let ask = self.ask.clone();
            let st = self.store.clone();
            let h = Handler::new(move || ask.set(Some(which)));
            let h = match which {
                Where::All => h,
                // The selection may be pixels (the drawing tool knows), so on a pixel layer it is let in and the window says if nothing is picked.
                Where::Selection => h.enabled(move || st.try_borrow().map(|s| !list(s.doc(), "layers").is_empty() && (!s.ui().selection.is_empty() || crate::app::draw::on_pixel_layer(&s))).unwrap_or(true)),
                _ => h.enabled(move || st.try_borrow().map(|s| !list(s.doc(), "layers").is_empty()).unwrap_or(true)),
            };
            table.register(id, h);
        }
        // Recolour this variation: the same window, on the colours the open variation shows (`variation.rs`).
        let (ask, st) = (self.ask.clone(), self.store.clone());
        let on_variation = move || st.try_borrow().map(|s| list(s.doc(), "editing").is_empty() && s.nested_tag().is_none() && editing_variation(s.doc())).unwrap_or(true);
        table.register("artboards.recolourVariation", Handler::new(move || ask.set(Some(Where::All))).enabled(on_variation));
    }

    /// Opens the window straight away (the tests).
    #[cfg(test)]
    pub fn open_on(&mut self, which: Where, mask: Option<Mask>, choices: &Choices) {
        self.start(which, mask, choices);
    }

    fn start(&mut self, mut which: Where, mask: Option<Mask>, choices: &Choices) {
        let store = self.store.borrow();
        let ui = store.ui();
        let doc = store.doc().clone();
        let place = Place { frame: ui.frame as i64, layer_id: ui.active_layer_id.clone(), selection: ui.selection.clone(), pixel_mask: mask };
        // A command that names a place wins; the plain one starts where it was left (a preference, never a question).
        if which == Where::All {
            which = Where::from_word(&choices.current_choice("recolour.where").unwrap_or_default());
        }
        let variation = editing_variation(&doc);
        let layer_ok = !list(&doc, "layers").is_empty();
        let ok = |w: Where| match w {
            Where::All => true,
            _ if variation => false,
            Where::Layer | Where::Frame => layer_ok,
            Where::Selection => rc::has_selection(&place),
        };
        if !ok(which) {
            which = Where::All;
        }
        let paint = ui.color.chars().take(7).collect::<String>().to_lowercase();
        let swatches: Vec<(String, String)> = list(&doc, "swatches").iter().filter_map(|x| Some((s(x, "color")?.to_string(), s(x, "name").unwrap_or("").to_string()))).collect();
        let palette = crate::app::palette::ops::doc_palette(&doc).colors;
        let animated = fl_export::plan::is_animated(&doc);
        let frame = ui.frame as i64;
        let blobs = store.blobs.clone();
        drop(store);
        let mut f = Form {
            which,
            from: String::new(),
            to: String::new(),
            closeness: 0.0,
            stage: false,
            picker: Picker::new("#ffffff"),
            hex: String::new(),
            doc,
            blobs,
            place,
            frame,
            animated,
            variation,
            vresult: None,
            scope: None,
            used: Vec::new(),
            result: None,
            swatches,
            palette,
            now_pic: None,
            after_pic: None,
            made_for: None,
            drawn_for: None,
            moved_at: 0.0,
        };
        f.rescope();
        f.from = if f.used.contains(&paint) { paint } else { f.used.first().cloned().unwrap_or_else(|| "#000000".into()) };
        f.to = if f.from == "#ffffff" { "#ff6f91".into() } else { "#ffffff".into() };
        f.picker = Picker::new(&f.to);
        f.hex = f.to.clone();
        self.open = Some(f);
    }

    /// Draws the window when it is open. Returns nothing: it changes the drawing itself, in one step.
    pub fn show(&mut self, ctx: &Context, shell: &mut Shell, mask: Option<Mask>) {
        if let Some(w) = self.ask.take() {
            let choices = shell.prefs_win.choices.clone();
            self.start(w, mask, &choices);
        }
        let Some(mut f) = self.open.take() else { return };
        let (pal, look) = (shell.palette().clone(), shell.look());
        let current = self.store.borrow().ui().color.chars().take(7).collect::<String>().to_lowercase();
        let recent: Vec<String> = self.recent.borrow().list().to_vec();
        let now = ctx.input(|i| i.time);
        f.refresh(ctx, now);
        ui::raise(ctx, "recolour");
        let mut go: Option<bool> = None;
        if ui::backdrop(ctx, &pal, "recolour") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            go = Some(false);
        }
        let mut picked_where = None;
        let screen_h = ctx.content_rect().height();
        {
            let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
            ui::window(ctx, &mut cx, "recolour", WIDTH, true, |ui, cx| body(ui, cx, &mut f, &current, &recent, screen_h, &mut go, &mut picked_where));
        }
        if let Some(w) = picked_where {
            f.which = w;
            f.rescope();
            f.moved_at = now;
            // What was picked last time is what the window starts on next time; Everything is the way back, so it forgets.
            shell.prefs_win.choices.set_choice("recolour.where", (w != Where::All).then(|| w.word()));
        }
        match go {
            Some(true) => self.apply(&f),
            Some(false) => {}
            None => self.open = Some(f),
        }
    }

    /// Puts the recolour into the drawing: only the drawings that changed, the swatches, the stage colour and the effects, as one step.
    fn apply(&mut self, f: &Form) {
        if f.variation {
            let Some(v) = &f.vresult else { return };
            let mut st = self.store.borrow_mut();
            for (key, bytes) in &v.blobs {
                st.blobs.insert(key.clone(), bytes.clone());
            }
            st.update("Recolour this variation", |d| {
                d.put_key(&[], "artboards", Some(v.artboards.clone()));
                for (id, dr) in &v.drawings {
                    d.put_key(&[fl_format::patch::Seg::from("drawings")], id, Some(dr.clone()));
                }
            }, UpdateOpts::default());
            drop(st);
            self.recent.borrow_mut().note(&f.to);
            return;
        }
        let Some(r) = f.result.as_ref().filter(|r| !r.nothing()) else { return };
        let mut st = self.store.borrow_mut();
        let mut keys = HashMap::new();
        for (name, bytes) in &r.blobs {
            let key = format!("{name}:{}", fl_doc::doc::uid("s"));
            st.blobs.insert(key.clone(), bytes.clone());
            keys.insert(name.clone(), key);
        }
        let title = ALL.iter().find(|a| a.0 == f.which).map(|a| a.2).unwrap_or("Recolour");
        st.update(title, |d| rc::apply_to(d, r, &keys), UpdateOpts::default());
        drop(st);
        self.recent.borrow_mut().note(&f.to);
    }
}

/// True when the artboard that is open is a variation of another.
fn editing_variation(doc: &Value) -> bool {
    let Some(o) = doc.as_object() else { return false };
    if !list(doc, "artboards").iter().any(|a| a.get("variationOf").is_some_and(|v| !v.is_null())) {
        return false;
    }
    let Some(id) = fl_format::variations::active_id(o) else { return false };
    list(doc, "artboards").iter().any(|a| s(a, "id") == Some(id.as_str()) && a.get("variationOf").is_some_and(|v| !v.is_null()))
}

impl Form {
    fn opts(&self) -> Options {
        Options { closeness: self.closeness, background: self.stage && self.which == Where::All, scope: self.scope.clone() }
    }

    /// The part of the drawing for `which`, and the colours it uses.
    fn rescope(&mut self) {
        self.scope = if self.variation { None } else { rc::scope_of(&self.doc, self.which, &self.place) };
        self.used = if self.variation { super::variation::colours(&self.doc, &self.blobs, 32) } else { rc::used_colours(&self.doc, &self.blobs, 32, self.scope.as_ref()) };
        if !self.used.contains(&self.from) {
            self.from = self.used.first().cloned().unwrap_or_else(|| "#000000".into());
        }
        self.made_for = None;
    }

    fn key(&self) -> (Where, String, String, i64, bool) {
        (self.which, self.from.clone(), self.to.clone(), self.closeness as i64, self.stage)
    }

    /// Makes the sums and the pictures again when the settings moved: the sums at once, the After picture once they sit still.
    fn refresh(&mut self, ctx: &Context, now: f64) {
        let key = self.key();
        if self.made_for.as_ref() != Some(&key) {
            self.made_for = Some(key.clone());
            self.moved_at = now;
            self.result = (!self.variation).then(|| rc::recolour_doc(&self.doc, &self.blobs, &self.from, &self.to, &self.opts()));
            self.vresult = if self.variation && fl_format::variations::rgb_key(&self.from) != fl_format::variations::rgb_key(&self.to) {
                super::variation::recolour_open_variation(&self.doc, &self.blobs, &[(self.from.clone(), self.to.clone())], &|a| format!("{a}:{}", fl_doc::doc::uid("s")))
            } else {
                None
            };
        }
        if self.now_pic.is_none() {
            self.now_pic = render(ctx, "recolour-now", &self.doc, &self.blobs, &[], self.frame);
        }
        if self.drawn_for.as_ref() != Some(&key) {
            if now - self.moved_at >= SETTLE || self.after_pic.is_none() {
                if let Some(r) = &self.result {
                    self.after_pic = render(ctx, "recolour-after", &r.doc, &self.blobs, &r.blobs, self.frame);
                } else if let Some(v) = &self.vresult {
                    self.after_pic = render(ctx, "recolour-after", &v.onto(&self.doc), &self.blobs, &v.blobs, self.frame);
                } else {
                    self.after_pic = None;
                }
                self.drawn_for = Some(key);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
    }
}

/// A frame of a document, fitted into the preview square (small pictures grow by whole steps so pixels stay crisp).
fn render(ctx: &Context, name: &str, doc: &Value, blobs: &Blobs, extra: &[(String, Vec<u8>)], frame: i64) -> Option<TextureHandle> {
    let (w, h) = (fl_doc::jv::f_or(doc, "width", 1.0).max(1.0), fl_doc::jv::f_or(doc, "height", 1.0).max(1.0));
    let fit = (PREVIEW as f64 / w).min(PREVIEW as f64 / h);
    let k = if fit >= 1.0 { fit.floor() } else { fit };
    let mut blobs = blobs.clone();
    for (key, bytes) in extra {
        blobs.insert(key.clone(), bytes.clone());
    }
    let opts = fl_render::scene::RenderOptions::default();
    let scene = fl_render::build_scene_blobs(doc, &blobs, frame as f64, &opts, &fl_render::scene::View::export(w, h, k));
    let img = fl_render::render_cpu(&scene, fl_render::CpuOptions::default()).ok()?;
    let color = ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
    Some(ctx.load_texture(name, color, TextureOptions::NEAREST))
}

/// A little colour square to click. True when it was.
fn chip(ui: &mut Ui, pal: &crate::app::shell::theme::Palette, look: crate::app::shell::theme::Look, id: impl std::hash::Hash + std::fmt::Debug, colour: &str, on: bool, tip: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    let resp = ui.interact(r, Id::unique(id), Sense::click()).on_hover_text(tip);
    crate::app::shell::pointer::hand(&resp);
    let rad = CornerRadius::same(look.metrics().radius_small.round().max(3.0) as u8);
    let rgba = c::parse_hex(colour).unwrap_or([0, 0, 0, 255]);
    paint_chip(ui.painter(), r, rad, rgba, pal);
    ui.painter().rect_stroke(r, rad, Stroke::new(if on { 2.5 } else { 1.0 }, if on { pal.accent } else { pal.line }), StrokeKind::Inside);
    resp.clicked()
}

/// A named strip of chips that wrap. Says which was clicked.
fn chips(ui: &mut Ui, pal: &crate::app::shell::theme::Palette, look: crate::app::shell::theme::Look, id: &str, title: &str, items: &[(String, String)], on: &str) -> Option<String> {
    let m = look.metrics();
    if !title.is_empty() {
        let g = layout(ui.painter(), title, font(look, 700, m.fs_small), pal.muted);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 4.0), Sense::hover());
        ui.painter().galley(pos2(r.left(), r.top()), g, Color32::PLACEHOLDER);
    }
    let mut got = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        for (i, (colour, tip)) in items.iter().enumerate() {
            let c7: String = colour.chars().take(7).collect::<String>().to_lowercase();
            if chip(ui, pal, look, (id, i), colour, c7 == on, tip) {
                got = Some(c7);
            }
        }
    });
    got
}

#[allow(clippy::too_many_arguments)]
fn body(ui: &mut Ui, cx: &mut Cx, f: &mut Form, current: &str, recent: &[String], screen_h: f32, go: &mut Option<bool>, picked_where: &mut Option<Where>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let sk = Skin::new(&pal, look);
    let inner = WIDTH - 44.0;
    let title = ALL.iter().find(|a| a.0 == f.which).map(|a| a.2).unwrap_or("Recolour");
    let title = if f.which == Where::All && f.animated { "Recolour the whole animation" } else { title };
    let title = if f.variation { "Recolour this variation" } else { title };
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 4 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, title, 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 4.0);
        ui::words(ui, "Swap one colour for another, vector and pixel alike. This is sometimes called a palette swap.", 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 10.0);
    });
    let room = (screen_h - 240.0).max(220.0);
    themed_scroll_fit(ui, &pal, "recolour-body", room, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 0, bottom: 6 }).show(ui, |ui| {
            ui.set_width(inner);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            // Where.
            if f.variation {
                controls::tip(ui, sk, "Changes the colours on every frame of this variation, and only here. The original and the other variations keep theirs. Each colour you change is one line in this variation's Differences, with a Reset.");
                ui.add_space(12.0);
            } else {
            controls::head(ui, sk, "Where", None);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (w, label, _, tip) in ALL {
                    let ok = match w {
                        Where::All => true,
                        _ if f.variation => false,
                        Where::Layer | Where::Frame => !list(&f.doc, "layers").is_empty(),
                        Where::Selection => rc::has_selection(&f.place),
                    };
                    let resp = crate::app::edit::widgets::chip(ui, sk, Id::unique(("recolour-where", label)), label, f.which == w, ok);
                    let _ = tip;
                    if resp.clicked() && ok {
                        *picked_where = Some(w);
                    }
                }
            });
            ui.add_space(4.0);
            controls::tip(ui, sk, &where_note(f));
            ui.add_space(12.0);
            }

            // 1. The colour to change.
            controls::head(ui, sk, "1. Pick a colour to change", None);
            ui.add_space(4.0);
            if f.used.is_empty() {
                controls::tip(ui, sk, "This drawing has no colours yet.");
            } else {
                let items: Vec<(String, String)> = f.used.iter().map(|c| (c.clone(), c.clone())).collect();
                if let Some(c) = chips(ui, &pal, look, "recolour-from", "", &items, &f.from) {
                    f.from = c;
                }
            }
            ui.add_space(12.0);

            // 2. The new colour, with the picker and the palette side by side.
            controls::head(ui, sk, "2. Change it to", None);
            ui.add_space(4.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                ui.vertical(|ui| {
                    ui.set_width(210.0);
                    picker(ui, sk, f);
                    ui.add_space(8.0);
                    if controls::button(ui, sk, "recolour-current", "Use my current colour", true, true).on_hover_text("Use the colour in the box in front of the Colours panel").clicked() {
                        f.set_to(current);
                    }
                });
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    ui.set_width(inner - 228.0);
                    let sw: Vec<(String, String)> = f.swatches.iter().map(|(c, n)| (c.clone(), if n.is_empty() { c.clone() } else { format!("{n} ({c})") })).collect();
                    if sw.is_empty() {
                        controls::tip(ui, sk, "Your swatches would be here: add some in the Colours panel.");
                    } else if let Some(c) = chips(ui, &pal, look, "recolour-swatches", "Swatches", &sw, &f.to) {
                        f.set_to(&c);
                    }
                    ui.add_space(8.0);
                    let mut seen = std::collections::HashSet::new();
                    let pl: Vec<(String, String)> = f.palette.iter().filter(|c| seen.insert(c.to_lowercase())).map(|c| (c.clone(), c.clone())).collect();
                    if let Some(c) = chips(ui, &pal, look, "recolour-palette", "Palette", &pl, &f.to) {
                        f.set_to(&c);
                    }
                    if !recent.is_empty() {
                        ui.add_space(8.0);
                        let rl: Vec<(String, String)> = recent.iter().map(|c| (c.clone(), c.clone())).collect();
                        if let Some(c) = chips(ui, &pal, look, "recolour-recent", "Recently used", &rl, &f.to) {
                            f.set_to(&c);
                        }
                    }
                });
            });
            ui.add_space(12.0);

            // How close, and the stage.
            let words = if f.closeness == 0.0 { "Only this exact colour" } else if f.closeness < 34.0 { "Very close shades" } else if f.closeness < 67.0 { "Nearby shades" } else { "Loosely similar" };
            let o = controls::slider(ui, sk, "recolour-close", "Close colours too", f.closeness, &SliderSpec::new(0.0, 100.0), words, true);
            if let Some(v) = o.value {
                f.closeness = v.round();
            }
            ui.add_space(8.0);
            let on_all = f.which == Where::All;
            let mut stage = f.stage && on_all;
            let mut cx2 = Cx { pal: &pal, look, icons: cx.icons };
            if ui::tick(ui, &cx2, Id::unique("recolour-stage"), &mut stage, "Change the stage colour too, if it matches", 400, if on_all { pal.text } else { pal.faint }, m.fs) && on_all {
                f.stage = stage;
            }
            let _ = &mut cx2;
            ui.add_space(12.0);

            // Before and after.
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                for (label, tex) in [("Now", &f.now_pic), ("After", &f.after_pic)] {
                    ui.vertical(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(PREVIEW, PREVIEW), Sense::hover());
                        ui.painter().rect_filled(r, crate::app::shell::theme::control_radius(), pal.raised);
                        if let Some(t) = tex {
                            let sz = t.size_vec2();
                            let fit = Rect::from_center_size(r.center(), sz);
                            ui.painter().image(t.id(), fit, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        ui.painter().rect_stroke(r, crate::app::shell::theme::control_radius(), Stroke::new(1.0, pal.line), StrokeKind::Inside);
                        ui.add_space(4.0);
                        let g = layout(ui.painter(), label, font(look, 600, m.fs_small), pal.muted);
                        let (lr, _) = ui.allocate_exact_size(vec2(PREVIEW, g.size().y), Sense::hover());
                        ui.painter().galley(pos2(lr.center().x - g.size().x / 2.0, lr.top()), g, Color32::PLACEHOLDER);
                    });
                }
            });
            ui.add_space(8.0);
            controls::tip(ui, sk, &summary(f));
        });
    });
    ui::line(ui, &pal, WIDTH);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        let can = if f.variation { f.vresult.as_ref().is_some_and(|v| !v.drawings.is_empty() || v.artboards != f.doc["artboards"]) } else { f.result.as_ref().is_some_and(|r| !r.nothing()) };
        ui::right_aligned(ui, inner, 36.0, |ui| {
            if ui::io_btn(ui, cx, Id::unique("recolour-go"), "Recolour", true, false) && can {
                *go = Some(true);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("recolour-cancel"), "Cancel", false, false) {
                *go = Some(false);
            }
        });
    });
}

impl Form {
    fn set_to(&mut self, colour: &str) {
        let c7: String = colour.chars().take(7).collect::<String>().to_lowercase();
        if c::parse_hex(&c7).is_none() {
            return;
        }
        self.to = c7.clone();
        self.hex = c7.clone();
        self.picker.follow(&c7);
    }
}

/// The square, the hue strip and the hex box for the new colour. There is no opacity: a recolour only swaps the colour.
fn picker(ui: &mut Ui, sk: Skin, f: &mut Form) {
    let w = ui.available_width();
    let id = Id::unique("recolour-picker");
    let (sq, _) = ui.allocate_exact_size(vec2(w, 120.0), Sense::hover());
    let resp = ui.interact(sq, id.with("sv"), Sense::click_and_drag());
    let mut sent: Option<String> = None;
    if resp.dragged() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            sent = Some(f.picker.drag_square(((p.x - sq.left()) / sq.width()).clamp(0.0, 1.0) as f64, ((p.y - sq.top()) / sq.height()).clamp(0.0, 1.0) as f64, 255, false));
        }
    }
    paint::square(ui, sk, sq, f.picker.hsv);
    ui.add_space(10.0);
    let (hr, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
    let resp = ui.interact(hr.expand2(vec2(0.0, 3.0)), id.with("hue"), Sense::click_and_drag());
    if resp.dragged() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            sent = Some(f.picker.drag_hue(((p.x - hr.left()) / hr.width()).clamp(0.0, 1.0) as f64, 255, false));
        }
    }
    paint::hue_strip(ui, sk, hr, f.picker.hsv);
    ui.add_space(10.0);
    if let Some(v) = sent {
        let c7: String = v.chars().take(7).collect::<String>().to_lowercase();
        f.to = c7.clone();
        f.hex = c7;
    }
    let before = f.hex.clone();
    let bad = c::parse_hex(&f.hex).is_none();
    // The chosen colour as a swatch beside its hex.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        let rad = CornerRadius::same(5);
        paint_chip(ui.painter(), r, rad, c::parse_hex(&f.to).unwrap_or([255, 255, 255, 255]), sk.pal);
        ui.painter().rect_stroke(r, rad, Stroke::new(1.0, sk.pal.line), StrokeKind::Inside);
        controls::text_box(ui, sk, id.with("hex"), &mut f.hex, w - 38.0, true, bad, true);
    });
    if f.hex != before {
        if let Some(v) = c::parse_hex(&f.hex).filter(|_| f.hex.len() == 7 || f.hex.len() == 4 && !f.hex.starts_with('#')) {
            let c7 = format!("#{:02x}{:02x}{:02x}", v[0], v[1], v[2]);
            f.to = c7.clone();
            f.picker.follow(&c7);
        }
    }
}

fn where_note(f: &Form) -> String {
    let layer = list(&f.doc, "layers").iter().find(|l| Some(s(l, "id")) == Some(f.place.layer_id.as_deref())).or_else(|| list(&f.doc, "layers").last()).and_then(|l| s(l, "name")).map(String::from);
    match f.which {
        Where::Layer => layer.map(|n| format!("Every frame of {n}, and its effects.")).unwrap_or_else(|| "Every frame of this layer.".into()),
        Where::Frame => {
            let held = list(&f.doc, "layers").iter().any(|l| list(l, "cels").iter().any(|c| c.get("start").and_then(Value::as_f64).unwrap_or(0.0) <= f.frame as f64 && (f.frame as f64) < c.get("start").and_then(Value::as_f64).unwrap_or(0.0) + c.get("length").and_then(Value::as_f64).unwrap_or(1.0) && c.get("length").and_then(Value::as_f64).unwrap_or(1.0) > 1.0));
            format!("Frame {}, on every layer.{}", f.frame + 1, if held { " A drawing held for several frames changes on all of them." } else { "" })
        }
        Where::Selection => "Only the shapes or pixels you have selected.".into(),
        Where::All => "Every frame and every layer, and the swatches.".into(),
    }
}

fn summary(f: &Form) -> String {
    if f.variation {
        return if f.vresult.is_some() { "Changes that colour on every frame of this variation. One undo puts it all back.".into() } else { "Pick a new colour to change it.".into() };
    }
    let Some(r) = &f.result else { return String::new() };
    if r.nothing() {
        return "Nothing uses that colour yet.".into();
    }
    let mut parts = Vec::new();
    if r.colours > 0 {
        parts.push(format!("{} colour{} in shapes{}", r.colours, if r.colours == 1 { "" } else { "s" }, if f.which == Where::All { " and swatches" } else { "" }));
    }
    if r.pixels > 0 {
        parts.push(format!("{} pixel{}", group(r.pixels), if r.pixels == 1 { "" } else { "s" }));
    }
    format!("Changes {}, across {} drawing{}. One undo puts it all back.", parts.join(" and "), r.drawings.len(), if r.drawings.len() == 1 { "" } else { "s" })
}

/// 12345 as 12,345.
fn group(n: usize) -> String {
    let t = n.to_string();
    let mut out = String::new();
    for (i, ch) in t.chars().enumerate() {
        if i > 0 && (t.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_get_their_commas() {
        assert_eq!((group(7), group(1234), group(12_345_678)), ("7".into(), "1,234".into(), "12,345,678".into()));
    }

    #[test]
    fn a_variation_is_told_from_a_plain_artboard() {
        let doc = json!({"artboards": [{"id": "a"}, {"id": "b", "variationOf": "a"}], "activeArtboard": "b", "layers": []});
        assert!(editing_variation(&doc));
        let doc = json!({"artboards": [{"id": "a"}, {"id": "b", "variationOf": "a"}], "activeArtboard": "a", "layers": []});
        assert!(!editing_variation(&doc));
        assert!(!editing_variation(&json!({"layers": []})));
    }

    #[test]
    fn the_summary_says_what_changes_and_that_one_undo_takes_it_back() {
        let doc = json!({"width": 8, "height": 8, "layers": [], "drawings": {}});
        let mut f = test_form(doc);
        f.result = Some(Recoloured { doc: json!({}), blobs: vec![], colours: 3, pixels: 1200, drawings: vec!["a".into(), "b".into()], swaps: vec![] });
        let t = summary(&f);
        assert_eq!(t, "Changes 3 colours in shapes and swatches and 1,200 pixels, across 2 drawings. One undo puts it all back.");
        f.result = Some(Recoloured { doc: json!({}), blobs: vec![], colours: 0, pixels: 0, drawings: vec![], swaps: vec![] });
        assert_eq!(summary(&f), "Nothing uses that colour yet.");
    }

    fn test_form(doc: Value) -> Form {
        Form {
            which: Where::All, from: "#ff0000".into(), to: "#0000ff".into(), closeness: 0.0, stage: false, picker: Picker::new("#0000ff"), hex: "#0000ff".into(), doc, blobs: Blobs::new(), place: Place::default(), frame: 0, animated: false, variation: false,
            vresult: None, scope: None, used: vec![], result: None, swatches: vec![], palette: vec![], now_pic: None, after_pic: None, made_for: None, drawn_for: None, moved_at: 0.0,
        }
    }

    #[test]
    fn picking_a_colour_from_the_palette_sets_the_new_colour_and_the_picker_follows() {
        let mut f = test_form(json!({"layers": []}));
        f.set_to("#33AA55");
        assert_eq!((f.to.as_str(), f.hex.as_str()), ("#33aa55", "#33aa55"));
        let want = c::hex_to_hsv("#33aa55").unwrap();
        assert!((f.picker.hsv.h - want.h).abs() < 1e-6 && (f.picker.hsv.s - want.s).abs() < 1e-6 && (f.picker.hsv.v - want.v).abs() < 1e-6);
        // Not a colour: left as it was.
        f.set_to("nonsense");
        assert_eq!(f.to, "#33aa55");
    }

    #[test]
    fn recolouring_a_real_document_through_the_window_state_changes_it_and_whole_undo_is_one_step() {
        let doc = json!({"width": 10, "height": 10, "fps": 12, "length": 1, "background": "#ffffff", "swatches": [{"id": "s", "name": "Red", "color": "#ff0000"}],
            "layers": [{"id": "L", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "d"}]}],
            "drawings": {"d": {"id": "d", "kind": "vector", "shapes": [{"id": "s1", "type": "stroke", "points": [{"x": 0, "y": 0, "p": 0.5}], "color": "#ff0000", "size": 2}]}}});
        let store = Rc::new(RefCell::new(Store::new(doc)));
        let mut w = RecolourWindow::new(store.clone(), Rc::new(RefCell::new(Recent::unsaved(vec![]))));
        let choices = Choices::new(fl_doc::owners::Owners::new(), None);
        w.open_on(Where::All, None, &choices);
        let f = w.open.as_mut().expect("opened");
        assert_eq!(f.used, ["#ff0000"]);
        assert_eq!(f.from, "#ff0000");
        f.set_to("#0000ff");
        f.made_for = None;
        let key = f.key();
        let r = rc::recolour_doc(&f.doc, &f.blobs, &f.from, &f.to, &f.opts());
        f.made_for = Some(key);
        f.result = Some(r);
        let f = w.open.take().unwrap();
        let steps_before = store.borrow().history_list().0.len();
        w.apply(&f);
        assert_eq!(store.borrow().history_list().0.len(), steps_before + 1, "one undo step");
        let st = store.borrow();
        assert_eq!(st.doc()["drawings"]["d"]["shapes"][0]["color"], "#0000ff");
        assert_eq!(st.doc()["swatches"][0]["color"], "#0000ff");
        assert_eq!(w.recent.borrow().list(), ["#0000ff"]);
    }
}

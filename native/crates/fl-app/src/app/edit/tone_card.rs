//! The card for Curves and Levels (`src/tone/ToneDialog.tsx`): a histogram with the darkest, lightest and middle of the picture to set, or a graph
//! to bend, for all the colours together or one at a time, and a live look at the picture. Apply changes the pixels of the layer (one undo step).
//! The maths is `fl_pixel::tone`, held to today's.

use super::rotate_card::RotateSource;
use super::state::{Ask, EditState};
use crate::app::controls::{self, Skin, SliderSpec};
use crate::app::draw::clip::{PixelOp, ToolCmd};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{pos2, vec2, Color32, Context, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, Ui};
use fl_pixel::tone::{self as t, Channel, Tone, CHANNELS};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Levels,
    Curves,
}

pub struct ToneCard {
    open: Option<Form>,
    cmds: super::commands::Queue,
}

struct Form {
    tab: Tab,
    channel: Channel,
    tone: Tone,
    held: Option<usize>,
    src: Option<RotateSource>,
    hist: Option<[[u32; 256]; 4]>,
    tex: Option<(egui::TextureHandle, u64)>,
    wants_source: bool,
}

const WIDTH: f32 = 460.0;
const GRAPH: f32 = 256.0;

impl ToneCard {
    pub fn new(cmds: super::commands::Queue) -> ToneCard {
        ToneCard { open: None, cmds }
    }

    pub fn wants_source(&self) -> bool {
        self.open.as_ref().is_some_and(|f| f.wants_source)
    }

    /// The picture to work on, or None when there is no pixel layer or nothing drawn (the card then closes and says so).
    pub fn give_source(&mut self, src: Option<RotateSource>, shell: &mut Shell) {
        let Some(f) = self.open.as_mut() else { return };
        f.wants_source = false;
        match src.filter(super::rotate_card::has_art) {
            Some(s) => {
                let keep: Option<Vec<u8>> = s.mask.as_ref().map(|m| m.bits.clone());
                f.hist = Some(t::histograms(&s.base, keep.as_deref()));
                f.src = Some(s);
            }
            None => {
                self.open = None;
                shell.say("There is nothing drawn on this frame to change. Pick a pixel layer with a drawing first.".to_string());
            }
        }
    }

    pub fn show(&mut self, ctx: &Context, shell: &mut Shell, state: &Rc<EditState>) {
        let asks: Vec<Ask> = std::mem::take(&mut *state.asks.borrow_mut());
        for a in asks {
            match a {
                Ask::Tone(curves) => self.open = Some(Form { tab: if curves { Tab::Curves } else { Tab::Levels }, channel: Channel::All, tone: t::neutral_tone(), held: None, src: None, hist: None, tex: None, wants_source: true }),
                other => state.asks.borrow_mut().push(other),
            }
        }
        let Some(mut fm) = self.open.take() else { return };
        if fm.src.is_none() {
            self.open = Some(fm);
            return;
        }
        let (pal, look) = (shell.palette().clone(), shell.look());
        ui::raise(ctx, "tone-card");
        let mut go = None::<bool>;
        if ui::backdrop(ctx, &pal, "tone-card") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            go = Some(false);
        }
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        ui::window(ctx, &mut cx, "tone-card", WIDTH, true, |ui, cx| body(ui, cx, &mut fm, &mut go));
        match go {
            Some(true) => {
                if !t::is_neutral_tone(&fm.tone) {
                    crate::app::draw::pixel::select::set_pending_tone(fm.tone.clone());
                    self.cmds.borrow_mut().push(ToolCmd::PixelOp(PixelOp::Tone));
                }
            }
            Some(false) => {}
            None => self.open = Some(fm),
        }
    }
}

fn tone_key(tone: &Tone) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for l in &tone.levels {
        (l.black.to_bits(), l.white.to_bits(), l.gamma.to_bits()).hash(&mut h);
    }
    for c in &tone.curves {
        for p in c {
            (p.x.to_bits(), p.y.to_bits()).hash(&mut h);
        }
    }
    h.finish()
}

/// The part of the histogram worth drawing: tall spikes at the very ends are cut short so the rest can be seen.
pub fn histogram_heights(hist: &[u32; 256]) -> Vec<f32> {
    let mut sorted: Vec<u32> = hist.to_vec();
    sorted.sort_unstable();
    let cap = sorted[(255.0f64 * 0.99).floor() as usize].max(1) as f32;
    hist.iter().map(|v| (*v as f32 / cap).min(1.0)).collect()
}

fn draw_hist(ui: &Ui, r: Rect, hist: &[u32; 256], colour: Color32) {
    let hs = histogram_heights(hist);
    let w = r.width() / 256.0;
    for (i, h) in hs.iter().enumerate() {
        if *h > 0.004 {
            let x = r.left() + i as f32 * w;
            ui.painter().rect_filled(Rect::from_min_max(pos2(x, r.bottom() - h * r.height()), pos2(x + w.max(1.0), r.bottom())), 0.0, colour);
        }
    }
}

fn channel_colour(c: Channel, pal: &crate::app::shell::theme::Palette) -> Color32 {
    match c {
        Channel::All => pal.muted,
        Channel::R => Color32::from_rgb(220, 70, 70),
        Channel::G => Color32::from_rgb(70, 170, 90),
        Channel::B => Color32::from_rgb(70, 120, 220),
    }
}

fn body(ui: &mut Ui, cx: &mut Cx, fm: &mut Form, go: &mut Option<bool>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let skin = Skin::new(&pal, look);
    let m = look.metrics();
    let inner = WIDTH - 44.0;
    let (Some(src), Some(hist)) = (fm.src.take(), fm.hist.take()) else { return };
    // The live look: the picture through the tables as they are now.
    let key = tone_key(&fm.tone);
    if fm.tex.as_ref().is_none_or(|(_, k)| *k != key) {
        let out = t::apply_luts(&src.base, &t::tone_luts(&fm.tone));
        let shown = match &src.mask {
            Some(mk) => fl_pixel::mask::clip_to_mask(&src.base, &out, mk),
            None => out,
        };
        fm.tex = Some((ui.ctx().load_texture("tone-card-look", egui::ColorImage::from_rgba_unmultiplied([src.width, src.height], &shown), egui::TextureOptions::NEAREST), key));
    }
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, if fm.tab == Tab::Curves { "Curves" } else { "Levels" }, 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 6.0);
        if let Some(i) = controls::choice(ui, skin, "tone-tab", "", &["Levels", "Curves"], usize::from(fm.tab == Tab::Curves), true) {
            fm.tab = if i == 1 { Tab::Curves } else { Tab::Levels };
        }
        ui::gap(ui, 6.0);
        let words: Vec<&str> = CHANNELS.iter().map(|c| c.word()).collect();
        if let Some(i) = controls::choice(ui, skin, "tone-channel", "Change", &words, fm.channel.index(), true) {
            fm.channel = CHANNELS[i];
            fm.held = None;
        }
        ui::gap(ui, 8.0);
        let ch = fm.channel;
        let ink = channel_colour(ch, &pal);
        if fm.tab == Tab::Levels {
            levels_body(ui, skin, fm, &hist[ch.index()], ink, inner);
        } else {
            curves_body(ui, skin, fm, &hist[ch.index()], ink);
        }
        ui::gap(ui, 8.0);
        if let Some((tex, _)) = &fm.tex {
            let (bw, bh) = (inner, 120.0);
            let k = (bw / src.width as f32).min(bh / src.height as f32).max(0.01);
            let (r, _) = ui.allocate_exact_size(vec2(bw, src.height as f32 * k), Sense::hover());
            let at = Rect::from_center_size(r.center(), vec2(src.width as f32 * k, src.height as f32 * k));
            ui.painter().rect_filled(at, 0.0, pal.raised);
            ui.painter().image(tex.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        ui::gap(ui, 6.0);
        ui::words(ui, if src.mask.is_some() { "Only the selected pixels change. See-through pixels stay as they are." } else { "Every pixel that has something in it changes. See-through pixels stay as they are." }, 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 6.0);
    });
    ui::line(ui, &pal, WIDTH);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            let changed = !t::is_neutral_tone(&fm.tone);
            let (levels, curves) = t::what_changed(&fm.tone);
            let label = if levels && curves { "Apply levels and curves" } else if curves { "Apply curves" } else { "Apply" };
            if ui::btn(ui, cx, Id::unique("tone-go"), label, ui::Kind::Primary, changed) {
                *go = Some(true);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("tone-cancel"), "Cancel", false, false) {
                *go = Some(false);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("tone-reset"), "Start again", false, false) {
                fm.tone = t::neutral_tone();
            }
        });
    });
    fm.src = Some(src);
    fm.hist = Some(hist);
}

fn levels_body(ui: &mut Ui, skin: Skin, fm: &mut Form, hist: &[u32; 256], ink: Color32, inner: f32) {
    let ch = fm.channel.index();
    let lv = fm.tone.levels[ch];
    let (r, _) = ui.allocate_exact_size(vec2(inner, 90.0), Sense::hover());
    ui.painter().rect_filled(r, 4.0, skin.pal.raised);
    draw_hist(ui, r, hist, ink.gamma_multiply(0.55));
    // The darkest, middle and lightest, as lines over the histogram.
    let x_of = |v: f64| r.left() + (v as f32 / 255.0) * r.width();
    for (v, c) in [(lv.black, skin.pal.text), (t::gamma_handle_at(lv), skin.pal.accent), (lv.white, skin.pal.text)] {
        ui.painter().line_segment([pos2(x_of(v), r.top()), pos2(x_of(v), r.bottom())], Stroke::new(1.5, c));
    }
    ui::gap(ui, 8.0);
    if let Some(v) = controls::slider(ui, skin, "tone-black", "Darkest", lv.black, &SliderSpec::new(0.0, 253.0), &format!("{}", lv.black), true).value {
        fm.tone.levels[ch] = t::with_black(lv, v);
    }
    ui::gap(ui, 8.0);
    let lv = fm.tone.levels[ch];
    if let Some(v) = controls::slider(ui, skin, "tone-gamma", "Middle", lv.gamma, &SliderSpec::new(t::GAMMA_RANGE.0, 3.0).step(0.01), &format!("{:.2}", lv.gamma), true).value {
        fm.tone.levels[ch] = t::with_gamma(lv, v);
    }
    ui::gap(ui, 8.0);
    let lv = fm.tone.levels[ch];
    if let Some(v) = controls::slider(ui, skin, "tone-white", "Lightest", lv.white, &SliderSpec::new(2.0, 255.0), &format!("{}", lv.white), true).value {
        fm.tone.levels[ch] = t::with_white(lv, v);
    }
    ui::gap(ui, 8.0);
    ui.horizontal(|ui| {
        if controls::button(ui, skin, "tone-auto", "Auto", false, true).clicked() {
            if let Some((b, w)) = t::auto_points(hist, t::AUTO_CLIP) {
                fm.tone.levels[ch] = t::clean_levels(b, w, 1.0);
            }
        }
        if controls::button(ui, skin, "tone-levels-reset", "Reset these", false, !t::is_neutral_levels(fm.tone.levels[ch])).clicked() {
            fm.tone.levels[ch] = t::neutral_levels();
        }
    });
}

fn curves_body(ui: &mut Ui, skin: Skin, fm: &mut Form, hist: &[u32; 256], ink: Color32) {
    let ch = fm.channel.index();
    let side = GRAPH.min(ui.available_width());
    let (r, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag());
    ui.painter().rect_filled(r, 4.0, skin.pal.raised);
    draw_hist(ui, r, hist, ink.gamma_multiply(0.45));
    // Quarter lines.
    for q in 1..4 {
        let f = q as f32 / 4.0;
        ui.painter().line_segment([pos2(r.left() + f * r.width(), r.top()), pos2(r.left() + f * r.width(), r.bottom())], Stroke::new(1.0, skin.pal.line_soft));
        ui.painter().line_segment([pos2(r.left(), r.top() + f * r.height()), pos2(r.right(), r.top() + f * r.height())], Stroke::new(1.0, skin.pal.line_soft));
    }
    let to_screen = |x: f64, y: f64| pos2(r.left() + (x as f32 / 255.0) * r.width(), r.bottom() - (y as f32 / 255.0) * r.height());
    let from_screen = |p: Pos2| (((p.x - r.left()) / r.width() * 255.0).clamp(0.0, 255.0) as f64, ((r.bottom() - p.y) / r.height() * 255.0).clamp(0.0, 255.0) as f64);
    // Grab a point, or put a new one down where the press is and carry on dragging it.
    if resp.drag_started() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let (x, y) = from_screen(p);
            let reach = 11.0 * 255.0 / side as f64;
            let c = &fm.tone.curves[ch];
            let mut i = t::point_near(c, x, y, reach);
            if i.is_none() {
                let (next, at) = t::add_point(c, x, y);
                i = at;
                if at.is_some() {
                    fm.tone.curves[ch] = next;
                }
            }
            fm.held = i;
        }
    }
    if resp.dragged() {
        if let (Some(i), Some(p)) = (fm.held, resp.interact_pointer_pos()) {
            let (x, y) = from_screen(p);
            fm.tone.curves[ch] = t::move_point(&fm.tone.curves[ch], i, x, y);
        }
    }
    if resp.drag_stopped() {
        fm.held = None;
    }
    // Double-click takes a point away.
    if resp.double_clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let (x, y) = from_screen(p);
            if let Some(i) = t::point_near(&fm.tone.curves[ch], x, y, 11.0 * 255.0 / side as f64) {
                fm.tone.curves[ch] = t::remove_point(&fm.tone.curves[ch], i);
            }
        }
    }
    let c = &fm.tone.curves[ch];
    let line: Vec<Pos2> = (0..=255).map(|x| to_screen(x as f64, t::eval_curve(c, x as f64).clamp(0.0, 255.0))).collect();
    ui.painter().add(egui::Shape::line(line, Stroke::new(2.0, if fm.channel == Channel::All { skin.pal.text } else { ink })));
    for (i, p) in c.iter().enumerate() {
        let at = to_screen(p.x, p.y);
        ui.painter().circle_filled(at, if fm.held == Some(i) { 6.0 } else { 4.5 }, skin.pal.accent);
        ui.painter().circle_stroke(at, if fm.held == Some(i) { 6.0 } else { 4.5 }, Stroke::new(1.5, skin.pal.panel));
    }
    ui::gap(ui, 6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (id, label, hint, curve) in t::curve_presets() {
            let on = fm.tone.curves[ch] == curve;
            if super::widgets::chip(ui, skin, Id::unique(("tone-preset", id)), label, on, true).on_hover_text(hint).clicked() {
                fm.tone.curves[ch] = curve;
            }
        }
        if controls::button(ui, skin, "tone-curve-reset", "Straight", false, !t::is_straight(&fm.tone.curves[ch])).clicked() {
            fm.tone.curves[ch] = t::straight_curve();
        }
    });
    ui::gap(ui, 4.0);
    controls::tip(ui, skin, "Click the line to add a point and drag it. Double-click a point to take it away.");
}

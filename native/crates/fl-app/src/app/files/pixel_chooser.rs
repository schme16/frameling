//! "Pixel time! What are we making?" (`src/pixel/Chooser.tsx`): four ways to start a pixel drawing, and a size. Without Quill it
//! reads as today's does with him turned off. The two ways that put frames on artboards wait for artboards.

use super::new_doc::{self, SIZE_CHOICES, WAYS, Way};
use super::ui::{self, BlendOver, Kind};
use crate::app::prefs::widgets::{Cx, cr};
use crate::app::shell::theme::font;
use egui::{Color32, Context, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use fl_format::load::Blobs;
use serde_json::Value;

/// The size row's state: a size from the chips, or your own.
pub struct SizeState {
    pub size: (f64, f64),
    own: bool,
    w_text: String,
    h_text: String,
}

impl SizeState {
    pub fn new() -> SizeState {
        SizeState { size: (32.0, 32.0), own: false, w_text: "32".into(), h_text: "32".into() }
    }

    /// The size to make: whole numbers from 1 to 512 (`clamp`).
    pub fn clamped(&self) -> (f64, f64) {
        let c = |v: f64| if v.is_finite() { v.round().clamp(1.0, 512.0) } else { 32.0 };
        (c(self.size.0), c(self.size.1))
    }
}

impl Default for SizeState {
    fn default() -> Self {
        SizeState::new()
    }
}

pub struct PixelChooser {
    pub way: Way,
    chose: bool,
    pub size: SizeState,
}

pub enum PixelOut {
    Open,
    Close,
    Back,
    Start { doc: Value, blobs: Blobs, label: String },
}

impl PixelChooser {
    pub fn new() -> PixelChooser {
        // An animation starts picked, the one Quill recommends, so Enter always makes a sprite.
        PixelChooser { way: Way::Animation, chose: false, size: SizeState::new() }
    }

    fn start(&self) -> Option<PixelOut> {
        start_sprite(self.way, &self.size)
    }
}

impl Default for PixelChooser {
    fn default() -> Self {
        PixelChooser::new()
    }
}

fn ready(way: Way) -> &'static str {
    match way {
        Way::Picture => "One lovely picture. Simple and sweet!",
        Way::Animation => "Frames on a timeline, just like you know it.",
        Way::Boards => "Every frame gets its own little board. Tidy!",
        Way::Sheet => "The whole show, all on one sheet (can I be on it too?)",
    }
}

fn ask(way: Way) -> &'static str {
    match way {
        Way::Picture => "How big is the picture?",
        Way::Animation | Way::Boards => "How big is each frame?",
        Way::Sheet => "How big is each sprite?",
    }
}

/// A small diagram of each way: a frame, frames in a row, boards side by side, a sheet of sprites.
fn diagram(ui: &mut Ui, r: Rect, way: Way, ink: Color32, fill: Color32) {
    let p = ui.painter().clone();
    let stroke = Stroke::new(2.0, ink);
    let boxes: Vec<Rect> = match way {
        Way::Picture => vec![Rect::from_center_size(r.center(), vec2(r.height() * 0.8, r.height() * 0.8))],
        Way::Animation => (0..3).map(|i| Rect::from_center_size(pos2(r.center().x + (i as f32 - 1.0) * r.width() * 0.3, r.center().y), vec2(r.width() * 0.24, r.height() * 0.6))).collect(),
        Way::Boards => (0..3).map(|i| Rect::from_center_size(pos2(r.center().x + (i as f32 - 1.0) * r.width() * 0.3, r.center().y), vec2(r.width() * 0.26, r.width() * 0.26))).collect(),
        Way::Sheet => {
            let s = r.height() * 0.38;
            (0..4).map(|i| Rect::from_center_size(pos2(r.center().x + ((i % 2) as f32 - 0.5) * s * 1.15, r.center().y + ((i / 2) as f32 - 0.5) * s * 1.15), vec2(s, s))).collect()
        }
    };
    for b in boxes {
        p.rect_filled(b, 3.0, fill);
        p.rect_stroke(b, 3.0, stroke, StrokeKind::Inside);
    }
}

/// The sprite for a way and a size, ready to start.
pub fn start_sprite(way: Way, size: &SizeState) -> Option<PixelOut> {
    let (w, h) = size.clamped();
    let mut blobs = Blobs::new();
    new_doc::new_sprite_doc(way, w, h, &mut blobs).map(|doc| PixelOut::Start { doc, blobs, label: "sprite".into() })
}

/// What was done to the four cards.
pub enum WayClick {
    Nothing,
    Pick(Way),
    Start(Way),
}

/// The four ways, as cards (`WayCards`). `chosen` is the one with the ring round it.
pub fn way_cards(ui: &mut Ui, cx: &mut Cx, body_w: f32, chosen: Option<Way>) -> WayClick {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let mut out = WayClick::Nothing;
    let gap = 12.0;
    let cw = (body_w - gap * 3.0) / 4.0;
    let heights: Vec<f32> = WAYS
        .iter()
        .map(|w| {
            let blurb = ui::measure(ui, w.blurb, 400, m.fs_small, look, cw - 20.0);
            20.0 + 90.0 + 6.0 + 20.0 + if w.tag.is_some() { 6.0 + 20.0 } else { 0.0 } + 6.0 + blurb.size().y + 4.0 + if matches!(w.way, Way::Boards | Way::Sheet) { 40.0 } else { 0.0 }
        })
        .collect();
    let tall = heights.iter().cloned().fold(0.0, f32::max);
    let (area, _) = ui.allocate_exact_size(vec2(body_w, tall), Sense::hover());
    for (i, w) in WAYS.iter().enumerate() {
        let r = Rect::from_min_size(area.min + vec2(i as f32 * (cw + gap), 0.0), vec2(cw, tall));
        let blocked = matches!(w.way, Way::Boards | Way::Sheet);
        let resp = ui.interact(r, Id::unique(("files-way", i)), if blocked { Sense::hover() } else { Sense::click() });
        let on = chosen == Some(w.way);
        let hot = resp.hovered() && !blocked;
        let rr = if hot { r.translate(vec2(0.0, -2.0)) } else { r };
        let fade = if blocked { 0.5 } else { 1.0 };
        let p = ui.painter().clone();
        p.rect_filled(rr, cr(m.radius), pal.raised);
        if on {
            p.rect_stroke(rr.expand(2.0), cr(m.radius + 2.0), Stroke::new(2.0, ui::dim(pal.chosen_bg, 0.35)), StrokeKind::Inside);
        }
        p.rect_stroke(rr, cr(m.radius), Stroke::new(2.0, if on { pal.chosen_bg } else if hot { ui::dim(pal.chosen_bg, 0.55).blend_over(pal.line) } else { pal.line }), StrokeKind::Inside);
        let art = Rect::from_min_size(rr.min + vec2(10.0, 10.0), vec2(cw - 20.0, 90.0));
        p.rect_filled(art, cr(m.radius_small), ui::dim(pal.grape, 0.1).blend_over(pal.panel_2));
        diagram(ui, art, w.way, ui::dim(pal.text, fade), pal.raised);
        let mut y = art.bottom() + 6.0;
        let name = p.layout_no_wrap(w.name.to_string(), font(look, 800, 15.0), ui::dim(pal.text, fade));
        p.galley(pos2(art.left(), y), name.clone(), Color32::PLACEHOLDER);
        y += name.size().y + 6.0;
        if let Some(tag) = w.tag {
            let g = p.layout_no_wrap(tag.to_string(), font(look, 700, m.fs_small), pal.text);
            let tr = Rect::from_min_size(pos2(art.left(), y), vec2(g.size().x + 18.0, g.size().y + 2.0));
            p.rect_filled(tr, cr(tr.height() / 2.0), ui::dim(pal.chosen_bg, 0.22).blend_over(pal.panel));
            p.rect_stroke(tr, cr(tr.height() / 2.0), Stroke::new(1.0, ui::dim(pal.chosen_bg, 0.5)), StrokeKind::Inside);
            p.galley(pos2(tr.left() + 9.0, tr.center().y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
            y += tr.height() + 6.0;
        }
        let blurb = p.layout_job(egui::text::LayoutJob { wrap: egui::epaint::text::TextWrapping::wrap_at_width(cw - 20.0), ..egui::text::LayoutJob::simple_format(w.blurb.to_string(), egui::text::TextFormat { font_id: font(look, 400, m.fs_small), color: ui::dim(pal.muted, fade), line_height: Some(16.2), ..Default::default() }) });
        p.galley(pos2(art.left(), y), blurb, Color32::PLACEHOLDER);
        if blocked {
            let note = p.layout_job(egui::text::LayoutJob { wrap: egui::epaint::text::TextWrapping::wrap_at_width(cw - 20.0), ..egui::text::LayoutJob::simple_format("Needs artboards, which are not in the native app yet.".to_string(), egui::text::TextFormat { font_id: font(look, 600, 11.0), color: pal.faint, ..Default::default() }) });
            p.galley(pos2(art.left(), rr.bottom() - 10.0 - note.size().y), note, Color32::PLACEHOLDER);
        }
        if hot {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.double_clicked() {
            out = WayClick::Start(w.way);
        } else if resp.clicked() {
            out = WayClick::Pick(w.way);
        }
    }
    out
}

/// The size row (`SizeRow`): a label, chips for the usual sizes, and your own.
pub fn size_row(ui: &mut Ui, cx: &mut Cx, label_text: &str, st: &mut SizeState, body_w: f32) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let (row, _) = ui.allocate_exact_size(vec2(body_w, 32.0), Sense::hover());
    let label = ui.painter().layout_no_wrap(label_text.to_string(), font(look, 700, m.fs), pal.text);
    ui.painter().galley(pos2(row.left(), row.center().y - label.size().y / 2.0), label.clone(), Color32::PLACEHOLDER);
    let mut x = row.left() + label.size().x + 10.0;
    let mut chips: Vec<(String, bool, Option<(f64, f64)>)> = SIZE_CHOICES.iter().map(|(w, h)| (format!("{w} x {h}"), !st.own && st.size == (*w, *h), Some((*w, *h)))).collect();
    chips.push(("Your own size".into(), st.own, None));
    for (i, (text, on, size)) in chips.iter().enumerate() {
        let g = ui.painter().layout_no_wrap(text.clone(), font(look, 700, m.fs_small), if *on { pal.chosen_fg } else { pal.text });
        let r = Rect::from_min_size(pos2(x, row.center().y - 13.0), vec2(g.size().x + 24.0, 26.0));
        let resp = ui.interact(r, Id::unique(("files-size", i)), Sense::click());
        let pill = cr(if look == crate::app::shell::theme::Look::Cosy { 13.0 } else { m.radius_small });
        ui.painter().rect_filled(r, pill, if *on { pal.chosen_bg } else if resp.hovered() { pal.hover_bg } else { pal.raised });
        ui.painter().rect_stroke(r, pill, Stroke::new(1.0, if *on { Color32::TRANSPARENT } else { pal.line }), StrokeKind::Inside);
        ui.painter().galley(pos2(r.left() + 12.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            match size {
                Some(s) => {
                    st.own = false;
                    st.size = *s;
                    st.w_text = format!("{}", s.0);
                    st.h_text = format!("{}", s.1);
                }
                None => st.own = true,
            }
        }
        x += r.width() + 6.0;
    }
    if st.own {
        x += 4.0;
        for k in 0..2 {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(x, row.top()), vec2(64.0, 32.0))));
            let text = if k == 0 { &mut st.w_text } else { &mut st.h_text };
            ui::input(&mut child, cx, Id::unique(("files-pixel-own", k)), text, 64.0, "");
            x += 64.0 + 6.0;
            if k == 0 {
                ui.painter().text(pos2(x, row.center().y), egui::Align2::LEFT_CENTER, "x", font(look, 400, m.fs), pal.muted);
                x += 14.0;
            }
        }
        ui.painter().text(pos2(x, row.center().y), egui::Align2::LEFT_CENTER, "pixels", font(look, 400, m.fs), pal.muted);
        let n = |s: &str| s.trim().parse::<f64>().unwrap_or(0.0);
        st.size = (n(&st.w_text), n(&st.h_text));
    }
}

pub fn show(ctx: &Context, cx: &mut Cx, c: &mut PixelChooser) -> PixelOut {
    let mut out = PixelOut::Open;
    if ui::backdrop(ctx, cx.pal, "pixel") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out = PixelOut::Close;
    }
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let screen = ctx.content_rect();
    let width = (screen.width() - 48.0).min(900.0);
    let body_w = width - 34.0;
    ui::window(ctx, cx, "pixel", width, true, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 16, bottom: 4 }).show(ui, |ui| {
            ui.set_width(width - 40.0);
            ui::words(ui, "Pixel time! What are we making?", 800, 22.0, pal.text, look, width - 40.0);
            ui::gap(ui, 4.0);
            ui::words(ui, "Pick the one that sounds most like it, but don't stress too hard, you can change your mind later.", 400, m.fs, pal.muted, look, width - 40.0);
        });
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 14, top: 8, bottom: 12 }).show(ui, |ui| {
            ui.set_width(body_w);
            ui::gap(ui, 10.0);
            match way_cards(ui, cx, body_w, Some(c.way)) {
                WayClick::Nothing => {}
                WayClick::Pick(w) => {
                    c.way = w;
                    c.chose = true;
                }
                WayClick::Start(w) => {
                    c.way = w;
                    c.chose = true;
                    if let Some(o) = c.start() {
                        out = o;
                    }
                }
            }
            ui::gap(ui, 14.0);
            size_row(ui, cx, ask(c.way), &mut c.size, body_w);
            ui::gap(ui, 8.0);
            ui::words(ui, if c.chose { ready(c.way) } else { "Not sure? I've picked An animation for you. You can switch any time, and nothing is lost." }, 400, m.fs, pal.muted, look, body_w);
        });
        ui::line(ui, &pal, width);
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.set_width(width - 40.0);
            ui::right_aligned(ui, width - 40.0, m.control_h, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui::btn(ui, cx, Id::unique("files-pixel-start"), "Start", Kind::Primary, true) || ctx.input(|i| i.key_pressed(Key::Enter)) {
                    if let Some(o) = c.start() {
                        out = o;
                    }
                }
                if ui::btn(ui, cx, Id::unique("files-pixel-back"), "Back", Kind::Plain, true) {
                    out = PixelOut::Back;
                }
            });
        });
    });
    out
}

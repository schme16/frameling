//! The options of the soft paint tools and of chalk and charcoal (`src/soft/Options.tsx`, `src/dry/Options.tsx`, `PaperGroup.tsx`,
//! `PaperPicker.tsx`): size, hardness and flow for the tool you are on, the medium and the paper first for the chalk tool since
//! those make the look, a plain-words line whenever the soft edge is being dithered (and why), and the pen switches.
//!
//! Left for later: the little sample stroke at the top (the brush picture), the mirror lines and the parts of a saved brush.

use super::{fmt, ToolOptionsPanel, GAP};
use crate::app::controls::{self, slider, SliderSpec, Skin};
use crate::app::dock::panel::PanelCx;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::layout;
use egui::{pos2, vec2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_dab::paper::{paper_tile, PaperKind, TILE};
use fl_doc::jv::s as jstr;
use fl_media::dry::{medium_info, MEDIA, PAPERS};
use fl_media::settings::{DRY_SIZE, FLOW_RANGE, PRESS_RANGE, SOFT_SIZE};
use fl_media::sheet::{paper_now, paper_said, Source};
use fl_media::soft::{edge_for, SoftKind};

/// What the Paper box asks for: a paper picked, the brush kept on the sheet's paper or let go of it, or its own paper put back as it came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaperAct {
    Pick(PaperKind),
    Keep,
    Release,
    Reset,
}

/// The tool ids this file draws the options of.
pub fn handles(id: &str) -> bool {
    SoftKind::of(id).is_some() || id == crate::app::draw::media::DRY_TOOL
}

/// What each tool's flow slider is called, and what it does, in plain words.
pub(super) fn flow_words(k: SoftKind) -> (&'static str, &'static str) {
    match k {
        SoftKind::Airbrush => ("Flow", "How much paint one pass lays down. Low flow is light and builds up as you go over it again."),
        SoftKind::SoftBrush => ("Flow", "How much paint one stroke lays down. Low flow is see-through, and builds up as you go over it with another stroke."),
        SoftKind::SoftEraser => ("Strength", "How much one stroke takes away. Low strength fades what is there, and goes further when you rub again."),
        SoftKind::Highlighter => ("Strength", "How strongly the colour goes on. The line underneath shows through at any strength."),
        SoftKind::Smudge => ("Strength", "How far the colour is pushed. Low strength drags a light, short smear; high strength drags it a long way."),
    }
}

fn tip_words(k: SoftKind) -> &'static str {
    match k {
        SoftKind::Airbrush => "Spray soft colour. Go slowly, or hold still, to build it up.",
        SoftKind::SoftBrush => "A round brush whose edge fades out. Slide Hardness up for a firmer edge.",
        SoftKind::SoftEraser => "Rubs out with a soft edge, so what is left fades away instead of stopping.",
        SoftKind::Highlighter => "Lays colour over your lines without covering them, like a marker over print.",
        SoftKind::Smudge => "Press where the colour is and drag. It pushes that colour along, like a finger in wet paint. Smudge ignores mirror drawing.",
    }
}

/// The line that says why the soft edge is dithered, or None when it is smooth (`edgeNote`).
pub fn edge_note(locked: bool, pixel_perfect: bool, crisp_answer: bool, what: &str) -> Option<String> {
    match edge_for(locked, pixel_perfect, crisp_answer).1 {
        Some("locked") => Some(format!("This layer keeps to its palette, so {what}. Every pixel stays one of your palette colours.")),
        Some("perfect") => Some(format!("Pixel perfect is on, so {what}. Every pixel stays whole.")),
        _ => None,
    }
}

pub(super) fn hardness_words(pct: u32, edge_label: bool) -> String {
    match pct {
        0 => "Soft all through".into(),
        100 => "Hard edge".into(),
        v => {
            let _ = edge_label;
            format!("{v}%")
        }
    }
}

impl ToolOptionsPanel {
    pub(super) fn media(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, tool: &str, pixel: bool) {
        if !pixel {
            controls::tip(ui, s, if tool == "charcoal" { "Chalk and charcoal catch on paper, which only pixel layers can hold. Pick a pixel layer in the timeline first." } else { "Soft paint makes soft edges, which only pixel layers can hold. Pick a pixel layer in the timeline first." });
            return;
        }
        // What the layer and the remembered answers make of the edge.
        let locked = {
            let st = cx.store.borrow();
            let doc = st.doc();
            let id = st.ui().active_layer_id.clone();
            fl_doc::doc::find_layer(doc, id.as_deref()).or_else(|| doc.get("layers").and_then(|l| l.as_array()).and_then(|l| l.last())).is_some_and(|l| jstr(l, "kind") == Some("pixel") && fl_doc::jv::has(l, "paletteLock"))
        };
        let crisp = self.choices.current_choice("soft.edge").as_deref().unwrap_or("crisp") == "crisp";
        if let Some(lib) = self.library.clone() {
            let ink = {
                let colour = cx.store.borrow().ui().color.clone();
                super::preview::ink_of(&colour, s.pal.panel_2, s.pal.text)
            };
            let lb = lib.clone();
            let mut paint = |ui: &Ui, r: egui::Rect| crate::app::brushes::picker::pixel_paint(&lb, ui, ink, r);
            crate::app::brushes::picker::preview_button(&lib, ui, cx, s, &mut paint);
            crate::app::brushes::picker::kept_note(&lib, ui, s);
            crate::app::brushes::picker::actions(&lib, ui, s);
            ui.add_space(GAP);
        }
        match SoftKind::of(tool) {
            Some(k) => self.soft_options(ui, cx, s, k, locked, crisp),
            None => self.dry_options(ui, cx, s, locked, crisp),
        }
    }

    fn edge_line(&mut self, ui: &mut Ui, s: Skin, locked: bool, crisp: bool, what: &str, button: &str) {
        let Some(note) = edge_note(locked, false, crisp, what) else { return };
        ui.add_space(GAP);
        controls::tip(ui, s, &note);
        if !locked {
            ui.add_space(4.0);
            if controls::button(ui, s, "media-edge-smooth", button, true, true).clicked() {
                self.choices.set_choice("soft.edge", Some("smooth"));
            }
        }
    }

    fn soft_options(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, k: SoftKind, locked: bool, crisp: bool) {
        let o = self.state.borrow().soft.tool(k);
        let hold = self.state.borrow().soft.hold_builds;
        let spec = SliderSpec::new(SOFT_SIZE.0, SOFT_SIZE.1).curved(SOFT_SIZE.1);
        let r = slider(ui, s, ("soft-size", k.id()), "Size", o.size, &spec, &format!("{} pixel{} across", fmt(o.size), if o.size == 1.0 { "" } else { "s" }), true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_soft(|t| t.set_tool(k, |o| o.size = v.round()));
        }
        if k != SoftKind::Smudge {
            ui.add_space(GAP);
            let pct = (o.hardness * 100.0).round();
            let r = slider(ui, s, ("soft-hardness", k.id()), "Hardness", pct, &SliderSpec::new(0.0, 100.0), &hardness_words(pct as u32, false), true);
            if let Some(v) = r.value {
                self.state.borrow_mut().set_soft(|t| t.set_tool(k, |o| o.hardness = v / 100.0));
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "How much of the brush is solid before it starts to fade. Low is soft and airy, high is firm with a thin fade.");
        }
        let (label, hint) = flow_words(k);
        ui.add_space(GAP);
        let pct = (o.flow * 100.0).round();
        let r = slider(ui, s, ("soft-flow", k.id()), label, pct, &SliderSpec::new((FLOW_RANGE.0 * 100.0).round(), 100.0), &format!("{}%", fmt(pct)), true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_soft(|t| t.set_tool(k, |o| o.flow = v / 100.0));
        }
        ui.add_space(4.0);
        controls::tip(ui, s, hint);
        if k == SoftKind::Airbrush {
            ui.add_space(GAP);
            if controls::toggle(ui, s, "soft-builds-up", "Builds up while you hold still", hold, true) {
                self.state.borrow_mut().set_soft(|t| t.hold_builds = !hold);
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "Keep the pen or mouse down in one place and the colour gets denser, like a real airbrush.");
        }
        let what = if k == SoftKind::Smudge { "smudge moves whole pixels instead of blending them" } else { "the soft edge is a pattern of dots instead of see-through pixels" };
        self.edge_line(ui, s, locked, crisp, what, "Make the edge smooth instead");
        ui.add_space(GAP);
        controls::tip(ui, s, tip_words(k));
        ui.add_space(GAP);
        self.pen_options(ui, cx, s, k.id(), true, false, true);
    }

    fn dry_options(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, locked: bool, crisp: bool) {
        let (medium, paper) = {
            let st = self.state.borrow();
            (st.dry.medium, st.dry.paper)
        };
        let info = medium_info(medium);
        let labels: Vec<&str> = MEDIA.iter().map(|m| m.label).collect();
        let at = MEDIA.iter().position(|m| m.id == medium).unwrap_or(0);
        if let Some(i) = controls::choice_rows(ui, s, "dry-medium", "Medium", &labels, at, true, 2) {
            let id = MEDIA[i].id;
            self.state.borrow_mut().set_dry(|d| d.medium = id);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, info.hint);
        ui.add_space(GAP);
        if let Some(PaperAct::Pick(p)) = self.paper_group(ui, s, paper, None, false, None) {
            self.state.borrow_mut().set_dry(|d| d.paper = p);
        }
        ui.add_space(GAP);
        let o = self.state.borrow().dry.tool(medium);
        let r = slider(ui, s, ("dry-size", medium.hash_id()), "Size", o.size, &SliderSpec::new(DRY_SIZE.0, DRY_SIZE.1).curved(DRY_SIZE.1), &format!("{} pixel{} across", fmt(o.size), if o.size == 1.0 { "" } else { "s" }), true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_dry(|d| d.set_tool(medium, |o| o.size = v.round()));
        }
        ui.add_space(GAP);
        let pct = (o.press * 100.0).round();
        let r = slider(ui, s, ("dry-press", medium.hash_id()), "Pressure", pct, &SliderSpec::new((PRESS_RANGE.0 * 100.0).round(), 100.0), &format!("{}%", fmt(pct)), true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_dry(|d| d.set_tool(medium, |o| o.press = v / 100.0));
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Light pressure only catches the high points of the paper. Hard pressure fills the dips in too.");
        ui.add_space(GAP);
        let pct = (o.hardness * 100.0).round();
        let r = slider(ui, s, ("dry-edge", medium.hash_id()), "Edge", pct, &SliderSpec::new(0.0, 100.0), &hardness_words(pct as u32, true), true);
        if let Some(v) = r.value {
            self.state.borrow_mut().set_dry(|d| d.set_tool(medium, |o| o.hardness = v / 100.0));
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "How much of the stick is solid before it fades. Low is dusty and wide, high is firm.");
        self.edge_line(ui, s, locked, crisp, "the grain is made of whole pixels instead of see-through ones", "Make the grain smooth instead");
        ui.add_space(GAP);
        controls::tip(ui, s, "Rub it in with Smudge, or lift it out with the Soft eraser.");
        ui.add_space(GAP);
        self.pen_options(ui, cx, s, "charcoal", true, false, true);
    }

    /// The Paper box: one control for the paper, the same in every tool that catches on it, set apart from the brush's own settings by its
    /// own heading and a line that says whose paper it is (`PaperGroup.tsx`). The paper is the sheet's: picking one picks it for all of them.
    /// A brush that can keep a paper of its own (`own_ok`) says so in words, and keeping or letting go is one button. Says what was asked for;
    /// the caller changes the brush.
    pub(super) fn paper_group(&mut self, ui: &mut Ui, s: Skin, paper: PaperKind, own: Option<PaperKind>, own_ok: bool, changed: Option<bool>) -> Option<PaperAct> {
        // A line and some air, so the paper reads as the sheet's own box and not as one more brush setting.
        let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().line_segment([rule.left_center(), rule.right_center()], Stroke::new(1.0, s.pal.line_soft));
        ui.add_space(10.0);
        let now = paper_now(paper, own);
        let info = fl_media::dry::paper_info(now.paper);
        let whose = if now.source == Source::Sheet { "the sheet\u{2019}s" } else { "this brush\u{2019}s own" };
        controls::head(ui, s, "Paper", Some(&format!("{}, {whose}", info.label)));
        ui.add_space(6.0);
        let n = PAPERS.len();
        let gap = 6.0;
        let w = ((ui.available_width() - gap * (n as f32 - 1.0)) / n as f32).floor().clamp(28.0, 64.0);
        let mut act = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for p in PAPERS.iter() {
                let (r, resp) = ui.allocate_exact_size(vec2(w, w + 16.0), Sense::click());
                crate::app::shell::pointer::hand(&resp);
                let tex = swatch(ui.ctx(), p.id);
                let picture = Rect::from_min_size(r.min, vec2(w, w));
                let on = p.id == now.paper;
                let painter = ui.painter();
                painter.image(tex.id(), picture, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                painter.rect_stroke(picture, CornerRadius::same(4), Stroke::new(if on { 2.0 } else { 1.0 }, if on { s.pal.accent } else { s.pal.line }), StrokeKind::Inside);
                let g = layout(painter, p.label, font(s.look, if on { 700 } else { 500 }, 10.5), if on { s.pal.text } else { s.pal.muted });
                painter.galley(pos2(r.center().x - g.size().x / 2.0, r.top() + w + 2.0), g, Color32::PLACEHOLDER);
                if resp.clicked() {
                    act = Some(PaperAct::Pick(p.id));
                }
                let _ = crate::app::shell::tip::TipExt::tip(resp, p.hint);
            }
        });
        ui.add_space(4.0);
        controls::tip(ui, s, &paper_said(&now, paper));
        if own_ok {
            ui.add_space(6.0);
            if now.source == Source::Brush {
                if controls::button(ui, s, "paper-release", "Use the sheet\u{2019}s paper", false, true).clicked() {
                    act = Some(PaperAct::Release);
                }
            } else if controls::button(ui, s, "paper-keep", &format!("Keep this brush on {}", fl_media::dry::paper_info(paper).label), false, true).clicked() {
                act = Some(PaperAct::Keep);
            }
            if changed == Some(true) {
                ui.add_space(4.0);
                if controls::button(ui, s, "paper-reset", "Put the paper back as the brush comes", false, true).clicked() {
                    act = Some(PaperAct::Reset);
                }
            }
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "The paper stays put on the page, so strokes over each other meet the same bumps.");
        act
    }
}

trait HashId {
    fn hash_id(self) -> &'static str;
}

impl HashId for fl_media::dry::DryId {
    fn hash_id(self) -> &'static str {
        medium_info(self).name
    }
}

/// A picture of a paper's bumps, for its swatch: a corner of the tile in greys, made once.
fn swatch(ctx: &egui::Context, kind: PaperKind) -> egui::TextureHandle {
    let id = egui::Id::unique(("paper-swatch", kind.name()));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    const SIDE: usize = 48;
    let tile = paper_tile(kind);
    let mut px = Vec::with_capacity(SIDE * SIDE);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let h = tile[(y % TILE) * TILE + x % TILE] as f32 / 255.0;
            // Pale paper with the pits a little darker.
            let v = (206.0 + 44.0 * h).round() as u8;
            px.push(Color32::from_rgb(v, v, (v as f32 * 0.97) as u8));
        }
    }
    let img = egui::ColorImage { size: [SIDE, SIDE], source_size: vec2(SIDE as f32, SIDE as f32), pixels: px };
    let t = ctx.load_texture(format!("paper-swatch-{}", kind.name()), img, egui::TextureOptions::NEAREST);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

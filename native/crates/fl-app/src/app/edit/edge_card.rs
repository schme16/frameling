//! The card for Grow, shrink or feather (`src/select/EdgeDialog.tsx`): pick the way, type how far, press the button. On shapes, grow and shrink
//! make them bigger or smaller all the way round and feather softens their edges. What it was last set to is kept, so the quick commands start
//! from it. On a pixel selection the card also shows a live look at the edge: what is picked tinted blue, the rest dimmed, a soft edge fading.

use super::cmds::{EdgeWay, EditCmd};
use super::state::{Ask, EditState};
use crate::app::draw::clip::ToolCmd;
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{vec2, Context, Id, Key, Modifiers, Ui};
use fl_pixel::mask::{feather_mask, grow_mask, mask_count, Mask};
use std::rc::Rc;

/// What the live look needs of a pixel selection: the picture it is on and the selection.
pub struct EdgeSource {
    pub width: usize,
    pub height: usize,
    pub base: Vec<u8>,
    pub mask: Mask,
}

/// The selection after one of the three (`edgeOf`). Feather keeps its own radius (a soft edge); the others make a hard edge.
pub fn edge_of(m: &Mask, way: EdgeWay, px: f64) -> Mask {
    match way {
        EdgeWay::Grow => grow_mask(m, px),
        EdgeWay::Shrink => grow_mask(m, -px),
        EdgeWay::Feather => feather_mask(m, px),
    }
}

/// The picture with the edge on it: what is outside the selection is dimmed, what is in it gets a blue tint that thins out along a soft
/// edge (`Preview` in `EdgeDialog.tsx`). RGBA, straight.
pub fn preview_pixels(base: &[u8], mask: &Mask) -> Vec<u8> {
    let mut out = base.to_vec();
    for i in 0..mask.bits.len().min(base.len() / 4) {
        let k = mask.soft.as_ref().map_or(f64::from(mask.bits[i]) * 255.0, |c| f64::from(c[i])) / 255.0;
        let a = (f64::from(base[i * 4 + 3]) * (0.3 + 0.7 * k)).round();
        out[i * 4 + 3] = a as u8;
        if k > 0.0 {
            let t = 0.3 * k;
            for (c, to) in [(0, 74.0), (1, 163.0), (2, 255.0)] {
                out[i * 4 + c] = (f64::from(out[i * 4 + c]) * (1.0 - t) + to * t).round().clamp(0.0, 255.0) as u8;
            }
            out[i * 4 + 3] = (a.max((255.0 * t).round())) as u8;
        }
    }
    out
}

pub struct EdgeCard {
    open: Option<Form>,
    cmds: super::commands::Queue,
}

struct Form {
    way: EdgeWay,
    px: f64,
    /// The pixel selection the look is made from; None on shapes.
    src: Option<EdgeSource>,
    /// The look as a picture, and what it was made for.
    tex: Option<(egui::TextureHandle, EdgeWay, f64)>,
    /// The first frame, when the pixel selection has not been handed over yet.
    wants_source: bool,
}

impl EdgeCard {
    pub fn new(cmds: super::commands::Queue) -> EdgeCard {
        EdgeCard { open: None, cmds }
    }

    /// The card is open and has not been given the pixel selection yet (the app hands it over, if there is one).
    pub fn wants_source(&self) -> bool {
        self.open.as_ref().is_some_and(|f| f.wants_source)
    }

    pub fn give_source(&mut self, src: Option<EdgeSource>) {
        if let Some(f) = self.open.as_mut() {
            f.src = src;
            f.wants_source = false;
        }
    }

    pub fn show(&mut self, ctx: &Context, shell: &mut Shell, state: &Rc<EditState>) {
        let asks: Vec<Ask> = std::mem::take(&mut *state.asks.borrow_mut());
        for a in asks {
            match a {
                Ask::Edge => self.open = Some(Form { way: EdgeWay::Feather, px: state.reach.get(), src: None, tex: None, wants_source: true }),
                other => state.asks.borrow_mut().push(other),
            }
        }
        let Some(mut fm) = self.open.take() else { return };
        let (pal, look) = (shell.palette().clone(), shell.look());
        ui::raise(ctx, "edge-card");
        let mut go = None::<bool>;
        if ui::backdrop(ctx, &pal, "edge-card") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            go = Some(false);
        }
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        ui::window(ctx, &mut cx, "edge-card", 420.0, true, |ui, cx| body(ui, cx, &mut fm, enter, &mut go));
        match go {
            Some(true) => {
                let px = state.remember_reach(fm.px);
                self.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::Edge { way: fm.way, px }));
            }
            Some(false) => {}
            None => self.open = Some(fm),
        }
    }
}

const WAYS: [(EdgeWay, &str, &str, &str); 3] = [
    (EdgeWay::Grow, "Grow", "Pushes the edge out, so a bit more is picked all the way round.", "Makes each picked shape a bit bigger all the way round."),
    (EdgeWay::Shrink, "Shrink", "Pulls the edge in, so a bit less is picked all the way round.", "Makes each picked shape a bit smaller all the way round."),
    (EdgeWay::Feather, "Feather", "Fades the edge, so a paste, a fill or a delete blends in instead of looking cut out.", "Softens the edges of the picked shapes."),
];

fn body(ui: &mut Ui, cx: &mut Cx, fm: &mut Form, enter: bool, go: &mut Option<bool>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = 420.0 - 44.0;
    let on_shapes = fm.src.is_none();
    // The look at the edge, made again only when the way or the amount changed.
    let after = fm.src.as_ref().map(|s| edge_of(&s.mask, fm.way, fm.px.round()));
    let gone = after.as_ref().is_some_and(|a| mask_count(a) == 0);
    if let (Some(src), Some(a)) = (&fm.src, &after) {
        if fm.tex.as_ref().is_none_or(|(_, w, p)| *w != fm.way || *p != fm.px) {
            let img = egui::ColorImage::from_rgba_unmultiplied([src.width, src.height], &preview_pixels(&src.base, a));
            fm.tex = Some((ui.ctx().load_texture("edge-card-look", img, egui::TextureOptions::NEAREST), fm.way, fm.px));
        }
    }
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Grow, shrink or feather the selection", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 8.0);
        if let (Some(src), Some((tex, _, _))) = (&fm.src, &fm.tex) {
            let (bw, bh) = (inner, 170.0);
            let k = (bw / src.width as f32).min(bh / src.height as f32).max(0.01);
            let (r, _) = ui.allocate_exact_size(vec2(bw, src.height as f32 * k), egui::Sense::hover());
            let at = egui::Rect::from_center_size(r.center(), vec2(src.width as f32 * k, src.height as f32 * k));
            ui.painter().rect_filled(at, 0.0, pal.raised);
            ui.painter().image(tex.id(), at, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            ui::gap(ui, 8.0);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (way, label, _, _) in WAYS {
                if super::widgets::chip(ui, crate::app::controls::Skin::new(&pal, look), Id::unique(("edge-way", label)), label, fm.way == way, true).clicked() {
                    fm.way = way;
                }
            }
        });
        ui::gap(ui, 10.0);
        let spec = crate::app::controls::SliderSpec::new(1.0, if on_shapes { 60.0 } else { 40.0 }).step(1.0);
        if let Some(v) = crate::app::controls::slider(ui, crate::app::controls::Skin::new(&pal, look), "edge-amount", "Amount", fm.px.clamp(1.0, 60.0), &spec, &format!("{} px", fm.px.round()), true).value {
            fm.px = v;
        }
        ui::gap(ui, 8.0);
        let (_, _, pixel, shapes) = WAYS.iter().find(|w| w.0 == fm.way).copied().unwrap_or(WAYS[0]);
        let mut words = (if on_shapes { shapes } else { pixel }).to_string();
        if gone {
            words.push_str(" That is more than the selection has, so it would be gone. Try less.");
        }
        if fm.way == EdgeWay::Feather && !on_shapes {
            words.push_str(" Grow and Shrink make the edge sharp again, so feather last.");
        }
        ui::words(ui, &words, 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 8.0);
    });
    ui::line(ui, &pal, 420.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            let label = WAYS.iter().find(|w| w.0 == fm.way).map_or("Grow", |w| w.1);
            if ui::btn(ui, cx, Id::unique("edge-go"), label, ui::Kind::Primary, !gone) || (enter && !gone) {
                *go = Some(true);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("edge-cancel"), "Cancel", false, false) {
                *go = Some(false);
            }
        });
    });
}

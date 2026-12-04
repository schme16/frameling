//! The card for "Turn by any angle" (`src/pixel/RotateDialog.tsx`): a slider and a live, crisp look at the turned drawing, and quick angles
//! under it. The turn is without blur (every pixel keeps one of the drawing's own colours), done by `fl_pixel::transform::rotate_smooth`.

use super::state::{Ask, EditState};
use crate::app::draw::clip::{PixelOp, ToolCmd};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{vec2, Context, Id, Key, Modifiers, Ui};
use fl_pixel::mask::Mask;
use fl_pixel::transform::{apply_in_selection, content_bounds, rotate_smooth, Around, SelectionKind};
use std::rc::Rc;

/// What the live look needs: the picture on this frame as a whole grid, and the pixel selection if there is one.
pub struct RotateSource {
    pub width: usize,
    pub height: usize,
    pub base: Vec<u8>,
    pub mask: Option<Mask>,
}

/// The picture turned by this angle: just the selected pixels around their box when something is selected, else the whole drawing.
pub fn turned(src: &RotateSource, angle: f64) -> Vec<u8> {
    let (w, h) = (src.width, src.height);
    let op = |p: &[u8], b: Option<fl_pixel::mask::Box4>| Some(rotate_smooth(p, w, h, angle, b.map_or(Around::Content, Around::Box)));
    match &src.mask {
        Some(m) => apply_in_selection(&src.base, m, SelectionKind::Transform, &op).map_or_else(|| src.base.clone(), |a| a.pixels),
        None => rotate_smooth(&src.base, w, h, angle, Around::Content),
    }
}

/// True when there is something to turn.
pub fn has_art(src: &RotateSource) -> bool {
    content_bounds(&src.base, src.width, src.height).is_some()
}

pub struct RotateCard {
    open: Option<Form>,
    cmds: super::commands::Queue,
}

struct Form {
    angle: f64,
    src: Option<RotateSource>,
    tex: Option<(egui::TextureHandle, i64)>,
    wants_source: bool,
}

const QUICK: [i64; 7] = [-90, -45, -15, 15, 45, 90, 180];
const WIDTH: f32 = 420.0;

impl RotateCard {
    pub fn new(cmds: super::commands::Queue) -> RotateCard {
        RotateCard { open: None, cmds }
    }

    pub fn wants_source(&self) -> bool {
        self.open.as_ref().is_some_and(|f| f.wants_source)
    }

    /// The picture to turn, or None when there is no pixel layer or nothing drawn (the card then closes and says so).
    pub fn give_source(&mut self, src: Option<RotateSource>, shell: &mut Shell) {
        let Some(f) = self.open.as_mut() else { return };
        f.wants_source = false;
        match src.filter(has_art) {
            Some(s) => f.src = Some(s),
            None => {
                self.open = None;
                shell.say("There is nothing drawn on this frame to turn. Pick a pixel layer with a drawing first.".to_string());
            }
        }
    }

    pub fn show(&mut self, ctx: &Context, shell: &mut Shell, state: &Rc<EditState>) {
        let asks: Vec<Ask> = std::mem::take(&mut *state.asks.borrow_mut());
        for a in asks {
            match a {
                Ask::Rotate => self.open = Some(Form { angle: 15.0, src: None, tex: None, wants_source: true }),
                other => state.asks.borrow_mut().push(other),
            }
        }
        let Some(mut fm) = self.open.take() else { return };
        if fm.src.is_none() {
            self.open = Some(fm);
            return;
        }
        let (pal, look) = (shell.palette().clone(), shell.look());
        ui::raise(ctx, "rotate-card");
        let mut go = None::<bool>;
        if ui::backdrop(ctx, &pal, "rotate-card") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            go = Some(false);
        }
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        ui::window(ctx, &mut cx, "rotate-card", WIDTH, true, |ui, cx| body(ui, cx, &mut fm, enter, &mut go));
        match go {
            Some(true) => {
                if fm.angle.round() as i64 % 360 != 0 {
                    self.cmds.borrow_mut().push(ToolCmd::PixelOp(PixelOp::Angle(fm.angle.round())));
                }
            }
            Some(false) => {}
            None => self.open = Some(fm),
        }
    }
}

fn body(ui: &mut Ui, cx: &mut Cx, fm: &mut Form, enter: bool, go: &mut Option<bool>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = WIDTH - 44.0;
    let Some(src) = fm.src.as_ref() else { return };
    let a = fm.angle.round() as i64;
    if fm.tex.as_ref().is_none_or(|(_, at)| *at != a) {
        let img = egui::ColorImage::from_rgba_unmultiplied([src.width, src.height], &turned(src, a as f64));
        fm.tex = Some((ui.ctx().load_texture("rotate-card-look", img, egui::TextureOptions::NEAREST), a));
    }
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Turn the drawing", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 8.0);
        if let Some((tex, _)) = &fm.tex {
            let (bw, bh) = (inner, 190.0);
            let k = (bw / src.width as f32).min(bh / src.height as f32).max(0.01);
            let (r, _) = ui.allocate_exact_size(vec2(bw, src.height as f32 * k), egui::Sense::hover());
            let at = egui::Rect::from_center_size(r.center(), vec2(src.width as f32 * k, src.height as f32 * k));
            ui.painter().rect_filled(at, 0.0, pal.raised);
            ui.painter().image(tex.id(), at, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            ui::gap(ui, 8.0);
        }
        let spec = crate::app::controls::SliderSpec::new(-180.0, 180.0).step(1.0);
        if let Some(v) = crate::app::controls::slider(ui, crate::app::controls::Skin::new(&pal, look), "rotate-angle", "Angle", fm.angle.clamp(-180.0, 180.0), &spec, &format!("{a}°"), true).value {
            fm.angle = v;
        }
        ui::gap(ui, 6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for q in QUICK {
                let label = if q > 0 { format!("+{q}°") } else { format!("{q}°") };
                if super::widgets::chip(ui, crate::app::controls::Skin::new(&pal, look), Id::unique(("rotate-quick", q)), &label, a == q, true).clicked() {
                    fm.angle = q as f64;
                }
            }
        });
        ui::gap(ui, 8.0);
        ui::words(ui, "Turned without blur: every pixel keeps one of the drawing's own colours. Small angles on small sprites look best; for 90° turns use Turn right or Turn left, which are exact.", 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 8.0);
    });
    ui::line(ui, &pal, WIDTH);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            if ui::btn(ui, cx, Id::unique("rotate-go"), "Turn it", ui::Kind::Primary, true) || enter {
                *go = Some(true);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("rotate-cancel"), "Cancel", false, false) {
                *go = Some(false);
            }
        });
    });
}

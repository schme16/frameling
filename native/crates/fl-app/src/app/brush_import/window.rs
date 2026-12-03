//! The look at what a brush file holds, before any of it lands in your brushes (`src/brushes/import/Dialog.tsx`): each brush with its
//! picture, a tick to keep it or not, and in plain words what did not come across. Choosing is yours; nothing is added until you say so.

use super::library::MAX_GROUP;
use super::sample::{Kind, render};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use crate::app::shell::theme::font;
use egui::{Color32, Context, Id, Key, Modifiers, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, pos2, vec2};
use fl_import::brushes::{Format, ImportedBrush, plural};

const PAD: f32 = 20.0;
const WIDTH: f32 = 640.0;

/// How one brush fared, in a word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    Whole,
    Changed,
    Lost,
}

pub fn verdict(b: &ImportedBrush) -> Verdict {
    if !b.dropped.is_empty() {
        Verdict::Lost
    } else if !b.changed.is_empty() {
        Verdict::Changed
    } else {
        Verdict::Whole
    }
}

pub fn words(v: Verdict) -> &'static str {
    match v {
        Verdict::Whole => "Came in whole",
        Verdict::Changed => "Came in, slightly changed",
        Verdict::Lost => "Came in, without some settings",
    }
}

/// What the window says to do.
pub enum Out {
    Open,
    Close,
    /// The brushes kept (by place in the file), and the group they go in.
    Add(Vec<usize>, String),
}

struct Pics {
    tip: TextureHandle,
    stroke: TextureHandle,
}

pub struct ImportWin {
    /// The file's name, for the title.
    name: String,
    pub format: Format,
    pub brushes: Vec<ImportedBrush>,
    notes: Vec<String>,
    on: Vec<bool>,
    group: String,
    /// The pictures, made the first time a row is on screen (a set may hold hundreds), and again if the theme's ink changes.
    pics: Vec<Option<Pics>>,
    ink: [u8; 3],
}

impl ImportWin {
    pub fn new(name: &str, format: Format, set_name: &str, brushes: Vec<ImportedBrush>, notes: Vec<String>) -> ImportWin {
        let n = brushes.len();
        ImportWin { name: name.chars().take(40).collect(), format, brushes, notes, on: vec![true; n], group: set_name.chars().take(MAX_GROUP).collect(), pics: (0..n).map(|_| None).collect(), ink: [0; 3] }
    }

    /// Every row that can be seen has its pictures (the first row at least).
    pub fn drawn(&self) -> bool {
        self.pics.first().is_none_or(|p| p.is_some())
    }

    fn whole(&self) -> usize {
        self.brushes.iter().filter(|b| verdict(b) == Verdict::Whole).count()
    }
}

fn text(ui: &mut egui::Ui, cx: &Cx, s: &str, weight: u16, muted: bool, size: f32, width: f32) {
    ui::words(ui, s, weight, size, if muted { cx.pal.muted } else { cx.pal.text }, cx.look, width);
}

fn picture_box(ui: &mut egui::Ui, cx: &Cx, tex: Option<&TextureHandle>, size: egui::Vec2) {
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(r, crate::app::shell::theme::control_radius(), cx.pal.raised);
    if let Some(t) = tex {
        ui.painter().with_clip_rect(r).image(t.id(), egui::Rect::from_center_size(r.center(), t.size_vec2()), egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

/// The window. True answers come back through `Out`.
pub fn show(ctx: &Context, shell: &mut Shell, w: &mut ImportWin) -> Out {
    let mut out = Out::Open;
    let (pal, look) = (shell.palette().clone(), shell.look());
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    ui::raise(ctx, "brush-import");
    if ui::backdrop(ctx, cx.pal, "brush-import") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        return Out::Close;
    }
    let ink = [pal.text.r(), pal.text.g(), pal.text.b()];
    if ink != w.ink {
        w.ink = ink;
        w.pics.iter_mut().for_each(|p| *p = None);
    }
    let inner = WIDTH - 2.0 * PAD;
    let total = w.brushes.len();
    let whole = w.whole();
    let fs = look.metrics().fs;
    ui::window(ctx, &mut cx, "brush-import", WIDTH, false, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 16, bottom: 4 }).show(ui, |ui| {
            ui.set_width(inner);
            let title = if total == 1 { "Add this brush?".to_string() } else { format!("Add brushes from \"{}\"?", w.name) };
            ui::words(ui, &title, 800, 18.0, cx.pal.text, cx.look, inner);
        });
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 8, bottom: 8 }).show(ui, |ui| {
            ui.set_width(inner);
            let mut line = format!("{} from {}.", plural(total, "brush", "brushes"), w.format.app());
            if total > 1 {
                line.push(' ');
                line.push_str(&if whole == total { "Every one came in whole.".to_string() } else { format!("{whole} came in whole; the rest are missing something, shown under each.") });
            }
            text(ui, cx, &line, 400, true, fs, inner);
            for n in &w.notes {
                ui::gap(ui, 6.0);
                text(ui, cx, n, 400, true, fs, inner);
            }
            // The paper pictures in these brushes were kept at the size the setting says, so it is said here, with where to change it.
            if w.format == Format::Procreate {
                ui::gap(ui, 6.0);
                let words = format!("Paper pictures are kept up to {} across. Change that in Preferences, on the Performance page, and bring the file in again.", fl_import::brushes::procreate::file_texture_side());
                text(ui, cx, &words, 400, true, fs, inner);
            }
            if total > 1 {
                ui::gap(ui, 10.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui::io_btn(ui, cx, Id::unique("bi-all"), "Tick all", false, false) {
                        w.on.iter_mut().for_each(|o| *o = true);
                    }
                    if ui::io_btn(ui, cx, Id::unique("bi-none"), "Tick none", false, false) {
                        w.on.iter_mut().for_each(|o| *o = false);
                    }
                    if whole > 0 && whole < total {
                        if ui::io_btn(ui, cx, Id::unique("bi-whole"), "Only the whole ones", false, false) {
                            w.on = w.brushes.iter().map(|b| verdict(b) == Verdict::Whole).collect();
                        }
                    } else {
                        let b = ui::btn(ui, cx, Id::unique("bi-whole-off"), "Only the whole ones", ui::Kind::Plain, false);
                        let _ = b;
                    }
                });
            }
            ui::gap(ui, 10.0);
            egui::ScrollArea::vertical().max_height(400.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(inner - 8.0);
                for i in 0..total {
                    row(ui, cx, ctx, w, i, inner - 8.0);
                    ui::gap(ui, 6.0);
                }
            });
            ui::gap(ui, 10.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui::words(ui, "Put them in the group", 400, fs, cx.pal.text, cx.look, 170.0);
                let mut g = std::mem::take(&mut w.group);
                ui::input(ui, cx, Id::unique("bi-group"), &mut g, inner - 190.0, "My brushes");
                w.group = g.chars().take(MAX_GROUP).collect();
            });
        });
        ui::line(ui, cx.pal, WIDTH);
        egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.set_width(inner);
            let count = w.on.iter().filter(|o| **o).count();
            ui::right_aligned(ui, inner, cx.look.metrics().control_h, |ui| {
                let label = if count == 0 { "Add".to_string() } else { format!("Add {}", plural(count, "brush", "brushes")) };
                if count > 0 {
                    if ui::io_btn(ui, cx, Id::unique("bi-add"), &label, true, true) {
                        out = Out::Add((0..total).filter(|i| w.on[*i]).collect(), w.group.clone());
                    }
                } else {
                    ui::btn(ui, cx, Id::unique("bi-add-off"), &label, ui::Kind::Primary, false);
                }
                ui.add_space(8.0);
                if ui::io_btn(ui, cx, Id::unique("bi-cancel"), "Cancel", false, false) {
                    out = Out::Close;
                }
            });
        });
    });
    out
}

fn row(ui: &mut egui::Ui, cx: &mut Cx, ctx: &Context, w: &mut ImportWin, i: usize, width: f32) {
    let b = &w.brushes[i];
    let v = verdict(b);
    let fs = cx.look.metrics().fs;
    let frame = egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 6, bottom: 6 }).corner_radius(crate::app::shell::theme::control_radius()).stroke(Stroke::new(1.0, cx.pal.line));
    frame.show(ui, |ui| {
        ui.set_width(width - 18.0);
        let top = ui.cursor().min;
        let visible = ui.is_rect_visible(egui::Rect::from_min_size(top, vec2(width, 56.0)));
        if visible && w.pics[i].is_none() {
            let dab = &w.brushes[i].dab;
            let make = |name: String, kind, pw, ph| ctx.load_texture(name, render(dab, kind, pw, ph, w.ink), TextureOptions::NEAREST);
            w.pics[i] = Some(Pics { tip: make(format!("bi-tip-{i}"), Kind::Dab, 44, 44), stroke: make(format!("bi-stroke-{i}"), Kind::Stroke, 150, 34) });
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let mut on = w.on[i];
            if ui::tick(ui, cx, Id::unique(("bi-on", i)), &mut on, "", 400, cx.pal.text, fs) {
                w.on[i] = on;
            }
            let pics = w.pics[i].as_ref();
            picture_box(ui, cx, pics.map(|p| &p.tip), vec2(44.0, 44.0));
            let name_w = width - 18.0 - 24.0 - 44.0 - 150.0 - 40.0;
            ui.vertical(|ui| {
                ui.set_width(name_w);
                ui::words(ui, &b.name, 700, fs, cx.pal.text, cx.look, name_w);
                let tick = if v == Verdict::Whole { "\u{2713}  " } else { "" };
                ui::words(ui, &format!("{tick}{}", words(v)), 400, fs - 1.0, cx.pal.muted, cx.look, name_w);
            });
            picture_box(ui, cx, pics.map(|p| &p.stroke), vec2(150.0, 34.0));
        });
        let notes: Vec<String> = b.dropped.iter().map(|n| format!("Left out: {n}")).chain(b.changed.iter().map(|n| format!("Changed: {n}"))).collect();
        if !notes.is_empty() {
            ui::gap(ui, 6.0);
            ui.horizontal_top(|ui| {
                ui.add_space(32.0);
                ui.vertical(|ui| {
                    let nw = width - 18.0 - 32.0 - 4.0;
                    for n in &notes {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui::words(ui, "\u{2022}", 400, fs - 1.0, cx.pal.muted, cx.look, 10.0);
                            ui::words(ui, n, 400, fs - 1.0, cx.pal.muted, cx.look, nw - 20.0);
                        });
                        ui::gap(ui, 2.0);
                    }
                });
            });
        }
    });
    let _ = (font, StrokeKind::Inside);
}

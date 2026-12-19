//! New pixel font: what it is called and how big each letter's artboard is. Every character on a plain keyboard gets an artboard.

use super::pixel_chooser::{size_row_of, PixelOut, SizeState};
use super::ui;
use crate::app::prefs::widgets::Cx;
use egui::{Context, Id, Key, Modifiers};

/// The sizes the chips offer: from tiny game text to a chunky title.
const SIZES: [(f64, f64); 5] = [(8.0, 8.0), (12.0, 12.0), (16.0, 16.0), (24.0, 24.0), (32.0, 32.0)];

pub struct FontChooser {
    pub name: String,
    pub size: SizeState,
    /// Just opened: the name is what to type first.
    fresh: bool,
}

impl FontChooser {
    pub fn new() -> FontChooser {
        FontChooser { name: String::new(), size: SizeState::of(16.0, 16.0), fresh: true }
    }

    fn start(&self) -> PixelOut {
        let (w, h) = self.size.clamped();
        // A letter needs a few pixels, and a font file has only so much room.
        let (w, h) = (w.clamp(3.0, 256.0), h.clamp(4.0, 256.0));
        let name = self.name.trim();
        let (doc, blobs) = super::new_doc::new_font_doc(if name.is_empty() { "My font" } else { name }, w, h);
        PixelOut::Start { doc, blobs, label: "font".into() }
    }
}

pub fn show(ctx: &Context, cx: &mut Cx, c: &mut FontChooser) -> PixelOut {
    let mut out = PixelOut::Open;
    if ui::backdrop(ctx, cx.pal, "font-chooser") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out = PixelOut::Close;
    }
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let width = (ctx.content_rect().width() - 48.0).min(620.0);
    let w = width - 40.0;
    ui::window(ctx, cx, "font-chooser", width, true, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 16, bottom: 14 }).show(ui, |ui| {
            ui.set_width(w);
            ui::words(ui, "New pixel font", 800, 18.0, pal.text, look, w);
            ui::gap(ui, 6.0);
            ui::words(ui, "You get an artboard for every letter, number and sign on a plain keyboard, 95 of them, each named after its character. Draw in the ones you need and export a font you can type with.", 400, m.fs, pal.muted, look, w);
            ui::gap(ui, 14.0);
            ui::words(ui, "What's it called?", 700, m.fs, pal.text, look, w);
            ui::gap(ui, 4.0);
            let r = ui::input(ui, cx, Id::unique("font-chooser-name"), &mut c.name, w.min(320.0), "My font");
            if std::mem::take(&mut c.fresh) {
                r.request_focus();
            }
            ui::gap(ui, 14.0);
            size_row_of(ui, cx, "How big is each letter?", &SIZES, &mut c.size, w);
            ui::gap(ui, 8.0);
            let i = fl_font::FontInfo::for_height(c.size.clamped().1 as i32);
            let h = c.size.clamped().1 as i32;
            ui::words(ui, &format!("Capitals {} pixels tall, with {} above for accents and {} below for tails. You can move those lines later.", i.cap, i.baseline - i.cap, h - i.baseline), 400, m.fs_small, pal.muted, look, w);
        });
        ui::line(ui, &pal, width);
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.set_width(w);
            ui::right_aligned(ui, w, m.control_h, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui::io_btn(ui, cx, Id::unique("font-chooser-start"), "Start", true, true) || ctx.input(|i| i.key_pressed(Key::Enter)) {
                    out = c.start();
                }
                if ui::io_btn(ui, cx, Id::unique("font-chooser-back"), "Back", false, false) {
                    out = PixelOut::Back;
                }
            });
        });
    });
    out
}

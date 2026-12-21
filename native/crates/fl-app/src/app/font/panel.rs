//! The Font panel: your words set in the font as it is now, every letter with whether it is drawn, the lines, the spacing, pairs, the font's name
//! and its export. It changes nothing but the font's own details; the letters are drawn on the canvas like anything else.

use super::{FontMaker, Now};
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::pointer::PointerExt;
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{themed_scroll, with_alpha};
use egui::{pos2, vec2, Align2, Color32, ColorImage, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui};
use fl_font::glyphs::{boards, problems, Board};
use fl_font::layout::lay_out;
use fl_font::{chars, FontInfo, Glyph, Letter};
use std::rc::Rc;

const PAD: f32 = 12.0;
const CELL: f32 = 34.0;

pub struct FontPanel {
    maker: Rc<FontMaker>,
    /// The words set in the font, as a picture: made again when the font, the words or the width change.
    words: Option<(WordsKey, TextureHandle, usize)>,
    /// Every letter side by side on one picture, with where each is: made again when the letters change.
    sheet: Option<(Rc<Now>, TextureHandle, std::collections::HashMap<char, Rect>)>,
    more: String,
    pair: String,
    /// The letter size being picked, before it is made so (None: the size the letters are).
    size: Option<(i32, i32)>,
    room_above: bool,
}

struct WordsKey {
    now: Rc<Now>,
    text: String,
    wrap: i32,
    ink: Color32,
}

impl FontPanel {
    pub fn new(maker: Rc<FontMaker>) -> FontPanel {
        FontPanel { maker, words: None, sheet: None, more: String::new(), pair: String::new(), size: None, room_above: false }
    }
}

impl Panel for FontPanel {
    fn id(&self) -> &str {
        "font"
    }
    fn title(&self) -> &str {
        "Font"
    }
    fn icon(&self) -> &str {
        "font"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        themed_scroll(ui, &pal, "font-panel-scroll", |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let sk = Skin::new(&pal, cx.look);
                let now = self.maker.now(&cx.store.borrow());
                match now {
                    Some(now) => self.body(ui, cx, sk, &now),
                    None => {
                        controls::tip(ui, sk, "Make a font of your own: draw each letter on its own artboard, see your words set in it as you go, then export a font file you can install and type with, or a bitmap font for a game.");
                        ui.add_space(8.0);
                        if controls::button(ui, sk, "font-start", "New pixel font...", true, true).clicked() {
                            cx.shell.request("font.new");
                        }
                    }
                }
            });
        });
    }
}

/// A whole-number slider.
fn num(ui: &mut Ui, sk: Skin, id: &str, label: &str, v: i32, lo: i32, hi: i32, on: bool) -> Option<i32> {
    let spec = SliderSpec::new(lo.min(v) as f64, hi.max(v) as f64).step(1.0);
    slider(ui, sk, ("font-num", id), label, v as f64, &spec, &v.to_string(), on).value.map(|n| n.round() as i32)
}

/// Paints glyph ink into a picture with the top left of its ink at `(x, y)`.
fn stamp(img: &mut ColorImage, g: &Glyph, ink: (i32, i32, i32, i32), x: i32, y: i32, c: Color32) {
    for dy in 0..ink.3 {
        for dx in 0..ink.2 {
            let (px, py) = (x + dx, y + dy);
            if g.at(ink.0 + dx, ink.1 + dy) && px >= 0 && py >= 0 && (px as usize) < img.size[0] && (py as usize) < img.size[1] {
                img[(px as usize, py as usize)] = c;
            }
        }
    }
}

fn blank(w: i32, h: i32) -> ColorImage {
    ColorImage::filled([w.clamp(1, 4096) as usize, h.clamp(1, 4096) as usize], Color32::TRANSPARENT)
}

impl FontPanel {
    fn body(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin, now: &Rc<Now>) {
        let (all, open, told) = {
            let st = cx.store.borrow();
            (boards(st.doc()), fl_doc::boards::active_id(st.doc()), problems(st.doc(), &now.letters))
        };
        let here = all.iter().find(|b| b.id == open).and_then(|b| b.ch);
        self.try_it(ui, sk, now);
        ui.add_space(12.0);
        self.letters(ui, sk, now, &all, &open);
        ui.add_space(10.0);
        controls::fold(ui, sk, "font-more", "Add characters", "Accents, curly quotes, money signs, or any you type.", |ui| self.add_more(ui, sk));
        ui.add_space(8.0);
        if self.maker.open_size.take() {
            ui.ctx().data_mut(|d| d.insert_temp(Id::unique("font-size").with("open"), true));
        }
        controls::fold(ui, sk, "font-size", "Letter size", "Make every letter's artboard bigger or smaller.", |ui| self.letter_size(ui, cx, sk));
        ui.add_space(8.0);
        controls::fold(ui, sk, "font-lines", "Lines", "Where letters stand, and how tall they are.", |ui| self.lines(ui, cx, sk, &now.info));
        ui.add_space(8.0);
        controls::fold(ui, sk, "font-spacing", "Spacing", "The gap after each letter, the space, and one width for all.", |ui| self.spacing(ui, sk, &now.info, here));
        ui.add_space(8.0);
        controls::fold(ui, sk, "font-pairs", "Pairs (kerning)", "Bring two letters closer, like A and V.", |ui| self.pairs(ui, sk, now));
        ui.add_space(8.0);
        controls::fold(ui, sk, "font-about", "Name and licence", "What the font is called, and what people may do with it.", |ui| self.about(ui, sk, &now.info));
        ui.add_space(12.0);
        for t in &told {
            controls::tip(ui, sk, t);
            ui.add_space(4.0);
        }
        let any = now.letters.drawn() > 0;
        let r = controls::button(ui, sk, "font-export", "Export font...", true, any);
        if !any {
            r.tip("Draw a letter or two first.");
        } else if r.clicked() {
            cx.shell.request("font.export");
        }
    }

    /// Your words in the font, as big as whole pixels allow.
    fn try_it(&mut self, ui: &mut Ui, sk: Skin, now: &Rc<Now>) {
        // Beside the heading, so the letters below never shift as it comes and goes.
        let lost = self.words.as_ref().map_or(0, |w| w.2);
        controls::head(ui, sk, "Try it", (lost > 0 && now.letters.drawn() > 0).then(|| format!("{lost} not drawn yet")).as_deref());
        ui.add_space(2.0);
        let mut words = self.maker.shows.borrow().words.clone();
        let w = ui.available_width();
        if controls::text_box(ui, sk, Id::unique("font-words"), &mut words, w, false, false, true).changed() {
            self.maker.set_shows(|s| s.words = words.chars().take(400).collect());
        }
        ui.add_space(6.0);
        let tall = now.letters.by_char.values().map(|g| g.h).max().unwrap_or(16) as f32;
        // About three lines' worth of big letters before they shrink, never less than a point to a pixel.
        let k = (40.0 / tall).floor().clamp(1.0, 4.0);
        let wrap = ((w - 16.0) / k).floor() as i32;
        let stale = self.words.as_ref().is_none_or(|(key, ..)| !Rc::ptr_eq(&key.now, now) || key.text != words || key.wrap != wrap || key.ink != sk.pal.text);
        if stale {
            let (mut set, mut size, lost) = lay_out(&now.info, &now.letters, &words, Some(wrap));
            // None of those letters are drawn yet: the ones that are stand in, so there is always something of yours to see.
            if set.iter().all(|s| s.ch.is_whitespace()) {
                let have: String = now.letters.by_char.iter().filter(|(_, g)| g.ink_box().is_some()).map(|(c, _)| *c).collect();
                (set, size, _) = lay_out(&now.info, &now.letters, &have, Some(wrap));
            }
            let mut img = blank(size.0, size.1);
            for s in &set {
                if let Some(g) = now.letters.by_char.get(&s.ch) {
                    stamp(&mut img, g, s.place.ink, s.x, s.y, sk.pal.text);
                }
            }
            let tex = match self.words.take() {
                Some((_, mut t, _)) => {
                    t.set(img, TextureOptions::NEAREST);
                    t
                }
                None => ui.ctx().load_texture("font-words", img, TextureOptions::NEAREST),
            };
            self.words = Some((WordsKey { now: now.clone(), text: words, wrap, ink: sk.pal.text }, tex, lost));
        }
        let Some((_, tex, _)) = &self.words else { return };
        let size = tex.size_vec2() * k;
        let any = now.letters.drawn() > 0;
        let (r, _) = ui.allocate_exact_size(vec2(w, if any { size.y + 16.0 } else { 44.0 }), Sense::hover());
        let rad = CornerRadius::same(sk.look.metrics().radius_small.round() as u8);
        ui.painter().rect_filled(r, rad, sk.pal.raised);
        if any {
            let ppp = ui.ctx().pixels_per_point();
            let at = ((r.min + vec2(8.0, 8.0)).to_vec2() * ppp).round() / ppp;
            ui.painter().with_clip_rect(r).image(tex.id(), Rect::from_min_size(at.to_pos2(), size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        } else {
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "Draw a letter and it shows here", font(sk.look, 400, sk.look.metrics().fs), sk.pal.muted);
        }
    }

    /// Every character: its drawing, or a faint letter where there is none yet. A click fills the window with its artboard, ready to draw.
    fn letters(&mut self, ui: &mut Ui, sk: Skin, now: &Rc<Now>, all: &[Board], open: &str) {
        let list: Vec<&Board> = all.iter().filter(|b| b.ch.is_some()).collect();
        let done = list.iter().filter(|b| b.ch.and_then(|c| now.letters.by_char.get(&c)).is_some_and(|g| g.ink_box().is_some())).count();
        let to_draw = list.iter().filter(|b| b.ch.is_some_and(|c| !c.is_whitespace())).count();
        controls::head(ui, sk, "Letters", Some(&format!("{done} of {to_draw} drawn")));
        ui.add_space(4.0);
        if self.sheet.as_ref().is_none_or(|(n, ..)| !Rc::ptr_eq(n, now)) {
            let (gw, gh) = now.letters.by_char.values().fold((1, 1), |(w, h), g| (w.max(g.w as i32), h.max(g.h as i32)));
            let cols = (2048 / gw).clamp(1, 32);
            let rows = (now.letters.by_char.len() as i32 + cols - 1) / cols;
            let mut img = blank(gw * cols, gh * rows);
            let full = vec2(img.size[0] as f32, img.size[1] as f32);
            let mut at = std::collections::HashMap::new();
            for (i, (c, g)) in now.letters.by_char.iter().enumerate() {
                let (x, y) = ((i as i32 % cols) * gw, (i as i32 / cols) * gh);
                stamp(&mut img, g, (0, 0, g.w as i32, g.h as i32), x, y, Color32::WHITE);
                at.insert(*c, Rect::from_min_size(pos2(x as f32 / full.x, y as f32 / full.y), vec2(g.w as f32, g.h as f32) / full));
            }
            let tex = match self.sheet.take() {
                Some((_, mut t, _)) => {
                    t.set(img, TextureOptions::NEAREST);
                    t
                }
                None => ui.ctx().load_texture("font-letters", img, TextureOptions::NEAREST),
            };
            self.sheet = Some((now.clone(), tex, at));
        }
        let Some((_, tex, at)) = &self.sheet else { return };
        let w = ui.available_width();
        let cols = (w / CELL).floor().max(1.0) as usize;
        let cell = w / cols as f32;
        let (area, _) = ui.allocate_exact_size(vec2(w, list.len().div_ceil(cols) as f32 * cell), Sense::hover());
        let rad = CornerRadius::same(sk.look.metrics().radius_small.round() as u8);
        for (i, b) in list.iter().enumerate() {
            let r = Rect::from_min_size(area.min + vec2((i % cols) as f32 * cell, (i / cols) as f32 * cell), vec2(cell, cell)).shrink(1.5);
            let Some(c) = b.ch.filter(|_| ui.is_rect_visible(r)) else { continue };
            let resp = ui.interact(r, Id::unique(("font-letter", &b.id)), Sense::click()).hand();
            let here = b.id == open;
            let p = ui.painter();
            p.rect_filled(r, rad, if here || resp.hovered() { sk.pal.hover_bg } else { sk.pal.raised });
            match now.letters.by_char.get(&c).filter(|g| g.ink_box().is_some()) {
                Some(g) => {
                    let side = r.width() - 6.0;
                    let fit = side / g.w.max(g.h) as f32;
                    let k = if fit >= 1.0 { fit.floor() } else { fit };
                    let box_ = Rect::from_center_size(r.center(), vec2(g.w as f32, g.h as f32) * k);
                    p.image(tex.id(), box_, at[&c], sk.pal.text);
                }
                None => {
                    let word = if c.is_whitespace() { "space".to_string() } else { b.name.clone() };
                    let size = if word.chars().count() > 1 { 9.0 } else { 15.0 };
                    p.text(r.center(), Align2::CENTER_CENTER, word, font(sk.look, 400, size), with_alpha(sk.pal.muted, 0.7));
                }
            }
            if here {
                p.rect_stroke(r, rad, Stroke::new(2.0, sk.pal.accent), StrokeKind::Inside);
            }
            let resp = resp.tip(format!("{} (U+{:04X}). Click to draw it.", b.name, c as u32));
            let resp = crate::app::timeline::a11y::button(resp, format!("{}, letter", b.name));
            if resp.clicked() {
                self.maker.boards.zoom_to(Some(&b.id));
            }
        }
        ui.add_space(6.0);
        if controls::button(ui, sk, "font-see-all", "See every letter", true, true).clicked() {
            self.maker.boards.ask(crate::app::boards::Ask::FitAll);
        }
    }

    fn add_more(&mut self, ui: &mut Ui, sk: Skin) {
        for (id, name, list) in chars::MORE {
            if controls::button(ui, sk, ("font-add", id), &format!("{name} ({})", list.chars().count()), true, true).on_hover_text(list).clicked() {
                self.maker.add(list);
            }
            ui.add_space(4.0);
        }
        ui.add_space(4.0);
        controls::head(ui, sk, "Or type the ones you want", None);
        ui.add_space(2.0);
        let w = ui.available_width();
        let r = controls::text_box(ui, sk, Id::unique("font-add-own"), &mut self.more, w, false, false, true);
        ui.add_space(4.0);
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let any = self.more.chars().any(|c| !c.is_whitespace());
        if (controls::button(ui, sk, "font-add-typed", "Add these", true, any).clicked() || enter) && any {
            self.maker.add(&std::mem::take(&mut self.more));
        }
    }

    fn letter_size(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin) {
        let (w0, h0) = fl_font::glyphs::board_pixels(cx.store.borrow().doc());
        let (w0, h0) = (w0 as i32, h0 as i32);
        let (mut w, mut h) = self.size.unwrap_or((w0, h0));
        controls::tip(ui, sk, &format!("Every letter is {w0} x {h0} pixels. What you've drawn stays as it is: nothing is stretched."));
        ui.add_space(6.0);
        if let Some(n) = num(ui, sk, "size-w", "Width", w, 1, 128, true) {
            w = n;
        }
        if let Some(n) = num(ui, sk, "size-h", "Height", h, 1, 128, true) {
            h = n;
        }
        self.size = Some((w, h)).filter(|s| *s != (w0, h0));
        ui.add_space(4.0);
        let up = if h >= h0 { "New rows go above the letters (room for accents)" } else { "Take rows from the top" };
        if controls::toggle(ui, sk, "font-size-above", up, self.room_above, h != h0) {
            self.room_above = !self.room_above;
        }
        ui.add_space(6.0);
        let label = format!("Make every letter {w} x {h}");
        if controls::button(ui, sk, "font-size-go", &label, true, self.size.is_some()).clicked() {
            let room = if self.room_above { fl_font::start::Room::Above } else { fl_font::start::Room::Below };
            self.maker.resize(w as u32, h as u32, room);
            (self.size, self.room_above) = (None, false);
        }
    }

    fn lines(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin, info: &FontInfo) {
        let tall = fl_font::glyphs::board_pixels(cx.store.borrow().doc()).1 as i32;
        if let Some(n) = num(ui, sk, "baseline", "Baseline, from the top", info.baseline, 1, tall, true) {
            self.maker.edit("Move the baseline", "baseline", |i| i.baseline = n);
        }
        if let Some(n) = num(ui, sk, "cap", "Capitals", info.cap, 1, info.baseline, true) {
            self.maker.edit("Change the capitals' height", "cap", |i| i.cap = n);
        }
        if let Some(n) = num(ui, sk, "x", "Small letters", info.x, 1, info.baseline, true) {
            self.maker.edit("Change the small letters' height", "x", |i| i.x = n);
        }
        if let Some(n) = num(ui, sk, "line-gap", "Gap between lines of text", info.line_gap, 0, tall, true) {
            self.maker.edit("Change the line gap", "line-gap", |i| i.line_gap = n);
        }
        ui.add_space(6.0);
        let (lines, ghosts) = (self.maker.shows.borrow().lines, self.maker.shows.borrow().ghosts);
        if controls::toggle(ui, sk, "font-show-lines", "Show the lines on the canvas", lines, true) {
            self.maker.set_shows(|s| s.lines = !lines);
        }
        if controls::toggle(ui, sk, "font-show-ghosts", "Faint letters on empty artboards", ghosts, true) {
            self.maker.set_shows(|s| s.ghosts = !ghosts);
        }
    }

    fn spacing(&mut self, ui: &mut Ui, sk: Skin, info: &FontInfo, here: Option<char>) {
        if let Some(n) = num(ui, sk, "spacing", "After every letter", info.spacing, 0, 16, true) {
            self.maker.edit("Change the letter spacing", "spacing", |i| i.spacing = n);
        }
        if controls::toggle(ui, sk, "font-mono", "Same width for every letter (monospace)", info.mono, true) {
            self.maker.edit("Change the letter widths", "mono", |i| i.mono = !i.mono);
        }
        if info.mono {
            controls::tip(ui, sk, "Each letter takes the width of your widest one and stands where you drew it, so line them up on their artboards. Letters of their own width bring back the space, single letters and pairs.");
            return;
        }
        if let Some(n) = num(ui, sk, "space", "Width of a space", info.space, 1, 32, true) {
            self.maker.edit("Change the width of a space", "space", |i| i.space = n);
        }
        let Some(c) = here.filter(|c| !c.is_whitespace()) else { return };
        let own = info.letters.get(&c).copied().unwrap_or_default();
        ui.add_space(4.0);
        controls::head(ui, sk, &format!("Just {c}"), None);
        if let Some(n) = num(ui, sk, "before", "Extra before it", own.before, -8, 8, true) {
            self.maker.edit(&format!("Change the space before {c}"), &format!("before-{c}"), |i| i.set_letter(c, Letter { before: n, ..own }));
        }
        if let Some(n) = num(ui, sk, "after", "Extra after it", own.after, -8, 8, true) {
            self.maker.edit(&format!("Change the space after {c}"), &format!("after-{c}"), |i| i.set_letter(c, Letter { after: n, ..own }));
        }
    }

    fn pairs(&mut self, ui: &mut Ui, sk: Skin, now: &Rc<Now>) {
        if now.info.mono {
            controls::tip(ui, sk, "Pairs don't apply while every letter has the same width.");
            return;
        }
        controls::head(ui, sk, "Two letters", None);
        ui.add_space(2.0);
        let w = ui.available_width();
        controls::text_box(ui, sk, Id::unique("font-pair"), &mut self.pair, w, false, false, true);
        ui.add_space(4.0);
        let two: Vec<char> = self.pair.chars().collect();
        match two[..] {
            [a, b] => {
                if let Some(n) = num(ui, sk, "pair", "Move them by", now.info.pair(a, b), -8, 8, true) {
                    self.maker.edit(&format!("Move {a} and {b}"), &format!("pair-{a}{b}"), |i| i.set_pair(a, b, n));
                }
            }
            _ => controls::tip(ui, sk, "Type the two, such as AV, then slide. Less than nought brings them closer."),
        }
        for p in &now.info.pairs {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            let resp = ui.interact(r, Id::unique(("font-pair-row", p.first, p.second)), Sense::click()).hand();
            let f = font(sk.look, 600, sk.look.metrics().fs);
            let pa = ui.painter();
            if resp.hovered() {
                pa.rect_filled(r, 4.0, sk.pal.hover_bg);
            }
            pa.text(r.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, format!("{}{}", p.first, p.second), f.clone(), sk.pal.text);
            pa.text(r.right_center() - vec2(34.0, 0.0), Align2::RIGHT_CENTER, format!("{:+}", p.by), f.clone(), sk.pal.muted);
            let x = Rect::from_center_size(r.right_center() - vec2(14.0, 0.0), vec2(24.0, 24.0));
            let gone = ui.interact(x, Id::unique(("font-pair-x", p.first, p.second)), Sense::click()).tip("Forget this pair");
            pa.text(x.center(), Align2::CENTER_CENTER, "x", f, if gone.hovered() { sk.pal.danger } else { sk.pal.muted });
            if gone.clicked() {
                self.maker.edit("Forget a pair", "pair-gone", |i| i.set_pair(p.first, p.second, 0));
            } else if resp.clicked() {
                self.pair = [p.first, p.second].iter().collect();
            }
        }
    }

    fn about(&mut self, ui: &mut Ui, sk: Skin, info: &FontInfo) {
        let word = |ui: &mut Ui, key: &str, label: &str, was: &str| -> Option<String> {
            controls::head(ui, sk, label, None);
            ui.add_space(2.0);
            let (mut t, w) = (was.to_string(), ui.available_width());
            let r = controls::text_box(ui, sk, Id::unique(("font-about", key)), &mut t, w, false, false, true);
            ui.add_space(6.0);
            r.changed().then(|| t.chars().take(200).collect())
        };
        if let Some(t) = word(ui, "family", "Name", &info.family) {
            self.maker.edit("Rename the font", "family", |i| i.family = t);
        }
        if let Some(t) = word(ui, "designer", "Made by", &info.designer) {
            self.maker.edit("Change who made the font", "designer", |i| i.designer = t);
        }
        if controls::toggle(ui, sk, "font-bold", "This is the bold one", info.bold, true) {
            self.maker.edit("Change the font's style", "bold", |i| i.bold = !i.bold);
        }
        if controls::toggle(ui, sk, "font-italic", "This is the italic one", info.italic, true) {
            self.maker.edit("Change the font's style", "italic", |i| i.italic = !i.italic);
        }
        ui.add_space(4.0);
        let ofl = info.licence == "ofl";
        if controls::toggle(ui, sk, "font-ofl", "Free for everyone to use (SIL Open Font Licence)", ofl, true) {
            self.maker.edit("Change the font's licence", "licence", |i| i.licence = if ofl { String::new() } else { "ofl".into() });
        }
        if !ofl {
            if let Some(t) = word(ui, "licence", "Or your own licence words", &info.licence) {
                self.maker.edit("Change the font's licence", "licence", |i| i.licence = t);
            }
        }
    }
}

//! What a page draws into: rows one after another, each remembering its words so the search can light one by what it says
//! (`prefsLight.ts`), and the row that is lit or wanted gets scrolled to.

use std::time::Instant;

use egui::{Id, Pos2, Rect, Ui};

use super::widgets::{self, Change, Control, Cx, RowText};

/// How long a lit row stays lit (`lightRow`'s hold).
pub const HOLD_SECS: f32 = 2.4;

pub struct PageCx<'a, 'b> {
    pub ui: &'a mut Ui,
    pub cx: &'a mut Cx<'b>,
    /// The words on the page as they are drawn, in order. The search looks the words it was given up in this.
    pub said: Vec<String>,
    /// The Explanations preference: words under the name, or behind the `?`.
    pub show_words: bool,
    /// Which of the words is lit, and since when.
    pub lit: Option<(usize, Instant)>,
    /// The lit row should scroll into view (once).
    pub scroll: bool,
    /// A `?` was pointed at.
    pub explain: Option<(Pos2, String, String)>,
    /// The id of a command to scroll to and mark (Keyboard).
    pub salt: Id,
}

impl<'a, 'b> PageCx<'a, 'b> {
    pub fn new(ui: &'a mut Ui, cx: &'a mut Cx<'b>, show_words: bool, lit: Option<(usize, Instant)>, scroll: bool, salt: Id) -> Self {
        PageCx { ui, cx, said: Vec::new(), show_words, lit, scroll, explain: None, salt }
    }

    /// How lit the next row is (1 just after, fading to nothing), if it is the one.
    fn lit_now(&mut self, idx: usize) -> f32 {
        match self.lit {
            Some((i, at)) if i == idx => {
                let t = at.elapsed().as_secs_f32();
                if t >= HOLD_SECS {
                    0.0
                } else {
                    self.ui.ctx().request_repaint();
                    // In quickly, then held, then gone.
                    (1.0 - ((t - (HOLD_SECS - 0.5)).max(0.0) / 0.5)).clamp(0.0, 1.0)
                }
            }
            _ => 0.0,
        }
    }

    fn note(&mut self, r: Rect, idx: usize) {
        if self.scroll && self.lit.is_some_and(|(i, _)| i == idx) {
            self.ui.scroll_to_rect(r.expand2(egui::vec2(0.0, 40.0)), Some(egui::Align::Center));
            self.scroll = false;
        }
    }

    /// Something on the page that is not a row (a search box, a button) but can still be found by its words and lit.
    pub fn mark(&mut self, label: &str, rect: Rect) {
        let idx = self.said.len();
        self.said.push(label.to_string());
        let lit = self.lit_now(idx);
        if lit > 0.0 {
            let m = self.cx.look.metrics();
            let a = lit.clamp(0.0, 1.0);
            let r = rect.expand(2.0);
            self.ui.painter().rect_filled(r, widgets::cr(m.radius_small), widgets::with_alpha_pub(self.cx.pal.focus, 0.26 * a));
            self.ui.painter().rect_stroke(r, widgets::cr(m.radius_small), egui::Stroke::new(2.0, widgets::with_alpha_pub(self.cx.pal.focus, 0.6 * a)), egui::StrokeKind::Outside);
        }
        self.note(rect, idx);
    }

    /// A plain button on the left of the page, under the words above it. True when pressed.
    pub fn button(&mut self, key: &str, label: &str, said: Option<&str>) -> bool {
        let m = self.cx.look.metrics();
        let b = widgets::Btn::new(label);
        let w = self.ui.painter().layout_no_wrap(label.to_string(), crate::app::shell::theme::font(self.cx.look, 600, m.fs), egui::Color32::WHITE).size().x + 30.0;
        let (r, _) = self.ui.allocate_exact_size(egui::vec2(self.ui.available_width(), m.control_h + 12.0), egui::Sense::hover());
        let br = Rect::from_min_size(r.min + egui::vec2(0.0, 2.0), egui::vec2(w, m.control_h));
        if let Some(s) = said {
            self.mark(s, br);
        }
        widgets::button(self.ui, self.cx, self.salt.with(key), br, &b, true)
    }

    /// A page title.
    pub fn title(&mut self, text: &str) {
        let idx = self.said.len();
        self.said.push(text.to_string());
        let r = widgets::title(self.ui, self.cx, text);
        self.note(r, idx);
    }

    /// A page title (or, with `group`, a smaller heading inside a page) with its on/off switch hard right, as today's `PrefTitle` has it.
    /// `said` is the words the search finds it by. `enabled` false greys the switch. Gives the new setting when it was flipped.
    pub fn title_switch(&mut self, key: &str, text: &str, said: &str, group: bool, on: bool, enabled: bool) -> Option<bool> {
        let idx = self.said.len();
        self.said.push(said.to_string());
        let lit = self.lit_now(idx);
        let id = self.salt.with(key);
        let (r, out) = widgets::title_switch(self.ui, self.cx, id, text, group, on, enabled);
        if lit > 0.0 {
            let m = self.cx.look.metrics();
            let a = lit.clamp(0.0, 1.0);
            self.ui.painter().rect_filled(r, widgets::cr(m.radius_small), widgets::with_alpha_pub(self.cx.pal.focus, 0.26 * a));
        }
        self.note(r, idx);
        crate::app::quests::targets::note(self.ui.ctx(), &format!("prefs:{key}"), r);
        out
    }

    /// What a title's switch means now, under its words.
    pub fn status(&mut self, text: &str) {
        widgets::status(self.ui, self.cx, text);
    }

    /// A small heading over a group.
    pub fn group(&mut self, text: &str) {
        let idx = self.said.len();
        self.said.push(text.to_string());
        let r = widgets::group_title(self.ui, self.cx, text);
        self.note(r, idx);
    }

    /// Runs `add` with the room between plain egui widgets that every other control has: the page itself lays its own rows out with none.
    pub fn spaced<R>(&mut self, add: impl FnOnce(&mut Self) -> R) -> R {
        let space = self.cx.look.metrics().space;
        let was = self.ui.spacing().item_spacing.y;
        self.ui.spacing_mut().item_spacing.y = space;
        let out = add(self);
        self.ui.spacing_mut().item_spacing.y = was;
        out
    }

    pub fn intro(&mut self, text: &str) {
        widgets::intro(self.ui, self.cx, text);
    }

    /// A row of its own shape (the Themes page's mode bar).
    pub fn row_shaped(&mut self, key: &str, label: &str, hint: Option<&str>, ctl: Option<Control>, shape: widgets::RowShape) -> Option<Change> {
        let idx = self.said.len();
        self.said.push(label.to_string());
        let lit = self.lit_now(idx);
        let id = self.salt.with(key);
        // Always with its words under it: this row is part of the page's own layout, not one of the explained settings.
        let out = widgets::row(self.ui, self.cx, id, &RowText { label, hint, note: None, shape }, true, ctl.as_ref(), true, lit);
        self.note(out.rect, idx);
        crate::app::quests::targets::note(self.ui.ctx(), &format!("prefs:{key}"), out.rect);
        if out.explain.is_some() {
            self.explain = out.explain;
        }
        out.change
    }

    /// A row. `key` keeps its controls apart from the others'. A row that is `later` is greyed with its note.
    pub fn row(&mut self, key: &str, label: &str, hint: Option<&str>, ctl: Option<Control>, later: Option<&str>) -> Option<Change> {
        let idx = self.said.len();
        self.said.push(label.to_string());
        let lit = self.lit_now(idx);
        let id = self.salt.with(key);
        let out = widgets::row(self.ui, self.cx, id, &RowText { label, hint, note: later, shape: Default::default() }, self.show_words, ctl.as_ref(), later.is_none(), lit);
        self.note(out.rect, idx);
        if out.explain.is_some() {
            self.explain = out.explain;
        }
        out.change
    }
}

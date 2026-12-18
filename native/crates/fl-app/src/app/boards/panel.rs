//! The Artboards panel (`src/artboards/ArtboardsPanel.tsx`, `fields.tsx`, `VariationPanel.tsx`): every artboard in the document, in
//! order. Click one to open it, double-click to fill the window with it, drag to reorder. Below the list: the open artboard's name,
//! export name, size, speed and background, and what a variation can do. Every change is one undo step with today's label.

use std::collections::HashMap;
use std::rc::Rc;

use egui::{pos2, vec2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui};
use fl_doc::boards::rates::{mixed_rates, rate_of};
use fl_doc::boards::variation_ops::{family_of, source_of};
use fl_doc::boards::{active_id, artboard_doc, artboards_of, export_name_of, find_artboard, has_artboards, size_of};
use fl_doc::jv::{f, has, list, s, s_or_empty};
use serde_json::Value;

use super::{Ask, Boards};
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::pointer::PointerExt;
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{layout, layout_fit, themed_scroll, with_alpha};

const ROW_H: f32 = 42.0;
const THUMB: f32 = 30.0;
/// Searching earns its place once the list is longer than a few rows.
pub const SEARCH_FROM: usize = 6;

/// `matchArtboards`: the artboards whose name has every word of the search in it, in any case.
pub fn match_artboards<'a>(list: &'a [Value], query: &str) -> Vec<&'a Value> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
    list.iter().filter(|a| {
        let n = s_or_empty(a, "name").to_lowercase();
        words.iter().all(|w| n.contains(w.as_str()))
    }).collect()
}

struct Thumb {
    tex: TextureHandle,
    made_at: u64,
}

/// What the row actions come to.
enum Act {
    Go(String),
    Zoom(String),
    Rename(String, String),
    Duplicate(String),
    Send(String),
    Delete(String),
    Move(String, usize),
    New,
    Variation,
    Reset(String),
    Detach(String),
    GoOriginal(String),
    FitAll,
    LineUp,
    PlayAll,
    Export,
    ExportThis(String),
    Name(String, String),
    ExportName(String, String),
    Size(String, f64, f64),
    Speed(String, f64),
    Background(String, Option<String>),
}

pub struct ArtboardsPanel {
    boards: Rc<Boards>,
    renaming: Option<(String, String)>,
    query: String,
    asked: bool,
    thumbs: HashMap<String, Thumb>,
    made_for: (u32, u32),
    drag: Option<String>,
    menu: Option<(String, egui::Pos2)>,
    /// What is typed in the fields below the list, by field, with the board it is for.
    typed: HashMap<&'static str, (String, String)>,
    /// Told apart from the panel's own fields when the Artboard tool's options hold a second set at the same time.
    tag: &'static str,
}

impl ArtboardsPanel {
    /// The copy the Artboard tool's options use: the same fields, with ids of their own.
    pub fn for_tool_options(boards: Rc<Boards>) -> ArtboardsPanel {
        ArtboardsPanel { tag: "tool", ..ArtboardsPanel::new(boards) }
    }

    pub fn new(boards: Rc<Boards>) -> ArtboardsPanel {
        ArtboardsPanel { boards, renaming: None, query: String::new(), asked: false, thumbs: HashMap::new(), made_for: (0, 0), drag: None, menu: None, typed: HashMap::new(), tag: "" }
    }
}

/// A board drawn small, for its row.
fn render_thumb(doc: &Value, blobs: &fl_format::load::Blobs, id: &str, side: f32, ppp: f32) -> Option<egui::ColorImage> {
    let ad = artboard_doc(doc, id);
    let (dw, dh) = (f(&ad, "width").max(1.0), f(&ad, "height").max(1.0));
    let k = ((side - 4.0) as f64 / dw).min((side - 4.0) as f64 / dh);
    let (w, h) = (((dw * k) as f32 * ppp).round().max(1.0) as u32, ((dh * k) as f32 * ppp).round().max(1.0) as u32);
    let view = fl_render::View::export(dw, dh, w as f64 / dw);
    let view = fl_render::View { width: w, height: h, ..view };
    let camera = find_artboard(doc, id).is_some_and(|a| has(&a, "variationOf"));
    let scene = fl_render::build_scene_blobs(&ad, blobs, 0.0, &fl_render::RenderOptions { camera, ..Default::default() }, &view);
    let img = fl_render::render_cpu(&scene, fl_render::CpuOptions::default()).ok()?;
    Some(egui::ColorImage::from_rgba_premultiplied([img.width as usize, img.height as usize], &img.rgba))
}

/// "400 x 300" for a board (in art pixels for pixel art).
fn size_words(doc: &Value, a: &Value) -> String {
    let (w, h) = size_of(doc, a);
    let ad = artboard_doc(doc, s_or_empty(a, "id"));
    let px = list(&ad, "layers").iter().filter(|l| s(l, "kind") == Some("pixel")).map(|l| f(l, "pixelSize")).fold(0.0f64, |m, p| if m > 0.0 { m.min(p) } else { p });
    if px > 1.0 { format!("{} x {}", (w / px).round(), (h / px).round()) } else { format!("{} x {}", w.round(), h.round()) }
}

impl Panel for ArtboardsPanel {
    fn id(&self) -> &str {
        "artboards"
    }
    fn title(&self) -> &str {
        "Artboards"
    }
    fn icon(&self) -> &str {
        "artboard"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let sk = Skin::new(&pal, cx.look);
        let small = cx.look.metrics().fs_small;
        let doc = cx.store.borrow().doc().clone();
        let full = ui.max_rect();
        ui.allocate_rect(full, Sense::hover());
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(full.shrink2(vec2(8.0, 6.0))).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut inner;
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if cx.store.borrow().nested_tag().is_some() {
            controls::tip(ui, sk, "You're painting a tile right now. Press Done above the canvas to get back to your artboards.");
            return;
        }
        if !list(&doc, "editing").is_empty() {
            controls::tip(ui, sk, "You're inside a symbol. Go back out to switch artboards.");
            return;
        }
        let all = artboards_of(&doc).to_vec();
        let open = active_id(&doc);
        let many = has_artboards(&doc);
        let mixed = many && mixed_rates(&doc);
        let can_vary = !has(&doc, "sharedLayers");
        let want_find = self.boards.find.get();
        if want_find {
            self.asked = true;
        }
        let show_search = all.len() > SEARCH_FROM || self.asked;
        let mut acts: Vec<Act> = Vec::new();

        // The boards at the left and the open one's settings at the right in a wide dock; the settings under the list in a narrow one.
        let mut two = crate::app::dock::flow::Two::new(ui, 460.0, 320.0, 300.0, 420.0);
        let split = two.is_split();
        {
            let ui = two.left(ui);
            // The buttons: a new blank board or variation, and the actions on the open one.
            ui.horizontal_wrapped(|ui| {
                for (word, icon, tip, off, act) in [("Blank", "artboard", "A new empty artboard beside the others, the same size as this one", false, Act::New), ("Variation", "link", if can_vary { "A linked copy that follows this artboard: edit the original and it follows along" } else { "Variations need layers of their own, so they are off while the frames share one set of layers" }, !can_vary, Act::Variation)] {
                    if text_button(ui, cx, sk, word, icon, tip, off) {
                        acts.push(act);
                    }
                }
                if icon_button(ui, cx, sk, "duplicate", "Make a copy beside it, with its own copy of every drawing", false) {
                    acts.push(Act::Duplicate(open.clone()));
                }
                if icon_button(ui, cx, sk, "trash", if many { "Delete this artboard" } else { "You need at least one artboard" }, !many) {
                    acts.push(Act::Delete(open.clone()));
                }
            });
            if many {
                ui.horizontal_wrapped(|ui| {
                    let g = layout(ui.painter(), "All artboards", font(cx.look, 700, small), pal.muted);
                    ui.label(egui::RichText::new("All artboards").font(font(cx.look, 700, small)).color(pal.muted));
                    let _ = g;
                    for (word, icon, tip, act) in [("Fit all", "zoom", "Show every artboard at once", Act::FitAll), ("Line up", "grid", "Line them up in a row, in list order", Act::LineUp), ("Play all in order", "play", "Play every artboard one after another, like shots in a film", Act::PlayAll), ("Export artboards", "export", "Export each artboard as its own file, or every one in order as one film", Act::Export)] {
                        if text_button(ui, cx, sk, word, icon, tip, false) {
                            acts.push(act);
                        }
                    }
                });
            } else {
                controls::tip(ui, sk, "Add an artboard, or drag on the empty space with the Artboard tool (Shift+W).");
            }
            if show_search {
                let mut q = self.query.clone();
                let id = Id::unique("ab-find");
                let resp = controls::text_box(ui, sk, id, &mut q, ui.available_width(), false, false, true);
                if want_find {
                    resp.request_focus();
                }
                if resp.changed() {
                    self.query = q;
                }
                if self.query.is_empty() && !resp.has_focus() {
                    let p = ui.painter();
                    let g = layout(p, &format!("Find an artboard ({})", all.len()), font(cx.look, 400, cx.look.metrics().fs), pal.faint);
                    p.galley(pos2(resp.rect.left() + 9.0, resp.rect.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                }
                if resp.has_focus() {
                    let (esc, enter) = ui.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Enter)));
                    if esc {
                        self.query.clear();
                    } else if enter {
                        if let Some(a) = match_artboards(&all, &self.query).first() {
                            if s_or_empty(a, "id") != open {
                                acts.push(Act::Go(s_or_empty(a, "id").to_string()));
                            }
                        }
                    }
                }
            }
            let shown: Vec<&Value> = if show_search { match_artboards(&all, &self.query) } else { all.iter().collect() };
            if show_search && !self.query.trim().is_empty() && shown.is_empty() {
                controls::tip(ui, sk, "No artboard has that in its name.");
            }

            // The rows.
            let ppp = ui.ctx().pixels_per_point();
            let want = ((THUMB * 100.0) as u32, (ppp * 100.0) as u32);
            if want != self.made_for {
                self.made_for = want;
                self.thumbs.clear();
            }
            let (version, blobs) = {
                let st = cx.store.borrow();
                (st.doc_version, st.blobs.clone())
            };
            let reserve = if split { 0.0 } else { 250.0 };
        let rows_h = (shown.len() as f32 * ROW_H).min((ui.available_height() - reserve).max(ROW_H * 2.0));
            let list_rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), rows_h));
            let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list_rect).layout(egui::Layout::top_down(egui::Align::Min)));
            list_ui.set_clip_rect(list_rect.intersect(ui.clip_rect()));
            let mut made = 0;
            themed_scroll(&mut list_ui, &pal, "ab-rows", |ui| {
                let w = ui.available_width();
                let (area, _) = ui.allocate_exact_size(vec2(w, shown.len() as f32 * ROW_H), Sense::hover());
                let pointer = ui.input(|i| i.pointer.hover_pos());
                let released = ui.input(|i| i.pointer.any_released());
                let mut drop_at: Option<usize> = None;
                // An artboard dragged onto another drawing's tab goes into that drawing.
                let over_tab = if self.drag.is_some() { crate::app::files::ctl::send_impl::over_tab(ui.ctx(), pointer) } else { None };
                if let (Some(tab), Some(dragged), true) = (over_tab, self.drag.clone(), released) {
                    crate::app::files::ctl::send_impl::drop_on_tab(ui.ctx(), tab, crate::app::files::ctl::send_impl::Pick::Board(dragged));
                }
                if let (Some(dragged), Some(pt), None) = (self.drag.clone(), pointer, over_tab) {
                    if pt.y >= area.top() - ROW_H && pt.y <= area.bottom() + ROW_H {
                        let i = (((pt.y - area.top()) / ROW_H).round() as i64).clamp(0, shown.len() as i64) as usize;
                        drop_at = Some(i);
                        if released {
                            let from = all.iter().position(|a| s_or_empty(a, "id") == dragged).unwrap_or(0);
                            let to_row = shown.get(i).or(shown.last()).and_then(|a| all.iter().position(|x| s_or_empty(x, "id") == s_or_empty(a, "id"))).unwrap_or(0);
                            let to = if i >= shown.len() { all.len() - 1 } else if to_row > from { to_row - 1 } else { to_row };
                            if to != from {
                                acts.push(Act::Move(dragged, to));
                            }
                        }
                    }
                }
                if released {
                    self.drag = None;
                }
                let mut drop_rows: Vec<super::layer_drop::DropRow> = Vec::new();
                let layer_over = super::layer_drop::over(ui.ctx());
                for (i, a) in shown.iter().enumerate() {
                    let r = Rect::from_min_size(area.min + vec2(0.0, i as f32 * ROW_H), vec2(w, ROW_H));
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let id = s_or_empty(a, "id").to_string();
                    let name = s_or_empty(a, "name").to_string();
                    let is_open = id == open;
                    let var = has(a, "variationOf");
                    let src = var.then(|| source_of(&doc, a)).flatten();
                    let pad = if var { 18.0 } else { 0.0 };
                    let resp = ui.interact(r, Id::unique(("ab-row", &id)), Sense::click_and_drag()).hand();
                    let p = ui.painter().clone();
                    // The same row as the Layers list: a full-width band, a line under it, and a bar down the edge of the open one.
                    p.rect_filled(r, 0.0, if is_open || resp.hovered() { pal.hover_bg } else { pal.panel });
                    p.line_segment([pos2(r.left(), r.bottom() - 0.5), pos2(r.right(), r.bottom() - 0.5)], Stroke::new(1.0, pal.line_soft));
                    if is_open {
                        p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, pal.chosen_bg);
                    }
                    // A layer dragged from the Layers list: this row takes it (a ring), or can't (nothing lights up).
                    drop_rows.push(super::layer_drop::DropRow { rect: r.intersect(ui.clip_rect()), board: id.clone(), takes: !is_open && !var });
                    if layer_over.as_ref().is_some_and(|(b, _)| *b == id) && !is_open && !var {
                        p.rect_stroke(r.shrink(1.5), CornerRadius::same(4), Stroke::new(2.0, pal.accent), egui::StrokeKind::Inside);
                    }
                    let fg = pal.text;
                    // The picture: made when it first shows, and again when the board changed (the old one stays up meanwhile).
                    let pic = Rect::from_min_size(pos2(r.left() + 10.0 + pad, r.center().y - THUMB / 2.0), vec2(THUMB, THUMB));
                    let stale = self.thumbs.get(&id).is_none_or(|t| t.made_at != version);
                    if stale && made < 2 {
                        if let Some(img) = render_thumb(&doc, &blobs, &id, THUMB, ppp) {
                            match self.thumbs.get_mut(&id) {
                                Some(t) => {
                                    t.tex.set(img, TextureOptions::LINEAR);
                                    t.made_at = version;
                                }
                                None => {
                                    let tex = ui.ctx().load_texture(format!("board-{id}"), img, TextureOptions::LINEAR);
                                    self.thumbs.insert(id.clone(), Thumb { tex, made_at: version });
                                }
                            }
                        }
                        made += 1;
                        ui.ctx().request_repaint();
                    } else if stale {
                        ui.ctx().request_repaint();
                    }
                    p.rect_filled(pic, CornerRadius::same(3), with_alpha(pal.panel_2, 0.8));
                    if let Some(t) = self.thumbs.get(&id) {
                        let sz = t.tex.size_vec2() / ppp;
                        p.image(t.tex.id(), Rect::from_center_size(pic.center(), sz), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    let tx = pic.right() + 8.0;
                    let right = r.right() - 8.0;
                    let size = size_words(&doc, a);
                    let rate = if mixed { format!(" \u{b7} {} fps", rate_of(&doc, &id)) } else { String::new() };
                    let meta = format!("{size}{rate}");
                    let mg = layout(&p, &meta, font(cx.look, 400, small), pal.muted);
                    let editing = self.renaming.as_ref().is_some_and(|(rid, _)| *rid == id);
                    if editing {
                        let (rid, mut text) = self.renaming.clone().unwrap();
                        let er = Rect::from_min_max(pos2(tx, r.top() + 4.0), pos2(right, r.top() + 24.0));
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(er));
                        let te = egui::TextEdit::singleline(&mut text).font(font(cx.look, 600, cx.look.metrics().fs)).desired_width(er.width()).margin(egui::Margin::symmetric(4, 0));
                        let tr = child.add(te);
                        crate::app::controls::focus_when_opened(&child, &tr);
                        self.renaming = Some((rid.clone(), text.clone()));
                        let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                        if enter || (tr.lost_focus() && !esc && crate::app::controls::away_keeps()) {
                            acts.push(Act::Rename(rid, text));
                            self.renaming = None;
                        } else if esc || tr.lost_focus() {
                            self.renaming = None;
                        }
                    } else {
                        let label = if src.is_some() { format!("{name}") } else { name.clone() };
                        let g = layout_fit(&p, &label, font(cx.look, 600, cx.look.metrics().fs), fg, (right - tx - 14.0).max(30.0), false);
                        p.galley(pos2(tx, r.top() + 6.0), g.clone(), Color32::PLACEHOLDER);
                        if let Some(src) = &src {
                            // The link mark: this follows another board.
                            let lx = tx + g.size().x + 8.0;
                            cx.shell.icons_mut().paint_at(ui, "link", pos2(lx, r.top() + 6.0 + g.size().y / 2.0), 11.0, with_alpha(fg, 0.7));
                            let tip_r = Rect::from_center_size(pos2(lx, r.top() + 6.0 + g.size().y / 2.0), vec2(14.0, 14.0));
                            ui.interact(tip_r, Id::unique(("ab-link", &id)), Sense::hover()).tip(format!("A variation (linked copy) of {}. It follows {} except for what you change in it.", s_or_empty(src, "name"), s_or_empty(src, "name")));
                        }
                    }
                    p.galley(pos2(tx, r.bottom() - mg.size().y - 5.0), mg, Color32::PLACEHOLDER);
                    if let Some(i) = drop_at.filter(|j| *j == i) {
                        let _ = i;
                        p.line_segment([pos2(r.left() + 4.0, r.top()), pos2(r.right() - 4.0, r.top())], Stroke::new(2.0, pal.accent));
                    }
                    let tip = "Click to draw on it, double-click to fill the window with it, double-click its name to rename, drag to reorder.";
                    let resp = crate::app::timeline::a11y::button(resp.tip(tip), format!("{name} {size}, artboard"));
                    if resp.drag_started() {
                        self.drag = Some(id.clone());
                    }
                    if resp.double_clicked() {
                        let name_zone = Rect::from_min_max(pos2(tx, r.top()), pos2(right, r.top() + 24.0));
                        if resp.interact_pointer_pos().is_some_and(|pp| name_zone.contains(pp)) {
                            self.renaming = Some((id.clone(), name.clone()));
                        } else {
                            acts.push(Act::Zoom(id.clone()));
                        }
                    } else if resp.clicked() && !is_open {
                        acts.push(Act::Go(id.clone()));
                    }
                    if resp.secondary_clicked() {
                        self.menu = resp.interact_pointer_pos().map(|pp| (id.clone(), pp));
                    }
                }
                super::layer_drop::publish(ui.ctx(), drop_rows);
                if let Some(i) = drop_at.filter(|i| *i >= shown.len() && !shown.is_empty()) {
                    let _ = i;
                    let y = area.bottom();
                    ui.painter().line_segment([pos2(area.left() + 4.0, y), pos2(area.right() - 4.0, y)], Stroke::new(2.0, pal.accent));
                }
            });
            ui.advance_cursor_after_rect(list_rect);
            ui.add_space(4.0);
        }
        // The settings of the open board, and what a variation can do.
        {
            let ui = two.right(ui);
            self.below(ui, cx, sk, &doc, &open, &mut acts, true);
        }
        two.finish(ui);
        self.context_menu(ui.ctx(), cx, sk, &doc, &all, can_vary, &mut acts);
        self.boards.find.set(false);
        self.apply(acts, cx, ui.ctx());
    }
}

fn text_button(ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, word: &str, icon: &str, tip: &str, off: bool) -> bool {
    let g = layout(ui.painter(), word, font(s.look, 600, s.look.metrics().fs), s.pal.text);
    let w = 8.0 + 15.0 + 6.0 + g.size().x + 10.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
    let resp = ui.interact(r, Id::unique(("ab-tool", word)), if off { Sense::hover() } else { Sense::click() });
    let fade = if off { 0.45 } else { 1.0 };
    let p = ui.painter().clone();
    let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
    p.rect_filled(r, rad, if resp.hovered() && !off { s.pal.hover_bg } else { s.pal.raised });
    p.rect_stroke(r, rad, Stroke::new(1.0, with_alpha(s.pal.line, fade)), StrokeKind::Inside);
    cx.shell.icons_mut().paint_at(ui, icon, pos2(r.left() + 8.0 + 7.5, r.center().y), 15.0, with_alpha(s.pal.text, fade));
    let g = layout(&p, word, font(s.look, 600, s.look.metrics().fs), with_alpha(s.pal.text, fade));
    p.galley(pos2(r.left() + 29.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    let resp = crate::app::timeline::a11y::button(if off { resp.tip(tip) } else { resp.tip(tip).hand() }, word);
    !off && resp.clicked()
}

fn icon_button(ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, icon: &str, tip: &str, off: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
    let resp = ui.interact(r, Id::unique(("ab-icon", icon)), if off { Sense::hover() } else { Sense::click() });
    let fade = if off { 0.4 } else { 1.0 };
    let p = ui.painter().clone();
    let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
    p.rect_filled(r, rad, if resp.hovered() && !off { s.pal.hover_bg } else { s.pal.raised });
    p.rect_stroke(r, rad, Stroke::new(1.0, with_alpha(s.pal.line, fade)), StrokeKind::Inside);
    cx.shell.icons_mut().paint_at(ui, icon, r.center(), 15.0, with_alpha(s.pal.text, fade));
    let resp = crate::app::timeline::a11y::button(if off { resp.tip(tip) } else { resp.tip(tip).hand() }, tip);
    !off && resp.clicked()
}

impl ArtboardsPanel {
    /// A labelled text field that tells the document when it is left or Enter is pressed.
    fn field(&mut self, ui: &mut Ui, s: Skin, key: &'static str, board: &str, label: &str, now: &str, hint: &str, width: f32) -> Option<String> {
        let entry = self.typed.entry(key).or_insert_with(|| (board.to_string(), now.to_string()));
        if entry.0 != board {
            *entry = (board.to_string(), now.to_string());
        }
        let id = Id::unique(("ab-field", self.tag, key));
        let focused = ui.memory(|m| m.has_focus(id));
        if !focused && entry.1 != now {
            entry.1 = now.to_string();
        }
        let mut text = entry.1.clone();
        controls::head(ui, s, label, None);
        let resp = controls::text_box(ui, s, id, &mut text, width, false, false, true);
        entry.1 = text.clone();
        let done = resp.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape)) && (ui.input(|i| i.key_pressed(egui::Key::Enter)) || crate::app::controls::away_keeps());
        if resp.lost_focus() && !done {
            entry.1 = now.to_string();
        }
        if !hint.is_empty() {
            resp.clone().tip(hint);
        }
        if done && text != now {
            return Some(text);
        }
        None
    }

    /// The Artboard tool's options (`ArtboardToolOptions` in `src/artboards/options.tsx`): its tip, the open artboard's name, size and
    /// background, and the New artboard and Fit all buttons.
    pub fn tool_options(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let sk = Skin::new(&pal, cx.look);
        let doc = cx.store.borrow().doc().clone();
        let mut acts: Vec<Act> = Vec::new();
        ui.add_space(8.0);
        let open = active_id(&doc);
        self.below(ui, cx, sk, &doc, &open, &mut acts, false);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if controls::button(ui, sk, "ab-tool-new", "New artboard", false, true).clicked() {
                acts.push(Act::New);
            }
            if has_artboards(&doc) && controls::button(ui, sk, "ab-tool-fit", "Fit all", false, true).clicked() {
                acts.push(Act::FitAll);
            }
        });
        self.apply(acts, cx, ui.ctx());
    }

    #[allow(clippy::too_many_arguments)]
    fn below(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin, doc: &Value, open: &str, acts: &mut Vec<Act>, with_variation: bool) {
        let Some(a) = find_artboard(doc, open) else { return };
        let pal = cx.pal.clone();
        let w = ui.available_width();
        // What a variation can do.
        if let Some(src) = has(&a, "variationOf").then(|| source_of(doc, &a)).flatten().filter(|_| with_variation) {
            controls::head(ui, sk, "Variation", None);
            controls::tip(ui, sk, &format!("A linked copy of {}. Change things here and only those things differ; the rest follows the original.", s_or_empty(&src, "name")));
            ui.horizontal_wrapped(|ui| {
                for (word, act) in [("Reset to the original", Act::Reset(open.to_string())), ("Detach (make it a plain artboard)", Act::Detach(open.to_string())), ("Go to the original", Act::GoOriginal(open.to_string()))] {
                    if controls::button(ui, sk, ("ab-var", word), word, false, true).clicked() {
                        acts.push(act);
                    }
                }
            });
        }
        let family = family_of(doc, open);
        if family.len() > 1 {
            let _ = &family;
        }
        if with_variation {
            controls::head(ui, sk, "This artboard", None);
        }
        let name = s_or_empty(&a, "name").to_string();
        if let Some(n) = self.field(ui, sk, "name", open, "Name", &name, "", w) {
            acts.push(Act::Name(open.to_string(), n));
        }
        let own = s_or_empty(&a, "exportName").to_string();
        let shown = export_name_of(doc, open);
        if let Some(n) = self.field(ui, sk, "export", open, "Export as", &own, &format!("The file name its exports get ({shown}). Leave it empty to use the name."), w) {
            acts.push(Act::ExportName(open.to_string(), n));
        }
        let (bw, bh) = size_of(doc, &a);
        let half = (w - 8.0) / 2.0;
        let row = ui.cursor().min;
        let mut taller = 0.0f32;
        for (k, (key, label, tip, now, other)) in [("w", "W", "Width in pixels. The drawing stays put at the top-left.", bw, bh), ("h", "H", "Height in pixels. The drawing stays put at the top-left.", bh, bw)].into_iter().enumerate() {
            let cell = Rect::from_min_size(pos2(row.x + k as f32 * (half + 8.0), row.y), vec2(half, 60.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cell).layout(egui::Layout::top_down(egui::Align::Min)));
            if let Some(v) = self.field(&mut child, sk, key, open, label, &format!("{}", now.round()), tip, half) {
                if let Ok(n) = v.trim().parse::<f64>() {
                    acts.push(if k == 0 { Act::Size(open.to_string(), n, other) } else { Act::Size(open.to_string(), other, n) });
                }
            }
            taller = taller.max(child.min_rect().height());
        }
        ui.advance_cursor_after_rect(Rect::from_min_size(row, vec2(w, taller.max(56.0))));
        if !has(doc, "sharedLayers") {
            let fps = rate_of(doc, open);
            if let Some(v) = self.field(ui, sk, "speed", open, "Speed (frames per second)", &format!("{fps}"), "Frames per second for this artboard alone. Each artboard keeps its own, so a 24 fps shot and a 12 fps sprite can sit in one file.", half) {
                if let Ok(n) = v.trim().parse::<f64>() {
                    acts.push(Act::Speed(open.to_string(), n));
                }
            }
        }
        let bg = if has(&a, "content") { a["content"].get("background").and_then(Value::as_str).map(str::to_string) } else { doc.get("background").and_then(Value::as_str).map(str::to_string) };
        let see = bg.is_none();
        let cur = bg.clone().unwrap_or_else(|| "#ffffff".into());
        if let Some(v) = self.field(ui, sk, "bg", open, "Background colour", &cur, "A colour like #ffffff. The background is always solid. For none at all, turn on See-through below.", w) {
            if fl_format::variations::parse_hex(v.trim()).is_some() {
                acts.push(Act::Background(open.to_string(), Some(v.trim().to_string())));
            }
        }
        if controls::toggle(ui, sk, ("ab-see", self.tag), "See-through", see, true) {
            acts.push(Act::Background(open.to_string(), if see { Some("#ffffff".into()) } else { None }));
        }
        let _ = pal;
    }

    fn context_menu(&mut self, ctx: &egui::Context, cx: &mut PanelCx<'_>, sk: Skin, doc: &Value, all: &[Value], can_vary: bool, acts: &mut Vec<Act>) {
        let Some((id, at)) = self.menu.clone() else { return };
        let Some(a) = find_artboard(doc, &id) else {
            self.menu = None;
            return;
        };
        let i = all.iter().position(|x| s_or_empty(x, "id") == id).unwrap_or(0);
        let var = has(&a, "variationOf");
        let many = all.len() > 1;
        let mut items: Vec<(&str, bool, Act)> = vec![
            ("Rename", true, Act::Rename(id.clone(), String::new())),
            ("Duplicate", true, Act::Duplicate(id.clone())),
            ("Copy to another drawing...", !var, Act::Send(id.clone())),
            ("Delete", many, Act::Delete(id.clone())),
            ("Move up (earlier in Play all)", i > 0, Act::Move(id.clone(), i.saturating_sub(1))),
            ("Move down (later in Play all)", i + 1 < all.len(), Act::Move(id.clone(), i + 1)),
            ("Zoom to this artboard", true, Act::Zoom(id.clone())),
            ("Export this artboard...", true, Act::ExportThis(id.clone())),
        ];
        if var {
            items.push(("Go to the original", true, Act::GoOriginal(id.clone())));
            items.push(("Reset to the original", true, Act::Reset(id.clone())));
            items.push(("Detach (make it a plain artboard)", true, Act::Detach(id.clone())));
        } else if can_vary {
            items.push(("Make a variation (linked copy)", true, Act::Variation));
        }
        items.push(("Add an artboard", true, Act::New));
        let pal = cx.pal.clone();
        let mut chosen: Option<usize> = None;
        let mut close = false;
        let area = egui::Area::new(Id::unique("ab-menu")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            let frame = egui::Frame::NONE.fill(pal.panel).stroke(Stroke::new(1.0, pal.line)).corner_radius(crate::app::shell::theme::card_radius()).inner_margin(egui::Margin::same(4));
            frame.show(ui, |ui| {
                ui.set_min_width(220.0);
                ui.label(egui::RichText::new(format!("{} (artboard, {})", s_or_empty(&a, "name"), size_words(doc, &a))).font(font(sk.look, 600, sk.look.metrics().fs_small)).color(pal.muted));
                for (k, (word, on, _)) in items.iter().enumerate() {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                    let resp = ui.interact(r, Id::unique(("ab-menu-item", k)), if *on { Sense::click() } else { Sense::hover() });
                    if resp.hovered() && *on {
                        ui.painter().rect_filled(r, crate::app::shell::theme::control_radius(), pal.hover_bg);
                    }
                    let g = layout(ui.painter(), word, font(sk.look, 400, sk.look.metrics().fs), with_alpha(pal.text, if *on { 1.0 } else { 0.4 }));
                    ui.painter().galley(pos2(r.left() + 8.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                    if resp.clicked() {
                        chosen = Some(k);
                    }
                }
            });
        });
        let clicked_out = ctx.input(|i| i.pointer.any_pressed()) && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p));
        if clicked_out || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if let Some(k) = chosen {
            let (word, _, act) = items.swap_remove(k);
            if word == "Rename" {
                self.renaming = Some((id.clone(), s_or_empty(&a, "name").to_string()));
            } else {
                acts.push(act);
            }
            close = true;
        }
        if close {
            self.menu = None;
        }
    }

    fn apply(&mut self, acts: Vec<Act>, cx: &mut PanelCx<'_>, ctx: &egui::Context) {
        let b = self.boards.clone();
        for a in acts {
            match a {
                Act::Go(id) => b.go(&id),
                Act::Zoom(id) => b.zoom_to(Some(&id)),
                Act::Rename(id, name) | Act::Name(id, name) => b.with(|o| o.rename(&id, &name)),
                Act::Duplicate(id) => {
                    b.with(|o| o.duplicate(Some(&id)));
                }
                Act::Send(id) => crate::app::files::ctl::send_impl::send_asking(ctx, crate::app::files::ctl::send_impl::Pick::Board(id)),
                Act::Delete(id) => {
                    if !b.with(|o| o.delete(Some(&id))) {
                        b.say("That's the only artboard, so it stays. Every document has at least one.");
                    }
                }
                Act::Move(id, to) => b.with(|o| o.reorder(&id, to)),
                Act::New => {
                    b.with(|o| o.new_artboard(&Default::default(), true));
                    b.reveal();
                }
                Act::Variation => {
                    let made = b.with(|o| o.make_variation(None));
                    if let Some(id) = made {
                        b.go(&id);
                        let st = b.store.borrow();
                        if let Some(a) = find_artboard(st.doc(), &id) {
                            let root = s_or_empty(&a, "variationOf").to_string();
                            let rn = find_artboard(st.doc(), &root).map(|r| s_or_empty(&r, "name").to_string()).unwrap_or_default();
                            drop(st);
                            b.say(&format!("Made \"{}\". It follows \"{rn}\": change things here and only those things differ.", s_or_empty(&a, "name")));
                        }
                    }
                }
                Act::Reset(id) => {
                    b.with(|o| o.reset(Some(&id)));
                }
                Act::Detach(id) => {
                    let name = find_artboard(b.store.borrow().doc(), &id).map(|a| s_or_empty(&a, "name").to_string()).unwrap_or_default();
                    if b.with(|o| o.detach(Some(&id))) {
                        b.say(&format!("\"{name}\" is a plain artboard now. It keeps what it shows, and no longer follows the original."));
                    }
                }
                Act::GoOriginal(id) => {
                    let src = find_artboard(b.store.borrow().doc(), &id).and_then(|a| source_of(b.store.borrow().doc(), &a));
                    if let Some(src) = src {
                        b.go(s_or_empty(&src, "id"));
                    }
                }
                Act::FitAll => b.ask(Ask::FitAll),
                Act::LineUp => b.with(|o| o.arrange_all(0)),
                Act::PlayAll => b.ask(Ask::Run("artboards.playAll")),
                Act::Export => b.ask(Ask::ExportBoards(Vec::new())),
                Act::ExportThis(id) => {
                    let doc = artboard_doc(b.store.borrow().doc(), &id);
                    b.ask(Ask::Export(doc));
                }
                Act::ExportName(id, name) => b.with(|o| o.set_export_name(&id, &name)),
                Act::Size(id, w, h) => {
                    if b.with(|o| o.resize(&id, w, h, "nw", None, &b.kinds)).is_none() {
                        b.say("That artboard is gone, so its size stays as it was.");
                    }
                }
                Act::Speed(id, fps) => b.with(|o| o.set_rate(&id, fps)),
                Act::Background(id, c) => b.with(|o| o.set_background(&id, c.as_deref())),
            }
        }
        let _ = cx;
    }
}

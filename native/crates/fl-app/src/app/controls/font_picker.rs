//! The font list every font menu opens (the tool bar, the Text panel, pixel text, Swap fonts): each name written in the font itself, with a
//! search box at the top. A computer can have thousands of fonts, so only the rows you can see are drawn, and a name's picture is made the
//! first time its row comes by, a few to a frame, so scrolling stays smooth.
//!
//! The list is not an egui popup: egui keeps one of those open at a time, and opening it from the bar's More dropdown would shut More.

use super::Skin;
use crate::app::shell::pointer::PointerExt;
use crate::app::shell::popup::{placed, Anchor};
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{layout, layout_fit, shadow_shape, themed_scroll_fit};
use egui::{pos2, vec2, Align, Color32, Context, CornerRadius, Id, Key, Modifiers, Order, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_text::pixel::{layout_pixel_text, PixelFont, PixelTextStyle, DEFAULT_PIXEL_TEXT};
use fl_text::preview::{font_look, FontLook, NamePicture};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const ROW: f32 = 32.0;
const PAD: f32 = 8.0;
const SEARCH_H: f32 = 30.0;
const COUNT_H: f32 = 20.0;
/// Rows on show at once, when the window has room.
const ROWS: usize = 11;
const MIN_WIDTH: f32 = 330.0;
/// How long a frame may spend making pictures of names. The rest come in the frames after.
const BUDGET: Duration = Duration::from_millis(5);
/// Pictures kept before starting afresh.
const KEPT: usize = 600;

/// How a row's name is drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    /// In the interface's own font.
    Plain,
    /// In the font of this name.
    Font(String),
    /// In one of the built-in pixel fonts.
    Pixel(PixelFont),
}

/// A row of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// What picking it gives back.
    pub key: String,
    pub label: String,
    /// A quiet word at the end of the row.
    pub note: &'static str,
    pub face: Face,
    /// One of the few that stay at the top, above the fonts of this computer.
    pub top: bool,
}

impl Entry {
    pub fn plain(key: &str, label: &str) -> Entry {
        Entry { key: key.into(), label: label.into(), note: "", face: Face::Plain, top: true }
    }

    /// The button's words when the letters it speaks for are in more than one font: the list opens at the first one's.
    pub fn several(first: Entry) -> Entry {
        Entry { label: "Several fonts".into(), note: "", face: Face::Plain, ..first }
    }

    /// A font by its name, with a note when this computer doesn't have it.
    pub fn font(name: &str) -> Entry {
        let here = fl_text::fonts::font_is_here(name);
        Entry { key: name.into(), label: name.into(), note: if here { "" } else { "not on this computer" }, face: if here { Face::Font(name.into()) } else { Face::Plain }, top: false }
    }
}

/// The rows for the fonts Frameling ships and the ones on this computer, with `current` among them whether it is here or not.
pub fn font_entries(current: &str) -> Vec<Entry> {
    let extra: Vec<String> = Some(current.to_string()).filter(|c| !c.trim().is_empty()).into_iter().collect();
    let (shipped, system) = fl_text::fonts::replacement_fonts(&extra);
    let row = |name: String, top: bool| Entry { key: name.clone(), label: name.clone(), note: if top { "comes with Frameling" } else { "" }, face: Face::Font(name), top };
    let mut out: Vec<Entry> = shipped.into_iter().map(|f| row(f, true)).chain(system.into_iter().map(|f| row(f, false))).collect();
    if !current.is_empty() && !out.iter().any(|e| e.key.eq_ignore_ascii_case(current)) {
        out.insert(0, Entry { top: true, ..Entry::font(current) });
    }
    out
}

/// The rows a search finds, best first: names that start with it, then names with a word that does, then the rest. Every word typed has to be
/// in the name, in any order, and spaces don't matter ("opensans" finds Open Sans). Nothing typed is every row.
pub fn search(entries: &[Entry], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..entries.len()).collect();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let tight: String = words.concat();
    let mut found: Vec<(u8, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let name = e.label.to_lowercase();
            let squashed: String = name.split_whitespace().collect();
            if !words.iter().all(|w| name.contains(w)) && !squashed.contains(&tight) {
                return None;
            }
            let rank = if name.starts_with(&q) || squashed.starts_with(&tight) { 0 } else if name.split_whitespace().any(|w| w.starts_with(words[0])) { 1 } else { 2 };
            Some((rank, i))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, i)| i).collect()
}

/// The list that is open, if one is. There is only ever one.
#[derive(Default)]
struct Open {
    id: Option<Id>,
    /// The last pass it was drawn in: one whose button has gone (another tool was picked) is not open any more.
    pass: u64,
    entries: Vec<Entry>,
    query: String,
    /// The search box has had the keyboard.
    focused: bool,
    found: Vec<usize>,
    /// The row the arrow keys are on, as a place in `found`.
    hot: usize,
    /// The row in hand is one you went to (with the arrows, the pointer or a search), so it is the font to try.
    trying: bool,
    /// Bring that row into view, and where in the list to put it (None: as little as it takes).
    scroll: Option<Option<Align>>,
}

#[derive(Clone)]
struct Picture {
    tex: egui::TextureHandle,
    sample: bool,
}

#[derive(Default)]
struct Pictures {
    /// None for a font that can only be shown by its name.
    made: HashMap<(String, u32, u32, u32), Option<Picture>>,
    pass: u64,
    spent: Duration,
}

fn open_state(ctx: &Context) -> Arc<Mutex<Open>> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Open>>>(Id::NULL.with("font list open")).clone())
}

fn pictures(ctx: &Context) -> Arc<Mutex<Pictures>> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Pictures>>>(Id::NULL.with("font list pictures")).clone())
}

/// Whether a font list is open. Its search box has the keyboard then, so words being typed on the page wait.
pub fn is_open(ctx: &Context) -> bool {
    let st = open_state(ctx);
    let st = st.lock().unwrap_or_else(|e| e.into_inner());
    st.id.is_some() && st.pass + 2 >= ctx.cumulative_pass_nr()
}

enum Got {
    Ready(Option<Picture>),
    /// This frame has made its share.
    Later,
}

/// The picture of a font in itself, made now if there is time for it. Sizes are in screen pixels.
fn picture_of(ctx: &Context, family: &str, size: f32, max_w: f32, h: f32) -> Got {
    let ppp = ctx.pixels_per_point();
    let key = (family.to_string(), (size * ppp * 4.0).round() as u32, (max_w * ppp).round().max(0.0) as u32, (h * ppp).round() as u32);
    let store = pictures(ctx);
    let mut st = store.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = st.made.get(&key) {
        return Got::Ready(p.clone());
    }
    let pass = ctx.cumulative_pass_nr();
    if st.pass != pass {
        (st.pass, st.spent) = (pass, Duration::ZERO);
    }
    if st.spent >= BUDGET {
        ctx.request_repaint();
        return Got::Later;
    }
    let t = Instant::now();
    let made = font_look(family, (size * ppp) as f64, key.2, key.3).map(|l| {
        let (p, sample) = match l {
            FontLook::Name(p) => (p, false),
            FontLook::Sample(p) => (p, true),
        };
        Picture { tex: ctx.load_texture("font name", white(&p), egui::TextureOptions::LINEAR), sample }
    });
    if st.made.len() >= KEPT {
        st.made.clear();
    }
    st.made.insert(key, made.clone());
    st.spent += t.elapsed();
    Got::Ready(made)
}

/// White letters, so one picture does for every colour the row can be.
fn white(p: &NamePicture) -> egui::ColorImage {
    egui::ColorImage::new([p.width as usize, p.height as usize], p.alpha.iter().map(|a| Color32::from_white_alpha(*a)).collect())
}

/// Lays a picture on whole screen pixels with its left edge at `x`, centred on `y`. Returns its width.
fn lay(p: &egui::Painter, pic: &Picture, x: f32, y: f32, col: Color32) -> f32 {
    let ppp = p.ctx().pixels_per_point();
    let size = pic.tex.size_vec2() / ppp;
    let snap = |v: f32| (v * ppp).round() / ppp;
    let r = Rect::from_min_size(pos2(snap(x), snap(y - size.y / 2.0)), size);
    p.image(pic.tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), col);
    size.x
}

/// Draws a row's name in `r`, in its own font when it has one.
fn paint_name(p: &egui::Painter, s: Skin, e: &Entry, r: Rect, size: f32, col: Color32) {
    let mut room = r.width();
    let plain = |room: f32| {
        let g = layout_fit(p, &e.label, font(s.look, 400, s.look.metrics().fs), col, room, false);
        p.galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    };
    match &e.face {
        Face::Plain => plain(room),
        Face::Font(name) => match picture_of(p.ctx(), name, size, room, r.height()) {
            Got::Ready(Some(pic)) if !pic.sample => {
                lay(p, &pic, r.left(), r.center().y, col);
            }
            Got::Ready(Some(pic)) => {
                // Its name plainly, and a few of its own letters at the end of the row.
                let w = pic.tex.size_vec2().x / p.ctx().pixels_per_point();
                if w < room * 0.5 {
                    lay(p, &pic, r.right() - w, r.center().y, col.gamma_multiply(0.75));
                    room -= w + 10.0;
                }
                plain(room);
            }
            _ => plain(room),
        },
        Face::Pixel(f) => {
            let l = layout_pixel_text(f.name(), &PixelTextStyle { font: f.clone(), ..DEFAULT_PIXEL_TEXT });
            let ppp = p.ctx().pixels_per_point();
            // Every font pixel is a whole number of screen pixels, so the letters stay square.
            let k = (2.0 * ppp).round().max(1.0) / ppp;
            let at = pos2((r.left() * ppp).round() / ppp, ((r.center().y - l.box_.h as f32 * k / 2.0) * ppp).round() / ppp);
            for c in &l.rects {
                p.rect_filled(Rect::from_min_size(at + vec2((c.x - l.box_.x) as f32, (c.y - l.box_.y) as f32) * k, vec2(c.w as f32, c.h as f32) * k), 0.0, col);
            }
        }
    }
}

/// What came of a font button this pass.
#[derive(Debug, Default, PartialEq)]
pub struct Picked {
    /// The key of the font picked.
    pub pick: Option<String>,
    /// It was stepped to with an arrow key on the closed button, so a run of them is one change.
    pub stepped: bool,
    /// The font to show the words in for now, while the list is open.
    pub trying: Option<String>,
}

/// `font_picker_live` for a place with nothing to show a font on before it is picked.
pub fn font_picker(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, width: f32, now: &Entry, entries: impl FnOnce() -> Vec<Entry>) -> Option<String> {
    font_picker_live(ui, s, id, width, now, entries).pick
}

/// A button with the font in use, which opens the list under it. Says which row was picked, and which is being tried. With the keyboard on
/// the button, up and down step through the fonts. `entries` is only asked for when the list opens or an arrow is pressed.
pub fn font_picker_live(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, width: f32, now: &Entry, entries: impl FnOnce() -> Vec<Entry>) -> Picked {
    let mut out = Picked::default();
    let id = ui.make_persistent_id(id);
    let h = ui.spacing().interact_size.y.max(28.0);
    let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let resp = ui.interact(r, id, Sense::click());
    let spoken = if now.note.is_empty() { now.label.clone() } else { format!("{} ({})", now.label, now.note) };
    resp.widget_info(|| {
        let mut i = egui::WidgetInfo::labeled(egui::accesskit::Role::ComboBox, true, "Font");
        i.current_text_value = Some(spoken.clone());
        i
    });
    // Drawn out of sight to find its width (the tool bar does that): nothing to show, and no list.
    if !ui.is_visible() {
        return out;
    }
    let ctx = ui.ctx().clone();
    let state = open_state(&ctx);
    let mut open = { let st = state.lock().unwrap_or_else(|e| e.into_inner()); st.id == Some(id) } && is_open(&ctx);
    if ui.is_rect_visible(r) {
        let v = if open { ui.visuals().widgets.open } else { *ui.style().interact(&resp) };
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        p.rect(r, v.corner_radius, v.weak_bg_fill, v.bg_stroke, StrokeKind::Inside);
        let c = pos2(r.right() - 13.0, r.center().y);
        p.add(egui::Shape::convex_polygon(vec![pos2(c.x - 4.5, c.y - 2.5), pos2(c.x + 4.5, c.y - 2.5), pos2(c.x, c.y + 3.0)], s.pal.muted, Stroke::NONE));
        let shown = if now.note.is_empty() { now.clone() } else { Entry { label: spoken.clone(), face: Face::Plain, ..now.clone() } };
        paint_name(&p, s, &shown, Rect::from_min_max(pos2(r.left() + 9.0, r.top() + 2.0), pos2(c.x - 9.0, r.bottom() - 2.0)), 15.0, s.pal.text);
    }
    let resp = resp.hand();
    if resp.clicked() {
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        if open {
            st.id = None;
        } else {
            let entries = entries();
            let hot = entries.iter().position(|e| e.key.eq_ignore_ascii_case(&now.key)).unwrap_or(0);
            *st = Open { id: Some(id), pass: ctx.cumulative_pass_nr(), found: (0..entries.len()).collect(), entries, query: String::new(), focused: false, trying: false, hot, scroll: Some(Some(Align::Center)) };
        }
        open = !open;
        ctx.request_repaint();
    } else if !open && resp.has_focus() {
        crate::app::controls::holds_the_keyboard(&ctx, id);
        ctx.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: false, horizontal_arrows: false, vertical_arrows: true, escape: false }));
        let by = ctx.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown) as i64 - i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp) as i64);
        if by != 0 {
            let entries = entries();
            let at = entries.iter().position(|e| e.key.eq_ignore_ascii_case(&now.key)).unwrap_or(0) as i64;
            let to = (at + by).clamp(0, entries.len() as i64 - 1);
            if to != at {
                (out.pick, out.stepped) = (Some(entries[to as usize].key.clone()), true);
            }
        }
        if ui.is_rect_visible(r) {
            ui.painter().rect_stroke(r, ui.visuals().widgets.inactive.corner_radius, Stroke::new(2.0, s.pal.focus), StrokeKind::Outside);
        }
        return out;
    }
    if !open {
        resp.tip(format!("Font: {spoken}. Click for every font on this computer."));
        return out;
    }
    let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
    out.pick = list(ui, s, id, r, &now.key, &mut st);
    if out.pick.is_some() {
        st.id = None;
        // The button keeps the keyboard, so the arrows carry on from the font just picked.
        ctx.memory_mut(|m| m.request_focus(id));
        crate::app::controls::holds_the_keyboard(&ctx, id);
    } else if st.id.is_some() && st.trying {
        out.trying = st.found.get(st.hot).map(|i| st.entries[*i].key.clone());
    }
    out
}

/// The open list: the search box, how many there are, and the rows.
fn list(ui: &Ui, s: Skin, id: Id, button: Rect, current: &str, st: &mut Open) -> Option<String> {
    let ctx = ui.ctx().clone();
    st.pass = ctx.cumulative_pass_nr();
    // Its own keys, taken before the search box or a dropdown round it sees them.
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        st.id = None;
        return None;
    }
    let last = st.found.len().saturating_sub(1);
    for (key, by) in [(Key::ArrowDown, 1i64), (Key::ArrowUp, -1), (Key::PageDown, ROWS as i64 - 1), (Key::PageUp, 1 - ROWS as i64)] {
        let n = ctx.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key));
        if n > 0 {
            st.hot = (st.hot as i64 + by * n as i64).clamp(0, last as i64) as usize;
            st.scroll = Some(None);
            st.trying = true;
        }
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
        if let Some(i) = st.found.get(st.hot) {
            return Some(st.entries[*i].key.clone());
        }
    }
    let screen = ctx.content_rect();
    let width = button.width().max(MIN_WIDTH).min(screen.width() - 16.0);
    let around = PAD * 2.0 + SEARCH_H + COUNT_H;
    // As tall as the whole list asks for, whatever is found, so it stays where it is while you type.
    let rows_h = (st.entries.len().clamp(1, ROWS) as f32 * ROW).min(screen.height() - around - 16.0).max(ROW);
    let area_id = id.with("list");
    let spot = placed(Anchor::Below { button, gap: 4.0, right: false }, vec2(width, around + rows_h), screen).rect;
    let mut picked = None;
    let mut gone = false;
    let out = egui::Area::new(area_id).order(Order::Foreground).fixed_pos(spot.min).constrain(false).show(&ctx, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(width, around + rows_h), Sense::click_and_drag());
        let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8 + 4);
        ui.painter().add(shadow_shape(r, s.look.metrics().radius_small + 4.0, &s.pal.shadow));
        ui.painter().rect(r, rad, s.pal.raised, Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
        let inner = r.shrink(PAD);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(Align::Min)));
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        // The search box has the keyboard for as long as the list is open.
        let box_id = id.with("search");
        let before = st.query.clone();
        let te = egui::TextEdit::singleline(&mut st.query).id(box_id).font(font(s.look, 400, s.look.metrics().fs)).text_color(s.pal.text).hint_text("Search fonts").align(egui::Align2::LEFT_CENTER).margin(egui::Margin::symmetric(8, 0)).min_size(vec2(inner.width(), SEARCH_H)).desired_width(inner.width());
        ui.add(te);
        let holder = ui.ctx().memory(|m| m.focused());
        if st.focused && holder.is_some_and(|h| h != box_id) {
            // Something else was opened over it and has the keyboard now (Ctrl+K does), so the list gives way.
            gone = true;
            return;
        }
        st.focused |= holder == Some(box_id);
        crate::app::draw::text::keep_focus(ui.ctx(), box_id);
        // Without this egui takes the keyboard off the box when Escape comes, and the app's own Escape runs instead of closing the list.
        ui.ctx().memory_mut(|m| m.set_focus_lock_filter(box_id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
        if st.query != before {
            st.found = search(&st.entries, &st.query);
            // An emptied box goes back to the font in use; anything else starts at the best match.
            st.hot = if st.query.trim().is_empty() { st.entries.iter().position(|e| e.key.eq_ignore_ascii_case(current)).unwrap_or(0) } else { 0 };
            st.scroll = Some(Some(Align::Center));
            st.trying = !st.query.trim().is_empty();
        }
        let searching = !st.query.trim().is_empty();
        let words = match (searching, st.found.len()) {
            (true, 0) => "No font called that. Try a shorter word, like \"mono\".".to_string(),
            (true, n) => format!("{n} found"),
            // "Keep as it is" in Swap fonts is a row, not a font.
            (false, _) => format!("{} fonts", st.entries.iter().filter(|e| !e.key.is_empty()).count()),
        };
        let (c, _) = ui.allocate_exact_size(vec2(inner.width(), COUNT_H), Sense::hover());
        let g = layout(ui.painter(), &words, font(s.look, 400, s.look.metrics().fs_small), s.pal.muted);
        ui.painter().galley(pos2(c.left() + 8.0, c.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        if st.found.is_empty() {
            return;
        }
        themed_scroll_fit(&mut ui, s.pal, id.with("rows"), rows_h, |ui| {
            let w = ui.available_width();
            let (all, _) = ui.allocate_exact_size(vec2(w, st.found.len() as f32 * ROW), Sense::hover());
            let row_at = |n: usize| Rect::from_min_size(pos2(all.left(), all.top() + n as f32 * ROW), vec2(w, ROW));
            if let Some(align) = st.scroll.take() {
                ui.scroll_to_rect_animation(row_at(st.hot), align, egui::style::ScrollAnimation::none());
            }
            let clip = ui.clip_rect();
            let first = ((clip.top() - all.top()) / ROW).floor().max(0.0) as usize;
            let end = (((clip.bottom() - all.top()) / ROW).ceil().max(0.0) as usize).min(st.found.len());
            // The row the pointer goes to is the one in hand, and off the rows there is none. Only when the pointer or the wheel moves, so
            // the arrows aren't fought by a pointer lying still over the list.
            let (moved, at) = ui.input(|i| (i.pointer.delta() != egui::Vec2::ZERO || i.smooth_scroll_delta != egui::Vec2::ZERO, i.pointer.hover_pos()));
            if moved {
                let over = at.filter(|p| clip.contains(*p) && all.contains(*p)).map(|p| ((p.y - all.top()) / ROW) as usize).filter(|n| *n < st.found.len());
                st.trying = over.is_some();
                if let Some(n) = over {
                    st.hot = n;
                }
                ui.ctx().request_repaint();
            }
            for n in first..end {
                let e = &st.entries[st.found[n]];
                let r = row_at(n);
                let resp = ui.interact(r, id.with(("row", &e.key)), Sense::click());
                let on = e.key.eq_ignore_ascii_case(current);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::ListBoxOption, true, on, &e.label));
                let box_r = r.shrink2(vec2(0.0, 1.0));
                let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
                let (back, fore) = if on { (s.pal.chosen_bg, s.pal.chosen_fg) } else if resp.hovered() { (s.pal.hover_bg, s.pal.text) } else { (Color32::TRANSPARENT, s.pal.text) };
                let p = ui.painter();
                p.rect_filled(box_r, rad, back);
                if n == st.hot {
                    p.rect_stroke(box_r, rad, Stroke::new(1.5, s.pal.focus), StrokeKind::Inside);
                }
                // A line under the few at the top, where the computer's own fonts begin.
                if !searching && n > 0 && !e.top && st.entries[st.found[n - 1]].top {
                    p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, s.pal.line_soft));
                }
                let mut room = r.shrink2(vec2(9.0, 2.0));
                if !e.note.is_empty() {
                    let g = layout(p, e.note, font(s.look, 400, s.look.metrics().fs_small), fore.gamma_multiply(0.65));
                    room.max.x -= g.size().x;
                    p.galley(pos2(room.max.x, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                    room.max.x -= 10.0;
                }
                paint_name(p, s, e, room, 17.0, fore);
                // Some fonts are hard to read in themselves, so the plain name is a hover away.
                if resp.hand().tip(&e.label).clicked() {
                    picked = Some(e.key.clone());
                }
            }
        });
    });
    // Over the dropdown or window it was opened from, whichever of them was clicked last.
    if ui.layer_id().order == Order::Foreground {
        ctx.set_sublayer(ui.layer_id(), out.response.layer_id);
    } else {
        ctx.move_to_top(out.response.layer_id);
    }
    let away = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !spot.contains(p) && !button.contains(p)));
    if gone || (away && picked.is_none()) {
        st.id = None;
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shell::theme::{Look, Palette, Themes};

    fn rows(names: &[&str]) -> Vec<Entry> {
        names.iter().map(|n| Entry { top: false, ..Entry::plain(n, n) }).collect()
    }

    fn found(names: &[&str], q: &str) -> Vec<String> {
        let e = rows(names);
        search(&e, q).into_iter().map(|i| e[i].label.clone()).collect()
    }

    const NAMES: [&str; 5] = ["DejaVu Sans Mono", "Monaco", "Open Sans", "Sans Forgetica", "Ubuntu Mono"];

    #[test]
    fn names_that_start_with_the_search_come_first() {
        assert_eq!(found(&NAMES, "mono"), ["DejaVu Sans Mono", "Ubuntu Mono"]);
        assert_eq!(found(&NAMES, "SANS"), ["Sans Forgetica", "DejaVu Sans Mono", "Open Sans"]);
    }

    #[test]
    fn words_go_in_any_order_and_spaces_do_not_matter() {
        assert_eq!(found(&NAMES, "mono deja"), ["DejaVu Sans Mono"]);
        assert_eq!(found(&NAMES, "opensans"), ["Open Sans"]);
        assert!(found(&NAMES, "wingdings").is_empty());
        assert_eq!(found(&NAMES, "  ").len(), NAMES.len());
    }

    #[test]
    fn a_font_this_computer_lacks_is_still_in_the_list_and_says_so() {
        let e = font_entries("No Such Font At All");
        let row = e.iter().find(|e| e.key == "No Such Font At All").unwrap();
        assert_eq!((row.note, &row.face), ("not on this computer", &Face::Plain));
        assert!(e.iter().any(|e| e.key == "Nunito") && e.iter().any(|e| e.key == "Inter"));
    }

    fn pass(ctx: &Context, events: Vec<egui::Event>) -> Option<String> {
        let pal = Palette::from_theme(&Themes::from_json(&serde_json::from_str(crate::app::shell::data::THEMES).unwrap()).list[0]);
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 600.0))), events, ..Default::default() };
        let mut got = None;
        let mut out = ctx.run_ui(raw, |ui| {
            if let Some(k) = font_picker(ui, Skin::new(&pal, Look::Cosy), "t", 200.0, &Entry::plain("Open Sans", "Open Sans"), || rows(&NAMES)) {
                got = Some(k);
            }
        });
        assert!(crate::app::dock::idcheck::clashes(&out.shapes).is_empty());
        out.textures_delta.clear();
        got
    }

    fn press(ctx: &Context, at: egui::Pos2) -> Option<String> {
        let ev = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        pass(ctx, vec![egui::Event::PointerMoved(at)]);
        let a = pass(ctx, vec![ev(true)]);
        a.or(pass(ctx, vec![ev(false)]))
    }

    fn key(key: Key) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }
    }

    fn opened() -> Context {
        let ctx = Context::default();
        crate::app::shell::fonts::install(&ctx);
        pass(&ctx, vec![]);
        assert!(!is_open(&ctx));
        press(&ctx, pos2(40.0, 20.0));
        assert!(is_open(&ctx), "a click on the button opens the list");
        pass(&ctx, vec![]);
        ctx
    }

    #[test]
    fn type_a_few_letters_and_enter_picks_the_best_match() {
        let ctx = opened();
        pass(&ctx, vec![egui::Event::Text("ubu".into())]);
        assert_eq!(pass(&ctx, vec![key(Key::Enter)]).as_deref(), Some("Ubuntu Mono"));
        assert!(!is_open(&ctx));
    }

    #[test]
    fn the_arrows_start_from_the_font_in_use() {
        let ctx = opened();
        pass(&ctx, vec![key(Key::ArrowDown)]);
        assert_eq!(pass(&ctx, vec![key(Key::Enter)]).as_deref(), Some("Sans Forgetica"));
    }

    #[test]
    fn escape_and_a_click_away_close_it_and_pick_nothing() {
        let ctx = opened();
        assert_eq!(pass(&ctx, vec![key(Key::Escape)]), None);
        assert!(!is_open(&ctx));
        let ctx = opened();
        assert_eq!(press(&ctx, pos2(580.0, 590.0)), None);
        assert!(!is_open(&ctx));
    }

    /// The bug: egui took the keyboard off the search box as Escape came in, so the app ran its own Escape and the list stayed open.
    #[test]
    fn escape_is_still_the_search_boxs_when_the_app_reads_its_keys() {
        let ctx = opened();
        pass(&ctx, vec![]);
        let raw = egui::RawInput { events: vec![key(Key::Escape)], ..Default::default() };
        let mut typing = false;
        ctx.run_ui(raw, |ui| typing = crate::app::shell::text_box_has_keyboard(ui.ctx())).textures_delta.clear();
        assert!(typing);
    }

    #[test]
    fn it_gives_way_when_something_else_takes_the_keyboard() {
        let ctx = opened();
        pass(&ctx, vec![]);
        ctx.memory_mut(|m| m.request_focus(Id::NULL.with("another box")));
        pass(&ctx, vec![]);
        assert!(!is_open(&ctx));
        // And it doesn't take the keyboard back.
        pass(&ctx, vec![]);
        assert_eq!(ctx.memory(|m| m.focused()), None);
    }

    #[test]
    fn no_row_is_blank() {
        use crate::app::draw::pixel_text::font_choices;
        for e in font_entries("").iter().chain(&font_entries("Inter")).chain(&font_choices(&PixelFont::Classic)) {
            assert!(!e.key.trim().is_empty() && !e.label.trim().is_empty());
        }
    }

    #[test]
    fn a_click_on_a_row_picks_it() {
        let ctx = opened();
        // The button is 28 tall at 8,8; under it a gap, the search box and the count, then the rows.
        let first = 8.0 + 28.0 + 4.0 + PAD + SEARCH_H + COUNT_H + ROW / 2.0;
        assert_eq!(press(&ctx, pos2(80.0, first + ROW)).as_deref(), Some("Monaco"));
    }

    fn live(ctx: &Context, events: Vec<egui::Event>, now: &str) -> Picked {
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 600.0))), events, ..Default::default() };
        let mut got = Picked::default();
        ctx.run_ui(raw, |ui| {
            let pal = Palette::from_theme(&Themes::from_json(&serde_json::from_str(crate::app::shell::data::THEMES).unwrap()).list[0]);
            got = font_picker_live(ui, Skin::new(&pal, Look::Cosy), "live", 200.0, &Entry::plain(now, now), || NAMES.iter().map(|n| Entry::plain(n, n)).collect());
        }).textures_delta.clear();
        got
    }

    #[test]
    fn the_font_in_hand_is_tried_until_the_list_closes_and_the_button_keeps_the_arrows() {
        let ctx = Context::default();
        crate::app::shell::fonts::install(&ctx);
        live(&ctx, vec![], "Monaco");
        let at = pos2(40.0, 20.0);
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        live(&ctx, vec![egui::Event::PointerMoved(at)], "Monaco");
        live(&ctx, vec![press(true)], "Monaco");
        assert_eq!(live(&ctx, vec![press(false)], "Monaco").trying, None, "opening it tries nothing");
        live(&ctx, vec![], "Monaco");
        assert_eq!(live(&ctx, vec![key(Key::ArrowDown)], "Monaco").trying.as_deref(), Some("Open Sans"));
        let row = |n: f32| pos2(80.0, 8.0 + 28.0 + 4.0 + PAD + SEARCH_H + COUNT_H + ROW * (n + 0.5));
        assert_eq!(live(&ctx, vec![egui::Event::PointerMoved(row(0.0))], "Monaco").trying.as_deref(), Some("DejaVu Sans Mono"), "the pointer takes over");
        assert_eq!(live(&ctx, vec![egui::Event::PointerMoved(pos2(580.0, 590.0))], "Monaco").trying, None, "off the list, the words are as they were");
        live(&ctx, vec![egui::Event::PointerMoved(row(4.0))], "Monaco");
        let got = live(&ctx, vec![key(Key::Enter)], "Monaco");
        assert_eq!((got.pick.as_deref(), got.stepped, got.trying), (Some("Ubuntu Mono"), false, None));
        // Closed, with the keyboard on the button.
        live(&ctx, vec![], "Ubuntu Mono");
        let got = live(&ctx, vec![key(Key::ArrowUp)], "Ubuntu Mono");
        assert_eq!((got.pick.as_deref(), got.stepped), (Some("Sans Forgetica"), true));
        assert_eq!(live(&ctx, vec![key(Key::ArrowDown)], "Ubuntu Mono").pick, None, "the last one is the last one");
    }

}

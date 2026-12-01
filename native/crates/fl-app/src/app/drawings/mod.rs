//! The Drawings panel (`src/timeline/DrawingsPanel.tsx`, `drawingsFind.ts`, `drawings.css`): every distinct drawing of the clip you are in,
//! once each, with its name under it. Held frames are skipped, so a clip at 100 fps is a handful of pictures, not thousands. Click one to
//! go there; double-click the name to change it; type in the box to find a drawing by name.
//!
//! The pictures are drawn on the CPU at the size they show, only for the tiles in view and a few each frame, and kept until the drawing
//! changes (the old picture stays up while the new one is made, so nothing flickers). What the list holds is `scope.rs`, held to goldens.

pub mod scope;
#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use egui::{pos2, vec2, Color32, ColorImage, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui};
use fl_doc::jv::{f, list, s, s_or_empty};
use fl_doc::store::UiPatch;
use serde_json::Value;

use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout_fit, themed_scroll, with_alpha};
use crate::app::timeline::edit::Hub;
use crate::app::timeline::name_box::{self, NameBox};
use crate::app::timeline::style::Env;
use crate::app::timeline::TimelinePanel;
use scope::{key_frames, key_holds, key_label, key_matches, working_clip, KeyFrame};

/// The longest side of a picture, in points.
const SIDE: f32 = 88.0;
const TILE_MIN: f32 = 96.0;
const GAP: f32 = 8.0;
/// How many pictures are made in one frame, so opening a long clip never stalls the window.
const PER_FRAME: usize = 3;

/// "Find a drawing" can run before the panel is on screen, so it leaves a note here and the panel takes it when it shows.
pub type FindWanted = Rc<Cell<bool>>;

struct Thumb {
    tex: TextureHandle,
    /// The document version the picture was made at.
    made_at: u64,
}

struct Naming {
    /// The picture being named (its first frame).
    frame: f64,
    text: String,
    first: bool,
}

pub struct DrawingsPanel {
    tl: Rc<RefCell<TimelinePanel>>,
    hub: Rc<Hub>,
    find: FindWanted,
    /// "Everything" instead of just this clip.
    all: bool,
    query: String,
    naming: Option<Naming>,
    thumbs: HashMap<i64, Thumb>,
    /// The size the pictures were made at (a new size makes them again).
    made_for: (u32, u32, u32),
}

impl DrawingsPanel {
    pub fn new(tl: Rc<RefCell<TimelinePanel>>, hub: Rc<Hub>, find: FindWanted) -> DrawingsPanel {
        DrawingsPanel { tl, hub, find, all: false, query: String::new(), naming: None, thumbs: HashMap::new(), made_for: (0, 0, 0) }
    }

    #[cfg(test)]
    pub fn thumbs_made(&self) -> usize {
        self.thumbs.len()
    }
}

/// The drawing a name belongs to when a picture has several: the active layer's, else the topmost.
pub fn cel_to_name<'a>(k: &'a KeyFrame, active: Option<&str>) -> Option<&'a scope::DrawingRef> {
    k.starts.iter().find(|r| Some(r.layer_id.as_str()) == active).or(k.starts.first())
}

/// What a picture of one frame is drawn from: the size it is shown at (points) and the scale to draw it at.
fn thumb_size(doc: &Value) -> (f32, f32) {
    let (dw, dh) = (f(doc, "width").max(1.0) as f32, f(doc, "height").max(1.0) as f32);
    let k = (SIDE / dw).min(SIDE / dh);
    ((dw * k).round().max(1.0), (dh * k).round().max(1.0))
}

/// A frame of the document drawn small, for a picture (the camera is looked through, as on the canvas).
fn render_thumb(doc: &Value, blobs: &fl_format::load::Blobs, frame: f64, size: (f32, f32), ppp: f32) -> Option<ColorImage> {
    let (w, h) = ((size.0 * ppp).round().max(1.0) as u32, (size.1 * ppp).round().max(1.0) as u32);
    let scale = w as f64 / f(doc, "width").max(1.0);
    let view = fl_render::View::export(f(doc, "width").max(1.0), f(doc, "height").max(1.0), scale);
    let view = fl_render::View { width: w, height: h, ..view };
    let scene = fl_render::build_scene_blobs(doc, blobs, frame, &fl_render::RenderOptions::default(), &view);
    let img = fl_render::render_cpu(&scene, fl_render::CpuOptions::default()).ok()?;
    Some(ColorImage::from_rgba_premultiplied([img.width as usize, img.height as usize], &img.rgba))
}

enum Act {
    Go(f64, Option<String>),
    Name(f64),
    Rename(String, String, String),
    Scope,
}

impl Panel for DrawingsPanel {
    fn id(&self) -> &str {
        "clip-drawings"
    }
    fn title(&self) -> &str {
        "Drawings"
    }
    fn icon(&self) -> &str {
        "film"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let sk = Skin::new(&pal, cx.look);
        let small = cx.look.metrics().fs_small;
        let radius = CornerRadius::same(cx.look.metrics().radius_small.round() as u8);
        let st = cx.store.borrow();
        let (doc, blobs, version, frame, active) = (st.doc(), &st.blobs, st.doc_version, st.ui().frame, st.ui().active_layer_id.clone());
        let picked = self.tl.borrow().tl.clip_id.clone();
        let clip = working_clip(doc, frame, picked.as_deref()).cloned();
        let scoped = clip.as_ref().filter(|_| !self.all);
        let span = scoped.map(crate::app::canvas::onion::clip_span);
        let list_all = key_frames(doc, span);
        let q = self.query.trim().to_string();
        let shown: Vec<&KeyFrame> = list_all.iter().filter(|k| q.is_empty() || key_matches(k, &q)).collect();
        let named = list_all.iter().filter(|k| !k.named.is_empty()).count();
        let now = list_all.iter().find(|k| key_holds(k, frame)).map(|k| k.frame);
        let boards = list(doc, "artboards").len() > 1;
        let mut acts: Vec<Act> = Vec::new();

        let full = ui.max_rect();
        ui.allocate_rect(full, Sense::hover());
        // For pictures beside today's app (scripts/timeline-tl3-ab.sh): where the panel is, in window points.
        if std::env::var_os("FRAMELING_LOG_DRAWINGS").is_some() {
            println!("DRAWINGS RECT {} {} {} {}", full.left(), full.top(), full.width(), full.height());
        }
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(full.shrink(8.0)).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut inner;
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        // The head: which clip, and how many drawings it has.
        let title = scoped.map_or("The whole animation".to_string(), |c| s_or_empty(c, "name").to_string());
        let count = format!("{} {}{}", list_all.len(), if list_all.len() == 1 { "drawing" } else { "drawings" }, if named > 0 { format!(", {named} named") } else { String::new() });
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let cg = ui.painter().layout_no_wrap(count, font(cx.look, 400, small), pal.faint);
        let tg = layout_fit(ui.painter(), &title, font(cx.look, 700, cx.look.metrics().fs), pal.text, (head.width() - cg.size().x - 8.0).max(20.0), false);
        ui.painter().galley(pos2(head.left(), head.center().y - tg.size().y / 2.0), tg, Color32::PLACEHOLDER);
        ui.painter().galley(pos2(head.right() - cg.size().x, head.center().y - cg.size().y / 2.0), cg, Color32::PLACEHOLDER);
        ui.add_space(6.0);
        // The search box, and the button that widens it to the whole animation.
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let mut right = bar.right();
        if let Some(c) = &clip {
            let word = if self.all { "This clip" } else { "Everything" };
            let g = ui.painter().layout_no_wrap(word.to_string(), font(cx.look, 400, small), pal.text);
            let b = Rect::from_min_size(pos2(right - g.size().x - 16.0, bar.top()), vec2(g.size().x + 16.0, 26.0));
            let resp = ui.interact(b, Id::unique("dr-scope"), Sense::click());
            ui.painter().rect_filled(b, radius, if resp.hovered() { pal.hover_bg } else { pal.raised });
            ui.painter().rect_stroke(b, radius, Stroke::new(1.0, if self.all { pal.focus } else { pal.line_soft }), StrokeKind::Inside);
            ui.painter().galley(pos2(b.left() + 8.0, b.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            let tip = if self.all { format!("Show only the drawings in {}", s_or_empty(c, "name")) } else { "Show every drawing, not just this clip".to_string() };
            let resp = crate::app::timeline::a11y::button(resp.on_hover_text(tip.clone()), tip);
            if resp.clicked() {
                acts.push(Act::Scope);
            }
            right = b.left() - 6.0;
        }
        let box_r = Rect::from_min_max(bar.min, pos2(right, bar.bottom()));
        let box_id = Id::unique("dr-find");
        ui.painter().rect_filled(box_r, radius, pal.bg);
        ui.painter().rect_stroke(box_r, radius, Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
        {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(box_r).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let te = egui::TextEdit::singleline(&mut self.query).id(box_id).hint_text("Find a drawing by name").font(font(cx.look, 400, small)).text_color(pal.text).frame(egui::Frame::NONE).margin(egui::Margin::symmetric(8, 0)).desired_width(box_r.width());
            let out = child.add(te);
            if self.find.replace(false) {
                out.request_focus();
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), box_id) {
                    let n = self.query.chars().count();
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                    state.store(ui.ctx(), box_id);
                }
            }
        }
        ui.add_space(8.0);

        if list_all.is_empty() {
            controls::tip(ui, sk, "Nothing drawn here yet. Each new drawing you make will show up here once, however long you hold it.");
        } else if shown.is_empty() {
            let more = if scoped.is_some() { "Press Everything to look in the whole animation." } else { "Name one by double-clicking the words under its picture." };
            let inn = scoped.map_or(String::new(), |c| format!(" in {}", s_or_empty(c, "name")));
            controls::tip(ui, sk, &format!("No drawing called \"{q}\"{inn}. {more}"));
        } else {
            let tail = (list_all.iter().all(|k| k.named.is_empty()) as usize) * 28 + (boards && scoped.is_none()) as usize * 28;
            let room = Rect::from_min_max(ui.cursor().min, pos2(full.right() - 8.0, (full.bottom() - 8.0 - tail as f32).max(ui.cursor().min.y + 40.0)));
            let size = thumb_size(doc);
            let ppp = ui.ctx().pixels_per_point();
            let want = (size.0.round() as u32, size.1.round() as u32, (ppp * 100.0) as u32);
            if want != self.made_for {
                self.made_for = want;
                self.thumbs.clear();
            }
            let all_pixel = list(doc, "layers").iter().all(|l| s(l, "kind") == Some("pixel"));
            let mut made = 0usize;
            let cols = (((room.width() + GAP) / (TILE_MIN + GAP)).floor() as usize).max(1);
            let tile_w = (room.width() - GAP * (cols as f32 - 1.0)) / cols as f32;
            let pic_h = TILE_MIN.max(size.1 + 8.0);
            let name_h = (small + 8.0).ceil();
            let row_h = pic_h + 3.0 + name_h + GAP;
            let rows = shown.len().div_ceil(cols);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::top_down(egui::Align::Min)));
            child.set_clip_rect(room.intersect(ui.clip_rect()));
            themed_scroll(&mut child, &pal, "dr-scroll", |ui| {
                let (area, _) = ui.allocate_exact_size(vec2(ui.available_width().max(room.width() - 10.0), rows as f32 * row_h), Sense::hover());
                let view = ui.clip_rect();
                for (i, k) in shown.iter().enumerate() {
                    let (r, c) = (i / cols, i % cols);
                    let tile = Rect::from_min_size(pos2(area.left() + c as f32 * (tile_w + GAP), area.top() + r as f32 * row_h), vec2(tile_w, pic_h + 3.0 + name_h));
                    if !tile.intersects(view) {
                        continue;
                    }
                    let pic = Rect::from_min_size(tile.min, vec2(tile_w, pic_h));
                    let is_now = Some(k.frame) == now;
                    let key = k.frame as i64;
                    // The picture: made when it first shows, and again when the drawing has changed (the old one stays up meanwhile).
                    let stale = self.thumbs.get(&key).is_none_or(|t| t.made_at != version);
                    if stale && made < PER_FRAME {
                        if let Some(img) = render_thumb(doc, blobs, k.frame, size, ppp) {
                            let opts = if all_pixel { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
                            match self.thumbs.get_mut(&key) {
                                Some(t) => {
                                    t.tex.set(img, opts);
                                    t.made_at = version;
                                }
                                None => {
                                    let tex = ui.ctx().load_texture(format!("drawing-{key}"), img, opts);
                                    self.thumbs.insert(key, Thumb { tex, made_at: version });
                                }
                            }
                        }
                        made += 1;
                        ui.ctx().request_repaint();
                    } else if stale {
                        ui.ctx().request_repaint();
                    }
                    let label = key_label(k, active.as_deref());
                    let target = cel_to_name(k, active.as_deref());
                    let all_names: Vec<String> = k.named.iter().map(|n| format!("{} ({})", n.name.clone().unwrap_or_default(), n.layer_name)).collect();
                    let tip = format!("{}. Frame {}{}.", if all_names.is_empty() { "Not named yet".to_string() } else { all_names.join(", ") }, k.frame as i64 + 1, if k.end > k.frame { format!(", held to frame {}", k.end as i64 + 1) } else { String::new() });
                    let go_to = {
                        let named = k.named.iter().find(|n| Some(n.layer_id.as_str()) == active.as_deref()).or(k.named.first());
                        named.filter(|n| Some(n.layer_id.as_str()) != active.as_deref()).map(|n| n.layer_id.clone())
                    };
                    let resp = ui.interact(pic, Id::unique(("dr-pic", key)), Sense::click());
                    ui.painter().rect_filled(pic, radius, pal.panel_2);
                    let edge = if is_now { pal.focus } else if resp.hovered() { pal.cel_key } else { pal.line_soft };
                    if is_now {
                        ui.painter().rect_stroke(pic.expand(1.0), radius, Stroke::new(1.0, pal.focus), StrokeKind::Inside);
                    }
                    ui.painter().rect_stroke(pic, radius, Stroke::new(1.0, edge), StrokeKind::Inside);
                    if let Some(t) = self.thumbs.get(&key) {
                        let img = Rect::from_center_size(pic.center(), vec2(size.0, size.1));
                        ui.painter().image(t.tex.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    let name = format!("{}, frame {}", if label.is_empty() { "Drawing" } else { &label }, k.frame as i64 + 1);
                    let resp = crate::app::timeline::a11y::button(resp.on_hover_text(tip), name);
                    if resp.clicked() {
                        acts.push(Act::Go(k.frame, go_to.clone()));
                    }
                    // The name under it: click to go there, double-click to change it.
                    let nr = Rect::from_min_size(pos2(tile.left(), pic.bottom() + 3.0), vec2(tile_w, name_h));
                    if self.naming.as_ref().is_some_and(|n| n.frame == k.frame) && target.is_some() {
                        let naming = self.naming.as_mut().unwrap();
                        let first = naming.first;
                        naming.first = false;
                        let env_pal = pal.clone();
                        let mut requests = Vec::new();
                        let env = Env { pal: &env_pal, look: cx.look, icons: cx.shell.icons_mut(), requests: &mut requests };
                        let shown = name_box::show(ui, &env, nr, &mut naming.text, first);
                        // The key that ends the name is the name's, not the canvas's (Enter would play, Escape would let go of things).
                        if shown != NameBox::Open {
                            ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::Enter), i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)));
                        }
                        match shown {
                            NameBox::Open => {}
                            NameBox::Keep => {
                                let t = target.unwrap();
                                acts.push(Act::Rename(t.layer_id.clone(), t.cel_id.clone(), naming.text.clone()));
                                self.naming = None;
                            }
                            NameBox::Cancel => self.naming = None,
                        }
                    } else {
                        let resp = ui.interact(nr, Id::unique(("dr-name", key)), Sense::click());
                        let shown_text = if label.is_empty() { format!("frame {}", k.frame as i64 + 1) } else { label.clone() };
                        let col = if label.is_empty() { pal.faint } else { pal.text };
                        if resp.hovered() {
                            ui.painter().rect_filled(nr.shrink2(vec2(tile_w * 0.1, 0.0)), radius, with_alpha(pal.hover_bg, 0.8));
                        }
                        let g = layout_fit(ui.painter(), &shown_text, font(cx.look, 400, small), col, (tile_w - 8.0).max(10.0), false);
                        ui.painter().galley(pos2(nr.center().x - g.size().x / 2.0, nr.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                        let resp = crate::app::timeline::a11y::button(resp.on_hover_text("Double-click to name this drawing"), format!("Name of the drawing on frame {}", k.frame as i64 + 1));
                                        if resp.double_clicked() {
                            acts.push(Act::Name(k.frame));
                        } else if resp.clicked() {
                            acts.push(Act::Go(k.frame, go_to.clone()));
                        }
                    }
                }
            });
            let after = Rect::from_min_max(pos2(room.left(), room.bottom() + 4.0), pos2(room.right(), full.bottom()));
            let mut tail_ui = ui.new_child(egui::UiBuilder::new().max_rect(after).layout(egui::Layout::top_down(egui::Align::Min)));
            if list_all.iter().all(|k| k.named.is_empty()) {
                controls::tip(&mut tail_ui, sk, "Double-click the words under a picture to name it, like \"eyes sad\", then find it again here by name.");
            }
            if boards && scoped.is_none() {
                controls::tip(&mut tail_ui, sk, "Each artboard has its own drawings. This is the one that is open.");
            }
        }
        drop(st);
        for a in acts {
            let mut st = cx.store.borrow_mut();
            match a {
                Act::Go(fr, layer) => {
                    let to = crate::app::canvas::playback::go_to(st.doc(), fr);
                    st.set_ui(UiPatch { frame: Some(to), playing: Some(false), ..Default::default() });
                    // Land on the layer the name belongs to, so what you picked is what you draw on.
                    if let Some(l) = layer {
                        st.set_ui(UiPatch { active_layer_id: Some(Some(l)), ..Default::default() });
                    }
                }
                Act::Name(fr) => {
                    let existing = key_frames(st.doc(), span).into_iter().find(|k| k.frame == fr).and_then(|k| cel_to_name(&k, active.as_deref()).and_then(|r| r.name.clone())).unwrap_or_default();
                    self.naming = Some(Naming { frame: fr, text: existing, first: true });
                }
                Act::Rename(layer, cel, name) => {
                    self.hub.run(&mut st, |ops| ops.rename_cel(&layer, &cel, &name));
                }
                Act::Scope => self.all = !self.all,
            }
        }
    }
}

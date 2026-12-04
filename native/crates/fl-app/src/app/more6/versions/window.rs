//! The two windows (`src/io/VersionsDialog.tsx`): File > Versions... (the drawing's earlier versions down the left, a big picture of the one
//! picked on the right with a slider to look through its frames, and buttons to bring it back) and File > Save a version... (the little
//! box for a name).

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use egui::{pos2, vec2, Color32, ColorImage, Context, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions};
use fl_format::blobs::Blobs;
use serde_json::Value;

use super::rules::*;
use super::{How, Versions};
use crate::app::files::pictures::decode_png;
use crate::app::files::ui::{self, BlendOver};
use crate::app::files::words::{day_month, local_of};
use crate::app::prefs::widgets::{cr, Cx};
use crate::app::shell::theme::font;
use crate::app::shell::Shell;

/// A version's drawing, read and ready to draw any frame of.
type Opened = Arc<(Value, Blobs)>;

enum Made {
    /// The drawing and its first picture (or `None` when the file has gone or is unreadable).
    Opened(String, Option<(Opened, ColorImage)>),
    Frame(String, usize, Option<ColorImage>),
}

#[derive(Default)]
pub struct State {
    items: Vec<VersionMeta>,
    listed: u64,
    listed_for: String,
    pick: Option<String>,
    naming: Option<String>,
    thumbs: HashMap<String, Option<TextureHandle>>,
    // The picture of the picked one.
    opened: Option<(String, Option<Opened>)>,
    frame: usize,
    shown: Option<(String, usize)>,
    asked: Option<(String, usize)>,
    tex: Option<TextureHandle>,
    rx: Option<Receiver<Made>>,
    was_list: bool,
    was_save: bool,
    save_name: String,
    busy: bool,
    quill: Option<crate::app::files::quill::Quill>,
}

fn render(doc: &Value, blobs: &Blobs, frame: f64, box_px: f64) -> Option<ColorImage> {
    let (dw, dh) = (doc.get("width").and_then(Value::as_f64)?.max(1.0), doc.get("height").and_then(Value::as_f64)?.max(1.0));
    let scale = box_px / dw.max(dh);
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let scene = fl_render::build_scene_blobs(doc, blobs, frame, &fl_render::RenderOptions::default(), &fl_render::View::export(dw, dh, scale));
        fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: false }).ok()
    }))
    .ok()
    .flatten()
    .map(|img| ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba))
}

fn thumb_box(ui: &mut egui::Ui, cx: &Cx, size: egui::Vec2, tex: Option<&TextureHandle>) {
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(r, cr(cx.look.metrics().radius_small), cx.pal.raised);
    p.rect_stroke(r, cr(cx.look.metrics().radius_small), Stroke::new(1.0, cx.pal.line_soft), StrokeKind::Inside);
    if let Some(t) = tex {
        let inner = r.shrink(1.0);
        let ts = t.size_vec2();
        let k = (inner.width() / ts.x).min(inner.height() / ts.y);
        let img = Rect::from_center_size(inner.center(), ts * k);
        p.image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

pub fn show(v: &mut Versions, ctx: &Context, shell: &mut Shell) {
    save_box(v, ctx, shell);
    list_window(v, ctx, shell);
}

// ---------------------------------------------------------------- Save a version...

fn save_box(v: &mut Versions, ctx: &Context, shell: &mut Shell) {
    if !v.save_open.get() {
        v.w.was_save = false;
        return;
    }
    if !v.w.was_save {
        v.w.was_save = true;
        v.w.save_name.clear();
        v.w.busy = false;
    }
    let (pal, look) = (shell.palette().clone(), shell.look());
    ui::raise(ctx, "save-version");
    if ui::backdrop(ctx, &pal, "save-version") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        v.save_open.set(false);
        return;
    }
    let (mut save, mut cancel) = (false, false);
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    let name = &mut v.w.save_name;
    ui::window(ctx, &mut cx, "save-version", 420.0, true, |u, cx| {
        let (pal, look) = (cx.pal.clone(), cx.look);
        let m = look.metrics();
        let inner = 420.0 - 44.0;
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(u, |u| {
            u.set_width(inner);
            ui::words(u, "Save a version", 800, 17.0, pal.text, look, inner);
            ui::gap(u, 4.0);
            ui::words(u, "A copy of your drawing as it is right now, kept until you delete it. Your file isn't changed.", 400, m.fs_small, pal.muted, look, inner);
            ui::gap(u, 8.0);
            ui::words(u, "Name", 700, m.fs_small, pal.muted, look, inner);
            ui::gap(u, 2.0);
            let r = ui::input(u, cx, Id::unique("version-name"), name, inner, "Before the big change");
            if !r.has_focus() && !r.lost_focus() && name.is_empty() {
                r.request_focus();
            }
            if r.lost_focus() && u.input(|i| i.key_pressed(Key::Enter)) {
                save = true;
            }
            ui::gap(u, 6.0);
        });
        ui::line(u, &pal, 420.0);
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(u, |u| {
            u.set_width(inner);
            ui::right_aligned(u, inner, 36.0, |u| {
                if ui::btn(u, cx, Id::unique("version-save"), "Save version", ui::Kind::Primary, true) {
                    save = true;
                }
                u.add_space(8.0);
                if ui::btn(u, cx, Id::unique("version-cancel"), "Cancel", ui::Kind::Plain, true) {
                    cancel = true;
                }
            });
        });
    });
    if cancel {
        v.save_open.set(false);
    }
    if save {
        let typed = v.w.save_name.trim().to_string();
        let name = if typed.is_empty() {
            let l = local_of(Versions::now(), &v.tz);
            format!("Version {}, {}", day_month(l, v.clock), clock_time(l, v.clock))
        } else {
            typed
        };
        v.save_open.set(false);
        v.take(ctx, Some(name), "", None);
    }
}

// ---------------------------------------------------------------- Versions...

fn start_open(v: &mut Versions, ctx: &Context, item: &VersionMeta) {
    let Some(lib) = v.lib.clone() else { return };
    let (tx, rx) = channel();
    v.w.rx = Some(rx);
    v.w.opened = Some((item.id.clone(), None));
    v.w.frame = 0;
    v.w.shown = None;
    v.w.asked = None;
    v.w.tex = None;
    let (item, wake) = (item.clone(), ctx.clone());
    std::thread::spawn(move || {
        let got = lib.read(&item).and_then(|b| fl_format::load::load_file(&b).ok()).map(|l| {
            let opened: Opened = Arc::new((l.doc, l.blobs));
            let img = render(&opened.0, &opened.1, 0.0, 420.0);
            img.map(|i| (opened, i))
        });
        let _ = tx.send(Made::Opened(item.id, got.flatten()));
        wake.request_repaint();
    });
}

fn list_window(v: &mut Versions, ctx: &Context, shell: &mut Shell) {
    if !v.list_open.get() {
        v.w.was_list = false;
        return;
    }
    let doc_id = v.doc_id();
    // The list, looked at again whenever the library changed or another drawing came.
    if !v.w.was_list || v.w.listed != v.changed || v.w.listed_for != doc_id {
        let first = !v.w.was_list;
        v.w.was_list = true;
        v.w.listed = v.changed;
        v.w.listed_for = doc_id.clone();
        v.w.items = v.lib.as_ref().map(|l| l.list(&doc_id)).unwrap_or_default();
        let keep = v.w.pick.as_ref().filter(|p| v.w.items.iter().any(|x| &x.id == *p)).cloned();
        let want = keep.clone().or_else(|| v.w.items.first().map(|x| x.id.clone()));
        if first || keep.is_none() || v.w.opened.as_ref().map(|o| &o.0) != want.as_ref() {
            v.w.pick = want.clone();
            v.w.naming = None;
            v.w.opened = None;
            if let Some(item) = want.and_then(|id| v.w.items.iter().find(|x| x.id == id).cloned()) {
                start_open(v, ctx, &item);
            }
        }
    }
    // What the picture threads finished.
    let mut got = Vec::new();
    if let Some(rx) = &v.w.rx {
        while let Ok(m) = rx.try_recv() {
            got.push(m);
        }
    }
    for m in got {
        match m {
            Made::Opened(id, r) if v.w.opened.as_ref().is_some_and(|o| o.0 == id) => match r {
                Some((doc, img)) => {
                    v.w.tex = Some(ctx.load_texture("version-preview", img, TextureOptions::LINEAR));
                    v.w.opened = Some((id.clone(), Some(doc)));
                    v.w.shown = Some((id, 0));
                }
                None => v.w.opened = Some((id, None)),
            },
            Made::Frame(id, f, Some(img)) if v.w.opened.as_ref().is_some_and(|o| o.0 == id) => {
                v.w.tex = Some(ctx.load_texture("version-preview", img, TextureOptions::LINEAR));
                v.w.shown = Some((id, f));
            }
            _ => {}
        }
    }
    // A frame wanted that is not the one shown.
    if let (Some((id, Some(doc))), Some(shown)) = (v.w.opened.clone(), v.w.shown.clone()) {
        let want = (id.clone(), v.w.frame);
        if shown != want && v.w.asked.as_ref() != Some(&want) {
            v.w.asked = Some(want);
            let tx = {
                let (tx, rx) = channel();
                v.w.rx = Some(rx);
                tx
            };
            let (wake, f) = (ctx.clone(), v.w.frame);
            std::thread::spawn(move || {
                let _ = tx.send(Made::Frame(id, f, render(&doc.0, &doc.1, f as f64, 420.0)));
                wake.request_repaint();
            });
        }
    }
    // The little pictures in the list.
    for it in &v.w.items {
        if !v.w.thumbs.contains_key(&it.id) {
            let t = it.thumb.as_deref().and_then(crate::app::files::b64::data_url_bytes).and_then(|b| decode_png(&b)).map(|img| ctx.load_texture(format!("version-{}", it.id), img, TextureOptions::LINEAR));
            v.w.thumbs.insert(it.id.clone(), t);
        }
    }
    let (pal, look) = (shell.palette().clone(), shell.look());
    if v.w.quill.is_none() {
        v.w.quill = Some(crate::app::files::quill::Quill::new());
    }
    if let Some(q) = v.w.quill.as_mut() {
        q.ensure(ctx);
    }
    ui::raise(ctx, "versions");
    if ui::backdrop(ctx, &pal, "versions") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        v.list_open.set(false);
        return;
    }
    #[derive(PartialEq)]
    enum Do {
        None,
        Close,
        SaveNow,
        Pick(String),
        BringBack,
        Copy,
        Name,
        Keep(String),
        Delete,
    }
    let mut act = Do::None;
    let show_quill = shell.prefs.show_quill;
    let now = Versions::now();
    let (tz, clock) = (v.tz.clone(), v.clock);
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    let w = &mut v.w;
    ui::window(ctx, &mut cx, "versions", 760.0, false, |u, cx| {
        let (pal, look) = (cx.pal.clone(), cx.look);
        let m = look.metrics();
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 16, bottom: 4 }).show(u, |u| {
            u.set_width(720.0);
            ui::words(u, "Versions", 800, 18.0, pal.text, look, 720.0);
        });
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 8, bottom: 12 }).show(u, |u| {
            u.set_width(720.0);
            if w.items.is_empty() {
                // Quill, and the words under him, in the middle (`QuillEmpty`); plain words with him off.
                let text = "No versions of this drawing yet. Frameling keeps one every 10 minutes while you work and each time you save. Press Save a version now to keep one with a name.";
                let q = if show_quill { w.quill.as_ref() } else { None };
                let width = 460.0;
                let mut job = egui::text::LayoutJob::simple(text.to_string(), font(look, 400, m.fs), pal.muted, width - 16.0);
                job.halign = egui::Align::Center;
                let galley = u.painter().layout_job(job);
                let side = q.map_or(0.0, |q| q.drawn(64.0));
                let (r, _) = u.allocate_exact_size(vec2(720.0, 24.0 + if q.is_some() { side + 8.0 } else { 0.0 } + galley.size().y + 24.0), Sense::hover());
                let mut y = r.top() + 24.0;
                if let Some(q) = q {
                    q.paint(u.painter(), pos2(r.center().x - side / 2.0, y), &[crate::app::mascot::timing::Beat::new("idle")], 64.0);
                    y += side + 8.0;
                }
                u.painter().galley(pos2(r.center().x, y), galley, Color32::PLACEHOLDER);
                u.ctx().request_repaint_after(std::time::Duration::from_millis(150));
                return;
            }
            let height = (ctx.content_rect().height() - 300.0).clamp(280.0, 520.0);
            u.horizontal_top(|u| {
                u.spacing_mut().item_spacing = vec2(0.0, 0.0);
                egui::ScrollArea::vertical().id_salt("versions-list").max_height(height).auto_shrink([false, false]).show(u, |u| {
                    u.set_width(250.0);
                    for it in w.items.clone() {
                        let picked = w.pick.as_deref() == Some(it.id.as_str());
                        let (r, resp) = u.allocate_exact_size(vec2(246.0, 58.0), Sense::click());
                        if picked {
                            u.painter().rect_filled(r, cr(m.radius_small), ui::dim(pal.accent, 0.14).blend_over(pal.panel));
                        } else if resp.hovered() {
                            u.painter().rect_filled(r, cr(m.radius_small), pal.raised);
                        }
                        let mut cell = u.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(r.left() + 6.0, r.top() + 6.0), vec2(56.0, 46.0))));
                        thumb_box(&mut cell, cx, vec2(56.0, 46.0), w.thumbs.get(&it.id).and_then(|t| t.as_ref()));
                        let tx = r.left() + 6.0 + 56.0 + 10.0;
                        let name = u.painter().layout(version_label(&it), font(look, if it.name.is_some() { 800 } else { 600 }, m.fs), if it.name.is_some() { pal.accent } else { pal.text }, 170.0);
                        let when = u.painter().layout(time_ago(it.taken_at, now, &tz, clock), font(look, 400, m.fs_small), pal.muted, 170.0);
                        let total = name.size().y + when.size().y;
                        let y = r.center().y - total / 2.0;
                        let nh = name.size().y;
                        u.painter().galley(pos2(tx, y), name, Color32::PLACEHOLDER);
                        u.painter().galley(pos2(tx, y + nh), when, Color32::PLACEHOLDER);
                        if resp.clicked() {
                            act = Do::Pick(it.id.clone());
                        }
                    }
                });
                u.add_space(14.0);
                let Some(item) = w.pick.as_ref().and_then(|p| w.items.iter().find(|x| &x.id == p)).cloned() else { return };
                u.vertical(|u| {
                    u.set_width(456.0);
                    // The picture, and the slider to look through the frames.
                    let (r, _) = u.allocate_exact_size(vec2(456.0, 270.0), Sense::hover());
                    u.painter().rect_filled(r, cr(m.radius_small), pal.raised);
                    match (&w.opened, &w.tex) {
                        (Some((_, None)), _) if w.shown.is_none() => {
                            u.painter().text(r.center(), egui::Align2::CENTER_CENTER, "This version's file is missing, so it can't be shown.", font(look, 400, m.fs), pal.muted);
                        }
                        (_, Some(t)) => {
                            let ts = t.size_vec2();
                            let k = (r.width() / ts.x).min(r.height() / ts.y);
                            u.painter().image(t.id(), Rect::from_center_size(r.center(), ts * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        _ => {
                            u.painter().text(r.center(), egui::Align2::CENTER_CENTER, "Loading...", font(look, 400, m.fs), pal.muted);
                        }
                    }
                    let length = w.opened.as_ref().and_then(|o| o.1.as_ref()).map(|d| d.0.get("length").and_then(Value::as_f64).unwrap_or(1.0) as usize).unwrap_or(1);
                    if length > 1 {
                        ui::gap(u, 6.0);
                        u.horizontal(|u| {
                            ui::words(u, "Frame", 400, m.fs_small, pal.muted, look, 60.0);
                            let mut f = w.frame as f64 + 1.0;
                            u.spacing_mut().slider_width = 300.0;
                            if u.add(egui::Slider::new(&mut f, 1.0..=length as f64).show_value(false).integer()).changed() {
                                w.frame = (f.round() as usize).clamp(1, length) - 1;
                            }
                            ui::words(u, &format!("{} of {length}", w.frame + 1), 400, m.fs_small, pal.muted, look, 80.0);
                        });
                    }
                    ui::gap(u, 8.0);
                    if let Some(typed) = &mut w.naming {
                        let id = item.id.clone();
                        let r = ui::input(u, cx, Id::unique("version-rename"), typed, 456.0, "Name this version");
                        if !r.has_focus() && !r.lost_focus() && typed.is_empty() {
                            r.request_focus();
                        }
                        ui::gap(u, 6.0);
                        let _ = id;
                        let enter = r.lost_focus() && u.input(|i| i.key_pressed(Key::Enter));
                        if ui::io_btn(u, cx, Id::unique("version-keep-name"), "Keep name", true, false) || enter {
                            act = Do::Keep(typed.clone());
                        }
                    } else {
                        ui::words(u, &version_label(&item), 700, m.fs, pal.text, look, 456.0);
                        let more = format!(
                            "{}{}, {}{}",
                            time_ago(item.taken_at, now, &tz, clock),
                            item.frames.filter(|f| *f > 0.0).map(|f| format!(", {} frame{}", f, if f == 1.0 { "" } else { "s" })).unwrap_or_default(),
                            size_text(item.size),
                            if item.name.is_some() { ", kept until you delete it" } else { "" }
                        );
                        ui::words(u, &more, 400, m.fs_small, pal.muted, look, 456.0);
                    }
                    ui::gap(u, 8.0);
                    u.horizontal(|u| {
                        u.spacing_mut().item_spacing = vec2(8.0, 0.0);
                        if ui::io_btn(u, cx, Id::unique("version-back"), "Bring this back", true, true) {
                            act = Do::BringBack;
                        }
                        if ui::io_btn(u, cx, Id::unique("version-copy"), "Open as a copy", false, false) {
                            act = Do::Copy;
                        }
                        if ui::io_btn(u, cx, Id::unique("version-name-it"), if item.name.is_some() { "Rename" } else { "Name it" }, false, false) {
                            act = Do::Name;
                        }
                        if ui::io_btn(u, cx, Id::unique("version-delete"), "Delete", false, false) {
                            act = Do::Delete;
                        }
                    });
                });
            });
        });
        ui::line(u, &pal, 760.0);
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 12, bottom: 16 }).show(u, |u| {
            u.set_width(720.0);
            ui::right_aligned(u, 720.0, m.control_h, |u| {
                if ui::io_btn(u, cx, Id::unique("versions-close"), "Close", true, w.items.is_empty()) {
                    act = Do::Close;
                }
                u.add_space(8.0);
                if ui::io_btn(u, cx, Id::unique("versions-save-now"), "Save a version now", false, false) {
                    act = Do::SaveNow;
                }
                u.add_space(12.0);
                u.allocate_ui_with_layout(vec2(380.0, m.control_h), egui::Layout::left_to_right(egui::Align::Center), |u| {
                    ui::words(u, "Named versions stay until you delete them. Automatic ones are tidied away after 2 weeks.", 400, m.fs_small, pal.muted, look, 380.0);
                });
            });
        });
    });
    let picked = v.w.pick.as_ref().and_then(|p| v.w.items.iter().find(|x| &x.id == p)).cloned();
    match act {
        Do::None => {}
        Do::Close => v.list_open.set(false),
        Do::SaveNow => v.save_open.set(true),
        Do::Pick(id) => {
            if v.w.pick.as_deref() != Some(id.as_str()) {
                v.w.pick = Some(id.clone());
                v.w.naming = None;
                if let Some(item) = v.w.items.iter().find(|x| x.id == id).cloned() {
                    start_open(v, ctx, &item);
                }
            }
        }
        Do::BringBack => {
            if let Some(p) = picked {
                v.list_open.set(false);
                v.restore(p, None);
            }
        }
        Do::Copy => {
            if let Some(p) = picked {
                v.list_open.set(false);
                v.restore(p, Some(How::Copy));
            }
        }
        Do::Name => v.w.naming = picked.map(|p| p.name.unwrap_or_default()),
        Do::Keep(name) => {
            if let (Some(p), Some(lib)) = (picked, v.lib.as_ref()) {
                lib.rename(&p, &name);
                v.changed += 1;
            }
            v.w.naming = None;
        }
        Do::Delete => {
            if let (Some(p), Some(lib)) = (picked, v.lib.as_ref()) {
                lib.delete(&p);
                v.w.thumbs.remove(&p.id);
                v.changed += 1;
            }
        }
    }
}

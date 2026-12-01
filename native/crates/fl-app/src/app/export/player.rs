//! "Play all artboards in order" (`src/artboards/player.tsx`): the artboards one after another, like the shots of a film, in a window of
//! their own. The picture is the size the joined export would use (the first shot's, or the largest); a shot of another size gets bars or
//! is cropped (Fit or Fill). Each shot plays at its own speed (`fl_doc::boards::rates`). Nothing in the document changes.
//!
//! The picture is drawn from the joined film (`fl_doc::boards::join`), which is what the export makes, so what plays here is what comes out.

use super::dialog::{pills, Pill};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{vec2, Context, Id, Key, Modifiers, Sense, TextureHandle, TextureOptions};
use fl_doc::boards::fit::{FitMode, PictureSize};
use fl_doc::boards::join::{join_shots, JoinOptions};
use fl_doc::boards::rates::{film_seconds, frame_at_seconds, rate_words, seconds_at, Timed};
use fl_doc::boards::{artboard_doc, artboards_of, shot_at};
use fl_doc::choices::Choices;
use fl_doc::jv::{f_or, s_or_empty};
use fl_doc::store::Store;
use fl_format::load::Blobs;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

struct Shot {
    name: String,
    length: f64,
    fps: f64,
    size: (f64, f64),
}

struct Film {
    shots: Vec<Shot>,
    starts: Vec<f64>,
    length: f64,
    timed: Vec<Timed>,
    total: f64,
    /// The joined film the picture is drawn from, and what it was made with (so a change of Fit or size builds it again).
    doc: Value,
    key: (String, String),
}

pub struct Player {
    film: Film,
    blobs: Blobs,
    frame: f64,
    playing: bool,
    looped: bool,
    /// The film's seconds where the clock started, and when (egui time).
    from: f64,
    t0: f64,
    tex: Option<(f64, (String, String), TextureHandle)>,
    pixel: bool,
}

fn options(c: &Choices) -> (JoinOptions, (String, String)) {
    let fit = c.current_choice("artboards.fit").unwrap_or_default();
    let pic = c.current_choice("artboards.pictureSize").unwrap_or_default();
    let opts = JoinOptions { fit: FitMode::from_word(&fit), picture: (PictureSize::from_word(&pic), None), bar_choice: c.current_choice("artboards.barColor").unwrap_or_else(|| "background".into()), ..Default::default() };
    (opts, (fit, pic))
}

fn film(root: &Value, c: &Choices) -> Result<Film, String> {
    let list = artboards_of(root);
    let ids: Vec<String> = list.iter().map(|a| s_or_empty(a, "id").to_string()).collect();
    let (opts, key) = options(c);
    let joined = join_shots(root, &ids, &opts)?;
    let shots: Vec<Shot> = list
        .iter()
        .map(|a| {
            let d = artboard_doc(root, s_or_empty(a, "id"));
            Shot { name: s_or_empty(a, "name").to_string(), length: f_or(&d, "length", 1.0).max(1.0), fps: f_or(&d, "fps", 12.0).max(1.0), size: (f_or(&d, "width", 1.0), f_or(&d, "height", 1.0)) }
        })
        .collect();
    let mut starts = vec![];
    let mut at = 0.0;
    for s in &shots {
        starts.push(at);
        at += s.length;
    }
    let timed: Vec<Timed> = shots.iter().map(|s| Timed { length: s.length, fps: s.fps }).collect();
    let total = film_seconds(&timed);
    Ok(Film { shots, starts, length: at.max(1.0), timed, total, doc: joined.doc, key })
}

impl Player {
    /// Opens on the drawing now in the store: the shots in list order, playing from the start.
    pub fn open(store: &Rc<RefCell<Store>>, choices: &Choices, now: f64) -> Result<Player, String> {
        let st = store.borrow();
        let f = film(st.doc(), choices)?;
        let pixel = fl_doc::jv::list(&f.doc, "layers").iter().any(|l| s_or_empty(l, "kind") == "pixel");
        Ok(Player { film: f, blobs: st.blobs.clone(), frame: 0.0, playing: true, looped: true, from: 0.0, t0: now, tex: None, pixel })
    }

    fn rebuild(&mut self, root: &Value, c: &Choices) {
        if let Ok(f) = film(root, c) {
            self.film = f;
            self.tex = None;
        }
    }

    fn texture(&mut self, ctx: &Context, w: f32, h: f32) -> Option<TextureHandle> {
        let key = (self.frame, self.film.key.clone());
        if let Some((f, k, t)) = &self.tex {
            if (*f, k) == (key.0, &key.1) && (t.size()[0] as f32 - w).abs() < 2.0 {
                return Some(t.clone());
            }
        }
        let (dw, dh) = (f_or(&self.film.doc, "width", 1.0).max(1.0), f_or(&self.film.doc, "height", 1.0).max(1.0));
        let ppp = ctx.pixels_per_point() as f64;
        let k = ((w as f64 * ppp) / dw).min((h as f64 * ppp) / dh);
        let scene = fl_render::build_scene_blobs(&self.film.doc, &self.blobs, self.frame, &fl_render::scene::RenderOptions::default(), &fl_render::scene::View::export(dw, dh, k));
        let img = fl_render::render_cpu(&scene, fl_render::CpuOptions::default()).ok()?;
        let color = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
        let tex = ctx.load_texture("shots-player", color, if self.pixel { TextureOptions::NEAREST } else { TextureOptions::LINEAR });
        self.tex = Some((self.frame, key.1, tex.clone()));
        Some(tex)
    }

    /// Draws the window and runs the clock. False once it is closed.
    pub fn show(&mut self, ctx: &Context, shell: &mut Shell, store: &Rc<RefCell<Store>>, choices: &Choices) -> bool {
        let mut open = true;
        // The clock runs in seconds, because a shot at 12 fps and one at 24 take different times for the same frames.
        let now = ctx.input(|i| i.time);
        if self.playing && self.film.total > 0.0 {
            let secs = self.from + (now - self.t0);
            if secs >= self.film.total && !self.looped {
                self.frame = self.film.length - 1.0;
                self.playing = false;
            } else {
                self.frame = frame_at_seconds(&self.film.timed, secs % self.film.total).min(self.film.length - 1.0);
                ctx.request_repaint();
            }
        }
        let (opts_now, key_now) = options(choices);
        let _ = opts_now;
        if key_now != self.film.key {
            let doc = store.borrow().doc().clone();
            self.rebuild(&doc, choices);
        }
        let pal = shell.palette().clone();
        let look = shell.look();
        let m = look.metrics();
        let width = (ctx.content_rect().width() - 48.0).clamp(420.0, 680.0);
        let inner = width - 40.0;
        let (shot, at) = shot_at(&self.film.starts, self.frame);
        let name = self.film.shots[shot].name.clone();
        let (length, fps) = (self.film.shots[shot].length, self.film.shots[shot].fps);
        let canvas_h = ((inner * 0.56).min(ctx.content_rect().height() - 330.0)).max(120.0);
        let tex = self.texture(ctx, inner, canvas_h);
        let mixed = {
            let first = self.film.shots[0].size;
            self.film.shots.iter().any(|s| s.size != first)
        };
        let mut jump = None;
        let mut toggle = false;
        let mut set: Vec<(&str, &str)> = vec![];
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        ui::raise(ctx, "shots-player");
        if ui::backdrop(ctx, &pal, "shots-player") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            open = false;
        }
        ui::window(ctx, &mut cx, "shots-player", width, false, |u, cx| {
            egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 16, bottom: 4 }).show(u, |u| {
                u.set_width(inner);
                ui::words(u, "Play all artboards in order", 800, 18.0, pal.text, look, inner);
            });
            egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 8, bottom: 12 }).show(u, |u| {
                u.set_width(inner);
                // The picture, centred in its box.
                let (r, _) = u.allocate_exact_size(vec2(inner, canvas_h), Sense::hover());
                u.painter().rect_filled(r, crate::app::prefs::widgets::cr(m.radius_small), pal.canvas_bg);
                if let Some(t) = &tex {
                    let s = t.size_vec2() / ctx.pixels_per_point();
                    let k = (r.width() / s.x).min(r.height() / s.y).min(1.0e3);
                    let shown = s * k;
                    u.painter().image(t.id(), egui::Rect::from_center_size(r.center(), shown), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                }
                ui::gap(u, 8.0);
                // The strip of shots: each as wide as it plays long, and pressing one goes there.
                let total_ms: f64 = self.film.shots.iter().map(|s| (1000.0 * s.length / s.fps).max(1.0)).sum();
                let (strip, _) = u.allocate_exact_size(vec2(inner, 28.0), Sense::hover());
                let mut x = strip.left();
                for (i, s) in self.film.shots.iter().enumerate() {
                    let w = ((1000.0 * s.length / s.fps).max(1.0) / total_ms) as f32 * inner;
                    let r = egui::Rect::from_min_size(egui::pos2(x, strip.top()), vec2((w - 3.0).max(8.0), strip.height()));
                    let resp = u.interact(r, Id::unique(("shot", i)), Sense::click()).on_hover_text(format!("{}: {} frame{} at {} fps", s.name, s.length, if s.length == 1.0 { "" } else { "s" }, s.fps));
                    let on = i == shot;
                    let bg = if on { pal.chosen_bg } else if resp.hovered() { pal.hover_bg } else { pal.panel_2 };
                    u.painter().rect_filled(r, crate::app::prefs::widgets::cr(m.radius_small), bg);
                    u.painter().rect_stroke(r, crate::app::prefs::widgets::cr(m.radius_small), egui::Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
                    let g = u.painter().layout(s.name.clone(), crate::app::shell::theme::font(look, 700, m.fs_small), if on { pal.chosen_fg } else { pal.text }, (r.width() - 10.0).max(1.0));
                    let gp = egui::pos2(r.left() + 6.0, r.center().y - g.size().y.min(r.height()) / 2.0);
                    u.painter().with_clip_rect(r).galley(gp, g, egui::Color32::PLACEHOLDER);
                    if resp.clicked() {
                        jump = Some(i);
                    }
                    x += w;
                }
                ui::gap(u, 10.0);
                // How the picture looks: its size, and Fit or Fill when the shots are not all the same size.
                let size_now = choices.current_choice("artboards.pictureSize").unwrap_or_default();
                let items = [Pill::on("Size of the first shot"), Pill::on("Size of the largest shot")];
                if let Some(i) = pills(u, cx, "player-size", inner, &items, Some(usize::from(size_now == "largest"))) {
                    set.push(("artboards.pictureSize", if i == 1 { "largest" } else { "first" }));
                }
                if mixed {
                    let fit_now = choices.current_choice("artboards.fit").unwrap_or_default();
                    let items = [Pill::on("Fit (bars)"), Pill::on("Fill (crop)")];
                    if let Some(i) = pills(u, cx, "player-fit", inner, &items, Some(usize::from(fit_now == "fill"))) {
                        set.push(("artboards.fit", if i == 1 { "fill" } else { "bars" }));
                    }
                }
            });
            ui::line(u, &pal, width);
            egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 12, bottom: 16 }).show(u, |u| {
                u.set_width(inner);
                u.horizontal(|u| {
                    let said = format!("{}, frame {} of {}, {}", name, at as i64 + 1, length, rate_words(&[fps]));
                    ui::words(u, &said, 400, m.fs, pal.muted, look, inner - 200.0);
                    u.with_layout(egui::Layout::right_to_left(egui::Align::Center), |u| {
                        if ui::io_btn(u, cx, Id::unique("player-play"), if self.playing { "Pause" } else { "Play" }, true, true) {
                            toggle = true;
                        }
                        let mut l = self.looped;
                        if ui::tick(u, cx, Id::unique("player-loop"), &mut l, "Loop", 400, pal.text, m.fs) {
                            self.looped = l;
                        }
                    });
                });
            });
        });
        for (id, v) in set {
            choices.set_choice(id, Some(v));
        }
        if let Some(i) = jump {
            self.frame = self.film.starts[i];
            self.from = seconds_at(&self.film.timed, self.frame);
            self.t0 = now;
            self.playing = true;
        }
        if toggle {
            self.playing = !self.playing;
            if self.playing {
                let from = if self.frame >= self.film.length - 1.0 { 0.0 } else { self.frame };
                self.from = seconds_at(&self.film.timed, from);
                self.t0 = now;
            }
        }
        open
    }
}

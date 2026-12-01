//! The sound rows of the timeline (`src/audio/SoundRows.tsx`, `audio.css`): one row for each sound, pinned under the layers, with its
//! name, volume, mute and remove at the left and its waveform in the frames at the right. Drag a sound to line it up with your drawings,
//! press an empty bit of a sound row to move the playhead there, right-click a sound for its menu.

use std::rc::Rc;

use egui::{pos2, vec2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_audio::clips::clip_frames;
use fl_audio::ops;
use fl_audio::peaks::{column_peaks, display_gain, PEAKS_PER_SECOND};
use fl_doc::store::{Store, UiPatch};
use serde_json::Value;

use super::Sound;
use crate::app::shell::pointer::{self, Pointer};
use crate::app::shell::theme::Palette;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{layout_fit, with_alpha};
use crate::app::timeline::edit::menu::{self, Entry, Item, Menu};
use crate::app::timeline::name_box::{self, NameBox};
use crate::app::timeline::style::{mix, Env};

/// Height of one sound row, on the layer side and on the grid side (they match).
pub const SOUND_H: f32 = 36.0;

/// Where the sound strip sits in the timeline: the strip itself, and what the frames area beside it is doing.
#[derive(Clone, Copy)]
pub struct Geo {
    pub rect: Rect,
    pub side_w: f32,
    /// Points for one frame.
    pub cw: f32,
    /// How far the frames are scrolled, in points.
    pub scroll_x: f32,
    pub fps: f64,
    pub length: f64,
}

impl Geo {
    fn grid_left(&self) -> f32 {
        self.rect.left() + self.side_w
    }
    fn grid(&self) -> Rect {
        Rect::from_min_max(pos2(self.grid_left(), self.rect.top()), self.rect.right_bottom())
    }
    fn frame_at(&self, x: f32) -> f64 {
        (((x - self.grid_left() + self.scroll_x) / self.cw).floor() as f64).clamp(0.0, (self.length - 1.0).max(0.0))
    }
    fn x_of(&self, frame: f64) -> f32 {
        self.grid_left() + frame as f32 * self.cw - self.scroll_x
    }
}

/// How tall the strip is for this drawing: a row for each sound, nothing inside a symbol.
pub fn height(doc: &Value) -> f32 {
    if doc.get("editing").and_then(Value::as_array).is_some_and(|e| !e.is_empty()) {
        return 0.0;
    }
    doc.get("audio").and_then(Value::as_array).map_or(0, Vec::len) as f32 * SOUND_H
}

struct Drag {
    id: String,
    from_x: f32,
    start0: f64,
    moved: bool,
    /// Where it would land, in frames.
    start: f64,
}

struct Naming {
    id: String,
    text: String,
    first: bool,
}

pub struct Rows {
    sound: Rc<Sound>,
    /// The drawing and the number of sounds last seen, so growing the timeline happens once when a sound comes in, not every frame.
    seen: Option<(String, usize)>,
    /// How much taller the timeline needs to be, waiting for the window to do it.
    room: Option<f32>,
    drag: Option<Drag>,
    scrubbing: bool,
    volume: Option<String>,
    menu: Option<(Menu, bool)>,
    naming: Option<Naming>,
}

impl Rows {
    pub fn new(sound: Rc<Sound>) -> Rows {
        Rows { sound, seen: None, room: None, drag: None, scrubbing: false, volume: None, menu: None, naming: None }
    }

    /// Told each frame how tall the panel's body is: asks for room the first time a drawing's sounds don't fit.
    pub fn note(&mut self, doc: &Value, body_h: f32, layer_row_h: f32) {
        let sounds = doc.get("audio").and_then(Value::as_array).map_or(0, Vec::len);
        let id = doc.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        if height(doc) == 0.0 || self.seen.as_ref().is_some_and(|(i, n)| *i == id && *n == sounds) {
            return;
        }
        self.seen = Some((id, sounds));
        let layers = doc.get("layers").and_then(Value::as_array).map_or(0, Vec::len);
        self.room = super::room::room_for(sounds, layers, body_h, layer_row_h);
    }

    /// The room the timeline asked for, once.
    pub fn take_room(&mut self) -> Option<f32> {
        self.room.take()
    }

    pub fn show(&mut self, ui: &mut Ui, env: &mut Env, store: &mut Store, g: Geo) {
        let ctx = ui.ctx().clone();
        let pal = env.pal.clone();
        let clips: Vec<Value> = fl_doc::jv::list(store.doc(), "audio").to_vec();
        if clips.is_empty() || g.rect.height() < 1.0 {
            self.drag = None;
            self.menu = None;
            self.naming = None;
            return;
        }
        let picked = self.sound.picked.borrow().clone();
        let p = ui.painter_at(g.rect);
        p.rect_filled(g.rect, 0.0, pal.panel_2);
        p.rect_filled(Rect::from_min_size(g.rect.min, vec2(g.side_w, g.rect.height())), 0.0, pal.panel);
        p.line_segment([g.rect.left_top(), g.rect.right_top()], Stroke::new(1.0, pal.line));
        p.line_segment([pos2(g.grid_left() - 0.5, g.rect.top()), pos2(g.grid_left() - 0.5, g.rect.bottom())], Stroke::new(1.0, pal.line));

        let pos = ctx.input(|i| i.pointer.interact_pos());
        let (pressed, down, released) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released()));
        let free = self.menu.is_none() && self.naming.is_none();
        let mut scrub_to: Option<f64> = None;

        // ---- the pointer in the frames
        let grid = g.grid();
        let row_rect = |i: usize| Rect::from_min_size(pos2(g.rect.left(), g.rect.top() + i as f32 * SOUND_H), vec2(g.rect.width(), SOUND_H));
        let clip_box = |i: usize, c: &Value, start: f64| -> Rect {
            let frames = c.get("duration").and_then(Value::as_f64).map_or_else(|| clip_frames(None, g.fps), |d| d * g.fps);
            let x0 = g.x_of(start);
            let row = row_rect(i);
            Rect::from_min_max(pos2(x0, row.top() + 4.0), pos2(x0 + (frames as f32 * g.cw).max(4.0), row.bottom() - 4.0))
        };
        let hit_clip = |pt: Pos2, drag: &Option<Drag>| -> Option<usize> {
            if !grid.contains(pt) {
                return None;
            }
            clips.iter().enumerate().rev().find(|(i, c)| {
                let start = drag.as_ref().filter(|d| d.moved && c["id"].as_str() == Some(d.id.as_str())).map_or(c["start"].as_f64().unwrap_or(0.0), |d| d.start);
                clip_box(*i, c, start).contains(pt)
            }).map(|(i, _)| i)
        };
        let hover_clip = pos.filter(|_| free && self.drag.is_none()).and_then(|pt| hit_clip(pt, &None));
        if pressed && free {
            if let Some(pt) = pos.filter(|pt| g.rect.contains(*pt) && pt.x >= g.grid_left()) {
                match hit_clip(pt, &None) {
                    Some(i) => {
                        let c = &clips[i];
                        let id = c["id"].as_str().unwrap_or("").to_string();
                        *self.sound.picked.borrow_mut() = Some(id.clone());
                        self.drag = Some(Drag { id, from_x: pt.x, start0: c["start"].as_f64().unwrap_or(0.0), moved: false, start: c["start"].as_f64().unwrap_or(0.0) });
                    }
                    None => {
                        // Empty space in a sound row works like the layers: it moves the playhead.
                        self.scrubbing = true;
                        scrub_to = Some(g.frame_at(pt.x));
                    }
                }
            }
        } else if down {
            if let (Some(d), Some(pt)) = (self.drag.as_mut(), pos) {
                let dx = pt.x - d.from_x;
                if d.moved || dx.abs() >= 3.0 {
                    d.moved = true;
                    d.start = d.start0 + (dx / g.cw).round() as f64;
                }
            } else if self.scrubbing {
                if let Some(pt) = pos {
                    scrub_to = Some(g.frame_at(pt.x));
                }
            }
        }
        if released || (!down && !pressed) {
            if let Some(d) = self.drag.take() {
                if d.moved && d.start != d.start0 {
                    ops::move_clip(store, &d.id, d.start);
                }
            }
            self.scrubbing = false;
            self.volume = None;
        }
        if let Some(fr) = scrub_to {
            if store.ui().frame != fr {
                store.set_ui(UiPatch { frame: Some(fr), ..Default::default() });
            }
        }

        // ---- the right click
        if free {
            if let Some(pt) = pos.filter(|pt| g.rect.contains(*pt)) {
                if ctx.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary)) {
                    let hit = if pt.x >= g.grid_left() { hit_clip(pt, &None) } else { (0..clips.len()).find(|i| row_rect(*i).contains(pt)) };
                    if let Some(i) = hit {
                        let id = clips[i]["id"].as_str().unwrap_or("").to_string();
                        *self.sound.picked.borrow_mut() = Some(id);
                        self.menu = Some((self.clip_menu(&clips[i], pt), true));
                    }
                }
            }
        }

        // ---- the rows
        for (i, c) in clips.iter().enumerate() {
            let id = c["id"].as_str().unwrap_or("");
            let row = row_rect(i);
            let is_picked = picked.as_deref() == Some(id);
            let muted = c.get("muted").and_then(Value::as_bool) == Some(true);
            p.line_segment([row.left_bottom() - vec2(0.0, 0.5), row.right_bottom() - vec2(0.0, 0.5)], Stroke::new(1.0, pal.line_soft));
            // The layer side.
            self.side_row(ui, env, &pal, store, c, row, g, is_picked, muted, pos, down, pressed);
            // The frames.
            let dragged = self.drag.as_ref().filter(|d| d.moved && d.id == id);
            let start = dragged.map_or(c["start"].as_f64().unwrap_or(0.0), |d| d.start);
            let b = clip_box(i, c, start);
            let gp = ui.painter_at(grid.intersect(row));
            self.paint_clip(&gp, env, &pal, c, b, is_picked || hover_clip == Some(i) || dragged.is_some(), muted, dragged.is_some(), g);
            if hover_clip == Some(i) && self.drag.is_none() && free {
                let name = c["name"].as_str().unwrap_or("Sound");
                ui.interact(b.intersect(grid), ui.scope_id().with(("snd-clip", id)), Sense::hover()).tip(format!("{name}: drag to line it up with your drawings. Starts on frame {}.", fl_geom::js::num_to_string(start + 1.0)));
                pointer::set(&ctx, Pointer::Grab);
            }
        }
        if self.drag.as_ref().is_some_and(|d| d.moved) {
            pointer::set(&ctx, Pointer::Grabbing);
        }
        // The playhead down through the rows.
        {
            let gp = ui.painter_at(grid);
            let x = g.x_of(store.ui().frame);
            gp.rect_filled(Rect::from_min_max(pos2(x, g.rect.top()), pos2(x + g.cw, g.rect.bottom())), 0.0, with_alpha(pal.playhead, 0.13));
            gp.rect_filled(Rect::from_min_max(pos2(x + g.cw / 2.0 - 1.0, g.rect.top()), pos2(x + g.cw / 2.0 + 1.0, g.rect.bottom())), 1.0, pal.playhead);
        }

        // ---- the menu and the name box
        let hub = self.sound.hub.clone();
        if let Some((m, fresh)) = self.menu.as_mut() {
            let was_fresh = std::mem::replace(fresh, false);
            match menu::show(&ctx, env.pal, env.look, m) {
                menu::Outcome::Open => {}
                menu::Outcome::Live(_) => {}
                menu::Outcome::Close => {
                    if !was_fresh {
                        self.menu = None;
                    }
                }
                menu::Outcome::Picked(run) => {
                    self.menu = None;
                    if let Some(run) = run {
                        run(store, &hub);
                        hub.run_pending(store);
                    }
                }
            }
        }
        if let Some(n) = self.naming.as_mut() {
            let Some(i) = clips.iter().position(|c| c["id"].as_str() == Some(n.id.as_str())) else {
                self.naming = None;
                return;
            };
            let row = row_rect(i);
            let r = Rect::from_min_max(pos2(row.left() + 34.0, row.top() + 6.0), pos2(row.left() + g.side_w - 4.0 - 52.0 - 52.0, row.bottom() - 6.0));
            let first = std::mem::replace(&mut n.first, false);
            match name_box::show(ui, env, r, &mut n.text, first) {
                NameBox::Open => {}
                NameBox::Keep => {
                    let (id, text) = (n.id.clone(), n.text.clone());
                    self.naming = None;
                    ops::rename_clip(store, &id, &text);
                }
                NameBox::Cancel => self.naming = None,
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn side_row(&mut self, ui: &mut Ui, env: &mut Env, pal: &Palette, store: &mut Store, c: &Value, row: Rect, g: Geo, picked: bool, muted: bool, pos: Option<Pos2>, down: bool, pressed: bool) {
        let id = c["id"].as_str().unwrap_or("").to_string();
        let side = Rect::from_min_size(row.min, vec2(g.side_w, SOUND_H));
        let p = ui.painter_at(side);
        let hover = pos.is_some_and(|pt| side.contains(pt)) && self.menu.is_none();
        if picked || hover {
            p.rect_filled(side, 0.0, pal.hover_bg);
        }
        if picked {
            p.rect_filled(Rect::from_min_size(side.min, vec2(3.0, SOUND_H)), 0.0, pal.grape);
        }
        let rad = CornerRadius::same(env.radius().round() as u8);
        // The kind mark.
        let kind = Rect::from_center_size(pos2(side.left() + 8.0 + 10.0, side.center().y), vec2(20.0, 20.0));
        p.rect_filled(kind, rad, with_alpha(pal.grape, 0.3));
        env.icon(&p, "sound", kind.center(), 14.0, pal.text);
        // The buttons, from the right: remove, mute, then the volume.
        let trash = Rect::from_center_size(pos2(side.right() - 4.0 - 11.0, side.center().y), vec2(22.0, 22.0));
        let mute = Rect::from_center_size(pos2(trash.left() - 4.0 - 11.0, side.center().y), vec2(22.0, 22.0));
        let vol = Rect::from_center_size(pos2(mute.left() - 4.0 - 26.0, side.center().y), vec2(52.0, 12.0));
        let name_w = (vol.left() - 4.0 - (kind.right() + 6.0)).max(10.0);
        // The name.
        let name = c["name"].as_str().unwrap_or("Sound");
        if self.naming.as_ref().is_none_or(|n| n.id != id) {
            let ink = if muted { pal.faint } else { pal.text };
            let g1 = layout_fit(&p, name, env.font(500, env.small() + 1.0), ink, name_w, false);
            let at = pos2(kind.right() + 6.0, side.center().y - g1.size().y / 2.0);
            p.galley(at, g1.clone(), Color32::PLACEHOLDER);
            if muted {
                p.line_segment([pos2(at.x, side.center().y), pos2(at.x + g1.size().x, side.center().y)], Stroke::new(1.0, pal.faint));
            }
        }
        let name_rect = Rect::from_min_max(pos2(kind.right() + 6.0, side.top()), pos2(vol.left() - 4.0, side.bottom()));
        // The volume.
        let v = c.get("volume").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.0, 1.0);
        let pct = (v * 100.0).round() as i64;
        let track = Rect::from_center_size(vol.center(), vec2(vol.width(), 4.0));
        p.rect_filled(track, 2.0, if muted { pal.line_soft } else { pal.line });
        p.rect_filled(Rect::from_min_size(track.min, vec2(track.width() * v as f32, 4.0)), 2.0, if muted { pal.faint } else { pal.grape });
        p.circle_filled(pos2(track.left() + track.width() * v as f32, track.center().y), 5.5, if muted { pal.faint } else { pal.grape });
        let vol_hit = vol.expand2(vec2(4.0, 6.0));
        if pressed && !muted && self.menu.is_none() && self.naming.is_none() && pos.is_some_and(|pt| vol_hit.contains(pt)) {
            self.volume = Some(id.clone());
            *self.sound.picked.borrow_mut() = Some(id.clone());
        }
        if self.volume.as_deref() == Some(id.as_str()) && down {
            if let Some(pt) = pos {
                let nv = (((pt.x - vol.left()) / vol.width()).clamp(0.0, 1.0) as f64 * 100.0).round() / 100.0;
                if (nv - v).abs() > 1e-9 {
                    ops::set_volume(store, &id, nv);
                }
            }
        }
        ui.interact(vol_hit, ui.scope_id().with(("snd-vol", &id)), Sense::hover()).tip(format!("Volume: {pct}%"));
        // Mute and remove.
        for (r, glyph, tip, kind_) in [(mute, if muted { "sound-off" } else { "sound" }, if muted { "Turn the sound back on" } else { "Mute this sound" }, 0), (trash, "trash", "Remove this sound from the animation", 1)] {
            let resp = ui.interact(r, ui.scope_id().with(("snd-btn", &id, kind_)), Sense::click());
            let resp = resp.tip(tip);
            pointer::hand(&resp);
            if resp.hovered() {
                p.rect_filled(r, rad, pal.hover_bg);
            }
            let ink = if kind_ == 0 && muted { pal.rose } else { pal.text };
            env.icon(&p, glyph, r.center(), 15.0, ink);
            if resp.clicked() && self.menu.is_none() {
                *self.sound.picked.borrow_mut() = Some(id.clone());
                if kind_ == 0 {
                    ops::set_muted(store, &id, !muted);
                } else {
                    ops::remove_clip(store, &id);
                }
            }
        }
        // Press the row to pick it; double-click the name to rename it.
        let resp = ui.interact(name_rect, ui.scope_id().with(("snd-name", &id)), Sense::click());
        let resp = resp.tip(format!("{name}. Double-click to rename."));
        if resp.clicked() {
            *self.sound.picked.borrow_mut() = Some(id.clone());
        }
        if resp.double_clicked() && self.naming.is_none() {
            self.naming = Some(Naming { id: id.clone(), text: name.to_string(), first: true });
        }
        let pick = ui.interact(Rect::from_min_max(side.min, pos2(side.left() + 30.0, side.bottom())), ui.scope_id().with(("snd-pick", &id)), Sense::click());
        if pick.clicked() {
            *self.sound.picked.borrow_mut() = Some(id.clone());
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_clip(&self, p: &egui::Painter, env: &mut Env, pal: &Palette, c: &Value, b: Rect, lit: bool, muted: bool, dragging: bool, g: Geo) {
        let rad = CornerRadius::same(env.radius().round() as u8);
        let alpha = if muted { 0.45 } else if dragging { 0.85 } else { 1.0 };
        let fade = |col: Color32| Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), (col.a() as f32 * alpha) as u8);
        p.rect_filled(b, rad, fade(mix(pal.grape, pal.panel_2, 0.16)));
        let ink = mix(pal.grape, pal.text, 0.85);
        let sound = Sound::key_of(c).and_then(|k| self.sound.bank.ready(&k));
        let Some(s) = sound else {
            let g1 = p.layout_no_wrap("Getting the sound ready...".to_string(), env.font(400, env.small() + 1.0), pal.muted);
            p.galley(pos2(b.left().max(g.grid_left()) + 8.0, b.center().y - g1.size().y / 2.0), g1, Color32::PLACEHOLDER);
            p.rect_stroke(b, rad, Stroke::new(1.0, with_alpha(pal.grape, 0.45 * alpha)), StrokeKind::Inside);
            return;
        };
        // The waveform, only for the columns on screen: a bar for each point across, as tall as the loudest slice in it.
        let h = b.height() - 4.0 + 0.0;
        let (vis_l, vis_r) = (b.left().max(g.grid_left()), b.right().min(g.rect.right()));
        let w = (vis_r - vis_l).floor().max(0.0) as usize;
        if w > 0 {
            let sec_per_px = 1.0 / (g.cw as f64 * g.fps);
            let t0 = (vis_l - b.left()) as f64 * sec_per_px;
            let cols = column_peaks(&s.peaks, t0, sec_per_px, w, PEAKS_PER_SECOND);
            let gain = display_gain(&s.peaks) as f32;
            let mid = b.center().y;
            let col = fade(ink);
            for (x, v) in cols.iter().enumerate() {
                let bar = (v * gain).min(1.0) * (h - 4.0);
                let bar = bar.max(1.0);
                let xx = vis_l + x as f32;
                p.rect_filled(Rect::from_min_max(pos2(xx, mid - bar / 2.0), pos2(xx + 1.0, mid + bar / 2.0)), 0.0, col);
            }
        }
        let (width, colr) = if lit { (2.0, pal.grape) } else { (1.0, with_alpha(pal.grape, 0.45)) };
        p.rect_stroke(b, rad, Stroke::new(width, fade(colr)), StrokeKind::Inside);
    }

    fn clip_menu(&self, c: &Value, at: Pos2) -> Menu {
        let id = c["id"].as_str().unwrap_or("").to_string();
        let name = c["name"].as_str().unwrap_or("Sound").to_string();
        let muted = c.get("muted").and_then(Value::as_bool) == Some(true);
        let start0 = c["start"].as_f64().unwrap_or(0.0) == 0.0;
        let mut e: Vec<Entry> = vec![Entry::Heading(format!("Sound: {name}"))];
        let i = id.clone();
        e.push(Entry::Item(Item::new(if muted { "Turn the sound back on" } else { "Mute" }, move |st, _| ops::set_muted(st, &i, !muted))));
        let i = id.clone();
        e.push(Entry::Item(Item::new("Start at the playhead", move |st, _| {
            let at = st.ui().frame;
            ops::move_clip(st, &i, at);
        })));
        let i = id.clone();
        e.push(Entry::Item(Item::new("Start at the first frame", move |st, _| ops::move_clip(st, &i, 0.0)).enabled(!start0)));
        e.push(Entry::Sep);
        let (picked, i) = (self.sound.picked.clone(), id.clone());
        e.push(Entry::Item(Item::new("Lip sync with this sound...", move |_, hub| {
            *picked.borrow_mut() = Some(i.clone());
            hub.run_command("lipsync.auto");
        })));
        e.push(Entry::Sep);
        let i = id.clone();
        e.push(Entry::Item(Item::new("Remove sound", move |st, _| ops::remove_clip(st, &i)).danger()));
        Menu { at, entries: e }
    }
}

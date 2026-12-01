//! The controls along the top (`Header.tsx`): playback, the frame counter, the speed, the play range and light table chips, the
//! drawing and hold buttons, onion skin, and the zoom. Narrow, it drops the words beside icons and then folds the rarest buttons
//! into a "more" menu, in the order `header_fold` says, only as far as the real width needs.

use super::geometry::seconds;
use super::header_fold::*;
use super::state::{cw_to_slider, slider_to_cw};
use super::style::*;
use crate::app::canvas::playback::{in_out_range, play_range};
use crate::app::shell::widgets::with_alpha;
use crate::app::shell::pointer::PointerExt;
use crate::app::shell::tip::TipExt;
use egui::{pos2, vec2, Align2, Color32, Painter, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::jv::{f, list, s, s_or_empty};
use fl_doc::store::Store;
use serde_json::Value;

/// A button: where it is, what is on it, and what it runs.
#[derive(Clone)]
pub struct Btn {
    pub id: String,
    pub rect: Rect,
    pub icon: Option<&'static str>,
    pub text: Option<String>,
    /// The command it runs (through the shell, so a greyed one says why).
    pub cmd: Option<&'static str>,
    pub tip: String,
    pub on: bool,
    /// Small (22 px, the zoom and look buttons).
    pub mini: bool,
    /// A pill (the play button).
    pub pill: bool,
    /// Drawn with a border (the buttons over the layer list).
    pub bordered: bool,
}

pub fn text_w(p: &Painter, env: &Env, text: &str, weight: u16, size: f32) -> f32 {
    p.layout_no_wrap(text.to_string(), env.font(weight, size), Color32::WHITE).size().x
}

/// A button's width: icon, gap and text, padding 8 and a 1 px border either side.
fn btn_w(p: &Painter, env: &Env, icon: bool, text: Option<&str>, pad: f32) -> f32 {
    let inner = (if icon { 16.0 } else { 0.0 }) + text.map_or(0.0, |t| text_w(p, env, t, 400, env.small()) + if icon { 5.0 } else { 0.0 });
    (inner + 2.0 * pad + 2.0).max(28.0)
}

/// What the width of the panel changes (the container queries in `timeline.css`).
#[derive(Clone, Copy)]
pub struct Bp {
    pub w: f32,
}

impl Bp {
    pub fn gap(self) -> f32 {
        if self.w <= 860.0 { 4.0 } else if self.w <= 1040.0 { 6.0 } else { 10.0 }
    }
    pub fn pad(self) -> f32 {
        if self.w <= 1040.0 { 6.0 } else { 8.0 }
    }
    /// The time under the frame number, the word "fps" and the word "for" in "Hold for".
    pub fn roomy(self) -> bool {
        self.w > 1040.0
    }
    pub fn seps(self) -> bool {
        self.w > 860.0
    }
    pub fn hold_buttons(self) -> bool {
        self.w > 1180.0
    }
    pub fn long_chip(self) -> bool {
        self.w > 1240.0
    }
    /// Side padding of the small buttons: 3 px, and 6 once the header is tight (`.tl-header .tl-btn`).
    pub fn mini_pad(self) -> f32 {
        if self.w <= 1040.0 { 6.0 } else { 3.0 }
    }
    /// A small button holding an icon of this size: 22 at least, with its padding and 1 px border.
    pub fn mini_w(self, icon: f32) -> f32 {
        (icon + 2.0 * self.mini_pad() + 2.0).max(22.0)
    }
    /// The small buttons in the light table chip keep 6 px of padding at every width.
    pub fn chip_btn_w(icon: f32) -> f32 {
        icon + 12.0 + 2.0
    }
    /// The light table's strength slider: gone when tight, shorter when narrow; the browser adds 2 px of margin either side.
    pub fn light_slider_w(self) -> f32 {
        if self.w <= 860.0 { 0.0 } else if self.w <= 1240.0 { 44.0 + 4.0 } else { 64.0 + 4.0 }
    }
    /// The zoom slider with its 2 px margin either side.
    pub fn zoom_slider_w(self) -> f32 {
        self.zoom_w() + 4.0
    }
    pub fn zoom_w(self) -> f32 {
        if self.w <= 960.0 { 40.0 } else if self.w <= 1040.0 { 48.0 } else if self.w <= 1180.0 { 64.0 } else { 90.0 }
    }
}

pub fn draw_btn(env: &mut Env, p: &Painter, b: &Btn, hover: bool, down: bool, disabled: bool) {
    let pal = env.pal;
    let mut r = b.rect;
    if down && !disabled {
        r = r.shrink(r.width().min(r.height()) * 0.025);
    }
    let radius = if b.pill { 999.0 } else { env.radius() };
    let (fill, ink) = if b.on { (pal.chosen_bg, pal.chosen_fg) } else if hover && !disabled { (pal.hover_bg, pal.text) } else if b.pill { (pal.panel_2, pal.text) } else { (Color32::TRANSPARENT, pal.text) };
    let alpha = if disabled { 0.4 } else { 1.0 };
    p.rect_filled(r, radius, with_alpha(fill, alpha));
    if b.pill {
        p.rect_stroke(r, radius, Stroke::new(1.0, with_alpha(pal.line, alpha)), StrokeKind::Inside);
    } else if b.bordered {
        p.rect_stroke(r, radius, Stroke::new(1.0, with_alpha(pal.line, alpha)), StrokeKind::Inside);
    }
    let ink = with_alpha(ink, alpha);
    let size = if b.id == "clean" { 16.0 } else if b.mini { 14.0 } else if b.pill { 18.0 } else if b.bordered { 15.0 } else { 16.0 };
    match (b.icon, &b.text) {
        (Some(i), None) => env.icon(p, i, r.center(), size, ink),
        (None, Some(t)) => {
            p.text(r.center(), Align2::CENTER_CENTER, t, env.font(if b.id.starts_with("hold") && t.len() == 1 { 700 } else { 400 }, env.small()), ink);
        }
        (Some(i), Some(t)) => {
            let g = p.layout_no_wrap(t.clone(), env.font(400, env.small()), ink);
            let total = size + 5.0 + g.size().x;
            let x = r.center().x - total / 2.0;
            env.icon(p, i, pos2(x + size / 2.0, r.center().y), size, ink);
            p.galley(pos2(x + size + 5.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        }
        _ => {}
    }
}

/// What the header found out from the person this frame.
#[derive(Default)]
pub struct HeaderOut {
    pub zoom_to: Option<f64>,
    pub fit: bool,
    pub toggle_clean: bool,
    pub open_onion: Option<egui::Pos2>,
    pub open_hold: Option<egui::Pos2>,
    pub open_more: Option<egui::Pos2>,
    pub clear_range: bool,
    /// The light table chip: go to its frame, or set how strongly it shows.
    pub go_to: Option<f64>,
    pub light_opacity: Option<f64>,
}

/// The header's own memory between frames.
#[derive(Default)]
pub struct HeaderState {
    pub level: i32,
    /// The widest width the header has needed, for the tests.
    pub needed: f32,
}

pub struct Plan {
    items: Vec<Placed>,
    folded: &'static [&'static str],
}

impl Plan {
    /// What each part is called and how wide it is, in order, a group (the playback buttons, the drawing buttons) as one part the
    /// way the page has it (for the tests and the log).
    pub fn parts(&self) -> Vec<(String, f32)> {
        let mut out: Vec<(String, f32)> = Vec::new();
        let mut last_grp = 0;
        for i in &self.items {
            if i.grp != 0 && i.grp == last_grp {
                out.last_mut().unwrap().1 += 2.0 + i.w;
            } else {
                out.push((match i.grp { 1 => "playback".to_string(), 2 => "edit".to_string(), _ => i.kind.name() }, i.w));
            }
            last_grp = i.grp;
        }
        out
    }
}

enum Kind {
    Btn(Btn),
    Counter,
    Fps,
    Range(String, String),
    Light(String),
    Sep(u8),
    Hold,
    Onion,
    Grow,
    More,
    Zoom,
}

impl Kind {
    fn name(&self) -> String {
        match self {
            Kind::Btn(b) => b.id.clone(),
            Kind::Counter => "counter".into(),
            Kind::Fps => "fps".into(),
            Kind::Range(..) => "range".into(),
            Kind::Light(_) => "light".into(),
            Kind::Sep(n) => format!("sep{n}"),
            Kind::Hold => "hold".into(),
            Kind::Onion => "onion".into(),
            Kind::Grow => "grow".into(),
            Kind::More => "more".into(),
            Kind::Zoom => "zoom".into(),
        }
    }
}

struct Placed {
    kind: Kind,
    w: f32,
    /// Parts of one group (the playback buttons, the drawing buttons) share a number and sit 2 px apart; 0 is a part of its own.
    grp: u8,
}

/// The words on the light table chip: the layer and the frame, or just the frame.
fn light_words(doc: &Value, lt: &fl_doc::store::LightTable) -> String {
    let layer = lt.layer_id.as_deref().and_then(|id| fl_doc::doc::find_layer(doc, Some(id)));
    match layer {
        Some(l) => format!("{}, frame {}", s_or_empty(l, "name"), lt.frame as i64 + 1),
        None => format!("Frame {}", lt.frame as i64 + 1),
    }
}

/// The frame counter's line, in three pieces (the number in bold), and how wide the whole is.
fn counter_pieces(p: &Painter, env: &Env, frame: f64, length: f64, size: f32, color: Color32) -> (std::sync::Arc<egui::Galley>, std::sync::Arc<egui::Galley>, std::sync::Arc<egui::Galley>) {
    let a = p.layout_no_wrap("Frame ".into(), env.font(400, size), color);
    let n = p.layout_no_wrap(format!("{}", frame as i64 + 1), env.font(700, size), color);
    let rest = p.layout_no_wrap(format!(" / {}", length as i64), env.font(400, size), color);
    (a, n, rest)
}

#[allow(clippy::too_many_arguments)]
fn plan(env: &Env, p: &Painter, store: &Store, level: i32, panel_w: f32, clean: bool, cw: f64) -> Plan {
    let folded = folded_at_level(level);
    let dropped = dropped_at(level);
    let ui = store.ui();
    let doc = store.doc();
    let bp = Bp { w: panel_w };
    let mut items: Vec<Placed> = Vec::new();
    let b = |env: &Env, id: &str, icon: Option<&'static str>, text: Option<&str>, cmd: Option<&'static str>, tip: &str, on: bool, mini: bool, pill: bool, grp: u8| -> Placed {
        // The clean toggle holds a 16 px icon; the other small buttons a 14 px one.
        let w = if pill { 38.0 } else if mini { bp.mini_w(if id == "clean" { 16.0 } else { 14.0 }) } else { btn_w(p, env, icon.is_some(), text, bp.pad()) };
        Placed { kind: Kind::Btn(Btn { id: id.into(), rect: Rect::NOTHING, icon, text: text.map(String::from), cmd, tip: tip.into(), on, mini, pill, bordered: false }), w, grp }
    };
    let word = |w: &str, t: &'static str| -> Option<&'static str> { if dropped.contains(&w) { None } else { Some(t) } };
    // Playback.
    items.push(b(env, "first", Some("first"), None, Some("timeline.firstFrame"), "Go to the first frame", false, false, false, 1));
    items.push(b(env, "prev", Some("prev"), None, Some("timeline.prevFrame"), "Back one frame", false, false, false, 1));
    items.push(b(env, "play", Some(if ui.playing { "pause" } else { "play" }), None, Some("timeline.play"), if ui.playing { "Pause" } else { "Play your animation" }, ui.playing, false, true, 1));
    items.push(b(env, "next", Some("next"), None, Some("timeline.nextFrame"), "Forward one frame", false, false, false, 1));
    items.push(b(env, "last", Some("last"), None, Some("timeline.lastFrame"), "Go to the last frame", false, false, false, 1));
    items.push(b(env, "loop", Some("loop"), None, Some("timeline.toggleLoop"), "Loop: start again at the end", ui.loop_playback, false, false, 1));
    if !folded.contains(&"pingpong") {
        items.push(b(env, "pingpong", Some("pingpong"), None, Some("timeline.togglePingPong"), "Play back and forth", ui.ping_pong == Some(true), false, false, 1));
    }
    // The counter is as wide as its frame line, and at least 96 while the time sits under it.
    let (fa, fnum, frest) = counter_pieces(p, env, ui.frame, f(doc, "length"), if panel_w <= 860.0 { 11.0 } else { env.small() }, Color32::WHITE);
    let line_w = fa.size().x + fnum.size().x + frest.size().x;
    items.push(Placed { kind: Kind::Counter, w: if bp.roomy() { 96.0f32.max(line_w) } else { line_w }, grp: 0 });
    items.push(Placed { kind: Kind::Fps, w: 36.0 + if bp.roomy() { 4.0 + text_w(p, env, "fps", 400, env.small()) } else { 0.0 }, grp: 0 });
    // The play range, or the clip: icon, words, the clear button, in a pill with a 1 px border.
    if let Some((a, z)) = in_out_range(doc) {
        let long = format!("Frames {} to {}", a as i64 + 1, z as i64 + 1);
        let short = format!("{}-{}", a as i64 + 1, z as i64 + 1);
        let use_long = bp.long_chip();
        let w = 1.0 + 8.0 + 14.0 + 5.0 + text_w(p, env, if use_long { &long } else { &short }, 400, env.small()) + 5.0 + bp.mini_w(12.0) + 4.0 + 1.0;
        items.push(Placed { kind: Kind::Range(long, short), w, grp: 0 });
    }
    // The light table chip: its button (the words only on a wide panel), the strength slider (gone on a narrow one), and the clear button.
    if let Some(lt) = &ui.light_table {
        let words = light_words(doc, lt);
        let btn = Bp::chip_btn_w(14.0) + if bp.long_chip() { 4.0 + text_w(p, env, &format!("Light table: {words}"), 400, env.small()) } else { 0.0 };
        let slider = bp.light_slider_w();
        let w = 1.0 + 2.0 + btn + if slider > 0.0 { 5.0 + slider } else { 0.0 } + 5.0 + Bp::chip_btn_w(12.0) + 4.0 + 1.0;
        items.push(Placed { kind: Kind::Light(words), w, grp: 0 });
    }
    if bp.seps() && !(folded.contains(&"edit") && folded.contains(&"hold") && folded.contains(&"onion")) {
        items.push(Placed { kind: Kind::Sep(1), w: 1.0, grp: 0 });
    }
    if !folded.contains(&"edit") {
        items.push(b(env, "newKey", Some("key"), None, Some("timeline.newKey"), "Add a new keyframe", false, false, false, 2));
        items.push(b(env, "duplicateKey", Some("duplicate"), None, Some("timeline.duplicateKey"), "Copy this drawing to the next frame (duplicate key)", false, false, false, 2));
        items.push(b(env, "insertFrame", Some("plus"), word("frame", "Add a frame"), Some("timeline.insertFrame"), "Add a frame: hold this drawing one frame longer", false, false, false, 2));
        items.push(b(env, "removeFrame", Some("minus"), None, Some("timeline.removeFrame"), "Remove a frame: take one frame out", false, false, false, 2));
    }
    if !folded.contains(&"hold") {
        let w = if bp.hold_buttons() {
            // The label (4 px after it, and the group's 2 px gap), then four 26 px buttons 2 px apart.
            text_w(p, env, "Hold for", 400, env.small()) + 4.0 + 4.0 * 26.0 + 4.0 * 2.0
        } else {
            let (word_, num) = hold_menu_words(doc, ui, bp);
            text_w(p, env, &word_, 400, env.small()) + hold_num_w(p, env, &num) + 5.0 + 14.0 + 2.0 * bp.pad() + 2.0
        };
        items.push(Placed { kind: Kind::Hold, w, grp: 0 });
    }
    // Today's audio part puts its Sound button here (the header slot). Drawn now, greyed until sound comes across, so the header
    // folds at the same widths as today's.
    if !folded.contains(&"sound") {
        items.push(b(env, "sound", Some("sound"), None, Some("audio.import"), "Add a sound: speech, music or effects to line your drawings up with", false, false, false, 0));
    }
    if bp.seps() && !(folded.contains(&"onion") && folded.contains(&"hold")) {
        items.push(Placed { kind: Kind::Sep(2), w: 1.0, grp: 0 });
    }
    if !folded.contains(&"onion") {
        let t = word("onion", "Onion skin");
        let w1 = btn_w(p, env, true, t, bp.pad());
        items.push(Placed { kind: Kind::Onion, w: w1 + 2.0 + bp.mini_w(14.0), grp: 0 });
    }
    items.push(Placed { kind: Kind::Grow, w: 0.0, grp: 0 });
    if !folded.is_empty() {
        items.push(Placed { kind: Kind::More, w: btn_w(p, env, true, None, bp.pad()), grp: 0 });
    }
    if !folded.contains(&"clean") {
        items.push(b(env, "clean", Some("sliders"), None, Some("view.cleanTimeline"), "Clean timeline: plain blocks, no property rows", clean, true, false, 0));
    }
    // The zoom label is always on the row; with both its parts folded it is empty but still takes its gap.
    let fit = !folded.contains(&"fit");
    let slider = !folded.contains(&"zoom");
    let zw = if fit { bp.mini_w(14.0) } else { 0.0 } + if fit && slider { 6.0 } else { 0.0 } + if slider { bp.zoom_slider_w() } else { 0.0 };
    items.push(Placed { kind: Kind::Zoom, w: zw, grp: 0 });
    let _ = cw;
    Plan { items, folded }
}

/// The hold menu button's words: "Hold for " or "Hold " (the "for" goes when tight), and the bold number after.
fn hold_menu_words(doc: &Value, ui: &fl_doc::store::UiState, bp: Bp) -> (String, String) {
    (if bp.roomy() { "Hold for ".to_string() } else { "Hold ".to_string() }, hold_of(doc, ui).map_or("none".to_string(), |l| (l as i64).to_string()))
}

/// The number in the hold button sits in a box at least four digits wide (`min-width: 4ch`), so it doesn't jump about.
fn hold_num_w(p: &Painter, env: &Env, num: &str) -> f32 {
    text_w(p, env, num, 700, env.small()).max(4.0 * text_w(p, env, "0", 700, env.small()))
}

/// The gap after part `i`: 2 px inside a group, the header's gap between parts.
fn gap_after(items: &[Placed], i: usize, gap: f32) -> f32 {
    if items[i].grp != 0 && items.get(i + 1).is_some_and(|n| n.grp == items[i].grp) { 2.0 } else { gap }
}

/// The header's width at a level: padding, every shown item at its own width, and the gaps.
fn width_of(pl: &Plan, gap: f32) -> f32 {
    let n = pl.items.len();
    20.0 + pl.items.iter().map(|i| i.w).sum::<f32>() + (0..n.saturating_sub(1)).map(|i| gap_after(&pl.items, i, gap)).sum::<f32>()
}

/// For the tests: the parts at a level and how wide the header needs to be for them.
pub fn plan_widths(env: &Env, p: &Painter, store: &Store, level: i32, panel_w: f32, clean: bool) -> (Vec<(String, f32)>, f32) {
    let pl = plan(env, p, store, level, panel_w, clean, 1.0);
    (pl.parts(), width_of(&pl, Bp { w: panel_w }.gap()))
}

/// The fold level the header settles on, walking from `start` (what it was on before this width).
pub fn level_at(env: &Env, p: &Painter, store: &Store, start: i32, panel_w: f32, clean: bool) -> i32 {
    let gap = Bp { w: panel_w }.gap();
    choose_fold(start, LEVELS, &|l| width_of(&plan(env, p, store, l, panel_w, clean, 1.0), gap) as f64, panel_w as f64, FOLD_SLACK, true)
}

/// Draws the header into `rect` and says what was asked of it.
pub fn show(env: &mut Env, ui: &mut Ui, rect: Rect, store: &Store, st: &mut HeaderState, clean: bool, cw: f64) -> HeaderOut {
    let mut out = HeaderOut::default();
    let p = ui.painter_at(rect);
    let pal = env.pal;
    p.rect_filled(rect, 0.0, pal.panel);
    hbar(&p, rect.left(), rect.right(), rect.bottom() - 1.0, 1.0, pal.line);
    let panel_w = rect.width();
    let bp = Bp { w: panel_w };
    let gap = bp.gap();
    // How far to fold: only as far as the width needs, and back only with a little room to spare.
    let level = choose_fold(st.level, LEVELS, &|l| width_of(&plan(env, &p, store, l, panel_w, clean, cw), gap) as f64, panel_w as f64, FOLD_SLACK, true);
    st.level = level;
    let pl = plan(env, &p, store, level, panel_w, clean, cw);
    if std::env::var_os("FRAMELING_LOG_HEADER").is_some() {
        let names: Vec<String> = pl.parts().iter().map(|(n, w)| format!("{n}={w:.1}")).collect();
        println!("HEADER w={panel_w} level={level} gap={gap} needed={:.1} at: {:?} | {}", width_of(&pl, gap), (0..LEVELS).map(|l| (width_of(&plan(env, &p, store, l, panel_w, clean, cw), gap) * 10.0).round() / 10.0).collect::<Vec<_>>(), names.join(" "));
    }
    st.needed = width_of(&pl, gap);
    // Spare room goes to the spacer; none left and the items just keep their widths.
    let spare = (panel_w - width_of(&pl, gap)).max(0.0);
    let cy = rect.center().y - 0.5;
    let mut x = rect.left() + 10.0;
    let ui_state = store.ui();
    let doc = store.doc();
    for (i, it) in pl.items.iter().enumerate() {
        let w = it.w + if matches!(it.kind, Kind::Grow) { spare } else { 0.0 };
        match &it.kind {
            Kind::Btn(b) => {
                let h = if b.mini { 22.0 } else { 28.0 };
                let mut bn = b.clone();
                bn.rect = Rect::from_min_size(pos2(x, cy - h / 2.0), vec2(w, h));
                let id = ui.scope_id().with(("tl-header", b.id.as_str()));
                let resp = super::a11y::button(ui.interact(bn.rect, id, Sense::click()).tip_cmd(if bn.id == "clean" { "view.cleanTimeline" } else { bn.cmd.unwrap_or("") }, bn.tip.clone()).hand(), bn.tip.clone());
                draw_btn(env, &p, &bn, resp.hovered(), resp.is_pointer_button_down_on(), false);
                if resp.clicked() {
                    match (b.id.as_str(), b.cmd) {
                        ("clean", _) => out.toggle_clean = true,
                        (_, Some(c)) => env.requests.push(c.to_string()),
                        _ => {}
                    }
                }
            }
            Kind::Counter => {
                let frame = ui_state.frame;
                let length = f(doc, "length");
                let fps = f(doc, "fps");
                let r = Rect::from_min_size(pos2(x, cy - 13.0), vec2(w, 26.0));
                // "Frame" plain, the number in bold: laid out in three pieces so it reads the same.
                let fs = if panel_w <= 860.0 { 11.0 } else { env.small() };
                let (a, bnum, rest) = counter_pieces(&p, env, frame, length, fs, pal.text);
                // With the time line under it the pair sits in the box; alone, the frame line is centred (`flex-direction: column`).
                let ty = if bp.roomy() { r.top() + 1.0 } else { cy - a.size().y / 2.0 };
                p.galley(pos2(x, ty), a.clone(), Color32::PLACEHOLDER);
                p.galley(pos2(x + a.size().x, ty), bnum.clone(), Color32::PLACEHOLDER);
                p.galley(pos2(x + a.size().x + bnum.size().x, ty), rest, Color32::PLACEHOLDER);
                if bp.roomy() {
                    p.text(pos2(x, ty + 14.0), Align2::LEFT_TOP, format!("{}s of {}s", seconds(frame, fps), seconds(length, fps)), env.font(400, 11.0), pal.muted);
                }
                ui.interact(r, ui.scope_id().with("tl-counter"), Sense::hover()).tip("The frame you are on, out of all the frames. Frames are counted from 1, like flipbook pages.");
            }
            Kind::Fps => {
                let fps = f(doc, "fps");
                let box_ = Rect::from_min_size(pos2(x, cy - 13.0), vec2(36.0, 26.0));
                p.rect_filled(box_, env.radius(), pal.panel_2);
                p.rect_stroke(box_, env.radius(), Stroke::new(1.0, pal.line), StrokeKind::Inside);
                p.text(pos2(box_.right() - 5.0, box_.center().y), Align2::RIGHT_CENTER, format!("{}", fps as i64), env.font(400, env.small()), pal.text);
                if bp.roomy() {
                    p.text(pos2(box_.right() + 4.0, box_.center().y), Align2::LEFT_CENTER, "fps", env.font(400, env.small()), pal.muted);
                }
                ui.interact(box_, ui.scope_id().with("tl-fps"), Sense::hover()).tip("How many frames play each second (fps). 12 is a classic hand-drawn pace, 24 is smooth film.");
            }
            Kind::Range(long, short) => {
                let r = Rect::from_min_size(pos2(x, cy - 14.0), vec2(w, 28.0));
                p.rect_filled(r, 999.0, mix(pal.sky, pal.panel_2, 0.25));
                p.rect_stroke(r, 999.0, Stroke::new(1.0, soft(pal.sky, 0.55)), StrokeKind::Inside);
                env.icon(&p, "range", pos2(r.left() + 1.0 + 8.0 + 7.0, r.center().y), 14.0, pal.text);
                let t = if bp.long_chip() { long } else { short };
                p.text(pos2(r.left() + 1.0 + 8.0 + 14.0 + 5.0, r.center().y), Align2::LEFT_CENTER, t, env.font(400, env.small()), pal.text);
                let xw = bp.mini_w(12.0);
                let xr = Rect::from_min_size(pos2(r.right() - 1.0 - 4.0 - xw, r.center().y - 11.0), vec2(xw, 22.0));
                let resp = super::a11y::button(ui.interact(xr, ui.scope_id().with("tl-range-x"), Sense::click()).tip("Play everything again").hand(), "Play everything again");
                if resp.hovered() {
                    p.rect_filled(xr, env.radius(), pal.hover_bg);
                }
                env.icon(&p, "close", xr.center(), 12.0, pal.text);
                ui.interact(r, ui.scope_id().with("tl-range"), Sense::hover()).tip("Only the play range plays. Drag its ends on the ruler, or Shift and drag along the ruler to mark a new one.");
                if resp.clicked() {
                    out.clear_range = true;
                }
            }
            Kind::Light(words) => {
                if let Some(lt) = &ui_state.light_table {
                    let r = Rect::from_min_size(pos2(x, cy - 14.0), vec2(w, 28.0));
                    p.rect_filled(r, 999.0, mix(pal.sky, pal.panel_2, 0.25));
                    p.rect_stroke(r, 999.0, Stroke::new(1.0, soft(pal.sky, 0.55)), StrokeKind::Inside);
                    // The button that goes to the pinned frame: the picture, and the words on a wide panel.
                    let long = bp.long_chip();
                    let label = format!("Light table: {words}");
                    let bw = Bp::chip_btn_w(14.0) + if long { 4.0 + text_w(&p, env, &label, 400, env.small()) } else { 0.0 };
                    let br = Rect::from_min_size(pos2(r.left() + 1.0 + 2.0, cy - 11.0), vec2(bw, 22.0));
                    let resp = ui.interact(br, ui.scope_id().with("tl-light-go"), Sense::click()).tip("Shown faintly on every frame, to trace over (light table). Click to go to it.").hand();
                    if resp.hovered() {
                        p.rect_filled(br, env.radius(), pal.hover_bg);
                    }
                    env.icon(&p, "image", pos2(br.left() + 1.0 + 6.0 + 7.0, br.center().y), 14.0, pal.text);
                    if long {
                        p.text(pos2(br.left() + 1.0 + 6.0 + 14.0 + 4.0, br.center().y), Align2::LEFT_CENTER, label, env.font(400, env.small()), pal.text);
                    }
                    if resp.clicked() {
                        out.go_to = Some(lt.frame);
                    }
                    let mut rx = br.right() + 5.0;
                    // The strength slider, 10 to 70 per cent.
                    let sw = bp.light_slider_w();
                    if sw > 0.0 {
                        let track = Rect::from_min_size(pos2(rx + 2.0, cy - 8.0), vec2(sw - 4.0, 16.0));
                        let resp = ui.interact(track, ui.scope_id().with("tl-light-strength"), Sense::click_and_drag()).tip("How strongly it shows");
                        let v = ((lt.opacity * 100.0 - 10.0) / 60.0).clamp(0.0, 1.0) as f32;
                        p.rect_filled(Rect::from_center_size(track.center(), vec2(track.width(), 4.0)), 2.0, pal.raised);
                        p.rect_filled(Rect::from_min_max(pos2(track.left(), cy - 2.0), pos2(track.left() + v * track.width(), cy + 2.0)), 2.0, pal.accent);
                        p.circle_filled(pos2(track.left() + 7.0 + v * (track.width() - 14.0), cy), 7.0, pal.accent);
                        if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
                            let nv = ((pos.x - track.left() - 7.0) / (track.width() - 14.0)).clamp(0.0, 1.0) as f64;
                            out.light_opacity = Some(((10.0 + nv * 60.0).round()) / 100.0);
                        }
                        rx += sw + 5.0;
                    }
                    let cr = Rect::from_min_size(pos2(rx, cy - 11.0), vec2(Bp::chip_btn_w(12.0), 22.0));
                    let resp = super::a11y::button(ui.interact(cr, ui.scope_id().with("tl-light-clear"), Sense::click()).tip("Clear the light table").hand(), "Clear the light table");
                    if resp.hovered() {
                        p.rect_filled(cr, env.radius(), pal.hover_bg);
                    }
                    env.icon(&p, "close", cr.center(), 12.0, pal.text);
                    if resp.clicked() {
                        env.requests.push("view.clearLightTable".into());
                    }
                }
            }
            Kind::Sep(_) => {
                vbar(&p, x, cy - 10.0, cy + 10.0, 1.0, pal.line);
            }
            Kind::Hold => {
                let len = hold_of(doc, &ui_state);
                let r = Rect::from_min_size(pos2(x, cy - 14.0), vec2(w, 28.0));
                if bp.hold_buttons() {
                    p.text(pos2(x, cy), Align2::LEFT_CENTER, "Hold for", env.font(400, env.small()), pal.muted);
                    let mut bx = x + text_w(&p, env, "Hold for", 400, env.small()) + 4.0 + 2.0;
                    for k in 1..=4 {
                        let bn = Btn { id: format!("hold{k}"), rect: Rect::from_min_size(pos2(bx, cy - 14.0), vec2(26.0, 28.0)), icon: None, text: Some(k.to_string()), cmd: None, tip: String::new(), on: len == Some(k as f64), mini: false, pill: false, bordered: false };
                        let resp = ui.interact(bn.rect, ui.scope_id().with(("hold", k)), Sense::click()).tip_cmd(&format!("timeline.hold{k}"), format!("Hold this drawing for {k} frame{} (on {})", if k == 1 { "" } else { "s" }, ["", "ones", "twos", "threes", "fours"][k])).hand();
                        draw_btn(env, &p, &bn, resp.hovered(), resp.is_pointer_button_down_on(), false);
                        if resp.clicked() {
                            env.requests.push(format!("timeline.hold{k}"));
                        }
                        bx += 28.0;
                    }
                } else {
                    p.rect_stroke(r, env.radius(), Stroke::new(1.0, pal.line), StrokeKind::Inside);
                    let (words, num) = hold_menu_words(doc, &ui_state, bp);
                    let ww = text_w(&p, env, &words, 400, env.small());
                    p.text(pos2(r.left() + 1.0 + bp.pad(), cy), Align2::LEFT_CENTER, words, env.font(400, env.small()), pal.text);
                    p.text(pos2(r.left() + 1.0 + bp.pad() + ww, cy), Align2::LEFT_CENTER, num, env.font(700, env.small()), pal.text);
                    env.icon(&p, "chevron-down", pos2(r.right() - 16.0, cy), 14.0, pal.text);
                    let resp = ui.interact(r, ui.scope_id().with("tl-hold-menu"), Sense::click()).tip(if len.is_some() { "How many frames this drawing stays on screen before the next one (exposure)" } else { "Nothing is drawn on this frame yet, so there is no drawing to hold. Make a new drawing first." }).hand();
                    if resp.clicked() {
                        out.open_hold = Some(pos2(r.left(), r.bottom() + 4.0));
                    }
                }
            }
            Kind::Onion => {
                let t = word_onion(level);
                let bw = btn_w(&p, env, true, t, bp.pad());
                let mut bn = Btn { id: "onion".into(), rect: Rect::from_min_size(pos2(x, cy - 14.0), vec2(bw, 28.0)), icon: Some("onion"), text: t.map(String::from), cmd: Some("timeline.toggleOnion"), tip: "See the frames around this one (onion skin)".into(), on: ui_state.onion.enabled, mini: false, pill: false, bordered: false };
                let resp = super::a11y::button(ui.interact(bn.rect, ui.scope_id().with("tl-onion"), Sense::click()).tip_cmd("timeline.toggleOnion", bn.tip.clone()).hand(), bn.tip.clone());
                draw_btn(env, &p, &bn, resp.hovered(), resp.is_pointer_button_down_on(), false);
                if resp.clicked() {
                    env.requests.push("timeline.toggleOnion".into());
                }
                bn.rect = Rect::from_min_size(pos2(x + bw + 2.0, cy - 11.0), vec2(bp.mini_w(14.0), 22.0));
                bn.icon = Some("chevron-down");
                bn.text = None;
                bn.on = false;
                bn.mini = true;
                let resp = super::a11y::button(ui.interact(bn.rect, ui.scope_id().with("tl-onion-set"), Sense::click()).tip("Onion skin settings").hand(), "Onion skin settings");
                draw_btn(env, &p, &bn, resp.hovered(), resp.is_pointer_button_down_on(), false);
                if resp.clicked() {
                    out.open_onion = Some(pos2(bn.rect.left(), bn.rect.bottom() + 4.0));
                }
            }
            Kind::Grow => {}
            Kind::More => {
                let on = false;
                let bn = Btn { id: "more".into(), rect: Rect::from_min_size(pos2(x, cy - 14.0), vec2(w, 28.0)), icon: Some("more"), text: None, cmd: None, tip: "More timeline buttons".into(), on, mini: false, pill: false, bordered: false };
                let resp = super::a11y::button(ui.interact(bn.rect, ui.scope_id().with("tl-more"), Sense::click()).tip("More timeline buttons").hand(), "More timeline buttons");
                draw_btn(env, &p, &bn, resp.hovered(), resp.is_pointer_button_down_on(), false);
                if resp.clicked() {
                    out.open_more = Some(pos2(bn.rect.left(), bn.rect.bottom() + 4.0));
                }
            }
            Kind::Zoom => {
                let mut zx = x;
                if !pl.folded.contains(&"fit") {
                    let bn = Btn { id: "fit".into(), rect: Rect::from_min_size(pos2(zx, cy - 11.0), vec2(bp.mini_w(14.0), 22.0)), icon: Some("zoom"), text: None, cmd: Some("timeline.zoomFit"), tip: "Fit the whole animation in view".into(), on: false, mini: true, pill: false, bordered: false };
                    let resp = super::a11y::button(ui.interact(bn.rect, ui.scope_id().with("tl-fit"), Sense::click()).tip_cmd("timeline.zoomFit", bn.tip.clone()).hand(), bn.tip.clone());
                    draw_btn(env, &p, &bn, resp.hovered(), resp.is_pointer_button_down_on(), false);
                    if resp.clicked() {
                        out.fit = true;
                    }
                    zx += bp.mini_w(14.0) + 6.0;
                }
                if !pl.folded.contains(&"zoom") {
                    // The slider's own 2 px margin sits either side of the track.
                    let sw = (x + w) - zx - 4.0;
                    let track = Rect::from_min_size(pos2(zx + 2.0, cy - 8.0), vec2(sw, 16.0));
                    let resp = ui.interact(track, ui.scope_id().with("tl-zoom"), Sense::click_and_drag()).tip("Zoom the timeline (or hold Ctrl and scroll)");
                    let v = cw_to_slider(cw) as f32;
                    p.rect_filled(Rect::from_center_size(track.center(), vec2(sw, 4.0)), 2.0, pal.raised);
                    p.rect_filled(Rect::from_min_max(pos2(track.left(), cy - 2.0), pos2(track.left() + v * sw, cy + 2.0)), 2.0, pal.accent);
                    let tx = track.left() + 7.0 + v * (sw - 14.0);
                    p.circle_filled(pos2(tx, cy), 7.0, pal.accent);
                    if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
                        let nv = ((pos.x - track.left() - 7.0) / (sw - 14.0)).clamp(0.0, 1.0);
                        out.zoom_to = Some(slider_to_cw(nv as f64));
                    }
                }
            }
        }
        x += w;
        // The buttons of a group sit 2 px apart; everything else a full gap.
        x += gap_after(&pl.items, i, gap);
    }
    out
}

fn word_onion(level: i32) -> Option<&'static str> {
    if dropped_at(level).contains(&"onion") { None } else { Some("Onion skin") }
}

/// How long the drawing under the playhead is held, on the layer being worked on (the top one when none is picked).
pub(super) fn hold_of(doc: &Value, ui: &fl_doc::store::UiState) -> Option<f64> {
    let layers = list(doc, "layers");
    let layer = ui.active_layer_id.as_deref().and_then(|id| layers.iter().find(|l| s(l, "id") == Some(id))).or(layers.last())?;
    let i = fl_doc::doc::cel_at(layer, ui.frame)?;
    Some(f(&list(layer, "cels")[i], "length"))
}


/// The commands behind each folded step, for the "more" menu: `(command, step, words)`.
pub const STEP_COMMANDS: &[(&str, &str, &str)] = &[
    ("timeline.togglePingPong", "pingpong", "Play back and forth"),
    ("audio.import", "sound", "Import sound..."),
    ("view.cleanTimeline", "clean", "Clean timeline (simple blocks)"),
    ("timeline.zoomFit", "fit", "Fit the whole animation in the timeline"),
    ("timeline.newKey", "edit", "New drawing here (new key)"),
    ("timeline.duplicateKey", "edit", "Copy this drawing to the next frame (duplicate key)"),
    ("timeline.insertFrame", "edit", "Add a frame (hold one longer)"),
    ("timeline.removeFrame", "edit", "Remove a frame (take one out)"),
    ("timeline.hold1", "hold", "Hold for 1 frame (on ones)"),
    ("timeline.hold2", "hold", "Hold for 2 frames (on twos)"),
    ("timeline.hold3", "hold", "Hold for 3 frames (on threes)"),
    ("timeline.hold4", "hold", "Hold for 4 frames (on fours)"),
    ("timeline.toggleOnion", "onion", "See the frames around this one (onion skin)"),
];

/// The commands in the "more" menu at the current fold, with their words.
pub fn overflow_commands(level: i32) -> Vec<(&'static str, &'static str)> {
    let folded = folded_at_level(level);
    STEP_COMMANDS.iter().filter(|(_, st, _)| folded.contains(st)).map(|(c, _, w)| (*c, *w)).collect()
}

/// The play range or clip the chip names, for tests and the accessibility text.
pub fn range_words(doc: &Value, clip: Option<&str>) -> Option<String> {
    if let Some(id) = clip {
        let c = list(doc, "clips").iter().find(|c| s(c, "id") == Some(id))?;
        let r = play_range(doc, Some(id));
        return Some(format!("{} (frames {} to {})", s_or_empty(c, "name"), r.start as i64 + 1, r.end as i64 + 1));
    }
    in_out_range(doc).map(|(a, b)| format!("Frames {} to {}", a as i64 + 1, b as i64 + 1))
}

//! Preferences > Pen and tablet (`src/tablet/PenPage.tsx`, `CurveEditor.tsx`): try the pen on a pad, shape the pressure curve, say what the barrel
//! buttons and the eraser end do, choose what fingers do, and see what each tool does with pressure, tilt and the stabilizer. The settings
//! are the ones the pen path reads (`pen.json`, see `app/pen/prefs.rs`): a change here reaches the drawing tools on the next frame.

use egui::{pos2, vec2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind};
use fl_pen::buttons::BarrelAction;
use fl_pen::curve::{clean_curve, is_plain_curve, map_pressure, preset_of, Curve, Preset, PressureShape, NORMAL};
use fl_pen::settings::{OneFinger, PenSettings, PEN_TOOLS};
use fl_pen::tilt::{altitude_of, azimuth_of};
use serde_json::json;

use super::page::PageCx;
use super::widgets::{Btn, Change, Control, Opt};
use crate::app::pen::sample::{bits, RawPen, Source};
use crate::app::shell::theme::font;

/// What the page and the pen path say to each other: the live settings and the pen's samples in, a changed set of settings out.
#[derive(Default)]
pub struct PenLink {
    pub settings: PenSettings,
    /// This frame's samples, for the test pad.
    pub samples: Vec<RawPen>,
    /// The person changed something: the pen path takes these and keeps them.
    pub changed: Option<PenSettings>,
    /// The tablet's buttons, keys and dials and what they do (`app/tablet`); the window feeds it each frame's raw events.
    pub tablet: std::rc::Rc<std::cell::RefCell<crate::app::tablet::Tablet>>,
    /// The tool wheel's places (`app/wheel`) and what each can be.
    pub wheel: super::wheel_section::WheelLink,
    state: PadState,
}

#[derive(Default)]
struct PadState {
    /// Lines drawn on the pad, in the pad's own points, each point with its width and whether it rubbed out.
    lines: Vec<Vec<(Pos2, f32, bool)>>,
    pen_down: bool,
    reading: Option<Reading>,
    /// The raw pressure the pen reports now, drawn as a dot on the curve.
    live: Option<f64>,
    /// Where the pad was last frame (window points), to know which samples are on it.
    pad: Option<Rect>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub kind: &'static str,
    pub raw: f64,
    pub out: f64,
    pub tilt: Option<(f64, f64)>,
    pub twist: Option<f64>,
    pub parts: String,
}

const TOOL_LABEL: [(&str, &str); 13] = [
    ("brush", "Brush (pixel layers)"),
    ("pencil", "Pencil"),
    ("eraser", "Eraser"),
    ("spray", "Spray"),
    ("shade", "Shade"),
    ("dither", "Dither"),
    ("soft-brush", "Soft brush"),
    ("airbrush", "Airbrush"),
    ("highlighter", "Highlighter"),
    ("soft-eraser", "Soft eraser"),
    ("smudge", "Smudge"),
    ("charcoal", "Chalk and charcoal"),
    ("pixel-brush", "Pixel brush"),
];

/// Which columns make sense for which tool: size, strength, amount.
pub fn has(tool: &str) -> (bool, bool, bool) {
    match tool {
        "pencil" => (true, true, false),
        "spray" | "soft-brush" | "airbrush" | "highlighter" | "soft-eraser" | "smudge" | "charcoal" | "pixel-brush" => (true, false, true),
        _ => (true, false, false),
    }
}

/// The curve with one handle dragged to graph position (x, y) (`curveWithHandle`).
pub fn curve_with_handle(c: &Curve, which: usize, x: f64, y: f64, min: f64, max: f64) -> Curve {
    let nx = (x - min) / 0.01f64.max(max - min);
    let v = if which == 0 { json!({"x1": nx, "y1": y, "x2": c.x2, "y2": c.y2}) } else { json!({"x1": c.x1, "y1": c.y1, "x2": nx, "y2": y}) };
    clean_curve(&v, *c)
}

/// Where the curve's handles sit on the graph: the curve spans the range from the minimum to the maximum (`handleSpots`).
pub fn handle_spots(c: &Curve, min: f64, max: f64) -> [(f64, f64); 2] {
    [(min + c.x1 * (max - min), c.y1), (min + c.x2 * (max - min), c.y2)]
}

/// What the pen says it is doing, in the words the pad shows (`parts`): the eraser end and the barrel buttons that are down.
pub fn parts_of(buttons: u32, eraser: bool) -> String {
    let mut v: Vec<String> = Vec::new();
    if eraser || buttons & bits::ERASER != 0 {
        v.push("eraser end".into());
    }
    if buttons & bits::BARREL1 != 0 {
        v.push("barrel button 1".into());
    }
    if buttons & bits::BARREL2 != 0 {
        v.push("barrel button 2".into());
    }
    v.join(", ")
}

impl PenLink {
    /// Reads this frame's samples for the pad: what the pen says, and the line it draws.
    fn take_samples(&mut self) {
        let Some(pad) = self.state.pad else { return };
        let shape = PressureShape { curve: self.settings.pen.curve, min: self.settings.pen.min, max: self.settings.pen.max };
        let mut saw_pen = false;
        for s in std::mem::take(&mut self.samples) {
            let Some(p) = s.pos.map(|p| pos2(p[0], p[1])) else { continue };
            if !pad.contains(p) {
                self.state.pen_down = false;
                continue;
            }
            let is_pen = s.source.is_pen();
            let out = if is_pen { map_pressure(s.pressure as f64, &shape) } else { 0.5 };
            saw_pen |= is_pen;
            self.state.reading = Some(Reading {
                kind: match s.source {
                    Source::Mouse => "a mouse",
                    Source::Touch => "a finger",
                    _ => "a pen",
                },
                raw: s.pressure as f64,
                out,
                tilt: s.tilt.map(|t| (t[0] as f64, t[1] as f64)),
                twist: s.twist.map(f64::from),
                parts: parts_of(s.buttons, s.eraser),
            });
            if s.touching {
                let local = pos2(p.x - pad.left(), p.y - pad.top());
                let w = (2.0 + 16.0 * out) as f32;
                if self.state.pen_down {
                    if let Some(l) = self.state.lines.last_mut() {
                        l.push((local, w, s.eraser));
                    }
                } else {
                    self.state.lines.push(vec![(local, w, s.eraser)]);
                    self.state.pen_down = true;
                }
            } else {
                self.state.pen_down = false;
            }
        }
        self.state.live = if saw_pen { self.state.reading.as_ref().map(|r| r.raw) } else { None };
    }
}

fn corner(look_small: f32) -> CornerRadius {
    CornerRadius::same(look_small.round().clamp(0.0, 255.0) as u8)
}

/// The page.
pub fn show(pc: &mut PageCx, link: &mut PenLink) {
    link.take_samples();
    let mut s = link.settings.clone();
    pc.title("Pen and tablet");
    pc.intro("Drawing tablets and pens (Wacom, Huion and the rest) work as they come. Here you can feel out the pressure, say what the pen's buttons do, and steady your line. There is no list of pens to pick from: Frameling keeps one set of settings for any pen, and one for the mouse and your fingers.");

    pc.group("Try your pen");
    pad(pc, link);
    pc.ui.add_space(4.0);
    note(pc, "If it says you are using a mouse while you draw with a tablet pen, the tablet driver is not talking to Frameling the way it needs to. On Windows, open the Wacom or Huion driver and turn on Windows Ink. Help has the steps.");

    pc.group("Pen pressure");
    curve_block(pc, &mut s, link.state.live);

    pc.group("Pen buttons");
    if let Some(Change::Switch(v)) = pc.row("pen.eraser", "Eraser end of the pen", Some("Flip the pen over and it erases while it is down, then goes back to the tool you had."), Some(Control::Switch { on: s.pen.eraser_end }), None) {
        s.pen.eraser_end = v;
    }
    let actions: Vec<Opt> = BarrelAction::ALL.iter().map(|a| Opt::new(a.id(), a.label())).collect();
    let ctl = |a: BarrelAction| Control::Select { options: actions.clone(), value: a.id().to_string(), max: 220.0, min: 0.0 };
    if let Some(Change::Select(v)) = pc.row("pen.barrel1", "Button nearest the tip", Some("While you hold it. Wacom and Huion drivers call this the right click."), Some(ctl(s.pen.barrel1)), None) {
        s.pen.barrel1 = BarrelAction::from_id(&v).unwrap_or(s.pen.barrel1);
    }
    if let Some(Change::Select(v)) = pc.row("pen.barrel2", "Other button", Some("The second button on the barrel, the middle click. Many pens have only one."), Some(ctl(s.pen.barrel2)), None) {
        s.pen.barrel2 = BarrelAction::from_id(&v).unwrap_or(s.pen.barrel2);
    }
    // A button the tablet sends as a key, a mouse button or a tablet button (Check my pen found out): said here, with a way to forget it.
    for (n, learned) in [(1, s.learned.button1.clone()), (2, s.learned.button2.clone())] {
        let Some(text) = learned else { continue };
        let words = crate::app::pen::learned::words_of(&text);
        let label = if n == 1 { "Button nearest the tip comes as" } else { "Other button comes as" };
        let hint = format!("{words}. Frameling treats it as the pen's button while a pen is near, so it does not also do what that key does. Forget it to go back to the pen's own button.");
        if let Some(Change::Button(_)) = pc.row(&format!("pen.learned{n}"), label, Some(&hint), Some(Control::Buttons(vec![Btn::new("Forget it").small()])), None) {
            if n == 1 {
                s.learned.button1 = None;
            } else {
                s.learned.button2 = None;
            }
        }
    }
    if let Some(Change::Switch(v)) = pc.row("pen.swap", "Swap my two pen buttons", Some("Turn this on if the button nearest the tip does what the other one should. Tablets don't all number them the same way."), Some(Control::Switch { on: s.pen.swap_buttons }), None) {
        s.pen.swap_buttons = v;
    }

    super::tablet_section::show(pc, link);
    super::wheel_section::show(pc, link);

    pc.group("Fingers and palms");
    if let Some(Change::Switch(v)) = pc.row("pen.palm", "Ignore touch while a pen is near", Some("Resting your hand on the screen will not draw while your pen is close."), Some(Control::Switch { on: s.touch.palm_rejection }), None) {
        s.touch.palm_rejection = v;
    }
    if let Some(Change::Switch(v)) = pc.row("pen.two", "Two fingers move the page", Some("Drag with two fingers to pan, pinch to zoom."), Some(Control::Switch { on: s.touch.two_fingers }), None) {
        s.touch.two_fingers = v;
    }
    let one = |f: OneFinger| f.id().to_string();
    let seg = Control::Seg { options: vec![Opt::new("draw", "Draws"), Opt::new("pan", "Moves the page"), Opt::new("off", "Does nothing")], value: one(s.touch.one_finger) };
    if let Some(Change::Seg(v)) = pc.row("pen.one", "One finger", None, Some(seg), None) {
        s.touch.one_finger = match v.as_str() {
            "pan" => OneFinger::Pan,
            "off" => OneFinger::Off,
            _ => OneFinger::Draw,
        };
    }

    pc.group("What each tool does with the pen");
    note(pc, "The vector Brush has its own thickness switch in its options. Everything else is here, and in each tool's options. The stabilizer smooths a wobbly line by letting the brush trail a little behind your pen or mouse. Every tool starts at a gentle 12%; slide it to 0 to turn it off.");
    tools_table(pc, &mut s);

    pc.ui.add_space(8.0);
    if pc.button("pen-reset", "Reset to defaults", Some("Reset to defaults")) {
        let seen = s.seen;
        s = PenSettings::default();
        s.seen = seen;
    }

    if s != link.settings {
        link.settings = s.clone();
        link.changed = Some(s);
    }
}

pub(super) fn note(pc: &mut PageCx, words: &str) {
    let (pal, look) = (pc.cx.pal, pc.cx.look);
    let m = look.metrics();
    let w = pc.ui.available_width();
    let g = pc.ui.painter().layout(words.to_string(), font(look, 400, m.fs_small), pal.muted, w);
    let (r, _) = pc.ui.allocate_exact_size(g.size(), Sense::hover());
    pc.ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
    pc.ui.add_space(6.0);
}

/// The test pad: draws with the pen's curved pressure, and says what the computer is being told.
fn pad(pc: &mut PageCx, link: &mut PenLink) {
    let (pal, look) = (pc.cx.pal, pc.cx.look);
    let m = look.metrics();
    let w = pc.ui.available_width().min(560.0);
    let (r, _) = pc.ui.allocate_exact_size(vec2(w, 150.0), Sense::hover());
    link.state.pad = Some(r);
    let p = pc.ui.painter().with_clip_rect(r);
    p.rect_filled(r, corner(m.radius_small), pal.raised);
    p.rect_stroke(r, corner(m.radius_small), Stroke::new(1.0, pal.line), StrokeKind::Inside);
    for line in &link.state.lines {
        let at = |q: &(Pos2, f32, bool)| pos2(r.left() + q.0.x, r.top() + q.0.y);
        for pair in line.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let ink = if b.2 { pal.raised } else { pal.accent };
            p.line_segment([at(a), at(b)], Stroke::new(b.1, ink));
            p.circle_filled(at(b), b.1 / 2.0, ink);
        }
        if line.len() == 1 {
            let a = &line[0];
            p.circle_filled(at(a), a.1 / 2.0, if a.2 { pal.raised } else { pal.accent });
        }
    }
    pc.mark("Test pad", r);
    pc.ui.add_space(6.0);
    // What it hears, and the button that wipes the pad.
    let clear = Btn::new("Clear the pad").small();
    let cw = super::widgets::btn_size(pc.ui, pc.cx, &clear).x;
    let (row, _) = pc.ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    let br = Rect::from_min_size(row.min, vec2(cw, 26.0));
    if super::widgets::button(pc.ui, pc.cx, Id::unique("pen-clear-pad"), br, &clear, true) {
        link.state.lines.clear();
        link.state.pen_down = false;
    }
    let words = match &link.state.reading {
        None => "Draw on the pad with your pen. Frameling says here what it hears.".to_string(),
        Some(rd) => {
            let mut v = vec![format!("Using {}", rd.kind)];
            if rd.kind == "a pen" {
                v.push(format!("Pressure {}%, after the curve {}%", (rd.raw * 100.0).round(), (rd.out * 100.0).round()));
                if let Some((tx, ty)) = rd.tilt {
                    v.push(format!("Lean {} degrees towards {} degrees", (90.0 - altitude_of(tx, ty).to_degrees()).round(), ((azimuth_of(tx, ty).to_degrees() + 360.0) % 360.0).round()));
                }
                if let Some(t) = rd.twist.filter(|t| *t != 0.0) {
                    v.push(format!("Twist {} degrees", t.round()));
                }
                if !rd.parts.is_empty() {
                    v.push(format!("Down: {}", rd.parts));
                }
            }
            v.join("   ")
        }
    };
    let g = pc.ui.painter().layout(words, font(look, 400, m.fs_small), pal.muted, (w - cw - 12.0).max(80.0));
    pc.ui.painter().galley(pos2(row.left() + cw + 12.0, row.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
}

const GRAPH: f32 = 200.0;
const PAD: f32 = 14.0;

/// The pressure curve: a square graph of how hard you press (across) against how hard Frameling treats it (up), with two handles to bend it,
/// and the rows for the feel, the lightest press that counts, the press that counts as full, and how much leaning counts.
fn curve_block(pc: &mut PageCx, s: &mut PenSettings, live: Option<f64>) {
    let (pal, look) = (pc.cx.pal, pc.cx.look);
    let m = look.metrics();
    let inner = GRAPH - PAD * 2.0;
    let (r, _) = pc.ui.allocate_exact_size(vec2(GRAPH, GRAPH), Sense::hover());
    let sx = |v: f64| r.left() + PAD + v as f32 * inner;
    let sy = |v: f64| r.top() + PAD + (1.0 - v as f32) * inner;
    let pt = |x: f64, y: f64| pos2(sx(x), sy(y));
    let p = pc.ui.painter().clone();
    let boxr = Rect::from_min_max(pos2(sx(0.0), sy(1.0)), pos2(sx(1.0), sy(0.0)));
    p.rect_filled(boxr, 0.0, pal.raised);
    p.rect_stroke(boxr, 0.0, Stroke::new(1.0, pal.line), StrokeKind::Inside);
    for g in [0.25, 0.5, 0.75] {
        p.line_segment([pt(g, 0.0), pt(g, 1.0)], Stroke::new(1.0, pal.line_soft));
        p.line_segment([pt(0.0, g), pt(1.0, g)], Stroke::new(1.0, pal.line_soft));
    }
    p.line_segment([pt(0.0, 0.0), pt(1.0, 1.0)], Stroke::new(1.0, pal.faint));
    let shape = PressureShape { curve: s.pen.curve, min: s.pen.min, max: s.pen.max };
    let spots = handle_spots(&s.pen.curve, s.pen.min, s.pen.max);
    p.line_segment([pt(s.pen.min, 0.0), pt(spots[0].0, spots[0].1)], Stroke::new(1.0, pal.muted));
    p.line_segment([pt(s.pen.max, 1.0), pt(spots[1].0, spots[1].1)], Stroke::new(1.0, pal.muted));
    let line: Vec<Pos2> = (0..=64).map(|i| {
        let raw = i as f64 / 64.0;
        pt(raw, map_pressure(raw, &shape))
    }).collect();
    p.add(egui::Shape::line(line, Stroke::new(2.5, pal.accent)));
    if let Some(l) = live {
        p.circle(pt(l, map_pressure(l, &shape)), 5.0, pal.sunny, Stroke::new(1.5, Color32::WHITE));
    }
    // The handles: drag them, or press the arrow keys on one.
    for (i, (hx, hy)) in spots.iter().enumerate() {
        let c = pt(*hx, *hy);
        let hr = Rect::from_center_size(c, vec2(18.0, 18.0));
        let resp = pc.ui.interact(hr, Id::unique(("pen-curve-handle", i)), Sense::click_and_drag()).on_hover_text("Curve handle. Drag it, or press the arrow keys, to bend the curve.");
        if resp.hovered() || resp.dragged() {
            pc.ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        p.circle(c, 7.0, if resp.dragged() { pal.chosen_bg } else { pal.accent }, Stroke::new(2.0, Color32::WHITE));
        if resp.dragged() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let x = (((pos.x - r.left() - PAD) / inner) as f64).clamp(0.0, 1.0);
                let y = (1.0 - ((pos.y - r.top() - PAD) / inner) as f64).clamp(0.0, 1.0);
                s.pen.curve = curve_with_handle(&s.pen.curve, i, x, y, s.pen.min, s.pen.max);
            }
        }
        if resp.has_focus() {
            let step = if pc.ui.input(|inp| inp.modifiers.shift) { 0.1 } else { 0.02 };
            let (dx, dy) = pc.ui.input(|inp| ((inp.key_pressed(egui::Key::ArrowRight) as i32 - inp.key_pressed(egui::Key::ArrowLeft) as i32) as f64 * step, (inp.key_pressed(egui::Key::ArrowUp) as i32 - inp.key_pressed(egui::Key::ArrowDown) as i32) as f64 * step));
            if dx != 0.0 || dy != 0.0 {
                s.pen.curve = curve_with_handle(&s.pen.curve, i, hx + dx * (s.pen.max - s.pen.min), hy + dy, s.pen.min, s.pen.max);
            }
        }
    }
    pc.mark("Pressure curve", r);
    pc.ui.add_space(4.0);
    let plain = is_plain_curve(&s.pen.curve);
    let reset = Btn::new("Reset").small();
    let (row, _) = pc.ui.allocate_exact_size(vec2(pc.ui.available_width(), 30.0), Sense::hover());
    let rw = super::widgets::btn_size(pc.ui, pc.cx, &reset).x;
    if super::widgets::button(pc.ui, pc.cx, Id::unique("pen-curve-reset"), Rect::from_min_size(row.min, vec2(rw, 26.0)), &reset, !plain) {
        s.pen.curve = NORMAL;
    }
    let g = pc.ui.painter().layout("Drag the dots to make the feel your own. Reset brings back the straight line.".to_string(), font(look, 400, m.fs_small), pal.muted, (row.width() - rw - 12.0).max(80.0));
    pc.ui.painter().galley(pos2(row.left() + rw + 12.0, row.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    pc.ui.add_space(8.0);

    let preset = preset_of(&s.pen.curve);
    let mut opts: Vec<Opt> = Preset::ORDER.iter().map(|p| Opt::new(p.name(), &{
        let n = p.name();
        format!("{}{}", n[..1].to_uppercase(), &n[1..])
    })).collect();
    if preset.is_none() {
        opts.push(Opt::new("custom", "Custom"));
    }
    let value = preset.map_or("custom", |p| p.name()).to_string();
    if let Some(Change::Seg(v)) = pc.row("pen.feel", "Feel", Some("Soft counts a light touch for a lot. Firm needs a harder press. Normal is the straight line. Pick one to start from, then drag the dots to make it yours."), Some(Control::Seg { options: opts, value }), None) {
        if let Some(pr) = Preset::ORDER.iter().find(|p| p.name() == v) {
            s.pen.curve = pr.curve();
        }
    }
    let pct = |v: f64| format!("{}%", v.round() as i64);
    let sl = |v: f64, min: f64, max: f64| Control::Slider { value: v, min, max, step: 1.0, text: pct(v) };
    if let Some(Change::Slider(v)) = pc.row("pen.min", "Lightest press that counts", Some("Pressure below this is ignored. Raise it if your pen leaves faint marks when it just hovers."), Some(sl((s.pen.min * 100.0).round(), 0.0, 50.0)), None) {
        s.pen.min = v.round() / 100.0;
    }
    if let Some(Change::Slider(v)) = pc.row("pen.max", "Press that counts as full", Some("Lower it if you can never reach the thickest line."), Some(sl((s.pen.max * 100.0).round(), 50.0, 100.0)), None) {
        s.pen.max = v.round() / 100.0;
    }
    if let Some(Change::Slider(v)) = pc.row("pen.tilt", "How much leaning counts", Some("For tools with Leaning switched on: how much bigger a mark gets as you lay the pen over."), Some(sl(s.pen.tilt_amount, 0.0, 100.0)), None) {
        s.pen.tilt_amount = v.round();
    }
}

/// The table of tools: pressure changes size, strength or amount, leaning changes size, and the stabilizer.
fn tools_table(pc: &mut PageCx, s: &mut PenSettings) {
    let (pal, look) = (pc.cx.pal, pc.cx.look);
    let m = look.metrics();
    let w = pc.ui.available_width();
    let cols = [0.0, 0.34, 0.45, 0.56, 0.67, 0.78];
    let heads = ["Tool", "Size", "Strength", "Amount", "Leaning", "Stabilizer"];
    let (hr, _) = pc.ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
    for (c, h) in cols.iter().zip(heads) {
        let g = pc.ui.painter().layout_no_wrap(h.to_string(), font(look, 700, m.fs_small), pal.muted);
        pc.ui.painter().galley(pos2(hr.left() + w * c, hr.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    }
    pc.ui.painter().line_segment([pos2(hr.left(), hr.bottom() - 0.5), pos2(hr.right(), hr.bottom() - 0.5)], Stroke::new(1.0, pal.line));
    pc.mark("Pressure for each tool", hr);
    pc.mark("Stabilizer", Rect::from_min_size(pos2(hr.left() + w * cols[5], hr.top()), vec2(w * 0.2, hr.height())));
    for (id, label) in TOOL_LABEL {
        debug_assert!(PEN_TOOLS.contains(&id));
        let Some(t) = s.tool_mut(id) else { continue };
        let (size_ok, opacity_ok, flow_ok) = has(id);
        let (row, _) = pc.ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
        pc.ui.painter().line_segment([pos2(row.left(), row.bottom() - 0.5), pos2(row.right(), row.bottom() - 0.5)], Stroke::new(1.0, pal.line_soft));
        let g = pc.ui.painter().layout_no_wrap(label.to_string(), font(look, 600, m.fs_small), pal.text);
        pc.ui.painter().galley(pos2(row.left(), row.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        let boxes: [(usize, bool, bool, &str); 4] = [(1, t.size, size_ok, "pressure changes size"), (2, t.opacity, opacity_ok, "pressure changes strength"), (3, t.flow, flow_ok, "pressure changes how much"), (4, t.tilt, true, "leaning changes size")];
        for (i, (col, on, can, what)) in boxes.iter().enumerate() {
            let c = pos2(row.left() + w * cols[*col] + 9.0, row.center().y);
            if !can {
                let g = pc.ui.painter().layout_no_wrap("-".into(), font(look, 400, m.fs_small), pal.faint);
                pc.ui.painter().galley(pos2(c.x - g.size().x / 2.0, c.y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                continue;
            }
            let b = Rect::from_center_size(c, vec2(16.0, 16.0));
            let resp = pc.ui.interact(b, Id::unique(("pen-tool-box", id, i)), Sense::click()).on_hover_text(format!("{label}: {what}"));
            crate::app::shell::pointer::hand(&resp);
            pc.ui.painter().rect_filled(b, 4.0, if *on { pal.chosen_bg } else { pal.raised });
            pc.ui.painter().rect_stroke(b, 4.0, Stroke::new(1.0, if *on { pal.chosen_bg } else { pal.line }), StrokeKind::Inside);
            if *on {
                pc.ui.painter().line_segment([pos2(b.left() + 3.5, b.center().y), pos2(b.center().x - 1.0, b.bottom() - 4.0)], Stroke::new(2.0, pal.chosen_fg));
                pc.ui.painter().line_segment([pos2(b.center().x - 1.0, b.bottom() - 4.0), pos2(b.right() - 3.5, b.top() + 4.0)], Stroke::new(2.0, pal.chosen_fg));
            }
            if resp.clicked() {
                match *col {
                    1 => t.size = !t.size,
                    2 => t.opacity = !t.opacity,
                    3 => t.flow = !t.flow,
                    _ => t.tilt = !t.tilt,
                }
            }
        }
        // The stabilizer: a slider with its amount, or Off.
        let track = Rect::from_min_size(pos2(row.left() + w * cols[5], row.center().y - 8.0), vec2((w * 0.14).max(60.0), 16.0));
        let resp = pc.ui.interact(track, Id::unique(("pen-tool-stab", id)), Sense::click_and_drag()).on_hover_text(format!("{label}: stabilizer"));
        crate::app::shell::pointer::hand(&resp);
        let line = Rect::from_center_size(track.center(), vec2(track.width(), 4.0));
        pc.ui.painter().rect_filled(line, 2.0, pal.line);
        let frac = (t.stabilizer / 100.0) as f32;
        pc.ui.painter().rect_filled(Rect::from_min_size(line.min, vec2(line.width() * frac, 4.0)), 2.0, pal.accent);
        pc.ui.painter().circle(pos2(line.left() + line.width() * frac, line.center().y), 6.0, pal.accent, Stroke::new(2.0, Color32::WHITE));
        if resp.dragged() || resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let v = (((pos.x - line.left()) / line.width()).clamp(0.0, 1.0) * 100.0).round() as f64;
                t.stabilizer = v;
                t.stab_set = true;
            }
        }
        let words = if t.stabilizer > 0.0 { format!("{}%", t.stabilizer.round() as i64) } else { "Off".to_string() };
        let g = pc.ui.painter().layout_no_wrap(words, font(look, 400, m.fs_small), pal.muted);
        pc.ui.painter().galley(pos2(track.right() + 8.0, row.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_pen::curve::SOFT;

    #[test]
    fn dragging_a_handle_moves_it_on_the_graph_and_keeps_the_curve_in_bounds() {
        let c = curve_with_handle(&NORMAL, 0, 0.5, 0.9, 0.0, 1.0);
        assert_eq!((c.x1, c.y1), (0.5, 0.9));
        assert_eq!((c.x2, c.y2), (NORMAL.x2, NORMAL.y2));
        // Off the graph is kept on it.
        let c = curve_with_handle(&NORMAL, 1, 2.0, -1.0, 0.0, 1.0);
        assert_eq!((c.x2, c.y2), (1.0, 0.0));
    }

    #[test]
    fn with_a_range_the_handles_sit_inside_it() {
        let spots = handle_spots(&NORMAL, 0.1, 0.9);
        assert!((spots[0].0 - (0.1 + NORMAL.x1 * 0.8)).abs() < 1e-12);
        // Dragging a handle to a spot gives the curve that puts it there.
        let c = curve_with_handle(&NORMAL, 0, spots[0].0, spots[0].1, 0.1, 0.9);
        assert!((c.x1 - NORMAL.x1).abs() < 1e-9);
    }

    #[test]
    fn the_table_offers_what_makes_sense_for_each_tool() {
        assert_eq!(has("brush"), (true, false, false));
        assert_eq!(has("pencil"), (true, true, false));
        assert_eq!(has("airbrush"), (true, false, true));
        assert_eq!(TOOL_LABEL.len(), PEN_TOOLS.len());
        assert!(TOOL_LABEL.iter().all(|(id, _)| PEN_TOOLS.contains(id)));
    }

    #[test]
    fn the_pad_says_which_buttons_are_down() {
        assert_eq!(parts_of(bits::BARREL1 | bits::TIP, false), "barrel button 1");
        assert_eq!(parts_of(bits::BARREL2, true), "eraser end, barrel button 2");
        assert_eq!(parts_of(0, false), "");
    }

    #[test]
    fn a_preset_is_recognised_and_a_nudged_curve_is_custom() {
        assert_eq!(preset_of(&SOFT), Some(Preset::Soft));
        assert!(preset_of(&curve_with_handle(&SOFT, 0, 0.9, 0.1, 0.0, 1.0)).is_none());
    }

    #[test]
    fn samples_on_the_pad_make_a_reading_and_a_line() {
        let mut link = PenLink::default();
        link.state.pad = Some(Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 100.0)));
        let mut s = RawPen { t: 0.0, arrived: 0.0, queued: 0.0, lag: 0.0, pos: Some([120.0, 120.0]), pressure: 0.5, tilt: Some([10.0, 0.0]), twist: None, buttons: bits::TIP | bits::BARREL1, touching: true, eraser: false, in_range: true, device: None, source: Source::X11 };
        link.samples = vec![s];
        s.pos = Some([140.0, 130.0]);
        link.samples.push(s);
        link.take_samples();
        let rd = link.state.reading.clone().unwrap();
        assert_eq!((rd.kind, rd.parts.as_str()), ("a pen", "barrel button 1"));
        assert_eq!(link.state.lines.len(), 1);
        assert_eq!(link.state.lines[0].len(), 2);
        assert_eq!(link.state.live, Some(0.5));
        // Off the pad: nothing is drawn.
        s.pos = Some([10.0, 10.0]);
        link.samples = vec![s];
        link.take_samples();
        assert_eq!(link.state.lines[0].len(), 2);
    }
}

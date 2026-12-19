//! The clone stamp (`src/retouch/tools.ts`): a dab brush on a pixel layer that, instead of laying a colour, copies the picture from a spot
//! you chose. Alt-click (or Ctrl-click) picks the spot; with none picked, the first click does. The stroke is the pixel brush's (a session
//! apart from the layer, one undo step), with a pick that reads the picture `offset` away as it was before the stroke.

use super::session::Session;
use super::{block_of, edge_for, pixel_grid, Gesture};
use crate::app::draw::edit::{active_drawing_plain, active_layer, auto_held_at_frame};
use crate::app::draw::{Cx, Draw};
use fl_dab::retouch::{blur_pick, sharpen_pick, RetouchKind, choose_source, clone_pick, preview_spot, stroke_offset, CloneAim, CloneSample, CloneSettings, Pt};
use fl_dab::sense::SpeedMeter;
use fl_dab::stroke::{DabParams, DabStroke};
use fl_doc::choices::{AskOpts, Choices};
use fl_doc::jv::{f_or, list, s};
use fl_pen::stream::ToolPointer;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

pub const TOOL: &str = "clone-stamp";
/// Lifting the pen: carry on in step, or start again from the spot you chose (asked once, after the first stroke).
pub const ALIGN_CHOICE: &str = "clone.align";

/// The stamp's settings in hand, what it remembers between strokes, and how many strokes have come from this source.
#[derive(Default)]
pub struct CloneState {
    pub settings: CloneSettings,
    pub aim: CloneAim,
    pub strokes: u32,
    /// "Start again" is the answer to what happens when you lift the pen (the window keeps it current, for the overlay).
    pub restart: bool,
}

/// What a stroke in progress keeps for the end: the gap it copied with, and where the pen last was (art pixels).
pub struct CloneRun {
    pub offset: Pt,
    pub last: Pt,
}

/// The things the commands ask the stamp to do (`clone.source.here`, `clone.forget`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloneCmd {
    SourceHere,
    Forget,
}

/// What the canvas draws for the stamp: a cross on the chosen spot, a ring where the next dab copies from, in document pixels.
pub struct CloneMarks {
    pub source: Option<(f64, f64)>,
    pub ring: Option<(f64, f64)>,
    pub radius: f64,
    pub pixel: f64,
}

pub fn aligned(choices: &Choices) -> bool {
    choices.current_choice(ALIGN_CHOICE).as_deref() != Some("restart")
}

/// Everything you can see, as it looks (no page colour, no camera), at the layer's own pixel size: the picture the stamp copies from when it
/// is set to "everything you see". Drawn once when the stroke begins, so the copy is of the picture before the stroke.
pub fn visible_snapshot(store: &fl_doc::store::Store, ps: f64, frame: f64) -> Option<(usize, usize, Vec<u8>)> {
    let doc = store.doc();
    let (dw, dh) = (f_or(doc, "width", 1.0), f_or(doc, "height", 1.0));
    let opts = fl_render::RenderOptions { background: false, camera: false, ..Default::default() };
    let view = fl_render::View::export(dw, dh, 1.0 / ps);
    let scene = fl_render::build_scene_blobs(doc, &store.blobs, frame, &opts, &view);
    let img = fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: false }).ok()?;
    Some((img.width as usize, img.height as usize, img.rgba))
}

fn reader_of(w: usize, h: usize, px: Vec<u8>) -> Box<dyn Fn(i64, i64) -> [u8; 4]> {
    Box::new(move |x, y| {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return [0; 4];
        }
        let i = (y as usize * w + x as usize) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    })
}

impl Draw {
    /// The pen came down with the blur or the sharpen brush: dabs that soften or crisp up what is under them, as the layer was before the stroke.
    pub(in crate::app::draw) fn soften_down(&mut self, kind: RetouchKind, e: &ToolPointer, cx: &mut Cx) {
        let what = if kind == RetouchKind::Blur { "The blur brush" } else { "The sharpen brush" };
        let (li, problem) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            return self.say(p);
        }
        let layer = list(cx.store.doc(), "layers")[li.expect("a layer when there is no problem")].clone();
        if s(&layer, "kind") != Some("pixel") {
            self.hints.push(format!("{what} works on pixels, so it needs a pixel layer. Pick one in the timeline first."));
            return;
        }
        let ui = cx.store.ui();
        let grid = pixel_grid(cx.store.doc(), &layer);
        let fresh = auto_held_at_frame(&layer, ui.frame);
        let drawing = active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame);
        let mut g = self.soften_gesture(kind, &layer, drawing, grid, fresh, cx);
        g.add(e, cx);
        let size = g.brush.size;
        self.dab.gesture = Some(g);
        self.live_changed = true;
        // It only changes what is there, so a held frame on another board is worked on as a copy, as rubbing out is.
        self.across_begin(crate::app::draw::across::Kind::Soften(kind), size, false, &layer, e, cx);
    }

    /// The blur or sharpen stroke on a layer, not yet fed: on `drawing` (its block is the start), on a grid `(w, h)` of art pixels.
    fn soften_gesture(&self, kind: RetouchKind, layer: &Value, drawing: Option<&Value>, (w, h): (usize, usize), fresh: bool, cx: &Cx) -> Gesture {
        let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
        let (block, from) = block_of(drawing, &cx.store.blobs, fresh);
        let session = Rc::new(RefCell::new(Session::new(w, h, ps, block)));
        let settings = if kind == RetouchKind::Blur { self.dab.blur.clone() } else { self.dab.sharpen.clone() };
        let brush = settings.brush();
        let read = session_reader(&session);
        let mut p = DabParams::new(brush.clone(), [0, 0, 0, 255], edge_for(false));
        p.pick = Some(if kind == RetouchKind::Blur { blur_pick(read, w as i64, h as i64, settings.amount) } else { sharpen_pick(read, w as i64, h as i64, settings.amount) });
        p.wrap = false;
        let stroke = DabStroke::new(super::session::SessionSurface(session.clone()), p);
        Gesture { stroke, session, from, meter: SpeedMeter::new(), pixel_size: ps, brush, label: kind.undo().into(), run: None }
    }

    /// The part of a blur or sharpen stroke on another board: begun where the path began and brought up to the pointer.
    pub(in crate::app::draw) fn soften_part(&mut self, kind: RetouchKind, target: &crate::app::draw::across::Target, trail: &[ToolPointer], offset: (f64, f64), cx: &mut Cx) -> Option<crate::app::draw::across::Body> {
        let drawing = fl_format::packed::drawing_plain(cx.store.doc(), &target.drawing_id);
        let mut g = self.soften_gesture(kind, &target.layer, drawing, target.grid, target.blank, cx);
        for e in trail {
            g.add(&crate::app::draw::across::Across::shifted(e, offset), cx);
        }
        Some(crate::app::draw::across::Body::Dab(Box::new(g)))
    }

    /// The pen came down with the clone stamp.
    pub(in crate::app::draw) fn clone_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let (li, problem) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            return self.say(p);
        }
        let layer = list(cx.store.doc(), "layers")[li.expect("a layer when there is no problem")].clone();
        if s(&layer, "kind") != Some("pixel") {
            self.hints.push("The clone stamp works on pixels, so it needs a pixel layer. Pick one in the timeline first.".into());
            return;
        }
        let ps = f_or(&layer, "pixelSize", 1.0).max(1.0);
        let at = Pt { x: e.x / ps, y: e.y / ps };
        let carry_on = aligned(cx.choices);
        // Alt-click (or Ctrl-click) chooses where to copy from. With nothing chosen yet, the first click does.
        if e.alt || e.modifier || self.dab.clone.aim.source.is_none() {
            self.dab.clone.aim = choose_source(at);
            self.dab.clone.strokes = 0;
            self.hints.push(if e.alt || e.modifier { "Copying from here. Now paint where you want the copy.".into() } else { "Copying from here. Now paint where you want the copy. Alt-click picks a new spot.".into() });
            self.live_changed = true;
            return;
        }
        let Some(offset) = stroke_offset(&self.dab.clone.aim, at, carry_on) else { return };
        let ui = cx.store.ui();
        let (w, h) = pixel_grid(cx.store.doc(), &layer);
        let fresh = auto_held_at_frame(&layer, ui.frame);
        let (block, from) = block_of(active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame), &cx.store.blobs, fresh);
        let frame = ui.frame;
        let session = Rc::new(RefCell::new(Session::new(w, h, ps, block)));
        let settings = self.dab.clone.settings.clone();
        let read: Box<dyn Fn(i64, i64) -> [u8; 4]> = match settings.sample {
            CloneSample::Visible => match visible_snapshot(cx.store, ps, frame) {
                Some((sw, sh, px)) => reader_of(sw, sh, px),
                None => session_reader(&session),
            },
            CloneSample::Layer => session_reader(&session),
        };
        let brush = settings.brush();
        let mut p = DabParams::new(brush.clone(), [0, 0, 0, 255], edge_for(false));
        p.pick = Some(clone_pick(read, offset));
        p.wrap = false;
        // Inside the selection, and across the mirror lines, as every other stroke on a pixel layer.
        {
            let mut raw = session.borrow_mut();
            self.dab_guards(&mut raw, &mut p, w, h, true);
        }
        let stroke = DabStroke::new(super::session::SessionSurface(session.clone()), p);
        let mut g = Gesture { stroke, session, from, meter: SpeedMeter::new(), pixel_size: ps, brush, label: "Clone".into(), run: Some(CloneRun { offset, last: at }) };
        g.add(e, cx);
        self.dab.gesture = Some(g);
        self.live_changed = true;
    }

    /// The pen lifted after a clone: the gap is kept for "carry on", and the first time round the question is asked (once, then remembered).
    pub(in crate::app::draw) fn clone_done(&mut self, offset: Pt, cx: &Cx) {
        self.dab.clone.aim.offset = Some(offset);
        self.dab.clone.strokes += 1;
        if self.dab.clone.strokes == 1 {
            let _ = cx.choices.with_choice(ALIGN_CHOICE, |_| {}, &AskOpts::default());
        }
    }

    /// `clone.source.here` and `clone.forget`.
    pub fn clone_cmd(&mut self, c: CloneCmd, cx: &mut Cx) {
        self.live_changed = true;
        match c {
            CloneCmd::Forget => {
                self.dab.clone.aim = CloneAim::default();
                self.dab.clone.strokes = 0;
            }
            CloneCmd::SourceHere => {
                let (li, _) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
                let Some(layer) = li.map(|i| list(cx.store.doc(), "layers")[i].clone()).filter(|l| s(l, "kind") == Some("pixel")) else {
                    self.hints.push("The clone stamp works on pixels, so it needs a pixel layer. Pick one in the timeline first.".into());
                    return;
                };
                let Some((hx, hy)) = self.hover else {
                    self.hints.push("Move the pointer over the picture first, then choose the spot to copy from.".into());
                    return;
                };
                let ps = f_or(&layer, "pixelSize", 1.0).max(1.0);
                self.dab.clone.aim = choose_source(Pt { x: hx / ps, y: hy / ps });
                self.dab.clone.strokes = 0;
                self.hints.push("Copying from here. Now paint where you want the copy.".into());
            }
        }
    }

    /// The cross and ring the canvas draws while the clone stamp is in hand.
    pub fn clone_marks(&self, store: &fl_doc::store::Store) -> Option<CloneMarks> {
        let (li, _) = active_layer(store.doc(), store.ui().active_layer_id.as_deref());
        let layer = list(store.doc(), "layers").get(li?)?;
        if s(layer, "kind") != Some("pixel") {
            return None;
        }
        let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
        let c = &self.dab.clone;
        let source = c.aim.source.map(|p| ((p.x + 0.5) * ps, (p.y + 0.5) * ps));
        let now = match (&self.dab.gesture, self.hover) {
            (Some(g), _) => g.run.as_ref().map(|r| Pt { x: r.last.x + r.offset.x, y: r.last.y + r.offset.y }),
            (None, Some((hx, hy))) => preview_spot(&c.aim, Pt { x: hx / ps, y: hy / ps }, !c.restart),
            _ => None,
        };
        let ring = now.map(|p| (p.x * ps, p.y * ps));
        Some(CloneMarks { source, ring, radius: (c.settings.size * ps / 2.0).max(1.0), pixel: ps })
    }
}

fn session_reader(session: &Rc<RefCell<Session>>) -> Box<dyn Fn(i64, i64) -> [u8; 4]> {
    let session = session.clone();
    Box::new(move |x, y| {
        let sb = session.borrow();
        if x < 0 || y < 0 || x >= sb.width as i64 || y >= sb.height as i64 {
            return [0; 4];
        }
        sb.base_at(x as usize, y as usize)
    })
}

use crate::app::ask::{Queue, ToastOpts};
use crate::app::draw::clip::ToolCmd;
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::tool_options::ToolState;
use fl_doc::store::{Store, UiPatch};

fn set_tool(store: &Rc<RefCell<Store>>, tool: &str) {
    if let Ok(mut s) = store.try_borrow_mut() {
        s.set_ui(UiPatch { tool: Some(tool.to_string()), ..Default::default() });
    }
}

fn on_pixel(store: &Store) -> bool {
    crate::app::draw::on_pixel_layer(store)
}

/// The clone stamp's commands (`src/retouch/commands.ts`): the tool, choosing the source without Alt, forgetting it, where to copy from,
/// and what lifting the pen does. Each one picks the tool first, so the answer shows.
pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, tools: &Rc<RefCell<ToolState>>, cmds: &Rc<RefCell<Vec<ToolCmd>>>, choices: &Choices, asks: &Queue) {
    let pick = |store: &Rc<RefCell<Store>>| {
        if let Ok(mut s) = store.try_borrow_mut() {
            s.set_ui(UiPatch { tool: Some(TOOL.to_string()), ..Default::default() });
        }
    };
    let (st, st2, st3) = (store.clone(), store.clone(), store.clone());
    table.register(
        "tools.clone-stamp",
        Handler::new(move || pick(&st)).checked(move || st2.try_borrow().map(|s| s.ui().tool == TOOL).unwrap_or(false)).enabled(move || st3.try_borrow().map(|s| on_pixel(&s)).unwrap_or(true)),
    );
    // The blur and the sharpen brushes: picking the tool.
    for kind in [RetouchKind::Blur, RetouchKind::Sharpen] {
        let (st, st2, st3) = (store.clone(), store.clone(), store.clone());
        table.register(&format!("tools.{}", kind.tool()), Handler::new(move || set_tool(&st, kind.tool())).checked(move || st2.try_borrow().map(|s| s.ui().tool == kind.tool()).unwrap_or(false)).enabled(move || st3.try_borrow().map(|s| on_pixel(&s)).unwrap_or(true)));
    }
    for (id, cmd) in [("clone.source.here", CloneCmd::SourceHere), ("clone.forget", CloneCmd::Forget)] {
        let (st, st2, q) = (store.clone(), store.clone(), cmds.clone());
        let h = Handler::new(move || {
            pick(&st);
            q.borrow_mut().push(ToolCmd::Clone(cmd));
        });
        let h = h.enabled(move || st2.try_borrow().map(|s| on_pixel(&s)).unwrap_or(true));
        table.register(id, h);
    }
    for sample in [CloneSample::Layer, CloneSample::Visible] {
        let (st, ts, ts2, q) = (store.clone(), tools.clone(), tools.clone(), asks.clone());
        let h = Handler::new(move || {
            pick(&st);
            ts.borrow_mut().set_clone(|c| c.sample = sample);
            q.toast(if sample == CloneSample::Layer { "The clone stamp copies from this layer only." } else { "The clone stamp copies from everything you can see." }, ToastOpts::default());
        })
        .checked(move || ts2.borrow().clone_stamp.sample == sample);
        let st3 = store.clone();
        table.register(&format!("clone.sample.{}", sample.id()), h.enabled(move || st3.try_borrow().map(|s| on_pixel(&s)).unwrap_or(true)));
    }
    for (id, answer) in [("aligned", "aligned"), ("restart", "restart")] {
        let (st, c, c2, q) = (store.clone(), choices.clone(), choices.clone(), asks.clone());
        let h = Handler::new(move || {
            pick(&st);
            c.set_choice(ALIGN_CHOICE, Some(answer));
            q.toast(if answer == "aligned" { "Cloning carries on in step after you lift the pen." } else { "Cloning starts from the source again after you lift the pen." }, ToastOpts::default());
        })
        .checked(move || c2.current_choice(ALIGN_CHOICE).as_deref() == Some(answer));
        let st3 = store.clone();
        table.register(&format!("clone.align.{id}"), h.enabled(move || st3.try_borrow().map(|s| on_pixel(&s)).unwrap_or(true)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::draw::Tool;
    use fl_doc::owners::Owners;
    use fl_doc::store::Store;
    use fl_pen::buttons::PointerType;
    use fl_pen::settings::PenSettings;
    use serde_json::json;

    const W: usize = 96;
    const H: usize = 64;

    fn ptr(x: f64, y: f64, t: f64, alt: bool) -> ToolPointer {
        ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None }
    }

    struct Run {
        store: Store,
        draw: Draw,
        choices: Choices,
        pen: PenSettings,
    }

    impl Run {
        fn new() -> Run {
            let mut l = fl_doc::doc::new_pixel_layer("Pixels", 1.0);
            l["id"] = json!("l1");
            let doc = json!({"format": "frameling", "version": 5, "id": "d1", "name": "t", "width": W, "height": H, "fps": 12, "length": 4, "background": "#ffffff",
                "layers": [l], "drawings": {}, "clips": [], "markers": [], "swatches": []});
            let mut store = Store::new(doc);
            store.set_ui_with(|ui| {
                ui.tool = "pencil".into();
                ui.color = "#d64034".into();
            });
            let (_, defs) = crate::app::shell::data::load_catalogue();
            let choices = Choices::new(Owners::new(), None);
            for d in defs {
                choices.register_choice(d);
            }
            let mut draw = Draw::new();
            draw.dab.clone.settings = CloneSettings { size: 6.0, hardness: 1.0, spacing: 0.25, ..Default::default() };
            Run { store, draw, choices, pen: PenSettings::default() }
        }

        fn stroke(&mut self, tool: &str, pts: &[(f64, f64)], alt_first: bool) {
            let t = Tool::of(tool).unwrap();
            let mut cx = Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom: 1.0, camera: false };
            let p = |i: usize| ptr(pts[i].0, pts[i].1, 10.0 + i as f64 * 8.0, alt_first && i == 0);
            self.draw.down(t, &p(0), &mut cx);
            for i in 1..pts.len() - 1 {
                self.draw.move_to(&p(i), &mut cx);
            }
            if pts.len() > 1 {
                self.draw.up(&p(pts.len() - 1), &mut cx);
            } else {
                self.draw.up(&p(0), &mut cx);
            }
            self.draw.frame(&mut cx);
        }

        fn at(&self, x: usize, y: usize) -> [u8; 4] {
            let d = self.store.doc()["drawings"].as_object().and_then(|d| d.values().next());
            let Some(d) = d else { return [0; 4] };
            let key = d["pixels"]["$blob"].as_str().unwrap();
            let (ox, oy) = (d["x"].as_i64().unwrap_or(0), d["y"].as_i64().unwrap_or(0));
            let (w, h) = (d["width"].as_i64().unwrap(), d["height"].as_i64().unwrap());
            let (bx, by) = (x as i64 - ox, y as i64 - oy);
            if bx < 0 || by < 0 || bx >= w || by >= h {
                return [0; 4];
            }
            let b = self.store.blobs.get(key).unwrap();
            let i = ((by * w + bx) * 4) as usize;
            [b[i], b[i + 1], b[i + 2], b[i + 3]]
        }
    }

    fn some_ink(run: &mut Run) {
        run.store.set_ui_with(|ui| ui.tool = "pencil".into());
        run.stroke("pencil", &[(10.0, 10.0), (20.0, 10.0), (30.0, 10.0)], false);
    }

    #[test]
    fn the_first_click_only_chooses_the_source_and_the_next_stroke_copies_from_it() {
        let mut run = Run::new();
        some_ink(&mut run);
        assert_eq!(run.at(20, 10)[3], 255, "the pencil put ink there");
        let before = run.store.doc()["drawings"].clone();
        run.stroke(TOOL, &[(20.0, 10.0)], false);
        assert_eq!(run.store.doc()["drawings"], before, "choosing a spot does not paint");
        assert_eq!(run.draw.dab.clone.aim.source, Some(Pt { x: 20.0, y: 10.0 }));
        // Paint on the empty row below: the copy of the inked row lands 30 rows down.
        run.stroke(TOOL, &[(20.0, 40.0), (21.0, 40.0), (22.0, 40.0)], false);
        let got = run.at(21, 40);
        assert_eq!(got, run.at(21 + 0, 10), "the copy is the pixel the gap away");
        assert_eq!(run.at(21, 40)[3], 255);
        assert_eq!(run.at(60, 40)[3], 0, "nothing far from the stroke");
    }

    #[test]
    fn alt_picks_a_new_source_and_forgetting_clears_it() {
        let mut run = Run::new();
        some_ink(&mut run);
        run.stroke(TOOL, &[(20.0, 10.0)], false);
        run.stroke(TOOL, &[(80.0, 50.0)], true);
        assert_eq!(run.draw.dab.clone.aim.source, Some(Pt { x: 80.0, y: 50.0 }));
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.clone_cmd(CloneCmd::Forget, &mut cx);
        assert_eq!(run.draw.dab.clone.aim, CloneAim::default());
    }

    #[test]
    fn a_stroke_is_one_undo_step_called_clone_and_the_gap_is_kept_for_the_next() {
        let mut run = Run::new();
        some_ink(&mut run);
        run.stroke(TOOL, &[(20.0, 10.0)], false);
        run.stroke(TOOL, &[(20.0, 40.0), (21.0, 40.0)], false);
        assert_eq!(run.draw.dab.clone.aim.offset, Some(Pt { x: 0.0, y: -30.0 }));
        assert_eq!(run.draw.dab.clone.strokes, 1);
        assert_eq!(run.store.undo_label(), Some("Clone"));
    }

    #[test]
    fn the_stamp_paints_only_inside_a_selection() {
        let mut run = Run::new();
        some_ink(&mut run);
        run.stroke(TOOL, &[(20.0, 10.0)], false);
        // Select the left half of the empty row below, then paint across all of it.
        let mut m = fl_pixel::mask::Mask::empty(W, H);
        for y in 0..H {
            for x in 0..30 {
                m.bits[y * W + x] = 1;
            }
        }
        run.draw.px.sel = Some(m);
        run.stroke(TOOL, &[(10.0, 40.0), (20.0, 40.0), (30.0, 40.0), (40.0, 40.0), (50.0, 40.0)], false);
        assert_eq!(run.at(20, 40)[3], 255, "inside the selection it copies");
        assert_eq!(run.at(40, 40)[3], 0, "outside the selection it leaves the picture alone");
    }

    #[test]
    fn the_stamp_lays_its_copy_across_the_mirror_line_too() {
        let mut run = Run::new();
        some_ink(&mut run);
        run.stroke("pencil", &[(66.0, 10.0), (80.0, 10.0), (90.0, 10.0)], false);
        run.stroke(TOOL, &[(20.0, 10.0)], false);
        run.draw.px.opts.symmetry = fl_pixel::ink::Symmetry::H;
        run.draw.px.opts.axis_x = Some(48.0);
        run.stroke(TOOL, &[(20.0, 40.0), (21.0, 40.0), (22.0, 40.0)], false);
        assert_eq!(run.at(21, 40)[3], 255, "the copy lands where you painted");
        assert_eq!(run.at(96 - 1 - 21, 40)[3], 255, "and the same copy across the line");
    }
}

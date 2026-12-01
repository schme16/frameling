//! The rig's tools without the picture: what a press, drag and lift do with the Add, Edit and Remove bone tools, the Pose tool and the
//! weights brush (today's `src/rig/tools.ts` and `weightsTool.ts`), and the rig state that isn't in the document (the picked bone, what
//! dragging does, the look of bones). The picture of bones and heat on the canvas is the app's (`fl-app/src/app/rig`).
//!
//! Held to `native/goldens/rig-ops` (`test/native/rig-ops.gen.test.ts`): pointer scripts run through today's real tool objects and
//! store, and what the document, Undo and Redo hold after each event.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use serde_json::Value;

use fl_geom::js::{hypot, max, min};

use crate::choices::{AskOpts, Choices, Gently};
use crate::doc::find_layer;
use crate::jv::{has, list, s, s_or_empty};
use crate::rig::{rig_pose_at, rig_state, RigState};
use crate::rig_ops::{add_bone, child_bones, current_rig, delete_bone, ensure_rig, move_joint, needs_new_pose_key, paint_dab, paint_target, set_pin, set_pose, Brush};
use crate::rig_tools::{aim_bone, apply_pins, capture_pins, descendants, ik_chain, move_bone, next_bone_from, solve_ik, step_bone, stretch_bone, PinHold, Pt};
use crate::shape_kinds::ShapeKinds;
use crate::store::Store;

/// `PoseGrab`: what a drag or click with the Pose tool does. Shift (stretch) and Alt (pin) still switch for a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoseGrab {
    Turn,
    Stretch,
    Pin,
}

/// `BoneLook`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoneLook {
    Kite,
    Capsule,
}

/// `RigUi`: the bits of the rig that aren't in the document.
#[derive(Debug, Clone, PartialEq)]
pub struct RigUi {
    pub selected: Option<String>,
    pub grab: PoseGrab,
    pub look: BoneLook,
}

impl Default for RigUi {
    fn default() -> RigUi {
        RigUi { selected: None, grab: PoseGrab::Turn, look: BoneLook::Kite }
    }
}

/// What a tool is told about a point: document pixels and the keys held.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Ptr {
    pub x: f64,
    pub y: f64,
    pub shift: bool,
    pub alt: bool,
    /// Ctrl, or Cmd on a Mac.
    pub modifier: bool,
}

impl Ptr {
    pub fn at(x: f64, y: f64) -> Ptr {
        Ptr { x, y, ..Default::default() }
    }
}

/// `Part`: which part of a bone a point is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Tip,
    Base,
    Body,
}

/// The tools' ids.
pub const TOOL_IDS: [&str; 5] = ["bone", "bone-edit", "bone-remove", "pose", "weights"];

pub fn handles(tool: &str) -> bool {
    TOOL_IDS.contains(&tool)
}

fn dist(a: Pt, b: Pt) -> f64 {
    hypot(a.0 - b.0, a.1 - b.1)
}

/// `hitBone`: the bone part under a point, nearest first: handles beat bodies, and later (child) bones beat earlier ones.
pub fn hit_bone(rig: &Value, st: &RigState, p: Pt, zoom: f64, prefer: Option<&str>) -> Option<(String, Part)> {
    let r = 8.0 / zoom;
    let mut order: Vec<&crate::rig::BoneState> = st.bones.iter().rev().collect();
    if let Some(pr) = prefer.and_then(|id| st.get(id)) {
        order.insert(0, pr);
    }
    for b in &order {
        if dist(p, b.tip) <= r {
            return Some((b.id.clone(), Part::Tip));
        }
    }
    // Where joints share a point (hips and thighs), the root wins, so dragging it moves the whole skeleton.
    let is_root = |id: &str| list(rig, "bones").iter().find(|b| s(b, "id") == Some(id)).is_none_or(|b| s(b, "parent").is_none());
    let bases = order.iter().filter(|b| is_root(&b.id)).chain(order.iter().filter(|b| !is_root(&b.id)));
    for b in bases {
        if dist(p, b.base) <= r {
            return Some((b.id.clone(), Part::Base));
        }
    }
    for b in &order {
        let (dx, dy) = (b.tip.0 - b.base.0, b.tip.1 - b.base.1);
        let l2 = {
            let l = dx * dx + dy * dy;
            if l != 0.0 && !l.is_nan() { l } else { 1.0 }
        };
        let t = ((p.0 - b.base.0) * dx + (p.1 - b.base.1) * dy) / l2;
        if !(0.0..=1.0).contains(&t) {
            continue;
        }
        let d = hypot(p.0 - (b.base.0 + dx * t), p.1 - (b.base.1 + dy * t));
        let half = max(6.0 / zoom, min(l2.sqrt() * 0.14, 14.0 / zoom));
        if d <= half {
            return Some((b.id.clone(), Part::Body));
        }
    }
    None
}

/// What the bone tools are doing with the pointer.
#[derive(Debug, Clone, PartialEq)]
pub enum BoneDrag {
    New { rig_id: String, from: Pt, to: Pt, parent: Option<String> },
    Joint { rig_id: String, id: String, tip: bool, moved: bool },
}

/// `PoseDrag`.
#[derive(Debug, Clone)]
pub struct PoseDrag {
    pub rig_id: String,
    pub id: String,
    pub part: Part,
    pub start: Pt,
    pub pose0: Value,
    pub holds: Vec<(String, PinHold)>,
    pub chain: Vec<String>,
    /// Shift-drag on a tip: squash or stretch the bone instead of bending the chain.
    pub stretch: bool,
}

/// `dragPose`: the pose for the drag so far, always worked out from where the drag began, so nothing drifts.
pub fn drag_pose(rig: &Value, d: &PoseDrag, p: Pt) -> Value {
    let Some(b) = list(rig, "bones").iter().find(|x| s(x, "id") == Some(d.id.as_str())) else { return d.pose0.clone() };
    let (pose, skip): (Value, Vec<String>);
    if d.stretch {
        pose = stretch_bone(rig, &d.pose0, &d.id, p);
        skip = descendants(rig, &d.id);
    } else if d.part == Part::Base && s(b, "parent").is_none() {
        // The root's joint moves the whole skeleton; pinned feet stay planted.
        pose = move_bone(rig, &d.pose0, &d.id, p.0 - d.start.0, p.1 - d.start.1);
        skip = vec![d.id.clone()];
    } else if d.part == Part::Tip && d.chain.len() > 1 {
        pose = solve_ik(rig, &d.pose0, &d.chain, p, None);
        skip = descendants(rig, &d.chain[0]);
    } else {
        let pivot = if d.part == Part::Base { s(b, "parent").unwrap_or(&d.id).to_string() } else { d.id.clone() };
        pose = aim_bone(rig, &d.pose0, &pivot, d.start, p);
        skip = descendants(rig, &pivot);
    }
    apply_pins(rig, &pose, &d.holds, &skip)
}

/// What the weight brush is doing.
#[derive(Debug, Clone, Default)]
pub struct WeightsState {
    pub brush: Brush,
    /// The stroke in hand: its key and where the last dab was.
    painting: Option<(String, Pt)>,
    /// Strokes so far, for their keys.
    stroke: u32,
    pub cursor: Option<Pt>,
    /// 'heat' or 'gold' look of the heat map.
    pub gold: bool,
}

/// Something done later, when a question is answered.
#[derive(Debug, Clone)]
enum Req {
    Delete { rig_id: String, id: String, branch: bool },
    Undo,
    Hint(String),
}

/// What a tool needs from the app while it is told what the pointer did.
pub struct RigCx<'a> {
    pub store: &'a mut Store,
    pub kinds: &'a ShapeKinds,
    pub choices: &'a Choices,
    /// Screen pixels per document pixel.
    pub zoom: f64,
    /// Words for the canvas to show near the cursor.
    pub hints: Vec<String>,
}

/// Every rig tool's state.
pub struct RigTools {
    pub ui: RigUi,
    pub bone_drag: Option<BoneDrag>,
    pub hover: Option<String>,
    pub pose_drag: Option<PoseDrag>,
    pub weights: WeightsState,
    reqs: Rc<RefCell<VecDeque<Req>>>,
}

impl Default for RigTools {
    fn default() -> RigTools {
        RigTools::new()
    }
}

const DRAG_PX: f64 = 4.0;
const NO_MESH: &str = "Pick a layer that bends with the bones first: Rigging > Bend this layer with the bones.";

impl RigTools {
    pub fn new() -> RigTools {
        RigTools { ui: RigUi::default(), bone_drag: None, hover: None, pose_drag: None, weights: WeightsState::default(), reqs: Rc::default() }
    }

    /// A new drawing has no bone picked. The grab and look are choices, so they stay.
    pub fn fresh_drawing(&mut self) {
        self.ui.selected = None;
    }

    // ------------------------------------------------------------ small things the tools share

    fn rig_layer(cx: &RigCx) -> Option<Value> {
        current_rig(cx.store.doc(), cx.store.ui().active_layer_id.as_deref()).cloned()
    }

    /// `stateNow`: where every bone is at the playhead.
    pub fn state_now(cx: &RigCx, rig: &Value) -> RigState {
        rig_state(&rig["rig"], &rig_pose_at(cx.store.doc(), rig, cx.store.ui().frame))
    }

    fn glide(choices: &Choices) -> bool {
        choices.current_choice("rig.newPose").as_deref() != Some("hold")
    }

    // ------------------------------------------------------------ pointer events

    pub fn down(&mut self, tool: &str, e: &Ptr, cx: &mut RigCx) {
        match tool {
            "bone" => self.start_bone(e, cx, Job::Add),
            "bone-edit" => self.start_bone(e, cx, Job::Edit),
            "bone-remove" => self.start_bone(e, cx, Job::Remove),
            "pose" => self.pose_down(e, cx),
            "weights" => self.weights_down(e, cx),
            _ => {}
        }
    }

    pub fn moved(&mut self, tool: &str, e: &Ptr, cx: &mut RigCx) {
        match tool {
            "bone" | "bone-edit" | "bone-remove" => {
                match &mut self.bone_drag {
                    Some(BoneDrag::New { to, .. }) => *to = (e.x, e.y),
                    Some(BoneDrag::Joint { rig_id, id, tip, moved }) => {
                        *moved = true;
                        move_joint(cx.store, rig_id, id, *tip, (e.x, e.y));
                    }
                    None => {}
                }
            }
            "pose" => {
                let Some(d) = &self.pose_drag else { return };
                let Some(rig) = cx.store.doc()["layers"].as_array().and_then(|a| a.iter().find(|l| s(l, "id") == Some(d.rig_id.as_str()))).cloned() else { return };
                if !has(&rig, "rig") {
                    return;
                }
                let pose = drag_pose(&rig["rig"], d, (e.x, e.y));
                let key = format!("rig-pose-{}", d.id);
                set_pose(cx.store, &d.rig_id, &pose, "Pose bones", Some(&key), Self::glide(cx.choices));
            }
            "weights" => {
                self.weights.cursor = Some((e.x, e.y));
                self.stroke_to((e.x, e.y), e.alt, cx);
            }
            _ => {}
        }
    }

    pub fn up(&mut self, tool: &str, e: &Ptr, cx: &mut RigCx) {
        match tool {
            "bone" | "bone-edit" | "bone-remove" => {
                let d = self.bone_drag.take();
                if let Some(BoneDrag::New { rig_id, from, parent, .. }) = d {
                    let far = dist(from, (e.x, e.y)) * cx.zoom;
                    if far < DRAG_PX {
                        // A click: picks (or clears) the bone under it.
                        let hit = Self::rig_layer(cx).and_then(|rig| hit_bone(&rig["rig"], &Self::state_now(cx, &rig), (e.x, e.y), cx.zoom, None));
                        self.ui.selected = hit.map(|h| h.0);
                    } else {
                        let rig_id = if rig_id.is_empty() { ensure_rig(cx.store) } else { rig_id };
                        let first = Self::rig_layer(cx).is_none_or(|r| list(&r["rig"], "bones").is_empty());
                        let id = add_bone(cx.store, &rig_id, from, (e.x, e.y), parent.as_deref(), None);
                        if let Some(id) = id {
                            self.ui.selected = Some(id);
                        }
                        if first {
                            cx.hints.push("Nice, your first bone! Keep drawing from its tip to make a chain.".into());
                        }
                    }
                }
            }
            "pose" => self.pose_drag = None,
            "weights" => self.weights.painting = None,
            _ => {}
        }
    }

    pub fn hover_to(&mut self, tool: &str, e: &Ptr, cx: &mut RigCx) {
        match tool {
            "bone" | "bone-edit" | "bone-remove" | "pose" => {
                let h = Self::rig_layer(cx).and_then(|rig| hit_bone(&rig["rig"], &Self::state_now(cx, &rig), (e.x, e.y), cx.zoom, None)).map(|h| h.0);
                self.hover = h;
            }
            "weights" => self.weights.cursor = Some((e.x, e.y)),
            _ => {}
        }
    }

    pub fn cancel(&mut self) {
        self.bone_drag = None;
        self.pose_drag = None;
        self.weights.painting = None;
    }

    pub fn leave(&mut self) {
        self.hover = None;
        self.weights.cursor = None;
    }

    // ------------------------------------------------------------ the bone tools

    fn start_bone(&mut self, e: &Ptr, cx: &mut RigCx, job: Job) {
        let rig = Self::rig_layer(cx);
        let st = rig.as_ref().map(|r| Self::state_now(cx, r));
        let hit = rig.as_ref().zip(st.as_ref()).and_then(|(r, st)| hit_bone(&r["rig"], st, (e.x, e.y), cx.zoom, self.ui.selected.as_deref()));
        if job == Job::Remove {
            // One click takes the bone under the pointer away (one undo step), whichever part of it is hit.
            match (&rig, &hit) {
                (Some(r), Some((id, _))) => self.remove_bone(cx, &s_or_empty(r, "id").to_string(), id),
                _ => {
                    if rig.as_ref().is_none_or(|r| list(&r["rig"], "bones").is_empty()) {
                        cx.hints.push("There are no bones to remove yet.".into());
                    }
                }
            }
            return;
        }
        // Alt switches between drawing and editing for a moment (the old way, still here).
        let adjust = (job == Job::Edit) != e.alt;
        if let (Some((id, part)), Some(r), true) = (&hit, &rig, adjust) {
            self.ui.selected = Some(id.clone());
            if *part != Part::Body {
                self.bone_drag = Some(BoneDrag::Joint { rig_id: s_or_empty(r, "id").to_string(), id: id.clone(), tip: *part == Part::Tip, moved: false });
            }
            return;
        }
        // Drawing a new bone: from a bone's tip it hangs from that bone, from its body it branches off it there.
        let mut from: Pt = (e.x, e.y);
        let mut parent: Option<String> = None;
        if let (Some((id, part)), Some(st), Some(r)) = (&hit, &st, &rig) {
            if let Some(b) = st.get(id) {
                match part {
                    Part::Tip => from = b.tip,
                    Part::Base => from = b.base,
                    Part::Body => {}
                }
                // From a joint it hangs from the same parent, except at a root's joint, where it hangs from the root (legs from the hips).
                let own_parent = list(&r["rig"], "bones").iter().find(|x| s(x, "id") == Some(id.as_str())).and_then(|x| s(x, "parent")).map(str::to_string);
                parent = if *part == Part::Base && own_parent.is_some() { own_parent } else { Some(id.clone()) };
            }
        }
        let rig_id = rig.as_ref().map(|r| s_or_empty(r, "id").to_string()).unwrap_or_default();
        self.bone_drag = Some(BoneDrag::New { rig_id, from, to: from, parent });
    }

    /// The bones that go with a removal from `id`: just it, or its whole branch, by the remembered answer.
    pub fn doomed_by(&self, rig: &Value, id: &str, choices: &Choices) -> Vec<String> {
        if choices.current_choice("rig.removeBone").as_deref() == Some("branch") {
            descendants(&rig["rig"], id)
        } else {
            vec![id.to_string()]
        }
    }

    /// `removeBone`: removes a bone. If bones hang from it, the first time asks (gently: it does the usual thing at once and says so, with
    /// a Change button) whether they stay or go too, then remembers. Everything is one undo step.
    pub fn remove_bone(&mut self, cx: &mut RigCx, rig_id: &str, id: &str) {
        let Some(rig) = Self::rig_layer(cx) else { return };
        if s(&rig, "id") != Some(rig_id) || !list(&rig["rig"], "bones").iter().any(|b| s(b, "id") == Some(id)) {
            return;
        }
        let kids = child_bones(&rig["rig"], id).len();
        let q = self.reqs.clone();
        let (rid, bid) = (rig_id.to_string(), id.to_string());
        let undo_q = self.reqs.clone();
        let undo: Rc<dyn Fn()> = Rc::new(move || undo_q.borrow_mut().push_back(Req::Undo));
        let opts = AskOpts { matters: Some(kids > 0), gently: Some(Gently::Undo(Some(undo))) };
        let _ = cx.choices.with_choice("rig.removeBone", move |v| q.borrow_mut().push_back(Req::Delete { rig_id: rid.clone(), id: bid.clone(), branch: v == "branch" }), &opts);
        self.pump(cx);
    }

    /// Does what the answers that came asked for: removals, taking a removal back, and the words that follow a question.
    pub fn pump(&mut self, cx: &mut RigCx) {
        loop {
            let Some(r) = self.reqs.borrow_mut().pop_front() else { break };
            match r {
                Req::Delete { rig_id, id, branch } => {
                    delete_bone(cx.store, &rig_id, &id, branch);
                    self.ui.selected = None;
                    self.hover = None;
                }
                Req::Undo => cx.store.undo(),
                Req::Hint(h) => cx.hints.push(h),
            }
        }
    }

    /// `addNextBone`: adds the next bone in the chain from the picked bone's tip, with no dragging. Returns whether it did.
    pub fn add_next_bone(&mut self, cx: &mut RigCx) -> bool {
        let (Some(rig), Some(id)) = (Self::rig_layer(cx), self.ui.selected.clone()) else { return false };
        let st = Self::state_now(cx, &rig);
        let Some(b) = st.get(&id) else { return false };
        let (from, to) = next_bone_from(b.base, b.tip);
        let nid = add_bone(cx.store, s_or_empty(&rig, "id"), from, to, Some(&id), None);
        if let Some(n) = &nid {
            self.ui.selected = Some(n.clone());
        }
        nid.is_some()
    }

    /// `deleteSelectedBone`: deletes the picked bone (the Delete key and the Remove bone button).
    pub fn delete_selected_bone(&mut self, cx: &mut RigCx) -> bool {
        let (Some(rig), Some(id)) = (Self::rig_layer(cx), self.ui.selected.clone()) else { return false };
        if !list(&rig["rig"], "bones").iter().any(|b| s(b, "id") == Some(id.as_str())) {
            return false;
        }
        self.remove_bone(cx, s_or_empty(&rig, "id"), &id);
        true
    }

    /// The picked bone's neighbour up or down the chain (`pickStep`).
    pub fn pick_step(&mut self, cx: &RigCx, parent: bool) {
        let (Some(rig), Some(id)) = (Self::rig_layer(cx), self.ui.selected.clone()) else { return };
        if let Some(next) = step_bone(&rig["rig"], &id, parent) {
            self.ui.selected = Some(next);
        }
    }

    // ------------------------------------------------------------ the Pose tool

    fn pose_down(&mut self, e: &Ptr, cx: &mut RigCx) {
        let Some(rig) = Self::rig_layer(cx).filter(|r| !list(&r["rig"], "bones").is_empty()) else {
            cx.hints.push("There are no bones to pose yet. Draw some with the Bone tool (K).".into());
            return;
        };
        let frame = cx.store.ui().frame;
        let pose0 = rig_pose_at(cx.store.doc(), &rig, frame);
        let st = rig_state(&rig["rig"], &pose0);
        let Some((id, part)) = hit_bone(&rig["rig"], &st, (e.x, e.y), cx.zoom, self.ui.selected.as_deref()) else {
            self.ui.selected = None;
            return;
        };
        self.ui.selected = Some(id.clone());
        let rig_id = s_or_empty(&rig, "id").to_string();
        if e.alt || self.ui.grab == PoseGrab::Pin {
            let b = list(&rig["rig"], "bones").iter().find(|x| s(x, "id") == Some(id.as_str())).cloned().unwrap_or(Value::Null);
            let was = has(&b, "pin");
            set_pin(cx.store, &rig_id, &id, !was);
            let name = s_or_empty(&b, "name");
            cx.hints.push(if was { format!("{name} is free again.") } else { format!("{name} is pinned: it stays put while you move the rest.") });
            return;
        }
        let stretch = (e.shift || self.ui.grab == PoseGrab::Stretch) && part != Part::Base;
        let begin = PoseDrag {
            rig_id: rig_id.clone(),
            id: id.clone(),
            part,
            start: (e.x, e.y),
            holds: capture_pins(&rig["rig"], &pose0),
            chain: if part == Part::Tip && !stretch { ik_chain(&rig["rig"], &id, 3) } else { vec![id.clone()] },
            stretch,
            pose0,
        };
        // The first time a pose lands on a frame without one, ask whether in-betweens glide or jump.
        if needs_new_pose_key(&rig, frame) && cx.choices.remembered_choice("rig.newPose").is_none() {
            // Answered at once (it is remembered, or cannot be asked): the drag begins. Answered later: the person drags again.
            let now = Rc::new(std::cell::Cell::new(true));
            let sync_answer = Rc::new(std::cell::Cell::new(false));
            let (n2, s2, q) = (now.clone(), sync_answer.clone(), self.reqs.clone());
            let _ = cx.choices.with_choice(
                "rig.newPose",
                move |_| {
                    if n2.get() {
                        s2.set(true);
                    } else {
                        q.borrow_mut().push_back(Req::Hint("Got it. Now drag the bone again.".into()));
                    }
                },
                &AskOpts::default(),
            );
            now.set(false);
            if sync_answer.get() {
                self.pose_drag = Some(begin);
            }
            return;
        }
        self.pose_drag = Some(begin);
    }

    // ------------------------------------------------------------ the weights brush

    fn weights_down(&mut self, e: &Ptr, cx: &mut RigCx) {
        let Some(t) = paint_target(cx.store.doc(), cx.store.ui().active_layer_id.as_deref()) else {
            cx.hints.push(NO_MESH.into());
            return;
        };
        // Ctrl (or Cmd) + click picks the bone under the pointer to paint.
        if e.modifier {
            let rig = list(cx.store.doc(), "layers").iter().find(|l| s(l, "id") == Some(t.rig_id.as_str())).cloned();
            if let Some(rig) = rig {
                let st = Self::state_now(cx, &rig);
                if let Some((id, _)) = hit_bone(&rig["rig"], &st, (e.x, e.y), cx.zoom, None) {
                    let name = list(&rig["rig"], "bones").iter().find(|b| s(b, "id") == Some(id.as_str())).and_then(|b| s(b, "name")).unwrap_or("that bone").to_string();
                    self.ui.selected = Some(id);
                    cx.hints.push(format!("Painting {name}."));
                }
            }
            return;
        }
        self.weights.stroke += 1;
        self.weights.painting = Some((format!("weights-{}", self.weights.stroke), (e.x, e.y)));
        self.dab((e.x, e.y), e.alt, cx);
    }

    fn dab(&mut self, p: Pt, alt: bool, cx: &mut RigCx) {
        let Some((key, _)) = &self.weights.painting else { return };
        let key = key.clone();
        paint_dab(cx.store, &self.weights.brush, self.ui.selected.as_deref(), p, alt, &key);
    }

    /// Dabs along the way from the last point, a third of the brush apart, so a quick stroke has no gaps.
    fn stroke_to(&mut self, p: Pt, alt: bool, cx: &mut RigCx) {
        let Some((_, last)) = self.weights.painting.clone() else { return };
        let step = max(1.0, self.weights.brush.size / 3.0);
        let d = hypot(p.0 - last.0, p.1 - last.1);
        if d < step {
            return;
        }
        let n = (d / step).floor() as usize;
        for i in 1..=n {
            let k = i as f64 / n as f64;
            self.dab((last.0 + (p.0 - last.0) * k, last.1 + (p.1 - last.1) * k), alt, cx);
        }
        if let Some((_, l)) = &mut self.weights.painting {
            *l = p;
        }
    }

    /// The bone being painted (the picked one if it's in the rig, else the one the layer mostly follows).
    pub fn paint_bone_now(&self, doc: &Value, active: Option<&str>) -> Option<String> {
        let t = paint_target(doc, active)?;
        Some(crate::rig_ops::paint_bone(doc, &t, self.ui.selected.as_deref()))
    }

    /// Whether the active layer has a mesh to paint.
    pub fn can_paint(doc: &Value, active: Option<&str>) -> bool {
        find_layer(doc, active).is_some() && paint_target(doc, active).is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Job {
    Add,
    Edit,
    Remove,
}

impl RigTools {
    /// `setWeightBrush`: changes the brush, keeping the size within 2 to 400 and the strength within 2% to 100%.
    pub fn set_brush(&mut self, mode: Option<crate::rig_weights::BrushMode>, size: Option<f64>, strength: Option<f64>) {
        let b = &mut self.weights.brush;
        if let Some(m) = mode {
            b.mode = m;
        }
        b.size = max(2.0, min(400.0, size.unwrap_or(b.size)));
        b.strength = max(0.02, min(1.0, strength.unwrap_or(b.strength)));
    }
}

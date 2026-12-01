//! How layers and folders are laid on each other: blend modes, opacity, "clip to the layer below", masks and folders that mix
//! as one picture. This is `src/effects/plan.ts` (what the plan is) and the drawing half of `src/effects/composite.ts` (how a
//! plan is drawn), turned into ops the two back ends share.
//!
//! The rules, bottom to top within a level (the stage, or one folder):
//! - A layer or folder is drawn onto what is under it with its blend mode and opacity.
//! - "Clip to the layer below" layers sit on the nearest layer or folder under them that is not clipped (their base), and only
//!   show where the base has drawing. A hidden base hides its clipped layers. With no base they draw as usual.
//! - A mask layer is not drawn. It cuts out everything under it in the same level ('show' keeps what is inside its drawing,
//!   'hide' removes it). At the stage level it masks every layer under it, never the background.
//! - A folder is drawn as one picture (isolated) when it fades, blends, has effects or holds a mask; otherwise its layers go
//!   straight onto what is under the folder.
//!
//! "Keep only where the base has drawing" and a 'show' mask are a destination-in: the layer is multiplied by the base's alpha
//! everywhere, including where the base has nothing at all. Engines only touch the tiles something was drawn in, so
//! [`Builder::dest_in`] states it the way that holds everywhere: a whole-view fill, with the base taken out of it (destination-out
//! twice), and that fill taken out of the layer.

use fl_doc::folders::TreeNode;
use fl_doc::jv::{self, f_or, list, s};
use kurbo::Affine;
use serde_json::Value;
use vello::peniko::color::{palette, AlphaColor, Srgb};
use vello::peniko::{BlendMode, Compose, Fill, Mix};

use crate::build::{rect_path, Builder};
use crate::scene::{Op, Paint, PassBlend, RenderOptions};

/// What a layer blend name turns into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// Something Vello's blend stage does.
    Mix(BlendMode),
    /// Something it does not: mixed pixel by pixel in a pass of its own.
    Pass(PassBlend),
}

/// The blend of a layer or folder from its name (`BlendMode` in format.ts). Unknown names and 'normal' are plain.
///
/// 'add' is the canvas's `lighter`: premultiplied colours add and the sum is held to what the alpha allows, which is Vello's
/// `PlusLighter` (the CPU engine has only `Plus`, and that one holds the sum to 1, which comes to the same thing).
pub fn mode_of(name: Option<&str>) -> Mode {
    let mix = |m: Mix| Mode::Mix(BlendMode::new(m, Compose::SrcOver));
    match name.unwrap_or("normal") {
        "multiply" => mix(Mix::Multiply),
        "screen" => mix(Mix::Screen),
        "overlay" => mix(Mix::Overlay),
        "darken" => mix(Mix::Darken),
        "lighten" => mix(Mix::Lighten),
        "color-dodge" => mix(Mix::ColorDodge),
        "color-burn" => mix(Mix::ColorBurn),
        "hard-light" => mix(Mix::HardLight),
        "soft-light" => mix(Mix::SoftLight),
        "difference" => mix(Mix::Difference),
        "exclusion" => mix(Mix::Exclusion),
        "hue" => mix(Mix::Hue),
        "saturation" => mix(Mix::Saturation),
        "color" => mix(Mix::Color),
        "luminosity" => mix(Mix::Luminosity),
        "add" => Mode::Mix(BlendMode::new(Mix::Normal, Compose::PlusLighter)),
        "linear-dodge" => Mode::Pass(PassBlend::LinearDodge),
        "subtract" => Mode::Pass(PassBlend::Subtract),
        "divide" => Mode::Pass(PassBlend::Divide),
        _ => Mode::Mix(BlendMode::default()),
    }
}

// ---------------------------------------------------------------- the plan

/// A layer or a folder in the plan.
#[derive(Debug)]
pub enum PNode<'a> {
    Layer(&'a Value),
    Folder { folder: &'a Value, steps: Vec<PStep<'a>>, isolate: bool },
}

/// One step of a level: draw something (with the layers clipped to it), or cut with a mask.
#[derive(Debug)]
pub enum PStep<'a> {
    Draw { node: PNode<'a>, clips: Vec<&'a Value> },
    Mask(&'a Value),
}

enum Entry<'a> {
    Node(PNode<'a>),
    Mask(&'a Value),
    Clip(&'a Value),
    Hidden,
}

fn entry(l: &Value) -> Entry<'_> {
    if jv::has(l, "mask") {
        Entry::Mask(l)
    } else if jv::has(l, "clipToBelow") {
        Entry::Clip(l)
    } else {
        Entry::Node(PNode::Layer(l))
    }
}

/// `buildPlan`: the layer tree as steps. `include_hidden` draws layers and folders that are switched off.
pub(crate) fn build_plan<'a>(nodes: &[TreeNode<'a>], include_hidden: bool) -> Vec<PStep<'a>> {
    build_plan_with(nodes, &|l: &Value| include_hidden || jv::has(l, "visible"), include_hidden)
}

/// `buildPlan(doc, include, includeHiddenFolders)`: the plan with the caller's say on which layers are drawn at all (a layer's
/// own visibility, reference layers, the camera). A folder that is switched off hides everything in it, unless `include_hidden_folders`.
pub fn build_plan_with<'a>(nodes: &[TreeNode<'a>], include: &dyn Fn(&Value) -> bool, include_hidden_folders: bool) -> Vec<PStep<'a>> {
    let entries: Vec<Entry<'a>> = nodes
        .iter()
        .map(|n| match n {
            TreeNode::Layer { layer, .. } => entry(layer),
            TreeNode::Folder { folder, children, .. } => {
                if !(include_hidden_folders || jv::has(folder, "visible")) {
                    return Entry::Hidden;
                }
                let steps = build_plan_with(children, include, include_hidden_folders);
                if steps.is_empty() {
                    Entry::Hidden
                } else {
                    let isolate = folder_isolates(folder, &steps);
                    Entry::Node(PNode::Folder { folder, steps, isolate })
                }
            }
        })
        .collect();
    // The base for clipped layers: the last thing drawn (an index into `steps`), or hidden when it was not drawn.
    enum Base {
        None,
        Hidden,
        At(usize),
    }
    let mut steps: Vec<PStep<'a>> = Vec::new();
    let mut base = Base::None;
    for e in entries {
        match e {
            Entry::Hidden => base = Base::Hidden,
            Entry::Mask(l) => {
                if include(l) {
                    steps.push(PStep::Mask(l));
                }
                base = Base::None;
            }
            Entry::Clip(l) => {
                if !include(l) {
                    continue;
                }
                match base {
                    Base::Hidden => {}
                    Base::At(i) => {
                        if let PStep::Draw { clips, .. } = &mut steps[i] {
                            clips.push(l);
                        }
                    }
                    Base::None => steps.push(PStep::Draw { node: PNode::Layer(l), clips: Vec::new() }),
                }
            }
            Entry::Node(node) => {
                if let PNode::Layer(l) = &node
                    && !include(l)
                {
                    base = Base::Hidden;
                    continue;
                }
                steps.push(PStep::Draw { node, clips: Vec::new() });
                base = Base::At(steps.len() - 1);
            }
        }
    }
    steps
}

/// A folder is drawn on its own when it changes how its layers combine with what is under the folder.
fn folder_isolates(f: &Value, steps: &[PStep]) -> bool {
    f_or(f, "opacity", 1.0) < 1.0 || !is_plain(s(f, "blend")) || has_effects(f) || steps.iter().any(|st| matches!(st, PStep::Mask(_)))
}

fn is_plain(blend: Option<&str>) -> bool {
    matches!(blend, None | Some("") | Some("normal"))
}

fn has_effects(v: &Value) -> bool {
    list(v, "effects").iter().any(|e| e.get("on") != Some(&Value::Bool(false)))
}

// ---------------------------------------------------------------- drawing the plan

/// What drawing a level needs from the frame.
#[derive(Clone, Copy)]
pub(crate) struct Cx<'c> {
    view: Affine,
    cam: Option<&'c Value>,
    /// Inside a symbol with a look: what its layers draw, by layer id (`posed.look.drawings`), in place of posing them from the document.
    sym: Option<&'c Value>,
}

impl Builder<'_> {
    /// The layer tree as ops: the plan, drawn from the bottom.
    pub(crate) fn tree(&mut self, nodes: &[TreeNode], opts: &RenderOptions, view: Affine, cam: Option<&Value>) {
        let steps = build_plan(nodes, opts.include_hidden);
        let cx = Cx { view, cam, sym: None };
        // A mask at the stage level cuts out the layers under it, not the background: they are drawn as one picture first.
        let masked = steps.iter().any(|st| matches!(st, PStep::Mask(_)));
        if masked {
            self.push_mode(None, 1.0);
        }
        self.level(&steps, cx);
        if masked {
            self.pop();
        }
    }

    fn level(&mut self, steps: &[PStep], cx: Cx) {
        for st in steps {
            match st {
                PStep::Mask(l) => self.mask(l, cx),
                PStep::Draw { node, clips } => self.draw_step(node, clips, cx),
            }
        }
    }

    /// A mask layer: its drawing (at full strength, whatever its opacity and blend) keeps ('show') or removes ('hide') what is
    /// under it in this level.
    fn mask(&mut self, l: &Value, cx: Cx) {
        if s(l, "mask") == Some("hide") {
            self.push_compose(Compose::DestOut);
            self.layer_pic(l, cx);
            self.pop();
        } else {
            self.dest_in(|b| b.layer_pic(l, cx));
        }
    }

    fn draw_step(&mut self, node: &PNode, clips: &[&Value], cx: Cx) {
        let (look, opacity) = match node {
            PNode::Layer(l) => (*l, f_or(l, "opacity", 1.0)),
            PNode::Folder { folder, .. } => (*folder, f_or(folder, "opacity", 1.0)),
        };
        if opacity <= 0.0 {
            return;
        }
        if clips.is_empty() {
            // The cheap paths: a plain layer straight onto the target, a pass-through folder's layers straight onto it.
            match node {
                PNode::Layer(l) if is_plain(s(l, "blend")) && opacity >= 1.0 && !has_effects(l) => return self.content_of(l, cx),
                PNode::Folder { steps, isolate: false, .. } => return self.level(steps, cx),
                _ => {}
            }
        }
        self.push_mode(s(look, "blend"), opacity);
        self.picture(node, cx);
        // Clipped layers draw onto a copy of the base, each kept inside the base's own shape.
        for cl in clips {
            let co = f_or(cl, "opacity", 1.0);
            if co <= 0.0 {
                continue;
            }
            self.push_mode(s(cl, "blend"), co);
            self.layer_pic(cl, cx);
            self.dest_in(|b| b.picture(node, cx));
            self.pop();
        }
        self.pop();
    }

    /// What a layer or folder looks like on its own, at full strength.
    fn picture(&mut self, node: &PNode, cx: Cx) {
        match node {
            PNode::Layer(l) => self.layer_pic(l, cx),
            PNode::Folder { folder, steps, .. } => {
                let chain = self.chain_of(folder, &cx.view);
                self.fx_group(chain, |b| b.level(steps, cx));
            }
        }
    }

    /// A layer's drawing put through its own effects (at the frame being drawn), when it has any that do something.
    pub(crate) fn layer_pic(&mut self, l: &Value, cx: Cx) {
        let chain = self.chain_of(l, &cx.view);
        self.fx_group(chain, |b| b.content_of(l, cx));
    }

    /// What a layer draws: its drawing posed from the document, or (inside a symbol with a look) the drawing the symbol was posed with.
    fn content_of(&mut self, l: &Value, cx: Cx) {
        let Some(sym) = cx.sym else { return self.layer_content(l, cx.view, cx.cam) };
        let Some(pl) = sym.get(s(l, "id").unwrap_or("")) else { return };
        if let Some(d) = pl.get("drawing") {
            let frame = pl.get("frame").and_then(Value::as_f64).unwrap_or(self.frame);
            let ps = f_or(pl, "pixelSize", 1.0);
            match pl.get("mesh").filter(|x| !x.is_null()) {
                Some(mesh) => self.mesh_drawing(d, &cx.view, ps, frame, mesh),
                None => self.drawing(d, &cx.view, ps, frame),
            }
        }
    }

    /// A symbol whose layers have blend modes, effects, clipping, masks or folders (`posed.look`): the layers composed by the same plan as the
    /// stage's, as one picture of their own, in the symbol's space and at the symbol's own frame.
    pub(crate) fn symbol_look(&mut self, look: &Value, view: Affine) {
        // A copy stretched unevenly, leaned, or turned with a grid effect inside gets the symbol drawn in its own space first.
        if crate::symbol_space::needs_symbol_space(look, &view) && self.symbol_picture(look, view, |b, l, v| b.symbol_look_here(l, v)) {
            return;
        }
        self.symbol_look_here(look, view);
    }

    /// The symbol's layers composed straight onto this builder's scene, in the view given.
    pub(crate) fn symbol_look_here(&mut self, look: &Value, view: Affine) {
        let like = serde_json::json!({ "layers": look.get("layers").cloned().unwrap_or(Value::Null), "folders": look.get("folders").cloned().unwrap_or(Value::Null) });
        let tree = fl_doc::folders::layer_tree(&like);
        let steps = build_plan_with(&tree, &|l: &Value| jv::has(l, "visible") && !jv::has(l, "reference"), false);
        let drawings = look.get("drawings");
        let (saved, saved_lin) = (self.frame, self.sym_lin);
        let c = view.as_coeffs();
        self.frame = f_or(look, "frame", saved);
        self.sym_lin = Some([c[0], c[1], c[2], c[3]]);
        self.push_mode(None, 1.0);
        self.level(&steps, Cx { view, cam: None, sym: drawings });
        self.pop();
        self.frame = saved;
        self.sym_lin = saved_lin;
    }

    /// Draws what `f` makes through `chain` (a group of its own), or plainly when there is none.
    pub(crate) fn fx_group(&mut self, chain: Option<std::sync::Arc<crate::fx::Chain>>, f: impl FnOnce(&mut Self)) {
        match chain {
            Some(chain) => {
                self.scene.ops.push(Op::PushFx { chain });
                f(self);
                self.pop();
            }
            None => f(self),
        }
    }

    // ------------------------------------------------------------ ops

    /// Starts a layer with a blend name and an opacity.
    fn push_mode(&mut self, name: Option<&str>, alpha: f64) {
        let alpha = alpha.clamp(0.0, 1.0) as f32;
        self.scene.ops.push(match mode_of(name) {
            Mode::Mix(blend) => Op::PushLayer { clip: None, blend, alpha },
            Mode::Pass(mode) => Op::PushPassLayer { mode, alpha },
        });
    }

    fn push_compose(&mut self, c: Compose) {
        self.scene.ops.push(Op::PushLayer { clip: None, blend: BlendMode::new(Mix::Normal, c), alpha: 1.0 });
    }

    fn pop(&mut self) {
        self.scene.ops.push(Op::PopLayer);
    }

    /// Multiplies what is under (in this layer) by the alpha of whatever `f` draws, everywhere in the view.
    fn dest_in(&mut self, f: impl FnOnce(&mut Self)) {
        let black: AlphaColor<Srgb> = palette::css::BLACK;
        self.push_compose(Compose::DestOut);
        self.scene.ops.push(Op::Fill { path: rect_path(0.0, 0.0, self.w, self.h).into(), rule: Fill::NonZero, paint: Paint::Solid(black) });
        self.push_compose(Compose::DestOut);
        f(self);
        self.pop();
        self.pop();
    }
}

/// The linear part of a matrix, `[a, b, c, d]`.
pub(crate) fn lin_of(m: &Affine) -> [f64; 4] {
    let c = m.as_coeffs();
    [c[0], c[1], c[2], c[3]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_blend_name_has_a_mode() {
        for n in ["normal", "multiply", "screen", "add", "overlay", "soft-light", "hard-light", "darken", "lighten", "color-dodge", "color-burn", "difference", "exclusion", "hue", "saturation", "color", "luminosity", "linear-dodge", "subtract", "divide"] {
            let m = mode_of(Some(n));
            assert!(matches!(m, Mode::Pass(_)) == matches!(n, "linear-dodge" | "subtract" | "divide"), "{n}");
            if n != "normal" {
                assert_ne!(m, Mode::Mix(BlendMode::default()), "{n} is plain");
            }
        }
        assert_eq!(mode_of(Some("no-such-mode")), Mode::Mix(BlendMode::default()));
    }
}

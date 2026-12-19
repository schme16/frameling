//! Text animators (`src/text/model.ts`): the text is split into pieces (letters, words or lines) and each piece gets an offset,
//! turn, size and opacity at a frame. The ordering, seeded shuffle and window maths come from Interactives' text modifiers,
//! cut down to frame-based presets.

use fl_doc::ease::ease;
use fl_doc::jv::{f_or, s};
use fl_geom::jsmath::{cos, sin};
use serde_json::Value;

use crate::layout::{ascent_of, TextLayout};
use crate::on_path::glyph_centre;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Fade,
    Slide,
    Scale,
    Rotate,
    Typewriter,
    Wave,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Fade, Kind::Slide, Kind::Scale, Kind::Rotate, Kind::Typewriter, Kind::Wave];

    pub fn id(self) -> &'static str {
        match self {
            Kind::Fade => "fade",
            Kind::Slide => "slide",
            Kind::Scale => "scale",
            Kind::Rotate => "rotate",
            Kind::Typewriter => "typewriter",
            Kind::Wave => "wave",
        }
    }

    pub fn of(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Letter,
    Word,
    Line,
}

impl Unit {
    pub fn id(self) -> &'static str {
        match self {
            Unit::Letter => "letter",
            Unit::Word => "word",
            Unit::Line => "line",
        }
    }
    pub fn of(id: &str) -> Unit {
        match id {
            "word" => Unit::Word,
            "line" => Unit::Line,
            _ => Unit::Letter,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Forward,
    Backward,
    Middle,
    Random,
}

/// What `amount` means for an animation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmountInfo {
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub unit: &'static str,
    pub default: f64,
}

/// `AnimInfo`.
#[derive(Debug, Clone, Copy)]
pub struct AnimInfo {
    pub kind: Kind,
    /// Plain words.
    pub label: &'static str,
    /// What other apps call it.
    pub term: &'static str,
    pub description: &'static str,
    pub amount: Option<AmountInfo>,
    /// Whether it has an in and an out.
    pub directional: bool,
    pub by: Unit,
    pub duration: f64,
    pub stagger: f64,
    pub angle: Option<f64>,
    pub ease: Option<&'static str>,
}

const fn amt(label: &'static str, min: f64, max: f64, step: f64, unit: &'static str, default: f64) -> Option<AmountInfo> {
    Some(AmountInfo { label, min, max, step, unit, default })
}

/// `TEXT_ANIMS`.
pub const TEXT_ANIMS: [AnimInfo; 6] = [
    AnimInfo { kind: Kind::Fade, label: "Fade", term: "Opacity", description: "Each piece fades in (or out).", amount: None, directional: true, by: Unit::Letter, duration: 8.0, stagger: 2.0, angle: None, ease: None },
    AnimInfo { kind: Kind::Slide, label: "Slide", term: "Position", description: "Each piece slides into place from a little way off.", amount: amt("Distance", 0.0, 400.0, 1.0, "px", 40.0), directional: true, by: Unit::Word, duration: 10.0, stagger: 3.0, angle: Some(90.0), ease: Some("backOut") },
    AnimInfo { kind: Kind::Scale, label: "Grow", term: "Scale", description: "Each piece grows from small (or shrinks away).", amount: amt("Starting size", 0.0, 400.0, 5.0, "%", 0.0), directional: true, by: Unit::Letter, duration: 10.0, stagger: 2.0, angle: None, ease: Some("backOut") },
    AnimInfo { kind: Kind::Rotate, label: "Spin", term: "Rotation", description: "Each piece turns into place.", amount: amt("Turn", -720.0, 720.0, 5.0, "\u{b0}", -90.0), directional: true, by: Unit::Letter, duration: 12.0, stagger: 2.0, angle: None, ease: Some("easeOut") },
    AnimInfo { kind: Kind::Typewriter, label: "Typewriter", term: "Type on", description: "Letters appear one at a time, as if typed.", amount: None, directional: true, by: Unit::Letter, duration: 1.0, stagger: 2.0, angle: None, ease: None },
    AnimInfo { kind: Kind::Wave, label: "Wave", term: "Wave", description: "Pieces bob up and down in a wave, round and round.", amount: amt("Height", 0.0, 200.0, 1.0, "px", 10.0), directional: false, by: Unit::Letter, duration: 24.0, stagger: 2.0, angle: None, ease: None },
];

pub fn anim_info(kind: Kind) -> &'static AnimInfo {
    TEXT_ANIMS.iter().find(|a| a.kind == kind).unwrap_or(&TEXT_ANIMS[0])
}

/// A new animator shape (`newAnimator`), as the document holds it.
pub fn new_animator(kind: Kind, id: &str) -> Value {
    let i = anim_info(kind);
    let mut o = serde_json::Map::new();
    o.insert("id".into(), Value::String(id.into()));
    o.insert("kind".into(), Value::String(kind.id().into()));
    o.insert("by".into(), Value::String(i.by.id().into()));
    o.insert("start".into(), 0.into());
    o.insert("duration".into(), fl_doc::jv::num(i.duration));
    o.insert("stagger".into(), fl_doc::jv::num(i.stagger));
    o.insert("amount".into(), fl_doc::jv::num(i.amount.map(|a| a.default).unwrap_or(0.0)));
    if let Some(a) = i.angle {
        o.insert("angle".into(), fl_doc::jv::num(a));
    }
    if let Some(e) = i.ease {
        o.insert("ease".into(), Value::String(e.into()));
    }
    Value::Object(o)
}

/// A seeded random number maker (mulberry32).
pub struct Mulberry32(u32);

impl Mulberry32 {
    pub fn new(seed: f64) -> Mulberry32 {
        Mulberry32(fl_geom::jsmath::to_i32(seed) as u32)
    }
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}

/// `permutation`: a repeatable shuffle of 0..n-1 for a seed: `perm[i]` is the turn piece `i` takes.
pub fn permutation(n: usize, seed: f64) -> Vec<usize> {
    let seed = {
        let f = seed.floor();
        if f.is_nan() { 0.0 } else { f }
    };
    let mut rnd = Mulberry32::new(seed);
    let mut p: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        let j = (rnd.next() * (i as f64 + 1.0)).floor() as usize;
        p.swap(i, j);
    }
    p
}

/// `pieceOrder`: which turn each of `n` pieces takes.
pub fn piece_order(n: usize, order: Order, seed: f64) -> Vec<usize> {
    match order {
        Order::Backward => (0..n).map(|i| n - 1 - i).collect(),
        Order::Random => permutation(n, seed),
        Order::Middle => {
            // Out from the middle: the centre pieces first, the ends last.
            let mid = (n as f64 - 1.0) / 2.0;
            let mut idx: Vec<usize> = (0..n).collect();
            idx.sort_by(|&a, &b| {
                let (da, db) = ((a as f64 - mid).abs(), (b as f64 - mid).abs());
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(&b))
            });
            let mut out = vec![0usize; n];
            for (rank, piece) in idx.into_iter().enumerate() {
                out[piece] = (rank + 1) / 2;
            }
            out
        }
        Order::Forward => (0..n).collect(),
    }
}

/// How a piece is changed at a frame. Offsets in text space, turn in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PieceLook {
    pub dx: f64,
    pub dy: f64,
    pub scale: f64,
    pub rotation: f64,
    pub opacity: f64,
}

pub const PLAIN: PieceLook = PieceLook { dx: 0.0, dy: 0.0, scale: 1.0, rotation: 0.0, opacity: 1.0 };

/// One animator, as read from the shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Animator {
    pub kind: Kind,
    pub by: Unit,
    pub outward: bool,
    pub start: f64,
    pub duration: f64,
    pub stagger: f64,
    pub order: Order,
    pub amount: f64,
    pub angle: f64,
    pub ease: Value,
    pub seed: f64,
}

/// The animators of a text shape that are on (`activeAnimators`).
pub fn active_animators(shape: &Value) -> Vec<Animator> {
    let Some(list) = shape.get("animators").and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .filter(|a| a.get("on") != Some(&Value::Bool(false)))
        .filter_map(|a| {
            let kind = Kind::of(s(a, "kind")?)?;
            Some(Animator {
                kind,
                by: Unit::of(s(a, "by").unwrap_or("letter")),
                outward: s(a, "direction") == Some("out"),
                start: f_or(a, "start", 0.0),
                duration: f_or(a, "duration", 10.0),
                stagger: f_or(a, "stagger", 2.0),
                order: match s(a, "order") {
                    Some("backward") => Order::Backward,
                    Some("middle") => Order::Middle,
                    Some("random") => Order::Random,
                    _ => Order::Forward,
                },
                amount: f_or(a, "amount", 0.0),
                angle: a.get("angle").and_then(Value::as_f64).unwrap_or(90.0),
                ease: a.get("ease").cloned().unwrap_or_else(|| Value::String("easeOut".into())),
                seed: a.get("seed").and_then(Value::as_f64).unwrap_or(0.0),
            })
        })
        .collect()
}

/// Whether the text changes from frame to frame (`isAnimatedText`).
pub fn is_animated(shape: &Value) -> bool {
    shape.get("animators").and_then(Value::as_array).is_some_and(|l| l.iter().any(|a| a.get("on") != Some(&Value::Bool(false))))
}

/// How far through its own animation a piece is at `frame` (0 to 1, eased).
fn progress(a: &Animator, turn: f64, frame: f64) -> f64 {
    let t0 = a.start + turn * f64::max(0.0, a.stagger);
    let d = f64::max(1.0, a.duration);
    let raw = f64::max(0.0, f64::min(1.0, (frame - t0) / d));
    ease(Some(&a.ease), raw)
}

/// `applyAnimator`: adds one animator's change to a piece's look.
pub fn apply_animator(look: PieceLook, a: &Animator, turn: f64, frame: f64) -> PieceLook {
    let mut out = look;
    if a.kind == Kind::Wave {
        let t = frame - a.start - turn * a.stagger;
        if frame < a.start {
            return out;
        }
        out.dy -= a.amount * sin((2.0 * std::f64::consts::PI * t) / f64::max(1.0, a.duration));
        return out;
    }
    if a.kind == Kind::Typewriter {
        let shown = frame >= a.start + turn * f64::max(0.0, a.stagger);
        if shown == a.outward {
            out.opacity = 0.0;
        }
        return out;
    }
    let e = progress(a, turn, frame);
    // How much of the change shows: all of it before an 'in' starts, none once it's done; the other way for 'out'.
    let w = if a.outward { e } else { 1.0 - e };
    match a.kind {
        Kind::Fade => out.opacity *= f64::max(0.0, f64::min(1.0, 1.0 - w)),
        Kind::Slide => {
            let ang = (a.angle * std::f64::consts::PI) / 180.0;
            out.dx += cos(ang) * a.amount * w;
            out.dy += sin(ang) * a.amount * w;
        }
        Kind::Scale => out.scale *= 1.0 + (a.amount / 100.0 - 1.0) * w,
        Kind::Rotate => out.rotation += a.amount * w,
        _ => {}
    }
    out
}

/// `piecesOf`: the pieces an animator works on, as a list of glyph indices each. Spaces belong to no piece.
pub fn pieces_of(layout: &TextLayout, by: Unit) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    for (gi, g) in layout.glyphs.iter().enumerate() {
        if g.letter < 0 {
            continue;
        }
        let k = match by {
            Unit::Letter => g.letter,
            Unit::Word => g.word,
            Unit::Line => g.line as i64,
        } as usize;
        while out.len() <= k {
            out.push(Vec::new());
        }
        out[k].push(gi);
    }
    out.retain(|p| !p.is_empty());
    out
}

/// A glyph's look at a frame, and the centre its piece turns and scales about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphLook {
    pub look: PieceLook,
    pub cx: f64,
    pub cy: f64,
}

/// `glyphLooks`: every glyph's look at `frame` (frames since the key began). Glyphs in a word or line move as one.
pub fn glyph_looks(animators: &[Animator], layout: &TextLayout, frame: f64) -> Vec<GlyphLook> {
    let mut out: Vec<GlyphLook> = layout
        .glyphs
        .iter()
        .map(|g| match g.rot {
            None => GlyphLook { look: PLAIN, cx: g.x + g.w / 2.0, cy: g.y - ascent_of(g.size) * 0.35 },
            // On a path the letters are turned, so the centre is worked out along the letter's own turn.
            Some(r) => {
                let (cx, cy) = glyph_centre(g.x, g.y, g.w, r, ascent_of(g.size));
                GlyphLook { look: PLAIN, cx, cy }
            }
        })
        .collect();
    let base: Vec<(f64, f64)> = out.iter().map(|o| (o.cx, o.cy)).collect();
    for a in animators {
        let pieces = pieces_of(layout, a.by);
        let order = piece_order(pieces.len(), a.order, a.seed);
        for (k, p) in pieces.iter().enumerate() {
            let (mut x0, mut x1) = (f64::INFINITY, f64::NEG_INFINITY);
            for &gi in p {
                let g = &layout.glyphs[gi];
                x0 = x0.min(g.x);
                x1 = x1.max(g.x + g.w);
            }
            let cy = layout.glyphs[p[0]].y - ascent_of(layout.glyphs[p[0]].size) * 0.35;
            // A word on a path turns about the middle of its letters' centres.
            let on_path = layout.glyphs[p[0]].rot.is_some();
            let n = p.len() as f64;
            let mx = if on_path { p.iter().fold(0.0, |t, &gi| t + base[gi].0) / n } else { (x0 + x1) / 2.0 };
            let my = if on_path { p.iter().fold(0.0, |t, &gi| t + base[gi].1) / n } else { cy };
            for &gi in p {
                out[gi].look = apply_animator(out[gi].look, a, order[k] as f64, frame);
                if a.by != Unit::Letter {
                    out[gi].cx = mx;
                    out[gi].cy = my;
                }
            }
        }
    }
    out
}

/// `animatorEnd`: the frame the last piece finishes on, for "how long is this" hints (waves never finish: infinity).
pub fn animator_end(animators: &[Animator], layout: &TextLayout) -> f64 {
    let mut end: f64 = 0.0;
    for a in animators {
        if a.kind == Kind::Wave {
            return f64::INFINITY;
        }
        let n = pieces_of(layout, a.by).len() as f64;
        end = end.max(a.start + f64::max(0.0, n - 1.0) * a.stagger + if a.kind == Kind::Typewriter { 1.0 } else { a.duration });
    }
    end
}

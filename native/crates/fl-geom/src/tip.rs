//! Brush tips: what they are, their defaults, and how a saved or shared one is read back. Pure. A port of
//! `src/geometry/tip.ts` (the picker's own parts stay in the app). The shapes a tip draws are in `tip_shapes` and `tip_ribbon`.

use crate::js::{max, min, round};
use crate::jsmath::pow;
use crate::jsmath::sin;
use fl_format::types::{BrushSettings, BrushTip, DryMedium, PaperKind, Rest, StampAngle, StampShape, TipFit, TipKind, TipPieces};
use serde_json::Value;

/// A tip and what the picker says about it.
pub struct TipInfo {
    /// Its kind word.
    pub id: &'static str,
    /// Its name.
    pub label: &'static str,
    /// One plain line for the picker's hint.
    pub hint: &'static str,
}

/// The tips, in the order the picker shows them (Plain is the picker's own first choice).
pub const TIPS: [TipInfo; 8] = [
    TipInfo { id: "chalk", label: "Chalk", hint: "A soft, dusty line with the paper showing through." },
    TipInfo { id: "charcoal", label: "Charcoal", hint: "A rough, grainy line with a ragged edge, for sketching and shading." },
    TipInfo { id: "watercolour", label: "Watercolour", hint: "A see-through wash that is darker and bolder at the edge." },
    TipInfo { id: "stamp", label: "Stamp", hint: "Scatters a shape along the line, a little off it and a little turned: leaves, stars, dashes, or a drawing of your own." },
    TipInfo { id: "nib", label: "Pen nib", hint: "A flat or oval pen point at an angle, so the line is thick one way and thin the other, like calligraphy." },
    TipInfo { id: "along", label: "Along the line", hint: "Your own drawing, stretched or repeated down the whole line and bending with it." },
    TipInfo { id: "edged", label: "Edged", hint: "Different drawings for the sides, the two ends and the corners, laid along the line. Good for chains and borders." },
    TipInfo { id: "bristle", label: "Bristles", hint: "Lots of thin lines side by side that wobble and run dry, like a real paintbrush." },
];

/// The kinds that are made from a drawing of your own, rather than a built-in shape.
pub fn is_drawing_tip(k: Option<&TipKind>) -> bool {
    matches!(k.map(|k| k.as_str()), Some("along") | Some("edged"))
}
/// The kinds with random parts that need a seed to stay put.
pub fn uses_seed(k: &TipKind) -> bool {
    matches!(k.as_str(), "stamp" | "bristle")
}

/// A built-in stamp and how it turns.
pub const STAMPS: [(&str, &str, &str); 7] = [
    ("leaf", "Leaf", "follow"),
    ("dash", "Dash", "follow"),
    ("dot", "Dot", "upright"),
    ("star", "Star", "random"),
    ("diamond", "Diamond", "follow"),
    ("heart", "Heart", "upright"),
    ("paw", "Paw print", "follow"),
];

/// The most points a custom stamp keeps (all its outlines together), so a brush stays small in a file.
pub const MAX_CUSTOM_POINTS: usize = 90;
/// The most outlines a custom stamp keeps.
pub const MAX_CUSTOM_RINGS: usize = 8;
/// A drawing laid along the line keeps more points, because it is bent and shown big.
pub const MAX_TILE_POINTS: usize = 240;
/// The most outlines a laid-along drawing keeps.
pub const MAX_TILE_RINGS: usize = 12;

/// `Math.round(v * 10000) / 10000 || 0`.
fn r4(v: f64) -> f64 {
    let r = round(v * 10000.0) / 10000.0;
    if r == 0.0 || r.is_nan() { 0.0 } else { r }
}

/// A pointed ribbon, long and thin: the drawing a new "Along the line" brush starts with (1 long, flat under it).
pub fn start_ribbon() -> Vec<Vec<f64>> {
    let mut o = Vec::new();
    let n = 16;
    for i in 0..=n {
        let t = i as f64 / n as f64;
        o.push(r4(-0.5 + t));
        o.push(r4(-0.07 * pow(sin(std::f64::consts::PI * t), 0.7)));
    }
    for i in (1..n).rev() {
        let t = i as f64 / n as f64;
        o.push(r4(-0.5 + t));
        o.push(r4(0.07 * pow(sin(std::f64::consts::PI * t), 0.7)));
    }
    vec![o]
}

/// A rounded oval ring with an open middle: the link a new "Edged" brush starts with, so it draws a chain.
pub fn start_link() -> Vec<Vec<f64>> {
    let stadium = |w: f64, h: f64| -> Vec<f64> {
        let mut o = Vec::new();
        let r = h / 2.0;
        for i in 0..=8 {
            let a = -std::f64::consts::PI / 2.0 + (i as f64 / 8.0) * std::f64::consts::PI;
            o.push(r4(w / 2.0 - r + crate::jsmath::cos(a) * r));
            o.push(r4(sin(a) * r));
        }
        for i in 0..=8 {
            let a = std::f64::consts::PI / 2.0 + (i as f64 / 8.0) * std::f64::consts::PI;
            o.push(r4(-w / 2.0 + r + crate::jsmath::cos(a) * r));
            o.push(r4(sin(a) * r));
        }
        o
    };
    vec![stadium(1.0, 0.56), stadium(0.64, 0.24)]
}

/// A long stem with six leaves, three to each side: the drawing the "Leafy vine" brush lays along the line (1 long).
pub fn start_vine() -> Vec<Vec<f64>> {
    vec![VINE.to_vec()]
}

const VINE: &[f64] = &[
        -0.5, 0.0, -0.4821, -0.0053, -0.4358, -0.0098, -0.4436, -0.0215, -0.4502, -0.0395,
        -0.4532, -0.0609, -0.4522, -0.0835, -0.4473, -0.1034, -0.4393, -0.1192, -0.4288, -0.1296,
        -0.4167, -0.1333, -0.4074, -0.1312, -0.3965, -0.1223, -0.3878, -0.1078, -0.3821, -0.0888,
        -0.38, -0.0667, -0.3821, -0.0446, -0.3878, -0.0256, -0.3955, -0.0122, -0.1357, -0.0193,
        -0.1422, -0.0346, -0.1461, -0.0553, -0.1465, -0.0724, -0.1435, -0.0939, -0.137, -0.1119,
        -0.1302, -0.1223, -0.1193, -0.1312, -0.11, -0.1333, -0.1007, -0.1312, -0.0898, -0.1223,
        -0.083, -0.1119, -0.0765, -0.0939, -0.0735, -0.0724, -0.0739, -0.0553, -0.0778, -0.0346,
        -0.084, -0.0197, 0.1712, -0.0188, 0.1645, -0.0346, 0.1605, -0.0553, 0.1601, -0.0724,
        0.1632, -0.0939, 0.1697, -0.1119, 0.1765, -0.1223, 0.1874, -0.1312, 0.1967, -0.1333,
        0.2059, -0.1312, 0.2169, -0.1223, 0.2236, -0.1119, 0.2302, -0.0939, 0.2332, -0.0724,
        0.2328, -0.0553, 0.2288, -0.0346, 0.2217, -0.0179, 0.4276, -0.0104, 0.4821, -0.0053,
        0.5, 0.0, 0.4898, 0.004, 0.4638, 0.0075, 0.372, 0.0134, 0.3806, 0.03,
        0.3855, 0.0498, 0.3867, 0.0667, 0.3846, 0.0888, 0.3789, 0.1078, 0.3702, 0.1223,
        0.3593, 0.1312, 0.35, 0.1333, 0.3407, 0.1312, 0.3298, 0.1223, 0.3211, 0.1078,
        0.3154, 0.0888, 0.3133, 0.0667, 0.3145, 0.0498, 0.3194, 0.03, 0.3268, 0.0151,
        0.0694, 0.0198, 0.0755, 0.0346, 0.0795, 0.0553, 0.0799, 0.0724, 0.0768, 0.0939,
        0.0703, 0.1119, 0.0635, 0.1223, 0.0526, 0.1312, 0.0433, 0.1333, 0.0341, 0.1312,
        0.0231, 0.1223, 0.0164, 0.1119, 0.0098, 0.0939, 0.0068, 0.0724, 0.0072, 0.0553,
        0.0112, 0.0346, 0.0172, 0.02, -0.2385, 0.0176, -0.2312, 0.0346, -0.2278, 0.0498,
        -0.2267, 0.0667, -0.2287, 0.0888, -0.2345, 0.1078, -0.2431, 0.1223, -0.2541, 0.1312,
        -0.2633, 0.1333, -0.2726, 0.1312, -0.2835, 0.1223, -0.2922, 0.1078, -0.2979, 0.0888,
        -0.3, 0.0667, -0.2988, 0.0498, -0.2939, 0.03, -0.2874, 0.0164, -0.4471, 0.009,
        -0.4881, 0.0044,
];

/// The five parts of the "Battlements" edged brush: a wall with a raised block, a square for each end, and the two corners.
pub struct Battlements {
    /// The sides.
    pub sides: Vec<Vec<f64>>,
    /// The end.
    pub end: Vec<Vec<f64>>,
    /// The inner corner.
    pub inner: Vec<Vec<f64>>,
    /// The outer corner.
    pub outer: Vec<Vec<f64>>,
}

/// The parts of the "Battlements" brush.
pub fn start_battlements() -> Battlements {
    let square = vec![-0.5, -0.5, 0.5, -0.5, 0.5, 0.5, -0.5, 0.5];
    Battlements {
        sides: vec![vec![-0.5, -0.0781, -0.1875, -0.0781, -0.1875, -0.2344, 0.1875, -0.2344, 0.1875, -0.0781, 0.5, -0.0781, 0.5, 0.2344, -0.5, 0.2344]],
        end: vec![square],
        inner: vec![vec![-0.5, -0.5, 0.5, -0.5, -0.5, 0.5]],
        outer: vec![vec![-0.5, -0.5, 0.5, -0.5, 0.5, -0.0333, -0.0333, -0.0333, -0.0333, 0.5, -0.5, 0.5]],
    }
}

/// A tip with every field filled in.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTip {
    /// The kind.
    pub kind: TipKind,
    /// See `BrushTip`.
    pub amount: f64,
    /// Grain coarseness.
    pub grain: f64,
    /// The stamp shape.
    pub shape: StampShape,
    /// Stamp spacing.
    pub spacing: f64,
    /// Stamp size jitter.
    pub jitter: f64,
    /// How stamps turn.
    pub angle: StampAngle,
    /// Stamp scatter.
    pub scatter: f64,
    /// A custom drawing.
    pub custom: Vec<Vec<f64>>,
    /// The random seed.
    pub seed: f64,
    /// How far stamps may spin.
    pub turn: f64,
    /// Stamps keep one size.
    pub fixed_size: bool,
    /// Gap variation.
    pub gap_vary: f64,
    /// Nib roundness.
    pub roundness: f64,
    /// Nib angle.
    pub nib_angle: f64,
    /// A flat (rectangle) nib instead of an oval one.
    pub flat: bool,
    /// Along-the-line fit.
    pub fit: TipFit,
    /// The pieces of an edged brush.
    pub pieces: TipPieces,
    /// Bristle count.
    pub count: f64,
    /// Bristle stiffness.
    pub stiffness: f64,
    /// Bristle body.
    pub body: f64,
    /// Bristle tone.
    pub tone: f64,
}

struct Plain {
    amount: f64,
    grain: f64,
    shape: &'static str,
    spacing: f64,
    jitter: f64,
    angle: &'static str,
    scatter: f64,
    turn: f64,
    fixed_size: bool,
    gap_vary: f64,
    roundness: f64,
    nib_angle: f64,
    fit: &'static str,
    count: f64,
    stiffness: f64,
    body: f64,
    tone: f64,
}

const BASE: Plain = Plain { amount: 0.6, grain: 1.0, shape: "leaf", spacing: 1.0, jitter: 0.0, angle: "follow", scatter: 0.0, turn: 0.0, fixed_size: false, gap_vary: 0.0, roundness: 0.3, nib_angle: 40.0, fit: "stretch", count: 14.0, stiffness: 0.6, body: 0.0, tone: 0.0 };

fn defaults(kind: &str) -> Plain {
    match kind {
        "charcoal" => Plain { amount: 0.75, grain: 1.2, ..BASE },
        "stamp" => Plain { amount: 0.5, spacing: 1.1, jitter: 0.25, scatter: 0.15, ..BASE },
        "nib" => Plain { angle: "upright", ..BASE },
        "bristle" => Plain { amount: 0.25, ..BASE },
        _ => BASE,
    }
}

/// A brush tip with nothing set but its kind.
pub fn bare_tip(kind: TipKind) -> BrushTip {
    BrushTip {
        kind,
        amount: None,
        grain: None,
        grain_at: None,
        paper: None,
        dry: None,
        streak: None,
        shape: None,
        spacing: None,
        jitter: None,
        angle: None,
        scatter: None,
        custom: None,
        seed: None,
        turn: None,
        fixed_size: None,
        gap_vary: None,
        roundness: None,
        nib_angle: None,
        flat: None,
        fit: None,
        pieces: None,
        count: None,
        stiffness: None,
        body: None,
        tone: None,
        matte: None,
        rest: Rest::new(),
    }
}

fn word<T: std::str::FromStr>(s: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    s.parse().unwrap()
}

/// A new tip of a kind, with the usual settings for it. Chalk and charcoal start on paper tooth.
pub fn default_tip(kind: &TipKind) -> BrushTip {
    let d = defaults(kind.as_str());
    let mut t = bare_tip(kind.clone());
    match kind.as_str() {
        "chalk" => {
            t.amount = Some(d.amount);
            t.grain = Some(1.0);
            t.dry = Some(DryMedium::Chalk);
        }
        "charcoal" => {
            t.amount = Some(d.amount);
            t.grain = Some(1.0);
            t.dry = Some(DryMedium::CompressedCharcoal);
        }
        "stamp" => {
            t.shape = Some(word(d.shape));
            t.spacing = Some(d.spacing);
            t.jitter = Some(d.jitter);
            t.angle = Some(word(d.angle));
            t.scatter = Some(d.scatter);
        }
        "watercolour" => t.amount = Some(d.amount),
        "nib" => {
            t.roundness = Some(d.roundness);
            t.nib_angle = Some(d.nib_angle);
            t.angle = Some(word(d.angle));
        }
        "along" => {
            t.custom = Some(start_ribbon());
            t.fit = Some(word(d.fit));
        }
        "edged" => t.custom = Some(start_link()),
        "bristle" => {
            t.count = Some(d.count);
            t.stiffness = Some(d.stiffness);
            t.amount = Some(d.amount);
        }
        _ => {
            t.amount = Some(d.amount);
            t.grain = Some(d.grain);
        }
    }
    t
}

/// The tip with every field filled in from its kind's usual settings.
pub fn resolve_tip(t: &BrushTip) -> ResolvedTip {
    let d = defaults(t.kind.as_str());
    ResolvedTip {
        kind: t.kind.clone(),
        amount: t.amount.unwrap_or(d.amount),
        grain: t.grain.unwrap_or(d.grain),
        shape: t.shape.clone().unwrap_or_else(|| word(d.shape)),
        spacing: t.spacing.unwrap_or(d.spacing),
        jitter: t.jitter.unwrap_or(d.jitter),
        angle: t.angle.clone().unwrap_or_else(|| word(d.angle)),
        scatter: t.scatter.unwrap_or(d.scatter),
        custom: t.custom.clone().unwrap_or_default(),
        seed: t.seed.unwrap_or(1.0),
        turn: t.turn.unwrap_or(d.turn),
        fixed_size: t.fixed_size.unwrap_or(d.fixed_size),
        gap_vary: t.gap_vary.unwrap_or(d.gap_vary),
        roundness: t.roundness.unwrap_or(d.roundness),
        nib_angle: t.nib_angle.unwrap_or(d.nib_angle),
        flat: t.flat.unwrap_or(false),
        fit: t.fit.clone().unwrap_or_else(|| word(d.fit)),
        pieces: t.pieces.clone().unwrap_or_else(empty_pieces),
        count: round(t.count.unwrap_or(d.count)),
        stiffness: t.stiffness.unwrap_or(d.stiffness),
        body: t.body.unwrap_or(d.body),
        tone: t.tone.unwrap_or(d.tone),
    }
}

/// Pieces with none of the drawings.
pub fn empty_pieces() -> TipPieces {
    TipPieces { start: None, end: None, inner: None, outer: None, rest: Rest::new() }
}

const KINDS: [&str; 8] = ["chalk", "charcoal", "watercolour", "stamp", "nib", "along", "edged", "bristle"];
const SHAPES: [&str; 8] = ["dot", "leaf", "star", "diamond", "dash", "heart", "paw", "custom"];
const ANGLES: [&str; 3] = ["follow", "upright", "random"];
const MEDIA: [&str; 9] = ["vine-charcoal", "compressed-charcoal", "chalk", "soft-pastel", "oil-pastel", "crayon", "sketch-pencil", "soft-pencil", "colour-pencil"];
const PAPERS: [&str; 5] = ["smooth", "fine", "medium", "laid", "rough"];

/// `isMedium`: a dry medium's id.
pub fn is_medium(v: &str) -> bool {
    MEDIA.contains(&v)
}
/// `isPaper`: a paper's id.
pub fn is_paper(v: &str) -> bool {
    PAPERS.contains(&v)
}

fn num(v: Option<&Value>, lo: f64, hi: f64) -> Option<f64> {
    v.and_then(|v| v.as_f64()).filter(|x| x.is_finite()).map(|x| min(hi, max(lo, x)))
}
fn text(v: Option<&Value>) -> Option<&str> {
    v.and_then(|v| v.as_str())
}

/// A custom stamp read back: a few closed outlines of finite numbers near the middle, or nothing.
pub fn read_custom(raw: Option<&Value>, max_points: usize, max_rings: usize, digits: f64) -> Option<Vec<Vec<f64>>> {
    let arr = raw?.as_array()?;
    let mut out: Vec<Vec<f64>> = Vec::new();
    let mut points = 0usize;
    for ring in arr.iter().take(max_rings) {
        let Some(ring) = ring.as_array() else { continue };
        if ring.len() < 6 || ring.len() % 2 == 1 {
            continue;
        }
        if points + ring.len() / 2 > max_points {
            break;
        }
        let mut r = Vec::new();
        for v in ring {
            let Some(n) = num(Some(v), -2.0, 2.0) else { break };
            r.push(round(n * digits) / digits);
        }
        if r.len() != ring.len() {
            continue;
        }
        points += r.len() / 2;
        out.push(r);
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Reads a tip out of saved or shared data. Anything that isn't a tip gives `None` (a plain line); a field that is off
/// is left out so its usual value applies. A custom stamp with no outlines falls back to the leaf.
pub fn read_tip(raw: &Value) -> Option<BrushTip> {
    let r = raw.as_object()?;
    let kind = r.get("kind")?.as_str()?;
    if !KINDS.contains(&kind) {
        return None;
    }
    let mut tip = bare_tip(word(kind));
    if let Some(a) = num(r.get("amount"), 0.0, 1.0) {
        tip.amount = Some(a);
    }
    if let Some(g) = num(r.get("grain"), 0.5, 3.0) {
        tip.grain = Some(g);
    }
    if (kind == "chalk" || kind == "charcoal") && text(r.get("dry")).is_some_and(is_medium) {
        tip.dry = Some(word(text(r.get("dry")).unwrap()));
        if let Some(p) = text(r.get("paper")).filter(|p| is_paper(p)) {
            tip.paper = Some(word::<PaperKind>(p));
        }
        if let Some(s) = num(r.get("streak"), 0.0, 1.0) {
            tip.streak = Some(s);
        }
        if let Some(a) = num(r.get("grainAt"), 1.0, 500.0) {
            tip.grain_at = Some(a);
        }
    }
    if kind == "stamp" {
        if let Some(s) = text(r.get("shape")).filter(|s| SHAPES.contains(s)) {
            tip.shape = Some(word(s));
        }
        if let Some(v) = num(r.get("spacing"), 0.2, 4.0) {
            tip.spacing = Some(v);
        }
        if let Some(v) = num(r.get("jitter"), 0.0, 1.0) {
            tip.jitter = Some(v);
        }
        if let Some(a) = text(r.get("angle")).filter(|a| ANGLES.contains(a)) {
            tip.angle = Some(word(a));
        }
        if let Some(v) = num(r.get("scatter"), 0.0, 2.0) {
            tip.scatter = Some(v);
        }
        let custom = read_custom(r.get("custom"), MAX_CUSTOM_POINTS, MAX_CUSTOM_RINGS, 1000.0);
        let has_custom = custom.is_some();
        if let Some(c) = custom {
            tip.custom = Some(c);
        }
        if tip.shape.as_ref().is_some_and(|s| s.as_str() == "custom") && !has_custom {
            tip.shape = None;
        }
        if let Some(v) = num(r.get("turn"), 0.0, 1.0) {
            tip.turn = Some(v);
        }
        if r.get("fixedSize") == Some(&Value::Bool(true)) {
            tip.fixed_size = Some(true);
        }
        if let Some(v) = num(r.get("gapVary"), 0.0, 1.0) {
            tip.gap_vary = Some(v);
        }
    }
    if kind == "nib" {
        if let Some(v) = num(r.get("roundness"), 0.05, 1.0) {
            tip.roundness = Some(v);
        }
        if let Some(v) = num(r.get("nibAngle"), -90.0, 90.0) {
            tip.nib_angle = Some(round(v));
        }
        if r.get("flat") == Some(&Value::Bool(true)) {
            tip.flat = Some(true);
        }
        if let Some(a) = text(r.get("angle")).filter(|a| ANGLES.contains(a)) {
            tip.angle = Some(word(a));
        }
    }
    if kind == "along" || kind == "edged" {
        // A drawing with no outlines left has nothing to lay along the line: it falls back to a plain line.
        let custom = read_custom(r.get("custom"), MAX_TILE_POINTS, MAX_TILE_RINGS, 10000.0)?;
        tip.custom = Some(custom);
        if kind == "along" {
            if let Some(f) = text(r.get("fit")).filter(|f| *f == "repeat" || *f == "stretch") {
                tip.fit = Some(word(f));
            }
        }
        if kind == "edged" {
            if let Some(pr) = r.get("pieces").and_then(|p| p.as_object()) {
                let mut pieces = empty_pieces();
                pieces.start = read_custom(pr.get("start"), MAX_TILE_POINTS, MAX_TILE_RINGS, 10000.0);
                pieces.end = read_custom(pr.get("end"), MAX_TILE_POINTS, MAX_TILE_RINGS, 10000.0);
                pieces.inner = read_custom(pr.get("inner"), MAX_TILE_POINTS, MAX_TILE_RINGS, 10000.0);
                pieces.outer = read_custom(pr.get("outer"), MAX_TILE_POINTS, MAX_TILE_RINGS, 10000.0);
                if pieces.start.is_some() || pieces.end.is_some() || pieces.inner.is_some() || pieces.outer.is_some() {
                    tip.pieces = Some(pieces);
                }
            }
        }
    }
    if kind == "bristle" {
        if let Some(v) = num(r.get("count"), 3.0, 60.0) {
            tip.count = Some(round(v));
        }
        if let Some(v) = num(r.get("stiffness"), 0.0, 1.0) {
            tip.stiffness = Some(v);
        }
        if let Some(v) = num(r.get("body"), -1.0, 1.0) {
            tip.body = Some(v);
        }
        if let Some(v) = num(r.get("tone"), 0.0, 1.0) {
            tip.tone = Some(v);
        }
    }
    if let Some(m) = num(r.get("matte"), 0.0, 1.0).filter(|m| *m != 0.0) {
        tip.matte = Some(m);
    }
    if uses_seed(&tip.kind) {
        if let Some(s) = num(r.get("seed"), 1.0, 2147483647.0) {
            tip.seed = Some(round(s));
        }
    }
    Some(tip)
}

fn close(a: Option<f64>, b: Option<f64>, d: f64) -> bool {
    (a.unwrap_or(d) - b.unwrap_or(d)).abs() < 1e-6
}

/// True when two tips are the same tip (the random seed doesn't count: it only keeps one drawn line steady).
pub fn same_tip(a: Option<&BrushTip>, b: Option<&BrushTip>) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return a.is_none() && b.is_none() };
    if a.kind != b.kind {
        return false;
    }
    let x = resolve_tip(a);
    let y = resolve_tip(b);
    if !close(Some(x.amount), Some(y.amount), 0.0) || !close(Some(x.grain), Some(y.grain), 1.0) || a.dry != b.dry || a.paper != b.paper || a.streak != b.streak || !close(a.matte, b.matte, 0.0) {
        return false;
    }
    let c = |p: f64, q: f64, d: f64| close(Some(p), Some(q), d);
    match a.kind.as_str() {
        "nib" => x.angle == y.angle && x.flat == y.flat && c(x.roundness, y.roundness, 0.3) && c(x.nib_angle, y.nib_angle, 40.0),
        "bristle" => x.count == y.count && c(x.stiffness, y.stiffness, 0.6) && c(x.body, y.body, 0.0) && c(x.tone, y.tone, 0.0),
        "along" | "edged" => x.fit == y.fit && x.custom == y.custom && x.pieces == y.pieces,
        "stamp" => x.shape == y.shape && x.angle == y.angle && c(x.spacing, y.spacing, 1.0) && c(x.jitter, y.jitter, 0.0) && c(x.scatter, y.scatter, 0.0) && c(x.turn, y.turn, 0.0) && x.fixed_size == y.fixed_size && c(x.gap_vary, y.gap_vary, 0.0) && x.custom == y.custom,
        _ => true,
    }
}

/// The tip as it is kept on a drawn line: the same, with its random seed.
pub fn with_seed(tip: &BrushTip, seed: f64) -> BrushTip {
    if uses_seed(&tip.kind) {
        let mut t = tip.clone();
        t.seed = Some(seed);
        t
    } else {
        tip.clone()
    }
}

/// The brush as drawn on a line: the seed set when it is a stamp that wants one, and nothing else changed.
pub fn brush_for_line(b: &BrushSettings, seed: f64) -> BrushSettings {
    match &b.tip {
        Some(t) if uses_seed(&t.kind) && t.seed.is_none() => BrushSettings { tip: Some(with_seed(t, seed)), ..b.clone() },
        _ => b.clone(),
    }
}

/// How much a dry tip's grain is scaled for this brush size: 1 at the size it was set at, so what a brush looks like at its own size never changes.
pub fn grain_follow(size: f64, at: Option<f64>) -> f64 {
    match at {
        Some(a) if a > 0.0 && size > 0.0 => (size / a).clamp(0.25, 4.0),
        _ => 1.0,
    }
}

/// True when the line is grain (chalk, charcoal): it is made of thousands of tiny shapes, which makes vector files bigger.
pub fn is_grainy(b: &BrushSettings) -> bool {
    matches!(b.tip.as_ref().map(|t| t.kind.as_str()), Some("chalk") | Some("charcoal"))
}

/// True when the line is drawn as pigment on paper (paper tooth), not as tiny shapes.
pub fn is_dry(b: &BrushSettings) -> bool {
    is_grainy(b) && b.tip.as_ref().is_some_and(|t| t.dry.is_some())
}

/// The brush without its tip: a plain line.
pub fn plain_brush(b: &BrushSettings) -> BrushSettings {
    BrushSettings { tip: None, ..b.clone() }
}

/// How far past the line's own outline a tip can paint, in document pixels (for working out a drawing's box).
pub fn tip_reach(b: &BrushSettings) -> f64 {
    let Some(t) = &b.tip else { return 0.0 };
    let r = resolve_tip(t);
    match t.kind.as_str() {
        "stamp" => b.size * (0.8 + r.scatter + r.jitter * 0.2),
        "watercolour" => b.size * 0.5,
        "nib" => b.size * 0.6,
        "along" | "edged" => b.size * 1.2,
        "bristle" => b.size * 0.8,
        _ => max(2.0, 0.8 * r.grain * 2.2),
    }
}

/// A short name for the tip, for a chip or a hint ("Chalk", "Leaf stamp").
pub fn tip_name(t: Option<&BrushTip>) -> String {
    let Some(t) = t else { return "Plain".into() };
    if t.kind.as_str() == "stamp" {
        if t.shape.as_ref().is_some_and(|s| s.as_str() == "custom") {
            return "Your stamp".into();
        }
        let id = t.shape.as_ref().map_or("leaf", |s| s.as_str());
        let label = STAMPS.iter().find(|s| s.0 == id).map_or("Leaf", |s| s.1);
        return format!("{label} stamp");
    }
    TIPS.iter().find(|x| x.id == t.kind.as_str()).map_or("Plain", |x| x.label).to_owned()
}

#[cfg(test)]
mod flat_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_saved_flat_nib_reads_back_flat_and_counts_as_a_different_tip() {
        let flat = read_tip(&json!({"kind": "nib", "flat": true, "roundness": 1})).unwrap();
        let oval = read_tip(&json!({"kind": "nib", "roundness": 1})).unwrap();
        assert!(resolve_tip(&flat).flat && !resolve_tip(&oval).flat);
        assert!(!same_tip(Some(&flat), Some(&oval)));
        assert!(same_tip(Some(&flat), Some(&flat.clone())));
    }
}

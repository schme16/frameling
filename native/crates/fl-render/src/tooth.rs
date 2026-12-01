//! Paper tooth on brush lines (`src/effects/toothShape.ts`): a line whose first effect is **Paper tooth** is drawn as a picture of
//! pigment on the paper (the dabs along it meet the paper's bumps, see `fl-media`), not as its plain outline.
//!
//! The picture is only as big as the line, and it is kept by the line and the view (`cache::Reader::picture`), so a held drawing, a
//! scrub or a pan costs nothing after the first draw. Moving the page a whole number of pixels moves the picture and changes nothing
//! in it, so only the part of the offset under a pixel (to a quarter of one) is part of the key; the paper stays where it is on the page.
//!
//! A zoom is the hard case: every line needs a new picture. So the work is sliced (`set_slice_ms`): when a frame has spent its time,
//! the lines left are drawn from the picture they last had, stretched to the new view (the overview, as the canvas did in
//! `zoomProxy.ts`), and counted in [`take_pending`], so the canvas asks for another frame and the sharp pictures catch up a few
//! milliseconds at a time.
//!
//! Showing some lines sharp and the rest stretched makes them pop in and out. So while the canvas says `set_hold(true)` a line that
//! has an overview at another scale shows that overview even when its sharp picture is ready (it is made and kept, and counted in
//! [`take_held`]). The canvas holds until a frame finds nothing left to make, then lets go, and every line swaps in one frame.
//! Stretched pictures are flagged so they are drawn with linear filtering, not nearest.
//!
//! **Sharp while it moves.** With `set_gpu(true)` (the canvas, which draws on a card), a line is handed to the card as an
//! [`Op::Tooth`](crate::scene::Op::Tooth): its dabs go in at the view and the paper is read per pixel by `tooth_gpu.rs`, so the line is
//! as sharp mid-zoom as it is at rest, and no picture is made, kept, stretched or swapped in. The card's line is laid where the CPU's
//! picture would be (the paper's offset to a quarter of a pixel) and agrees with it to a step or two of 255. The picture path below is
//! what exports, tests and a window with no card use.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, RwLock, Weak};
use std::time::Instant;

use fl_format::types::StrokeShape;
use fl_geom::outline::stroke_point_list;
use fl_geom::trim::trim_stroke_points;
use fl_media::tooth::{stroke_dabs, tooth_params, tooth_stroke, View, WidthLaw};
use kurbo::Affine;
use serde_json::Value;

use crate::cache::{Fresh, Hasher, Key, Reader};
use crate::scene::Picture;

thread_local! {
    /// Whether the card can draw a line's tooth itself (`tooth_gpu.rs`), so a line that has no sharp picture yet is drawn sharp by it
    /// instead of stretched. Set by the canvas, which draws on a card; exports and tests leave it off and get pictures only.
    static GPU: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether frames built on this thread show the overview even for lines whose sharp picture is ready (see the top of this file).
    static HOLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// How long a frame built on this thread may spend working out new pictures, in milliseconds. 0 (the default) is no limit: exports
    /// and tests want every picture sharp. The canvas sets a few milliseconds on its own thread, so nothing else is held to it.
    static SLICE_MS: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}
/// Lines that wanted a new picture and were put off to a later frame.
static PENDING: AtomicUsize = AtomicUsize::new(0);
/// Lines whose sharp picture was ready but whose overview was shown, for the hold.
static HELD: AtomicUsize = AtomicUsize::new(0);
/// Pictures made, for the tests and the measurements.
static MADE: AtomicUsize = AtomicUsize::new(0);

/// Lets frames built on this thread give a line to the card to draw (see the top of this file), or not.
pub fn set_gpu(on: bool) {
    GPU.with(|c| c.set(on));
}

pub fn gpu() -> bool {
    GPU.with(|c| c.get())
}

/// Whether the canvas may let the card draw chalk lines: yes, unless `FRAMELING_TOOTH_GPU=0` (to see the picture path, as it was).
pub fn gpu_allowed() -> bool {
    static ALLOWED: LazyLock<bool> = LazyLock::new(|| std::env::var("FRAMELING_TOOTH_GPU").map(|v| v != "0").unwrap_or(true));
    *ALLOWED
}

/// Sets the time frames built on this thread may spend on new pictures (0: no limit).
pub fn set_slice_ms(ms: f64) {
    SLICE_MS.with(|c| c.set(ms.max(0.0)));
}

pub fn slice_ms() -> f64 {
    SLICE_MS.with(|c| c.get())
}

/// Holds the overview on screen (true) until every sharp picture is ready, or lets the sharp ones show (false).
pub fn set_hold(on: bool) {
    HOLD.with(|c| c.set(on));
}

pub fn hold() -> bool {
    HOLD.with(|c| c.get())
}

/// How many lines showed their overview although a sharp picture was ready, since this was last asked, and forgets them.
pub fn take_held() -> usize {
    HELD.swap(0, Ordering::Relaxed)
}

/// How many lines were put off since this was last asked, and forgets them. More than none means draw again soon.
pub fn take_pending() -> usize {
    PENDING.swap(0, Ordering::Relaxed)
}

/// How many pictures have been worked out (not found in the caches) so far.
pub fn made() -> usize {
    MADE.load(Ordering::Relaxed)
}

/// The picture a line last had, and the view it was made for, so a stretched copy can stand in while a new one is made.
struct Stale {
    pic: Weak<Picture>,
    /// The view it was made for.
    m: Affine,
    /// Where its corner is on that view's canvas.
    at: (f64, f64),
}

static STALE: LazyLock<RwLock<HashMap<Key, Stale>>> = LazyLock::new(Default::default);

/// Forgets the pictures kept for stretching (tests and measuring).
pub fn clear_stale() {
    STALE.write().unwrap_or_else(|e| e.into_inner()).clear();
    BOXES.write().unwrap_or_else(|e| e.into_inner()).clear();
}

/// The settings of a line's Paper tooth effect, when it is the first one that does something (the rest run on its picture: `rest`
/// says there are some). None for any other shape.
pub(crate) fn first_tooth(sh: &Value) -> Option<(&Value, bool)> {
    if sh.get("type").and_then(Value::as_str) != Some("stroke") {
        return None;
    }
    // A shape's effects are never animated, so what counts is the settings as they are saved. Paper tooth always does something, so
    // only another kind of effect has to be looked into to say whether it does.
    let mut on = sh.get("effects")?.as_array()?.iter().filter(|e| {
        if e.get("on") == Some(&Value::Bool(false)) {
            return false;
        }
        let kind = e.get("kind").and_then(Value::as_str).unwrap_or("");
        kind == "tooth" || (fl_doc::effects::is_effect_kind(kind) && !fl_doc::effects::is_noop(kind, &fl_doc::effects::values_at(&serde_json::json!({"kind": kind, "values": e.get("values")}), 0.0)))
    });
    let first = on.next()?;
    if first.get("kind").and_then(Value::as_str) != Some("tooth") {
        return None;
    }
    static EMPTY: LazyLock<Value> = LazyLock::new(|| Value::Object(Default::default()));
    Some((first.get("values").unwrap_or(&EMPTY), on.next().is_some()))
}

/// What a line's tooth came to for this frame.
#[derive(Clone)]
pub(crate) enum Put {
    /// A line's picture, where it goes, and whether it is a stretched overview (drawn with linear filtering).
    Picture(Arc<Picture>, Affine, bool),
    /// The line itself, for the card to draw at this view.
    Card(Arc<ToothLine>, Affine),
}

pub(crate) type Placed = Option<Put>;

pub(crate) struct ToothCtx<'a> {
    pub cache: &'a Reader,
    pub w: f64,
    pub h: f64,
    /// The line's document pixels to this view's pixels.
    pub m: Affine,
    pub started: Instant,
    /// The time the frame may spend on new pictures, in ms (0: no limit).
    pub slice_ms: f64,
    /// Show the overview even where the sharp picture is ready.
    pub hold: bool,
    /// The card draws a line's tooth itself, so a line that would be stretched or held is handed to it.
    pub gpu: bool,
}

const BIG: f64 = 6_000_000.0;

/// The boxes of lines worked out, by line, so a frame that finds every picture kept does not read every line's points again.
static BOXES: LazyLock<RwLock<HashMap<Key, Option<(f64, f64, f64, f64)>>>> = LazyLock::new(Default::default);

fn box_kept(line_key: Key, sh: &Value) -> Option<(f64, f64, f64, f64)> {
    if let Some(b) = BOXES.read().unwrap_or_else(|e| e.into_inner()).get(&line_key) {
        return *b;
    }
    let b = box_of(sh);
    BOXES.write().unwrap_or_else(|e| e.into_inner()).insert(line_key, b);
    b
}

/// A box round the line's points, padded by the brush size, in document pixels (a guess, it ignores a trim).
fn box_of(sh: &Value) -> Option<(f64, f64, f64, f64)> {
    let size = sh.get("brush")?.get("size")?.as_f64()?;
    let t = <StrokeShape as serde::Deserialize>::deserialize(sh).ok()?;
    let pts = stroke_point_list(&t.points);
    if pts.is_empty() {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in &pts {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    let pad = size + 2.0;
    Some((x0 - pad, y0 - pad, x1 + pad, y1 + pad))
}

impl ToothCtx<'_> {
    /// The picture of one line for this view: from the caches, or worked out (and noted in `fresh`), or, when the frame has spent its
    /// time, the one it last had stretched to this view.
    pub(crate) fn place(&self, sh: &Value, values: &Value, fresh: &mut Fresh) -> Placed {
        let m = &self.m;
        let k = (m.as_coeffs()[0] * m.as_coeffs()[3] - m.as_coeffs()[1] * m.as_coeffs()[2]).abs().sqrt();
        let k = if k == 0.0 || k.is_nan() { 1.0 } else { k };
        let mut h = Hasher::default();
        h.value(sh, &["id"]);
        let line_key = h.key();
        let (bx0, by0, bx1, by1) = box_kept(line_key, sh)?;
        // Wholly off the view: nothing is worked out for it.
        let corners = [(bx0, by0), (bx1, by0), (bx0, by1), (bx1, by1)].map(|(x, y)| *m * kurbo::Point::new(x, y));
        let (cx0, cx1) = (corners.iter().map(|p| p.x).fold(f64::MAX, f64::min), corners.iter().map(|p| p.x).fold(f64::MIN, f64::max));
        let (cy0, cy1) = (corners.iter().map(|p| p.y).fold(f64::MAX, f64::min), corners.iter().map(|p| p.y).fold(f64::MIN, f64::max));
        if cx1 < 0.0 || cy1 < 0.0 || cx0 > self.w || cy0 > self.h {
            return None;
        }
        let big = (bx1 - bx0) * k * ((by1 - by0) * k) > BIG;
        // Moving the page a whole number of view pixels moves the picture and changes nothing in it.
        let c = m.as_coeffs();
        let (ix, iy) = if big { (0.0, 0.0) } else { (c[4].round(), c[5].round()) };
        // The part of the offset under a pixel, to a quarter of one: the paper moves less than an eighth of a pixel against the page, and a
        // slow pan finds its pictures again instead of working them out for every fraction it passes.
        let (fe, ff) = (((c[4] - ix) * 4.0).round() / 4.0, ((c[5] - iy) * 4.0).round() / 4.0);
        // With the card drawing, a line is its dabs at this view: no picture to make, keep or swap in.
        if self.gpu {
            return self.card(sh, values, line_key, (ix + fe, iy + ff));
        }
        let mut h = Hasher::default();
        h.u64((line_key >> 64) as u64);
        h.u64(line_key as u64);
        for v in &c[..4] {
            h.f64(*v);
        }
        h.f64(fe);
        h.f64(ff);
        h.u64(if big { (self.w as u64) << 32 | self.h as u64 } else { 0 });
        h.u64(0x700d);
        let key = h.key();
        let found = self.cache.picture(key).or_else(|| fresh.find_picture(key));
        let pic = match found {
            Some(p) => p,
            None => {
                let ms = self.slice_ms;
                if ms > 0.0 && self.started.elapsed().as_secs_f64() * 1000.0 > ms {
                    PENDING.fetch_add(1, Ordering::Relaxed);
                    return self.stretched(line_key);
                }
                let local = View { a: c[0], b: c[1], c: c[2], d: c[3], e: fe, f: ff };
                let made = make(sh, values, &local, big.then_some((self.w as u32, self.h as u32)));
                MADE.fetch_add(1, Ordering::Relaxed);
                let pic = Arc::new(match made {
                    Some(p) => Picture::new(p.x, p.y, p.w, p.h, p.data),
                    None => Picture::new(0, 0, 0, 0, Vec::new()),
                });
                fresh.picture(key, pic.clone());
                pic
            }
        };
        // On hold the overview stays up even though this line's sharp picture is ready (it is kept for the swap).
        if self.hold && pic.width > 0 {
            let other_scale = STALE.read().unwrap_or_else(|e| e.into_inner()).get(&line_key).is_some_and(|s| (s.m.as_coeffs()[0], s.m.as_coeffs()[3]) != (c[0], c[3]));
            if other_scale {
                let st = self.stretched(line_key);
                if st.is_some() {
                    HELD.fetch_add(1, Ordering::Relaxed);
                    return st;
                }
            }
        }
        // Kept for stretching while a later zoom catches up: the first picture a line has, and the one at each new scale.
        if pic.width > 0 {
            let same_scale = |s: &Stale| (s.m.as_coeffs()[0], s.m.as_coeffs()[3]) == (c[0], c[3]);
            let have = STALE.read().unwrap_or_else(|e| e.into_inner()).get(&line_key).is_some_and(same_scale);
            if !have {
                STALE.write().unwrap_or_else(|e| e.into_inner()).insert(line_key, Stale { pic: Arc::downgrade(&pic), m: *m, at: (pic.x as f64 + ix, pic.y as f64 + iy) });
            }
        }
        if pic.width == 0 {
            return None;
        }
        Some(Put::Picture(pic.clone(), Affine::translate((pic.x as f64 + ix, pic.y as f64 + iy)), false))
    }

    /// The line for the card to draw at this view (None when the card is not drawing, or the line shows nothing).
    fn card(&self, sh: &Value, values: &Value, line_key: Key, shift: (f64, f64)) -> Placed {
        if !self.gpu {
            return None;
        }
        // Laid where its picture would be (the paper's offset to a quarter of a pixel), so the swap to the picture changes nothing.
        let c = self.m.as_coeffs();
        let at = Affine::new([c[0], c[1], c[2], c[3], shift.0, shift.1]);
        line_for(sh, values, line_key).map(|l| Put::Card(l, at))
    }

    /// The picture a line last had, laid on this view by the matrix that takes that view to this one.
    fn stretched(&self, line_key: Key) -> Placed {
        let st = STALE.read().unwrap_or_else(|e| e.into_inner());
        let s = st.get(&line_key)?;
        let pic = s.pic.upgrade()?;
        let det = s.m.determinant();
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        Some(Put::Picture(pic, self.m * s.m.inverse() * Affine::translate(s.at), true))
    }
}

/// What a line's picture is made from, whatever the view: the points that show, the width law, the settings and the colour.
struct Prepared {
    points: Vec<fl_format::types::StrokePoint>,
    law: WidthLaw,
    p: fl_media::tooth::ToothParams,
    rgb: [u8; 3],
    opacity: f64,
}

fn prepare(sh: &Value, values: &Value) -> Option<Prepared> {
    let t = <StrokeShape as serde::Deserialize>::deserialize(sh).ok()?;
    let all = stroke_point_list(&t.points);
    let cut = trim_stroke_points(&all, t.trim.as_ref())?;
    let simulate = t.real_pressure != Some(true) && all.iter().all(|p| p.p == 0.5);
    let b = &t.brush;
    let law = WidthLaw {
        size: b.size,
        thinning: b.thinning,
        streamline: b.streamline,
        simulate,
        taper_start: if cut.cut_start { 0.0 } else { b.taper_start },
        taper_end: if cut.cut_end { 0.0 } else { b.taper_end },
    };
    let rgba = fl_doc::colour::parse_hex(&t.color).unwrap_or([0, 0, 0, 255]);
    Some(Prepared { points: cut.points, law, p: tooth_params(values), rgb: [rgba[0], rgba[1], rgba[2]], opacity: t.opacity * (rgba[3] as f64 / 255.0) })
}

/// The picture of a line in a view, worked out now: a line's own box, or (`clip`) only the part inside the canvas.
pub fn make(sh: &Value, values: &Value, view: &View, clip: Option<(u32, u32)>) -> Option<fl_media::tooth::ToothPicture> {
    let pr = prepare(sh, values)?;
    let dabs = stroke_dabs(&pr.points, &pr.law, pr.p.press, view);
    tooth_stroke(&dabs, &pr.p, pr.rgb, pr.opacity, view, clip)
}

/// How many times finer than a document pixel the dabs' own limits are worked out (the smallest radius and the closest spacing are a
/// half pixel on the page at 1x, so a thin line zoomed in is not spaced wider than its width asks).
const FINE: f64 = 4.0;

/// A line as the card draws it (`tooth_gpu.rs`): its dabs in document pixels, whatever the view, and the numbers its pigment is worked out
/// from. Kept by line (the same text is the same line), so a zoom reads it and makes nothing.
#[derive(Debug)]
pub struct ToothLine {
    /// The dabs along the line, in document pixels, with the stick's heading in document pixels too. Their spacing is a third of the
    /// width there, as the CPU picture has it once a line is on screen at least three pixels wide.
    pub(crate) dabs: Vec<fl_media::tooth::Dab>,
    pub(crate) p: fl_media::tooth::ToothParams,
    pub(crate) rgb: [u8; 3],
    pub(crate) opacity: f64,
    /// The line and its settings as saved, for the CPU picture of the same line.
    sh: Value,
    values: Value,
}

static LINES: LazyLock<RwLock<HashMap<Key, Option<Arc<ToothLine>>>>> = LazyLock::new(Default::default);

/// How many lines are kept before the oldest are let go (the dabs of one line are a few kilobytes).
const LINES_KEPT: usize = 20_000;

/// The card's line for a shape (kept by the line's key), or None when it draws nothing.
pub(crate) fn line_for(sh: &Value, values: &Value, key: Key) -> Option<Arc<ToothLine>> {
    if let Some(l) = LINES.read().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return l.clone();
    }
    let line = prepare(sh, values).and_then(|pr| {
        let fine = View { a: FINE, b: 0.0, c: 0.0, d: FINE, e: 0.0, f: 0.0 };
        let mut dabs = stroke_dabs(&pr.points, &pr.law, pr.p.press, &fine);
        for d in &mut dabs {
            d.x /= FINE;
            d.y /= FINE;
            d.r /= FINE;
        }
        (!dabs.is_empty()).then(|| Arc::new(ToothLine { dabs, p: pr.p, rgb: pr.rgb, opacity: pr.opacity, sh: sh.clone(), values: values.clone() }))
    });
    let mut all = LINES.write().unwrap_or_else(|e| e.into_inner());
    if all.len() >= LINES_KEPT {
        all.clear();
    }
    all.insert(key, line.clone());
    line
}

/// Forgets the lines kept for the card (tests and measuring).
pub fn clear_lines() {
    LINES.write().unwrap_or_else(|e| e.into_inner()).clear();
}

impl ToothLine {
    #[cfg(test)]
    pub(crate) fn for_test(dabs: Vec<fl_media::tooth::Dab>) -> ToothLine {
        let values = serde_json::json!({});
        ToothLine { dabs, p: tooth_params(&values), rgb: [0, 0, 0], opacity: 1.0, sh: Value::Null, values }
    }

    /// The same line as a CPU picture at a view (the back end that has no card, and the tests that compare the two).
    pub fn picture(&self, m: &Affine) -> Option<(Arc<Picture>, Affine)> {
        let c = m.as_coeffs();
        let (ix, iy) = (c[4].round(), c[5].round());
        let view = View { a: c[0], b: c[1], c: c[2], d: c[3], e: c[4] - ix, f: c[5] - iy };
        let made = make(&self.sh, &self.values, &view, None)?;
        Some((Arc::new(Picture::new(made.x, made.y, made.w, made.h, made.data)), Affine::translate((made.x as f64 + ix, made.y as f64 + iy))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Op, RenderOptions, View as SceneView};
    use serde_json::json;
    use std::sync::Mutex;

    // The slice time and the counters are the process's, so these tests take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn line(i: usize) -> Value {
        let y = 20.0 + (i % 10) as f64 * 14.0;
        let x = 10.0 + (i / 10) as f64 * 6.0;
        json!({
            "id": format!("s{i}"), "type": "stroke", "color": "#c04060", "opacity": 1.0, "realPressure": true,
            "points": [{"x": x, "y": y, "p": 0.4}, {"x": x + 30.0, "y": y + 4.0, "p": 0.9}, {"x": x + 60.0, "y": y - 3.0, "p": 0.5}],
            "brush": {"size": 12.0, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0.0, "taperEnd": 0.0, "capStart": true, "capEnd": true},
            "effects": [{"id": "e", "kind": "tooth", "on": true, "values": {"press": 80, "paper": 2, "seed": 3}}],
        })
    }

    fn doc(n: usize) -> Value {
        json!({
            "format": "frameling", "version": 5, "id": "t", "name": "t", "width": 200.0, "height": 160.0, "fps": 12, "length": 1, "background": "#ffffff",
            "layers": [{"id": "l", "name": "l", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "d"}]}],
            "drawings": {"d": {"id": "d", "kind": "vector", "shapes": (0..n).map(line).collect::<Vec<_>>()}}, "clips": [], "markers": [], "swatches": []
        })
    }

    fn view(scale: f64, dx: f64) -> SceneView {
        SceneView { width: 400, height: 320, transform: [scale, 0.0, 0.0, scale, dx, 0.0] }
    }

    fn images(s: &crate::scene::Scene) -> usize {
        s.ops.iter().filter(|o| matches!(o, Op::Image { .. })).count()
    }

    #[test]
    fn a_tooth_line_is_a_picture_kept_by_line_and_view() {
        let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
        set_slice_ms(0.0);
        let d = doc(3);
        let o = RenderOptions { background: false, ..RenderOptions::default() };
        let s = crate::build_scene(&d, 0.0, &o, &view(2.0, 5.25));
        assert_eq!(images(&s), 3);
        assert_eq!(s.fills(), 0, "the plain outline is not drawn as well");
        assert!(s.unsupported.is_empty(), "{:?}", s.unsupported);
        let before = made();
        // Panned by whole pixels, the pictures are found again.
        let s2 = crate::build_scene(&d, 0.0, &o, &view(2.0, 105.25));
        assert_eq!(made(), before);
        assert_eq!(images(&s2), 3);
        // Zoomed, they are made again.
        crate::build_scene(&d, 0.0, &o, &view(2.5, 5.25));
        assert_eq!(made(), before + 3);
    }

    #[test]
    fn the_picture_is_what_fl_media_makes_for_the_line() {
        let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
        set_slice_ms(0.0);
        let d = doc(1);
        let o = RenderOptions { background: false, ..RenderOptions::default() };
        let s = crate::build_scene(&d, 0.0, &o, &view(1.0, 0.0));
        let Some(Op::Image { image, transform, .. }) = s.ops.iter().find(|o| matches!(o, Op::Image { .. })) else { panic!("no picture") };
        let sh = &d["drawings"]["d"]["shapes"][0];
        let want = make(sh, &sh["effects"][0]["values"], &View { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 }, None).unwrap();
        assert_eq!((image.width, image.height), (want.w, want.h));
        assert_eq!(*image.rgba, want.data);
        let t = transform.as_coeffs();
        assert_eq!((t[4], t[5]), (want.x as f64, want.y as f64));
    }

    #[test]
    fn a_frame_out_of_time_stretches_what_it_had_and_catches_up() {
        let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
        set_slice_ms(0.0);
        clear_stale();
        let d = doc(40);
        let o = RenderOptions { background: false, ..RenderOptions::default() };
        crate::build_scene(&d, 0.0, &o, &view(1.0, 0.0));
        take_pending();
        // No time at all for new pictures: every line is drawn from the one it had, stretched.
        set_slice_ms(1e-9);
        let before = made();
        let s = crate::build_scene(&d, 0.0, &o, &view(1.5, 0.0));
        assert!(made() <= before + 1, "at most the first picture is made when there is no time");
        assert!(take_pending() >= 39);
        assert_eq!(images(&s), 40);
        // With time again they are sharp.
        set_slice_ms(0.0);
        let s = crate::build_scene(&d, 0.0, &o, &view(1.5, 0.0));
        assert_eq!(take_pending(), 0);
        assert_eq!(images(&s), 40);
        assert_eq!(made(), before + 40);
    }

    fn cards(s: &crate::scene::Scene) -> Vec<Affine> {
        s.ops.iter().filter_map(|o| if let Op::Tooth { m, .. } = o { Some(*m) } else { None }).collect()
    }

    #[test]
    fn with_the_card_drawing_every_line_is_handed_over_and_no_picture_is_made() {
        let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
        set_slice_ms(0.0);
        set_hold(false);
        clear_stale();
        take_pending();
        take_held();
        let d = doc(40);
        let o = RenderOptions { background: false, ..RenderOptions::default() };
        set_gpu(true);
        let before = made();
        let first = crate::build_scene(&d, 0.0, &o, &view(1.0, 0.0));
        // A zoom, with the hold the canvas puts on while the view moves: the same, line for line.
        set_hold(true);
        set_slice_ms(1e-9);
        let zoomed = crate::build_scene(&d, 0.0, &o, &view(2.7, 3.0));
        set_slice_ms(0.0);
        set_hold(false);
        set_gpu(false);
        assert_eq!(cards(&first).len(), 40);
        assert!(!cards(&zoomed).is_empty(), "the lines in view are handed over (the rest are off the picture)");
        for s in [&first, &zoomed] {
            assert_eq!(images(s), 0, "no picture for a line the card draws");
            assert_eq!(s.fills(), 0);
        }
        assert_eq!(made(), before, "nothing was worked out for the CPU");
        assert_eq!((take_pending(), take_held()), (0, 0), "nothing to catch up on, nothing held back for a swap");
    }

    #[test]
    fn a_card_line_sits_where_its_picture_would() {
        let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
        set_slice_ms(0.0);
        let d = doc(1);
        let o = RenderOptions { background: false, ..RenderOptions::default() };
        // The picture is made at an offset of a whole pixel plus a quarter-pixel step; the card's line takes the same offset.
        set_gpu(true);
        let s = crate::build_scene(&d, 0.0, &o, &view(2.0, 5.3));
        set_gpu(false);
        let m = cards(&s)[0].as_coeffs();
        assert_eq!((m[0], m[3]), (2.0, 2.0));
        assert_eq!((m[4], m[5]), (5.25, 0.0));
        // ...and the CPU's picture of that very matrix is the picture the plain frame lays.
        let Some(Op::Tooth { line, m }) = s.ops.iter().find(|o| matches!(o, Op::Tooth { .. })) else { panic!("no line") };
        let (pic, at) = line.picture(m).expect("a picture");
        let plain = crate::build_scene(&d, 0.0, &o, &view(2.0, 5.3));
        let Some(Op::Image { image, transform, .. }) = plain.ops.iter().find(|o| matches!(o, Op::Image { .. })) else { panic!("no picture") };
        assert_eq!(*image.rgba, *pic.rgba);
        assert_eq!(transform.as_coeffs()[4..], at.as_coeffs()[4..]);
    }

    #[test]
    fn a_line_with_other_effects_after_its_tooth_is_still_the_first_tooth() {
        let mut l = line(0);
        l["effects"] = json!([
            {"id": "a", "kind": "blur", "on": true, "values": {"radius": 0}},
            {"id": "b", "kind": "tooth", "on": true, "values": {"press": 80}},
            {"id": "c", "kind": "glow", "on": true, "values": {"strength": 50}},
        ]);
        // The blur does nothing, so the tooth is the first effect that does something, and the glow runs on its picture.
        assert!(matches!(first_tooth(&l), Some((_, true))));
        l["effects"][2]["on"] = json!(false);
        assert!(matches!(first_tooth(&l), Some((_, false))));
        l["effects"][0]["values"]["radius"] = json!(4);
        assert!(first_tooth(&l).is_none(), "a blur that blurs comes first");
    }

    /// The images of a scene with, for each, whether it was drawn smooth.
    fn smooth(s: &crate::scene::Scene) -> Vec<bool> {
        s.ops.iter().filter_map(|o| if let Op::Image { smooth, .. } = o { Some(*smooth) } else { None }).collect()
    }

    #[test]
    fn on_hold_every_line_shows_its_overview_until_the_hold_is_let_go() {
        let _t = TURN.lock().unwrap_or_else(|e| e.into_inner());
        set_slice_ms(0.0);
        clear_stale();
        let d = doc(40);
        let o = RenderOptions { background: false, ..RenderOptions::default() };
        let first = crate::build_scene(&d, 0.0, &o, &view(0.75, 0.0));
        assert!(smooth(&first).iter().all(|s| !s), "sharp pictures are drawn plainly");
        take_pending();
        take_held();
        // Zoomed with a few milliseconds a frame: the lines made are kept but not shown, so no line is sharp while others are stretched.
        set_hold(true);
        set_slice_ms(1e-9);
        let s = crate::build_scene(&d, 0.0, &o, &view(1.75, 0.0));
        assert_eq!(smooth(&s), vec![true; 40], "all overview, smoothly stretched");
        assert!(take_pending() >= 39);
        // Time to make them all: still all overview (the sharp ones are ready and held back).
        set_slice_ms(0.0);
        let s = crate::build_scene(&d, 0.0, &o, &view(1.75, 0.0));
        assert_eq!(smooth(&s), vec![true; 40]);
        assert_eq!(take_pending(), 0);
        assert_eq!(take_held(), 40);
        // Let go: all of them are sharp at once, from what was kept, and nothing is made.
        set_hold(false);
        let before = made();
        let s = crate::build_scene(&d, 0.0, &o, &view(1.75, 0.0));
        assert_eq!(smooth(&s), vec![false; 40]);
        assert_eq!(made(), before);
        assert_eq!(take_held(), 0);
    }
}

#[cfg(test)]
mod bench {
    use super::*;
    use crate::scene::{RenderOptions, View as SceneView};
    use serde_json::json;

    fn chalk_doc(n: usize) -> Value {
        let shapes: Vec<Value> = (0..n)
            .map(|i| {
                let (x, y) = ((i * 37 % 1900) as f64, (i * 53 % 1060) as f64);
                let pts: Vec<Value> = (0..14).map(|k| json!({"x": x + k as f64 * 8.0, "y": y + (k as f64 * 0.7).sin() * 10.0, "p": 0.3 + 0.05 * k as f64})).collect();
                json!({"id": format!("s{i}"), "type": "stroke", "color": "#f4efe6", "opacity": 1.0, "realPressure": true, "points": pts,
                    "brush": {"size": 8.0 + (i % 18) as f64, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0.0, "taperEnd": 0.0, "capStart": true, "capEnd": true, "tip": {"kind": "chalk", "dry": "chalk", "amount": 0.75, "grain": 1}},
                    "effects": [{"id": "e", "kind": "tooth", "on": true, "values": {"press": 70, "paper": 2, "seed": i % 1000}}]})
            })
            .collect();
        json!({"format": "frameling", "version": 5, "id": "t", "name": "t", "width": 1920.0, "height": 1080.0, "fps": 12, "length": 1, "background": "#20242b",
            "layers": [{"id": "l", "name": "l", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "d"}]}],
            "drawings": {"d": {"id": "d", "kind": "vector", "shapes": shapes}}, "clips": [], "markers": [], "swatches": []})
    }

    #[test]
    #[ignore = "a measurement: cargo test --release -p fl-render bench -- --ignored --nocapture"]
    fn chalk_heavy_frames() {
        let d = chalk_doc(1500);
        let o = RenderOptions { background: false, ..RenderOptions::default() };
        let t = |ms: f64, z: f64, dx: f64| {
            set_slice_ms(ms);
            let t0 = Instant::now();
            let s = crate::build_scene(&d, 0.0, &o, &SceneView { width: 860, height: 540, transform: [z, 0.0, 0.0, z, dx, 0.0] });
            (t0.elapsed().as_secs_f64() * 1000.0, s.ops.len(), take_pending())
        };
        println!("cold at 0.45x, no limit: {:?}", t(0.0, 0.45, 10.0));
        println!("warm, same view:         {:?}", t(0.0, 0.45, 10.0));
        println!("warm, panned a whole px: {:?}", t(0.0, 0.45, 110.0));
        for z in [0.5, 0.6, 0.8, 1.2, 2.0, 3.0] {
            println!("zoom step to {z}, 8 ms slice: {:?}", t(8.0, z, 10.0));
        }
        let mut n = 0;
        loop {
            let r = t(8.0, 3.0, 10.0);
            n += 1;
            if r.2 == 0 || n > 400 {
                println!("settled after {n} more frames, last {:?}", r);
                break;
            }
        }
    }
}

//! Procreate brushes: a .brush (one brush) and a .brushset (many) (`src/brushes/import/procreate.ts`). Each brush is a zip holding
//! `Brush.archive` (the settings, an Apple keyed archive: see bplist.rs), `Shape.png` (the tip), sometimes `Grain.png` (the paper),
//! `QuickLook/Thumbnail.png` (Procreate's own picture of a stroke) and, for a dual brush, a `Sub01` folder. A set is a zip of one such
//! folder per brush with a list, `brushset.plist`, for the set's name and the order.
//!
//! Read from real free files (a CC0 pack and an MIT repo), from notes others published about the format (topsd's, CC BY 4.0) and
//! from Procreate's own handbook for what each setting is called. Not from any code with a copyleft licence. Procreate does not
//! publish the format, so what a number means on screen was settled by laying a stroke drawn here beside Procreate's own thumbnail
//! of the same brush. Anything that could not be mapped honestly is left out with a note, never guessed at silently.

use super::bplist::{Dict, PlistValue, parse_plist, unarchive};
use super::krita::decode_tip_png;
use super::stand_in::{StandInTip, canvas_paper, charcoal_paper, clay_paper, dry_acrylic_paper, fibre_paper, pastel_paper, splatter_paper, stand_in_tip};
use super::tip::{Tip, tip_from};
use super::types::{BrushProblem, Format, ImportResult, ImportedBrush, R, plural, problem};
use super::zip::{Zip, ZipItem, open_zip};
use super::{Route, clean_wide, stamp_json};
use fl_dab::curve::clean_curve;
use fl_dab::js_round;
use fl_dab::packed::packed_data;
use fl_dab::stamp::{MAX_SOFT_STAMP, PixelStamp};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The most one brush's settings may unpack to (the biggest real ones are about 10 KB).
const MAX_ARCHIVE_BYTES: usize = 2 * 1024 * 1024;
const MAX_PICTURE_BYTES: usize = 32 * 1024 * 1024;
const MAX_LIST_BYTES: usize = 4 * 1024 * 1024;
/// Tip and grain pixels a whole file may decode: a set of full size tips stops here, with a note, not after a minute of work.
const MAX_PIXEL_BUDGET: i64 = 256 * 1024 * 1024;

/// How big a brush comes in when there is nothing better to go on: 1 is a hundred pixels.
pub const PIXELS_PER_SIZE: f64 = 100.0;
/// The widest a brush comes in at, whatever its stroke picture shows.
const MAX_SIZE: f64 = 300.0;

const TIP_GAMMA: f64 = 2.2;
pub const TIP_HAZE: f64 = 0.4;
const HALO_MIN: f64 = 1.15;
const HALO_MIN_SIZE: f64 = 40.0;
/// A tip under this share covered (cells with over a tenth of paint) is a few specks on empty paper.
pub const SPECKLED_UNDER: f64 = 0.1;

/// The width of the picture most files carry. Procreate draws every brush's picture on one preview canvas and shrinks it to the
/// file's picture, so a narrower picture (22 files have one 327 wide) shows a brush that many times smaller. Sizes and lengths here
/// are in pixels of a picture this wide, whatever the file's own picture is.
pub const PREVIEW_WIDTH: f64 = 1060.0;
/// How many pixels of a 1060 wide picture one pixel of a picture `width` wide is.
fn preview_scale(width: usize) -> f64 {
    PREVIEW_WIDTH / width.max(1) as f64
}
/// How long a taper of 1 is, in pixels of that picture: half its width.
const TAPER_PIXELS: f64 = 530.0;
/// A classic taper that only fades is read at least this long (pixels of Procreate's picture) at the start and at the end (see `FADE_TAPER_MIN_START` in src/brushes/import/procreate.ts).
const FADE_TAPER_MIN_START: f64 = 220.0;
const FADE_TAPER_MIN_END: f64 = 260.0;
/// A taper's fade counts only for a taper whose size is under this.
const TAPER_FADE_MAX: f64 = 0.95;
/// The power Procreate raises a taper's opacity loss to (`pow(taperOpacity * (1 - amount ^ shape), 2.5)`).
const TAPER_FADE_POWER: f64 = 2.5;
/// The power Procreate raises the pen's opacity controls (pressure, speed, tilt) to: a light touch is lighter than a straight line says (`pow(scaled, 2.5)`).
const OPACITY_POWER: f64 = 2.0;
/// The same for a pen control that lifts the opacity ceiling instead of the flow: Procreate's pictures of 26 pens with the pressure fully on
/// opacity are about half strength at the ends of the stroke, which a straight line gives and a square does not.
const CEILING_POWER: f64 = 1.0;
/// Between these spacings (a share of the tip) a tip is stamped so densely that the pen's transfer control is a ceiling, not a flow. A spacing of 0 means none was set.
const DENSE_SPACING_MIN: f64 = 0.0012;
const DENSE_SPACING_MAX: f64 = 0.01;
/// Procreate's pressure on size is steeper than a straight line: a plain diagonal in the file draws about a quarter too wide at the
/// shoulders of the preview stroke (the 6B Pencil), so a power curve of this stands in for it (`PRESSURE_SIZE_POWER` in procreate.ts).
const PRESSURE_SIZE_POWER: f64 = 1.5;

/// The curve y = x^p as a few points, for a pen route.
fn power_curve(p: f64) -> Vec<[f64; 2]> {
    [0.0, 0.25, 0.5, 0.75, 1.0].iter().map(|x: &f64| [*x, js_round(libm::pow(*x, p) * 1000.0) / 1000.0]).collect()
}
/// A tip stamped this many times at each step or more fills in so fast that a light pen touch leaves it solid.
const MANY_STAMPS: i64 = 8;
const JITTER_THROW: f64 = 0.19;
/// The smallest a brush comes in at: a hairline, one pixel across (1px, Line and Sketch brush are one or two pixel lines in Procreate).
const MIN_SIZE: f64 = 1.0;
const SHALLOW_GRAIN: f64 = 0.25;
/// A round tip this soft or softer, with no paper, builds up dab by dab (see `soft_round`).
/// A paper picture whose lights and darks are this close (out of 255) is a faint ripple.
const FAINT_PAPER_SPREAD: i32 = 100;
const SOFT_ROUND_MAX: f64 = 0.5;
/// How much of its paint a soft round brush lays along a run of dabs one tip wide (what the airbrush's picture peaks near).
const SOFT_BUILD: f64 = 0.99;
/// Under this many pixels across a soft tip is a fine line, not a spray, and keeps its full strength (Line is 4 pixels and dark in Procreate's picture).
const SOFT_ROUND_MIN_SIZE: f64 = 12.0;
const GRIT_HOLD: f64 = 0.12;
const MAX_ROUTES: usize = 16;
/// A stroke picture's line this many pixels across or less is a hairline, measured by its ink and not by how far it smears.
const HAIRLINE_RUN: usize = 4;
/// The biggest a pattern tip comes in at: the widest a brush may be, so it fills Procreate's picture of a stroke from its first dab.
const PATTERN_MAX: f64 = 2000.0;
/// A second brush is laid between a twentieth and four times the first's width.
/// The second brush is stamped this many times bigger through each dab than its own picture of a stroke shows it (matched by eye on
/// Dappled Metal: its speckles in Procreate's picture of the first brush are about two and a half times the size they are in its own).
const LAID_EACH_BIGGER: f64 = 2.7;
const LAID_SHARE: (f64, f64) = (0.05, 4.0);

fn tip_light() -> &'static (Vec<f64>, Vec<f64>) {
    static L: OnceLock<(Vec<f64>, Vec<f64>)> = OnceLock::new();
    L.get_or_init(|| {
        let light: Vec<f64> = (0..256).map(|v| 255.0 * libm::pow(v as f64 / 255.0, TIP_GAMMA)).collect();
        let haze = light.iter().enumerate().map(|(i, v)| v.max(255.0 * TIP_HAZE * (i as f64 / 255.0))).collect();
        (light, haze)
    })
}

fn throw_of(jitter: f64) -> f64 {
    JITTER_THROW * libm::pow(jitter, 1.5)
}

/// True for a tip that is mostly empty, a scatter of specks (see SPECKLED_UNDER).
pub fn speckled(st: &PixelStamp) -> bool {
    let strong: Vec<bool> = st.colours.iter().map(|h| (if h.len() > 7 { u32::from_str_radix(h.get(7..9).unwrap_or("ff"), 16).unwrap_or(0) } else { 255 }) > 25).collect();
    let n = st.cells.iter().filter(|c| **c > 0 && strong[**c as usize - 1]).count();
    !st.cells.is_empty() && (n as f64 / st.cells.len() as f64) < SPECKLED_UNDER
}

/// How far the tip's farthest visible cell is from its centre, as a share of half its longer side.
pub fn reach_of(st: &PixelStamp) -> f64 {
    let cx = (st.w as f64 - 1.0) / 2.0;
    let cy = (st.h as f64 - 1.0) / 2.0;
    let mut far = 0f64;
    for y in 0..st.h {
        for x in 0..st.w {
            if st.cells[y * st.w + x] != 0 {
                far = far.max(fl_dab::hypot(x as f64 - cx, y as f64 - cy));
            }
        }
    }
    far / 0.5f64.max((st.w.max(st.h) as f64 - 1.0) / 2.0)
}

// ---------------------------------------------------------------- papers

/// What the files name for a paper, and which paper Frameling draws for it.
struct StandIn {
    words: Regex,
    paper: &'static str,
    crisp: bool,
    fibre: bool,
    make: Option<fn() -> Value>,
    scale: Option<f64>,
    hold: Option<f64>,
    grit: bool,
    share: f64,
    what: &'static str,
    /// See `Grain.fine` in fl-dab: each pixel averages a 2 by 2 patch of a paper twice as fine.
    fine: bool,
    /// The paper rides along with each dab instead of staying put under the page.
    roll: bool,
    /// The paper is laid through each dab the way a grain picture in the file is (its own scale, zoom, movement and turn).
    place: bool,
    /// The paper is a level the paint has to rise above (Procreate's Height blend), so it cuts hard where the paint is faint and leaves a solid stroke solid.
    height: bool,
}

fn stand_ins() -> &'static Vec<StandIn> {
    static S: OnceLock<Vec<StandIn>> = OnceLock::new();
    S.get_or_init(|| {
        let re = |w: &str| Regex::new(&format!("(?i){w}")).unwrap();
        vec![
            StandIn { words: re("charcoal|corse|coarse"), paper: "fine", crisp: false, fibre: false, make: Some(charcoal_paper), scale: Some(0.25), hold: Some(0.15), grit: true, share: 0.7, what: "a gritty paper drawn to look like charcoal paper", fine: true, roll: false, place: false, height: false },
            // Grunge is the paper under Dry Brush Flat Paint Messy: ragged all round at the edge, solid in the middle (the charcoal recipe does that).
            StandIn { words: re("grunge"), paper: "fine", crisp: false, fibre: false, make: Some(charcoal_paper), scale: Some(0.25), hold: Some(0.15), grit: true, share: 0.7, what: "a rough gritty paper", fine: true, roll: false, place: false, height: false },
            StandIn { words: re("artery-?clay"), paper: "fine", crisp: false, fibre: false, make: Some(clay_paper), scale: None, hold: None, grit: true, share: 0.12, what: "a rough clay paper", fine: false, roll: true, place: true, height: true },
            StandIn { words: re("splatter"), paper: "fine", crisp: true, fibre: false, make: Some(splatter_paper), scale: None, hold: Some(0.05), grit: true, share: 0.98, what: "a speckled paper", fine: false, roll: false, place: false, height: false },
            StandIn { words: re("pastel"), paper: "laid", crisp: false, fibre: true, make: Some(pastel_paper), scale: None, hold: None, grit: false, share: 1.0, what: "a fine toothed paper drawn to look like pastel paper", fine: false, roll: false, place: false, height: false },
            StandIn { words: re("canvas|linen|weave|cloth"), paper: "laid", crisp: false, fibre: false, make: Some(canvas_paper), scale: Some(1.25), hold: None, grit: false, share: 0.7, what: "a canvas weave", fine: false, roll: false, place: false, height: false },
            StandIn { words: re("charcoal|coarse|corse|rough|grit|chalk|sand|noise|grain|graphite|pencil|concrete|stone|gravel|splatter"), paper: "fine", crisp: false, fibre: false, make: None, scale: None, hold: None, grit: true, share: 0.75, what: "a gritty paper", fine: false, roll: false, place: false, height: false },
            // Dry Acrylic Wash is the paper under Messy Flat Oil: solid black in Procreate's picture with a few dotted lines and torn ends. A level the paint rises above, so it tears the faint ends and leaves the full stroke solid (a quarter of the depth, since the Height blend multiplies it by twelve).
            StandIn { words: re("dry-?acrylic"), paper: "laid", crisp: false, fibre: true, make: Some(dry_acrylic_paper), scale: None, hold: None, grit: false, share: 0.25, what: "a dry paper that barely holds the paint back", fine: false, roll: false, place: false, height: true },
            StandIn { words: re("pastel|watercolou?r|cotton|paper|fibre|fiber|felt|wash"), paper: "laid", crisp: false, fibre: true, make: None, scale: None, hold: None, grit: false, share: 1.0, what: "a soft fibrous paper", fine: false, roll: false, place: false, height: false },
            StandIn { words: re("canvas|linen|laid|weave|cloth"), paper: "laid", crisp: false, fibre: false, make: None, scale: None, hold: None, grit: false, share: 0.7, what: "a paper with a weave", fine: false, roll: false, place: false, height: false },
        ]
    })
}

fn blank_grain() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new("(?i)blank").unwrap())
}

/// The stand in for a named paper. A crisp one is only for a brush that does not filter its paper.
fn stand_in_for(s: &Settings, name: &str) -> Option<&'static StandIn> {
    let filtered = s.bool("textureFilter");
    stand_ins().iter().find(|g| g.words.is_match(name) && !(g.crisp && filtered))
}

/// Whether the brush's named paper is a soft one (pastel, watercolour), which is the kind that gets the blotch tip's soft edge.
fn on_soft_paper(s: &Settings) -> bool {
    let name = s.str("bundledGrainPath").unwrap_or("");
    stand_ins().iter().find(|g| g.words.is_match(name)).is_some_and(|g| g.fibre)
}

/// The last part of a path, whichever slash it uses.
fn base(p: &str) -> &str {
    &p[p.rfind(['/', '\\']).map(|i| i + 1).unwrap_or(0)..]
}

// ---------------------------------------------------------------- the settings

pub struct Settings<'a> {
    d: &'a Dict,
}

impl Settings<'_> {
    fn num(&self, k: &str, fallback: f64) -> f64 {
        match self.d.get(k) {
            Some(PlistValue::Num(v)) if v.is_finite() => *v,
            _ => fallback,
        }
    }
    /// A number only when the file really has one.
    fn has(&self, k: &str) -> bool {
        matches!(self.d.get(k), Some(PlistValue::Num(_)))
    }
    fn bool(&self, k: &str) -> bool {
        matches!(self.d.get(k), Some(PlistValue::Bool(true)))
    }
    fn str(&self, k: &str) -> Option<&str> {
        match self.d.get(k) {
            Some(PlistValue::Str(s)) if !s.is_empty() => Some(s),
            _ => None,
        }
    }
    /// A pen curve (`{ points: ["{0.0, 0.0}", ...] }`) as points, or None when it is not one or not there.
    fn curve(&self, k: &str) -> Option<Vec<[f64; 2]>> {
        let PlistValue::Dict(d) = self.d.get(k)? else { return None };
        let PlistValue::Array(pts) = d.get("points")? else { return None };
        let mut out = Vec::new();
        for p in pts.iter().take(64) {
            let PlistValue::Str(p) = p else { continue };
            if let Some(q) = point_of(p) {
                out.push(q);
            }
        }
        if out.len() >= 2 { Some(out) } else { None }
    }
}

/// `{x, y}` as two numbers.
fn point_of(p: &str) -> Option<[f64; 2]> {
    let inner = p.trim().strip_prefix('{')?.strip_suffix('}')?;
    let mut parts = inner.split(',');
    let (a, b) = (parts.next()?.trim(), parts.next()?.trim());
    if parts.next().is_some() {
        return None;
    }
    let ok = |t: &str| !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'));
    if !ok(a) || !ok(b) {
        return None;
    }
    let (x, y) = (a.parse::<f64>().ok()?, b.parse::<f64>().ok()?);
    (x.is_finite() && y.is_finite()).then_some([x, y])
}

/// The settings of a brush's `Brush.archive`. A `BrushProblem` when it is not a Procreate brush's.
fn settings_dict(bytes: &[u8]) -> R<Dict> {
    let root = unarchive(&parse_plist(bytes)?)?;
    let not = || problem("That does not look like a Procreate brush: the settings in it are not in the shape Procreate keeps them.");
    let Some(PlistValue::Dict(d)) = root else { return not() };
    // A brush has at least a size or a name and says its class; anything else is some other keyed archive.
    if !matches!(d.get("$classname"), Some(PlistValue::Str(s)) if s == "SilicaBrush") && !d.has("paintSize") && !d.has("plotSpacing") {
        return problem("That does not look like a Procreate brush: it has none of the settings a brush has.");
    }
    Ok(apply_load_rules(d))
}

/// The six pencil taper settings and the finger taper setting each one falls back to.
pub const PENCIL_TAPER_KEYS: [(&str, &str); 6] = [
    ("pencilTaperStartLength", "taperStartLength"),
    ("pencilTaperEndLength", "taperEndLength"),
    ("pencilTaperShape", "taperShape"),
    ("pencilTaperOpacity", "taperOpacity"),
    ("pencilTaperSize", "taperSize"),
    ("pencilTaperSizeLinked", "taperSizeLinked"),
];

/// The four settings an old `dynamicsPressureSpeed` fills in.
pub const PRESSURE_RESPONSE_KEYS: [&str; 4] = ["dynamicsPressureResponse", "dynamicsPressureOpacitySpeed", "dynamicsPressureSizeSpeed", "dynamicsPressureBleedSpeed"];

/// A key the file really has (a null counts as not there).
fn there(d: &Dict, k: &str) -> bool {
    !matches!(d.get(k), None | Some(PlistValue::Null))
}

/// What Procreate does to a brush's settings as it opens the file (`-[ValkyrieBrush initWithCoder:]`), so a file from an older
/// Procreate, or one that leaves a setting out, reads the way Procreate reads it. The same rules, in the same order, are in
/// src/brushes/import/loadRules.ts (the spec is board doc procreate-rev-engineer-spec, section 2.2):
/// 1. `extendedBlend`, when there, is the blend mode (even 0); `blendMode` only when it is not.
/// 2. A `dualBlendMode` of 3 (Add) becomes 0 (Normal).
/// 3. A missing `textureOrientation` is read from `grainOrientation`.
/// 4. Each missing `pencilTaper...` is read from its `taper...` twin.
/// 5. A missing `dynamicsWetAccumulation` is read from `dynamicsSmudgeAccumulation` (0.5 when that is missing too).
/// 6. An old `dynamicsPressureSpeed` sets the four response settings the file leaves out.
/// Rules 7 (a blank built in is solid white) and 8 (a `Reset/` folder is never a brush) are about files: see `is_blank_built_in`
/// and `brush_folders`.
pub fn apply_load_rules(mut d: Dict) -> Dict {
    if let Some(PlistValue::Num(e)) = d.get("extendedBlend") {
        let e = *e;
        d.set("blendMode".into(), PlistValue::Num(e));
    }
    if matches!(d.get("dualBlendMode"), Some(PlistValue::Num(v)) if *v == 3.0) {
        d.set("dualBlendMode".into(), PlistValue::Num(0.0));
    }
    if !there(&d, "textureOrientation") && there(&d, "grainOrientation") {
        let v = d.get("grainOrientation").cloned().unwrap();
        d.set("textureOrientation".into(), v);
    }
    for (pencil, finger) in PENCIL_TAPER_KEYS {
        if !there(&d, pencil) && there(&d, finger) {
            let v = d.get(finger).cloned().unwrap();
            d.set(pencil.into(), v);
        }
    }
    if !there(&d, "dynamicsWetAccumulation") {
        let v = match d.get("dynamicsSmudgeAccumulation") {
            Some(PlistValue::Num(v)) => *v,
            _ => 0.5,
        };
        d.set("dynamicsWetAccumulation".into(), PlistValue::Num(v));
    }
    if let Some(PlistValue::Num(speed)) = d.get("dynamicsPressureSpeed") {
        let speed = *speed;
        for k in PRESSURE_RESPONSE_KEYS {
            if !there(&d, k) {
                d.set(k.into(), PlistValue::Num(speed));
            }
        }
    }
    d
}

/// The built in "no picture" tip or paper Procreate names for a brush that has none: it binds a solid white texture.
pub fn is_blank_built_in(name: &str) -> bool {
    blank_grain().is_match(base(name))
}

// ---------------------------------------------------------------- pictures

#[derive(Default)]
pub struct Pictures {
    pub shape: Option<Vec<u8>>,
    pub grain: Option<Vec<u8>>,
    /// Procreate's own picture of a stroke with this brush (`QuickLook/Thumbnail.png`), when the file carries one.
    pub thumb: Option<Vec<u8>>,
    /// The brush has a second brush inside it (a dual brush).
    pub sub: bool,
    /// The dual brush's own `Sub01/Brush.archive`, `Sub01/Shape.png` and why they could not be read, when the file has them.
    pub sub_archive: Option<Vec<u8>>,
    pub sub_shape: Option<Vec<u8>>,
    /// Procreate's picture of a stroke of the dual brush alone (`Sub01/QuickLook/Thumbnail.png`): it says how wide the second brush is.
    pub sub_thumb: Option<Vec<u8>>,
    pub sub_problem: Option<String>,
}

/// Spends the file's pixel budget; a plain message when it is gone.
pub struct Budget {
    left: i64,
}
impl Default for Budget {
    fn default() -> Budget {
        Budget { left: MAX_PIXEL_BUDGET }
    }
}
impl Budget {
    pub fn spend(&mut self, px: usize) -> R<()> {
        self.left -= px as i64;
        if self.left < 0 {
            return problem("That file has more tip pictures than Frameling will open at once.");
        }
        Ok(())
    }
}

enum Shaped {
    Solid,
    Tip { w: usize, h: usize, tip: Tip, hazy: Option<Tip>, halo: f64 },
}

/// In Procreate's tip white paints. `inverted` flips it, as the brush's own flag does.
fn shape_tip(png: &[u8], inverted: bool, budget: &mut Budget) -> R<Shaped> {
    shape_tip_cropped(png, inverted, budget, 1.0)
}

/// `shape_tip` of only the middle `crop` of the picture, across and down (1 is all of it): for a tip drawn far bigger than a brush can be,
/// where the part that shows in Procreate's picture is its middle.
fn shape_tip_cropped(png: &[u8], inverted: bool, budget: &mut Budget, crop: f64) -> R<Shaped> {
    let (fw, fh, fpx) = decode_tip_png(png)?;
    budget.spend(fw * fh)?;
    let (w, h, px) = if crop < 0.999 {
        let (cw, ch) = (((fw as f64 * crop).round() as usize).clamp(8, fw), ((fh as f64 * crop).round() as usize).clamp(8, fh));
        let (ox, oy) = ((fw - cw) / 2, (fh - ch) / 2);
        let mut out = Vec::with_capacity(cw * ch * 4);
        for y in 0..ch {
            let from = ((oy + y) * fw + ox) * 4;
            out.extend_from_slice(&fpx[from..from + cw * 4]);
        }
        (cw, ch, out)
    } else {
        (fw, fh, fpx)
    };
    let lum = |i: usize| ((px[i] as u32 * 77 + px[i + 1] as u32 * 151 + px[i + 2] as u32 * 28) >> 8) as usize;
    let (light, haze) = tip_light();
    let paint_with = |table: &[f64], i: usize| -> f64 { (table[if inverted { 255 - lum(i) } else { lum(i) }] * px[i + 3] as f64) / 255.0 };
    // A tip that is white all over (some brushes paint with a plain square) is a square, not a picture of one.
    let mut weakest = 255f64;
    let mut i = 0;
    while i < px.len() && weakest > 250.0 {
        weakest = weakest.min(paint_with(light, i));
        i += 4;
    }
    if weakest > 250.0 {
        return Ok(Shaped::Solid);
    }
    let mut read_plain = |x: usize, y: usize, out: &mut [f64; 4]| *out = [0.0, 0.0, 0.0, paint_with(light, (y * w + x) * 4)];
    let plain = tip_from(w, h, &mut read_plain, false, MAX_SOFT_STAMP)?;
    // Does the faint speckle add a halo? Then keep it, and say how much further out the tip now reaches.
    let mut read_hazy = |x: usize, y: usize, out: &mut [f64; 4]| *out = [0.0, 0.0, 0.0, paint_with(haze, (y * w + x) * 4)];
    let hazy = tip_from(w, h, &mut read_hazy, false, MAX_SOFT_STAMP)?;
    let halo = reach_of(&hazy.stamp) / 0.01f64.max(reach_of(&plain.stamp));
    Ok(Shaped::Tip { w, h, tip: plain, hazy: if halo >= HALO_MIN { Some(hazy) } else { None }, halo })
}

/// Which column of a 2015 file's scribble picture, from the thinnest, stands for the width of a tip that turns along the line.
const SCRIBBLE_RANK: f64 = 0.25;

/// How wide one dab is in Procreate's own picture of the stroke, in pixels, or None when the picture cannot say.
fn stroke_width(png: &[u8], budget: &mut Budget, thrown: bool, slanted: bool, ran: &mut usize, picture_w: &mut usize, filled: &mut bool) -> R<Option<f64>> {
    let (w, h, px) = decode_tip_png(png)?;
    budget.spend(w * h)?;
    if w < 8 || h < 8 {
        return Ok(None);
    }
    let mut runs: Vec<usize> = Vec::new();
    // How much ink each column holds, as pixels of full paint: a hairline shrunk into a small picture is only a faint smear a pixel or two
    // wide, so its run overstates it, and this is the width it would have as a solid line.
    let mut ink: Vec<f64> = Vec::new();
    // Columns whose paint reaches both the top and the bottom edge of the picture.
    let mut reaching = 0usize;
    for x in 0..w {
        let (mut best, mut run) = (0usize, 0usize);
        let (mut first, mut last) = (-1i64, -1i64);
        for y in 0..h {
            if px[(y * w + x) * 4 + 3] > 12 {
                run += 1;
                best = best.max(run);
                if first < 0 {
                    first = y as i64;
                }
                last = y as i64;
            } else {
                run = 0;
            }
        }
        // A brush that throws its dabs off the line draws a cloud: there the longest unbroken run is one speck, so the
        // whole reach of the cloud is measured instead, and the caller takes the throw back off it.
        if first >= 0 && first <= 1 && last >= h as i64 - 2 {
            reaching += 1;
        }
        if best > 0 {
            runs.push(if thrown { (last - first + 1) as usize } else { best });
            ink.push((0..h).map(|y| px[(y * w + x) * 4 + 3] as f64 / 255.0).sum());
        }
    }
    if runs.len() < 8 {
        return Ok(None);
    }
    *ran = runs.len();
    // Only a picture shaped like the preview canvas is counted up to its width: the 2015 files carry a 440 by 276 one that was drawn some other
    // way, and scaled up Sequins and Plain Stitch came out two and a half times as big as Procreate's own picture of them.
    *picture_w = if w as f64 / h as f64 > 3.0 { w } else { PREVIEW_WIDTH as usize };
    runs.sort_unstable();
    // A long thin tip that turns along the line is cut on the slant by most columns, which reads it thicker than it is: there the middle column is the
    // fair one. The 2015 files' small picture is a hand scribble that turns every which way, so more of its columns are cut on a steep slant and the
    // quarter-way one is fair there (the middle one read Plain Stitch 39 across where Procreate's own picture of it holds 34).
    let slant_rank = if w as f64 / h as f64 > 3.0 { 0.5 } else { SCRIBBLE_RANK };
    let wide = runs[(runs.len() as f64 * if slanted { slant_rank } else { 0.9 }).floor() as usize];
    // A stroke that fills the picture top to bottom was drawn bigger than the picture: it cannot say how wide the dab is, only that it is
    // at least as tall as the picture, so that is what comes back (Flat Paint Hatcher and the stipplers draw far past the edges).
    if wide >= h - 1 || reaching * 5 >= runs.len() {
        *filled = true;
        return Ok(Some(h as f64));
    }
    if wide > 0 && wide <= HAIRLINE_RUN && !thrown {
        ink.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let solid = ink[(ink.len() as f64 * 0.9).floor() as usize];
        return Ok(Some(solid.max(0.5).min(wide as f64)));
    }
    Ok(if wide > 0 { Some(wide as f64) } else { None })
}


/// The first repeat in a row of dots: the lag (in cells) where the rows of `a` (`w` across) match themselves best after the first dip,
/// looking only at columns `x0..x1` of rows `y0..y1`. None when nothing repeats.
fn row_period(a: &[f32], w: usize, x0: usize, x1: usize, y0: usize, y1: usize, min_lag: usize, max_lag: usize) -> Option<f64> {
    let max_lag = max_lag.min((x1 - x0).saturating_sub(4));
    if max_lag <= min_lag + 2 || y1 <= y0 {
        return None;
    }
    let mut sum = 0f64;
    let mut n = 0f64;
    for y in y0..y1 {
        for x in x0..x1 {
            sum += a[y * w + x] as f64;
            n += 1.0;
        }
    }
    let mean = sum / n.max(1.0);
    let mut var = 0f64;
    for y in y0..y1 {
        for x in x0..x1 {
            let d = a[y * w + x] as f64 - mean;
            var += d * d;
        }
    }
    if var < 1e-9 {
        return None;
    }
    let corr: Vec<f64> = (0..=max_lag)
        .map(|lag| {
            let mut c = 0f64;
            for y in y0..y1 {
                for x in x0..x1 - lag {
                    c += (a[y * w + x] as f64 - mean) * (a[y * w + x + lag] as f64 - mean);
                }
            }
            c / var * (x1 - x0) as f64 / (x1 - x0 - lag) as f64
        })
        .collect();
    // After the correlation first drops under a third, the first peak that climbs back over a third is the repeat.
    let mut low = false;
    let mut best: Option<usize> = None;
    for lag in 1..max_lag {
        if corr[lag] < 0.33 {
            low = true;
        }
        if low && lag >= min_lag && corr[lag] >= 0.33 && corr[lag] >= corr[lag - 1] && corr[lag] >= corr[lag + 1] {
            best = Some(lag);
            break;
        }
    }
    best.map(|l| l as f64)
}

/// A grey copy of a picture shrunk by whole steps to at most `most` across: (cells, w, h, step).
fn small_grey(w: usize, h: usize, px: &[u8], channel_ink: impl Fn(&[u8]) -> f32, most: usize) -> (Vec<f32>, usize, usize, usize) {
    let step = w.div_ceil(most).max(1);
    let (sw, sh) = (w / step, h / step);
    let mut out = vec![0f32; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let mut a = 0f32;
            for dy in 0..step {
                for dx in 0..step {
                    let i = ((y * step + dy) * w + x * step + dx) * 4;
                    a += channel_ink(&px[i..i + 4]);
                }
            }
            out[y * sw + x] = a / (step * step) as f32;
        }
    }
    (out, sw, sh, step)
}

/// How wide a pattern tip (halftone dots, a grid of marks) was drawn, from how far apart its marks sit in Procreate's picture of the stroke
/// against how far apart they sit in the tip, in pixels of a 1060 wide picture. None when the tip or the picture is not a pattern.
fn pattern_size(shape: &[u8], inverted: bool, thumb: &[u8]) -> Option<f64> {
    let (tw, th, tpx) = decode_tip_png(shape).ok()?;
    let (pw, ph, ppx) = decode_tip_png(thumb).ok()?;
    let (t, tsw, tsh, tstep) = small_grey(tw, th, &tpx, |c| (if inverted { 255.0 - c[0] as f32 } else { c[0] as f32 }) * c[3] as f32 / 65025.0, 384);
    let (p, psw, psh, pstep) = small_grey(pw, ph, &ppx, |c| c[3] as f32 / 255.0, 700);
    // In the tip: along the middle rows, around the middle columns (the marks are rings, so only near the middle do they run straight).
    let (cx, cy) = (tsw / 2, tsh / 2);
    let tip_lag = row_period(&t, tsw, cx.saturating_sub(tsw / 6), cx + tsw / 6, cy.saturating_sub(tsh / 10), cy + tsh / 10, 3, tsw / 6)? * tstep as f64;
    let pic_lag = row_period(&p, psw, 0, psw, psh / 4, psh * 3 / 4, 6, psw / 2)? * pstep as f64 * preview_scale(pw);
    let frac = tip_lag / tw as f64;
    (frac > 0.003).then(|| pic_lag / frac)
}

// ---------------------------------------------------------------- one brush

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi)
}
fn pct(v: f64) -> String {
    format!("{}%", js_round(v * 100.0) as i64)
}

/// The wet mix settings besides Dilution that a brush sets, named as the Handbook names them, with their amounts (`wetMixOthers` in `procreate.ts`).
fn wet_mix_others(s: &Settings<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |label: &str, v: f64| {
        if v.abs() > 0.01 {
            out.push(format!("{label} {}", pct(v)));
        }
    };
    add("Charge", s.num("dynamicsLoad", 0.0));
    add("Attack", s.num("dynamicsPressureMix", 0.0));
    // Older files keep the Pull under the smudge's name.
    add("Pull", if s.has("dynamicsWetAccumulation") { s.num("dynamicsWetAccumulation", 0.0) } else { s.num("dynamicsSmudgeAccumulation", 0.0) });
    add("Grade", s.num("dynamicsMixSoftening", 0.0));
    add("Wetness Jitter", s.num("dynamicsWetnessJitter", 0.0));
    out
}

/// Procreate's brush blend mode numbers, and what Frameling's brushes have for each (`BLEND_NAMES` in `procreate.ts`). Two published
/// readings of Procreate's files agree on the table; Procreate's pictures of a stroke are drawn on nothing, so a blend mode cannot be
/// seen in them. `None` where Frameling's brushes have no blend like it.
const BLEND_NAMES: &[(i64, &str, Option<&str>)] = &[
    (1, "Multiply", Some("multiply")),
    (2, "Screen", Some("screen")),
    (3, "Add", Some("linear-dodge")),
    (4, "Lighten", Some("lighten")),
    (5, "Exclusion", Some("exclusion")),
    (6, "Difference", Some("difference")),
    (7, "Subtract", Some("subtract")),
    (8, "Linear burn", None),
    (9, "Colour dodge", Some("color-dodge")),
    (10, "Colour burn", Some("color-burn")),
    (11, "Overlay", Some("overlay")),
    (12, "Hard light", Some("hard-light")),
    (13, "Colour", Some("color")),
    (14, "Luminosity", Some("luminosity")),
    (15, "Hue", Some("hue")),
    (16, "Saturation", Some("saturation")),
    (17, "Soft light", Some("soft-light")),
    (18, "Behind", None),
    (19, "Darken", Some("darken")),
    (20, "Hard mix", None),
    (21, "Vivid light", None),
    (22, "Linear light", None),
    (23, "Pin light", None),
    (24, "Lighter colour", None),
    (25, "Darker colour", None),
    (26, "Divide", Some("divide")),
    (34, "Darken", Some("darken")),
];

fn blend_name(n: i64) -> Option<(&'static str, Option<&'static str>)> {
    BLEND_NAMES.iter().find(|(k, _, _)| *k == n).map(|(_, t, m)| (*t, *m))
}

/// The blend mode number a file asks for: the newer keys hold the modes the old one has no room for.
pub fn blend_number(blend_mode: f64, extended: f64, extended2: f64) -> i64 {
    let ext = if extended2 != 0.0 { extended2 } else { extended };
    js_round(if ext != 0.0 { ext } else { blend_mode }) as i64
}

/// How many times Procreate stamps the tip at each step: the count slider runs 1 to 16 and the file keeps the count over 16.
pub fn stamp_count(raw: f64) -> i64 {
    (js_round(clamp(raw, 0.0, 1.0) * 16.0) as i64).clamp(1, 16)
}

/// One unit of `maxSize` is a tip 256 pixels across.
const PIXELS_PER_MAX_SIZE: f64 = 256.0;
/// From this spacing on a brush's stamps stand apart (half a tip or more between them).
const WIDE_SPACING: f64 = 0.5;
/// How much further apart a newer file's wide stamps sit than the number says (see `WIDE_FACTOR` in `src/brushes/import/procreate.ts`).
const WIDE_FACTOR: f64 = 1.35;
/// Between a tenth and half, a newer file's stamps (Square Target, 0.144) sit further apart still (see `CLOSE_WIDE_FACTOR` in `procreate.ts`).
const CLOSE_WIDE_SPACING: f64 = 0.1;
const CLOSE_WIDE_FACTOR: f64 = 1.5;

/// Procreate holds the sizes to a cap that goes with the spacing: 1 unit when close, 16 from 2% on.
pub fn size_cap(plot_spacing: f64) -> f64 {
    1.0 + 15.0 * clamp(plot_spacing / 0.02, 0.0, 1.0)
}

/// Where the size slider sits for Procreate's picture of a stroke (spec section 12).
pub fn preview_slider(max_size: f64, preview_size: f64, speed_size: f64, stamp: bool) -> f64 {
    if stamp {
        return clamp(preview_size, 0.0, 1.0);
    }
    let speed_boost = speed_size.abs() * 0.3;
    let small_boost = if max_size < 4.0 { (0.1 - max_size.min(0.08)) * 9.5 } else { 0.0 };
    clamp(speed_boost + small_boost + preview_size / 1f64.max(max_size * 0.5), 0.0, 1.0)
}

/// How many pixels across the whole tip picture is at slider position `s` (the pressure is full).
pub fn tip_diameter(min_size: f64, max_size: f64, plot_spacing: f64, s: f64) -> f64 {
    let cap = size_cap(plot_spacing);
    let lo = min_size.min(cap);
    let hi = max_size.min(cap);
    (lo + (hi - lo) * clamp(s, 0.0, 1.0)).max(0.0) * PIXELS_PER_MAX_SIZE
}

/// How much wider than the file's numbers a picture may read before it is taken for something other than haze.
const WIDE_READ: f64 = 1.15;

/// The size measured off Procreate's picture of the stroke, or the one the file's own numbers give. The picture cannot say
/// how wide the tip is when it is made of separate marks, or has no width to measure (a stamp, a stroke that fills the
/// picture); a brush with a taper is left on the picture, whose short start the numbers cannot see. Returns the size and
/// whether it came from the numbers.
pub fn pick_size(measured: Option<f64>, formula: Option<f64>, stamp: bool, plot_spacing: f64, tapered: bool, soft: bool) -> (Option<f64>, bool) {
    let Some(formula) = formula else { return (measured, false) };
    let numbers = match measured {
        None => true,
        // A picture that reads a little wider than the file's numbers say is a haze or a ragged edge counted as tip (Velvet int reads 5% wide).
        Some(m) if m > formula && m <= WIDE_READ * formula => true,
        // A soft round tip fades out gradually, so the picture's visible width is narrower than the tip itself: the file's numbers are the truer width.
        Some(m) => stamp || plot_spacing >= WIDE_SPACING || (!tapered && m < 0.75 * formula) || (soft && m < formula),
    };
    if numbers { (Some(formula), true) } else { (measured, false) }
}

const SOURCES: [(&str, &str, &str); 4] = [("Pressure", "pressure", "pressure"), ("Tilt", "tilt", "tilt"), ("Speed", "speed", "speed"), ("Roll", "twist", "pen twist")];
const TARGETS: [(&[&str], &str, &str); 5] = [
    (&["Size"], "size", "size"),
    (&["Opacity"], "opacity", "opacity"),
    (&["Hue"], "hue", "hue"),
    (&["Saturation"], "saturation", "saturation"),
    (&["Brightness", "Lightness"], "lightness", "brightness"),
];

/// Settings that Frameling has nothing for, said only when the brush really uses them (more than this).
struct Drop {
    keys: &'static [&'static str],
    flag: bool,
    over: f64,
    words: &'static str,
}
const DROPS: [Drop; 11] = [
    Drop { keys: &["shapeFlipXJitter", "shapeFlipYJitter"], flag: true, over: 0.0, words: "Its random flipping of the tip." },
    Drop { keys: &["shapeAzimuth", "shapeRoll"], flag: true, over: 0.0, words: "Its tip turning with the pen's direction or roll." },
    Drop { keys: &["plotSmoothing", "plotMovingAverageStabilization", "plotFFTSmoothingAmount", "dynamicsPressureSmoothing"], flag: false, over: 0.01, words: "Its stroke smoothing. Frameling's stabiliser is a setting of the tool, not of the brush." },
    Drop { keys: &["metallicAmount"], flag: false, over: 0.01, words: "Its metallic look." },
    Drop { keys: &["burntEdgesAmount"], flag: false, over: 0.01, words: "Its burnt edges." },
    Drop { keys: &["wetEdgesAmount"], flag: false, over: 0.01, words: "Its wet edges." },
    Drop { keys: &["dynamicsGlaze", "renderingModulatedTransfer", "renderingRecursiveMixing"], flag: true, over: 0.0, words: "Its glazing (how the paint builds up over itself)." },
    Drop { keys: &["dynamicsPressureBleed", "dynamicsTiltBleed", "dynamicsRollBleed", "dynamicsBlur", "dynamicsBlurJitter"], flag: false, over: 0.01, words: "Its bleed and blur." },
    Drop { keys: &["dynamicsPressureSecondaryColor", "dynamicsTiltSecondaryColor", "dynamicsRollSecondaryColor", "jitterSecondary", "jitterStrokeSecondary"], flag: false, over: 0.01, words: "Its secondary colour." },
    Drop { keys: &["dynamicsJitterStrokeHue", "dynamicsJitterStrokeSaturation", "dynamicsJitterStrokeLightness", "dynamicsJitterStrokeDarkness"], flag: false, over: 0.01, words: "Its colour change from one stroke to the next." },
    Drop { keys: &["dynamicsJitterDarkness"], flag: false, over: 0.01, words: "Its darkness jitter." },
];

/// A grey picture's cells held to bytes the way a clamped typed array holds them: halves go to the even number.
fn clamped_byte(v: f64) -> u8 {
    let v = v.clamp(0.0, 255.0);
    let f = v.floor();
    let d = v - f;
    (if d < 0.5 {
        f
    } else if d > 0.5 {
        f + 1.0
    } else if f % 2.0 == 0.0 {
        f
    } else {
        f + 1.0
    }) as u8
}

/// The sizes the setting offers for the most a brush file's paper picture is kept at across (`FILE_TEXTURE_SIDES`): 1024 is the usual,
/// 512 keeps a little less of the grain and a quarter of the memory.
pub const FILE_TEXTURE_SIDES: [usize; 2] = [512, 1024];
pub const MAX_FILE_TEXTURE_SIDE: usize = 1024;
static FILE_SIDE: AtomicUsize = AtomicUsize::new(MAX_FILE_TEXTURE_SIDE);

/// Sets the most a brush file's paper picture is kept at across; anything that is not one of the sizes on offer is the usual 1024.
pub fn set_file_texture_side(n: usize) {
    FILE_SIDE.store(if FILE_TEXTURE_SIDES.contains(&n) { n } else { MAX_FILE_TEXTURE_SIDE }, Ordering::Relaxed);
}

/// The most a brush file's paper picture is kept at across, as set.
pub fn file_texture_side() -> usize {
    FILE_SIDE.load(Ordering::Relaxed)
}

/// A texture picture from pixels (RGBA, `w` by `h`): each cell is the average lightness of the patch of picture under it, with see-through counting as white paper. None when flat.
pub fn picture_from_pixels(w: usize, h: usize, rgba: &[u8], most: usize) -> Option<Value> {
    if w < 1 || h < 1 || rgba.len() < w * h * 4 {
        return None;
    }
    let longer = w.max(h) as f64;
    let p = 2f64.powf(js_round(longer.max(1.0).log2()));
    let side = most.min(8f64.max(p) as usize);
    let mut out = vec![0u8; side * side];
    let (mut lo, mut hi) = (255i32, 0i32);
    for sy in 0..side {
        let y0 = sy * h / side;
        let y1 = (y0 + 1).max((sy + 1) * h / side);
        for sx in 0..side {
            let x0 = sx * w / side;
            let x1 = (x0 + 1).max((sx + 1) * w / side);
            let (mut sum, mut n) = (0f64, 0f64);
            let mut y = y0;
            while y < y1 && y < h {
                let mut x = x0;
                while x < x1 && x < w {
                    let i = (y * w + x) * 4;
                    let a = rgba[i + 3] as f64 / 255.0;
                    sum += (0.2126 * rgba[i] as f64 + 0.7152 * rgba[i + 1] as f64 + 0.0722 * rgba[i + 2] as f64) * a + 255.0 * (1.0 - a);
                    n += 1.0;
                    x += 1;
                }
                y += 1;
            }
            let v = if n > 0.0 { js_round(sum / n) } else { 0.0 } as i32;
            out[sy * side + sx] = v as u8;
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    if hi - lo < 8 {
        return None;
    }
    Some(json!({ "side": side, "data": packed_data(&out) }))
}

/// The width of a PNG, read from its header (no decoding), or None when the bytes are not a PNG.
pub fn png_width(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 24 || bytes[..4] != [0x89, 0x50, 0x4e, 0x47] {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    (1..65536).contains(&w).then_some(w as usize)
}

/// How big a Procreate grain picture is on the page (`procreatePaper.ts`).
pub fn paper_scale(texture_scale: f64, picture_width: Option<usize>, grain_pixels: usize, tile_side: usize) -> f64 {
    let s = if texture_scale.is_finite() && texture_scale > 0.0 { texture_scale } else { 1.0 };
    let k = picture_width.unwrap_or(1060) as f64 / 1500.0;
    let v = s * k * (grain_pixels as f64 / 1f64.max(tile_side as f64));
    js_round(v.clamp(0.25, 8.0) * 1000.0) / 1000.0
}

fn cut_words(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// One brush from its settings and pictures, or a `BrushProblem` saying why not.
pub fn brush_from_archive(archive: &[u8], pics: &Pictures, fallback_name: &str, budget: &mut Budget) -> R<ImportedBrush> {
    let dict = settings_dict(archive)?;
    let s = Settings { d: &dict };
    let name = {
        let n = s.str("name").unwrap_or(fallback_name).split_whitespace().collect::<Vec<_>>().join(" ");
        let n = cut_words(&n, 80);
        if n.is_empty() { fallback_name.to_string() } else { n }
    };
    let mut dropped: Vec<String> = Vec::new();
    let mut changed: Vec<String> = Vec::new();
    let mut raw: Map<String, Value> = Map::new();
    raw.insert("aliased".into(), json!(false));

    // ---- the tip
    let inverted = s.bool("shapeInverted");
    let mut share = 1f64;
    let mut tip_grow = 1f64;
    // A tip of bristle streaks keeps them lying along the line: no random turn of the tip.
    let mut tip_streaks = false;
    // How much further out a hazy tip reaches than its strong part does (1 when it adds nothing).
    let mut hazy: Option<Tip> = None;
    let mut halo = 1f64;
    let mut tip_side = 1f64;
    let mut picture_stamp: Option<PixelStamp> = None;
    // A soft round tip with no paper (Procreate's Soft and Ultra-Soft presets): it builds up by its own falloff, a dab at a time.
    let mut soft_round = false;
    if let Some(shape) = &pics.shape {
        match shape_tip(shape, inverted, budget)? {
            Shaped::Solid => {
                raw.insert("tip".into(), json!("square"));
                raw.insert("hardness".into(), json!(1));
            }
            Shaped::Tip { w, h, tip, hazy: hz, halo: ha } => {
                raw.insert("tip".into(), json!("picture"));
                // Procreate paints a tip without smoothing it down, so a tip that is a few specks keeps crisp black dots where
                // Frameling's smoothing made a soft grey haze. A solid or soft shape looks the same either way, so only a speckled tip is switched.
                if speckled(&tip.stamp) {
                    raw.insert("sharp".into(), json!(true));
                }
                hazy = hz;
                halo = ha;
                tip_side = w.max(h) as f64;
                share = clamp(tip.size / w.max(h) as f64, 0.02, 1.0);
                if tip.shrunk {
                    changed.push(format!("Its tip picture was shrunk from {w} by {h} to {} by {} pixels, the most a picture tip holds, so fine detail is lost.", tip.stamp.w, tip.stamp.h));
                }
                picture_stamp = Some(tip.stamp);
            }
        }
    } else if is_blank_built_in(s.str("bundledShapePath").unwrap_or("")) {
        // "Brush-Preset-Blank.png" is Procreate's solid white tip: the dab is the whole square.
        raw.insert("tip".into(), json!("square"));
        raw.insert("hardness".into(), json!(1));
        changed.push("Its tip is Procreate's blank built in shape, a solid white square, so it came as a plain square tip.".to_string());
    } else if stand_in_tip(base(s.str("bundledShapePath").unwrap_or("")), on_soft_paper(&s)).is_some() {
        // A shape Procreate keeps to itself, drawn here from a recipe: it goes through the same reading as a tip picture from a file.
        let named = cut_words(base(s.str("bundledShapePath").unwrap_or("")), 40);
        let Some(made): Option<StandInTip> = stand_in_tip(&named, on_soft_paper(&s)) else { return problem("Frameling could not read that Procreate file. It may be damaged.") };
        let mut read = |x: usize, y: usize, out: &mut [f64; 4]| *out = [0.0, 0.0, 0.0, (made.paint)(x, y)];
        let tip = tip_from(made.w, made.h, &mut read, false, MAX_SOFT_STAMP)?;
        raw.insert("tip".into(), json!("picture"));
        if made.sharp {
            raw.insert("sharp".into(), json!(true));
        }
        tip_grow = made.grow;
        tip_streaks = made.streaks;
        share = clamp(tip.size / made.w.max(made.h) as f64, 0.02, 1.0);
        changed.push(format!("Its tip is one of Procreate's own built in shapes (\"{named}\"), which is not in the file, so {} of Frameling's own stood in for it.", made.what));
        picture_stamp = Some(tip.stamp);
    } else {
        raw.insert("tip".into(), json!("round"));
        // A brush with a paper is a pencil or a chalk, and Procreate's tips for those fade at the edge, which is where the paper shows through.
        let grain_path = s.str("bundledGrainPath").unwrap_or("");
        let has_paper = pics.grain.is_some() || (!grain_path.is_empty() && !blank_grain().is_match(grain_path) && stand_ins().iter().any(|g| g.words.is_match(grain_path)));
        // A soft paper's brush is softer still: Background's edge is a blur in Procreate's picture, the pencils' a ragged line.
        let soft_paper = pics.grain.is_none() && stand_ins().iter().find(|g| g.words.is_match(grain_path)).is_some_and(|g| g.fibre);
        let from_paper = if soft_paper { 0.3 } else if has_paper { 0.65 } else { 1.0 };
        // Procreate's own round presets (Soft, Ultra-Soft) are not in the file; a brush with a paper keeps the paper's edge.
        let hardness = if has_paper { from_paper } else { preset_hardness(base(s.str("bundledShapePath").unwrap_or(""))).unwrap_or(from_paper) };
        raw.insert("hardness".into(), json!(hardness));
        soft_round = !has_paper && hardness <= SOFT_ROUND_MAX;
        let named = cut_words(base(s.str("bundledShapePath").unwrap_or("")), 40);
        changed.push(format!("Its tip is one of Procreate's own built in shapes{}, which is not in the file, so it came as a plain round tip.", if named.is_empty() { String::new() } else { format!(" (\"{named}\")") }));
    }
    if let Some(st) = &picture_stamp {
        raw.insert("picture".into(), stamp_json(st));
    }

    // ---- size, spacing, scatter, angle
    let roundness = clamp(s.num("shapeRoundness", 1.0), 0.05, 1.0);
    raw.insert("roundness".into(), json!(roundness));
    // How much of the brush's own size one dab actually lays across the line: a picture tip's longer side runs along the line, so only its shorter side shows across.
    let across = clamp(picture_stamp.as_ref().map_or(1.0, |st| st.h as f64 / st.w.max(st.h) as f64) * roundness, 0.05, 1.0);
    let paint_size = s.num("paintSize", 0.2);
    // How far a dab lands off the line is Procreate's jitter (Stroke path), a share of the brush width.
    let jitter = s.num("plotJitter", 0.0);
    let mut scatter = throw_of(jitter) / share;
    // Files from before Procreate 5 (they have no `shapeCount`) had one scatter that threw the tip as well as turning it.
    if !s.has("shapeCount") {
        scatter += (s.num("shapeScatter", 0.0) * s.num("plotSpacing", 0.0)) / share;
    }
    let mut measured: Option<f64> = None;
    let mut filled = false;
    if let Some(thumb) = &pics.thumb {
        // Only a new file's jitter makes a cloud; an old file's scatter goes with wide spacing, where each dab stands alone.
        let thrown = throw_of(jitter) / share > 0.1 || dual_laid_possible(pics);
        let mut ran = 0usize;
        let mut picture_w = 0usize;
        let slanted = across < 0.5 && s.num("shapeRotation", 0.0) >= 0.5;
        // A BrushProblem here only costs the measuring.
        if let Ok(wide) = stroke_width(thumb, budget, thrown, slanted, &mut ran, &mut picture_w, &mut filled) {
            // Everything below is worked out in pixels of a 1060 wide picture.
            let to_preview = preview_scale(picture_w);
            let ran = (ran as f64 * to_preview).round() as usize;
            let mut wide = wide.map(|v| v * to_preview);
            // The picture is drawn with the taper on, so its widest point may be short of the brush's real width.
            let tv = if s.has("pencilTaperStartLength") || s.has("pencilTaperEndLength") { "pencilTaper" } else { "taper" };
            let t_end_len = clamp(s.num(&format!("{tv}EndLength"), 0.0), 0.0, 1.0) * TAPER_PIXELS;
            let t_start_len = clamp(s.num(&format!("{tv}StartLength"), 0.0), 0.0, 1.0) * TAPER_PIXELS;
            let t_amount = clamp(s.num(&format!("{tv}Size"), 0.0), 0.0, 1.0);
            if let Some(wd) = wide.as_mut()
                && t_amount > 0.01
            {
                // A classic (version 0) taper's end is drawn when the pen lifts, so Procreate's picture of the stroke never shows it.
                let whole = ran >= 500 && s.num("taperVersion", 0.0) >= 1.0;
                let mut most = 0f64;
                let mut x = 0usize;
                while x <= ran {
                    let a = if t_start_len > 0.0 { 1.0 - t_amount * (1.0 - 1f64.min(x as f64 / t_start_len)) } else { 1.0 };
                    let b = if whole && t_end_len > 0.0 { 1.0 - t_amount * (1.0 - 1f64.min((ran as f64 - x as f64) / t_end_len)) } else { 1.0 };
                    most = most.max(a * b);
                    x += 4;
                }
                *wd /= 0.2f64.max(most);
            }
            // The picture shows the tip and the throw together; most dabs land well inside the furthest throw.
            if let Some(wd) = wide {
                measured = Some(js_round(clamp(wd / (across + if thrown { (1.5 * throw_of(jitter)) / share } else { 0.0 }), MIN_SIZE, MAX_SIZE)));
            }
        }
    }
    // A pattern tip (halftone dots) drawn far bigger than a brush can be shows only its middle in Procreate's picture of the stroke. How big it
    // was is how far apart its marks sit in the picture against in the tip; the brush is then the middle of the tip at the biggest size.
    let mut crop_f = 1.0f64;
    // A stamp brush's size is in its file (the spec's preview rule), which is exact where the measure off the picture is within a seventh: Halftone Halo's
    // dots sat 14% too close with the measure.
    let stamp_numbers = (s.has("maxSize") && s.has("plotSpacingVersion")).then(|| {
        let slider = preview_slider(s.num("maxSize", 1.0), s.num("previewSize", 0.3), s.num("dynamicsSpeedSize", 0.0), true);
        tip_diameter(s.num("minSize", 0.0), s.num("maxSize", 1.0), s.num("plotSpacing", 0.1), slider)
    });
    if filled
        && picture_stamp.is_some()
        && let (Some(sh), Some(th)) = (&pics.shape, &pics.thumb)
        && let Some(measured_est) = pattern_size(sh, inverted, th)
        && let est = stamp_numbers.filter(|_| s.bool("stamp")).unwrap_or(measured_est)
        && est > MAX_SIZE * 1.2
    {
        crop_f = clamp(PATTERN_MAX / est, 0.03, 1.0);
        if let Shaped::Tip { w, h, tip, .. } = shape_tip_cropped(sh, inverted, budget, crop_f)? {
            share = clamp(tip.size / w.max(h) as f64, 0.02, 1.0);
            raw.insert("picture".into(), stamp_json(&tip.stamp));
            hazy = None;
            measured = Some(est.min(PATTERN_MAX).round());
            changed.push(format!("Its tip is a pattern drawn about {} pixels across in Procreate's picture of the stroke, as big as the page, so it came at {} pixels{}.", est.round() as i64, measured.unwrap_or(0.0) as i64, if crop_f < 1.0 { format!(" with only the middle {} of the tip (the rest would be off the page)", pct(crop_f)) } else { String::new() }));
        }
    }
    let wanted = js_round(paint_size * PIXELS_PER_SIZE * share);
    // A wide brush with a haze round its tip takes the haze. The tip is bigger with it, and one that turns at random sweeps a cloud as wide as its reach.
    if let (Some(hz), Some(m)) = (&hazy, measured)
        && m >= HALO_MIN_SIZE
    {
        raw.insert("picture".into(), stamp_json(&hz.stamp));
        share = clamp(hz.size / tip_side, 0.02, 1.0);
        if s.bool("shapeRandomise") || s.num("shapeScatter", 0.0) >= 0.5 {
            measured = Some(MIN_SIZE.max(js_round(m / halo)));
        }
        changed.push("Its tip keeps the faint speckle round its edge, which is what makes the soft cloud round the line in Procreate.".into());
    }
    // The size the file's own numbers give at the slider Procreate draws its picture with, against the one measured off that picture.
    // A pattern cropped to the page (crop_f under 1) already has its size from the picture.
    let mut from_numbers = false;
    if crop_f >= 1.0 {
        let tapered = ["taper", "pencilTaper"].iter().any(|v| s.num(&format!("{v}StartLength"), 0.0) > 0.02 || s.num(&format!("{v}EndLength"), 0.0) > 0.02);
        let slider = preview_slider(s.num("maxSize", 1.0), s.num("previewSize", 0.3), s.num("dynamicsSpeedSize", 0.0), s.bool("stamp"));
        let diameter = tip_diameter(s.num("minSize", 0.0), s.num("maxSize", 1.0), s.num("plotSpacing", 0.1), slider);
        let formula = (s.has("maxSize") && s.has("plotSpacingVersion")).then(|| js_round(clamp(diameter * share, MIN_SIZE, MAX_SIZE)));
        let (size, numbers) = pick_size(measured, formula, s.bool("stamp"), s.num("plotSpacing", 0.1), tapered, soft_round);
        measured = size;
        from_numbers = numbers;
        if numbers {
            filled = false;
        }
    }
    let mut size = measured.unwrap_or(MIN_SIZE.max(wanted));
    // A drawn tip whose fringe is sparse shows less of its width than its outline says: it asks to be drawn a little bigger.
    if tip_grow != 1.0 {
        size = clamp(js_round(size * tip_grow), MIN_SIZE, MAX_SIZE);
    }
    raw.insert("size".into(), json!(size));
    if from_numbers {
        changed.push(format!(
            "It came {} pixel{} across, worked out from the size settings in the file: they give how wide Procreate drew the tip in its own picture of the stroke, and that picture could not be measured here (separate marks, or a stroke that fills the picture). Set the size you want after it lands.",
            size as i64,
            if size as i64 == 1 { "" } else { "s" }
        ));
    } else if let (Some(m), true) = (measured, filled) {
        changed.push(format!(
            "Its stroke fills Procreate's own picture from top to bottom, so the brush is at least as big as the picture, which is {} pixels across here: that is the size it came at. It is probably bigger still. Set the size you want after it lands.",
            m as i64
        ));
    } else if let Some(m) = measured {
        changed.push(format!(
            "It came {} pixels across, measured off Procreate's own picture of the stroke in the file. Procreate's size is a share of its own slider and never says how many pixels it is, so the picture is the closest thing to an answer the file has. Set the size you want after it lands.",
            m as i64
        ));
    } else if wanted < MIN_SIZE {
        changed.push(format!("It asked for a brush {} pixel{} across, too small to draw with, so it came at {}. Procreate's sizes are a share of its own slider and do not say how many pixels they are, so set the size you want after it lands.", wanted as i64, if wanted == 1.0 { "" } else { "s" }, MIN_SIZE as i64));
    }
    // Procreate counts spacing and scatter in the whole tip picture; ours count in the part you can see, which is `share` of it.
    // Procreate can stamp the tip several times at each step (count, 1 to 16), each turned its own way.
    let count = stamp_count(s.num("shapeCount", 0.0));
    let newer = s.num("plotSpacingVersion", 0.0) >= 1.0;
    let mut spacing = s.num("plotSpacing", 0.1) / count as f64 / crop_f;
    // A newer file's steps are about 1.35 times (a little under the square root of two) further apart than the number says, which Procreate's pictures show for stamps
    // that stand apart once the tip is the size the file's numbers give (see docs/brush-import.md). Only taken there.
    let plot_spacing = s.num("plotSpacing", 0.1);
    let wider = newer && from_numbers && plot_spacing >= CLOSE_WIDE_SPACING;
    if wider {
        spacing *= if plot_spacing >= WIDE_SPACING { WIDE_FACTOR } else { CLOSE_WIDE_FACTOR };
    }
    if count > 1 {
        changed.push(format!("It stamps its tip {count} times at each step. Frameling lays one dab a step, so its steps came {count} times closer instead."));
    }
    let raw_spacing = spacing / share;
    raw.insert("spacing".into(), json!(raw_spacing));
    if raw_spacing > 4.0 {
        changed.push(format!("Its spacing of {} was wider than Frameling goes, so it came at the widest, 400%.", pct(spacing)));
    }
    if wider {
        changed.push("This file keeps its spacing the way newer Procreate does, where the steps are about a third (1.35 times) further apart than the number says, so its stamps came that much further apart. That matched Procreate's own pictures of stamps that stand apart.".into());
    } else if newer && raw_spacing > 0.06 {
        changed.push("This file keeps its spacing the way newer Procreate does. Procreate's own pictures put wide gaps between stamps about 1.4 to 1.75 times further apart than this reads them, but close brushes such as the 3D stitches fill in more solid, so the plain number was kept and the dabs may sit closer than in Procreate.".into());
    }
    let raw_scatter = clamp(scatter, 0.0, 2.0);
    raw.insert("scatter".into(), json!(raw_scatter));
    if scatter > 0.01 {
        changed.push("Its jitter came as scatter, which spreads dabs in every direction, not only across the line. How far it throws them was matched by eye against Procreate's own picture of the stroke.".into());
    }
    if scatter > 2.0 {
        changed.push("Its scatter was more than Frameling goes, so it came at the most, 200%.".into());
    }
    let rot = s.num("shapeRotation", 0.0);
    if rot >= 0.5 {
        raw.insert("follow".into(), json!(true));
    }
    if rot > 0.01 && rot < 0.99 {
        changed.push(format!("Its tip follows the line {} of the way; Frameling's tip either follows it or does not, so it came as {}.", pct(rot), if rot >= 0.5 { "following" } else { "not following" }));
    }
    // Procreate's scatter turns the tip at random for each dab, up to the whole way round at 1.
    let turn = if tip_streaks { 0.0 } else if s.bool("shapeRandomise") { 1.0 } else { clamp(s.num("shapeScatter", 0.0), 0.0, 1.0) };
    if turn > 0.01 {
        raw.insert("angleJitter".into(), json!(turn));
    }
    // ---- taper: the line thinning to a point at each end. Procreate keeps one for a pen and one for a finger.
    let pen = if s.has("pencilTaperStartLength") || s.has("pencilTaperEndLength") { "pencilTaper" } else { "taper" };
    let t_end = clamp(s.num(&format!("{pen}EndLength"), 0.0), 0.0, 1.0);
    // Classic taper (version 0): the start is its own length, and a start of 0 means no start taper at all, so the line begins blunt as Procreate's does.
    // (Frameling used to lend the end length to the start: that gave long thin tails Procreate's pictures do not have, and a bigger size to make up for them.)
    // An older (version 0) file whose pen leaves the start taper at 0 still has the finger's start in Procreate's picture (Inking Pen: the line begins faint and thin).
    let pen_start = s.num(&format!("{pen}StartLength"), 0.0);
    let t_start = clamp(if pen_start != 0.0 || s.num("taperVersion", 0.0) >= 1.0 { pen_start } else { s.num("taperStartLength", 0.0) }, 0.0, 1.0);
    let t_size = clamp(s.num(&format!("{pen}Size"), 0.0), 0.0, 1.0);
    let t_opacity = clamp(s.num(&format!("{pen}Opacity"), 0.0), 0.0, 1.0);
    // The fade a taper asks for: as strong as the thinning, and only when there is a tip left to fade.
    // The fade can only go as far down as the brush's opacity range allows: Coloring brush keeps 79% at the least, and its picture fades by about a fifth of what the file's taper asks.
    let opacity_range = clamp(s.num("maxOpacity", 1.0) - s.num("minOpacity", 0.0), 0.0, 1.0);
    let t_shape = clamp(s.num(&format!("{pen}Shape"), 0.0), -1.0, 1.0);
    // How the taper climbs from its tip: the share of the way along, raised to this power (a positive shape is a sharp tip that fills out quickly).
    let t_power = if t_shape >= 0.0 { 1.0 - 0.984375 * t_shape } else { 1.0 / (1.0 + 0.6666666 * t_shape) };
    // How much of the pen's pressure the taper lets down as well (the line is thinner along the taper than its size alone makes it).
    // Only for an older (version 0) file: the newer files that carry a full 1 (Smudge brush, Dry Ink 1) came out pinched at the ends.
    let t_pressure = if s.num("taperVersion", 0.0) < 1.0 { clamp(s.num("taperPressure", 0.0), 0.0, 1.0) } else { 0.0 };
    let t_fade = if t_size < TAPER_FADE_MAX { libm::pow(t_opacity, TAPER_FADE_POWER) * opacity_range } else { 0.0 };
    if (t_start > 0.01 || t_end > 0.01) && (t_size > 0.01 || t_fade > 0.01 || t_pressure > 0.02) {
        let fade_only = t_size <= 0.01 && t_fade > 0.01 && s.num("taperVersion", 0.0) < 1.0;
        let mut taper = json!({
            "start": if t_start > 0.01 { (t_start * TAPER_PIXELS).max(if fade_only { FADE_TAPER_MIN_START } else { 0.0 }) / size } else { 0.0 },
            "end": if t_end > 0.01 { (t_end * TAPER_PIXELS).max(if fade_only { FADE_TAPER_MIN_END } else { 0.0 }) / size } else { 0.0 },
            "size": t_size,
            "opacity": t_fade,
        });
        if (t_power - 1.0).abs() > 0.01 {
            taper["shape"] = json!(t_power);
        }
        if t_fade > 0.01 {
            taper["fade"] = json!(TAPER_FADE_POWER);
        }
        if t_pressure > 0.02 {
            taper["pressure"] = json!(t_pressure);
        }
        // A newer file's two tapers are both in its picture of the stroke, multiplied (see `Taper.stack` in src/dab/maths.ts).
        if t_start > 0.01 && t_end > 0.01 && s.num("taperVersion", 0.0) >= 1.0 {
            taper["stack"] = json!(true);
        }
        raw.insert("taper".into(), taper);
        changed.push("Its taper came across: the line thins to a point at each end. The end is drawn when you lift the pen. How long a taper is was measured off Procreate's own pictures, at the size the brush came in at.".into());
        if t_fade > 0.01 {
            changed.push(format!("Its taper also fades the line toward its tip ({}), as Procreate's pictures of brushes like it do. How strongly was measured on only a few brushes.", pct(t_fade)));
        }
    }
    if t_opacity > 0.05 && t_fade < 0.01 && (t_start > 0.01 || t_end > 0.01) {
        dropped.push("Its taper's fade. Procreate's own picture of the stroke shows none, so the line only thins (or, when it does not thin, keeps its strength to the end).".into());
    }
    let fixed = s.num("shapeAngle", 0.0);
    if fixed.abs() > 0.001 {
        // Procreate keeps the angle in radians (its values land on the quarter turns) and turns the tip anticlockwise on the screen;
        // Frameling's angles run clockwise. None of Procreate's own pictures shows which way, so that is not checked.
        raw.insert("angle".into(), json!((-fixed * 180.0 / std::f64::consts::PI).rem_euclid(360.0)));
        changed.push(format!(
            "Its fixed tip angle came across ({} degrees, turning the tip anticlockwise). Procreate keeps it in radians, which its values show. Which way it turns has not been checked against Procreate, so a lopsided tip at an odd angle could lean the wrong way.",
            js_round((fixed * 180.0 / std::f64::consts::PI).rem_euclid(360.0)) as i64
        ));
    }

    // ---- opacity and what the pen does
    // `paintOpacity` is where the opacity slider was left, like `paintSize` for size.
    raw.insert("opacity".into(), json!(1));
    let slider = s.num("paintOpacity", 1.0);
    if slider < 0.97 {
        changed.push(format!("It was saved with the opacity slider at {}. It came at full strength, as in Procreate's own picture of the stroke: turn the opacity down if you want it as it was left.", pct(slider)));
    }
    soft_round = soft_round && size >= SOFT_ROUND_MIN_SIZE;
    // Under a gritty paper a lighter touch reaches fewer of the peaks, so the line breaks into specks instead of going evenly faint: there Procreate's opacity controls come as flow.
    let grain_path = s.str("bundledGrainPath").unwrap_or("");
    let stand_in = if pics.grain.is_some() { None } else { stand_in_for(&s, base(grain_path)) };
    // A brush that builds up dab by dab (not glazed) under a plain paper of Frameling's own: there a lighter touch lays less paint in each
    // dab, so its ends come apart along the tip's own bristles, as Procreate's pictures of the Triangle and Circle Paint Brushes do,
    // instead of going one even grey. A soft tip with no paper stays as opacity (Round Sketch Brush is grey at its ends).
    let per_dab = pics.grain.is_none() && stand_in.is_some_and(|g| g.make.is_none()) && !s.bool("renderingModulatedTransfer") && s.num("dynamicsGlazedFlow", 1.0) >= 0.99;
    let fade: &'static str = if (stand_in.is_some_and(|g| g.grit) && !blank_grain().is_match(grain_path)) || per_dab { "flow" } else { "opacity" };
    let dual_speckles = dual_laid_possible(pics);
    let mut routes: Vec<Route> = Vec::new();
    let mut used: Vec<String> = Vec::new();
    for (sw, sfrom, swhat) in SOURCES {
        for (words, to, twhat) in TARGETS {
            let Some(key) = words.iter().map(|w| format!("dynamics{sw}{w}")).find(|k| s.has(k)) else { continue };
            let v = s.num(&key, 0.0);
            // The opacity can only move between `minOpacity` and `maxOpacity`: Detailing brush has both at 1, so its speed on opacity has no
            // room and does nothing (Procreate's picture of it is solid black). A range with some room is left alone (Background's looks right at full).
            // A tip stamped many times at each step (Lineart: 16) builds a light touch up to solid in a few steps, so Procreate's picture shows no
            // pressure fade at the ends of the line: the pressure on opacity does nothing there.
            let built_up = to == "opacity" && sfrom == "pressure" && count >= MANY_STAMPS;
            // Speed on opacity (the Dry Brush family, 0.44) greys the middle of the line here, where Procreate's picture of every one of them is solid to
            // the middle: the speed its preview is drawn at is slow for the setting. Under a gritty paper (flow) it stays: the 6B Pencil's holds.
            let slow_preview = to == "opacity" && sfrom == "speed" && fade == "opacity";
            let amount = if (to == "opacity" && opacity_range < 0.05) || built_up || slow_preview { 0.0 } else { v.abs() };
            if amount < 0.02 {
                continue;
            }
            // Under a speckled second brush the speckles are what lets the line through, and a pen that presses lightly lays fewer of them, not
            // paler ones: Procreate's picture of Dappled Metal is black speckles to its ends, where this had them fade to grey.
            if to == "opacity" && dual_speckles {
                dropped.push(format!("Its {swhat} control of opacity: under a speckled second brush Procreate's picture shows the speckles black, not paler."));
                continue;
            }
            // Procreate's speed runs the other way from its pressure: a positive number thins or fades the line as the hand goes faster.
            let mut curve = clean_curve(s.curve(&format!("{key}Curve")).map(|p| json!(p)).as_ref()).map(|c| c.points);
            if curve.is_none() && sfrom == "pressure" && to == "size" {
                curve = Some(power_curve(PRESSURE_SIZE_POWER));
            }
            let route = Route { from: sfrom, to: if to == "opacity" { fade } else { to }, amount: amount.min(1.0), invert: if sfrom == "speed" { v > 0.0 } else { v < 0.0 }, curve, power: if to == "opacity" { if fade == "flow" { OPACITY_POWER } else { CEILING_POWER } } else { 1.0 } };
            if routes.len() >= MAX_ROUTES {
                dropped.push(format!("Its {swhat} control of {twhat}: Frameling holds at most {MAX_ROUTES} pen controls."));
                continue;
            }
            routes.push(route);
            used.push(format!("{swhat} on {twhat}"));
        }
    }
    // Procreate's "transfer" is how much paint a dab lays, and the pen's pressure sets it (the airbrush's picture is paler where the pen was lighter).
    let transfer = s.num("dynamicsPressureOpacityTransfer", 0.0);
    // A soft round tip, or a picture tip (a fluff) whose only pen control is transfer, lays each dab thin, so the stroke builds up to a bell
    // across the line (Procreate's airbrush peaks at about 0.85 and has no flat top) instead of saturating: the share of paint a dab leaves
    // is what makes a whole run of them lay `SOFT_BUILD` of it.
    let only_transfer = routes.is_empty() && s.num("dynamicsJitterSize", 0.0).abs() < 0.02 && s.num("dynamicsJitterOpacity", 0.0).abs() < 0.02;
    let builds = soft_round || (picture_stamp.is_some() && transfer >= 0.5 && only_transfer && size >= SOFT_ROUND_MIN_SIZE);
    raw.insert("flow".into(), json!(if builds { clamp(1.0 - libm::pow(1.0 - SOFT_BUILD, raw_spacing), 0.05, 1.0) } else { 1.0 }));
    if builds && transfer >= 0.02 && routes.len() < MAX_ROUTES {
        routes.push(Route { from: "pressure", to: "flow", amount: transfer.min(1.0), invert: false, curve: None, power: 1.0 });
        used.push("pressure on flow".into());
    } else if !builds && transfer.abs() >= 0.02 {
        // The file keeps a second pressure-to-opacity setting beside the first, and published readers disagree on which is opacity and
        // which is flow. Procreate's own pictures settle it (`docs/brush-import.md`): the first stays opacity, and the second is flow, as
        // ProCraft and ToonCraft read it: as opacity it greys solid strokes that Procreate draws solid.
        if routes.len() >= MAX_ROUTES {
            dropped.push(format!("Its second pressure control (flow): Frameling holds at most {MAX_ROUTES} pen controls."));
        } else {
            // A tip stamped hundreds of times along its own width builds any flow up to solid, so Procreate's pictures of Streaky Marker, Pattern
            // Stippler and Gouache Dry Brush Flat (all between 0.12% and 1% spacing) show the pressure as strength along the line: a ceiling there.
            let spacing = s.num("plotSpacing", 0.0);
            let dense = transfer > 0.0 && spacing > DENSE_SPACING_MIN && spacing < DENSE_SPACING_MAX;
            routes.push(Route { from: "pressure", to: if dense { "opacity" } else { "flow" }, amount: transfer.abs().min(1.0), invert: transfer < 0.0, curve: None, power: if dense { OPACITY_POWER } else { 1.0 } });
            used.push("pressure on flow".into());
        }
    }
    if !used.is_empty() {
        changed.push(format!(
            "Its pen controls ({}{}) are read by their names only: they have not been checked against Procreate, so they may feel different.",
            used.iter().take(6).cloned().collect::<Vec<_>>().join(", "),
            if used.len() > 6 { ", and more" } else { "" }
        ));
    }
    let j_size = s.num("dynamicsJitterSize", 0.0).abs();
    if j_size >= 0.02 {
        raw.insert("sizeJitter".into(), json!(j_size.min(1.0)));
    }
    let j_opacity = if opacity_range < 0.05 { 0.0 } else { s.num("dynamicsJitterOpacity", 0.0).abs() };
    // A random strength for each dab comes as flow, not as a ceiling: the dabs overlap closely, so they build up to an even line, as Procreate's
    // picture of Ink Bleed 1 and Rough Sketch is, instead of a string of round beads each at its own strength.
    if j_opacity >= 0.02 && routes.len() < MAX_ROUTES {
        routes.push(Route { from: "random", to: "flow", amount: j_opacity.min(1.0), invert: false, curve: None, power: 1.0 });
    }
    for (word, to) in [("Hue", "hue"), ("Saturation", "saturation"), ("Lightness", "lightness"), ("Brightness", "lightness")] {
        let j = s.num(&format!("dynamicsJitter{word}"), 0.0).abs();
        if j >= 0.02 && routes.len() < MAX_ROUTES && !routes.iter().any(|r| r.from == "random" && r.to == to) {
            routes.push(Route { from: "random", to, amount: j.min(1.0), invert: false, curve: None, power: 1.0 });
        }
    }
    if s.num("dynamicsPressureShapeRoundness", 0.0).abs() > 0.01 && s.num("dynamicsPressureShapeRoundnessMinimum", 1.0) < 0.99 {
        dropped.push("Its tip getting rounder or flatter with pen pressure.".into());
    }
    if s.num("dynamicsTiltShapeRoundness", 0.0).abs() > 0.01 && s.num("dynamicsTiltShapeRoundnessMinimum", 1.0) < 0.99 {
        dropped.push("Its tip getting rounder or flatter with pen tilt.".into());
    }

    // ---- grain (the paper)
    let grain_name = cut_words(base(grain_path), 40);
    let grain_depth = clamp(s.num("grainDepth", 0.8), 0.0, 1.0);
    if let Some(grain) = &pics.grain
        && grain_depth < SHALLOW_GRAIN
    {
        let _ = grain;
        changed.push(format!("Its grain picture is only {} deep, so faint that Procreate's own picture of the stroke shows none of it, and here it greyed the line. It came without the paper.", pct(grain_depth)));
    } else if let Some(grain) = &pics.grain {
        let made = (|| -> R<()> {
            let (gw, gh, mut px) = decode_tip_png(grain)?;
            budget.spend(gw * gh)?;
            // Procreate flips the grain first, then lifts it by brightness and contrast: both are baked into the picture, in that order.
            let bright = clamp(s.num("textureBrightness", 0.0), -1.0, 1.0);
            let contrast = clamp(s.num("textureContrast", 0.0), -1.0, 1.0);
            let flip = s.bool("textureInverted");
            let lift = bright.abs() > 0.01 || contrast.abs() > 0.01;
            if flip || lift {
                let k = 1.0 + contrast;
                let mut i = 0;
                while i < px.len() {
                    for c in 0..3 {
                        let v = if flip { 255.0 - px[i + c] as f64 } else { px[i + c] as f64 };
                        px[i + c] = if lift { clamped_byte(clamp((v - 127.5) * k + 127.5 + bright * 255.0, 0.0, 255.0)) } else { clamped_byte(v) };
                    }
                    i += 4;
                }
            }
            // Under a speckled second brush, a faint paper (its lights and darks under 40% apart) is a ripple, not a cut: Procreate's picture of
            // Dappled Metal shows none of its metal in the line, and as it stood it greyed the whole stroke. Alone, a faint paper keeps cutting:
            // Inky Water's marbling is what makes its line pale.
            if dual_laid_possible(pics) {
                let mut lum: Vec<u8> = px.chunks_exact(4).map(|c| ((c[0] as u32 * 77 + c[1] as u32 * 151 + c[2] as u32 * 28) >> 8) as u8).collect();
                lum.sort_unstable();
                if !lum.is_empty() && (lum[lum.len() * 19 / 20] as i32 - lum[lum.len() / 20] as i32) < FAINT_PAPER_SPREAD {
                    changed.push("Its paper picture is a faint ripple under a speckled second brush, which Procreate's own picture of the stroke shows none of, so it came without the paper.".into());
                    return Ok(());
                }
            }
            // The whole tile's worth of the picture is kept (up to 1024 across), not the 64 a picture you pick is boiled down to.
            if let Some(pic) = picture_from_pixels(gw, gh, &px, file_texture_side()) {
                let side = pic["side"].as_u64().unwrap_or(256) as usize;
                let mut g = Map::new();
                g.insert("picture".into(), pic);
                g.insert("depth".into(), json!(grain_depth));
                // Procreate's scale is a fraction of its own preview canvas, so it is carried smoothly.
                g.insert("scale".into(), json!(paper_scale(s.num("textureScale", 1.0), Some(PREVIEW_WIDTH as usize), gw.max(gh), side)));
                g.insert("smooth".into(), json!(true));
                // A grain picture stays put under the stroke.
                g.insert("moving".into(), json!(false));
                g.insert("thin".into(), json!(true));
                // A moving grain (Procreate's default) is laid through each dab by its own rules (fl-dab `place_tile_px`); a texturized one is a paper under the page.
                if s.num("textureApplication", 0.0) == 0.0 {
                    g.insert(
                        "place".into(),
                        json!({
                            "scale": clamp(s.num("textureScale", 1.0), 0.03125, 16.0),
                            "zoom": clamp(s.num("textureZoom", 0.0), 0.0, 1.0),
                            "drift": clamp(s.num("textureMovement", 1.0), 0.0, 1.0),
                            "crisp": !s.bool("textureFilter"),
                            "jitter": s.bool("textureOffsetJitter"),
                            "turn": clamp(s.num("textureRotation", 0.0), -1.0, 1.0),
                        }),
                    );
                }
                let blend = s.num("grainBlendMode", 1.0);
                if blend == 27.0 {
                    g.insert("rise".into(), json!("height"));
                } else if blend == 28.0 {
                    g.insert("rise".into(), json!("linear"));
                } else if blend > 1.0 && blend < 27.0 {
                    // Any other blend of the paint with the picture (the number is Procreate's; Multiply is the plain default).
                    g.insert("rise".into(), json!(blend as i64));
                }
                raw.insert("grain".into(), Value::Object(g));
                let zoom = if s.has("textureZoom") { clamp(s.num("textureZoom", 0.0), 0.0, 1.0) } else { 0.0 };
                changed.push(format!(
                    "Its grain picture came as a repeating paper, at the size Procreate's own picture of the stroke shows. Which way round the light and dark parts catch the paint has not been checked against Procreate.{}",
                    if zoom > 0.01 { format!(" Procreate's Zoom for the paper is {}, which may make the paper grow and shrink with the brush; here it keeps its size when the brush is resized.", pct(zoom)) } else { String::new() }
                ));
            }
            Ok(())
        })();
        if let Err(e) = made {
            dropped.push(format!("Its grain picture: {}", e.0));
        }
    } else if !grain_name.is_empty() && !blank_grain().is_match(&grain_name) {
        if let Some(stand) = stand_in_for(&s, &grain_name) {
            let mut g = Map::new();
            match stand.make {
                Some(make) => g.insert("picture".into(), make()),
                None if stand.fibre => g.insert("picture".into(), fibre_paper()),
                None => g.insert("paper".into(), json!(stand.paper)),
            };
            g.insert("depth".into(), json!(clamp(s.num("grainDepth", 1.0) * stand.share, 0.1, 1.0)));
            // `textureScale` is about Procreate's own picture of the paper, so it says nothing about a stand in's.
            g.insert("scale".into(), json!(stand.scale.unwrap_or(1.0)));
            if stand.scale.is_some_and(|v| v != 0.0) {
                g.insert("smooth".into(), json!(true));
                if stand.fine {
                    g.insert("fine".into(), json!(true));
                }
            }
            // A blend of the paint with the paper (Color burn, Hard mix) is what keeps Procreate's dry brushes solid between their streaks.
            let blend = s.num("grainBlendMode", 1.0);
            if (stand.make.is_some() || stand.fibre) && blend > 1.0 && blend < 27.0 {
                g.insert("rise".into(), json!(blend.round() as i64));
            }
            if stand.height {
                g.insert("rise".into(), json!("height"));
            }
            g.insert("moving".into(), json!(stand.roll || s.num("textureMovement", 1.0) < 0.5));
            if stand.place && s.num("textureApplication", 0.0) == 0.0 {
                g.insert(
                    "place".into(),
                    json!({
                        "scale": clamp(s.num("textureScale", 1.0), 0.03125, 16.0),
                        "zoom": clamp(s.num("textureZoom", 0.0), 0.0, 1.0),
                        "drift": clamp(s.num("textureMovement", 1.0), 0.0, 1.0),
                        "crisp": !s.bool("textureFilter"),
                        "jitter": s.bool("textureOffsetJitter"),
                        "turn": clamp(s.num("textureRotation", 0.0), -1.0, 1.0),
                    }),
                );
            }
            if stand.height {
                // A level the paint rises above: not thinned, not held.
            } else if !stand.grit {
                g.insert("thin".into(), json!(true));
            } else {
                g.insert("hold".into(), json!(stand.hold.unwrap_or(GRIT_HOLD)));
            }
            raw.insert("grain".into(), Value::Object(g));
            changed.push(format!("Its paper (\"{grain_name}\") is one of Procreate's own, which is not in the file, so {} of Frameling's own stood in for it. Pick another in the brush options if it is not the tooth you wanted.", stand.what));
        } else {
            dropped.push(format!("Its paper (\"{grain_name}\") is one of Procreate's own, which is not in the file, and its name says nothing about the tooth it has, so this brush came with no paper. Pick one in the brush options if you want the paint to catch."));
        }
    }

    // ---- wet mix, dual brush, blend
    let mix = s.num("dynamicsMix", 0.0);
    if mix > 0.01 {
        raw.insert("wet".into(), json!(clamp(mix, 0.0, 1.0)));
        changed.push("Its wet mix came as Frameling's wet setting at the same amount. How the two compare has not been checked.".into());
        // The other wet mix settings do nothing without Dilution, so they are only spoken of for a brush that has some.
        let others = wet_mix_others(&s);
        if !others.is_empty() {
            dropped.push(format!("Its other wet mix settings ({}) are not used: Procreate's own pictures are drawn on a blank page, so they never show what these do to paint that is already down.", others.join(", ")));
        }
    }
    if pics.sub {
        let dual = laid_from_sub(&s, pics, size, share, budget)?;
        if let Some(laid) = dual.laid {
            raw.insert("dual".into(), json!({ "tip": "round", "size": 3, "density": 0.4, "cut": false, "laid": laid }));
        }
        changed.extend(dual.changed);
        dropped.extend(dual.dropped);
    }
    let blend_no = blend_number(s.num("blendMode", 0.0), s.num("extendedBlend", 0.0), s.num("extendedBlend2", 0.0));
    if blend_no != 0 {
        match blend_name(blend_no) {
            Some((term, Some(mode))) => {
                raw.insert("blend".into(), json!(mode));
                changed.push(format!("Its blend mode ({term}) came across: the paint joins what is already on the layer that way. Procreate's own pictures of a stroke are drawn on nothing, so they cannot show a blend mode; the number was read from what others have published about Procreate's files."));
            }
            Some((term, None)) => dropped.push(format!("Its blend mode ({term}). Frameling's brushes have no blend like it, so the paint goes on as normal.")),
            None => dropped.push(format!("Its blend mode (number {blend_no}). Frameling does not know that number, so the paint goes on as normal.")),
        }
    }

    // ---- what Frameling has nothing for
    for d in &DROPS {
        let hit = d.keys.iter().any(|k| if d.flag { s.bool(k) } else { s.num(k, 0.0).abs() > d.over });
        if hit {
            dropped.push(d.words.to_string());
        }
    }
    // The taper lets down the pen's pressure, which only thins a line whose width follows the pressure: Coloring brush and Lineart (pressure
    // on flow) keep their width in Procreate's pictures, and Teardrop Ink, Basic 01 (pressure on size) are thinner along the taper.
    if !routes.iter().any(|r| r.from == "pressure" && r.to == "size") {
        let mut empty = false;
        if let Some(t) = raw.get_mut("taper").and_then(Value::as_object_mut) {
            t.remove("pressure");
            empty = t.get("size").and_then(Value::as_f64).unwrap_or(0.0) <= 0.01 && t.get("opacity").and_then(Value::as_f64).unwrap_or(0.0) <= 0.01;
        }
        if empty {
            raw.remove("taper");
        }
    } else if let Some(amount) = routes.iter().find(|r| r.from == "pressure" && r.to == "size").map(|r| r.amount) {
        // A taper that only fades lets the pressure down by only as much as the pressure moves the size (see the same step in procreate.ts).
        if let Some(t) = raw.get_mut("taper").and_then(Value::as_object_mut) {
            if t.get("size").and_then(Value::as_f64).unwrap_or(1.0) <= 0.01 {
                if let Some(p) = t.get("pressure").and_then(Value::as_f64) {
                    let scaled = p * amount;
                    if scaled < 0.02 {
                        t.remove("pressure");
                    } else {
                        t.insert("pressure".into(), json!(scaled));
                    }
                }
            }
        }
    }
    raw.insert("dynamics".into(), Value::Array(routes.iter().map(Route::json).collect()));
    Ok(ImportedBrush { name, dab: clean_wide(Value::Object(raw)), dropped, changed })
}

// ---------------------------------------------------------------- the dual brush

/// How hard the edge is for Procreate's own round presets, which are not in the file (`Brush-Preset-Soft.png`). Settled against Procreate's pictures.
fn preset_hardness(shape: &str) -> Option<f64> {
    let n = shape.to_lowercase();
    let w = n.strip_prefix("brush-preset-")?;
    match w.rsplit_once('.').map_or(w, |x| x.0) {
        "hard" => Some(1.0),
        "medium-hard" => Some(0.75),
        "medium" => Some(0.5),
        "soft" => Some(0.25),
        "ultra-soft" => Some(0.0),
        _ => None,
    }
}

/// Whether the dual brush can be laid: it has its own picture of a stroke to measure and a tip (in the file, or one we draw).
fn dual_laid_possible(pics: &Pictures) -> bool {
    if !pics.sub || pics.sub_thumb.is_none() || pics.sub_problem.is_some() {
        return false;
    }
    let Some(arch) = &pics.sub_archive else { return false };
    let Ok(d) = settings_dict(arch) else { return false };
    pics.sub_shape.is_some() || stand_in_tip(base(Settings { d: &d }.str("bundledShapePath").unwrap_or("")), false).is_some()
}

struct Sub {
    laid: Option<Value>,
    changed: Vec<String>,
    dropped: Vec<String>,
}

/// The second brush of a dual brush (`Sub01/`): the first brush is painted only where the second one's stroke lies, so a speckled second
/// brush (Gouache-Splatter) breaks the first into speckles.
///
/// The second brush keeps its own `paintSize` and `maxSize`, and read as a share of the first's they come out 8 to 158 times wider on every
/// real file: they are where its own slider was left, which never gives pixels. What does is the second brush's own picture of a stroke
/// (`Sub01/QuickLook/Thumbnail.png`), measured the way the first's is, so the second brush's width comes from that, as a share of the first's.
/// A second brush whose tip is not in the file and not one we draw, or whose picture cannot be measured, is left out with a note.
fn laid_from_sub(main: &Settings, pics: &Pictures, main_size: f64, main_share: f64, budget: &mut Budget) -> R<Sub> {
    let mut changed: Vec<String> = Vec::new();
    let mut dropped: Vec<String> = Vec::new();
    if let Some(p) = &pics.sub_problem {
        dropped.push(format!("Its dual brush (a second brush the first is painted through): {p}"));
        return Ok(Sub { laid: None, changed, dropped });
    }
    let Some(arch) = &pics.sub_archive else {
        dropped.push("Its dual brush (a second brush the first is painted through): Frameling could not find its settings.".into());
        return Ok(Sub { laid: None, changed, dropped });
    };
    let mode = js_round(main.num("dualBlendMode", 0.0)) as i64;
    let mode_note = String::new();
    let left_out = |why: &str| format!("Its dual brush (a second brush the first is painted through) was left out: {why}.{mode_note}");
    let Ok(d) = settings_dict(arch) else {
        dropped.push("Its dual brush (a second brush the first is painted through): Frameling could not read its settings.".into());
        return Ok(Sub { laid: None, changed, dropped });
    };
    let sub = Settings { d: &d };
    // The second brush's tip: a picture in the file, or one of Procreate's own that we draw.
    let named = base(sub.str("bundledShapePath").unwrap_or("")).to_string();
    let mut share = 1f64;
    let mut stood_in = false;
    let stamp: Option<PixelStamp> = if let Some(png) = &pics.sub_shape {
        // A second tip that cannot be read costs only the dual brush.
        match shape_tip(png, sub.bool("shapeInverted"), budget) {
            Ok(Shaped::Tip { w, h, tip, .. }) => {
                share = clamp(tip.size / w.max(h) as f64, 0.02, 1.0);
                Some(tip.stamp)
            }
            Ok(Shaped::Solid) => None,
            Err(e) => {
                dropped.push(format!("Its dual brush (a second brush the first is painted through): {}", e.0));
                return Ok(Sub { laid: None, changed, dropped });
            }
        }
    } else if let Some(made) = stand_in_tip(&named, false) {
        let mut read = |x: usize, y: usize, out: &mut [f64; 4]| *out = [0.0, 0.0, 0.0, (made.paint)(x, y)];
        let tip = tip_from(made.w, made.h, &mut read, false, MAX_SOFT_STAMP)?;
        share = clamp(tip.size / made.w.max(made.h) as f64, 0.02, 1.0);
        stood_in = true;
        changed.push(format!("The dual brush's tip is one of Procreate's own built in shapes (\"{}\"), which is not in the file, so {} of Frameling's own stood in for it.", cut_words(&named, 40), made.what));
        Some(tip.stamp)
    } else {
        None
    };
    let Some(stamp) = stamp else {
        changed.push(left_out("its tip is a plain shape the file does not carry, and its size is only where its own slider was left"));
        return Ok(Sub { laid: None, changed, dropped });
    };
    // How wide one of its dabs is. A second brush with its own picture of a stroke (Dappled Metal's) is measured off that, the way the
    // first's is. One without (Graphite ink's, The Eraser's) has only size numbers, and read the way the spec has it (both brushes drawn
    // from the same slider, each between its own smallest and biggest size) they come out narrower than Procreate's pictures show: the
    // spec's rule gives the second brush 0.79 and 0.58 of the first's width and the strokes end up 7% and 14% narrower than Procreate's,
    // where a second brush tip as big as the first's (same picture box, so the same size whatever is drawn in it) ends up the same width
    // and the same amount of ink. The second brush's own `paintSize` is only where its slider was left and is not read.
    let jitter = sub.num("plotJitter", 0.0);
    let throw = throw_of(jitter) / share;
    let thrown = throw > 0.1;
    let measured = pics.sub_thumb.as_ref().and_then(|t| {
        let (mut ran, mut picture_w, mut filled) = (0usize, 0usize, false);
        stroke_width(t, budget, thrown, false, &mut ran, &mut picture_w, &mut filled).ok().flatten().map(|wide| (wide, picture_w))
    });
    let share_of_first = match measured {
        Some((wide, picture_w)) => {
            let sub_size = wide * preview_scale(picture_w) / (1.0 + if thrown { 1.5 * throw } else { 0.0 });
            clamp(LAID_EACH_BIGGER * sub_size / main_size.max(1.0), LAID_SHARE.0, LAID_SHARE.1)
        }
        None => clamp(share / main_share.max(0.02), LAID_SHARE.0, LAID_SHARE.1),
    };
    let count = stamp_count(sub.num("shapeCount", 0.0));
    let spacing = clamp(sub.num("plotSpacing", 0.1) / count as f64 / share, 0.02, 4.0);
    let turn = if sub.bool("shapeRandomise") { 1.0 } else { clamp(sub.num("shapeScatter", 0.0), 0.0, 1.0) };
    let laid = json!({
        "tip": "picture",
        "picture": stamp_json(&stamp),
        "size": share_of_first,
        "hardness": 1,
        "roundness": 1,
        "spacing": spacing,
        "scatter": if stood_in { 1.0 } else { clamp(throw_of(jitter) / share, 0.0, 2.0) },
        "angleJitter": turn,
        "follow": false,
        "each": stood_in,
    });
    let mut laid = laid;
    if (2..=26).contains(&mode) && mode != 3 {
        laid["blend"] = json!(mode);
    }
    let how = if measured.is_some() {
        "measured off the second brush's own picture of a stroke in the file"
    } else {
        "its tip picture drawn as big as the first's, which is as wide as Procreate's own pictures show a second brush that has no stroke picture of its own"
    };
    let blend_note = match (2..=26).contains(&mode).then(|| blend_name(mode)) {
        Some(Some((term, _))) if mode != 3 => format!(" The two are combined in {term} mode, the way Procreate does it: the first brush's paint is worked out on its own, then blended with the second brush's stroke."),
        Some(None) if mode != 3 => format!(" The two are combined with Procreate's blend number {mode}."),
        _ => String::new(),
    };
    changed.push(format!(
        "Its dual brush (a second brush the first is painted through) came across: the line is laid only where the second brush's own stroke goes, as {} of the first's width, {how}.{blend_note}",
        pct(share_of_first)
    ));
    Ok(Sub { laid: Some(laid), changed, dropped })
}

// ---------------------------------------------------------------- the files

const GENERAL_ERROR: &str = "Frameling could not read that Procreate file. It may be damaged.";

fn far_more(e: &BrushProblem) -> bool {
    e.0.contains("far more than")
}

/// The folders of a zip that hold a brush: the part of each name before `Brush.archive`.
fn brush_folders(zip: &Zip) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let sub = Regex::new(r"(?i)(^|/)(Sub\d+|Reset)/$").unwrap();
    for it in &zip.items {
        let lower = it.name.to_lowercase();
        if !(lower == "brush.archive" || lower.ends_with("/brush.archive")) {
            continue;
        }
        let prefix = &it.name[..it.name.len() - "Brush.archive".len()];
        if sub.is_match(prefix) || prefix.starts_with("__MACOSX/") || prefix.contains("/__MACOSX/") {
            continue;
        }
        if !out.iter().any(|p| p == prefix) {
            out.push(prefix.to_string());
        }
    }
    out.truncate(1000);
    out
}

/// A close stand-in for `localeCompare`: case and accents count last, punctuation sorts before digits before letters.
fn locale_compare(a: &str, b: &str) -> std::cmp::Ordering {
    fn class(c: char) -> u8 {
        if c.is_alphabetic() { 2 } else if c.is_numeric() { 1 } else { 0 }
    }
    fn key(s: &str) -> Vec<(u8, char)> {
        s.chars().map(|c| (class(c), c.to_lowercase().next().unwrap_or(c))).collect()
    }
    key(a).cmp(&key(b)).then_with(|| {
        // Lower case before upper case at the first difference.
        for (x, y) in a.chars().zip(b.chars()) {
            if x != y {
                return if x.is_lowercase() { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
            }
        }
        a.len().cmp(&b.len())
    })
}

struct Ordered {
    order: Vec<String>,
    name: Option<String>,
    listed: bool,
}

/// The brush folders of a set, in the order `brushset.plist` gives when it can be read, else by name.
fn order_folders(zip: &Zip, folders: &[String]) -> R<Ordered> {
    let by_name: std::collections::HashMap<String, &String> = folders.iter().map(|f| (f.trim_end_matches('/').to_lowercase(), f)).collect();
    let mut sorted: Vec<String> = folders.to_vec();
    sorted.sort_by(|a, b| locale_compare(a, b));
    let plist = Regex::new(r"(?i)^(?:[^/]+/)?brushset\.plist$").unwrap();
    let Some(item) = zip.items.iter().find(|i| plist.is_match(&i.name)) else { return Ok(Ordered { order: sorted, name: None, listed: false }) };
    let attempt = (|| -> R<Ordered> {
        let list = parse_plist(&zip.read(item, MAX_LIST_BYTES)?)?;
        let mut strings: Vec<Vec<String>> = Vec::new();
        let mut name: Option<String> = None;
        let mut seen = 0usize;
        fn walk(v: &PlistValue, depth: usize, strings: &mut Vec<Vec<String>>, name: &mut Option<String>, seen: &mut usize) {
            *seen += 1;
            if depth > 6 || *seen > 5000 {
                return;
            }
            match v {
                PlistValue::Array(a) => {
                    let own: Vec<String> = a.iter().filter_map(|x| if let PlistValue::Str(s) = x { Some(s.clone()) } else { None }).collect();
                    if !own.is_empty() && own.len() == a.len() {
                        strings.push(own);
                    }
                    for x in a {
                        walk(x, depth + 1, strings, name, seen);
                    }
                }
                PlistValue::Dict(d) => {
                    for (k, x) in &d.entries {
                        if k == "name"
                            && let PlistValue::Str(s) = x
                            && name.is_none()
                        {
                            let n = s.split_whitespace().collect::<Vec<_>>().join(" ");
                            let n: String = n.chars().take(80).collect();
                            *name = if n.is_empty() { None } else { Some(n) };
                        }
                        walk(x, depth + 1, strings, name, seen);
                    }
                }
                _ => {}
            }
        }
        walk(&list, 0, &mut strings, &mut name, &mut seen);
        // The first list whose entries are folders we have, whole or in part, is the order.
        for own in &strings {
            let hits: Vec<&String> = own.iter().filter_map(|n| by_name.get(&n.trim_end_matches('/').to_lowercase()).copied()).collect();
            if !hits.is_empty() {
                let rest: Vec<&String> = sorted.iter().filter(|f| !hits.contains(f)).collect();
                let mut order: Vec<String> = Vec::new();
                for f in hits.into_iter().chain(rest) {
                    if !order.contains(f) {
                        order.push(f.clone());
                    }
                }
                return Ok(Ordered { order, name, listed: true });
            }
        }
        Ok(Ordered { order: sorted.clone(), name, listed: false })
    })();
    match attempt {
        Ok(o) => Ok(o),
        Err(e) if far_more(&e) => Err(e),
        Err(_) => Ok(Ordered { order: sorted, name: None, listed: false }),
    }
}

fn find_item<'a>(zip: &'a Zip, folder: &str, n: &str) -> Option<&'a ZipItem> {
    let want = format!("{folder}{n}").to_lowercase();
    zip.items.iter().find(|i| i.name.to_lowercase() == want)
}

/// The dual brush's own files (`Sub01/`). A file that cannot be unpacked costs only the dual brush, unless it is the ceiling on the whole file.
fn read_sub(zip: &Zip, folder: &str, pics: &mut Pictures) -> R<()> {
    type Subs = (Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>);
    let one = (|| -> R<Subs> {
        let arch = find_item(zip, folder, "Sub01/Brush.archive");
        let shape = find_item(zip, folder, "Sub01/Shape.png");
        let thumb = find_item(zip, folder, "Sub01/QuickLook/Thumbnail.png");
        Ok((arch.map(|a| zip.read(a, MAX_ARCHIVE_BYTES)).transpose()?, shape.map(|a| zip.read(a, MAX_PICTURE_BYTES)).transpose()?, thumb.map(|a| zip.read(a, MAX_PICTURE_BYTES)).transpose()?))
    })();
    match one {
        Ok((a, s, t)) => {
            pics.sub_archive = a;
            pics.sub_shape = s;
            pics.sub_thumb = t;
            Ok(())
        }
        Err(e) if far_more(&e) => Err(e),
        Err(e) => {
            pics.sub_problem = Some(e.0);
            Ok(())
        }
    }
}

fn read_zip_brushes(bytes: &[u8], file_name: &str, expect_set: bool) -> R<ImportResult> {
    let zip = open_zip(bytes, "Procreate brush")?;
    let folders = brush_folders(&zip);
    if folders.is_empty() {
        return Ok(ImportResult::Err {
            format: Some(Format::Procreate),
            error: format!("That {} has no brush in it (no Brush.archive file). It may be damaged, or not from Procreate.", if expect_set { "Procreate brush set" } else { "Procreate brush" }),
        });
    }
    let is_set = folders.len() > 1 || !folders[0].is_empty();
    let ordered = if is_set { order_folders(&zip, &folders)? } else { Ordered { order: folders.clone(), name: None, listed: true } };
    let mut budget = Budget::default();
    let mut brushes: Vec<ImportedBrush> = Vec::new();
    let mut broken = 0usize;
    let mut first_reason = String::new();
    for folder in &ordered.order {
        if brushes.len() >= 1000 {
            break;
        }
        let find = |n: &str| find_item(&zip, folder, n);
        let one = (|| -> R<Option<ImportedBrush>> {
            let Some(arch) = find("Brush.archive") else { return Ok(None) };
            let shape = find("Shape.png");
            let grain = find("Grain.png");
            let thumb = find("QuickLook/Thumbnail.png");
            let sub_prefix = format!("{folder}sub").to_lowercase();
            let mut pics = Pictures {
                shape: shape.map(|i| zip.read(i, MAX_PICTURE_BYTES)).transpose()?,
                grain: grain.map(|i| zip.read(i, MAX_PICTURE_BYTES)).transpose()?,
                thumb: thumb.map(|i| zip.read(i, MAX_PICTURE_BYTES)).transpose()?,
                sub: zip.items.iter().any(|i| i.name.to_lowercase().starts_with(&sub_prefix) && i.name.to_lowercase().ends_with("/brush.archive")),
                ..Default::default()
            };
            if pics.sub {
                read_sub(&zip, folder, &mut pics)?;
            }
            let fallback = folder.trim_end_matches('/').rsplit('/').next().filter(|f| !f.is_empty()).unwrap_or(file_name).to_string();
            let archive = zip.read(arch, MAX_ARCHIVE_BYTES)?;
            let used = if is_set { cut_words(&fallback, 40) } else { file_name.to_string() };
            Ok(Some(brush_from_archive(&archive, &pics, &used, &mut budget)?))
        })();
        match one {
            Ok(Some(b)) => brushes.push(b),
            Ok(None) => {}
            Err(e) => {
                // A ceiling (too much unpacked) ends the whole file; anything else only costs that one brush.
                if far_more(&e) {
                    return Err(e);
                }
                if first_reason.is_empty() {
                    first_reason = e.0;
                }
                broken += 1;
            }
        }
    }
    if brushes.is_empty() {
        return Ok(ImportResult::Err { format: Some(Format::Procreate), error: if first_reason.is_empty() { GENERAL_ERROR.to_string() } else { first_reason } });
    }
    let mut notes = Vec::new();
    if broken > 0 {
        notes.push(format!("{} could not be read (damaged or not understood), so {} left out.", plural(broken, "brush", "brushes"), if broken == 1 { "it was" } else { "they were" }));
    }
    if is_set && !ordered.listed {
        notes.push("The set's own list of brushes could not be read, so the brushes are in name order, not the order Procreate shows them.".into());
    }
    let set_name = if is_set {
        match ordered.name {
            Some(n) => n,
            None => {
                let f = file_name.split('_').collect::<Vec<_>>().join(" ");
                let f = f.trim().to_string();
                if f.is_empty() { "Procreate brushes".to_string() } else { f }
            }
        }
    } else {
        brushes[0].name.clone()
    };
    Ok(ImportResult::Ok { format: Format::Procreate, set_name, brushes, notes })
}

/// A `.brush`: one Procreate brush (a set that was renamed is read as a set).
pub fn read_procreate_file(bytes: &[u8], file_name: &str) -> R<ImportResult> {
    read_zip_brushes(bytes, file_name, false)
}

/// A `.brushset`: many Procreate brushes, one folder each.
pub fn read_brushset_file(bytes: &[u8], file_name: &str) -> R<ImportResult> {
    read_zip_brushes(bytes, file_name, true)
}

#[cfg(test)]
mod tests {

    #[test]
    fn dry_acrylic_wash_and_artery_clay_are_levels_the_paint_rises_above() {
        for (name, paper) in [("Brush-Dry-Acrylic-Wash.png", "dry"), ("Brush-Artery-Clay.png", "clay")] {
            let g = stand_ins().iter().find(|g| g.words.is_match(name)).unwrap_or_else(|| panic!("{name}"));
            assert!(g.height, "{paper}");
            assert!(g.make.is_some(), "{paper}");
            // A twelfth-scale depth: the Height blend multiplies the depth by twelve, so a share near 1 would be solid everywhere.
            assert!(g.share <= 0.3, "{paper}");
        }
        // Every other paper keeps the thinning or cutting it had.
        assert!(stand_ins().iter().filter(|g| g.height).count() == 2);
    }

    #[test]
    fn size_from_the_numbers() {
        assert_eq!(size_cap(0.0), 1.0);
        assert_eq!(size_cap(0.02), 16.0);
        assert!((preview_slider(0.206, 0.498, 0.0, false) - 0.688).abs() < 0.001);
        assert_eq!(preview_slider(1.0, 0.7, 1.0, true), 0.7);
        assert_eq!(tip_diameter(0.0, 1.0, 0.1, 1.0), 256.0);
        // Coloring Pen: 37 pixels across in Procreate's own picture
        assert!((tip_diameter(0.003, 0.206, 0.01, 0.688) - 36.7).abs() < 0.5);
    }

    #[test]
    fn size_picks_the_picture_or_the_numbers() {
        assert_eq!(pick_size(Some(40.0), Some(42.0), false, 0.01, false, false), (Some(40.0), false));
        assert_eq!(pick_size(None, Some(42.0), false, 0.01, false, false), (Some(42.0), true));
        assert_eq!(pick_size(Some(100.0), Some(232.0), false, 0.01, false, false), (Some(232.0), true));
        assert_eq!(pick_size(Some(100.0), Some(232.0), false, 0.01, true, false), (Some(100.0), false));
        assert_eq!(pick_size(Some(6.0), Some(218.0), true, 0.05, false, false).0, Some(218.0));
        assert_eq!(pick_size(Some(52.0), Some(150.0), false, 0.95, false, false).0, Some(150.0));
        assert_eq!(pick_size(Some(7.0), None, false, 0.01, false, false), (Some(7.0), false));
        // a soft round tip fades out, so the picture reads narrower than the tip is
        assert_eq!(pick_size(Some(97.0), Some(127.0), false, 0.067, false, true), (Some(127.0), true));
        assert_eq!(pick_size(Some(97.0), Some(127.0), false, 0.067, false, false), (Some(97.0), false));
        // a picture that reads a touch wide (Velvet int, 95 against 90) sits on the numbers; one far wider stays
        assert_eq!(pick_size(Some(95.0), Some(90.0), false, 0.01, true, false), (Some(90.0), true));
        assert_eq!(pick_size(Some(120.0), Some(90.0), false, 0.01, true, false), (Some(120.0), false));
    }
    use super::*;

    fn picture(w: usize, h: usize, ink: impl Fn(usize, usize) -> bool) -> Vec<u8> {
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                if ink(x, y) {
                    px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&px).unwrap();
        out
    }

    #[test]
    fn a_narrow_picture_counts_in_pixels_of_a_wide_one() {
        assert_eq!(preview_scale(1060), 1.0);
        assert!((preview_scale(327) - 3.2416).abs() < 0.001);
        assert_eq!(preview_scale(0), PREVIEW_WIDTH);
    }

    #[test]
    fn the_round_presets_have_an_edge_to_match_their_name() {
        assert_eq!(preset_hardness("Brush-Preset-Hard.png"), Some(1.0));
        assert_eq!(preset_hardness("Brush-Preset-Ultra-Soft.jpg"), Some(0.0));
        assert_eq!(preset_hardness("Brush-Preset-Soft.png"), Some(0.25));
        assert_eq!(preset_hardness("Brush-Preset-Medium-Hard.png"), Some(0.75));
        assert_eq!(preset_hardness("Brush-Preset-Blotch.jpg"), None);
        assert_eq!(preset_hardness("Brush-Artery-Splatters.png"), None);
    }

    #[test]
    fn a_stroke_picture_says_how_wide_the_dab_is_in_its_own_pixels() {
        let png = picture(327, 100, |x, y| (20..300).contains(&x) && (40..50).contains(&y));
        let (mut ran, mut pw, mut filled) = (0, 0, false);
        let wide = stroke_width(&png, &mut Budget::default(), false, false, &mut ran, &mut pw, &mut filled).unwrap();
        assert_eq!((wide, pw, filled), (Some(10.0), 327, false));
        assert_eq!(ran, 280);
    }

    #[test]
    fn a_stroke_that_fills_the_picture_is_at_least_as_big_as_the_picture() {
        let png = picture(400, 100, |x, _| x > 20 && x < 380);
        let (mut ran, mut pw, mut filled) = (0, 0, false);
        let wide = stroke_width(&png, &mut Budget::default(), false, false, &mut ran, &mut pw, &mut filled).unwrap();
        assert_eq!((wide, filled), (Some(100.0), true));
        // Stripes that reach both edges in a fifth of the columns count too, even when no run is unbroken.
        let gaps = picture(400, 100, |x, y| x > 20 && x < 380 && (x % 10 < 5 || y < 2 || y > 97) && y % 7 != 3);
        let mut filled = false;
        let _ = stroke_width(&gaps, &mut Budget::default(), false, false, &mut 0, &mut 0, &mut filled).unwrap();
        assert!(filled);
    }

    #[test]
    fn a_hairline_is_measured_by_its_ink_and_not_by_how_far_it_smears() {
        // A line one pixel wide at half strength, smeared over two pixels: its run is 2, its ink is half a pixel.
        let mut px = vec![0u8; 327 * 100 * 4];
        for x in 20..300 {
            for y in 50..52 {
                px[(y * 327 + x) * 4 + 3] = 64;
            }
        }
        let mut png = Vec::new();
        let mut enc = png::Encoder::new(&mut png, 327, 100);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&px).unwrap();
        let (mut ran, mut pw, mut filled) = (0, 0, false);
        let wide = stroke_width(&png, &mut Budget::default(), false, false, &mut ran, &mut pw, &mut filled).unwrap().unwrap();
        assert!((wide - 0.5).abs() < 0.01, "{wide}");
    }

    #[test]
    fn rows_of_dots_say_how_far_apart_they_sit() {
        // Dots every 12 cells along a row.
        let (w, h) = (200usize, 10usize);
        let mut a = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                a[y * w + x] = if x % 12 < 4 { 1.0 } else { 0.0 };
            }
        }
        let lag = row_period(&a, w, 0, w, 0, h, 3, 100).unwrap();
        assert_eq!(lag, 12.0);
        // Nothing repeats in an empty or a flat row.
        assert!(row_period(&vec![0.5f32; w * h], w, 0, w, 0, h, 3, 100).is_none());
    }

    #[test]
    fn a_pattern_tip_drawn_far_bigger_than_the_page_is_sized_by_the_spacing_of_its_marks() {
        // A tip with marks 20 pixels apart across 400, shown in a picture of 1060 across with marks 160 apart: 8 times as big, 3200.
        let tip = picture(400, 400, |x, y| x % 20 < 6 && y % 20 < 6);
        let thumb = picture(1060, 324, |x, y| x % 160 < 60 && y % 160 < 60);
        let est = pattern_size(&tip, false, &thumb).unwrap();
        assert!((est - 3200.0).abs() < 400.0, "{est}");
        // A plain bar is no pattern.
        let bar = picture(400, 400, |x, _| x > 100 && x < 300);
        assert!(pattern_size(&bar, false, &thumb).is_none());
    }

    #[test]
    fn the_splatter_tip_is_a_sparse_round_of_blots() {
        let made = stand_in_tip("Gouache-Splatter.jpg", false).expect("a splatter is drawn");
        let (mut paint, mut n, mut outside) = (0.0, 0.0, 0.0);
        for y in 0..made.h {
            for x in 0..made.w {
                let v = (made.paint)(x, y) / 255.0;
                paint += v;
                n += 1.0;
                let (dx, dy) = ((x as f64 - made.w as f64 / 2.0) / (made.w as f64 / 2.0), (y as f64 - made.h as f64 / 2.0) / (made.h as f64 / 2.0));
                if dx.hypot(dy) > 1.05 {
                    outside += v;
                }
            }
        }
        let cover = paint / n;
        assert!(cover > 0.02 && cover < 0.12, "{cover}");
        assert_eq!(outside, 0.0);
    }

    #[test]
    fn a_soft_round_tip_lays_each_dab_thin_so_a_run_of_them_peaks_below_full() {
        // A run of dabs one tip wide (1 / spacing of them) lays about SOFT_BUILD of the paint, whatever the spacing.
        for spacing in [0.067, 0.02, 0.2] {
            let f = clamp(1.0 - libm::pow(1.0 - SOFT_BUILD, spacing), 0.05, 1.0);
            let run = 1.0 - libm::pow(1.0 - f, 1.0 / spacing);
            assert!(f < 1.0);
            if f > 0.05 {
                assert!((run - SOFT_BUILD).abs() < 0.01, "{spacing}: {run}");
            }
        }
    }
    #[test]
    fn the_blend_numbers_are_procreates_and_the_newer_keys_win() {
        assert_eq!(blend_number(0.0, 20.0, 0.0), 20);
        assert_eq!(blend_number(0.0, 0.0, 24.0), 24);
        assert_eq!(blend_number(19.0, 34.0, 0.0), 34);
        assert_eq!(blend_number(1.0, 1.0, 1.0), 1);
        assert_eq!(blend_number(0.0, 0.0, 0.0), 0);
        // 13 is Colour and 14 is Luminosity; Add comes as the plain glow, Darken as Darken whichever key holds it.
        assert_eq!(blend_name(13), Some(("Colour", Some("color"))));
        assert_eq!(blend_name(14), Some(("Luminosity", Some("luminosity"))));
        assert_eq!(blend_name(3), Some(("Add", Some("linear-dodge"))));
        assert_eq!(blend_name(34), Some(("Darken", Some("darken"))));
        // What Frameling's brushes have no blend for is named, not mapped.
        for n in [8, 18, 20, 21, 22, 23, 24, 25] {
            assert!(matches!(blend_name(n), Some((_, None))), "{n}");
        }
        assert_eq!(blend_name(99), None);
        for (_, _, mode) in BLEND_NAMES {
            if let Some(m) = mode {
                assert!(fl_dab::blend::BRUSH_BLENDS.iter().any(|(n, _)| n == m), "{m}");
            }
        }
    }

    #[test]
    fn the_tip_count_is_the_file_value_over_sixteen_and_at_least_one() {
        assert_eq!(stamp_count(0.0), 1);
        assert_eq!(stamp_count(1.0 / 16.0), 1);
        assert_eq!(stamp_count(2.0 / 16.0), 2);
        assert_eq!(stamp_count(3.0 / 16.0), 3);
        assert_eq!(stamp_count(0.0784), 1);
        assert_eq!(stamp_count(0.5), 8);
        assert_eq!(stamp_count(0.9984), 16);
        assert_eq!(stamp_count(7.0), 16);
        assert_eq!(stamp_count(-1.0), 1);
    }
    // ---- the load rules (Procreate's initWithCoder): the same cases as test/brushes/importProcreate.test.ts

    fn dict(pairs: &[(&str, PlistValue)]) -> Dict {
        let mut d = Dict::default();
        for (k, v) in pairs {
            d.set((*k).into(), v.clone());
        }
        d
    }
    fn num(v: f64) -> PlistValue {
        PlistValue::Num(v)
    }
    fn n(d: &Dict, k: &str) -> Option<f64> {
        match d.get(k) {
            Some(PlistValue::Num(v)) => Some(*v),
            _ => None,
        }
    }

    #[test]
    fn rule_1_extended_blend_is_the_blend_mode_when_the_file_has_it() {
        assert_eq!(n(&apply_load_rules(dict(&[("blendMode", num(5.0)), ("extendedBlend", num(24.0))])), "blendMode"), Some(24.0));
        // A 0 in extendedBlend counts: it is there.
        assert_eq!(n(&apply_load_rules(dict(&[("blendMode", num(5.0)), ("extendedBlend", num(0.0))])), "blendMode"), Some(0.0));
        assert_eq!(n(&apply_load_rules(dict(&[("blendMode", num(5.0))])), "blendMode"), Some(5.0));
    }

    #[test]
    fn rule_2_a_dual_blend_of_add_is_normal() {
        assert_eq!(n(&apply_load_rules(dict(&[("dualBlendMode", num(3.0))])), "dualBlendMode"), Some(0.0));
        assert_eq!(n(&apply_load_rules(dict(&[("dualBlendMode", num(10.0))])), "dualBlendMode"), Some(10.0));
        assert_eq!(n(&apply_load_rules(Dict::default()), "dualBlendMode"), None);
    }

    #[test]
    fn rule_3_a_missing_texture_orientation_is_read_from_grain_orientation() {
        assert_eq!(n(&apply_load_rules(dict(&[("grainOrientation", num(1.0))])), "textureOrientation"), Some(1.0));
        assert_eq!(n(&apply_load_rules(dict(&[("grainOrientation", num(1.0)), ("textureOrientation", num(0.0))])), "textureOrientation"), Some(0.0));
        assert_eq!(n(&apply_load_rules(Dict::default()), "textureOrientation"), None);
    }

    #[test]
    fn rule_4_each_missing_pencil_taper_comes_from_its_finger_twin() {
        let d = apply_load_rules(dict(&[
            ("taperStartLength", num(0.2)),
            ("taperEndLength", num(0.3)),
            ("taperShape", num(0.4)),
            ("taperOpacity", num(1.0)),
            ("taperSize", num(0.6)),
            ("taperSizeLinked", PlistValue::Bool(true)),
            ("pencilTaperEndLength", num(0.9)),
        ]));
        assert_eq!(n(&d, "pencilTaperStartLength"), Some(0.2));
        assert_eq!(n(&d, "pencilTaperEndLength"), Some(0.9));
        assert_eq!(n(&d, "pencilTaperShape"), Some(0.4));
        assert_eq!(n(&d, "pencilTaperOpacity"), Some(1.0));
        assert_eq!(n(&d, "pencilTaperSize"), Some(0.6));
        assert!(matches!(d.get("pencilTaperSizeLinked"), Some(PlistValue::Bool(true))));
        assert_eq!(n(&apply_load_rules(dict(&[("taperSize", num(0.5))])), "pencilTaperStartLength"), None);
    }

    #[test]
    fn rule_5_wet_accumulation_falls_back_to_smudge_accumulation_then_half() {
        assert_eq!(n(&apply_load_rules(dict(&[("dynamicsSmudgeAccumulation", num(0.2))])), "dynamicsWetAccumulation"), Some(0.2));
        assert_eq!(n(&apply_load_rules(dict(&[("dynamicsSmudgeAccumulation", num(0.2)), ("dynamicsWetAccumulation", num(0.8))])), "dynamicsWetAccumulation"), Some(0.8));
        assert_eq!(n(&apply_load_rules(Dict::default()), "dynamicsWetAccumulation"), Some(0.5));
    }

    #[test]
    fn rule_6_an_old_pressure_speed_sets_the_four_response_settings_the_file_leaves_out() {
        let d = apply_load_rules(dict(&[("dynamicsPressureSpeed", num(0.7)), ("dynamicsPressureSizeSpeed", num(0.1))]));
        assert_eq!(n(&d, "dynamicsPressureResponse"), Some(0.7));
        assert_eq!(n(&d, "dynamicsPressureOpacitySpeed"), Some(0.7));
        assert_eq!(n(&d, "dynamicsPressureSizeSpeed"), Some(0.1));
        assert_eq!(n(&d, "dynamicsPressureBleedSpeed"), Some(0.7));
        assert_eq!(n(&apply_load_rules(Dict::default()), "dynamicsPressureResponse"), None);
    }

    #[test]
    fn rule_7_the_blank_built_in_is_a_solid_white_texture() {
        assert!(is_blank_built_in("Brush-Preset-Blank.png"));
        assert!(is_blank_built_in("Brushes/Brush-Preset-blank.png"));
        assert!(!is_blank_built_in("Brush-Preset-Soft.png"));
        assert!(!is_blank_built_in(""));
    }

    #[test]
    fn rule_8_a_reset_folder_is_never_a_brush() {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            for name in ["A-1/Brush.archive", "A-1/Reset/Brush.archive", "A-1/Sub01/Brush.archive", "Reset/Brush.archive", "B-2/Brush.archive"] {
                z.start_file(name, opts).unwrap();
                z.write_all(b"x").unwrap();
            }
            z.finish().unwrap();
        }
        let bytes = buf.into_inner();
        let zip = open_zip(&bytes, "a brush set").unwrap();
        assert_eq!(brush_folders(&zip), vec!["A-1/".to_string(), "B-2/".to_string()]);
    }

}

//! Photoshop brush sets, .abr (`src/brushes/import/abr.ts`). Adobe has never published this format as a whole, so this is read from
//! what is public: Adobe's Photoshop 6 file format notes for the old version 1 and 2 records, the "descriptor" section of Adobe's
//! current file format notes for the modern version 6 and later, AbrKit's interoperability notes (MIT) for how the two fit together,
//! and real files exported from Photoshop. No GPL loader code was read or copied.

use super::bytes::{Reader, text_of};
use super::descriptor::{DescObject, DescValue, get_bool, get_enum, get_list, get_num, get_obj, get_str, read_descriptor};
use super::tip::{Tip, tip_from_default};
use super::types::{BrushProblem, Format, ImportResult, ImportedBrush, MAX_BRUSHES_PER_FILE, R, plural, problem};
use super::{Route, clean, shrunk_tip_note, stamp_json};
use fl_dab::js_round;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// No sampled tip is wider or taller than this, whatever the file says.
const MAX_SIDE: i64 = 8192;
/// All the pixels of one tip together (a tip bigger than this is refused before anything is allocated).
const MAX_PIXELS: i64 = 24 * 1024 * 1024;

struct Sample {
    w: usize,
    h: usize,
    /// 0 to 255 paint, row by row.
    alpha: Vec<u8>,
}

// ---------------------------------------------------------------- the picture of a sampled tip

/// Rows packed with PackBits: a count of bytes per row first, then each row.
fn unpack_row(src: &[u8], want: usize) -> R<Vec<u8>> {
    let mut out = vec![0u8; want];
    let (mut i, mut o) = (0usize, 0usize);
    while o < want && i < src.len() {
        let n = src[i] as i8;
        i += 1;
        if n >= 0 {
            let len = n as usize + 1;
            if i + len > src.len() || o + len > want {
                return problem("A tip in that Photoshop brush file is packed wrongly, so it is probably damaged.");
            }
            out[o..o + len].copy_from_slice(&src[i..i + len]);
            i += len;
            o += len;
        } else if n != -128 {
            let len = (1 - n as i32) as usize;
            if i >= src.len() || o + len > want {
                return problem("A tip in that Photoshop brush file is packed wrongly, so it is probably damaged.");
            }
            out[o..o + len].fill(src[i]);
            i += 1;
            o += len;
        }
    }
    if o < want {
        return problem("A tip in that Photoshop brush file ends too soon, so it is probably damaged.");
    }
    Ok(out)
}

/// The pixels of a sampled tip: `depth` 1, 8 or 16 bits, raw (0) or packed (1). Higher is more paint.
fn read_tip_pixels(r: &mut Reader, w: i64, h: i64, depth: u16, compression: u8) -> R<Sample> {
    if w < 1 || h < 1 || w > MAX_SIDE || h > MAX_SIDE || w * h > MAX_PIXELS {
        return problem(format!("A tip in that Photoshop brush file says it is {w} by {h} pixels, which Frameling will not open."));
    }
    if depth != 1 && depth != 8 && depth != 16 {
        return problem(format!("A tip in that Photoshop brush file uses {depth}-bit pixels, which Frameling does not read."));
    }
    if compression != 0 && compression != 1 {
        return problem("A tip in that Photoshop brush file is compressed in a way Frameling does not read.");
    }
    let (w, h) = (w as usize, h as usize);
    let row_bytes = if depth == 1 { w.div_ceil(8) } else { (depth as usize / 8) * w };
    let mut alpha = vec![0u8; w * h];
    let mut counts: Vec<usize> = Vec::new();
    if compression == 1 {
        for _ in 0..h {
            counts.push(r.u16()? as usize);
        }
    }
    for y in 0..h {
        let owned;
        let row: &[u8] = if compression == 1 {
            owned = unpack_row(r.take(counts[y])?, row_bytes)?;
            &owned
        } else {
            r.take(row_bytes)?
        };
        let o = y * w;
        match depth {
            8 => alpha[o..o + w].copy_from_slice(&row[..w]),
            16 => (0..w).for_each(|x| alpha[o + x] = row[x * 2]),
            _ => (0..w).for_each(|x| alpha[o + x] = if (row[x >> 3] >> (7 - (x & 7))) & 1 != 0 { 255 } else { 0 }),
        }
    }
    Ok(Sample { w, h, alpha })
}

/// Where a sampled tip's pixels are, kept until a brush wants them.
struct SampleSrc<'a> {
    entry: &'a [u8],
    at: usize,
    w: i64,
    h: i64,
    depth: u16,
    compression: u8,
}

impl SampleSrc<'_> {
    fn make(&self) -> R<Sample> {
        read_tip_pixels(&mut Reader::new(self.entry, self.at, "Photoshop brush tip"), self.w, self.h, self.depth, self.compression)
    }
}

/// The tips by id, in the order they came.
#[derive(Default)]
struct Samples<'a> {
    order: Vec<String>,
    by_id: HashMap<String, SampleSrc<'a>>,
}

fn lazy_samples(section: &[u8], subversion: u16) -> Samples<'_> {
    let mut out = Samples::default();
    let mut r = Reader::new(section, 0, "Photoshop brush set");
    // Each entry: a length, then (an id as a short string, a block of settings, the bounds, the depth, how it's packed, the pixels), then padding to four bytes.
    while r.left() >= 4 && out.order.len() < MAX_BRUSHES_PER_FILE * 2 {
        let Ok(len) = r.u32() else { break };
        let len = len as usize;
        if len > r.left() {
            break;
        }
        let Ok(entry) = r.take(len) else { break };
        let _ = r.skip(((4 - (len % 4)) % 4).min(r.left()));
        let head = (|| -> R<(String, usize, i64, i64, u16, u8)> {
            let mut e = Reader::new(entry, 0, "Photoshop brush tip");
            let n = e.u8()? as usize;
            let id = text_of(e.take(n)?);
            e.skip(if subversion == 1 { 10 } else { 264 })?;
            let top = e.i32()? as i64;
            let left = e.i32()? as i64;
            let bottom = e.i32()? as i64;
            let right = e.i32()? as i64;
            let depth = e.u16()?;
            let compression = e.u8()?;
            Ok((id, e.pos, right - left, bottom - top, depth, compression))
        })();
        // A tip with a damaged header is left out; the brush that wanted it says so.
        if let Ok((id, at, w, h, depth, compression)) = head {
            if !out.by_id.contains_key(&id) {
                out.order.push(id.clone());
            }
            out.by_id.insert(id, SampleSrc { entry, at, w, h, depth, compression });
        }
    }
    out
}

// ---------------------------------------------------------------- tips, kept once per picture

type Made = (std::rc::Rc<Tip>, usize, usize);

struct Tips<'a> {
    cache: HashMap<String, Result<Made, BrushProblem>>,
    samples: Samples<'a>,
}

impl Tips<'_> {
    fn get(&mut self, id: &str, flip_x: bool, flip_y: bool) -> R<Made> {
        let key = format!("{id}|{}{}", flip_x as u8, flip_y as u8);
        if !self.cache.contains_key(&key) {
            let hit = match self.samples.by_id.get(id) {
                None => Err(BrushProblem("Its tip picture is not in the file.".into())),
                Some(src) => src.make().and_then(|s| {
                    let mut read = |x: usize, y: usize, out: &mut [f64; 4]| {
                        let sx = if flip_x { s.w - 1 - x } else { x };
                        let sy = if flip_y { s.h - 1 - y } else { y };
                        *out = [0.0, 0.0, 0.0, s.alpha[sy * s.w + sx] as f64];
                    };
                    tip_from_default(s.w, s.h, &mut read, false).map(|t| (std::rc::Rc::new(t), s.w, s.h))
                }),
            };
            self.cache.insert(key.clone(), hit);
        }
        self.cache[&key].clone()
    }
}

// ---------------------------------------------------------------- the settings of one preset

fn pct(n: Option<f64>, fallback: f64) -> f64 {
    n.unwrap_or(fallback) / 100.0
}

fn pattern_name(o: &DescObject) -> String {
    let n = get_str(get_obj(Some(o), "Txtr"), "Nm  ").unwrap_or("");
    let s = match n.rfind('=') {
        Some(i) => &n[i + 1..],
        None => n,
    };
    s.chars().take(40).collect()
}

/// What a "Control" menu entry (the number in bVTy) drives, as a Frameling source, or a plain word for what has none.
fn control_of(code: Option<f64>) -> (Option<&'static str>, &'static str) {
    let c = match code {
        Some(c) if c.fract() == 0.0 => c as i64,
        _ => return (None, ""),
    };
    match c {
        1 => (Some("fade"), "fade"),
        2 => (Some("pressure"), "pen pressure"),
        3 => (Some("tilt"), "pen tilt"),
        4 => (None, "stylus wheel"),
        5 => (Some("direction"), "initial direction"),
        6 => (Some("direction"), "direction"),
        7 => (Some("twist"), "initial pen rotation"),
        8 => (Some("twist"), "pen rotation"),
        _ => (None, ""),
    }
}

/// Photoshop's blend mode codes (four letters, or a word in newer files), as words. Only the ones a brush file is likely to use.
fn blend_word(code: &str) -> Option<&'static str> {
    Some(match code {
        "Mltp" | "multiply" => "multiply",
        "CBrn" | "colorBurn" => "colour burn",
        "Drkn" | "darken" => "darken",
        "Sbtr" | "subtract" => "subtract",
        "Nrml" | "normal" => "normal",
        "Ovrl" | "overlay" => "overlay",
        "LghC" | "lighten" | "Lghn" => "lighten",
        "linearBurn" | "LnBr" => "linear burn",
        "hardMix" | "HrdM" => "hard mix",
        "linearHeight" => "linear height",
        _ => return None,
    })
}

struct Build {
    dab: Map<String, Value>,
    routes: Vec<Route>,
    dropped: Vec<String>,
    changed: Vec<String>,
}

fn round_i(v: f64) -> i64 {
    js_round(v) as i64
}

/// One Photoshop dynamics group (a Control menu, a Jitter and a Minimum) as routes onto `to`. Returns its jitter, 0 to 1.
fn dynamics(b: &mut Build, group: Option<&DescObject>, to: &'static str, label: &str, spacing_px: f64, minimum: Option<f64>) -> f64 {
    let Some(g) = group else { return 0.0 };
    let jitter = pct(get_num(group, "jitter"), 0.0).clamp(0.0, 1.0);
    let code = get_num(group, "bVTy");
    if let Some(code) = code.filter(|c| *c != 0.0) {
        let (from, what) = control_of(Some(code));
        match from {
            None => b.dropped.push(format!("{label} control by {}: Frameling has no such input.", if what.is_empty() { format!("a pen setting (number {})", round_i(code)) } else { what.to_string() })),
            Some(from) => {
                let min = pct(minimum.or(get_num(Some(g), "Mnm ")), 0.0).clamp(0.0, 1.0);
                // Opacity and flow often both say "pen pressure": counting it twice would square it.
                if !b.routes.iter().any(|x| x.from == from && x.to == to) {
                    b.routes.push(Route { from, to, amount: 1.0 - min, invert: false, curve: None, power: 1.0 });
                }
                if from == "fade" {
                    let steps = get_num(Some(g), "fStp").unwrap_or(25.0);
                    b.dab.insert("fadeLength".into(), json!(js_round(steps * spacing_px)));
                }
                if code == 5.0 || code == 7.0 {
                    b.changed.push(format!("{label} control by {what} came as {}, which follows the pen all through the stroke.", what.replace("initial ", "")));
                }
            }
        }
    }
    jitter
}

fn map_preset(preset: &DescObject, tips: &mut Tips, index: usize) -> R<ImportedBrush> {
    let mut b = Build { dab: Map::new(), routes: vec![], dropped: vec![], changed: vec![] };
    b.dab.insert("aliased".into(), json!(false));
    let p = Some(preset);
    let name = match get_str(p, "Nm  ") {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => format!("Brush {}", index + 1),
    };
    let Some(shape) = get_obj(p, "Brsh") else { return problem("It has no tip.") };
    let diameter = get_num(Some(shape), "Dmtr").unwrap_or(20.0);
    let spacing_on = get_bool(Some(shape), "Intr") != Some(false);
    let spacing = if spacing_on { pct(get_num(Some(shape), "Spcn"), 25.0) } else { 0.25 };
    b.dab.insert("spacing".into(), json!(spacing));
    if !spacing_on {
        b.changed.push("Its spacing was set to follow the stroke automatically; it came at 25%.".into());
    }
    b.dab.insert("roundness".into(), json!(pct(get_num(Some(shape), "Rndn"), 100.0)));
    // Photoshop's angle turns counter-clockwise on screen (checked in Photoshop 2026), Frameling's clockwise.
    b.dab.insert("angle".into(), json!(-get_num(Some(shape), "Angl").unwrap_or(0.0)));
    let mut size = diameter;
    match shape.kind.as_str() {
        "computedBrush" => {
            b.dab.insert("tip".into(), json!("round"));
            b.dab.insert("hardness".into(), json!(pct(get_num(Some(shape), "Hrdn"), 100.0)));
        }
        "sampledBrush" => {
            let id = get_str(Some(shape), "sampledData").unwrap_or("");
            let (t, w, h) = tips.get(id, get_bool(Some(shape), "flipX") == Some(true), get_bool(Some(shape), "flipY") == Some(true))?;
            b.dab.insert("tip".into(), json!("picture"));
            b.dab.insert("picture".into(), stamp_json(&t.stamp));
            // Photoshop's diameter is across the whole picture, empty margin and all; the stamp has its margin trimmed.
            size = diameter * (t.size / w.max(h) as f64);
            if t.shrunk {
                b.changed.push(shrunk_tip_note(w, h, t.stamp.w, t.stamp.h));
            }
        }
        "dBrush" => {
            b.dab.insert("tip".into(), json!("round"));
            b.dab.insert("hardness".into(), json!(1));
            b.dropped.push("Its bristle tip (a brush with real bristles). It came as a plain round tip.".into());
        }
        "dTips" => {
            b.dab.insert("tip".into(), json!("round"));
            b.dab.insert("hardness".into(), json!(0.5));
            b.dropped.push("Its erodible or airbrush tip (it wears down as you paint). It came as a soft round tip.".into());
        }
        other => return problem(format!("Its tip is a kind Frameling does not know (\"{}\").", other.chars().take(20).collect::<String>())),
    }
    b.dab.insert("size".into(), json!(size));
    let px = 1f64.max(size) * spacing;

    if get_bool(p, "useTipDynamics") == Some(true) {
        let jitter = dynamics(&mut b, get_obj(p, "szVr"), "size", "Size", px, get_num(p, "minimumDiameter"));
        if jitter > 0.0 {
            b.dab.insert("sizeJitter".into(), json!(jitter));
        }
        let aj = get_obj(p, "angleDynamics");
        let angle_jitter = pct(get_num(aj, "jitter"), 0.0).clamp(0.0, 1.0);
        if angle_jitter > 0.0 {
            b.dab.insert("angleJitter".into(), json!(angle_jitter));
        }
        let code = get_num(aj, "bVTy");
        let (from, _) = control_of(code);
        if code.is_some_and(|c| c != 0.0) {
            if from == Some("direction") {
                b.dab.insert("follow".into(), json!(true));
                if code == Some(5.0) {
                    b.changed.push("Angle control by initial direction came as turning with the line all through the stroke.".into());
                }
            } else {
                dynamics(&mut b, aj, "angle", "Angle", px, None);
            }
        }
        let rd = get_obj(p, "roundnessDynamics");
        if pct(get_num(rd, "jitter"), 0.0) > 0.0 || get_num(rd, "bVTy").is_some_and(|c| c != 0.0) {
            b.dropped.push("Its roundness jitter and roundness control. The tip keeps one roundness.".into());
        }
        if get_bool(p, "flipX") == Some(true) || get_bool(p, "flipY") == Some(true) {
            b.dropped.push("Its Flip X and Flip Y jitter. The tip is not flipped at random.".into());
        }
    }
    if get_bool(p, "useScatter") == Some(true) {
        let sd = get_obj(p, "scatterDynamics");
        let j = pct(get_num(sd, "jitter"), 0.0);
        if j > 0.0 {
            b.dab.insert("scatter".into(), json!(j));
        }
        if j > 2.0 {
            b.changed.push(format!("Its scatter of {}% was held to 200%.", round_i(j * 100.0)));
        }
        if get_num(sd, "bVTy").is_some_and(|c| c != 0.0) {
            b.dropped.push("Its scatter control by a pen setting. The scatter is the same all the way.".into());
        }
        let count = get_num(p, "Cnt ").unwrap_or(1.0);
        if count > 1.0 {
            b.dropped.push(format!("Its count of {} (several dabs at each spot). It paints one.", round_i(count)));
        }
        let cd = get_obj(p, "countDynamics");
        if pct(get_num(cd, "jitter"), 0.0) > 0.0 || get_num(cd, "bVTy").is_some_and(|c| c != 0.0) {
            b.dropped.push("Its count jitter.".into());
        }
    }
    if get_bool(p, "usePaintDynamics") == Some(true) {
        // Opacity and flow dynamics both thin the paint of one dab: here that is flow.
        for (key, label) in [("opVr", "Opacity"), ("prVr", "Flow")] {
            let g = get_obj(p, key);
            let j = dynamics(&mut b, g, "flow", label, px, None);
            if j > 0.0 {
                b.routes.push(Route { from: "random", to: "flow", amount: j, invert: false, curve: None, power: 1.0 });
            }
            if key == "opVr" && (j > 0.0 || get_num(g, "bVTy").is_some_and(|c| c != 0.0)) {
                b.changed.push("Its opacity dynamics came as flow dynamics (the paint thins per dab instead of per stroke).".into());
            }
        }
        let mj = dynamics(&mut b, get_obj(p, "mxVr"), "mix", "Mix", px, None);
        if mj > 0.0 {
            b.routes.push(Route { from: "random", to: "mix", amount: mj, invert: false, curve: None, power: 1.0 });
        }
        let wt = get_obj(p, "wtVr");
        if pct(get_num(wt, "jitter"), 0.0) > 0.0 || get_num(wt, "bVTy").is_some_and(|c| c != 0.0) {
            b.dropped.push("Its wetness jitter and control.".into());
        }
    }
    if get_bool(p, "useTexture") == Some(true) {
        let depth = pct(get_num(p, "textureDepth"), 100.0);
        let scale = 8f64.min(1f64.max(js_round(pct(get_num(p, "textureScale"), 100.0) * 2.0)));
        b.dab.insert("grain".into(), json!({ "depth": depth, "scale": scale, "moving": get_bool(p, "TxtC") == Some(true) }));
        let n = pattern_name(preset);
        b.changed.push(format!("Its texture{} came as your sheet's paper at the same depth. Texture pictures are not kept.", if n.is_empty() { String::new() } else { format!(" \"{n}\"") }));
    }
    if get_bool(get_obj(p, "dualBrush"), "useDualBrush") == Some(true) {
        let d = get_obj(p, "dualBrush");
        let dtip = get_obj(d, "Brsh");
        let count = get_num(d, "Cnt ").unwrap_or(1.0);
        let code = get_enum(d, "BlnM").unwrap_or("Mltp");
        let burn = blend_word(code).unwrap_or("its");
        if dtip.map(|t| t.kind.as_str()) != Some("sampledBrush") {
            // A plain round second tip stamped along the line is nearly the line again: a field of dots would make something up.
            b.dropped.push(format!("Its dual brush (a plain round second tip with a {burn} blend). Frameling's dual brush is a field of dots, which would look nothing like it."));
        } else {
            // A textured second tip: dots no bigger than a quarter of the brush, so the paint keeps its shape and gets the texture.
            let d_size = 64f64.min(1f64.max(js_round(get_num(dtip, "Dmtr").unwrap_or(6.0).min(1f64.max(size / 4.0)))));
            b.dab.insert("dual".into(), json!({ "tip": "round", "size": d_size, "density": 1f64.min(0.6 + 0.1 * (count - 1.0)), "cut": code == "Sbtr" || code == "subtract" }));
            b.dropped.push(format!("Its dual brush's own tip picture, spacing, scatter and {burn} blend."));
            b.changed.push(format!("Its dual brush came as a field of round dots about {} pixels wide, which lets the paint through in a similar texture.", d_size as i64));
        }
    }
    if get_bool(p, "useColorDynamics") == Some(true) {
        b.dropped.push("Its colour dynamics (foreground and background, hue, saturation and brightness jitter). The brush paints in one colour.".into());
    }
    if get_bool(p, "Wtdg") == Some(true) {
        b.dropped.push("Its wet edges.".into());
    }
    if get_bool(p, "Nose") == Some(true) {
        b.dropped.push("Its noise.".into());
    }
    if get_bool(p, "Rpt ") == Some(true) {
        b.dropped.push("Its build-up (it keeps painting while held still). Frameling paints only as you move.".into());
    }
    if get_bool(p, "useBrushPose") == Some(true) {
        b.dropped.push("Its brush pose (tilt and pressure that change where the tip points).".into());
    }
    if get_bool(get_obj(p, "brushGroup"), "useBrushGroup") == Some(true) {
        b.dropped.push("Its brush group (a brush made of several tips).".into());
    }
    if let Some(tool) = get_obj(p, "toolOptions")
        && get_bool(Some(tool), "brushPreset") == Some(true)
    {
        if let Some(flow) = get_num(Some(tool), "flow") {
            b.dab.insert("flow".into(), json!(flow / 100.0));
        }
        if let Some(opacity) = get_num(Some(tool), "Opct") {
            b.dab.insert("opacity".into(), json!(opacity / 100.0));
        }
        let sm = get_num(Some(tool), "smoothingValue");
        if get_bool(Some(tool), "smoothing") == Some(true)
            && let Some(sm) = sm.filter(|s| *s > 0.0)
        {
            b.dropped.push(format!("Its smoothing of {}%. Frameling's own smoothing is in the Pen settings.", round_i(sm)));
        }
    }
    b.dab.insert("dynamics".into(), Value::Array(b.routes.iter().map(Route::json).collect()));
    let fade = b.dab.get("fadeLength").and_then(Value::as_f64);
    let dab = clean(Value::Object(std::mem::take(&mut b.dab)));
    if dab["size"].as_f64() != Some(js_round(size)) && size > 300.0 {
        b.changed.push("It was wider than a pixel brush can be, so it came at the widest, 300 pixels.".into());
    }
    if let Some(f) = fade.filter(|f| *f < 10.0 || *f > 2000.0) {
        let _ = f;
        b.changed.push(format!("Its fade length was held to {} pixels.", dab["fadeLength"].as_f64().unwrap_or(0.0) as i64));
    }
    Ok(ImportedBrush { name, dab, dropped: b.dropped, changed: b.changed })
}

// ---------------------------------------------------------------- legacy (version 1 and 2)

fn read_legacy(r: &mut Reader, version: u16, file_name: &str) -> R<ImportResult> {
    let count = r.u16()? as usize;
    let mut brushes: Vec<ImportedBrush> = Vec::new();
    let mut notes = Vec::new();
    let mut skipped = 0usize;
    let mut i = 0;
    while i < count && brushes.len() < MAX_BRUSHES_PER_FILE {
        let kind = r.u16()?;
        let len = r.u32()? as usize;
        let mut body = Reader::new(r.take(len)?, 0, "Photoshop brush");
        let one = (|| -> R<Option<ImportedBrush>> {
            if kind == 1 {
                // Computed: a round brush from numbers.
                body.skip(4)?;
                let spacing = body.u16()? as f64;
                let diameter = body.u16()?;
                let roundness = body.u16()? as f64;
                let angle = body.i16()? as f64;
                let hardness = body.u16()? as f64;
                let dab = clean(json!({ "tip": "round", "size": diameter, "hardness": hardness / 100.0, "roundness": roundness / 100.0, "angle": -angle, "spacing": spacing / 100.0, "aliased": false }));
                Ok(Some(ImportedBrush { name: format!("Round {diameter}"), dab, dropped: vec![], changed: vec![] }))
            } else if kind == 2 {
                body.skip(4)?;
                let spacing = body.u16()? as f64;
                let mut name = String::new();
                if version == 2 {
                    let n = body.u32()? as usize;
                    if n * 2 > body.left() {
                        return problem("A name runs off the end.");
                    }
                    let units: Vec<u16> = (0..n).map(|_| body.u16()).collect::<R<_>>()?;
                    name = text_of(String::from_utf16_lossy(&units).as_bytes());
                }
                body.skip(1)?;
                body.skip(8)?;
                let top = body.i32()? as i64;
                let left = body.i32()? as i64;
                let bottom = body.i32()? as i64;
                let right = body.i32()? as i64;
                let depth = body.u16()?;
                let compression = body.u8()?;
                let s = read_tip_pixels(&mut body, right - left, bottom - top, depth, compression)?;
                let mut read = |x: usize, y: usize, out: &mut [f64; 4]| *out = [0.0, 0.0, 0.0, s.alpha[y * s.w + x] as f64];
                let tip = tip_from_default(s.w, s.h, &mut read, false)?;
                let mut changed = Vec::new();
                if tip.shrunk {
                    changed.push(shrunk_tip_note(s.w, s.h, tip.stamp.w, tip.stamp.h));
                }
                let dab = clean(json!({ "tip": "picture", "picture": stamp_json(&tip.stamp), "size": tip.size, "spacing": spacing / 100.0, "aliased": false }));
                Ok(Some(ImportedBrush { name: if name.is_empty() { format!("Brush {}", i + 1) } else { name }, dab, dropped: vec![], changed }))
            } else {
                Ok(None)
            }
        })();
        match one {
            Ok(Some(b)) => brushes.push(b),
            Ok(None) | Err(_) => skipped += 1,
        }
        i += 1;
    }
    if skipped > 0 {
        notes.push(format!("{} in the set could not be read and {} left out.", plural(skipped, "brush", "brushes"), if skipped == 1 { "was" } else { "were" }));
    }
    if brushes.is_empty() {
        return problem("There is no brush in that Photoshop file Frameling can read.");
    }
    Ok(ImportResult::Ok { format: Format::Abr, set_name: file_name.to_string(), brushes, notes })
}

// ---------------------------------------------------------------- modern (version 6 and later)

pub fn read_abr_file(bytes: &[u8], file_name: &str) -> R<ImportResult> {
    let mut r = Reader::new(bytes, 0, "Photoshop brush set");
    let version = r.u16()?;
    if version == 1 || version == 2 {
        return read_legacy(&mut r, version, file_name);
    }
    if ![6, 7, 9, 10].contains(&version) {
        return problem(format!("That Photoshop brush set is version {version}, which Frameling does not know how to read."));
    }
    let sub = r.u16()?;
    if sub != 1 && sub != 2 {
        return problem(format!("That Photoshop brush set has a sub-version ({sub}) Frameling does not know how to read."));
    }
    let mut samples = Samples::default();
    let mut descs: Vec<DescObject> = Vec::new();
    let mut saw_desc = false;
    while r.left() >= 12 {
        let sig = r.tag()?;
        let key = r.tag()?;
        let len = r.u32()? as usize;
        if sig != "8BIM" {
            return problem("That Photoshop brush set has a damaged section, so it is probably damaged or only partly downloaded.");
        }
        // A section that runs past the end of the file is a download that stopped: keep what is there.
        let body = r.take(len.min(r.left()))?;
        r.skip(((4 - (len % 4)) % 4).min(r.left()))?;
        if key == "samp" {
            samples = lazy_samples(body, sub);
        } else if key == "desc" {
            saw_desc = true;
            let mut d = Reader::new(body, 0, "Photoshop brush set");
            d.u32()?;
            descs.push(read_descriptor(&mut d)?);
        }
    }
    let ids = samples.order.clone();
    let mut tips = Tips { cache: HashMap::new(), samples };
    let mut brushes: Vec<ImportedBrush> = Vec::new();
    let mut notes = Vec::new();
    let mut skipped = 0usize;
    let mut failed: Vec<String> = Vec::new();
    let mut n = 0usize;
    for d in &descs {
        let list = get_list(Some(d), "Brsh").cloned().unwrap_or_default();
        for item in &list {
            if brushes.len() >= MAX_BRUSHES_PER_FILE {
                break;
            }
            n += 1;
            let DescValue::Obj(item) = item else {
                skipped += 1;
                continue;
            };
            match map_preset(item, &mut tips, n - 1) {
                Ok(b) => brushes.push(b),
                Err(e) => {
                    skipped += 1;
                    if failed.len() < 3 {
                        let nm: String = get_str(Some(item), "Nm  ").map(str::to_string).unwrap_or_else(|| format!("Brush {n}")).chars().take(30).collect();
                        failed.push(format!("\"{nm}\": {}", e.0));
                    }
                }
            }
        }
    }
    if !saw_desc {
        // An older version 6 file with the pictures and nothing else: one brush for each picture.
        let mut i = 0;
        for id in &ids {
            if brushes.len() >= MAX_BRUSHES_PER_FILE {
                break;
            }
            i += 1;
            match tips.get(id, false, false) {
                Ok((t, w, h)) => {
                    let dab = clean(json!({ "tip": "picture", "picture": stamp_json(&t.stamp), "size": t.size, "aliased": false }));
                    let changed = if t.shrunk { vec![format!("Its tip picture was shrunk from {w} by {h} pixels to fit.")] } else { vec![] };
                    brushes.push(ImportedBrush { name: format!("Brush {i}"), dab, dropped: vec![], changed });
                }
                Err(_) => skipped += 1,
            }
        }
    }
    if skipped > 0 {
        notes.push(format!(
            "{} in the set could not be read and {} left out{}.",
            plural(skipped, "brush", "brushes"),
            if skipped == 1 { "was" } else { "were" },
            if failed.is_empty() { String::new() } else { format!(" ({})", failed.join(" ")) }
        ));
    }
    if brushes.is_empty() {
        return problem(if skipped > 0 {
            format!("None of the brushes in that Photoshop file could be read.{}", if failed.is_empty() { String::new() } else { format!(" {}", failed[0]) })
        } else {
            "There are no brushes in that Photoshop file.".to_string()
        });
    }
    Ok(ImportResult::Ok { format: Format::Abr, set_name: file_name.to_string(), brushes, notes })
}

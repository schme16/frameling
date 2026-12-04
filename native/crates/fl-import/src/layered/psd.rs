//! A Photoshop (.psd) reader (`src/import/layered/psd.ts`): the layers of an 8 or 16 bit RGB or grey file, with their names, order, opacity,
//! blend mode, visibility, clipping, groups and layer masks. Smart objects, shape layers and the like come in as the pictures they show;
//! adjustment layers and layer styles can't, and are counted and said. Bytes in, layers out.
//!
//! Text layers come in as editable words (`psdtype`, `psdtext`, `psdfonts`) unless they are warped, vertical, on a path or masked, when
//! they stay the picture of their words and the reason is said.

use super::model::*;
use super::psdtext::{TextBase, TextLoss, picture_reason, text_node_from};
use super::psdtype::parse_type_block;
use crate::common::{Problem, Res, round};
use flate2::read::ZlibDecoder;
use std::io::Read;

const MAX_LAYER_PIXELS: i64 = 100_000_000;

const BLEND: [(&str, &str); 20] = [
    ("norm", "normal"), ("pass", "normal"), ("mul ", "multiply"), ("scrn", "screen"), ("over", "overlay"), ("dark", "darken"), ("lite", "lighten"),
    ("div ", "color-dodge"), ("idiv", "color-burn"), ("hLit", "hard-light"), ("sLit", "soft-light"), ("diff", "difference"), ("smud", "exclusion"),
    ("hue ", "hue"), ("sat ", "saturation"), ("colr", "color"), ("lum ", "luminosity"), ("lddg", "linear-dodge"), ("fsub", "subtract"), ("fdiv", "divide"),
];
/// Blend modes Photoshop has that Frameling doesn't, by their names.
const NO_BLEND: [(&str, &str); 8] = [("diss", "dissolve"), ("lbrn", "linear burn"), ("dkCl", "darker colour"), ("lgCl", "lighter colour"), ("vLit", "vivid light"), ("lLit", "linear light"), ("pLit", "pin light"), ("hMix", "hard mix")];
/// Layers that change the ones under them and hold no picture of their own.
const ADJUST: [&str; 18] = ["brit", "levl", "curv", "expA", "vibA", "hue ", "hue2", "selc", "mixr", "grdm", "phfl", "blwh", "thrs", "nvrt", "post", "clrL", "blnc", "CgEd"];
const FILL: [&str; 3] = ["SoCo", "GdFl", "PtFl"];
const SMART: [&str; 3] = ["SoLd", "PlLd", "plLd"];
const STYLES: [&str; 3] = ["lrFX", "lfx2", "lmfx"];
const TEXT: [&str; 2] = ["tySh", "TySh"];
const VECTOR: [&str; 2] = ["vmsk", "vsms"];

fn short() -> Problem {
    Problem::new("That Photoshop file ends too early: it is cut short or damaged.")
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn need(&self, n: usize) -> Res<()> {
        if self.pos.checked_add(n).is_none_or(|e| e > self.b.len()) { Err(short()) } else { Ok(()) }
    }
    fn u8(&mut self) -> Res<u8> {
        self.need(1)?;
        self.pos += 1;
        Ok(self.b[self.pos - 1])
    }
    fn u16(&mut self) -> Res<u16> {
        self.need(2)?;
        self.pos += 2;
        Ok(u16::from_be_bytes([self.b[self.pos - 2], self.b[self.pos - 1]]))
    }
    fn i16(&mut self) -> Res<i16> {
        Ok(self.u16()? as i16)
    }
    fn u32(&mut self) -> Res<u32> {
        self.need(4)?;
        self.pos += 4;
        Ok(u32::from_be_bytes(self.b[self.pos - 4..self.pos].try_into().unwrap()))
    }
    fn i32(&mut self) -> Res<i32> {
        Ok(self.u32()? as i32)
    }
    fn tag(&mut self) -> Res<String> {
        self.need(4)?;
        self.pos += 4;
        Ok(self.b[self.pos - 4..self.pos].iter().map(|c| *c as char).collect())
    }
    fn skip(&mut self, n: usize) -> Res<()> {
        self.need(n)?;
        self.pos += n;
        Ok(())
    }
    fn bytes(&mut self, n: usize) -> Res<&'a [u8]> {
        self.need(n)?;
        self.pos += n;
        Ok(&self.b[self.pos - n..self.pos])
    }
}

struct Chan {
    id: i16,
    length: u32,
}

struct MaskInfo {
    top: i32,
    left: i32,
    bottom: i32,
    right: i32,
    def: u8,
    disabled: bool,
    invert: bool,
}

struct Data<'a> {
    id: i16,
    compression: u16,
    bytes: &'a [u8],
}

struct Rec<'a> {
    top: i32,
    left: i32,
    bottom: i32,
    right: i32,
    chans: Vec<Chan>,
    blend: String,
    opacity: u8,
    clip: bool,
    hidden: bool,
    name: String,
    /// The section divider type: 1 open group, 2 closed group, 3 end of a group.
    section: u32,
    section_blend: Option<String>,
    keys: Vec<String>,
    mask: Option<MaskInfo>,
    fill_opacity: u8,
    /// The bytes of a type layer's `TySh` block.
    type_data: Option<Vec<u8>>,
    data: Vec<Data<'a>>,
}

/// One row of PackBits.
fn unpack_row(src: &[u8], at: usize, end: usize, out: &mut [u8], out_at: usize, row_bytes: usize) {
    let (mut o, mut i) = (0usize, at);
    while o < row_bytes && i < end {
        let n = src[i] as i8 as i32;
        i += 1;
        if n >= 0 {
            let c = ((n + 1) as usize).min(row_bytes - o).min(end - i);
            out[out_at + o..out_at + o + c].copy_from_slice(&src[i..i + c]);
            i += n as usize + 1;
            o += c;
        } else if n != -128 {
            let c = ((1 - n) as usize).min(row_bytes - o);
            let v = src.get(i).copied().unwrap_or(0);
            i += 1;
            out[out_at + o..out_at + o + c].fill(v);
            o += c;
        }
    }
}

fn cut_short() -> Problem {
    Problem::new("A layer's picture is cut short: the file is damaged.")
}

/// A channel's bytes as one plane of 8 bit values, width x height.
fn decode_plane(bytes: &[u8], compression: u16, w: usize, h: usize, depth: u16) -> Res<Vec<u8>> {
    let bpc = if depth == 16 { 2 } else { 1 };
    let row_bytes = w * bpc;
    if w == 0 || h == 0 {
        return Ok(Vec::new());
    }
    let mut raw: Vec<u8>;
    match compression {
        0 => {
            if bytes.len() < row_bytes * h {
                return Err(cut_short());
            }
            raw = bytes[..row_bytes * h].to_vec();
        }
        1 => {
            raw = vec![0u8; row_bytes * h];
            if bytes.len() < h * 2 {
                return Err(cut_short());
            }
            let mut at = h * 2;
            for y in 0..h {
                let n = u16::from_be_bytes([bytes[y * 2], bytes[y * 2 + 1]]) as usize;
                if at + n > bytes.len() {
                    return Err(cut_short());
                }
                unpack_row(bytes, at, at + n, &mut raw, y * row_bytes, row_bytes);
                at += n;
            }
        }
        2 | 3 => {
            raw = Vec::with_capacity(row_bytes * h);
            if ZlibDecoder::new(bytes).take((row_bytes * h) as u64).read_to_end(&mut raw).is_err() {
                return Err(Problem::new("A layer's picture is packed in a way that is damaged."));
            }
            raw.resize(row_bytes * h, 0);
            if compression == 3 {
                // Each value is stored as the difference from the one before it in its row.
                for y in 0..h {
                    let row = y * row_bytes;
                    if bpc == 1 {
                        for x in 1..w {
                            raw[row + x] = raw[row + x].wrapping_add(raw[row + x - 1]);
                        }
                    } else {
                        for x in 1..w {
                            let p = row + x * 2;
                            let sum = ((((raw[p] as u32) << 8) | raw[p + 1] as u32) + (((raw[p - 2] as u32) << 8) | raw[p - 1] as u32)) & 0xffff;
                            raw[p] = (sum >> 8) as u8;
                            raw[p + 1] = (sum & 255) as u8;
                        }
                    }
                }
            }
        }
        c => return Err(Problem(format!("A layer's picture uses a way of packing ({c}) that Frameling doesn't know."))),
    }
    if bpc == 1 {
        return Ok(raw);
    }
    // 16 bit: keep the top byte, rounded.
    Ok((0..w * h).map(|i| round((((raw[i * 2] as u32) << 8) | raw[i * 2 + 1] as u32) as f64 / 257.0).min(255.0) as u8).collect())
}

fn unicode_name(b: &[u8]) -> String {
    if b.len() < 4 {
        return String::new();
    }
    let count = (u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize).min((b.len() - 4) >> 1);
    let units: Vec<u16> = (0..count).map(|i| u16::from_be_bytes([b[4 + i * 2], b[5 + i * 2]])).collect();
    String::from_utf16_lossy(&units).trim_end_matches('\0').to_string()
}

fn read_record<'a>(r: &mut Reader<'a>) -> Res<Rec<'a>> {
    let top = r.i32()?;
    let left = r.i32()?;
    let bottom = r.i32()?;
    let right = r.i32()?;
    let nch = r.u16()?;
    if nch > 56 {
        return Err(Problem::new("A layer lists more channels than a Photoshop file can have: the file is damaged."));
    }
    let mut chans = Vec::new();
    for _ in 0..nch {
        chans.push(Chan { id: r.i16()?, length: r.u32()? });
    }
    if r.tag()? != "8BIM" {
        return Err(Problem::new("A layer record is not where it should be: the file is damaged."));
    }
    let blend = r.tag()?;
    let opacity = r.u8()?;
    let clipping = r.u8()?;
    let flags = r.u8()?;
    r.skip(1)?;
    let extra_len = r.u32()? as usize;
    let extra_end = r.pos + extra_len;
    if extra_end > r.b.len() {
        return Err(short());
    }
    // Layer mask.
    let mut mask = None;
    let mask_len = r.u32()? as usize;
    if mask_len >= 18 {
        let (t, l, bo, ri) = (r.i32()?, r.i32()?, r.i32()?, r.i32()?);
        let def = r.u8()?;
        let mflags = r.u8()?;
        mask = Some(MaskInfo { top: t, left: l, bottom: bo, right: ri, def, disabled: mflags & 2 != 0, invert: mflags & 4 != 0 });
        r.skip(mask_len - 18)?;
    } else {
        r.skip(mask_len)?;
    }
    // Blending ranges.
    let n = r.u32()? as usize;
    r.skip(n)?;
    // The old style name: a length byte and text, padded so the whole is a multiple of 4.
    let nl = r.u8()? as usize;
    let mut name: String = r.bytes(nl)?.iter().map(|c| *c as char).collect();
    r.skip((4 - ((nl + 1) % 4)) % 4)?;
    let mut keys: Vec<String> = Vec::new();
    let mut section = 0;
    let mut section_blend = None;
    let mut fill_opacity = 255;
    let mut type_data: Option<Vec<u8>> = None;
    while r.pos + 12 <= extra_end {
        let sig = r.tag()?;
        if sig != "8BIM" && sig != "8B64" {
            break;
        }
        let key = r.tag()?;
        let len = r.u32()? as usize;
        let end = r.pos + len;
        if end > extra_end {
            break;
        }
        if !keys.contains(&key) {
            keys.push(key.clone());
        }
        if key == "luni" {
            let u = unicode_name(r.bytes(len)?);
            if !u.is_empty() {
                name = u;
            }
        } else if key == "lsct" || key == "lsdk" {
            section = r.u32()?;
            if len >= 12 {
                r.tag()?;
                section_blend = Some(r.tag()?);
            }
        } else if key == "iOpa" {
            fill_opacity = r.u8()?;
        } else if TEXT.contains(&key.as_str()) {
            type_data = Some(r.bytes(len)?.to_vec());
        }
        r.pos = end;
        // Blocks are padded; the next one starts with a signature, so step over padding until one does.
        let mut k = 0;
        while k < 3 && r.pos + 4 <= extra_end && !(r.b[r.pos] == 0x38 && r.b[r.pos + 1] == 0x42) {
            r.pos += 1;
            k += 1;
        }
    }
    r.pos = extra_end;
    Ok(Rec { top, left, bottom, right, chans, blend, opacity, clip: clipping != 0, hidden: flags & 2 != 0, name, section, section_blend, keys, mask, fill_opacity, type_data, data: Vec::new() })
}

/// A layer's pixels on the canvas: the part that is inside the picture, with its layer mask applied.
fn layer_pixels(rec: &Rec, canvas_w: i64, canvas_h: i64, depth: u16) -> Res<Option<Raster>> {
    let w = rec.right as i64 - rec.left as i64;
    let h = rec.bottom as i64 - rec.top as i64;
    if w <= 0 || h <= 0 {
        return Ok(None);
    }
    let (wu, hu) = (w as usize, h as usize);
    let mut planes: Vec<(i16, Vec<u8>)> = Vec::new();
    for d in &rec.data {
        if d.id == -2 || d.id == -3 {
            continue;
        }
        let p = decode_plane(d.bytes, d.compression, wu, hu, depth)?;
        match planes.iter_mut().find(|q| q.0 == d.id) {
            Some(q) => q.1 = p,
            None => planes.push((d.id, p)),
        }
    }
    let plane = |id: i16| planes.iter().find(|p| p.0 == id).map(|p| &p.1);
    // The part of the layer that sits inside the picture.
    let x0 = (rec.left as i64).max(0);
    let y0 = (rec.top as i64).max(0);
    let x1 = canvas_w.min(rec.right as i64);
    let y1 = canvas_h.min(rec.bottom as i64);
    let (vw, vh) = (x1 - x0, y1 - y0);
    if vw <= 0 || vh <= 0 {
        return Ok(None);
    }
    let mut px = vec![0u8; (vw * vh * 4) as usize];
    let Some(rp) = plane(0) else { return Err(Problem(format!("The layer \"{}\" has no colour channels Frameling can read.", rec.name))) };
    let gp = plane(1).unwrap_or(rp);
    let bp = plane(2).unwrap_or(rp);
    let ap = plane(-1);
    // The mask, when there is one that is on.
    let m = rec.mask.as_ref().filter(|m| !m.disabled);
    let mdata = m.and_then(|_| rec.data.iter().find(|d| d.id == -2));
    let (mw, mh) = m.map(|m| (m.right as i64 - m.left as i64, m.bottom as i64 - m.top as i64)).unwrap_or((0, 0));
    let mplane = match (m, mdata) {
        (Some(_), Some(d)) if mw > 0 && mh > 0 => Some(decode_plane(d.bytes, d.compression, mw as usize, mh as usize, depth)?),
        _ => None,
    };
    for y in 0..vh {
        let ly = y + y0 - rec.top as i64;
        for x in 0..vw {
            let lx = x + x0 - rec.left as i64;
            let i = (ly * w + lx) as usize;
            let o = ((y * vw + x) * 4) as usize;
            px[o] = rp.get(i).copied().unwrap_or(0);
            px[o + 1] = gp.get(i).copied().unwrap_or(0);
            px[o + 2] = bp.get(i).copied().unwrap_or(0);
            let mut a = match ap {
                Some(p) => p.get(i).copied().unwrap_or(0) as f64,
                None => 255.0,
            };
            if let Some(m) = m {
                let mx = x + x0 - m.left as i64;
                let my = y + y0 - m.top as i64;
                let mut mv = match &mplane {
                    Some(p) if mx >= 0 && my >= 0 && mx < mw && my < mh => p.get((my * mw + mx) as usize).copied().unwrap_or(0) as f64,
                    _ => m.def as f64,
                };
                if m.invert {
                    mv = 255.0 - mv;
                }
                a = round(a * mv / 255.0);
            }
            px[o + 3] = a as u8;
        }
    }
    Ok(Some(Raster { name: rec.name.clone(), hidden: rec.hidden, locked: false, opacity: 1.0, blend: "normal".into(), clip: rec.clip, x: x0, y: y0, width: vw as usize, height: vh as usize, pixels: px }))
}

/// The picture of a file with no layers: its flattened image.
fn merged_image(r: &mut Reader, w: usize, h: usize, channels: usize, depth: u16) -> Res<Vec<u8>> {
    let compression = r.u16()?;
    let bpc = if depth == 16 { 2 } else { 1 };
    let mut planes: Vec<Vec<u8>> = Vec::new();
    let n = channels.min(4);
    if compression == 0 {
        for c in 0..channels {
            let bytes = r.bytes(w * h * bpc)?;
            if c < n {
                planes.push(decode_plane(bytes, 0, w, h, depth)?);
            }
        }
    } else if compression == 1 {
        let mut counts = Vec::new();
        for _ in 0..channels * h {
            counts.push(r.u16()? as usize);
        }
        for c in 0..channels {
            let rows = &counts[c * h..(c + 1) * h];
            let total: usize = rows.iter().sum();
            let data = r.bytes(total)?;
            if c >= n {
                continue;
            }
            // Rebuild the per-plane layout decode_plane expects: counts, then rows.
            let mut buf = vec![0u8; h * 2 + total];
            for (i, v) in rows.iter().enumerate() {
                buf[i * 2..i * 2 + 2].copy_from_slice(&(*v as u16).to_be_bytes());
            }
            buf[h * 2..].copy_from_slice(data);
            planes.push(decode_plane(&buf, 1, w, h, depth)?);
        }
    } else {
        return Err(Problem::new("The flattened picture in that file is packed in a way Frameling does not read."));
    }
    if planes.is_empty() {
        return Err(Problem::new("The flattened picture in that file has no colour channels."));
    }
    let mut px = vec![0u8; w * h * 4];
    for i in 0..w * h {
        let p = |k: usize| planes.get(k).unwrap_or(&planes[0]).get(i).copied().unwrap_or(0);
        px[i * 4] = p(0);
        px[i * 4 + 1] = p(1);
        px[i * 4 + 2] = p(2);
        px[i * 4 + 3] = if planes.len() >= 4 { planes[3].get(i).copied().unwrap_or(0) } else { 255 };
    }
    Ok(px)
}

pub fn is_psd(b: &[u8]) -> bool {
    b.len() > 26 && &b[0..4] == b"8BPS"
}

fn picture_sentence(why: &str, n: usize, names: &[String]) -> String {
    let layers = format!("{} ({})", plural(n, "text layer"), names_of(names, n));
    let pic = if n == 1 { "a picture" } else { "pictures" };
    let (it, they) = (if n == 1 { "it" } else { "they" }, if n == 1 { "is" } else { "are" });
    match why {
        "warped" => format!("{layers} {they} warped (bent into a shape), which Frameling text can't be, so {it} came in as {pic} of the words."),
        "vertical" => format!("{layers} {} top to bottom, which Frameling text can't, so {it} came in as {pic} of the words.", if n == 1 { "runs" } else { "run" }),
        "path" => format!("{layers} {} along a line or shape, which Frameling text can't, so {it} came in as {pic} of the words.", if n == 1 { "runs" } else { "run" }),
        "masked" => format!("{layers} {} a layer mask over {}, so {it} came in as {pic} of the words with the mask applied.", if n == 1 { "has" } else { "have" }, if n == 1 { "it" } else { "them" }),
        _ => format!("{layers} {} text settings Frameling couldn't read, so {it} came in as {pic} of the words.", if n == 1 { "has" } else { "have" }),
    }
}

/// What a type layer held that a Frameling text shape can't, counted by name.
fn note_text_loss(left: &mut Leftovers, loss: &TextLoss, name: &str) {
    let it = |n: usize| if n == 1 { "it" } else { "they" };
    if loss.mixed {
        left.add("text:mixed", move |n, names| format!("{} ({}) mixed more than one font, size or colour in the same words. Frameling text has one style, so {} use{} the style of the longest part throughout.", plural(n, "text layer"), names_of(names, n), it(n), if n == 1 { "s" } else { "" }), name);
    }
    if loss.underline {
        left.add("text:underline", |n, names| format!("Underlined words on {} ({}): Frameling text has no underline, so the line is missing.", plural(n, "text layer"), names_of(names, n)), name);
    }
    if loss.strike {
        left.add("text:strike", |n, names| format!("Struck-through words on {} ({}): Frameling text has no strikethrough, so the line is missing.", plural(n, "text layer"), names_of(names, n)), name);
    }
    if loss.small_caps {
        left.add("text:smallcaps", |n, names| format!("Small capitals on {} ({}) came in as ordinary letters.", plural(n, "text layer"), names_of(names, n)), name);
    }
    if loss.justify {
        left.add("text:justify", |n, names| format!("{} ({}) had both edges straight (justified) and came in left aligned.", plural(n, "text layer"), names_of(names, n)), name);
    }
    if loss.caps {
        left.add("text:caps", |n, names| format!("All capitals on {} ({}): the words were typed out in capitals, so they look the same, but the text itself is now capitals.", plural(n, "text layer"), names_of(names, n)), name);
    }
}

/// Reads a .psd. Gives a Problem in plain words when it can't.
pub fn read_psd(bytes: &[u8]) -> Res<LayeredFile> {
    if !is_psd(bytes) {
        return Err(Problem::new("That file isn't a Photoshop file: it doesn't start the way .psd files do."));
    }
    let mut r = Reader { b: bytes, pos: 0 };
    r.skip(4)?;
    let version = r.u16()?;
    if version == 2 {
        return Err(Problem::new("That is a Photoshop \"large document\" (.psb). Frameling reads .psd files: in Photoshop, save a copy as .psd, or flatten it down to a size .psd can hold."));
    }
    if version != 1 {
        return Err(Problem::new("That Photoshop file is a version Frameling does not know."));
    }
    r.skip(6)?;
    let channels = r.u16()? as usize;
    let height = r.u32()? as u64;
    let width = r.u32()? as u64;
    let depth = r.u16()?;
    let mode = r.u16()?;
    if width < 1 || height < 1 {
        return Err(Problem::new("That Photoshop file has no size: it is damaged."));
    }
    if width > MAX_CANVAS_SIDE || height > MAX_CANVAS_SIDE || width * height > MAX_CANVAS_PIXELS {
        return Err(Problem(format!(
            "That picture is {width} x {height}, which is bigger than Frameling can hold (up to {MAX_CANVAS_SIDE} across and {} million pixels). Make it smaller in Photoshop first.",
            round(MAX_CANVAS_PIXELS as f64 / 1e6)
        )));
    }
    if depth != 8 && depth != 16 {
        return Err(Problem(format!(
            "That Photoshop file uses {depth} bits per colour ({}). Frameling reads 8 and 16 bit files: in Photoshop use Image > Mode > 8 Bits/Channel, then save again.",
            if depth == 32 { "32-bit floating point" } else if depth == 1 { "black and white only" } else { "an unusual depth" }
        )));
    }
    if mode != 1 && mode != 3 {
        let name = match mode {
            0 => "black and white (bitmap)",
            2 => "indexed colour",
            4 => "CMYK",
            7 => "multichannel",
            8 => "duotone",
            9 => "Lab",
            _ => "a colour mode",
        };
        return Err(Problem(format!("That Photoshop file is in {name} colour. Frameling reads RGB and grey files: in Photoshop use Image > Mode > RGB Color, then save again.")));
    }
    let n = r.u32()? as usize; // colour mode data
    r.skip(n)?;
    let n = r.u32()? as usize; // image resources
    r.skip(n)?;
    let info_len = r.u32()? as usize;
    let info_end = r.pos + info_len;
    if info_end > bytes.len() {
        return Err(short());
    }

    let mut left = Leftovers::default();
    let mut info: Vec<String> = Vec::new();
    let mut recs: Vec<Rec> = Vec::new();
    let sec_start = r.pos;
    let layer_info_len = if info_len > 0 { r.u32()? as usize } else { 0 };
    let mut found = false;
    fn read_layers<'a>(r: &mut Reader<'a>, len: usize, recs: &mut Vec<Rec<'a>>, found: &mut bool) -> Res<()> {
        let start = r.pos;
        let count = (r.i16()? as i32).unsigned_abs() as usize;
        if count > 10000 {
            return Err(Problem::new("That file says it has more than 10,000 layers: it is damaged."));
        }
        let mut list = Vec::new();
        for _ in 0..count {
            list.push(read_record(r)?);
        }
        for rec in list.iter_mut() {
            for i in 0..rec.chans.len() {
                let compression = r.u16()?;
                let n = (rec.chans[i].length as usize).saturating_sub(2);
                let data = r.bytes(n)?;
                rec.data.push(Data { id: rec.chans[i].id, compression, bytes: data });
            }
        }
        *recs = list;
        *found = true;
        r.pos = start + len;
        Ok(())
    }
    if layer_info_len > 0 {
        if r.pos + layer_info_len > info_end {
            return Err(short());
        }
        read_layers(&mut r, layer_info_len, &mut recs, &mut found)?;
    } else if info_len > 0 {
        // 16 and 32 bit files keep their layers in a tagged block after an empty layer section.
        r.pos = sec_start + 4;
        let gl = if r.pos + 4 <= info_end { r.u32()? as usize } else { 0 };
        r.skip(gl.min(info_end.saturating_sub(r.pos)))?;
        while !found && r.pos + 12 <= info_end {
            let sig = r.tag()?;
            if sig != "8BIM" && sig != "8B64" {
                break;
            }
            let key = r.tag()?;
            let len = r.u32()? as usize;
            let end = r.pos + len;
            if end > info_end {
                break;
            }
            if key == "Lr16" || key == "Layr" {
                read_layers(&mut r, len, &mut recs, &mut found)?;
            }
            r.pos = end + if len % 4 != 0 { 4 - len % 4 } else { 0 };
        }
    }
    r.pos = info_end;

    let mut stack: Vec<Vec<Node>> = vec![Vec::new()];
    let blend_of = |left: &mut Leftovers, key: &str, name: &str| -> String {
        if let Some((_, b)) = BLEND.iter().find(|(k, _)| *k == key) {
            return b.to_string();
        }
        if let Some((_, nb)) = NO_BLEND.iter().find(|(k, _)| *k == key) {
            let nb = nb.to_string();
            left.add(&format!("blend:{key}"), move |n, names| format!("{} ({}) used the blend mode \"{nb}\", which Frameling doesn't have: they came in as normal.", plural(n, "layer"), names_of(names, n)), name);
        }
        "normal".to_string()
    };
    let styles_note = |left: &mut Leftovers, name: &str| {
        left.add("styles", |n, names| format!("Layer styles (shadows, glows, strokes and the like) on {} ({}).", plural(n, "layer"), names_of(names, n)), name);
    };

    let (cw, ch) = (width as i64, height as i64);
    for rec in &recs {
        if rec.section == 3 {
            stack.push(Vec::new());
            continue;
        }
        if rec.section == 1 || rec.section == 2 {
            let children = if stack.len() > 1 { stack.pop().unwrap() } else { Vec::new() };
            let blend = blend_of(&mut left, rec.section_blend.as_deref().unwrap_or(&rec.blend), &rec.name);
            let g = Group { name: rec.name.clone(), hidden: rec.hidden, opacity: rec.opacity as f64 / 255.0, blend, children };
            stack.last_mut().unwrap().push(Node::Group(g));
            if rec.mask.as_ref().is_some_and(|m| !m.disabled) && rec.chans.iter().any(|c| c.id == -2) {
                left.add("foldermask", |n, names| format!("A layer mask on {} ({}) was not applied: Frameling folders can't hold a mask, so everything inside shows in full.", plural(n, "folder"), names_of(names, n)), &rec.name);
            }
            if rec.keys.iter().any(|k| STYLES.contains(&k.as_str())) {
                styles_note(&mut left, &rec.name);
            }
            continue;
        }
        let has = |set: &[&str]| rec.keys.iter().any(|k| set.contains(&k.as_str()));
        if has(&ADJUST) {
            left.add("adjust", |n, names| format!("{} ({}): levels, curves, colour changes and the like that act on the layers under them.", plural(n, "adjustment layer"), names_of(names, n)), &rec.name);
            continue;
        }
        let area = (rec.right as i64 - rec.left as i64).max(0) * (rec.bottom as i64 - rec.top as i64).max(0);
        if has(&FILL) && area == 0 {
            left.add("fill", |n, names| format!("{} ({}): a solid colour, gradient or pattern that fills the whole picture.", plural(n, "fill layer"), names_of(names, n)), &rec.name);
            continue;
        }
        if area > MAX_LAYER_PIXELS {
            left.add("huge", |n, names| format!("{} ({}) far too big to hold.", plural(n, "layer"), names_of(names, n)), &rec.name);
            continue;
        }
        // A type layer comes in as words when it can; otherwise as the picture of them, and the reason is said.
        let opacity = (rec.opacity as f64 / 255.0) * (rec.fill_opacity as f64 / 255.0);
        let mut text_node: Option<TextNode> = None;
        if has(&TEXT) {
            let t = rec.type_data.as_deref().and_then(parse_type_block);
            let masked = rec.mask.as_ref().is_some_and(|m| !m.disabled);
            let why = if t.is_none() { Some("unread") } else { picture_reason(t.as_ref().unwrap()).or(if masked { Some("masked") } else { None }) };
            match (&t, why) {
                (Some(t), None) => {
                    let blend = blend_of(&mut left, &rec.blend, &rec.name);
                    let (node, loss) = text_node_from(t, TextBase { name: rec.name.clone(), hidden: rec.hidden, opacity, blend, clip: rec.clip });
                    note_text_loss(&mut left, &loss, &rec.name);
                    text_node = Some(node);
                }
                (_, why) => {
                    let why = why.unwrap_or("unread");
                    left.add(&format!("text:{why}"), move |n, names| picture_sentence(why, n, names), &rec.name);
                }
            }
        }
        let node = if let Some(t) = text_node {
            Node::Text(t)
        } else {
            let mut node = layer_pixels(rec, cw, ch, depth)?;
            let mut raster = node.take().unwrap_or(Raster { name: rec.name.clone(), hidden: rec.hidden, locked: false, opacity: 1.0, blend: "normal".into(), clip: rec.clip, x: 0, y: 0, width: 0, height: 0, pixels: Vec::new() });
            raster.opacity = opacity;
            raster.blend = blend_of(&mut left, &rec.blend, &rec.name);
            Node::Layer(raster)
        };
        if has(&SMART) {
            left.add("smart", |n, names| format!("{} ({}) came in as {} of what {} show{}, not as something you can open and edit.", plural(n, "smart object"), names_of(names, n), if n == 1 { "a picture" } else { "pictures" }, if n == 1 { "it" } else { "they" }, if n == 1 { "s" } else { "" }), &rec.name);
        }
        if has(&VECTOR) {
            left.add("vector", |n, names| format!("{} or vector mask ({}) came in as the pixels {} draw{}, not as {}.", plural(n, "shape layer"), names_of(names, n), if n == 1 { "it" } else { "they" }, if n == 1 { "s" } else { "" }, if n == 1 { "an editable shape" } else { "editable shapes" }), &rec.name);
        }
        if has(&STYLES) {
            styles_note(&mut left, &rec.name);
        }
        stack.last_mut().unwrap().push(node);
    }
    while stack.len() > 1 {
        let children = stack.pop().unwrap();
        stack.last_mut().unwrap().push(Node::Group(Group { name: "Group".into(), hidden: false, opacity: 1.0, blend: "normal".into(), children }));
    }
    let mut nodes = stack.pop().unwrap();

    // A file with no layers is one flat picture.
    if recs.is_empty() {
        let px = merged_image(&mut r, width as usize, height as usize, channels, depth)?;
        nodes.push(Node::Layer(Raster { name: "Background".into(), hidden: false, locked: false, opacity: 1.0, blend: "normal".into(), clip: false, x: 0, y: 0, width: width as usize, height: height as usize, pixels: px }));
        info.push("The file has no layers, only one flattened picture, so it came in as a single layer.".into());
    }
    if mode == 1 {
        info.push("The file is in greyscale, so the layers came in as grey pictures.".into());
    }
    Ok(LayeredFile { format: "psd", width: width as usize, height: height as usize, nodes, left: left.sentences(), info })
}

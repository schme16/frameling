//! Reads an Aseprite file (`.aseprite` / `.ase`) into plain data, following the official spec (`src/aseprite/parse.ts`).
//! Bytes in, structs out. Pixels stay in the file's own format (RGBA, grayscale or indexed); [`image_rgba`] turns one cel into RGBA.
//! Every cel's picture stays packed in the file's bytes until it is asked for, so a big file never holds every picture unpacked.

use crate::common::{Problem, Res};
use fl_format::load::js::n;
use flate2::read::ZlibDecoder;
use serde_json::{Map, Value, json};
use std::io::Read;

pub const LAYER_NORMAL: u32 = 0;
pub const LAYER_GROUP: u32 = 1;
pub const LAYER_TILEMAP: u32 = 2;
pub const CEL_RAW: u32 = 0;
pub const CEL_LINKED: u32 = 1;
pub const CEL_IMAGE: u32 = 2;
pub const CEL_TILEMAP: u32 = 3;

/// Far beyond any real sprite; stops a made-up size from asking for gigabytes.
const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024 * 1024;

fn problem(s: &str) -> Problem {
    Problem::new(s)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    Indexed,
    Gray,
    Rgba,
}

impl Depth {
    pub fn bits(self) -> u32 {
        match self {
            Depth::Indexed => 8,
            Depth::Gray => 16,
            Depth::Rgba => 32,
        }
    }
    fn bytes(self) -> usize {
        match self {
            Depth::Indexed => 1,
            Depth::Gray => 2,
            Depth::Rgba => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AseColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// The pieces of a user data chunk that have something in them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserData {
    pub text: Option<String>,
    pub color: Option<[u8; 4]>,
    pub props: Option<Map<String, Value>>,
}

impl UserData {
    fn has_data(&self) -> bool {
        self.text.is_some() || self.color.is_some() || self.props.as_ref().is_some_and(|p| !p.is_empty())
    }
    /// As the document's notes hold it (`JSON.stringify` of the TS object).
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        if let Some(t) = &self.text {
            o.insert("text".into(), json!(t));
        }
        if let Some(c) = self.color {
            o.insert("color".into(), json!(c));
        }
        if let Some(p) = &self.props {
            o.insert("props".into(), Value::Object(p.clone()));
        }
        Value::Object(o)
    }
}

#[derive(Clone, Debug)]
pub struct AseLayer {
    pub index: usize,
    pub name: String,
    pub kind: u32,
    /// Nesting level (0 = top level).
    pub level: u32,
    pub visible: bool,
    pub editable: bool,
    pub lock_movement: bool,
    pub background: bool,
    pub prefer_linked: bool,
    pub collapsed: bool,
    pub reference: bool,
    /// Blend mode number as in the spec.
    pub blend: u32,
    /// 0 to 255. Already 255 when the file says layer opacity is not valid.
    pub opacity: u32,
    pub tileset: u32,
    pub user_data: Option<UserData>,
}

/// A picture in the file's pixel format, still packed.
#[derive(Clone, Debug)]
pub struct AseImage {
    pub width: usize,
    pub height: usize,
    packed: Vec<u8>,
    compressed: bool,
    size: usize,
}

impl AseImage {
    /// Pixels in the file's format: 4, 2 or 1 byte each. Unpacked each time it is asked for, so ask once.
    pub fn data(&self) -> Res<Vec<u8>> {
        let data = if self.compressed { inflate(&self.packed, self.size)? } else { self.packed.clone() };
        if data.len() < self.size {
            return Err(problem("An image inside this Aseprite file is cut short."));
        }
        Ok(data)
    }
    fn plain(width: usize, height: usize, data: Vec<u8>) -> AseImage {
        let size = data.len();
        AseImage { width, height, packed: data, compressed: false, size }
    }
}

#[derive(Clone, Debug)]
pub struct AseTilemap {
    pub width: usize,
    pub height: usize,
    pub id_mask: u32,
    pub flip_x: u32,
    pub flip_y: u32,
    pub flip_d: u32,
    pub tiles: Vec<u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Extra {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug)]
pub struct AseCel {
    pub layer: usize,
    pub frame: usize,
    pub x: i32,
    pub y: i32,
    pub opacity: u32,
    pub kind: u32,
    pub z: i32,
    /// For a linked cel: the frame whose cel (on the same layer) this one shows.
    pub link: Option<usize>,
    pub image: Option<AseImage>,
    pub tilemap: Option<AseTilemap>,
    /// Precise bounds from a cel extra chunk (scaled cels, used by reference layers).
    pub extra: Option<Extra>,
    pub user_data: Option<UserData>,
}

#[derive(Clone, Debug)]
pub struct AseFrame {
    /// Milliseconds.
    pub duration: u32,
    pub cels: Vec<AseCel>,
    /// The palette in effect from this frame on, when this frame changed it.
    pub palette: Option<Vec<AseColor>>,
}

#[derive(Clone, Debug)]
pub struct AseTag {
    pub from: u32,
    pub to: u32,
    /// 0 forward, 1 reverse, 2 ping-pong, 3 ping-pong reverse.
    pub direction: u32,
    /// 0 = not specified (loops).
    pub repeat: u32,
    pub name: String,
    pub color: Option<[u8; 4]>,
    pub user_data: Option<UserData>,
}

#[derive(Clone, Copy, Debug)]
pub struct IRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug)]
pub struct AseSliceKey {
    pub frame: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub center: Option<IRect>,
    pub pivot: Option<(i32, i32)>,
}

impl AseSliceKey {
    /// As the notes hold it.
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("frame".into(), json!(self.frame));
        o.insert("x".into(), json!(self.x));
        o.insert("y".into(), json!(self.y));
        o.insert("width".into(), json!(self.width));
        o.insert("height".into(), json!(self.height));
        if let Some(c) = self.center {
            o.insert("center".into(), json!({"x": c.x, "y": c.y, "width": c.width, "height": c.height}));
        }
        if let Some((x, y)) = self.pivot {
            o.insert("pivot".into(), json!({"x": x, "y": y}));
        }
        Value::Object(o)
    }
}

#[derive(Clone, Debug)]
pub struct AseSlice {
    pub name: String,
    pub keys: Vec<AseSliceKey>,
    pub nine: bool,
    pub has_pivot: bool,
    pub user_data: Option<UserData>,
}

#[derive(Clone, Debug)]
pub struct AseTileset {
    pub id: u32,
    pub name: String,
    pub tile_count: usize,
    pub tile_width: usize,
    pub tile_height: usize,
    pub base_index: i32,
    /// True when tile 0 is the empty tile (the usual, newer way).
    pub zero_empty: bool,
    /// True when the tiles live in another file we can't read.
    pub external: bool,
    /// tileWidth x (tileHeight * tileCount) pixels in the file's format, when included.
    pub image: Option<AseImage>,
    pub user_data: Option<UserData>,
}

#[derive(Clone, Copy, Debug)]
pub struct ColorProfile {
    pub kind: u32,
    pub gamma: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct AseFile {
    pub width: usize,
    pub height: usize,
    pub depth: Depth,
    pub flags: u32,
    /// Header speed (ms), the duration for frames that don't say.
    pub speed: u32,
    pub transparent_index: u8,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub grid: Option<IRect>,
    pub frames: Vec<AseFrame>,
    pub layers: Vec<AseLayer>,
    /// The palette at the first frame (None when the file has none).
    pub palette: Option<Vec<AseColor>>,
    /// True when a later frame changes the palette.
    pub palette_changes: bool,
    pub tags: Vec<AseTag>,
    pub slices: Vec<AseSlice>,
    pub tilesets: Vec<AseTileset>,
    pub color_profile: Option<ColorProfile>,
    pub user_data: Option<UserData>,
    /// Chunk kinds that were skipped because they are unknown or unsupported.
    pub skipped: Vec<String>,
}

struct Reader<'a> {
    b: &'a [u8],
    p: usize,
    end: usize,
}

impl<'a> Reader<'a> {
    fn need(&self, n: usize) -> Res<()> {
        if self.p + n > self.end { Err(problem("This Aseprite file ends too soon, so it may be damaged.")) } else { Ok(()) }
    }
    fn u8(&mut self) -> Res<u8> {
        self.need(1)?;
        self.p += 1;
        Ok(self.b[self.p - 1])
    }
    fn i8(&mut self) -> Res<i8> {
        Ok(self.u8()? as i8)
    }
    fn arr<const N: usize>(&mut self) -> Res<[u8; N]> {
        self.need(N)?;
        let mut a = [0u8; N];
        a.copy_from_slice(&self.b[self.p..self.p + N]);
        self.p += N;
        Ok(a)
    }
    fn u16(&mut self) -> Res<u16> {
        Ok(u16::from_le_bytes(self.arr()?))
    }
    fn i16(&mut self) -> Res<i16> {
        Ok(i16::from_le_bytes(self.arr()?))
    }
    fn u32(&mut self) -> Res<u32> {
        Ok(u32::from_le_bytes(self.arr()?))
    }
    fn i32(&mut self) -> Res<i32> {
        Ok(i32::from_le_bytes(self.arr()?))
    }
    fn fixed(&mut self) -> Res<f64> {
        Ok(self.i32()? as f64 / 65536.0)
    }
    fn f32(&mut self) -> Res<f32> {
        Ok(f32::from_le_bytes(self.arr()?))
    }
    fn f64(&mut self) -> Res<f64> {
        Ok(f64::from_le_bytes(self.arr()?))
    }
    fn u64(&mut self) -> Res<u64> {
        Ok(u64::from_le_bytes(self.arr()?))
    }
    fn i64(&mut self) -> Res<i64> {
        Ok(i64::from_le_bytes(self.arr()?))
    }
    fn skip(&mut self, n: usize) -> Res<()> {
        self.need(n)?;
        self.p += n;
        Ok(())
    }
    fn bytes(&mut self, n: usize) -> Res<&'a [u8]> {
        self.need(n)?;
        self.p += n;
        Ok(&self.b[self.p - n..self.p])
    }
    fn str(&mut self) -> Res<String> {
        let n = self.u16()? as usize;
        Ok(String::from_utf8_lossy(self.bytes(n)?).into_owned())
    }
}

fn inflate(data: &[u8], expected: usize) -> Res<Vec<u8>> {
    if expected > MAX_IMAGE_BYTES {
        return Err(problem("An image inside this Aseprite file is too big to open."));
    }
    let mut out = Vec::with_capacity(expected);
    // Like fflate's, the unpacked bytes are cut at the size asked for.
    let r = ZlibDecoder::new(data).take(expected as u64).read_to_end(&mut out);
    if r.is_err() {
        return Err(problem("An image inside this Aseprite file could not be unpacked, so the file may be damaged."));
    }
    Ok(out)
}

fn read_image(r: &mut Reader, depth: Depth, compressed: bool, end: usize) -> Res<AseImage> {
    let width = r.u16()? as usize;
    let height = r.u16()? as usize;
    let size = width * height * depth.bytes();
    if size > MAX_IMAGE_BYTES {
        return Err(problem("An image inside this Aseprite file is too big to open."));
    }
    let packed = r.bytes(if compressed { end.saturating_sub(r.p) } else { size })?.to_vec();
    Ok(AseImage { width, height, packed, compressed, size })
}

fn read_prop_value(r: &mut Reader, kind: u16, depth: u32) -> Res<Value> {
    if depth > 128 {
        return Err(problem("This Aseprite file has properties nested too deeply."));
    }
    Ok(match kind {
        0x0001 => json!(r.u8()? != 0),
        0x0002 => json!(r.i8()?),
        0x0003 => json!(r.u8()?),
        0x0004 => json!(r.i16()?),
        0x0005 => json!(r.u16()?),
        0x0006 => json!(r.i32()?),
        0x0007 => json!(r.u32()?),
        0x0008 => n(r.i64()? as f64),
        0x0009 => n(r.u64()? as f64),
        0x000a => n(r.fixed()?),
        0x000b => n(r.f32()? as f64),
        0x000c => n(r.f64()?),
        0x000d => json!(r.str()?),
        0x000e => json!({"x": r.i32()?, "y": r.i32()?}),
        0x000f => json!({"width": r.i32()?, "height": r.i32()?}),
        0x0010 => json!({"x": r.i32()?, "y": r.i32()?, "width": r.i32()?, "height": r.i32()?}),
        0x0011 => {
            let count = r.u32()?;
            let element = r.u16()?;
            let mut out = Vec::new();
            for _ in 0..count {
                let k = if element == 0 { r.u16()? } else { element };
                out.push(read_prop_value(r, k, depth + 1)?);
            }
            Value::Array(out)
        }
        0x0012 => {
            let count = r.u32()?;
            Value::Object(read_props(r, count, depth + 1)?)
        }
        0x0013 => Value::String(r.bytes(16)?.iter().map(|x| format!("{x:02x}")).collect()),
        _ => return Err(problem("This Aseprite file has a property of a kind Frameling does not know.")),
    })
}

fn read_props(r: &mut Reader, count: u32, depth: u32) -> Res<Map<String, Value>> {
    let mut out = Map::new();
    for _ in 0..count {
        let name = r.str()?;
        let kind = r.u16()?;
        let value = read_prop_value(r, kind, depth)?;
        if name != "__proto__" && name != "constructor" && name != "prototype" {
            out.insert(name, value);
        }
    }
    Ok(out)
}

fn read_user_data(r: &mut Reader) -> Res<UserData> {
    let flags = r.u32()?;
    let mut out = UserData::default();
    if flags & 1 != 0 {
        out.text = Some(r.str()?);
    }
    if flags & 2 != 0 {
        out.color = Some([r.u8()?, r.u8()?, r.u8()?, r.u8()?]);
    }
    if flags & 4 != 0 {
        r.u32()?;
        let maps = r.u32()?;
        let mut props = Map::new();
        for _ in 0..maps {
            let key = r.u32()?;
            let count = r.u32()?;
            let one = read_props(r, count, 0)?;
            if key == 0 {
                for (k, v) in one {
                    props.insert(k, v);
                }
            } else {
                props.insert(format!("ext{key}"), Value::Object(one));
            }
        }
        out.props = Some(props);
    }
    Ok(out)
}

fn keep_user(u: UserData) -> Option<UserData> {
    u.has_data().then_some(u)
}

/// What the user data chunk that follows belongs to.
#[derive(Clone, Copy, PartialEq)]
enum Last {
    None,
    Layer(usize),
    Cel(usize),
    Slice(usize),
}

pub fn parse_aseprite(bytes: &[u8]) -> Res<AseFile> {
    if bytes.len() >= 4 && &bytes[0..4] == b"ASEF" {
        return Err(problem("That is an Adobe swatch file that also ends in .ase, not an Aseprite drawing."));
    }
    if bytes.len() < 128 {
        return Err(problem("That doesn't look like an Aseprite file (it is too small)."));
    }
    let mut r = Reader { b: bytes, p: 0, end: bytes.len() };
    r.u32()?;
    if r.u16()? != 0xa5e0 {
        return Err(problem("That doesn't look like an Aseprite file (.aseprite or .ase)."));
    }
    let frame_count = r.u16()? as usize;
    let width = r.u16()? as usize;
    let height = r.u16()? as usize;
    let depth_bits = r.u16()?;
    let depth = match depth_bits {
        8 => Depth::Indexed,
        16 => Depth::Gray,
        32 => Depth::Rgba,
        _ => return Err(Problem(format!("This Aseprite file uses a colour depth ({depth_bits} bits) Frameling can't read."))),
    };
    let flags = r.u32()?;
    let speed = r.u16()? as u32;
    r.skip(8)?;
    let transparent_index = r.u8()?;
    r.skip(3)?;
    r.u16()?;
    let pixel_width = r.u8()? as u32;
    let pixel_height = r.u8()? as u32;
    let gx = r.i16()? as i32;
    let gy = r.i16()? as i32;
    let gw = r.u16()? as u32;
    let gh = r.u16()? as u32;
    r.p = 128;
    if width < 1 || height < 1 {
        return Err(problem("This Aseprite file has no canvas size."));
    }
    if frame_count < 1 {
        return Err(problem("This Aseprite file has no frames."));
    }
    let speed = if speed == 0 { 100 } else { speed };
    let mut file = AseFile {
        width,
        height,
        depth,
        flags,
        speed,
        transparent_index,
        pixel_width: if pixel_width == 0 { 1 } else { pixel_width },
        pixel_height: if pixel_height == 0 { 1 } else { pixel_height },
        grid: (gw != 0 && gh != 0).then_some(IRect { x: gx, y: gy, width: gw, height: gh }),
        frames: Vec::new(),
        layers: Vec::new(),
        palette: None,
        palette_changes: false,
        tags: Vec::new(),
        slices: Vec::new(),
        tilesets: Vec::new(),
        color_profile: None,
        user_data: None,
        skipped: Vec::new(),
    };
    let mut skipped: Vec<String> = Vec::new();
    let mut skip = |s: String| {
        if !skipped.contains(&s) {
            skipped.push(s);
        }
    };
    let layer_opacity_valid = flags & 1 != 0;
    let group_blend_valid = flags & 2 != 0;

    // The palette as the frames go along. Old and new palette chunks both change it.
    let mut palette: Vec<AseColor> = Vec::new();
    let mut saw_new_palette = false;
    fn set_color(palette: &mut Vec<AseColor>, i: usize, c: AseColor) {
        while palette.len() <= i {
            palette.push(AseColor { r: 0, g: 0, b: 0, a: 255 });
        }
        palette[i] = c;
    }

    for f in 0..frame_count {
        let start = r.p;
        let frame_bytes = r.u32()? as usize;
        if r.u16()? != 0xf1fa {
            return Err(problem("This Aseprite file has a frame that is not where it should be, so the file may be damaged."));
        }
        let old_chunks = r.u16()? as u32;
        let duration = r.u16()? as u32;
        r.skip(2)?;
        let new_chunks = r.u32()?;
        let chunk_count = if new_chunks != 0 { new_chunks } else if old_chunks == 0xffff { 0 } else { old_chunks };
        let frame_end = bytes.len().min(start + frame_bytes);
        file.frames.push(AseFrame { duration: if duration == 0 { file.speed } else { duration }, cels: Vec::new(), palette: None });

        let mut last = Last::None;
        let mut tag_targets: std::collections::VecDeque<usize> = Default::default();
        let mut tileset_target: Option<usize> = None;
        let mut user_after_tileset = 0i32;
        let mut last_cel: Option<usize> = None;
        let mut palette_changed = false;

        let mut c = 0;
        while c < chunk_count && r.p + 6 <= frame_end {
            c += 1;
            let cstart = r.p;
            let size = r.u32()? as usize;
            let kind = r.u16()?;
            let cend = frame_end.min(cstart + size);
            if size < 6 {
                return Err(problem("This Aseprite file has a damaged chunk."));
            }
            match kind {
                0x0004 | 0x0011 => {
                    // Old palettes; the new chunk wins when there is one.
                    if !saw_new_palette {
                        let scale = if kind == 0x0011 { 4u32 } else { 1 };
                        let packets = r.u16()?;
                        let mut at = 0usize;
                        for _ in 0..packets {
                            at += r.u8()? as usize;
                            let count = match r.u8()? { 0 => 256, k => k as usize };
                            for _ in 0..count {
                                let (rr, gg, bb) = (r.u8()? as u32 * scale, r.u8()? as u32 * scale, r.u8()? as u32 * scale);
                                set_color(&mut palette, at, AseColor { r: rr.min(255) as u8, g: gg.min(255) as u8, b: bb.min(255) as u8, a: 255 });
                                at += 1;
                            }
                        }
                        palette_changed = true;
                    }
                }
                0x2004 => {
                    let lf = r.u16()?;
                    let ltype = r.u16()? as u32;
                    let level = r.u16()? as u32;
                    r.skip(4)?;
                    let blend = r.u16()? as u32;
                    let opacity = r.u8()? as u32;
                    r.skip(3)?;
                    let name = r.str()?;
                    let tileset = if ltype == LAYER_TILEMAP { r.u32()? } else { 0 };
                    let group = ltype == LAYER_GROUP;
                    let layer = AseLayer {
                        index: file.layers.len(),
                        name,
                        kind: ltype,
                        level,
                        visible: lf & 1 != 0,
                        editable: lf & 2 != 0,
                        lock_movement: lf & 4 != 0,
                        background: lf & 8 != 0,
                        prefer_linked: lf & 16 != 0,
                        collapsed: lf & 32 != 0,
                        reference: lf & 64 != 0,
                        blend: if group && !group_blend_valid { 0 } else { blend },
                        opacity: if group { if group_blend_valid && layer_opacity_valid { opacity } else { 255 } } else if layer_opacity_valid { opacity } else { 255 },
                        tileset,
                        user_data: None,
                    };
                    file.layers.push(layer);
                    last = Last::Layer(file.layers.len() - 1);
                }
                0x2005 => {
                    let layer = r.u16()? as usize;
                    let x = r.i16()? as i32;
                    let y = r.i16()? as i32;
                    let opacity = r.u8()? as u32;
                    let ctype = r.u16()? as u32;
                    let z = r.i16()? as i32;
                    r.skip(5)?;
                    let mut cel = AseCel { layer, frame: f, x, y, opacity, kind: ctype, z, link: None, image: None, tilemap: None, extra: None, user_data: None };
                    if ctype == CEL_RAW || ctype == CEL_IMAGE {
                        cel.image = Some(read_image(&mut r, depth, ctype == CEL_IMAGE, cend)?);
                    } else if ctype == CEL_LINKED {
                        cel.link = Some(r.u16()? as usize);
                    } else if ctype == CEL_TILEMAP {
                        let w = r.u16()? as usize;
                        let h = r.u16()? as usize;
                        let bits = r.u16()? as usize;
                        let id_mask = r.u32()?;
                        let flip_x = r.u32()?;
                        let flip_y = r.u32()?;
                        let flip_d = r.u32()?;
                        r.skip(10)?;
                        let per = bits / 8;
                        if per != 1 && per != 2 && per != 4 {
                            return Err(problem("This Aseprite file has tiles of a size Frameling does not know."));
                        }
                        let raw = inflate(r.bytes(cend.saturating_sub(r.p))?, w * h * per)?;
                        let mut tiles = vec![0u32; w * h];
                        for (i, t) in tiles.iter_mut().enumerate() {
                            // A short unpacked picture reads as zeros, as the typed array does.
                            let at = |k: usize| raw.get(i * per + k).copied().unwrap_or(0) as u32;
                            *t = match per {
                                4 => at(0) | at(1) << 8 | at(2) << 16 | at(3) << 24,
                                2 => at(0) | at(1) << 8,
                                _ => at(0),
                            };
                        }
                        cel.tilemap = Some(AseTilemap { width: w, height: h, id_mask, flip_x, flip_y, flip_d, tiles });
                    } else {
                        skip(format!("cel type {ctype}"));
                    }
                    file.frames[f].cels.push(cel);
                    last_cel = Some(file.frames[f].cels.len() - 1);
                    last = Last::Cel(file.frames[f].cels.len() - 1);
                }
                0x2006 => {
                    let ef = r.u32()?;
                    let (px, py, pw, ph) = (r.fixed()?, r.fixed()?, r.fixed()?, r.fixed()?);
                    if ef & 1 != 0 {
                        if let Some(i) = last_cel {
                            file.frames[f].cels[i].extra = Some(Extra { x: px, y: py, width: pw, height: ph });
                        }
                    }
                }
                0x2007 => {
                    let t = r.u16()? as u32;
                    let cf = r.u16()?;
                    let gamma = r.fixed()?;
                    file.color_profile = Some(ColorProfile { kind: t, gamma: (cf & 1 != 0).then_some(gamma) });
                }
                0x2018 => {
                    let count = r.u16()?;
                    r.skip(8)?;
                    tag_targets.clear();
                    for _ in 0..count {
                        let from = r.u16()? as u32;
                        let to = r.u16()? as u32;
                        let direction = r.u8()? as u32;
                        let repeat = r.u16()? as u32;
                        r.skip(6)?;
                        let rgb = [r.u8()?, r.u8()?, r.u8()?, 255];
                        r.skip(1)?;
                        let name = r.str()?;
                        file.tags.push(AseTag { from, to, direction, repeat, name, color: Some(rgb), user_data: None });
                        tag_targets.push_back(file.tags.len() - 1);
                    }
                    last = Last::None;
                }
                0x2019 => {
                    let total = r.u32()?;
                    let from = r.u32()?;
                    let to = r.u32()?;
                    r.skip(8)?;
                    if total > 100000 || to < from || to as u64 >= total as u64 + 1 {
                        return Err(problem("This Aseprite file has a palette that is not right."));
                    }
                    if !saw_new_palette {
                        palette = Vec::new();
                    }
                    saw_new_palette = true;
                    for i in from..=to {
                        let ef = r.u16()?;
                        let color = AseColor { r: r.u8()?, g: r.u8()?, b: r.u8()?, a: r.u8()? };
                        if ef & 1 != 0 {
                            r.str()?;
                        }
                        set_color(&mut palette, i as usize, color);
                    }
                    palette.truncate(palette.len().min(total as usize).max(0));
                    palette_changed = true;
                }
                0x2020 => {
                    let u = keep_user(read_user_data(&mut r)?);
                    if let Some(t) = tag_targets.pop_front() {
                        if let Some(u) = u {
                            if let Some(c) = u.color {
                                file.tags[t].color = Some(c);
                            }
                            file.tags[t].user_data = Some(u);
                        }
                    } else if let Some(ts) = tileset_target.filter(|_| user_after_tileset >= 0) {
                        // The first one is the tileset's own, the rest are its tiles' (not kept).
                        if user_after_tileset == 0 {
                            if let Some(u) = u {
                                file.tilesets[ts].user_data = Some(u);
                            }
                        }
                        user_after_tileset += 1;
                    } else if last != Last::None && u.is_some() {
                        match last {
                            Last::Layer(i) => file.layers[i].user_data = u,
                            Last::Cel(i) => file.frames[f].cels[i].user_data = u,
                            Last::Slice(i) => file.slices[i].user_data = u,
                            Last::None => {}
                        }
                    } else if last == Last::None && u.is_some() && file.frames.len() == 1 && file.user_data.is_none() {
                        file.user_data = u;
                    }
                }
                0x2022 => {
                    let count = r.u32()?;
                    let sf = r.u32()?;
                    r.skip(4)?;
                    let name = r.str()?;
                    let mut slice = AseSlice { name, keys: Vec::new(), nine: sf & 1 != 0, has_pivot: sf & 2 != 0, user_data: None };
                    for _ in 0..count {
                        let mut key = AseSliceKey { frame: r.u32()?, x: r.i32()?, y: r.i32()?, width: r.u32()?, height: r.u32()?, center: None, pivot: None };
                        if sf & 1 != 0 {
                            key.center = Some(IRect { x: r.i32()?, y: r.i32()?, width: r.u32()?, height: r.u32()? });
                        }
                        if sf & 2 != 0 {
                            key.pivot = Some((r.i32()?, r.i32()?));
                        }
                        slice.keys.push(key);
                    }
                    file.slices.push(slice);
                    last = Last::Slice(file.slices.len() - 1);
                }
                0x2023 => {
                    let id = r.u32()?;
                    let tf = r.u32()?;
                    let tile_count = r.u32()? as usize;
                    let tile_width = r.u16()? as usize;
                    let tile_height = r.u16()? as usize;
                    let base_index = r.i16()? as i32;
                    r.skip(14)?;
                    let name = r.str()?;
                    let mut ts = AseTileset { id, name, tile_count, tile_width, tile_height, base_index, zero_empty: tf & 4 != 0, external: tf & 1 != 0 && tf & 2 == 0, image: None, user_data: None };
                    if tf & 1 != 0 {
                        r.u32()?;
                        r.u32()?;
                    }
                    if tf & 2 != 0 {
                        let len = r.u32()? as usize;
                        let size = tile_width * tile_height * tile_count * depth.bytes();
                        let data = inflate(r.bytes(len.min(cend.saturating_sub(r.p)))?, size)?;
                        ts.image = Some(AseImage::plain(tile_width, tile_height * tile_count, data));
                    }
                    file.tilesets.push(ts);
                    tileset_target = Some(file.tilesets.len() - 1);
                    user_after_tileset = 0;
                    last = Last::None;
                }
                0x2008 | 0x2016 | 0x2017 => skip((if kind == 0x2008 { "external files list" } else if kind == 0x2016 { "old mask" } else { "path" }).to_string()),
                _ => skip(format!("chunk 0x{kind:x}")),
            }
            r.p = cend;
        }
        // Where the frame says it ends is where the next one starts.
        r.p = start + frame_bytes;
        if palette_changed {
            if f == 0 {
                file.palette = Some(palette.clone());
            } else {
                file.palette_changes = true;
                file.frames[f].palette = Some(palette.clone());
            }
        }
    }
    file.skipped = skipped;
    Ok(file)
}

/// The palette that is in effect at a frame (the last one set at or before it).
pub fn palette_at(file: &AseFile, frame: usize) -> Option<&Vec<AseColor>> {
    let mut f = frame.min(file.frames.len() - 1);
    while f >= 1 {
        if let Some(p) = &file.frames[f].palette {
            return Some(p);
        }
        f -= 1;
    }
    file.palette.as_ref()
}

/// One image of the file's pixel format as RGBA. Indexed pixels use `palette` (the transparent index, and indexes the palette
/// does not have, become clear; on a background layer the transparent index is a colour like any other).
pub fn image_rgba(file: &AseFile, img: &AseImage, palette: Option<&Vec<AseColor>>, background: bool) -> Res<Vec<u8>> {
    let count = img.width * img.height;
    let mut out = vec![0u8; count * 4];
    let d = img.data()?;
    match file.depth {
        Depth::Rgba => out.copy_from_slice(&d[..count * 4]),
        Depth::Gray => {
            for i in 0..count {
                let v = d[i * 2];
                out[i * 4..i * 4 + 4].copy_from_slice(&[v, v, v, d[i * 2 + 1]]);
            }
        }
        Depth::Indexed => {
            for i in 0..count {
                let idx = d[i];
                let Some(c) = palette.and_then(|p| p.get(idx as usize)) else { continue };
                if idx == file.transparent_index && !background {
                    continue;
                }
                out[i * 4..i * 4 + 4].copy_from_slice(&[c.r, c.g, c.b, c.a]);
            }
        }
    }
    Ok(out)
}

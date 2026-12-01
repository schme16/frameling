//! Photoshop layers (`src/export/psd.ts`, `psd-layers.ts`, `layered.ts`, and `psdFile` in `layered-run.ts`): one PSD layer for each of your
//! layers with its name, opacity, blend mode, visibility and clipping, folders as PSD groups (with a group mask where a folder holds a mask
//! layer), and the finished picture for apps that only read that. Channels are RLE (PackBits), 8 bit RGB.
//!
//! Held to today's two ways: the writer takes the same records and writes the same bytes (`goldens/psd/writer.json`), and a whole file for each
//! document is read back against today's (`goldens/psd/files.json.gz`): the structure the same, the pictures within what the two renderers do.

use crate::run::{plain_note, Back};
use anyhow::Result;
use fl_doc::folders::{layer_tree, TreeNode};
use fl_doc::jv::{f_or, list, s, truthy, with};
use fl_format::load::Blobs;
use fl_render::golden::Image;
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, RenderOptions, View};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// `blendKey`: the four letters Photoshop knows a blend mode by. 'pass' is a group that passes through.
pub fn blend_key(b: Option<&str>) -> &'static str {
    match b.unwrap_or("normal") {
        "pass" => "pass",
        "normal" => "norm",
        "multiply" => "mul ",
        "screen" => "scrn",
        "overlay" => "over",
        "darken" => "dark",
        "lighten" => "lite",
        "color-dodge" => "div ",
        "color-burn" => "idiv",
        "hard-light" => "hLit",
        "soft-light" => "sLit",
        "difference" => "diff",
        "exclusion" => "smud",
        "hue" => "hue ",
        "saturation" => "sat ",
        "color" => "colr",
        "luminosity" => "lum ",
        "add" | "linear-dodge" => "lddg",
        "subtract" => "fsub",
        "divide" => "fdiv",
        _ => "norm",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Open,
    Closed,
    End,
}

/// One record, bottom first. A group is `End` ... layers ... `Open`, with its name and settings.
#[derive(Clone, Debug)]
pub struct PsdLayer {
    pub name: String,
    /// Full canvas size RGBA (straight alpha). None for group records.
    pub image: Option<Rc<Image>>,
    pub opacity: f64,
    pub blend: String,
    pub hidden: bool,
    /// Clipped to the layer below (a clipping mask).
    pub clipping: bool,
    pub group: Option<Group>,
    /// A layer mask, full canvas size, one byte per pixel (255 shows).
    pub mask: Option<Vec<u8>>,
}

impl PsdLayer {
    fn plain(name: &str, image: Option<Rc<Image>>, opacity: f64, blend: &str) -> PsdLayer {
        PsdLayer { name: name.to_string(), image, opacity, blend: blend.to_string(), hidden: false, clipping: false, group: None, mask: None }
    }
}

// ---------------------------------------------------------------- the writer

struct Out(Vec<u8>);

impl Out {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn i16(&mut self, v: i16) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn sig(&mut self, s: &str) {
        self.0.extend_from_slice(&s.as_bytes()[..4]);
    }
    fn bytes(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
    }
}

/// `packBits`: one row, PackBits.
pub fn pack_bits(row: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let n = row.len();
    let mut i = 0;
    while i < n {
        // A run of the same byte?
        let mut r = 1;
        while i + r < n && r < 128 && row[i + r] == row[i] {
            r += 1;
        }
        if r >= 3 {
            out.push((257 - r) as u8);
            out.push(row[i]);
            i += r;
            continue;
        }
        // Literal bytes until a run of 3 starts.
        let start = i;
        let mut len = 0;
        while i < n && len < 128 {
            if i + 2 < n && row[i] == row[i + 1] && row[i] == row[i + 2] {
                break;
            }
            i += 1;
            len += 1;
        }
        out.push((len - 1) as u8);
        out.extend_from_slice(&row[start..start + len]);
    }
    out
}

/// One plane as RLE: the row byte counts, then the packed rows.
fn rle_plane(plane: &[u8], w: usize, h: usize) -> (Vec<usize>, Vec<Vec<u8>>) {
    let mut counts = Vec::with_capacity(h);
    let mut data = Vec::with_capacity(h);
    for y in 0..h {
        let p = pack_bits(&plane[y * w..y * w + w]);
        counts.push(p.len());
        data.push(p);
    }
    (counts, data)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub top: i32,
    pub left: i32,
    pub bottom: i32,
    pub right: i32,
}

/// `opaqueBounds`: the box of pixels with any alpha (an empty layer gets an empty box).
pub fn opaque_bounds(img: &Image) -> Rect {
    let (w, h) = (img.width as usize, img.height as usize);
    let (mut top, mut left, mut bottom, mut right) = (h as i64, w as i64, -1i64, -1i64);
    for y in 0..h {
        let row = y * w * 4;
        for x in 0..w {
            if img.rgba[row + x * 4 + 3] != 0 {
                top = top.min(y as i64);
                bottom = bottom.max(y as i64);
                left = left.min(x as i64);
                right = right.max(x as i64);
            }
        }
    }
    if bottom < 0 {
        return Rect { top: 0, left: 0, bottom: 0, right: 0 };
    }
    Rect { top: top as i32, left: left as i32, bottom: bottom as i32 + 1, right: right as i32 + 1 }
}

fn crop_plane(img: &Image, r: Rect, ch: usize) -> Vec<u8> {
    let w = (r.right - r.left) as usize;
    let h = (r.bottom - r.top) as usize;
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        let src = ((r.top as usize + y) * img.width as usize + r.left as usize) * 4 + ch;
        for x in 0..w {
            out[y * w + x] = img.rgba[src + x * 4];
        }
    }
    out
}

/// Bytes of a channel ready to write: compression 1 (RLE) + counts + rows.
fn channel_bytes(plane: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut o = Out(Vec::new());
    o.u16(1);
    if w > 0 && h > 0 {
        let (counts, data) = rle_plane(plane, w, h);
        for c in counts {
            o.u16(c as u16);
        }
        for d in &data {
            o.bytes(d);
        }
    }
    o.0
}

fn pascal_name(o: &mut Out, name: &str) {
    // Old style names are MacRoman; keep ASCII, the 'luni' block carries the real name.
    let ascii: Vec<u8> = name.chars().map(|c| if (c as u32) < 128 { c as u8 } else { b'_' }).take(255).collect();
    o.u8(ascii.len() as u8);
    o.bytes(&ascii);
    let mut total = 1 + ascii.len();
    while total % 4 != 0 {
        o.u8(0);
        total += 1;
    }
}

fn unicode_block(o: &mut Out, name: &str) {
    let units: Vec<u16> = name.encode_utf16().collect();
    let len = 4 + units.len() * 2;
    let padded = len + if len % 4 != 0 { 4 - len % 4 } else { 0 };
    o.sig("8BIM");
    o.sig("luni");
    o.u32(padded as u32);
    o.u32(units.len() as u32);
    for u in &units {
        o.u16(*u);
    }
    for _ in len..padded {
        o.u8(0);
    }
}

/// `matteWhite`: colours blended onto white by their alpha (alpha kept), the way Photoshop stores the merged picture.
pub fn matte_white(img: &Image) -> Image {
    let mut out = vec![0u8; img.rgba.len()];
    let clamp = |v: f64| v.round_ties_even().clamp(0.0, 255.0) as u8;
    for (i, px) in img.rgba.chunks_exact(4).enumerate() {
        let a = px[3] as f64 / 255.0;
        out[i * 4] = clamp(px[0] as f64 * a + 255.0 * (1.0 - a));
        out[i * 4 + 1] = clamp(px[1] as f64 * a + 255.0 * (1.0 - a));
        out[i * 4 + 2] = clamp(px[2] as f64 * a + 255.0 * (1.0 - a));
        out[i * 4 + 3] = px[3];
    }
    Image { width: img.width, height: img.height, rgba: out }
}

/// `writePsd`: the whole file from the records (bottom first) and the finished picture.
pub fn write_psd(width: u32, height: u32, layers: &[PsdLayer], merged: &Image) -> Vec<u8> {
    let (width_us, height_us) = (width as usize, height as usize);
    let mut o = Out(Vec::new());
    // Header.
    o.sig("8BPS");
    o.u16(1);
    for _ in 0..6 {
        o.u8(0);
    }
    o.u16(4);
    o.u32(height);
    o.u32(width);
    o.u16(8);
    o.u16(3);
    // Colour mode data, image resources: none.
    o.u32(0);
    o.u32(0);

    // Layer info, built apart so its length is known.
    let mut li = Out(Vec::new());
    li.i16(-(layers.len() as i16)); // negative: the merged image's first alpha channel is its transparency
    let mut channel_data: Vec<Vec<u8>> = Vec::new();
    for l in layers {
        let is_group = l.group.is_some();
        let r = match (&l.image, is_group) {
            (Some(img), false) => opaque_bounds(img),
            _ => Rect { top: 0, left: 0, bottom: 0, right: 0 },
        };
        let w = (r.right - r.left) as usize;
        let h = (r.bottom - r.top) as usize;
        let mut chans: Vec<(i16, Vec<u8>)> = Vec::new();
        for (id, ch) in [(-1i16, 3usize), (0, 0), (1, 1), (2, 2)] {
            let plane = match &l.image {
                Some(img) if w > 0 => crop_plane(img, r, ch),
                _ => Vec::new(),
            };
            chans.push((id, channel_bytes(&plane, w, h)));
        }
        let mask_rect = l.mask.as_ref().map(|_| Rect { top: 0, left: 0, bottom: height as i32, right: width as i32 });
        if let Some(m) = &l.mask {
            chans.push((-2, channel_bytes(m, width_us, height_us)));
        }
        li.i32(r.top);
        li.i32(r.left);
        li.i32(r.bottom);
        li.i32(r.right);
        li.u16(chans.len() as u16);
        for (id, bytes) in &chans {
            li.i16(*id);
            li.u32(bytes.len() as u32);
        }
        li.sig("8BIM");
        let key = if l.group == Some(Group::End) { "norm" } else { blend_key(Some(if l.group.is_none() && l.blend == "pass" { "normal" } else { l.blend.as_str() })) };
        li.sig(key);
        li.u8(js_round(l.opacity.clamp(0.0, 1.0) * 255.0) as u8);
        li.u8(u8::from(l.clipping));
        li.u8(if l.hidden { 0x02 } else { 0 });
        li.u8(0);
        let mut extra = Out(Vec::new());
        if let Some(m) = mask_rect {
            extra.u32(20);
            extra.i32(m.top);
            extra.i32(m.left);
            extra.i32(m.bottom);
            extra.i32(m.right);
            extra.u8(0); // default colour outside the mask rect: hidden
            extra.u8(0); // flags
            extra.u16(0);
        } else {
            extra.u32(0);
        }
        extra.u32(0); // blending ranges
        let name = if l.group == Some(Group::End) { "</Layer group>" } else { l.name.as_str() };
        pascal_name(&mut extra, name);
        unicode_block(&mut extra, name);
        if let Some(g) = l.group {
            extra.sig("8BIM");
            extra.sig("lsct");
            if g == Group::End {
                extra.u32(4);
                extra.u32(3);
            } else {
                extra.u32(12);
                extra.u32(if g == Group::Open { 1 } else { 2 });
                extra.sig("8BIM");
                extra.sig(blend_key(Some(&l.blend)));
            }
        }
        li.u32(extra.0.len() as u32);
        li.bytes(&extra.0);
        for (_, bytes) in chans {
            channel_data.push(bytes);
        }
    }
    for c in &channel_data {
        li.bytes(c);
    }
    let mut li_bytes = li.0;
    while li_bytes.len() % 4 != 0 {
        li_bytes.push(0);
    }
    // Layer and mask information: layer info, then an empty global mask info.
    o.u32((4 + li_bytes.len() + 4) as u32);
    o.u32(li_bytes.len() as u32);
    o.bytes(&li_bytes);
    o.u32(0);

    // Merged image: RLE, every row count first (R, G, B, A planes), then the rows. Photoshop keeps the merged colours blended onto white where
    // they're see-through (readers that ignore alpha still show it right; Photoshop and ImageMagick take the white back out).
    o.u16(1);
    let matted = matte_white(merged);
    let whole = Rect { top: 0, left: 0, bottom: height as i32, right: width as i32 };
    let planes: Vec<(Vec<usize>, Vec<Vec<u8>>)> = (0..4).map(|ch| rle_plane(&crop_plane(&matted, whole, ch), width_us, height_us)).collect();
    for p in &planes {
        for c in &p.0 {
            o.u16(*c as u16);
        }
    }
    for p in &planes {
        for d in &p.1 {
            o.bytes(d);
        }
    }
    o.0
}

/// JavaScript's `Math.round`: halves go up.
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

// ---------------------------------------------------------------- the plan

/// `LayeredItem`: what a frame's layers become, bottom first.
#[derive(Debug)]
pub enum Item<'a> {
    Layer { layer: &'a Value, clipping: bool, hidden: bool, mask: bool },
    /// `baked`: the folder has effects, so the group holds one finished picture of it (the layers stay inside, hidden).
    Group { folder: &'a Value, pass_through: bool, baked: bool, layers: Vec<Item<'a>> },
    /// A mask layer on the stage: everything under it, as a group that takes the mask. The mask layer sits on top, hidden.
    Masked { mask: &'a Value, layers: Vec<Item<'a>> },
}

fn active_effects(v: &Value, frame: f64) -> bool {
    list(v, "effects").iter().any(|e| crate::lottie_build::effect_active(e, frame))
}

/// `folderPassThrough`.
pub fn folder_pass_through(f: &Value, members: &[&Value], frame: f64) -> bool {
    s(f, "blend").is_none_or(|b| b == "normal") && f_or(f, "opacity", 1.0) >= 1.0 && !active_effects(f, frame) && !members.iter().any(|l| truthy(l.get("mask")))
}

fn level_items<'a>(nodes: &[TreeNode<'a>], frame: f64, off: bool) -> Vec<Item<'a>> {
    let mut out: Vec<Item<'a>> = Vec::new();
    for (k, n) in nodes.iter().enumerate() {
        match n {
            TreeNode::Folder { folder, children, .. } => {
                let direct: Vec<&Value> = children.iter().filter_map(|c| if let TreeNode::Layer { layer, .. } = c { Some(*layer) } else { None }).collect();
                out.push(Item::Group { folder, pass_through: folder_pass_through(folder, &direct, frame), baked: active_effects(folder, frame), layers: level_items(children, frame, off || !truthy(folder.get("visible"))) });
            }
            TreeNode::Layer { layer: m, .. } => {
                // A layer right after a mask has nothing to clip to (the mask ends the run), same as on the canvas.
                let prev = if k > 0 { Some(&nodes[k - 1]) } else { None };
                let prev_is_mask = matches!(prev, Some(TreeNode::Layer { layer, .. }) if truthy(layer.get("mask")));
                let item = Item::Layer {
                    layer: m,
                    clipping: truthy(m.get("clipToBelow")) && prev.is_some() && !prev_is_mask,
                    hidden: !truthy(m.get("visible")) || off || truthy(m.get("mask")),
                    mask: truthy(m.get("mask")),
                };
                // A visible mask cuts out everything under it: that becomes a group with a layer mask, which later masks wrap in turn.
                if truthy(m.get("mask")) && truthy(m.get("visible")) && !out.is_empty() {
                    let mut under = std::mem::take(&mut out);
                    under.push(item);
                    out = vec![Item::Masked { mask: m, layers: under }];
                } else {
                    out.push(item);
                }
            }
        }
    }
    out
}

/// `itemLayers`: the plain layers in a list of items, bottom first, looking inside masked wrappers and folders.
pub fn item_layers<'a, 'b>(items: &'b [Item<'a>]) -> Vec<&'a Value> {
    items
        .iter()
        .flat_map(|x| match x {
            Item::Layer { layer, .. } => vec![*layer],
            Item::Group { layers, .. } | Item::Masked { layers, .. } => item_layers(layers),
        })
        .collect()
}

/// The document with only the layers that export at all (reference layers never do, and the camera is not a layer).
fn shown_doc(doc: &Value) -> Value {
    let exported: Vec<Value> = list(doc, "layers").iter().filter(|l| !truthy(l.get("reference")) && s(l, "kind") != Some("camera")).cloned().collect();
    with(doc, "layers", Value::Array(exported))
}

/// `layeredPlan` over a document already cut down to the layers that export.
pub fn layered_plan<'a>(shown: &'a Value, frame: f64) -> Vec<Item<'a>> {
    level_items(&layer_tree(shown), frame, false)
}

/// What a PSD needs drawn: a layer on its own, and a folder with its effects.
pub trait PsdPictures {
    /// A layer on its own at full opacity (effects applied), full canvas size.
    fn layer(&self, l: &Value) -> Rc<Image>;
    /// A folder's layers drawn together with the folder's effects, but not its opacity or blend.
    fn folder(&self, f: &Value, members: &[&Value]) -> Rc<Image>;
}

/// `maskPixels`: one byte per pixel from a picture's alpha (255 shows). `invert` flips it, for masks that hide where they draw.
pub fn mask_pixels(img: &Image, invert: bool) -> Vec<u8> {
    img.rgba.chunks_exact(4).map(|p| if invert { 255 - p[3] } else { p[3] }).collect()
}

fn name_of(v: &Value) -> String {
    s(v, "name").unwrap_or("").to_string()
}

/// `psdRecords`: PSD records for the plan, bottom first.
pub fn psd_records(plan: &[Item], pics: &dyn PsdPictures) -> Vec<PsdLayer> {
    // A mask layer's picture is needed twice (as the hidden layer and as the mask), so each layer is drawn once.
    let seen: RefCell<HashMap<String, Rc<Image>>> = RefCell::new(HashMap::new());
    let pic = |l: &Value| -> Rc<Image> {
        let id = s(l, "id").unwrap_or("").to_string();
        if let Some(p) = seen.borrow().get(&id) {
            return p.clone();
        }
        let p = pics.layer(l);
        seen.borrow_mut().insert(id, p.clone());
        p
    };
    let mask_of = |l: &Value| mask_pixels(&pic(l), s(l, "mask") == Some("hide"));
    let layer = |layer: &Value, hidden: bool, clipping: bool, mask: bool, force_hidden: bool| -> PsdLayer {
        let name = if mask { format!("{} (mask)", name_of(layer)) } else { name_of(layer) };
        let mut r = PsdLayer::plain(&name, Some(pic(layer)), f_or(layer, "opacity", 1.0), s(layer, "blend").unwrap_or("normal"));
        r.hidden = hidden || force_hidden;
        r.clipping = clipping;
        r
    };
    let group_blend = |folder: &Value, pass_through: bool| -> String { if pass_through { "pass".to_string() } else { s(folder, "blend").unwrap_or("normal").to_string() } };

    // The insides of a folder whose picture is baked: every layer hidden, inner folders kept as hidden groups.
    fn hidden_walk(items: &[Item], layer: &dyn Fn(&Value, bool, bool, bool, bool) -> PsdLayer, group_blend: &dyn Fn(&Value, bool) -> String) -> Vec<PsdLayer> {
        items
            .iter()
            .flat_map(|it| match it {
                Item::Layer { layer: l, clipping, hidden, mask } => vec![layer(l, *hidden, *clipping, *mask, true)],
                Item::Masked { layers, .. } => hidden_walk(layers, layer, group_blend),
                Item::Group { folder, pass_through, layers, .. } => {
                    let mut v = vec![PsdLayer { group: Some(Group::End), ..PsdLayer::plain(&name_of(folder), None, 1.0, "pass") }];
                    v.extend(hidden_walk(layers, layer, group_blend));
                    v.push(PsdLayer { group: Some(Group::Open), hidden: true, ..PsdLayer::plain(&name_of(folder), None, f_or(folder, "opacity", 1.0), &group_blend(folder, *pass_through)) });
                    v
                }
            })
            .collect()
    }

    fn walk(items: &[Item], pics: &dyn PsdPictures, layer: &dyn Fn(&Value, bool, bool, bool, bool) -> PsdLayer, mask_of: &dyn Fn(&Value) -> Vec<u8>, group_blend: &dyn Fn(&Value, bool) -> String) -> Vec<PsdLayer> {
        let mut out = Vec::new();
        for it in items {
            match it {
                Item::Layer { layer: l, clipping, hidden, mask } => out.push(layer(l, *hidden, *clipping, *mask, false)),
                Item::Masked { mask, layers } => {
                    // Everything under a stage mask goes in an isolated (normal) group, like the canvas draws it, with the mask on the group.
                    let name = format!("Masked by {}", name_of(mask));
                    out.push(PsdLayer { group: Some(Group::End), ..PsdLayer::plain(&name, None, 1.0, "pass") });
                    out.extend(walk(layers, pics, layer, mask_of, group_blend));
                    out.push(PsdLayer { group: Some(Group::Open), mask: Some(mask_of(mask)), ..PsdLayer::plain(&name, None, 1.0, "normal") });
                }
                Item::Group { folder, pass_through, baked, layers } => {
                    let name = name_of(folder);
                    out.push(PsdLayer { group: Some(Group::End), ..PsdLayer::plain(&name, None, 1.0, "pass") });
                    if *baked {
                        // The folder has effects (glow, shadow...), which a group can't hold. The group gets one finished picture of the
                        // folder (its masks and clipping already applied) and the layers stay inside, hidden, to edit or bring back.
                        // Folders inside it stay as hidden groups.
                        out.extend(hidden_walk(layers, layer, group_blend));
                        let members = item_layers(layers);
                        out.push(PsdLayer::plain(&format!("{name} (with effects)"), Some(pics.folder(folder, &members)), 1.0, "normal"));
                    } else {
                        // A mask layer in a folder cuts only the layers under it: they sit in their own "Masked by" group inside the folder.
                        out.extend(walk(layers, pics, layer, mask_of, group_blend));
                    }
                    out.push(PsdLayer { group: Some(Group::Open), hidden: !truthy(folder.get("visible")), ..PsdLayer::plain(&name, None, f_or(folder, "opacity", 1.0), &group_blend(folder, *pass_through)) });
                }
            }
        }
        out
    }
    walk(plan, pics, &layer, &mask_of, &group_blend)
}

// ---------------------------------------------------------------- the file

/// `layersPicture` and `bakedFolderPicture`: the renderer's pictures of single layers and baked folders, at the page's size.
struct Painter<'a> {
    doc: &'a Value,
    blobs: &'a Blobs,
    frame: f64,
    scale: f64,
    size: (u32, u32),
    threads: u16,
    notes: RefCell<Vec<String>>,
}

impl Painter<'_> {
    fn draw(&self, d: &Value) -> Rc<Image> {
        let view = View::export(f_or(d, "width", 1.0), f_or(d, "height", 1.0), self.scale);
        let opts = RenderOptions { background: false, ..RenderOptions::default() };
        let scene = build_scene_blobs(d, self.blobs, self.frame, &opts, &view);
        if !scene.unsupported.is_empty() {
            let mut n = self.notes.borrow_mut();
            for u in &scene.unsupported {
                let line = plain_note(u);
                if !n.contains(&line) {
                    n.push(line);
                }
            }
        }
        match render_cpu(&scene, CpuOptions { threads: self.threads, quality: true }) {
            Ok(img) => Rc::new(img),
            Err(_) => Rc::new(Image { width: self.size.0, height: self.size.1, rgba: vec![0; self.size.0 as usize * self.size.1 as usize * 4] }),
        }
    }
}

impl PsdPictures for Painter<'_> {
    /// `soloDoc`: no opacity, blend, clipping, mask or folder (PSD keeps those itself). Keeps the camera, and the bones layer the layer is attached to.
    fn layer(&self, l: &Value) -> Rc<Image> {
        let id = s(l, "id").unwrap_or("");
        let mut d = self.doc.clone();
        if let Some(Value::Array(layers)) = d.get_mut("layers") {
            for x in layers.iter_mut() {
                let is_camera = s(x, "kind") == Some("camera");
                if let Value::Object(m) = x {
                    if s_of(m, "id") == Some(id) {
                        m.insert("opacity".into(), fl_doc::jv::num(1.0));
                        m.shift_remove("blend");
                        m.insert("clipToBelow".into(), Value::Bool(false));
                        m.shift_remove("mask");
                        m.shift_remove("folder");
                        m.insert("visible".into(), Value::Bool(true));
                    } else if !is_camera {
                        // Left in so a layer on bones still finds its bones, but not drawn.
                        m.insert("visible".into(), Value::Bool(false));
                    }
                }
            }
        }
        self.draw(&d)
    }

    /// `bakedFolderDoc`: the folder is shown even if it's switched off, with no fade or blend of its own, and the folders round it
    /// are out of the picture (no fade, blend, effects or hiding of theirs).
    fn folder(&self, f: &Value, members: &[&Value]) -> Rc<Image> {
        let fid = s(f, "id").unwrap_or("").to_string();
        let ids: Vec<&str> = members.iter().filter_map(|l| s(l, "id")).collect();
        let mut d = self.doc.clone();
        let chain: Vec<String> = fl_doc::folders::folder_chain(self.doc.get("folders"), Some(&fid)).iter().filter_map(|o| s(o, "id").map(String::from)).collect();
        if let Some(folders) = d.get_mut("folders").and_then(Value::as_object_mut) {
            for (k, fo) in folders.iter_mut() {
                let Value::Object(m) = fo else { continue };
                if *k == fid {
                    m.insert("visible".into(), Value::Bool(true));
                    m.insert("opacity".into(), fl_doc::jv::num(1.0));
                    m.shift_remove("blend");
                } else if chain.contains(k) {
                    m.insert("visible".into(), Value::Bool(true));
                    m.insert("opacity".into(), fl_doc::jv::num(1.0));
                    m.shift_remove("blend");
                    m.shift_remove("effects");
                }
            }
        }
        if let Some(Value::Array(layers)) = d.get_mut("layers") {
            for x in layers.iter_mut() {
                let keep = s(x, "kind") == Some("camera") || s(x, "id").is_some_and(|id| ids.contains(&id));
                if !keep {
                    if let Value::Object(m) = x {
                        m.insert("visible".into(), Value::Bool(false));
                    }
                }
            }
        }
        self.draw(&d)
    }
}

fn s_of<'a>(m: &'a serde_json::Map<String, Value>, k: &str) -> Option<&'a str> {
    m.get(k).and_then(Value::as_str)
}

pub struct PsdOptions {
    pub frame: usize,
    pub scale: f64,
    /// See-through leaves out the Background layer.
    pub background: Back,
    pub threads: u16,
}

pub struct PsdOut {
    pub bytes: Vec<u8>,
    pub notes: Vec<String>,
}

/// `psdFile`: a layered PSD of one frame: a PSD layer per layer, folders as groups, the merged picture on top. `doc` is the document as an
/// export draws it (reference layers already left out, a white page when it has none and the background is wanted).
pub fn psd_file(doc: &Value, blobs: &Blobs, opts: &PsdOptions) -> Result<PsdOut> {
    let (dw, dh) = (f_or(doc, "width", 1.0), f_or(doc, "height", 1.0));
    let w = (dw * opts.scale).round().max(1.0) as u32;
    let h = (dh * opts.scale).round().max(1.0) as u32;
    let frame = opts.frame as f64;
    // A white page (the drawing has none of its own) is painted white behind everything.
    let white_page;
    let doc = if opts.background == Back::White && doc.get("background").and_then(Value::as_str) != Some("#ffffff") {
        white_page = with(doc, "background", Value::String("#ffffff".into()));
        &white_page
    } else {
        doc
    };
    let mut records: Vec<PsdLayer> = Vec::new();
    let paper = || -> [u8; 4] {
        match opts.background {
            Back::Doc => doc.get("background").and_then(Value::as_str).and_then(fl_doc::colour::parse_hex).unwrap_or([255, 255, 255, 255]),
            _ => [255, 255, 255, 255],
        }
    };
    if opts.background != Back::None {
        let p = paper();
        let rgba: Vec<u8> = p.iter().copied().cycle().take(w as usize * h as usize * 4).collect();
        records.push(PsdLayer::plain("Background", Some(Rc::new(Image { width: w, height: h, rgba })), 1.0, "normal"));
    }
    let shown = shown_doc(doc);
    let painter = Painter { doc, blobs, frame, scale: opts.scale, size: (w, h), threads: opts.threads, notes: RefCell::new(Vec::new()) };
    let plan = layered_plan(&shown, frame);
    records.extend(psd_records(&plan, &painter));
    // The merged picture: the whole frame as the canvas draws it.
    let view = View { width: w, height: h, transform: [opts.scale, 0.0, 0.0, opts.scale, 0.0, 0.0] };
    let ropts = RenderOptions { background: opts.background != Back::None, ..RenderOptions::default() };
    let scene = build_scene_blobs(doc, blobs, frame, &ropts, &view);
    let mut notes = painter.notes.into_inner();
    for u in &scene.unsupported {
        let line = plain_note(u);
        if !notes.contains(&line) {
            notes.push(line);
        }
    }
    let merged = render_cpu(&scene, CpuOptions { threads: opts.threads, quality: true })?;
    Ok(PsdOut { bytes: write_psd(w, h, &records, &merged), notes })
}

/// A PSD read back, enough to check one: the records with their pictures.
pub mod read {
    use super::Rect;

    #[derive(Debug, Clone, PartialEq)]
    pub struct Record {
        pub rect: Rect,
        pub channels: Vec<(i16, Vec<u8>)>,
        pub blend: String,
        pub opacity: u8,
        pub clipping: u8,
        pub flags: u8,
        pub mask_rect: Option<Rect>,
        pub name: String,
        pub unicode_name: String,
        /// The section divider: its kind and, for groups that open, its blend key.
        pub section: Option<(u32, Option<String>)>,
    }

    #[derive(Debug, Clone)]
    pub struct File {
        pub width: u32,
        pub height: u32,
        pub records: Vec<Record>,
        /// The merged picture's four planes, one byte per pixel each.
        pub merged: Vec<Vec<u8>>,
    }

    struct R<'a>(&'a [u8], usize);
    impl R<'_> {
        fn u8(&mut self) -> u8 {
            self.1 += 1;
            self.0[self.1 - 1]
        }
        fn u16(&mut self) -> u16 {
            u16::from_be_bytes([self.u8(), self.u8()])
        }
        fn u32(&mut self) -> u32 {
            u32::from_be_bytes([self.u8(), self.u8(), self.u8(), self.u8()])
        }
        fn i32(&mut self) -> i32 {
            self.u32() as i32
        }
        fn take(&mut self, n: usize) -> &[u8] {
            self.1 += n;
            &self.0[self.1 - n..self.1]
        }
        fn sig(&mut self) -> String {
            String::from_utf8_lossy(self.take(4)).to_string()
        }
    }

    pub fn unpack_bits(data: &[u8], width: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(width);
        let mut i = 0;
        while out.len() < width && i < data.len() {
            let n = data[i] as i8;
            i += 1;
            if n >= 0 {
                out.extend_from_slice(&data[i..i + n as usize + 1]);
                i += n as usize + 1;
            } else if n != -128 {
                out.extend(std::iter::repeat_n(data[i], (1 - n as i32) as usize));
                i += 1;
            }
        }
        out
    }

    fn rle(r: &mut R, w: usize, h: usize) -> Vec<u8> {
        // Row counts, then rows.
        let counts: Vec<usize> = (0..h).map(|_| r.u16() as usize).collect();
        let mut plane = Vec::with_capacity(w * h);
        for c in counts {
            let row = r.take(c).to_vec();
            plane.extend(unpack_bits(&row, w));
        }
        plane
    }

    pub fn read(bytes: &[u8]) -> File {
        let mut r = R(bytes, 0);
        assert_eq!(r.sig(), "8BPS");
        r.take(2 + 6 + 2);
        let (height, width) = (r.u32(), r.u32());
        r.take(4);
        for _ in 0..2 {
            let n = r.u32() as usize;
            r.take(n);
        }
        let _layer_and_mask = r.u32();
        let li_len = r.u32() as usize;
        let li_end = r.1 + li_len;
        let count = (r.u16() as i16).unsigned_abs() as usize;
        let mut heads = Vec::new();
        for _ in 0..count {
            let rect = Rect { top: r.i32(), left: r.i32(), bottom: r.i32(), right: r.i32() };
            let n = r.u16() as usize;
            let chans: Vec<(i16, usize)> = (0..n).map(|_| (r.u16() as i16, r.u32() as usize)).collect();
            assert_eq!(r.sig(), "8BIM");
            let blend = r.sig();
            let (opacity, clipping, flags, _) = (r.u8(), r.u8(), r.u8(), r.u8());
            let extra_len = r.u32() as usize;
            let end = r.1 + extra_len;
            let mask_len = r.u32() as usize;
            let mask_rect = if mask_len >= 16 {
                let m = Rect { top: r.i32(), left: r.i32(), bottom: r.i32(), right: r.i32() };
                r.take(mask_len - 16);
                Some(m)
            } else {
                r.take(mask_len);
                None
            };
            let bl = r.u32() as usize;
            r.take(bl);
            let nl = r.u8() as usize;
            let name = String::from_utf8_lossy(r.take(nl)).to_string();
            let mut used = 1 + nl;
            while used % 4 != 0 {
                r.u8();
                used += 1;
            }
            let (mut unicode_name, mut section) = (String::new(), None);
            while r.1 < end {
                assert_eq!(r.sig(), "8BIM");
                let key = r.sig();
                let len = r.u32() as usize;
                let at = r.1;
                match key.as_str() {
                    "luni" => {
                        let n = r.u32() as usize;
                        let units: Vec<u16> = (0..n).map(|_| r.u16()).collect();
                        unicode_name = String::from_utf16_lossy(&units);
                    }
                    "lsct" => {
                        let kind = r.u32();
                        let blend = if len >= 12 {
                            r.sig();
                            Some(r.sig())
                        } else {
                            None
                        };
                        section = Some((kind, blend));
                    }
                    _ => {}
                }
                r.1 = at + len;
            }
            r.1 = end;
            heads.push((rect, chans, blend, opacity, clipping, flags, mask_rect, name, unicode_name, section));
        }
        let mut records = Vec::new();
        for (rect, chans, blend, opacity, clipping, flags, mask_rect, name, unicode_name, section) in heads {
            let mut channels = Vec::new();
            for (id, len) in chans {
                let end = r.1 + len;
                let (w, h) = match (id, &mask_rect) {
                    (-2, Some(m)) => ((m.right - m.left) as usize, (m.bottom - m.top) as usize),
                    _ => ((rect.right - rect.left) as usize, (rect.bottom - rect.top) as usize),
                };
                assert_eq!(r.u16(), 1);
                let plane = if w > 0 && h > 0 { rle(&mut r, w, h) } else { Vec::new() };
                assert_eq!(r.1, end);
                channels.push((id, plane));
            }
            records.push(Record { rect, channels, blend, opacity, clipping, flags, mask_rect, name, unicode_name, section });
        }
        // The layer info ends padded to a multiple of four, then the global mask info, then the merged picture.
        r.1 = li_end;
        let mut merged = Vec::new();
        let global = r.u32() as usize;
        r.take(global);
        assert_eq!(r.u16(), 1);
        let counts: Vec<Vec<usize>> = (0..4).map(|_| (0..height).map(|_| r.u16() as usize).collect()).collect();
        for c in counts {
            let mut plane = Vec::new();
            for n in c {
                let row = r.take(n).to_vec();
                plane.extend(unpack_bits(&row, width as usize));
            }
            merged.push(plane);
        }
        File { width, height, records, merged }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_and_literals_pack_the_way_the_format_says() {
        assert_eq!(pack_bits(&[5, 5, 5, 5]), vec![253, 5]);
        assert_eq!(pack_bits(&[1, 2, 3]), vec![2, 1, 2, 3]);
        assert_eq!(pack_bits(&[1, 1, 2]), vec![2, 1, 1, 2]);
        let long = vec![9u8; 300];
        assert_eq!(pack_bits(&long), vec![129, 9, 129, 9, 257u16.wrapping_sub(44) as u8, 9]);
        let row: Vec<u8> = (0..=255).chain([7, 7, 7, 7, 7]).collect();
        let back = read::unpack_bits(&pack_bits(&row), row.len());
        assert_eq!(back, row);
    }

    #[test]
    fn blend_names_are_photoshops() {
        assert_eq!(blend_key(Some("multiply")), "mul ");
        assert_eq!(blend_key(Some("color-dodge")), "div ");
        assert_eq!(blend_key(Some("linear-dodge")), "lddg");
        assert_eq!(blend_key(Some("pass")), "pass");
        assert_eq!(blend_key(None), "norm");
        assert_eq!(blend_key(Some("nonsense")), "norm");
    }

    #[test]
    fn an_empty_picture_has_an_empty_box_and_a_dot_has_a_box_of_one() {
        let blank = Image { width: 4, height: 3, rgba: vec![0; 48] };
        assert_eq!(opaque_bounds(&blank), Rect { top: 0, left: 0, bottom: 0, right: 0 });
        let mut dot = blank.clone();
        dot.rgba[(1 * 4 + 2) * 4 + 3] = 9;
        assert_eq!(opaque_bounds(&dot), Rect { top: 1, left: 2, bottom: 2, right: 3 });
    }

    #[test]
    fn the_merged_picture_sits_on_white() {
        let img = Image { width: 2, height: 1, rgba: vec![255, 0, 0, 128, 10, 20, 30, 0] };
        let m = matte_white(&img);
        assert_eq!(&m.rgba[..4], &[255, 127, 127, 128]);
        assert_eq!(&m.rgba[4..], &[255, 255, 255, 0]);
    }
}

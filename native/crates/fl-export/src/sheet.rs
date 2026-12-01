//! Sprite sheets (`src/export/sheet.ts`): trimming, packing frames into a grid or tightly, the JSON atlas. Pure maths and text.

use crate::clip_play::{bake_frames, clip_direction, clip_plays, direction_name, is_back_and_forth, still_positions, Dir};
use crate::pack::{next_pow2, pack_sheet, At, Size};
use fl_doc::jv::{f_or, list, s};
use fl_format::load::js::n as jn;
use fl_render::golden::Image;
use serde_json::{json, Map, Value};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

// ---------------------------------------------------------------- trimming and cropping

/// The smallest rectangle holding every pixel that is not fully transparent. A blank frame gives a 1 x 1 corner.
pub fn trim_bounds(img: &Image) -> Rect {
    let (w, h) = (img.width as usize, img.height as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (w as i64, h as i64, -1i64, 0i64);
    for y in 0..h {
        for x in 0..w {
            if img.rgba[(y * w + x) * 4 + 3] == 0 {
                continue;
            }
            x0 = x0.min(x as i64);
            x1 = x1.max(x as i64);
            y0 = y0.min(y as i64);
            y1 = y as i64;
        }
    }
    if x1 < 0 {
        return Rect { x: 0, y: 0, w: 1, h: 1 };
    }
    Rect { x: x0 as u32, y: y0 as u32, w: (x1 - x0 + 1) as u32, h: (y1 - y0 + 1) as u32 }
}

pub fn crop_image(img: &Image, r: Rect) -> Image {
    if r.x == 0 && r.y == 0 && r.w == img.width && r.h == img.height {
        return img.clone();
    }
    let mut out = Vec::with_capacity(r.w as usize * r.h as usize * 4);
    for y in 0..r.h as usize {
        let from = ((r.y as usize + y) * img.width as usize + r.x as usize) * 4;
        out.extend_from_slice(&img.rgba[from..from + r.w as usize * 4]);
    }
    Image { width: r.w, height: r.h, rgba: out }
}

// ---------------------------------------------------------------- cells

#[derive(Clone, Debug)]
pub struct Cell {
    /// The picture to put on the sheet (cropped when trimming).
    pub image: Image,
    /// Where that picture sat inside the full frame.
    pub trim: Rect,
    /// The full frame size.
    pub source: (u32, u32),
    /// How many document frames this cell stands for (more than 1 when repeats are merged).
    pub held: u32,
}

pub struct Cells {
    pub cells: Vec<Cell>,
    /// For each frame of the range, which cell shows it.
    pub cell_of_frame: Vec<usize>,
}

/// Turns rendered frames into cells. With `dedupe`, a frame identical to the one before is not stored again, except where a clip
/// begins (`cuts`, as indexes into `frames`), so every clip keeps its own frames.
pub fn build_cells(frames: &[Image], trim: bool, dedupe: bool, cuts: &HashSet<i64>) -> Cells {
    let mut cells: Vec<Cell> = Vec::new();
    let mut cell_of_frame = Vec::new();
    let mut last: Option<&Image> = None;
    for (i, f) in frames.iter().enumerate() {
        if dedupe && !cuts.contains(&(i as i64)) && last.is_some_and(|l| l == f) {
            let k = cells.len() - 1;
            cells[k].held += 1;
            cell_of_frame.push(k);
            continue;
        }
        let t = if trim { trim_bounds(f) } else { Rect { x: 0, y: 0, w: f.width, h: f.height } };
        cells.push(Cell { image: crop_image(f, t), trim: t, source: (f.width, f.height), held: 1 });
        cell_of_frame.push(cells.len() - 1);
        last = Some(f);
    }
    Cells { cells, cell_of_frame }
}

// ---------------------------------------------------------------- layout

/// A roughly square arrangement: the column count that makes the sheet closest to as wide as it is tall.
pub fn auto_columns(count: usize, cell_w: u32, cell_h: u32) -> usize {
    if count <= 1 {
        return 1;
    }
    count.min(1.max(((count as f64 * cell_h as f64) / cell_w as f64).sqrt().ceil() as usize))
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub columns: usize,
    pub rows: usize,
    pub cell_w: u32,
    pub cell_h: u32,
    pub padding: u32,
    pub extrude: u32,
    pub packed: bool,
    pub width: u32,
    pub height: u32,
    /// Top left of each frame's picture (after any extrude).
    pub positions: Vec<At>,
}

pub struct GridOpts {
    pub columns: usize,
    pub padding: u32,
    pub pot: bool,
    pub extrude: u32,
}

pub fn layout_grid(count: usize, cell_w: u32, cell_h: u32, o: &GridOpts) -> Layout {
    let count = count.max(1);
    let (padding, e) = (o.padding, o.extrude);
    let (slot_w, slot_h) = (cell_w + 2 * e, cell_h + 2 * e);
    let columns = if o.columns > 0 { o.columns.min(count) } else { auto_columns(count, slot_w + padding, slot_h + padding) };
    let rows = count.div_ceil(columns);
    let mut width = columns as u32 * slot_w + (columns as u32 + 1) * padding;
    let mut height = rows as u32 * slot_h + (rows as u32 + 1) * padding;
    if o.pot {
        width = next_pow2(width);
        height = next_pow2(height);
    }
    let positions = (0..count).map(|i| At { x: padding + (i % columns) as u32 * (slot_w + padding) + e, y: padding + (i / columns) as u32 * (slot_h + padding) + e }).collect();
    Layout { columns, rows, cell_w, cell_h, padding, extrude: e, packed: false, width, height, positions }
}

/// The layout for a set of cells: the slot is as big as the biggest cell.
pub fn layout_cells(cells: &[Cell], o: &GridOpts) -> Layout {
    let cell_w = cells.iter().map(|c| c.image.width).max().unwrap_or(1).max(1);
    let cell_h = cells.iter().map(|c| c.image.height).max().unwrap_or(1).max(1);
    layout_grid(cells.len(), cell_w, cell_h, o)
}

/// Packs cells of different sizes tightly (best with trimming on). None when they can't fit inside `max_side`.
pub fn layout_packed(cells: &[Cell], padding: u32, pot: bool, extrude: u32, max_side: u32) -> Option<Layout> {
    let e = extrude;
    let items: Vec<Size> = cells.iter().map(|c| Size { w: c.image.width + 2 * e + padding, h: c.image.height + 2 * e + padding }).collect();
    // The far edge's padding comes from each item; the near edge gets one more strip.
    let packed = pack_sheet(&items, pot && padding == 0, max_side.saturating_sub(padding))?;
    let (mut width, mut height) = (packed.width + padding, packed.height + padding);
    if pot {
        width = next_pow2(width);
        height = next_pow2(height);
    }
    let positions = packed.positions.iter().map(|p| At { x: padding + p.x + e, y: padding + p.y + e }).collect();
    let cell_w = cells.iter().map(|c| c.image.width).max().unwrap_or(1).max(1);
    let cell_h = cells.iter().map(|c| c.image.height).max().unwrap_or(1).max(1);
    Some(Layout { columns: 0, rows: 0, cell_w, cell_h, padding, extrude: e, packed: true, width, height, positions })
}

/// Paints the cells onto one transparent picture, with each frame's edge repeated outward when the layout extrudes.
pub fn compose_sheet(cells: &[Cell], layout: &Layout) -> Image {
    let w_total = layout.width as usize;
    let mut px = vec![0u8; w_total * layout.height as usize * 4];
    let e = layout.extrude as i64;
    for (i, c) in cells.iter().enumerate() {
        let at = layout.positions[i];
        let (w, h) = (c.image.width as usize, c.image.height as usize);
        for y in 0..h {
            let from = y * w * 4;
            let to = ((at.y as usize + y) * w_total + at.x as usize) * 4;
            px[to..to + w * 4].copy_from_slice(&c.image.rgba[from..from + w * 4]);
        }
        if e == 0 {
            continue;
        }
        // Each pixel of the ring copies the nearest edge pixel of the frame.
        for y in -e..h as i64 + e {
            let sy = y.clamp(0, h as i64 - 1) as usize;
            for x in -e..w as i64 + e {
                if y >= 0 && y < h as i64 && x >= 0 && x < w as i64 {
                    continue;
                }
                let sx = x.clamp(0, w as i64 - 1) as usize;
                let from = (sy * w + sx) * 4;
                let to = (((at.y as i64 + y) as usize) * w_total + (at.x as i64 + x) as usize) * 4;
                px[to..to + 4].copy_from_slice(&c.image.rgba[from..from + 4]);
            }
        }
    }
    Image { width: layout.width, height: layout.height, rgba: px }
}

// ---------------------------------------------------------------- animations

#[derive(Clone, Debug, PartialEq)]
pub struct Bounce {
    pub leg: Vec<usize>,
    pub trips: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub name: String,
    pub fps: f64,
    pub r#loop: bool,
    /// Frames in the order they play, as indexes into the exported range: the clip's direction and repeat are already in it.
    pub frames: Vec<usize>,
    pub direction: Option<Dir>,
    pub repeat: Option<f64>,
    /// One pass, in the order it plays (Phaser repeats this itself).
    pub pass: Option<Vec<usize>>,
    /// The clip's frames in the order it was made, which is what names its pictures.
    pub clip: Option<Vec<usize>>,
    pub bounce: Option<Bounce>,
}

/// Puts a clip's frames in order and says what is left to say: only what differs from forward, once, is added.
pub fn playing(frames: Vec<usize>, c: Option<&Value>) -> Animation {
    let mut a = Animation { name: String::new(), fps: 0.0, r#loop: true, frames: frames.clone(), direction: None, repeat: None, pass: None, clip: None, bounce: None };
    let Some(c) = c else { return a };
    let dir = clip_direction(c);
    let plays = clip_plays(c);
    if dir == Dir::Forward && (plays == 1.0 || plays == f64::INFINITY) {
        return a;
    }
    a.frames = bake_frames(&frames, dir, plays);
    a.clip = Some(frames.clone());
    if is_back_and_forth(dir) && frames.len() > 1 && (plays == f64::INFINITY || (plays > 1.0 && plays % 2.0 == 0.0)) {
        a.bounce = Some(Bounce { leg: still_positions(frames.len(), dir).into_iter().map(|p| frames[p]).collect(), trips: if plays == f64::INFINITY { f64::INFINITY } else { plays / 2.0 } });
    }
    if dir != Dir::Forward {
        a.direction = Some(dir);
    }
    if plays != f64::INFINITY && plays > 1.0 {
        a.repeat = Some(plays);
    }
    if plays != f64::INFINITY {
        a.pass = Some(bake_frames(&frames, dir, f64::INFINITY));
    }
    a
}

/// What to play from the sheet. Each clip becomes an animation. With no clips (or when exporting one clip), the whole range is one
/// animation called `default`, or the clip's own name.
pub fn build_animations(clips: &[Value], range_start: usize, range_end: usize, fps: f64, whole: bool, only_clip_id: Option<&str>) -> Vec<Animation> {
    let n = range_end - range_start + 1;
    let mut names: HashSet<String> = HashSet::new();
    let mut unique = |name: &str| {
        let mut st = name.trim().to_string();
        if st.is_empty() {
            st = "clip".into();
        }
        while names.contains(&st) {
            st.push('_');
        }
        names.insert(st.clone());
        st
    };
    let clip_frames = |c: &Value| -> Vec<usize> {
        let (a0, b0) = (f_or(c, "start", 0.0), f_or(c, "end", 0.0));
        let a = (range_start as f64).max(a0.min(b0));
        let b = (range_end as f64).min(a0.max(b0));
        if a > b { Vec::new() } else { (0..=(b - a) as usize).map(|i| a as usize - range_start + i).collect() }
    };
    if !whole {
        let clip = clips.iter().find(|c| s(c, "id") == only_clip_id && only_clip_id.is_some());
        let mut a = playing((0..n).collect(), clip);
        a.name = unique(clip.and_then(|c| s(c, "name")).unwrap_or("default"));
        a.fps = fps;
        a.r#loop = clip.map_or(true, |c| fl_doc::jv::truthy(c.get("loop")));
        return vec![a];
    }
    let mut out = Vec::new();
    for c in clips {
        let mut a = playing(clip_frames(c), Some(c));
        a.name = unique(s(c, "name").unwrap_or(""));
        a.fps = fps;
        a.r#loop = fl_doc::jv::truthy(c.get("loop"));
        if !a.frames.is_empty() {
            out.push(a);
        }
    }
    if !out.is_empty() {
        return out;
    }
    let mut a = playing((0..n).collect(), None);
    a.name = unique("default");
    a.fps = fps;
    vec![a]
}

/// An animation's frames as cell indexes, runs of the same cell merged into one entry with a duration in frames.
pub fn animation_runs(frames: &[usize], cell_of_frame: &[usize]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for f in frames {
        let cell = cell_of_frame[*f];
        match out.last_mut() {
            Some(l) if l.0 == cell => l.1 += 1,
            _ => out.push((cell, 1)),
        }
    }
    out
}

// ---------------------------------------------------------------- JSON atlas

pub struct AtlasInput<'a> {
    pub image: &'a str,
    pub layout: &'a Layout,
    pub cells: &'a [Cell],
    pub cell_of_frame: &'a [usize],
    pub animations: &'a [Animation],
    pub fps: f64,
    pub scale: f64,
    pub frame_count: usize,
    pub names: &'a [String],
    pub hash: bool,
    /// Each cell's own speed, when the frames come from boards that play at different rates (an artboard atlas).
    pub cell_fps: Option<&'a [f64]>,
}

fn rect_json(r: Rect) -> Value {
    json!({"x": r.x, "y": r.y, "w": r.w, "h": r.h})
}

/// One frame's entry in the common JSON atlas shape.
pub fn atlas_frame(c: &Cell, at: At) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("frame".into(), json!({"x": at.x, "y": at.y, "w": c.image.width, "h": c.image.height}));
    m.insert("rotated".into(), json!(false));
    m.insert("trimmed".into(), json!(c.image.width != c.source.0 || c.image.height != c.source.1));
    m.insert("spriteSourceSize".into(), rect_json(c.trim));
    m.insert("sourceSize".into(), json!({"w": c.source.0, "h": c.source.1}));
    m
}

/// The direction and repeat count a clip has, when it has them (`frames` already follows them).
pub fn play_extras(a: &Animation) -> Vec<(&'static str, Value)> {
    let mut v = Vec::new();
    if let Some(d) = a.direction {
        v.push(("direction", json!(direction_name(d))));
    }
    if let Some(r) = a.repeat {
        v.push(("repeat", jn(r)));
    }
    v
}

/// A generic atlas any engine or script can read: where each frame is on the picture, and how the animations use them.
pub fn build_atlas(a: &AtlasInput) -> Value {
    let meta = json!({"app": "Frameling", "format": "frameling-atlas", "version": 1, "image": a.image, "size": {"w": a.layout.width, "h": a.layout.height}, "scale": jn(a.scale), "fps": jn(a.fps), "frameCount": a.frame_count});
    let fps_of = |i: usize| a.cell_fps.and_then(|f| f.get(i)).copied().unwrap_or(a.fps);
    let duration = |i: usize, c: &Cell| jn(((c.held as f64 * 1000.0) / fps_of(i) + 0.5).floor());
    let mut anims = Map::new();
    if a.hash {
        let mut frames = Map::new();
        for (i, c) in a.cells.iter().enumerate() {
            let mut m = atlas_frame(c, a.layout.positions[i]);
            m.insert("duration".into(), duration(i, c));
            frames.insert(a.names[i].clone(), Value::Object(m));
        }
        for an in a.animations {
            let mut m = Map::new();
            m.insert("fps".into(), jn(an.fps));
            m.insert("loop".into(), json!(an.r#loop));
            for (k, v) in play_extras(an) {
                m.insert(k.into(), v);
            }
            m.insert("frames".into(), Value::Array(an.frames.iter().map(|f| json!(a.names[a.cell_of_frame[*f]])).collect()));
            anims.insert(an.name.clone(), Value::Object(m));
        }
        return json!({"meta": meta, "frames": frames, "animations": anims});
    }
    let mut frames = Vec::new();
    for (i, c) in a.cells.iter().enumerate() {
        let mut m = Map::new();
        m.insert("index".into(), json!(i));
        m.insert("filename".into(), json!(a.names[i]));
        for (k, v) in atlas_frame(c, a.layout.positions[i]) {
            m.insert(k, v);
        }
        m.insert("duration".into(), duration(i, c));
        frames.push(Value::Object(m));
    }
    for an in a.animations {
        let mut m = Map::new();
        m.insert("fps".into(), jn(an.fps));
        m.insert("loop".into(), json!(an.r#loop));
        for (k, v) in play_extras(an) {
            m.insert(k.into(), v);
        }
        m.insert("frames".into(), Value::Array(an.frames.iter().map(|f| json!(a.cell_of_frame[*f])).collect()));
        anims.insert(an.name.clone(), Value::Object(m));
    }
    json!({"meta": meta, "frames": frames, "animations": anims})
}

/// The list `list(d, "clips")` of a document as owned values (so the plan can be built without borrowing the document).
pub fn clips_of(doc: &Value) -> Vec<Value> {
    list(doc, "clips").to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, rgba: [u8; 4]) -> Image {
        Image { width: w, height: h, rgba: rgba.repeat((w * h) as usize) }
    }

    #[test]
    fn trimming_cuts_to_the_drawn_part() {
        let mut img = solid(6, 6, [0, 0, 0, 0]);
        for (x, y) in [(2usize, 1usize), (3, 3)] {
            img.rgba[(y * 6 + x) * 4..(y * 6 + x) * 4 + 4].copy_from_slice(&[9, 9, 9, 255]);
        }
        assert_eq!(trim_bounds(&img), Rect { x: 2, y: 1, w: 2, h: 3 });
        assert_eq!(trim_bounds(&solid(3, 3, [0, 0, 0, 0])), Rect { x: 0, y: 0, w: 1, h: 1 });
    }

    #[test]
    fn repeated_frames_are_stored_once_except_where_a_clip_starts() {
        let a = solid(2, 2, [1, 2, 3, 255]);
        let b = solid(2, 2, [9, 9, 9, 255]);
        let frames = [a.clone(), a.clone(), a.clone(), b];
        let c = build_cells(&frames, false, true, &HashSet::from([2]));
        assert_eq!(c.cells.len(), 3);
        assert_eq!(c.cell_of_frame, vec![0, 0, 1, 2]);
        assert_eq!(c.cells[0].held, 2);
    }

    #[test]
    fn a_grid_picks_a_square_ish_shape() {
        let l = layout_grid(12, 16, 16, &GridOpts { columns: 0, padding: 0, pot: false, extrude: 0 });
        assert_eq!((l.columns, l.rows, l.width, l.height), (4, 3, 64, 48));
        let l = layout_grid(5, 10, 10, &GridOpts { columns: 2, padding: 2, pot: true, extrude: 1 });
        assert_eq!((l.columns, l.rows), (2, 3));
        assert_eq!(l.positions[0], At { x: 3, y: 3 });
        assert!(l.width.is_power_of_two() && l.height.is_power_of_two());
    }

    #[test]
    fn animations_follow_the_clips() {
        let clips = vec![json!({"id": "a", "name": "Run", "start": 0, "end": 2, "loop": true}), json!({"id": "b", "name": "Run", "start": 3, "end": 5, "loop": false, "direction": "pingpong", "repeat": 2})];
        let an = build_animations(&clips, 0, 5, 12.0, true, None);
        assert_eq!(an[0].frames, vec![0, 1, 2]);
        assert_eq!(an[1].name, "Run_");
        assert_eq!(an[1].frames, vec![3, 4, 5, 4, 3]);
        assert_eq!(an[1].direction, Some(Dir::PingPong));
        assert_eq!(an[1].repeat, Some(2.0));
        let none = build_animations(&[], 0, 3, 12.0, true, None);
        assert_eq!((none[0].name.as_str(), none[0].frames.len()), ("default", 4));
    }
}

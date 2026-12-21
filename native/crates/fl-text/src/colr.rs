//! Colour fonts drawn from their colour tables (COLR and CPAL): the Windows emoji (Segoe UI Emoji), Twemoji and Noto's vector emoji
//! are made of layers of outlines painted with flat colours and gradients, not of pictures. Version 0 is a stack of coloured outlines;
//! version 1 adds gradients (linear, radial, sweep), moves, turns and sizes, clips and layers that mix. skrifa walks the table and
//! tells a painter what to paint; the painter here is vello_cpu, which draws the glyph once into a picture a little bigger than the
//! text asks for (so it stays crisp when the page is zoomed), and that picture is then laid as the bitmap emoji are.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use kurbo::{Affine, BezPath, Rect};
use skrifa::color::{Brush, ColorGlyphFormat, ColorPainter, CompositeMode, Extend as ColrExtend, Transform};
use skrifa::instance::{LocationRef, NormalizedCoord};
use skrifa::raw::types::{BoundingBox, F2Dot14, GlyphId};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, MetadataProvider};
use vello_cpu::peniko::color::{AlphaColor, Srgb};
use vello_cpu::peniko::{BlendMode, ColorStop, ColorStops, Compose, Extend, Fill, Gradient, Mix};
use vello_cpu::{Pixmap, RasterizerSettings, RenderContext, RenderMode, Resources};

use crate::outline::glyph_outline;
use crate::shape::Face;

/// How many pixels a glyph's picture has to the em at least, and at most.
const LEAST_PPEM: f64 = 32.0;
const MOST_PPEM: f64 = 256.0;

/// A colour glyph drawn: straight RGBA, its size, and the matrix that takes its pixels to the font's units with y down (the glyph's
/// origin at 0,0), with how many units make an em.
#[derive(Clone)]
pub struct Drawn {
    pub rgba: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub to_units: Affine,
    pub upem: f64,
}

impl Drawn {
    /// The matrix that takes the picture's pixels to the letter's space for text of `size` pixels (the glyph's origin at 0,0, y down).
    pub fn to_letter(&self, size: f64) -> Affine {
        Affine::scale(size / self.upem) * self.to_units
    }
}

type Key = (u64, u32, Vec<i16>, u32, u32, [u8; 3]);

thread_local! {
    static HAS: RefCell<HashMap<(u64, u32, u32), bool>> = RefCell::new(HashMap::new());
    static DRAWN: RefCell<HashMap<Key, Option<Drawn>>> = RefCell::new(HashMap::new());
}

/// Whether this glyph of the face has colour layers (a COLR entry for it). A glyph that does is drawn from them, whatever outline it
/// also has (many colour fonts keep a one-colour outline there for programs that cannot draw the layers).
pub fn has_layers(face: &Face, id: u32) -> bool {
    let key = (face.font.data.id(), face.font.index, id);
    if let Some(hit) = HAS.with(|c| c.borrow().get(&key).copied()) {
        return hit;
    }
    let yes = FontRef::from_index(face.font.data.as_ref(), face.font.index).is_ok_and(|f| f.color_glyphs().get(GlyphId::new(id)).is_some());
    HAS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 50_000 {
            c.clear();
        }
        c.insert(key, yes);
    });
    yes
}

/// The glyph drawn from its colour layers for text of `size` pixels, kept by font, glyph and size step.
pub fn draw_glyph(face: &Face, id: u32, size: f64, fg: [u8; 3]) -> Option<Drawn> {
    let ppem = (size * 2.0).clamp(LEAST_PPEM, MOST_PPEM);
    // Sizes step up in powers of two so a size slider does not draw the glyph at every step.
    let step = 2f64.powf(ppem.log2().ceil()).min(MOST_PPEM);
    let key: Key = (face.font.data.id(), face.font.index, face.coords.clone(), id, step as u32, fg);
    if let Some(hit) = DRAWN.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    let made = draw_uncached(face, id, step, fg);
    DRAWN.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 1_000 {
            c.clear();
        }
        c.insert(key, made.clone());
    });
    made
}

/// The CPAL palette 0 as straight RGBA.
fn palette(font: &FontRef) -> Vec<[u8; 4]> {
    let Ok(cpal) = font.cpal() else { return Vec::new() };
    let first = cpal.color_record_indices().first().map(|i| i.get() as usize).unwrap_or(0);
    let count = cpal.num_palette_entries() as usize;
    let Some(Ok(records)) = cpal.color_records_array() else { return Vec::new() };
    records.iter().skip(first).take(count).map(|r| [r.red, r.green, r.blue, r.alpha]).collect()
}

/// What the colour table asks for, walked twice: once to learn where ink lands (so the picture can be cut to fit) and once to paint.
trait Walk {
    fn outline(&self, id: GlyphId) -> Option<Arc<BezPath>>;
}

struct Bounds<'a, W: Walk> {
    w: &'a W,
    stack: Vec<Affine>,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

fn to_affine(t: Transform) -> Affine {
    Affine::new([t.xx as f64, t.yx as f64, t.xy as f64, t.yy as f64, t.dx as f64, t.dy as f64])
}

impl<W: Walk> ColorPainter for Bounds<'_, W> {
    fn push_transform(&mut self, t: Transform) {
        let top = *self.stack.last().unwrap();
        self.stack.push(top * to_affine(t));
    }
    fn pop_transform(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }
    fn push_clip_glyph(&mut self, id: GlyphId) {
        let top = *self.stack.last().unwrap();
        if let Some(p) = self.w.outline(id) {
            let b = kurbo::Shape::bounding_box(&(top * (*p).clone()));
            if b.x1 >= b.x0 && b.y1 >= b.y0 {
                (self.x0, self.y0, self.x1, self.y1) = (self.x0.min(b.x0), self.y0.min(b.y0), self.x1.max(b.x1), self.y1.max(b.y1));
            }
        }
    }
    fn push_clip_box(&mut self, _b: BoundingBox<f32>) {}
    fn pop_clip(&mut self) {}
    fn fill(&mut self, _brush: Brush<'_>) {}
    fn push_layer(&mut self, _m: CompositeMode) {}
}

struct Outlines<'a> {
    face: &'a Face,
}

impl Walk for Outlines<'_> {
    fn outline(&self, id: GlyphId) -> Option<Arc<BezPath>> {
        glyph_outline(self.face, id.to_u32()).map(|(p, _)| p)
    }
}

fn blend_of(m: CompositeMode) -> BlendMode {
    use CompositeMode as C;
    let (mix, compose) = match m {
        C::Clear => (Mix::Normal, Compose::Clear),
        C::Src => (Mix::Normal, Compose::Copy),
        C::Dest => (Mix::Normal, Compose::Dest),
        C::SrcOver => (Mix::Normal, Compose::SrcOver),
        C::DestOver => (Mix::Normal, Compose::DestOver),
        C::SrcIn => (Mix::Normal, Compose::SrcIn),
        C::DestIn => (Mix::Normal, Compose::DestIn),
        C::SrcOut => (Mix::Normal, Compose::SrcOut),
        C::DestOut => (Mix::Normal, Compose::DestOut),
        C::SrcAtop => (Mix::Normal, Compose::SrcAtop),
        C::DestAtop => (Mix::Normal, Compose::DestAtop),
        C::Xor => (Mix::Normal, Compose::Xor),
        C::Plus => (Mix::Normal, Compose::Plus),
        C::Screen => (Mix::Screen, Compose::SrcOver),
        C::Overlay => (Mix::Overlay, Compose::SrcOver),
        C::Darken => (Mix::Darken, Compose::SrcOver),
        C::Lighten => (Mix::Lighten, Compose::SrcOver),
        C::ColorDodge => (Mix::ColorDodge, Compose::SrcOver),
        C::ColorBurn => (Mix::ColorBurn, Compose::SrcOver),
        C::HardLight => (Mix::HardLight, Compose::SrcOver),
        C::SoftLight => (Mix::SoftLight, Compose::SrcOver),
        C::Difference => (Mix::Difference, Compose::SrcOver),
        C::Exclusion => (Mix::Exclusion, Compose::SrcOver),
        C::Multiply => (Mix::Multiply, Compose::SrcOver),
        C::HslHue => (Mix::Hue, Compose::SrcOver),
        C::HslSaturation => (Mix::Saturation, Compose::SrcOver),
        C::HslColor => (Mix::Color, Compose::SrcOver),
        C::HslLuminosity => (Mix::Luminosity, Compose::SrcOver),
        _ => (Mix::Normal, Compose::SrcOver),
    };
    BlendMode::new(mix, compose)
}

fn extend_of(e: ColrExtend) -> Extend {
    match e {
        ColrExtend::Pad => Extend::Pad,
        ColrExtend::Repeat => Extend::Repeat,
        ColrExtend::Reflect => Extend::Reflect,
        _ => Extend::Pad,
    }
}

/// Paints into a vello_cpu picture.
struct Painter<'a> {
    ctx: RenderContext,
    face: &'a Face,
    palette: Vec<[u8; 4]>,
    /// The text's own colour, for layers that ask for it.
    fg: [u8; 3],
    /// Font units (y up) to picture pixels.
    base: Affine,
    stack: Vec<Affine>,
    clips: Vec<bool>,
    area: Rect,
}

impl Painter<'_> {
    fn colour(&self, index: u16, alpha: f32) -> AlphaColor<Srgb> {
        // 0xFFFF asks for the text's own colour.
        let [r, g, b, a] = if index == 0xFFFF { [self.fg[0], self.fg[1], self.fg[2], 255] } else { self.palette.get(index as usize).copied().unwrap_or([0, 0, 0, 255]) };
        AlphaColor::new([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0 * alpha])
    }

    fn stops(&self, stops: &[skrifa::color::ColorStop]) -> ColorStops {
        let list: Vec<ColorStop> = stops.iter().map(|s| ColorStop::from((s.offset, self.colour(s.palette_index, s.alpha)))).collect();
        ColorStops::from(list.as_slice())
    }

    fn cur(&self) -> Affine {
        self.base * *self.stack.last().unwrap()
    }
}

impl ColorPainter for Painter<'_> {
    fn push_transform(&mut self, t: Transform) {
        let top = *self.stack.last().unwrap();
        self.stack.push(top * to_affine(t));
    }
    fn pop_transform(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }
    fn push_clip_glyph(&mut self, id: GlyphId) {
        match glyph_outline(self.face, id.to_u32()) {
            Some((p, _)) => {
                self.ctx.push_clip_path(&(self.cur() * (*p).clone()));
                self.clips.push(true);
            }
            // A glyph with no outline clips everything away.
            None => {
                self.ctx.push_clip_path(&BezPath::new());
                self.clips.push(true);
            }
        }
    }
    fn push_clip_box(&mut self, b: BoundingBox<f32>) {
        let r = Rect::new(b.x_min as f64, b.y_min as f64, b.x_max as f64, b.y_max as f64);
        self.ctx.push_clip_path(&(self.cur() * kurbo::Shape::to_path(&r, 0.1)));
        self.clips.push(true);
    }
    fn pop_clip(&mut self) {
        if self.clips.pop().is_some() {
            self.ctx.pop_clip();
        }
    }
    fn fill(&mut self, brush: Brush<'_>) {
        self.ctx.set_fill_rule(Fill::NonZero);
        let at = self.cur();
        match brush {
            Brush::Solid { palette_index, alpha } => {
                self.ctx.reset_paint_transform();
                self.ctx.set_paint(self.colour(palette_index, alpha));
            }
            Brush::LinearGradient { p0, p1, color_stops, extend } => {
                let g = Gradient::new_linear((p0.x as f64, p0.y as f64), (p1.x as f64, p1.y as f64)).with_stops(self.stops(color_stops)).with_extend(extend_of(extend));
                self.ctx.set_paint_transform(at);
                self.ctx.set_paint(g);
            }
            Brush::RadialGradient { c0, r0, c1, r1, color_stops, extend } => {
                let g = Gradient::new_two_point_radial((c0.x as f64, c0.y as f64), r0, (c1.x as f64, c1.y as f64), r1).with_stops(self.stops(color_stops)).with_extend(extend_of(extend));
                self.ctx.set_paint_transform(at);
                self.ctx.set_paint(g);
            }
            Brush::SweepGradient { c0, start_angle, end_angle, color_stops, extend } => {
                let g = Gradient::new_sweep((c0.x as f64, c0.y as f64), start_angle.to_radians(), end_angle.to_radians()).with_stops(self.stops(color_stops)).with_extend(extend_of(extend));
                // Angles run clockwise on the page; the picture's y points down where the font's points up, so the gradient is mirrored.
                let (cx, cy) = (c0.x as f64, c0.y as f64);
                self.ctx.set_paint_transform(at * Affine::translate((cx, cy)) * Affine::FLIP_Y * Affine::translate((-cx, -cy)));
                self.ctx.set_paint(g);
            }
        }
        self.ctx.fill_rect(&self.area);
    }
    fn push_layer(&mut self, mode: CompositeMode) {
        self.ctx.push_layer(None, Some(blend_of(mode)), None, None, None);
    }
    fn pop_layer(&mut self) {
        self.ctx.pop_layer();
    }
}

fn draw_uncached(face: &Face, id: u32, ppem: f64, fg: [u8; 3]) -> Option<Drawn> {
    let font = FontRef::from_index(face.font.data.as_ref(), face.font.index).ok()?;
    let coords: Vec<NormalizedCoord> = face.coords.iter().map(|c| F2Dot14::from_bits(*c)).collect();
    let loc = LocationRef::new(&coords);
    let glyph = font.color_glyphs().get(GlyphId::new(id))?;
    let upem = font.metrics(skrifa::instance::Size::unscaled(), loc).units_per_em.max(1) as f64;
    // Where the ink is, in font units.
    let mut b = Bounds { w: &Outlines { face }, stack: vec![Affine::IDENTITY], x0: f64::MAX, y0: f64::MAX, x1: f64::MIN, y1: f64::MIN };
    glyph.paint(loc, &mut b).ok()?;
    if !(b.x1 > b.x0 && b.y1 > b.y0) {
        return None;
    }
    let s = ppem / upem;
    let pad = 2.0;
    let (w, h) = ((((b.x1 - b.x0) * s).ceil() + pad * 2.0).clamp(1.0, 2048.0), (((b.y1 - b.y0) * s).ceil() + pad * 2.0).clamp(1.0, 2048.0));
    // Font units (y up) to pixels (y down), the ink's top left corner a little in from the edge.
    let base = Affine::new([s, 0.0, 0.0, -s, pad - b.x0 * s, pad + b.y1 * s]);
    let mut p = Painter { ctx: RenderContext::new(w as u16, h as u16), face, palette: palette(&font), fg, base, stack: vec![Affine::IDENTITY], clips: Vec::new(), area: Rect::new(0.0, 0.0, w, h) };
    p.ctx.set_transform(Affine::IDENTITY);
    p.ctx.push_clip_rect(&Rect::new(0.0, 0.0, w, h));
    let ok = glyph.paint(loc, &mut p).is_ok();
    p.ctx.pop_clip();
    if !ok {
        return None;
    }
    p.ctx.flush();
    let mut pm = Pixmap::new(w as u16, h as u16);
    let mut res = Resources::new();
    p.ctx.render_with(&mut pm, &mut res, RasterizerSettings { render_mode: RenderMode::OptimizeQuality, ..Default::default() });
    // Premultiplied to straight.
    let mut rgba = pm.data_as_u8_slice().to_vec();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as f32 / 255.0;
        if a > 0.0 && a < 1.0 {
            for c in &mut px[..3] {
                *c = ((*c as f32 / a).round()).min(255.0) as u8;
            }
        }
    }
    // Pixels to font units with y down: the picture is `ppem` pixels to the em, and the letter is not.
    Some(Drawn { rgba: Arc::new(rgba), width: w as u32, height: h as u32, to_units: Affine::new([1.0 / s, 0.0, 0.0, 1.0 / s, b.x0 - pad / s, -b.y1 - pad / s]), upem })
}

/// Whether the glyph's colour table is the plain layered kind (version 0), for the tests.
pub fn is_v0(face: &Face, id: u32) -> Option<bool> {
    let font = FontRef::from_index(face.font.data.as_ref(), face.font.index).ok()?;
    Some(matches!(font.color_glyphs().get(GlyphId::new(id))?.format(), ColorGlyphFormat::ColrV0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::register_font_bytes;
    use crate::outline::{colour_glyphs, text_path};
    use crate::shape::FontSpec;

    const V0: &[u8] = include_bytes!("../assets/test-fonts/emoji-colr.ttf");
    const V1: &[u8] = include_bytes!("../assets/test-fonts/colr-v1-test-glyphs.ttf");

    fn spec(font: &str, size: f64) -> FontSpec {
        FontSpec { font: font.into(), size, weight: 400.0, italic: false, stretch: 100.0 }
    }

    fn opaque_colours(d: &Drawn) -> std::collections::HashSet<[u8; 3]> {
        d.rgba.chunks_exact(4).filter(|p| p[3] == 255).map(|p| [p[0], p[1], p[2]]).collect()
    }

    #[test]
    fn a_version_0_glyph_is_drawn_from_its_coloured_layers() {
        register_font_bytes(V0.to_vec());
        let s = spec("Emoji COLR", 40.0);
        let glyphs = colour_glyphs("\u{2662}", &s);
        assert_eq!(glyphs.len(), 1, "one coloured letter");
        let g = &glyphs[0];
        assert!(g.width > 20 && g.height > 20, "{}x{}", g.width, g.height);
        // More than one colour, which an outline in the text's colour cannot be.
        let mut colours = std::collections::HashSet::new();
        for p in g.rgba.chunks_exact(4).filter(|p| p[3] == 255) {
            colours.insert([p[0], p[1], p[2]]);
        }
        assert!(colours.len() >= 2, "{colours:?}");
        // Its outline is not also drawn in the text colour.
        assert!(text_path("\u{2662}", &s).elements().is_empty(), "the one-colour outline is left out");
        // The picture sits where the letter does: on the baseline, to the right of the origin, about an em high.
        let b = g.to_run.transform_rect_bbox(Rect::new(0.0, 0.0, g.width as f64, g.height as f64));
        assert!(b.x0 > -10.0 && b.x1 < 60.0 && b.y1 < 20.0 && b.y0 > -50.0 && b.height() > 15.0, "{b:?}");
    }

    #[test]
    fn a_version_1_glyph_with_gradients_has_many_colours() {
        register_font_bytes(V1.to_vec());
        let s = spec("COLRv1 Static Test Glyphs", 64.0);
        // The first glyphs of the test font are gradients, transforms and mixed layers.
        let mut drawn = 0;
        let mut most = 0;
        for cp in 0xF0100u32..0xF0A00 {
            if drawn >= 40 {
                break;
            }
            let Some(ch) = char::from_u32(cp) else { continue };
            let glyphs = colour_glyphs(&ch.to_string(), &s);
            if let Some(g) = glyphs.first() {
                drawn += 1;
                let d = Drawn { rgba: g.rgba.clone(), width: g.width, height: g.height, to_units: Affine::IDENTITY, upem: 1.0 };
                most = most.max(opaque_colours(&d).len());
            }
        }
        assert!(drawn >= 10, "{drawn} of the test glyphs were drawn");
        assert!(most > 20, "a gradient has many colours: {most}");
    }

    #[test]
    fn layers_that_ask_for_the_texts_colour_get_it() {
        register_font_bytes(V0.to_vec());
        let s = spec("Emoji COLR", 40.0);
        let black = crate::outline::colour_glyphs_in("\u{2662}", &s, [0, 0, 0]);
        let white = crate::outline::colour_glyphs_in("\u{2662}", &s, [255, 255, 255]);
        let dark = |g: &crate::outline::ColourGlyph| g.rgba.chunks_exact(4).filter(|p| p[3] == 255 && p[0] < 30 && p[1] < 30 && p[2] < 30).count();
        assert!(dark(&black[0]) > 20, "the outline layer takes the text's colour");
        assert!(dark(&white[0]) < dark(&black[0]) / 4, "{} against {}", dark(&white[0]), dark(&black[0]));
    }

    #[test]
    fn a_plain_font_has_no_colour_layers() {
        let shaped = crate::shape::shape_line("A", &spec("Inter", 20.0));
        let face = &shaped.faces[shaped.glyphs[0].face];
        assert!(!has_layers(face, shaped.glyphs[0].id));
        assert!(colour_glyphs("A", &spec("Inter", 20.0)).is_empty());
        assert_eq!(is_v0(face, shaped.glyphs[0].id), None);
    }
}

//! Drawing a scene in passes, for the layers whose blend Vello cannot do ([`PixelBlend`]: Linear dodge, Subtract, Divide).
//!
//! Neither Vello nor vello_cpu can be told a blend of its own, and a blend needs the pixels under the layer. So the scene is cut
//! where such a layer starts: what is under it is drawn to a picture, the layer's own content is drawn to another, the two are
//! mixed here pixel by pixel (the W3C compositing formula, byte for byte as `src/effects/pixelBlend.ts`), and the result is what
//! the drawing carries on from, as an image laid at the start of the next pass. A group (a folder that fades, a clipped layer's
//! kept part) with such a layer anywhere inside is drawn as a picture first for the same reason, then laid on with its own
//! blend and opacity. A scene with none of these is one pass, with nothing added.
//!
//! Both back ends only have to draw a list of [`Item`]s into straight-alpha bytes ([`Pass::draw`]); this is the part that decides
//! the passes, so they agree.

use anyhow::Result;

use crate::scene::{Op, PixelBlend, Scene};

/// One thing in a pass: an op of the scene, or a whole-view picture from an earlier pass (an index into the pictures).
#[derive(Clone, Copy, Debug)]
pub enum Item<'a> {
    Op(&'a Op),
    Picture(usize),
}

/// A back end that can draw items into a picture: straight-alpha RGBA8, `width * height * 4` bytes. A picture item is drawn as the
/// whole view filled with that picture, 1:1.
pub trait Pass {
    fn draw(&mut self, width: u32, height: u32, items: &[Item<'_>], pictures: &[Vec<u8>]) -> Result<Vec<u8>>;
}

/// Draws a scene on a back end, in as many passes as its pixel-blended layers need.
pub fn render_in_passes<P: Pass>(pass: &mut P, scene: &Scene) -> Result<Vec<u8>> {
    let ops = &scene.ops;
    // Where each layer ends, and how many pixel-blended layers start before each op.
    let mut end = vec![usize::MAX; ops.len()];
    let mut pixel_before = vec![0usize; ops.len() + 1];
    let mut open = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        pixel_before[i + 1] = pixel_before[i] + usize::from(matches!(op, Op::PushPixelLayer { .. }));
        match op {
            Op::PushLayer { .. } | Op::PushPixelLayer { .. } => open.push(i),
            Op::PopLayer => {
                if let Some(s) = open.pop() {
                    end[s] = i;
                }
            }
            Op::Fill { .. } | Op::Image { .. } => {}
        }
    }
    let mut r = Run { pass, ops, end, pixel_before, w: scene.width, h: scene.height };
    r.surface(0, ops.len())
}

struct Run<'a, P: Pass> {
    pass: &'a mut P,
    ops: &'a [Op],
    end: Vec<usize>,
    pixel_before: Vec<usize>,
    w: u32,
    h: u32,
}

impl<P: Pass> Run<'_, P> {
    /// Draws `ops[from..to]` on a clear surface.
    fn surface(&mut self, from: usize, to: usize) -> Result<Vec<u8>> {
        let mut items: Vec<Item> = Vec::new();
        let mut pictures: Vec<Vec<u8>> = Vec::new();
        let mut i = from;
        while i < to {
            let e = self.end[i];
            match &self.ops[i] {
                Op::PushPixelLayer { mode, alpha } if e < to => {
                    let src = self.surface(i + 1, e)?;
                    let back = self.pass.draw(self.w, self.h, &items, &pictures)?;
                    pictures = vec![blend_pictures(&back, &src, *mode, *alpha)];
                    items = vec![Item::Picture(0)];
                    i = e + 1;
                }
                Op::PushLayer { .. } if e < to && self.pixel_before[e] > self.pixel_before[i + 1] => {
                    let inner = self.surface(i + 1, e)?;
                    pictures.push(inner);
                    items.push(Item::Op(&self.ops[i]));
                    items.push(Item::Picture(pictures.len() - 1));
                    items.push(Item::Op(&self.ops[e]));
                    i = e + 1;
                }
                op => {
                    items.push(Item::Op(op));
                    i += 1;
                }
            }
        }
        self.pass.draw(self.w, self.h, &items, &pictures)
    }
}

// ---------------------------------------------------------------- the blend

/// Rounding to a whole byte, half up, with the nudge `pixelBlend.ts` uses (`ROUND_NUDGE`): a tie is common (half opacity over a
/// solid colour gives 227.5) and the nudge puts it on the same side wherever the arithmetic ran.
fn to_byte(x: f64) -> u8 {
    (x * 255.0 + 0.5 + 1e-3).floor().clamp(0.0, 255.0) as u8
}

/// The mix of one colour channel, both 0 to 1.
fn channel(mode: PixelBlend, b: f64, s: f64) -> f64 {
    match mode {
        PixelBlend::LinearDodge => (b + s).min(1.0),
        PixelBlend::Subtract => (b - s).max(0.0),
        // Nothing under it stays black; a colour at least as bright as the layer's goes to full; else b / s.
        PixelBlend::Divide => {
            if b == 0.0 {
                0.0
            } else if b >= s {
                1.0
            } else {
                b / s
            }
        }
    }
}

/// `blendPixels`: mixes the picture `src` onto `back` (both straight RGBA8, one size) with a mode. `alpha` is the layer's own
/// opacity. The result colour is the backdrop's, moved towards `(1 - backdrop alpha) x source + backdrop alpha x blend` by the
/// source's share of the result alpha.
pub fn blend_pictures(back: &[u8], src: &[u8], mode: PixelBlend, alpha: f32) -> Vec<u8> {
    let alpha = alpha as f64;
    let mut out = back.to_vec();
    for (d, s) in out.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let a_s = s[3] as f64 / 255.0 * alpha;
        if a_s <= 0.0 {
            continue;
        }
        let a_b = d[3] as f64 / 255.0;
        let a_r = a_s + a_b - a_s * a_b;
        let k = a_s / a_r;
        for c in 0..3 {
            let cb = d[c] as f64 / 255.0;
            let cs = s[c] as f64 / 255.0;
            let v = (1.0 - k) * cb + k * ((1.0 - a_b) * cs + a_b * channel(mode, cb, cs));
            d[c] = to_byte(v);
        }
        d[3] = to_byte(a_r);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_over_opaque_is_the_plain_formula() {
        // Subtract: 200 - 50 = 150 on red; the layer over nothing is just the layer; a half-opacity layer is half way.
        let back = [200, 100, 30, 255, 0, 0, 0, 0, 200, 100, 30, 255];
        let src = [50, 100, 40, 255, 10, 20, 30, 200, 50, 100, 40, 255];
        let full = blend_pictures(&back, &src, PixelBlend::Subtract, 1.0);
        assert_eq!(&full[0..4], &[150, 0, 0, 255]);
        assert_eq!(&full[4..8], &[10, 20, 30, 200]);
        let half = blend_pictures(&back, &src, PixelBlend::Subtract, 0.5);
        // 0.5 x 200 + 0.5 x 150 = 175 on the first channel (half-way, ties up).
        assert_eq!(half[0], 175);
        assert_eq!(&half[4..8], &[10, 20, 30, 100]);
    }

    #[test]
    fn divide_and_linear_dodge_edges() {
        let back = [0, 255, 100, 255];
        let src = [10, 100, 200, 255];
        let d = blend_pictures(&back, &src, PixelBlend::Divide, 1.0);
        assert_eq!(&d[..3], &[0, 255, 128]);
        let l = blend_pictures(&back, &src, PixelBlend::LinearDodge, 1.0);
        assert_eq!(&l[..3], &[10, 255, 255]);
    }
}

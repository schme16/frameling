//! Colour filters over a whole finished scene, the way today's app puts a CSS `filter` on the canvas (the Go greyscale dare).
//!
//! A filter is a layer laid over everything drawn so far, so it works the same on the card and on the CPU, and it only touches
//! pixels that have something in them (a live stroke's picture, which is clear where nothing is drawn, stays clear).

use kurbo::{Rect, Shape};
use vello::peniko::color::{AlphaColor, Srgb};
use vello::peniko::{BlendMode, Compose, Fill, Mix};

use crate::scene::{Op, Paint, Scene};

/// Drains the colour from everything drawn so far. A grey laid with the Saturation blend keeps the picture's own lightness and takes
/// the grey's saturation (none), which is a greyscale picture; Atop keeps clear pixels clear. (Today's CSS `grayscale(1)` weighs red,
/// green and blue 0.21, 0.72 and 0.07, and this blend 0.30, 0.59 and 0.11: the greys differ by a few per cent on strong colours.)
pub fn greyscale(scene: &mut Scene) {
    let (w, h) = (scene.width as f64, scene.height as f64);
    scene.ops.push(Op::PushLayer { clip: None, blend: BlendMode::new(Mix::Saturation, Compose::SrcAtop), alpha: 1.0 });
    scene.ops.push(Op::Fill { path: Rect::new(0.0, 0.0, w, h).to_path(0.1).into(), rule: Fill::NonZero, paint: Paint::Solid(AlphaColor::<Srgb>::new([0.5, 0.5, 0.5, 1.0])) });
    scene.ops.push(Op::PopLayer);
}

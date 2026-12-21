//! fl-text: text, the way `src/text/` and the text parts of `src/core/render.ts` do it.
//!
//! - `fonts`: the fonts Frameling ships and the ones on this computer, and which family list a font name means.
//! - `interface_fonts`: a system font for each script the interface's own text needs (Japanese, Arabic and so on), found through fontique.
//! - `preview`: a font's name written in the font itself, for the font list.
//! - `shape`: a run of text in a font becomes glyphs with places and a width (parley, harfrust and fontique underneath).
//! - `style`, `layout`, `on_path`: where every letter goes: lines, alignment, spacing, text on a curve.
//! - `parts`: stretches of a text with a font or size of their own.
//! - `anim`: the text animators (Fade, Slide, Grow, Spin, Typewriter, Wave).
//!
//! Held to `native/goldens/text` (`test/native/text.gen.test.ts`): today's layout with Chromium measuring, and today's pictures.

pub mod anim;
pub mod colr;
pub mod convert;
pub mod draw;
pub mod edit;
pub mod emoji;
pub mod fonts;
pub mod interface_fonts;
pub mod kind;
pub mod layout;
pub mod on_path;
pub mod outline;
pub mod parts;
pub mod pixel;
pub mod pixel_font;
pub mod pixel_outline;
pub mod preview;
pub mod shape;
pub mod sprites;
pub mod style;
pub mod svg;
pub mod swap;

#[cfg(test)]
mod tests;

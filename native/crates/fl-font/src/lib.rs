//! Fonts drawn in Frameling: one artboard for each character, named after it. This reads the letters off the artboards, keeps what the font
//! needs besides its drawings (`ext.font` on the document), and writes a font file (TTF) or a bitmap font (BMFont) from them.
//!
//! Everything is counted in art pixels until a file is written, so what a letter looks like on its artboard is exactly what comes out.

pub mod bmfont;
pub mod chars;
pub mod glyphs;
pub mod info;
pub mod layout;
pub mod start;
pub mod trace;
pub mod ttf;

pub use glyphs::{Glyph, Letters};
pub use info::{FontInfo, Letter, Pair};

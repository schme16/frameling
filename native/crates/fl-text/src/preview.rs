//! A font's name written in the font itself, for the font list: one small picture of its letters, tinted by whoever shows it.

use kurbo::{Affine, Shape};
use parley::fontique::{FontStyle, FontWeight, FontWidth};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, MetadataProvider};
use vello_cpu::peniko::color::{AlphaColor, Srgb};
use vello_cpu::peniko::Fill;
use vello_cpu::{Pixmap, RasterizerSettings, RenderContext, RenderMode, Resources};

use crate::fonts::{is_shipped, with_ctx};
use crate::outline::text_path;
use crate::shape::{shape_line, FontSpec};

/// How solid each pixel of the picture is, row by row.
#[derive(Debug, Clone, PartialEq)]
pub struct NamePicture {
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<u8>,
}

/// What the list can show of a font.
#[derive(Debug, Clone, PartialEq)]
pub enum FontLook {
    /// Its name, in its own letters.
    Name(NamePicture),
    /// A few of its letters, for a font that can't write its name so that you could read it: it has no such letters (an Arabic font), or
    /// its letters are pictures (Wingdings).
    Sample(NamePicture),
}

/// A font written in itself at `size` pixels, in a picture `height` tall and at most `max_width` wide (a name that would not fit is drawn
/// smaller). None when nothing of it can be shown: it is not here, its file can't be read, or it has no outlines (an emoji font).
pub fn font_look(family: &str, size: f64, max_width: u32, height: u32) -> Option<FontLook> {
    let name = family.trim();
    let spec = FontSpec { font: name.to_string(), size, weight: 400.0, italic: false, stretch: 100.0 };
    if height < 4 || max_width < 4 {
        return None;
    }
    if is_shipped(name) {
        return picture(name, &spec, max_width, height).map(FontLook::Name);
    }
    let (own, pictures, sample) = with_ctx(|c| {
        let family = c.font.collection.family_by_name(name)?;
        let face = family.match_font(FontWidth::NORMAL, FontStyle::Normal, FontWeight::NORMAL, true)?;
        let blob = face.load(Some(&mut c.font.source_cache))?;
        let font = FontRef::from_index(blob.as_ref(), face.index()).ok()?;
        // 5 is "Latin symbol" in the font's own description of itself.
        let pictures = font.charmap().is_symbol() || font.os2().is_ok_and(|o| o.panose_10().first() == Some(&5));
        let latin = font.charmap().map('a').is_some();
        let sample: String = if pictures || latin {
            "abcd".into()
        } else {
            font.charmap().mappings().filter_map(|(c, _)| char::from_u32(c)).filter(|c| *c as u32 > 0x24F && c.is_alphabetic()).take(4).collect()
        };
        Some((blob.id(), pictures, sample))
    })?;
    // Only the font's own letters count, not one that stood in for it.
    let writes = |text: &str| {
        let shaped = shape_line(text, &spec);
        !shaped.glyphs.is_empty() && shaped.faces.iter().all(|f| f.font.data.id() == own) && shaped.glyphs.iter().all(|g| g.id != 0)
    };
    if !pictures && writes(name) {
        return picture(name, &spec, max_width, height).map(FontLook::Name);
    }
    if sample.is_empty() || !writes(&sample) {
        return None;
    }
    picture(&sample, &spec, max_width, height).map(FontLook::Sample)
}

fn picture(text: &str, spec: &FontSpec, max_width: u32, height: u32) -> Option<NamePicture> {
    let path = text_path(text, spec);
    let ink = path.bounding_box();
    if path.elements().is_empty() || !(ink.width() > 0.0 && ink.height() > 0.0) {
        return None;
    }
    let (room_w, room_h) = (max_width as f64 - 2.0, height as f64 - 2.0);
    let k = (room_w / ink.width()).min(room_h / ink.height()).min(1.0);
    // Every name sits on the same line, so a list of them reads as one, unless its letters reach too far up or down for that.
    let line = (height as f64 * 0.68).clamp(1.0 - ink.y0 * k, (height as f64 - 1.0 - ink.y1 * k).max(1.0 - ink.y0 * k));
    let width = ((ink.width() * k).ceil() as u32 + 2).min(max_width);
    let (w, h) = (u16::try_from(width).ok()?, u16::try_from(height).ok()?);
    let mut ctx = RenderContext::new(w, h);
    ctx.set_transform(Affine::translate((1.0 - ink.x0 * k, line)) * Affine::scale(k));
    ctx.set_fill_rule(Fill::NonZero);
    ctx.set_paint(AlphaColor::<Srgb>::new([1.0, 1.0, 1.0, 1.0]));
    ctx.fill_path(&path);
    ctx.flush();
    let mut pm = Pixmap::new(w, h);
    ctx.render_with(&mut pm, &mut Resources::new(), RasterizerSettings { render_mode: RenderMode::OptimizeQuality, ..Default::default() });
    Some(NamePicture { width, height, alpha: pm.data_as_u8_slice().chunks_exact(4).map(|p| p[3]).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_drawn_in_its_own_font_and_fits() {
        let name = |f: &str, w: u32| match font_look(f, 17.0, w, 28) {
            Some(FontLook::Name(p)) => p,
            other => panic!("{f}: {other:?}"),
        };
        let (a, b) = (name("Nunito", 300), name("Inter", 300));
        for p in [&a, &b] {
            assert_eq!(p.alpha.len(), (p.width * p.height) as usize);
            assert!(p.alpha.iter().any(|v| *v > 200), "there is ink in it");
        }
        assert_ne!(a, b);
        let small = name("Nunito", 24);
        assert!(small.width <= 24 && small.alpha.iter().any(|v| *v > 60), "a long name is drawn smaller, not cut");
    }

    #[test]
    fn a_font_that_is_not_here_has_no_picture() {
        assert_eq!(font_look("No Such Font At All", 17.0, 300, 28), None);
    }

    /// How long the pictures take over every font here: `cargo test -p fl-text --release every_name -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn every_name_timed() {
        let t = std::time::Instant::now();
        let all = crate::fonts::system_fonts();
        println!("{} fonts found in {:?}", all.len(), t.elapsed());
        let (mut plain, mut times, mut sampled) = (Vec::new(), Vec::new(), 0);
        for f in all {
            let t = std::time::Instant::now();
            match font_look(f, 17.0, 300, 28) {
                Some(FontLook::Name(_)) => {}
                Some(FontLook::Sample(_)) => sampled += 1,
                None => plain.push(f.as_str()),
            }
            times.push((t.elapsed(), f.as_str()));
        }
        times.sort();
        println!("middle {:?}, 99 in 100 under {:?}, slowest {:?}", times[times.len() / 2].0, times[times.len() * 99 / 100].0, &times[times.len() - 3..]);
        println!("{sampled} shown by a sample, {} by name only: {plain:?}", plain.len());
    }
}

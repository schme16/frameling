//! The font file: a TrueType font whose letters are made of exact squares. One art pixel is always the same whole number of font units, so at
//! the artboard's own height in pixels (or 2, 3... times it) every art pixel lands on whole screen pixels.

use crate::chars;
use crate::glyphs::{Glyph, Letters};
use crate::info::FontInfo;
use crate::layout::{place, Fit, Place};
use crate::trace::outlines;
use kurbo::BezPath;
use write_fonts::tables::cmap::Cmap;
use write_fonts::tables::gasp::{Gasp, GaspRange, GaspRangeBehavior};
use write_fonts::tables::glyf::{Bbox, Glyph as FontGlyph, GlyfLocaBuilder, SimpleGlyph};
use write_fonts::tables::gpos::{builders::{PairPosBuilder, ValueRecordBuilder}, Gpos, PositionLookup, PositionLookupList};
use write_fonts::tables::head::{Flags, Head, MacStyle};
use write_fonts::tables::hhea::Hhea;
use write_fonts::tables::hmtx::{Hmtx, LongMetric};
use write_fonts::tables::layout::{builders::Builder, Feature, FeatureList, FeatureRecord, LangSys, Lookup, LookupFlag, Script, ScriptList, ScriptRecord};
use write_fonts::tables::loca::LocaFormat;
use write_fonts::tables::maxp::Maxp;
use write_fonts::tables::name::{Name, NameRecord};
use write_fonts::tables::os2::{Os2, SelectionFlags};
use write_fonts::tables::post::Post;
use write_fonts::tables::variations::ivs_builder::VariationStoreBuilder;
use write_fonts::types::{FWord, Fixed, GlyphId, GlyphId16, LongDateTime, NameId, Tag, UfWord};
use write_fonts::{FontBuilder, OffsetMarker};

/// The SIL Open Font Licence, as the font itself says it.
pub const OFL: &str = "This Font Software is licensed under the SIL Open Font License, Version 1.1. This license is available with a FAQ at: https://openfontlicense.org";
pub const OFL_URL: &str = "https://openfontlicense.org";

/// Font units in one art pixel, for artboards this tall: 64, or fewer for very tall ones (a font's em has a limit).
pub fn units_per_pixel(height: u32) -> i32 {
    let mut u = 64;
    while u > 1 && height as i32 * u > 16384 {
        u /= 2;
    }
    u
}

/// The name programs use inside: plain letters, digits and hyphens.
pub fn postscript_name(info: &FontInfo) -> String {
    let plain: String = info.family().chars().filter(char::is_ascii_alphanumeric).take(48).collect();
    format!("{}-{}", if plain.is_empty() { "MyFont" } else { &plain }, info.style().replace(' ', ""))
}

/// The box shown for a character the font doesn't have: hollow, as tall as the capitals.
fn missing_box(info: &FontInfo, height: u32) -> Glyph {
    let cap = info.cap.max(3).min(info.baseline.max(3));
    let wide = (cap * 2 / 3).max(3);
    let top = (info.baseline - cap).max(0);
    let rows: Vec<String> = (0..height as i32)
        .map(|y| match y - top {
            r if r == 0 || r == cap - 1 => "#".repeat(wide as usize),
            r if r > 0 && r < cap => format!("#{}#", ".".repeat(wide as usize - 2)),
            _ => ".".repeat(wide as usize),
        })
        .collect();
    Glyph::from_rows(&rows.iter().map(String::as_str).collect::<Vec<_>>())
}

/// `made` is now, in seconds since 1970: the font says when it was made.
pub fn write_ttf(info: &FontInfo, letters: &Letters, made: i64) -> Result<Vec<u8>, String> {
    let odd = |e: &dyn std::fmt::Display| format!("The font file couldn't be put together: {e}");
    if letters.drawn() == 0 {
        return Err("Nothing is drawn yet. Draw a letter or two first.".into());
    }
    let tall = letters.by_char.values().map(|g| g.h).max().unwrap_or(1);
    let u = units_per_pixel(tall);
    let em = (tall as i32 * u).max(16);
    let missing = letters.missing.clone().unwrap_or_else(|| missing_box(info, tall));
    let fit = Fit::of(info, letters);
    let mut missing_at = place(info, Fit::default(), '\0', &missing);
    if let Some((_, wide)) = fit.mono {
        missing_at.advance = wide + info.spacing;
    }

    // The glyphs in order: the missing box first, as every font has it, then by character.
    let all: Vec<(Option<char>, &Glyph, Place)> = std::iter::once((None, &missing, missing_at)).chain(letters.by_char.iter().map(|(c, g)| (Some(*c), g, place(info, fit, *c, g)))).collect();
    if all.len() > 60_000 {
        return Err("That's more characters than a font file can hold.".into());
    }
    let short = |n: i32| n.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
    let long = |n: i32| n.clamp(0, u16::MAX as i32) as u16;
    let mut glyf = GlyfLocaBuilder::new();
    let (mut metrics, mut bbox): (Vec<LongMetric>, Option<Bbox>) = (Vec::new(), None);
    let (mut most_points, mut most_loops, mut min_right, mut reach) = (0usize, 0usize, i32::MAX, i32::MIN);
    for (_, g, p) in &all {
        let loops = outlines(g);
        let mut path = BezPath::new();
        for l in &loops {
            for (i, (x, y)) in l.iter().enumerate() {
                let at = (((x - p.ink.0 + p.left) * u) as f64, ((info.baseline - y) * u) as f64);
                if i == 0 { path.move_to(at) } else { path.line_to(at) }
            }
            path.close_path();
        }
        let points: usize = loops.iter().map(Vec::len).sum();
        if points > u16::MAX as usize {
            return Err("One of the letters is too detailed for a font file.".into());
        }
        (most_points, most_loops) = (most_points.max(points), most_loops.max(loops.len()));
        let advance = p.advance * u;
        let glyph = if loops.is_empty() { FontGlyph::Empty } else { FontGlyph::Simple(SimpleGlyph::from_bezpath(&path).map_err(|e| odd(&format!("{e:?}")))?) };
        if let Some(b) = glyph.bbox() {
            bbox = Some(bbox.map_or(b, |a| a.union(b)));
            min_right = min_right.min(advance - b.x_max as i32);
            reach = reach.max(b.x_max as i32);
        }
        metrics.push(LongMetric { advance: long(advance), side_bearing: glyph.bbox().map_or(0, |b| b.x_min) });
        glyf.add_glyph(&glyph).map_err(|e| odd(&e))?;
    }
    let (glyf, loca, format) = glyf.build();
    let bbox = bbox.unwrap_or_default();
    let (up, down, gap) = (info.baseline * u, (tall as i32 - info.baseline).max(0) * u, info.line_gap * u);
    let count = all.len() as u16;

    let mut flags = Flags::default();
    flags.insert(Flags::BASELINE_AT_Y_0 | Flags::LSB_AT_X_0);
    let mut mac = MacStyle::default();
    let mut select = SelectionFlags::USE_TYPO_METRICS;
    if info.bold {
        mac |= MacStyle::BOLD;
        select |= SelectionFlags::BOLD;
    }
    if info.italic {
        mac |= MacStyle::ITALIC;
        select |= SelectionFlags::ITALIC;
    }
    if !info.bold && !info.italic {
        select |= SelectionFlags::REGULAR;
    }
    // Font dates count from 1904.
    let when = LongDateTime::new(made + 2_082_844_800);
    let head = Head::new(Fixed::from_f64(1.0), 0, flags, em as u16, when, when, bbox.x_min, bbox.y_min, bbox.x_max, bbox.y_max, mac, tall.min(u16::MAX as u32) as u16, (format == LocaFormat::Long) as i16);
    let widest = metrics.iter().map(|m| m.advance).max().unwrap_or(0);
    let hhea = Hhea::new(FWord::new(short(up)), FWord::new(short(-down)), FWord::new(short(gap)), UfWord::new(widest), FWord::new(metrics.iter().map(|m| m.side_bearing).min().unwrap_or(0)), FWord::new(short(min_right)), FWord::new(short(reach)), 1, 0, 0, count);
    let maxp = Maxp {
        num_glyphs: count,
        max_points: Some(most_points as u16),
        max_contours: Some(most_loops as u16),
        max_composite_points: Some(0),
        max_composite_contours: Some(0),
        max_zones: Some(2),
        max_twilight_points: Some(0),
        max_storage: Some(0),
        max_function_defs: Some(0),
        max_instruction_defs: Some(0),
        max_stack_elements: Some(0),
        max_size_of_instructions: Some(0),
        max_component_elements: Some(0),
        max_component_depth: Some(0),
    };
    let inked: Vec<i64> = metrics.iter().filter(|m| m.advance > 0).map(|m| m.advance as i64).collect();
    let edge = |c: Option<char>| c.map_or(0, |c| (c as u32).min(0xFFFF) as u16);
    let has = |lo: char, hi: char| letters.by_char.range(lo..=hi).next().is_some();
    let os2 = Os2 {
        x_avg_char_width: (inked.iter().sum::<i64>() / inked.len().max(1) as i64) as i16,
        us_weight_class: if info.bold { 700 } else { 400 },
        us_width_class: 5,
        fs_type: 0,
        y_subscript_x_size: short(em / 2),
        y_subscript_y_size: short(em / 2),
        y_subscript_y_offset: short(em / 8),
        y_superscript_x_size: short(em / 2),
        y_superscript_y_size: short(em / 2),
        y_superscript_y_offset: short(em / 3),
        y_strikeout_size: short(u),
        y_strikeout_position: short(info.x / 2 * u + u),
        panose_10: [2, 0, if info.bold { 8 } else { 5 }, if info.mono { 9 } else { 0 }, 0, 0, 0, 0, 0, 0],
        ul_unicode_range_1: (has(' ', '~') as u32) | (has('\u{a0}', 'ÿ') as u32) << 1 | (has('Ā', 'ſ') as u32) << 2,
        ul_unicode_range_2: has('\u{2000}', '\u{206f}') as u32,
        ach_vend_id: Tag::new(b"NONE"),
        fs_selection: select,
        us_first_char_index: edge(letters.by_char.keys().next().copied()),
        us_last_char_index: edge(letters.by_char.keys().next_back().copied()),
        s_typo_ascender: short(up),
        s_typo_descender: short(-down),
        s_typo_line_gap: short(gap),
        us_win_ascent: long(up.max(bbox.y_max as i32)),
        us_win_descent: long(down.max(-(bbox.y_min as i32))),
        ul_code_page_range_1: Some(1),
        ul_code_page_range_2: Some(0),
        sx_height: Some(short(info.x * u)),
        s_cap_height: Some(short(info.cap * u)),
        us_default_char: Some(0),
        us_break_char: Some(32),
        us_max_context: Some(if info.pairs.is_empty() { 1 } else { 2 }),
        ..Default::default()
    };
    let mut post = Post::new_v2(all.iter().map(|(c, ..)| c.map_or(".notdef".to_string(), chars::glyph_name)).collect::<Vec<_>>().iter().map(String::as_str));
    post.underline_position = FWord::new(short(-u));
    post.underline_thickness = FWord::new(short(u));
    post.is_fixed_pitch = info.mono as u32;

    let gid = |c: char| all.iter().position(|(x, ..)| *x == Some(c)).map(|i| i as u16);
    let mut map: Vec<(char, GlyphId)> = all.iter().enumerate().filter_map(|(i, (c, ..))| c.map(|c| (c, GlyphId::new(i as u32)))).collect();
    // A space that doesn't break a line is a space to look at, unless somebody drew their own.
    if let (Some(s), None) = (gid(' '), gid('\u{a0}')) {
        map.push(('\u{a0}', GlyphId::new(s as u32)));
    }
    let cmap = Cmap::from_mappings(map).map_err(|e| odd(&e))?;

    let (family, style) = (info.family().to_string(), info.style().to_string());
    let full = if style == "Regular" { family.clone() } else { format!("{family} {style}") };
    let mut words: Vec<(u16, String)> = vec![(1, family), (2, style), (3, format!("1.000;{}", postscript_name(info))), (4, full), (5, "Version 1.000".into()), (6, postscript_name(info))];
    let designer = info.designer.trim();
    if !designer.is_empty() {
        words.insert(0, (0, format!("Copyright {designer}")));
        words.push((9, designer.to_string()));
    }
    match info.licence.trim() {
        "" => {}
        "ofl" => words.extend([(13, OFL.to_string()), (14, OFL_URL.to_string())]),
        own => words.push((13, own.to_string())),
    }
    let name = Name::new(words.into_iter().map(|(id, w)| NameRecord::new(3, 1, 0x409, NameId::new(id), OffsetMarker::new(w))).collect());

    let mut b = FontBuilder::new();
    let add = || -> Result<(), write_fonts::BuilderError> {
        b.add_table(&head)?.add_table(&hhea)?.add_table(&maxp)?.add_table(&os2)?.add_table(&post)?.add_table(&cmap)?.add_table(&name)?.add_table(&glyf)?.add_table(&loca)?;
        b.add_table(&Hmtx::new(metrics, vec![]))?;
        // Smoothing off where a program listens: the squares are meant to be square.
        b.add_table(&Gasp::new(0, 1, vec![GaspRange::new(0xFFFF, GaspRangeBehavior::GASP_GRIDFIT)]))?;
        let mut pairs = PairPosBuilder::default();
        for p in if info.mono { &[] } else { &info.pairs[..] } {
            if let (Some(l), Some(r)) = (gid(p.first), gid(p.second)) {
                pairs.insert_pair(GlyphId16::new(l), ValueRecordBuilder::new().with_x_advance(short(p.by * u)), GlyphId16::new(r), ValueRecordBuilder::new());
            }
        }
        if !pairs.is_empty() {
            let lookup = PositionLookup::Pair(Lookup::new(LookupFlag::empty(), pairs.build(&mut VariationStoreBuilder::new(0))));
            let script = |t: &[u8; 4]| ScriptRecord::new(Tag::new(t), Script::new(Some(LangSys::new(vec![0])), vec![]));
            b.add_table(&Gpos::new(ScriptList::new(vec![script(b"DFLT"), script(b"latn")]), FeatureList::new(vec![FeatureRecord::new(Tag::new(b"kern"), Feature::new(None, vec![0]))]), PositionLookupList::new(vec![lookup])))?;
        }
        Ok(())
    };
    add().map_err(|e| odd(&e))?;
    Ok(b.build())
}

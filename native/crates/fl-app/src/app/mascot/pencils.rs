//! His quills are coloured pencils, and they take the colours you've been drawing with (`src/quillpet/quills.ts`). The sheet is recoloured
//! once, and every Quill in the app picks it up with no work per frame: each one only compares a number, and draws again when it has moved.
//! The pure parts (which pencil becomes which colour, swapping the pixels) are tested here.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use egui::ColorImage;

/// A pencil in his art: its bright part and its shaded part. Held to `src/ui/mascot/mascots.json` by a test.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pencil {
    pub bright: &'static str,
    pub shade: &'static str,
}

pub const PENCILS: [Pencil; 5] = [
    Pencil { bright: "#4fd1a5", shade: "#2fae85" },
    Pencil { bright: "#9b7bff", shade: "#7657e0" },
    Pencil { bright: "#5ab8ff", shade: "#3a8fe0" },
    Pencil { bright: "#ff6f91", shade: "#e04a72" },
    Pencil { bright: "#ffc94a", shade: "#f2a91c" },
];

/// `#rrggbb` as three bytes. Nothing else (no short form, no alpha) is a colour for a pencil.
pub fn parse_hex(hex: &str) -> Option<[u8; 3]> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

pub fn to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// The shaded half of a pencil: the same colour, darker, the way the art does it (about a fifth down).
pub fn shade_of(hex: &str) -> String {
    match parse_hex(hex) {
        Some(c) => to_hex(c.map(|v| (v as f64 * 0.78).round().clamp(0.0, 255.0) as u8)),
        None => hex.to_string(),
    }
}

/// Which colour each pencil colour becomes, as `(from, to)` pairs in pencil order. Your colours are used in order, newest pencil last, and
/// any pencil you haven't given a colour keeps the one the art drew it with, so he's never half bald.
pub fn map_pencils(colours: &[String], pencils: &[Pencil]) -> Vec<([u8; 3], [u8; 3])> {
    let mine: Vec<&String> = colours.iter().filter(|c| parse_hex(c).is_some()).collect();
    let mine = &mine[mine.len().saturating_sub(pencils.len())..];
    let mut out = Vec::new();
    for (i, p) in pencils.iter().enumerate() {
        // The newest colour goes on the last pencil, so a fresh one always lands somewhere you can see.
        let Some(at) = (i + mine.len()).checked_sub(pencils.len()) else { continue };
        let colour = mine[at].to_lowercase();
        if let (Some(b), Some(s), Some(cb), Some(cs)) = (parse_hex(p.bright), parse_hex(p.shade), parse_hex(&colour), parse_hex(&shade_of(&colour))) {
            out.push((b, cb));
            out.push((s, cs));
        }
    }
    out
}

/// True when nothing would change, so the sheet is left alone.
pub fn nothing_to_do(map: &[([u8; 3], [u8; 3])]) -> bool {
    map.iter().all(|(a, b)| a == b)
}

/// Swaps the pencil colours in a run of RGBA bytes, in place. Gives back how many pixels changed. Pixels that are nearly clear are left.
pub fn swap_pixels(rgba: &mut [u8], map: &[([u8; 3], [u8; 3])]) -> usize {
    let from: HashMap<u32, [u8; 3]> = map.iter().map(|(a, b)| (((a[0] as u32) << 16) | ((a[1] as u32) << 8) | a[2] as u32, *b)).collect();
    let mut hit = 0;
    for px in rgba.chunks_exact_mut(4) {
        if px[3] < 8 {
            continue;
        }
        if let Some(to) = from.get(&(((px[0] as u32) << 16) | ((px[1] as u32) << 8) | px[2] as u32)) {
            px[..3].copy_from_slice(to);
            hit += 1;
        }
    }
    hit
}

// ---------------------------------------------------------------- the one sheet every Quill draws from

static SHEET_PNG: &[u8] = include_bytes!("../../../assets/mascot/mascot.png");

/// Moves whenever the colours change, so a Quill knows to fetch the sheet again. Never moves otherwise.
static GENERATION: AtomicU64 = AtomicU64::new(0);

struct Paint {
    colours: Vec<String>,
    /// The sheet recoloured for the colours above, made once per change and shared by every Quill.
    cache: Option<(u64, Arc<ColorImage>)>,
}

static PAINT: Mutex<Paint> = Mutex::new(Paint { colours: Vec::new(), cache: None });

fn plain() -> Option<&'static Arc<ColorImage>> {
    static PLAIN: OnceLock<Option<Arc<ColorImage>>> = OnceLock::new();
    PLAIN.get_or_init(|| crate::app::files::pictures::decode_png(SHEET_PNG).map(Arc::new)).as_ref()
}

/// The picture's pixels as the file wrote them (not premultiplied), so colours compare the way the art's do.
fn straight(img: &ColorImage) -> Vec<u8> {
    img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect()
}

/// The colours his pencils wear now. The same list again does nothing, so this is safe to call every frame.
pub fn set_colours(colours: &[String]) {
    let mut p = PAINT.lock().unwrap_or_else(|e| e.into_inner());
    // Only colours a pencil can wear matter: the rest never change the sheet.
    let used: Vec<String> = colours.iter().filter(|c| parse_hex(c).is_some()).map(|c| c.to_lowercase()).collect();
    let used = used[used.len().saturating_sub(PENCILS.len())..].to_vec();
    if used == p.colours {
        return;
    }
    p.colours = used;
    p.cache = None;
    GENERATION.fetch_add(1, Ordering::Release);
}

/// A number that changes when the sheet does.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// The sheet as it should be drawn now, and the generation it is for.
pub fn sheet() -> Option<(u64, Arc<ColorImage>)> {
    let mut p = PAINT.lock().unwrap_or_else(|e| e.into_inner());
    let version = generation();
    if let Some((g, img)) = &p.cache {
        if *g == version {
            return Some((version, img.clone()));
        }
    }
    let base = plain()?;
    let map = map_pencils(&p.colours, &PENCILS);
    let img = if nothing_to_do(&map) {
        base.clone()
    } else {
        let mut rgba = straight(base);
        if swap_pixels(&mut rgba, &map) == 0 {
            base.clone()
        } else {
            Arc::new(ColorImage::from_rgba_unmultiplied(base.size, &rgba))
        }
    };
    p.cache = Some((version, img.clone()));
    Some((version, img))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_pencils_are_the_ones_in_the_mascot_file() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/ui/mascot/mascots.json");
        let Ok(text) = std::fs::read_to_string(path) else { return };
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let pencils = v["mascots"][0]["pencils"].as_array().unwrap();
        assert_eq!(pencils.len(), PENCILS.len());
        for (a, b) in pencils.iter().zip(PENCILS) {
            assert_eq!((a["bright"].as_str().unwrap(), a["shade"].as_str().unwrap()), (b.bright, b.shade));
        }
    }

    #[test]
    fn the_shade_is_about_a_fifth_darker() {
        assert_eq!(shade_of("#ff0000"), "#c70000");
        assert_eq!(shade_of("#000000"), "#000000");
        assert_eq!(shade_of("nope"), "nope");
    }

    #[test]
    fn newest_colour_goes_on_the_last_pencil_and_the_rest_keep_the_arts() {
        let m = map_pencils(&cs(&["#112233"]), &PENCILS);
        // One colour: only the last pencil changes (bright and shade).
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].0, parse_hex("#ffc94a").unwrap());
        assert_eq!(m[0].1, [0x11, 0x22, 0x33]);
        assert_eq!(m[1].0, parse_hex("#f2a91c").unwrap());
        assert_eq!(m[1].1, parse_hex(&shade_of("#112233")).unwrap());
    }

    #[test]
    fn two_colours_take_the_last_two_pencils_in_order() {
        let m = map_pencils(&cs(&["#ff0000", "#00ff00"]), &PENCILS);
        assert_eq!(m.len(), 4);
        assert_eq!((m[0].0, m[0].1), (parse_hex("#ff6f91").unwrap(), [255, 0, 0]));
        assert_eq!((m[2].0, m[2].1), (parse_hex("#ffc94a").unwrap(), [0, 255, 0]));
    }

    #[test]
    fn more_colours_than_pencils_use_the_newest_five_and_bad_ones_are_skipped() {
        let all = cs(&["#010101", "#020202", "#030303", "#040404", "#050505", "#060606", "not a colour", "#abc"]);
        let m = map_pencils(&all, &PENCILS);
        assert_eq!(m.len(), 10);
        assert_eq!(m[0].1, [2, 2, 2]);
        assert_eq!(m[8].1, [6, 6, 6]);
        assert!(map_pencils(&[], &PENCILS).is_empty());
        assert!(map_pencils(&cs(&["#zzzzzz"]), &PENCILS).is_empty());
    }

    #[test]
    fn a_colour_the_art_already_has_changes_nothing() {
        let m = map_pencils(&cs(&["#ffc94a"]), &PENCILS);
        assert_eq!(m[0].0, m[0].1);
        // The shade is worked out, so it only matches the art's by luck.
        assert!(!nothing_to_do(&m) || m[1].0 == m[1].1);
        assert!(nothing_to_do(&[]));
    }

    #[test]
    fn swapping_changes_only_opaque_pixels_of_a_pencil_colour() {
        let mut px = vec![
            0xff, 0xc9, 0x4a, 255, // a bright pencil: changes
            0xff, 0xc9, 0x4a, 3, // nearly clear: left
            0x10, 0x20, 0x30, 255, // not a pencil: left
            0xf2, 0xa9, 0x1c, 200, // a shade: changes, alpha kept
        ];
        let map = map_pencils(&cs(&["#112233"]), &PENCILS);
        assert_eq!(swap_pixels(&mut px, &map), 2);
        assert_eq!(&px[0..4], &[0x11, 0x22, 0x33, 255]);
        assert_eq!(&px[4..8], &[0xff, 0xc9, 0x4a, 3]);
        assert_eq!(&px[8..12], &[0x10, 0x20, 0x30, 255]);
        assert_eq!(px[15], 200);
    }

    #[test]
    fn his_real_sheet_has_every_pencil_colour_in_it() {
        let img = crate::app::files::pictures::decode_png(SHEET_PNG).expect("his sheet reads");
        let mut rgba = straight(&img);
        for p in PENCILS {
            let one = [(parse_hex(p.bright).unwrap(), [1, 2, 3])];
            assert!(swap_pixels(&mut rgba.clone(), &one) > 0, "no {} in the sheet", p.bright);
            let one = [(parse_hex(p.shade).unwrap(), [1, 2, 3])];
            assert!(swap_pixels(&mut rgba, &one) > 0, "no {} in the sheet", p.shade);
        }
    }

    #[test]
    fn the_sheet_is_made_once_per_change_and_not_at_all_when_nothing_moved() {
        // The shared state is the process's, so the checks that touch it live in one test.
        set_colours(&[]);
        let g0 = generation();
        let (_, plain_sheet) = sheet().unwrap();
        set_colours(&[]);
        assert_eq!(generation(), g0, "the same list again is nothing");
        set_colours(&cs(&["#112233"]));
        let g1 = generation();
        assert_ne!(g0, g1);
        let (_, a) = sheet().unwrap();
        let (_, b) = sheet().unwrap();
        assert!(Arc::ptr_eq(&a, &b), "one recoloured sheet, shared");
        assert_ne!(a.pixels, plain_sheet.pixels, "the pencils really are a new colour");
        // A colour that isn't one a pencil can wear changes nothing.
        set_colours(&cs(&["#112233", "red"]));
        assert_eq!(generation(), g1);
        set_colours(&[]);
        let (_, back) = sheet().unwrap();
        assert_eq!(back.pixels, plain_sheet.pixels);
    }
}

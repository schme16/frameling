//! App icon sets and favicons (`src/export/icons.ts`): the size tables, the .ico and .icns containers, the fitting maths and the
//! small text files. Plain functions on bytes and numbers; the pictures are drawn in `run`.

use crate::settings::IconParts;
use serde_json::json;

pub const ICON_PNG_SIZES: [u32; 8] = [16, 32, 48, 64, 128, 256, 512, 1024];
pub const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
/// Mac icon pieces: the four letters say which size, and PNG data goes inside.
pub const ICNS_TYPES: [(&str, u32); 7] = [("icp4", 16), ("icp5", 32), ("icp6", 64), ("ic07", 128), ("ic08", 256), ("ic09", 512), ("ic10", 1024)];
pub const IOS_SIZES: [u32; 13] = [20, 29, 40, 58, 60, 76, 80, 87, 120, 152, 167, 180, 1024];
pub const ANDROID_SIZES: [(&str, u32); 5] = [("mipmap-mdpi", 48), ("mipmap-hdpi", 72), ("mipmap-xhdpi", 96), ("mipmap-xxhdpi", 144), ("mipmap-xxxhdpi", 192)];
pub const PLAY_STORE_SIZE: u32 = 512;
pub const FAVICON_ICO_SIZES: [u32; 3] = [16, 32, 48];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconFile {
    /// Where it sits inside the zip.
    pub path: String,
    pub size: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconPlan {
    /// Every size that has to be drawn, smallest first.
    pub sizes: Vec<u32>,
    pub pngs: Vec<IconFile>,
    pub ico: Option<(String, Vec<u32>)>,
    pub icns: Option<(String, Vec<(&'static str, u32)>)>,
}

fn unique_sorted(mut list: Vec<u32>) -> Vec<u32> {
    list.sort_unstable();
    list.dedup();
    list
}

/// What an app icon set holds, for the parts picked. `base` is the file name without an ending.
pub fn plan_icons(parts: IconParts, base: &str) -> IconPlan {
    let mut pngs = Vec::new();
    if parts.png {
        for size in ICON_PNG_SIZES {
            pngs.push(IconFile { path: format!("png/{base}-{size}.png"), size });
        }
    }
    if parts.mobile {
        for size in IOS_SIZES {
            pngs.push(IconFile { path: format!("ios/icon-{size}.png"), size });
        }
        for (folder, size) in ANDROID_SIZES {
            pngs.push(IconFile { path: format!("android/{folder}/ic_launcher.png"), size });
        }
        pngs.push(IconFile { path: format!("android/play-store-{PLAY_STORE_SIZE}.png"), size: PLAY_STORE_SIZE });
    }
    let mut sizes: Vec<u32> = pngs.iter().map(|p| p.size).collect();
    let mut plan = IconPlan { sizes: vec![], pngs, ico: None, icns: None };
    if parts.ico {
        plan.ico = Some((format!("{base}.ico"), ICO_SIZES.to_vec()));
        sizes.extend(ICO_SIZES);
    }
    if parts.icns {
        plan.icns = Some((format!("{base}.icns"), ICNS_TYPES.to_vec()));
        sizes.extend(ICNS_TYPES.iter().map(|t| t.1));
    }
    plan.sizes = unique_sorted(sizes);
    plan
}

/// A Windows .ico file holding PNG pictures (every Windows since Vista reads them). Sizes of 256 are written as 0.
pub fn build_ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut list: Vec<&(u32, Vec<u8>)> = images.iter().collect();
    list.sort_by_key(|i| i.0);
    let head = 6 + 16 * list.len();
    let mut out = Vec::with_capacity(head + list.iter().map(|i| i.1.len()).sum::<usize>());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(list.len() as u16).to_le_bytes());
    let mut at = head;
    for (size, png) in &list {
        let b = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[b, b, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&(at as u32).to_le_bytes());
        at += png.len();
    }
    for (_, png) in &list {
        out.extend_from_slice(png);
    }
    out
}

/// A Mac .icns file: a header, then each size as its four letters, a length and PNG data.
pub fn build_icns(images: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let total = 8 + images.iter().map(|i| 8 + i.1.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&(total as u32).to_be_bytes());
    for (kind, png) in images {
        out.extend_from_slice(kind.as_bytes());
        out.extend_from_slice(&((8 + png.len()) as u32).to_be_bytes());
        out.extend_from_slice(png);
    }
    out
}

/// The pictures inside an .ico: size, where it starts and how long it is.
pub fn read_ico(b: &[u8]) -> Vec<(u32, usize, usize)> {
    if b.len() < 6 || u16::from_le_bytes([b[0], b[1]]) != 0 || u16::from_le_bytes([b[2], b[3]]) != 1 {
        return vec![];
    }
    let n = u16::from_le_bytes([b[4], b[5]]) as usize;
    (0..n)
        .map(|i| {
            let e = 6 + 16 * i;
            let size = if b[e] == 0 { 256 } else { b[e] as u32 };
            (size, u32::from_le_bytes([b[e + 12], b[e + 13], b[e + 14], b[e + 15]]) as usize, u32::from_le_bytes([b[e + 8], b[e + 9], b[e + 10], b[e + 11]]) as usize)
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Fit,
    Fill,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitBox {
    /// How much the drawing is scaled.
    pub scale: f64,
    /// The scaled drawing's size, in whole pixels.
    pub width: u32,
    pub height: u32,
    /// Where its top left corner goes inside the box (negative when it is cropped).
    pub x: i64,
    pub y: i64,
}

fn round(x: f64) -> f64 {
    crate::clip_play::js_round(x)
}

/// Where a drawing of `w` x `h` sits inside a box. "fit" shows the whole drawing with empty margins; "fill" fills the box and
/// cuts off what sticks out.
pub fn fit_rect(w: f64, h: f64, box_w: f64, box_h: f64, mode: Fit) -> FitBox {
    let scale = if mode == Fit::Fill { (box_w / w).max(box_h / h) } else { (box_w / w).min(box_h / h) };
    let width = round(w * scale).max(1.0);
    let height = round(h * scale).max(1.0);
    FitBox { scale, width: width as u32, height: height as u32, x: round((box_w - width) / 2.0) as i64, y: round((box_h - height) / 2.0) as i64 }
}

pub fn fit_of(s: &crate::settings::ExportSettings) -> Fit {
    if s.icon_fit.as_deref() == Some("fill") { Fit::Fill } else { Fit::Fit }
}

/// The extra files of a favicon set, beside the pictures.
pub struct FaviconPlan {
    pub sizes: Vec<u32>,
    pub ico: (String, Vec<u32>),
    pub pngs: Vec<IconFile>,
}

pub fn plan_favicon() -> FaviconPlan {
    let pngs = vec![
        IconFile { path: "favicon-16x16.png".into(), size: 16 },
        IconFile { path: "favicon-32x32.png".into(), size: 32 },
        IconFile { path: "apple-touch-icon.png".into(), size: 180 },
        IconFile { path: "icon-192.png".into(), size: 192 },
        IconFile { path: "icon-512.png".into(), size: 512 },
    ];
    let mut all: Vec<u32> = pngs.iter().map(|p| p.size).collect();
    all.extend(FAVICON_ICO_SIZES);
    FaviconPlan { sizes: unique_sorted(all), ico: ("favicon.ico".into(), FAVICON_ICO_SIZES.to_vec()), pngs }
}

/// The lines to paste into a page's head.
pub fn favicon_html() -> String {
    [
        "<link rel=\"icon\" href=\"/favicon.ico\" sizes=\"48x48\">",
        "<link rel=\"icon\" type=\"image/png\" sizes=\"32x32\" href=\"/favicon-32x32.png\">",
        "<link rel=\"icon\" type=\"image/png\" sizes=\"16x16\" href=\"/favicon-16x16.png\">",
        "<link rel=\"apple-touch-icon\" href=\"/apple-touch-icon.png\">",
        "<link rel=\"manifest\" href=\"/site.webmanifest\">",
        "",
    ]
    .join("\n")
}

/// The small manifest file that lets Android and browsers find the big icons (`JSON.stringify(m, null, 2)` and a new line).
pub fn favicon_manifest(name: &str) -> String {
    // `slice(0, 12)` counts UTF-16 units, not letters.
    let units: Vec<u16> = name.encode_utf16().collect();
    let short = String::from_utf16_lossy(&units[..units.len().min(12)]);
    let m = json!({
        "name": name,
        "short_name": short,
        "icons": [
            { "src": "/icon-192.png", "sizes": "192x192", "type": "image/png" },
            { "src": "/icon-512.png", "sizes": "512x512", "type": "image/png" },
        ],
    });
    serde_json::to_string_pretty(&m).unwrap_or_default() + "\n"
}

/// A short plain note put in the zip so nobody has to guess where the files go.
pub fn favicon_readme() -> String {
    ["Put these files at the top of your website (next to index.html).", "", "Then paste the lines from head.html into the <head> of each page.", ""].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_holds_what_is_ticked() {
        let all = plan_icons(IconParts { png: true, ico: true, icns: true, mobile: true }, "hero");
        assert_eq!(all.pngs.len(), 8 + 13 + 5 + 1);
        assert_eq!(all.sizes.first(), Some(&16));
        assert_eq!(all.sizes.last(), Some(&1024));
        assert_eq!(all.ico.as_ref().unwrap().0, "hero.ico");
        let none = plan_icons(IconParts { png: false, ico: false, icns: false, mobile: false }, "x");
        assert!(none.sizes.is_empty() && none.pngs.is_empty());
        let def = plan_icons(IconParts::default(), "x");
        assert_eq!(def.pngs[0].path, "png/x-16.png");
        assert!(def.sizes.contains(&24) && def.sizes.contains(&1024));
    }

    #[test]
    fn containers_are_read_back() {
        let ico = build_ico(&[(32, vec![1, 2, 3]), (256, vec![4; 5]), (16, vec![9])]);
        let read = read_ico(&ico);
        assert_eq!(read.iter().map(|r| r.0).collect::<Vec<_>>(), [16, 32, 256]);
        assert_eq!(&ico[read[1].1..read[1].1 + read[1].2], &[1, 2, 3]);
        let icns = build_icns(&[("icp4", vec![7, 7]), ("ic07", vec![8])]);
        assert_eq!(&icns[..4], b"icns");
        assert_eq!(u32::from_be_bytes([icns[4], icns[5], icns[6], icns[7]]) as usize, icns.len());
    }

    #[test]
    fn fitting_in_a_square() {
        let b = fit_rect(200.0, 100.0, 64.0, 64.0, Fit::Fit);
        assert_eq!((b.width, b.height, b.x, b.y), (64, 32, 0, 16));
        let f = fit_rect(200.0, 100.0, 64.0, 64.0, Fit::Fill);
        assert_eq!((f.width, f.height, f.x, f.y), (128, 64, -32, 0));
    }

    #[test]
    fn the_favicon_words() {
        assert!(favicon_manifest("A very long name indeed").contains("\"short_name\": \"A very long \""));
        assert!(favicon_manifest("x").ends_with("}\n"));
        assert_eq!(plan_favicon().sizes, [16, 32, 48, 180, 192, 512]);
    }
}

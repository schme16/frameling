//! The app icon: the icon document is a stage with two pixel layers, "32 px" (the big icon, on the clip `icon32`) and
//! "16 px" (the small one, drawn on a 16 x 16 grid, on the clip `icon16`). Every icon file the app and the installers use
//! is made from those two pictures by whole-number scaling, so the pixels stay crisp.

use fl_doc::doc::cel_at;
use fl_doc::jv::{f, f_or, list, s, s_or_empty, truthy};
use fl_doc::tiles::edit::grid_pixels;
use fl_format::load::Blobs;
use serde_json::Value;

use crate::image::Img;

/// The sizes of the PNG icons the installers take.
pub const ICON_SIZES: [usize; 7] = [16, 32, 48, 64, 128, 256, 512];
/// The size of the big icon picture.
pub const BIG_ICON: usize = 1024;

/// The art at a clip's first frame, at its own grid size (the topmost visible pixel layer with a cel there).
pub fn clip_art(doc: &Value, blobs: &Blobs, clip_name: &str) -> Result<Img, String> {
    let clip = list(doc, "clips").iter().find(|c| s(c, "name") == Some(clip_name)).ok_or_else(|| format!("The icon file has no clip called \"{clip_name}\"."))?;
    let start = f_or(clip, "start", 0.0);
    for l in list(doc, "layers").iter().rev() {
        if !truthy(l.get("visible")) || s(l, "kind") != Some("pixel") {
            continue;
        }
        let Some(cel) = cel_at(l, start).and_then(|i| list(l, "cels").get(i)) else { continue };
        let Some(d) = doc.get("drawings").and_then(|ds| ds.get(s_or_empty(cel, "drawingId"))).filter(|d| s(d, "kind") == Some("pixel")) else { continue };
        let ps = f_or(l, "pixelSize", 1.0);
        let (w, h) = ((f(doc, "width") / ps).ceil() as usize, (f(doc, "height") / ps).ceil() as usize);
        return Ok(Img { w, h, px: grid_pixels(d, blobs, w, h) });
    }
    Err(format!("Nothing is drawn at the start of the \"{clip_name}\" clip."))
}

/// One rect per horizontal run of a colour. Opaque pixels only.
pub fn icon_svg(img: &Img) -> String {
    let colour = |x: usize, y: usize| {
        let i = (y * img.w + x) * 4;
        (img.px[i + 3] != 0).then(|| format!("#{:02x}{:02x}{:02x}", img.px[i], img.px[i + 1], img.px[i + 2]))
    };
    let mut rects = String::new();
    for y in 0..img.h {
        let mut x = 0;
        while x < img.w {
            let c = colour(x, y);
            let mut e = x;
            while e + 1 < img.w && colour(e + 1, y) == c {
                e += 1;
            }
            if let Some(c) = c {
                rects += &format!("<rect x=\"{x}\" y=\"{y}\" width=\"{}\" height=\"1\" fill=\"{c}\"/>", e - x + 1);
            }
            x = e + 1;
        }
    }
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1024\" height=\"1024\" viewBox=\"0 0 {} {}\" shape-rendering=\"crispEdges\">{rects}</svg>\n", img.w, img.h)
}

/// Which picture a size is scaled from: the small one for 16 and 48 (they are whole multiples of its grid), the big one otherwise.
pub fn uses_small(size: usize) -> bool {
    size == 16 || size == 48
}

/// Every icon picture, by file name: `icon.png` (1024), `NxN.png` for each size, and `logo.png` (the big one as it is).
pub fn icon_pictures(big: &Img, small: &Img) -> Vec<(String, Img)> {
    let mut out = vec![("icon.png".to_string(), big.scale(BIG_ICON as f64 / big.w as f64)), ("logo.png".to_string(), big.clone())];
    for size in ICON_SIZES {
        let g = if uses_small(size) { small } else { big };
        out.push((format!("{size}x{size}.png"), g.scale(size as f64 / g.w as f64)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(rows: &[&[[u8; 4]]]) -> Img {
        Img { w: rows[0].len(), h: rows.len(), px: rows.iter().flat_map(|r| r.iter().flatten().copied()).collect() }
    }

    #[test]
    fn svg_joins_runs_of_one_colour_and_skips_clear_pixels() {
        let (r, g, c) = ([255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 0, 0]);
        let svg = icon_svg(&px(&[&[r, r, c, g], &[c, c, c, c]]));
        assert!(svg.contains("viewBox=\"0 0 4 2\""));
        assert!(svg.contains("<rect x=\"0\" y=\"0\" width=\"2\" height=\"1\" fill=\"#ff0000\"/>"));
        assert!(svg.contains("<rect x=\"3\" y=\"0\" width=\"1\" height=\"1\" fill=\"#00ff00\"/>"));
        assert_eq!(svg.matches("<rect").count(), 2);
        assert!(svg.ends_with("</svg>\n"));
    }

    #[test]
    fn pictures_are_the_sizes_the_installers_take() {
        let big = Img::blank(32, 32);
        let small = Img::blank(16, 16);
        let all = icon_pictures(&big, &small);
        let dims: Vec<(String, usize)> = all.iter().map(|(n, i)| (n.clone(), i.w)).collect();
        assert_eq!(dims[0], ("icon.png".into(), 1024));
        assert_eq!(dims[1], ("logo.png".into(), 32));
        for size in ICON_SIZES {
            assert!(dims.contains(&(format!("{size}x{size}.png"), size)), "{size}");
        }
        assert!(all.iter().all(|(_, i)| i.w == i.h));
    }

    #[test]
    fn small_picture_serves_16_and_48_only() {
        assert!(uses_small(16) && uses_small(48));
        assert!(!uses_small(32) && !uses_small(64) && !uses_small(512));
    }
}

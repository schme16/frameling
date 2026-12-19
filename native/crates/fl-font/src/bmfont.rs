//! A bitmap font: every letter on one picture, and a list of where each one is (the BMFont format, which game engines read). The list comes as
//! plain text or as XML, whichever the engine wants.

use crate::glyphs::Letters;
use crate::info::FontInfo;
use crate::layout::{place, Fit};
use fl_export::pack::{pack_sheet, Size};
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// How many picture pixels an art pixel becomes.
    pub scale: u32,
    /// XML rather than plain text.
    pub xml: bool,
    /// Keep the colours the letters were drawn in. Otherwise they are white, so the game can tint them.
    pub colours: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options { scale: 1, xml: false, colours: false }
    }
}

/// See-through pixels round each letter, so a neighbour never bleeds in.
const ROOM: u32 = 1;

/// The list and the picture. `png` is the picture's file name, as the list gives it.
pub fn write_bmfont(info: &FontInfo, letters: &Letters, o: Options, png: &str) -> Result<(String, Vec<u8>), String> {
    if letters.drawn() == 0 {
        return Err("Nothing is drawn yet. Draw a letter or two first.".into());
    }
    let k = o.scale.clamp(1, 16);
    let fit = Fit::of(info, letters);
    let placed: Vec<_> = letters.by_char.iter().map(|(c, g)| (*c, g, place(info, fit, *c, g))).collect();
    let sizes: Vec<Size> = placed.iter().map(|(_, _, p)| if p.ink.2 == 0 { Size { w: 0, h: 0 } } else { Size { w: p.ink.2 as u32 * k + ROOM * 2, h: p.ink.3 as u32 * k + ROOM * 2 } }).collect();
    let inked: Vec<usize> = (0..sizes.len()).filter(|i| sizes[*i].w > 0).collect();
    let sheet = pack_sheet(&inked.iter().map(|i| Size { w: sizes[*i].w, h: sizes[*i].h }).collect::<Vec<_>>(), true, 8192).ok_or("The letters don't fit on one picture. Try a smaller size.")?;
    let (w, h) = (sheet.width, sheet.height);
    let mut rgba = vec![0u8; w as usize * h as usize * 4];
    let mut spot = vec![(0u32, 0u32); sizes.len()];
    for (at, i) in sheet.positions.iter().zip(&inked) {
        let (_, g, p) = &placed[*i];
        spot[*i] = (at.x + ROOM, at.y + ROOM);
        for y in 0..p.ink.3 as u32 * k {
            for x in 0..p.ink.2 as u32 * k {
                let from = ((p.ink.1 as u32 + y / k) * g.w + p.ink.0 as u32 + x / k) as usize;
                if g.ink[from] {
                    let to = ((spot[*i].1 + y) * w + spot[*i].0 + x) as usize * 4;
                    rgba[to..to + 4].copy_from_slice(if o.colours { &g.rgba[from * 4..from * 4 + 4] } else { &[255; 4] });
                }
            }
        }
    }
    let png_bytes = fl_export::pngio::encode_png(&fl_render::golden::Image { width: w, height: h, rgba }).map_err(|e| e.to_string())?;

    let n = k as i32;
    let tall = placed.iter().map(|p| p.1.h as i32).max().unwrap_or(0);
    let mut out = Lines { xml: o.xml, text: String::new() };
    if o.xml {
        out.text.push_str("<?xml version=\"1.0\"?>\n<font>\n");
    }
    let flag = |b: bool| (b as i32).to_string();
    let int = |v: i32| v.to_string();
    out.line("  ", "info", &[("face", Err(info.family().to_string())), ("size", Ok(int(tall * n))), ("bold", Ok(flag(info.bold))), ("italic", Ok(flag(info.italic))), ("charset", Err(String::new())), ("unicode", Ok(int(1))), ("stretchH", Ok(int(100))), ("smooth", Ok(int(0))), ("aa", Ok(int(1))), ("padding", Ok("0,0,0,0".into())), ("spacing", Ok("1,1".into())), ("outline", Ok(int(0)))], true);
    out.line("  ", "common", &[("lineHeight", Ok(int((tall + info.line_gap) * n))), ("base", Ok(int(info.baseline * n))), ("scaleW", Ok(w.to_string())), ("scaleH", Ok(h.to_string())), ("pages", Ok(int(1))), ("packed", Ok(int(0)))], true);
    out.open("pages", None);
    out.line("    ", "page", &[("id", Ok(int(0))), ("file", Err(png.to_string()))], true);
    out.close("pages");
    out.open("chars", Some(placed.len()));
    for (i, (c, _, p)) in placed.iter().enumerate() {
        let (x, y) = spot[i];
        out.line("    ", "char", &[("id", Ok((*c as u32).to_string())), ("x", Ok(x.to_string())), ("y", Ok(y.to_string())), ("width", Ok(int(p.ink.2 * n))), ("height", Ok(int(p.ink.3 * n))), ("xoffset", Ok(int(p.left * n))), ("yoffset", Ok(int(p.ink.1 * n))), ("xadvance", Ok(int(p.advance * n))), ("page", Ok(int(0))), ("chnl", Ok(int(15)))], true);
    }
    out.close("chars");
    let pairs: Vec<_> = if info.mono { vec![] } else { info.pairs.iter().filter(|p| letters.by_char.contains_key(&p.first) && letters.by_char.contains_key(&p.second)).collect() };
    if !pairs.is_empty() {
        out.open("kernings", Some(pairs.len()));
        for p in pairs {
            out.line("    ", "kerning", &[("first", Ok((p.first as u32).to_string())), ("second", Ok((p.second as u32).to_string())), ("amount", Ok(int(p.by * n)))], true);
        }
        out.close("kernings");
    }
    if o.xml {
        out.text.push_str("</font>\n");
    }
    Ok((out.text, png_bytes))
}

/// Writes the same facts either way. A value is `Ok` for a number and `Err` for words, which the plain text puts in quote marks.
struct Lines {
    xml: bool,
    text: String,
}

impl Lines {
    fn line(&mut self, pad: &str, tag: &str, facts: &[(&str, Result<String, String>)], end: bool) {
        if self.xml {
            let _ = write!(self.text, "{pad}<{tag}");
        } else {
            self.text.push_str(tag);
        }
        for (k, v) in facts {
            let _ = match v {
                Ok(v) | Err(v) if self.xml => write!(self.text, " {k}=\"{}\"", v.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")),
                Ok(v) => write!(self.text, " {k}={v}"),
                // Plain text has no way to write a quote mark or a new line inside quote marks.
                Err(v) => write!(self.text, " {k}=\"{}\"", v.replace(['"', '\n', '\r'], "'")),
            };
        }
        self.text.push_str(if self.xml && end { "/>\n" } else if self.xml { ">\n" } else { "\n" });
    }

    fn open(&mut self, tag: &str, count: Option<usize>) {
        match count {
            Some(n) => self.line("  ", tag, &[("count", Ok(n.to_string()))], false),
            None if self.xml => self.line("  ", tag, &[], false),
            None => {}
        }
    }

    fn close(&mut self, tag: &str) {
        if self.xml {
            let _ = writeln!(self.text, "  </{tag}>");
        }
    }
}

//! How much of the page shows through the joins between shapes, before and after the seam fix, for each kind of join (`samples::joins`),
//! measured against the picture drawn 16 times as big and averaged down (the true coverage), and, when today's Canvas2D pictures of the
//! same documents are in `<out>/electron/<kind>.png`, against those too.
//!
//!   cargo run -p fl-render --example seams-joins -- <out dir>
//!
//! "before" is the fix as it stood before it closed see-through joins of different amounts, see-through gradients and see-through shapes
//! whose boxes overlap (`seams::before_seethrough`).
//!
//! Writes `<out>/docs/<kind>.json`, `<out>/<none|before|after|truth>/<kind>.png` and prints a table: for each picture the mean light
//! leak (how much lighter than the truth the page is inside, in levels of 255, over every pixel not at the edge) and how many pixels
//! are lighter by 12 levels or more.

use fl_render::golden::Image;
use fl_render::samples::{joins_in, JOINS};
use fl_render::measure::{draw, leak, truth};
use fl_render::RenderOptions;
use serde_json::Value;

/// The picture drawn with the fix as it was before it closed see-through joins.
fn before(doc: &Value) -> Image {
    fl_render::seams::before_seethrough(|| draw(doc, 1.0, &RenderOptions::default()))
}

fn save(path: &std::path::Path, img: &Image) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&img.rgba).unwrap();
}

fn load(path: &std::path::Path) -> Option<Image> {
    let f = std::fs::File::open(path).ok()?;
    let mut r = png::Decoder::new(std::io::BufReader::new(f)).read_info().ok()?;
    let mut buf = vec![0u8; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    Some(Image { width: info.width, height: info.height, rgba: buf })
}

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "seams-joins".into()));
    println!("{:<18} {:>26} {:>26} {:>26} {:>26}", "", "Canvas2D today", "native, no fix", "native, before", "native, after");
    println!("{:<18} {:>26} {:>26} {:>26} {:>26}", "join", "leak  lines  furthest", "leak  lines  furthest", "leak  lines  furthest", "leak  lines  furthest");
    for (kind, dark) in JOINS.iter().flat_map(|k| [(*k, false), (*k, true)]) {
        let doc = joins_in(kind, dark);
        let kind = &format!("{kind}-{}", if dark { "dark" } else { "light" });
        std::fs::create_dir_all(out.join("docs")).unwrap();
        std::fs::write(out.join("docs").join(format!("{kind}.json")), serde_json::to_string(&doc).unwrap()).unwrap();
        let t = truth(&doc);
        let none = draw(&doc, 1.0, &RenderOptions { seams: false, ..Default::default() });
        let was = before(&doc);
        let now = draw(&doc, 1.0, &RenderOptions::default());
        for (name, img) in [("truth", &t), ("none", &none), ("before", &was), ("after", &now)] {
            save(&out.join(name).join(format!("{kind}.png")), img);
        }
        let cell = |img: Option<&Image>| match img {
            Some(i) if i.width == t.width && i.height == t.height => {
                let l = leak(i, &t);
                format!("{:>8.2} {:>6} {:>9.1}", l.mean, l.lines, l.furthest)
            }
            _ => format!("{:>26}", "-"),
        };
        let electron = load(&out.join("electron").join(format!("{kind}.png")));
        println!("{kind:<18} {:>26} {:>26} {:>26} {:>26}", cell(electron.as_ref()), cell(Some(&none)), cell(Some(&was)), cell(Some(&now)));
    }
}

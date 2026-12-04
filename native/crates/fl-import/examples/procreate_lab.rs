//! Draws each prepared Procreate brush along the path Procreate drew in its own picture of the stroke, for the lab that measures how
//! close a reading comes: `cargo run --release -p fl-import --example procreate_lab -- <dir> <label>`.
//!
//! `<dir>` holds `name.brush` (one brush) and `name.pts.json` (`{ pts: [[x, y, pressure]], w, h, whole }`, traced off Procreate's
//! picture by the lab). Writes `name-<label>.png`: ink 20 on grey 222, like the lab's picture of Procreate's. `TWEAK` is JSON merged
//! over the brush before it is drawn (to try a reading without changing the importer), `ONLY` a regex-free substring of the file name.
//! Prints one line per brush: what the importer made of it.
use fl_dab::dynamics::Sense;
use fl_dab::path::Pt;
use fl_dab::soft::EdgeMode;
use fl_dab::spec::DabBrush;
use fl_dab::stroke::{BufferSurface, DabParams, DabStroke};
use fl_import::brushes::{ImportResult, read_brush_file};
use serde_json::Value;

fn main() {
    let mut a = std::env::args().skip(1);
    let dir = a.next().expect("a folder");
    let label = a.next().expect("a label");
    let only = std::env::var("ONLY").ok();
    let tweak: Option<Value> = std::env::var("TWEAK").ok().and_then(|t| serde_json::from_str(&t).ok());
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".pts.json")).map(|n| n.trim_end_matches(".pts.json").to_string()).collect();
    names.sort();
    let mut meta: Vec<Value> = Vec::new();
    for safe in names {
        if only.as_deref().is_some_and(|o| !safe.contains(o)) {
            continue;
        }
        let bytes = std::fs::read(format!("{dir}/{safe}.brush")).unwrap();
        let pj: Value = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{safe}.pts.json")).unwrap()).unwrap();
        let (w, h) = (pj["w"].as_u64().unwrap() as usize, pj["h"].as_u64().unwrap() as usize);
        let pts: Vec<[f64; 3]> = pj["pts"].as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap(), p[2].as_f64().unwrap()]).collect();
        let whole = pj["whole"].as_bool().unwrap_or(true);
        let b = match read_brush_file(&bytes, "one.brush") {
            ImportResult::Ok { brushes, .. } => brushes.into_iter().next().unwrap(),
            ImportResult::Err { error, .. } => {
                eprintln!("{safe}: {error}");
                continue;
            }
        };
        let mut dab = b.dab.clone();
        // A short picture is the start of a stroke with the pen still down: no end taper yet.
        // A classic (version 0) taper's end is drawn when the pen lifts, which Procreate's picture of the stroke never shows, so `live` has no end taper either.
        let live = pj["live"].as_bool().unwrap_or(false) && std::env::var("ENDON").is_err();
        if (!whole || live) && let Some(t) = dab.get_mut("taper") {
            t["end"] = Value::from(0);
        }
        // `TAPERMUL` scales both taper lengths (to find what each brush wants).
        if let Some(m) = std::env::var("TAPERMUL").ok().and_then(|v| v.parse::<f64>().ok())
            && let Some(t) = dab.get_mut("taper").and_then(|t| t.as_object_mut())
        {
            for k in ["start", "end"] {
                let v = t.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0) * m;
                t.insert(k.into(), Value::from(v));
            }
        }
        // `TAPER` is JSON merged over the brush's taper, when it has one (`{"opacity": 0}`).
        if let Some(Value::Object(tw)) = std::env::var("TAPER").ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            && let Some(t) = dab.get_mut("taper").and_then(|t| t.as_object_mut())
        {
            for (k, v) in tw {
                t.insert(k, v);
            }
        }
        // `DROPROUTES` is a list like `pressure>opacity,speed>opacity`: pen controls left out, to find which readings help.
        if let Ok(list) = std::env::var("DROPROUTES")
            && let Some(Value::Array(rs)) = dab.get_mut("dynamics")
        {
            let drop: Vec<String> = list.split(',').map(|x| x.to_string()).collect();
            rs.retain(|r| !drop.contains(&format!("{}>{}", r["from"].as_str().unwrap_or(""), r["to"].as_str().unwrap_or(""))));
        }
        if let (Some(Value::Object(tw)), Some(o)) = (&tweak, dab.as_object_mut()) {
            for (k, v) in tw {
                o.insert(k.clone(), v.clone());
            }
        }
        // `LAID` is JSON merged over the dual brush's laid brush (`{"size": 0.2}`), to try a size without changing the importer.
        if let Some(Value::Object(lw)) = std::env::var("LAID").ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            && let Some(l) = dab.get_mut("dual").and_then(|d| d.get_mut("laid")).and_then(|l| l.as_object_mut())
        {
            for (k, v) in lw {
                l.insert(k, v);
            }
        }
        let brush = DabBrush::clean(&dab);
        let size = brush.size;
        let flow = brush.flow;
        // The reading is in pixels of a 1060 wide picture, so a narrower picture (a 327 wide one) is drawn on a canvas 1060 wide and
        // shrunk to the picture's size afterwards, which is how Procreate's own picture was made from its one preview canvas.
        let f = if std::env::var("NO_NORM").is_ok() { 1.0 } else { 1060.0 / w as f64 };
        let (bw, bh) = (((w as f64 * f).round() as usize).max(1), ((h as f64 * f).round() as usize).max(1));
        let pts: Vec<[f64; 3]> = pts.iter().map(|p| [p[0] * f, p[1] * f, p[2]]).collect();
        let mut p = DabParams::new(brush, [20, 20, 20, 255], EdgeMode::Smooth);
        p.seed = Some(7.0);
        let mut stroke = DabStroke::new(BufferSurface::new(vec![0; bw * bh * 4], bw, bh), p);
        // `SPEED` is the pen's speed 0 to 1 the whole stroke (Procreate's own thumbnail stroke is about 0.975); the first point is still.
        let speed = std::env::var("SPEED").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.1);
        let speed_first = std::env::var("SPEED").is_ok();
        let mut prev: Option<[f64; 3]> = None;
        for q in &pts {
            if let Some(pr) = prev {
                let n = ((q[0] - pr[0]).hypot(q[1] - pr[1]) / 1.5).ceil().max(1.0) as usize;
                for k in 1..=n {
                    let f = k as f64 / n as f64;
                    let sense = Sense { pressure: Some(pr[2] + (q[2] - pr[2]) * f), speed: Some(speed), ..Sense::default() };
                    stroke.move_to(Pt { x: pr[0] + (q[0] - pr[0]) * f, y: pr[1] + (q[1] - pr[1]) * f }, size, flow, &sense);
                }
            } else {
                let sense = Sense { pressure: Some(q[2]), speed: Some(if speed_first { 0.0 } else { 0.1 }), ..Sense::default() };
                stroke.move_to(Pt { x: q[0], y: q[1] }, size, flow, &sense);
            }
            prev = Some(*q);
        }
        stroke.finish();
        let px = &stroke.surface().pixels;
        // Area average of the ink (alpha) down to the picture's size, then over the grey.
        let mut out = vec![0u8; w * h * 3];
        for y in 0..h {
            let (y0, y1) = ((y * bh) / h, (((y + 1) * bh) / h).max((y * bh) / h + 1).min(bh));
            for x in 0..w {
                let (x0, x1) = ((x * bw) / w, (((x + 1) * bw) / w).max((x * bw) / w + 1).min(bw));
                let (mut sum, mut n) = (0.0, 0.0);
                for yy in y0..y1 {
                    for xx in x0..x1 {
                        sum += px[(yy * bw + xx) * 4 + 3] as f64 / 255.0;
                        n += 1.0;
                    }
                }
                let al = if n > 0.0 { sum / n } else { 0.0 };
                for k in 0..3 {
                    out[(y * w + x) * 3 + k] = js(222.0 * (1.0 - al) + 20.0 * al);
                }
            }
        }
        let f = std::fs::File::create(format!("{dir}/{safe}-{label}.png")).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&out).unwrap();
        println!("{safe}\tsize {size}\tspacing {:.3}\tdual {}\ttaper {}", dab["spacing"].as_f64().unwrap_or(0.0), dab.get("dual").map_or("-".to_string(), |d| d["size"].to_string()), dab.get("taper").map_or("-".to_string(), |t| t.to_string()));
        meta.push(serde_json::json!({ "safe": safe, "name": b.name, "size": size, "dab": dab }));
    }
    std::fs::write(format!("{dir}/meta-{label}.json"), serde_json::to_string_pretty(&meta).unwrap()).unwrap();
}

fn js(v: f64) -> u8 {
    fl_dab::js_round(v).clamp(0.0, 255.0) as u8
}

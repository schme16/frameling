//! Every vector golden drawn through vello_cpu and held to today's picture, with the numbers printed per case (run with
//! `-- --nocapture` for the table; it is also written to native/target/render-report.txt).

use fl_render::golden::{self, Cases};
use fl_render::tolerance::limits_for;
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, RenderOptions, View};

fn render(case: &golden::Case, cases: &Cases) -> (fl_render::Scene, anyhow::Result<golden::Image>) {
    let loaded = case.load_doc(cases).unwrap();
    let doc = &loaded.doc;
    let w = doc["width"].as_f64().unwrap();
    let h = doc["height"].as_f64().unwrap();
    let opts = RenderOptions { background: case.options.background.unwrap_or(true), include_hidden: case.options.include_hidden.unwrap_or(false), camera: case.options.camera.unwrap_or(true), ..Default::default() };
    let scene = build_scene_blobs(doc, &loaded.blobs, case.frame as f64, &opts, &View::export(w, h, case.scale));
    let img = render_cpu(&scene, CpuOptions::default());
    (scene, img)
}

#[test]
fn vector_goldens_through_vello_cpu() {
    let cases = Cases::load().unwrap();
    let mut table = String::from("case                          size      max   mean  beyond%  differs%  verdict\n");
    let (mut pass, mut skipped, mut failed) = (0, 0, Vec::new());
    for c in &cases.cases {
        let (scene, img) = render(c, &cases);
        if !scene.unsupported.is_empty() {
            skipped += 1;
            table += &format!("{:<28} skipped: {}\n", c.name, scene.unsupported.iter().cloned().collect::<Vec<_>>().join("; "));
            continue;
        }
        let img = img.unwrap();
        let gold = c.golden().unwrap();
        let lim = limits_for(c);
        let tol = lim.tol;
        match golden::check(&format!("cpu-{}", c.name), &gold, &img, &tol) {
            Ok(r) if r.mean_diff > lim.max_mean => {
                table += &format!("{:<28} {:>4}x{:<4} {:>4} {:>6.3} {:>7.3} {:>8.2}  FAIL (mean over {})\n", c.name, r.width, r.height, r.max_diff, r.mean_diff, r.share_beyond * 100.0, r.share_differing * 100.0, lim.max_mean);
                failed.push(format!("{}: mean difference {:.3} is over {}", c.name, r.mean_diff, lim.max_mean));
            }
            Ok(r) => {
                pass += 1;
                table += &format!("{:<28} {:>4}x{:<4} {:>4} {:>6.3} {:>7.3} {:>8.2}  ok\n", c.name, r.width, r.height, r.max_diff, r.mean_diff, r.share_beyond * 100.0, r.share_differing * 100.0);
            }
            Err((r, why)) => {
                table += &format!("{:<28} {:>4}x{:<4} {:>4} {:>6.3} {:>7.3} {:>8.2}  FAIL\n", c.name, r.width, r.height, r.max_diff, r.mean_diff, r.share_beyond * 100.0, r.share_differing * 100.0);
                failed.push(why);
            }
        }
    }
    table += &format!("\n{pass} pass, {} fail, {skipped} skipped\n", failed.len());
    let _ = std::fs::create_dir_all(golden::diff_dir());
    let _ = std::fs::write(golden::diff_dir().join("../render-report.txt"), &table);
    println!("{table}");
    assert!(failed.is_empty(), "{} cases are outside their tolerance:\n{}", failed.len(), failed.join("\n"));
}

/// The limits must not be so loose that a real drawing error hides: art shifted by a quarter of a pixel (an error no one would
/// call anti-aliasing; the background stays put) has to fail nearly every case that has edges to compare.
#[test]
fn limits_catch_a_quarter_pixel_shift() {
    let cases = Cases::load().unwrap();
    let (mut tried, mut caught, mut missed) = (0, 0, Vec::new());
    for c in &cases.cases {
        let loaded = c.load_doc(&cases).unwrap();
        let doc = &loaded.doc;
        let view = View::export(doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap(), c.scale);
        let opts = RenderOptions { background: c.options.background.unwrap_or(true), include_hidden: c.options.include_hidden.unwrap_or(false), camera: c.options.camera.unwrap_or(true), ..Default::default() };
        let mut scene = build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &opts, &view);
        let lim = limits_for(c);
        // Only cases that are held to an edge tier, with flat colours (a gradient's own space would need shifting too).
        // The effects cases are held loosely on purpose (a soft edge is not a place for a quarter pixel to show), and so are the kitchen sinks (bones, images and resampled symbols that this shift does not move): their own limits are in tolerance.rs.
        if c.name.starts_with("fx-") || c.name.starts_with("kitchen-sink") || !scene.unsupported.is_empty() || lim.tol.max_channel < 16 || scene.ops.iter().any(|o| matches!(o, fl_render::Op::Fill { paint: fl_render::Paint::Gradient { .. } | fl_render::Paint::Picture(_), .. })) {
            continue;
        }
        let skip = usize::from(opts.background && doc["background"].is_string());
        for op in scene.ops.iter_mut().skip(skip) {
            if let fl_render::Op::Fill { path, .. } = op {
                path.make_mut().apply_affine(kurbo::Affine::translate((0.25, 0.25)));
            }
        }
        let img = render_cpu(&scene, CpuOptions::default()).unwrap();
        let r = golden::compare(&c.golden().unwrap(), &img, &lim.tol).unwrap();
        tried += 1;
        if !r.passes(&lim.tol) || r.mean_diff > lim.max_mean {
            caught += 1;
        } else {
            missed.push(format!("{} (mean {:.2}, {:.3}% beyond)", c.name, r.mean_diff, r.share_beyond * 100.0));
        }
    }
    println!("quarter-pixel shift caught in {caught} of {tried} edge cases; missed: {}", missed.join(", "));
    assert!(caught * 10 >= tried * 9, "only {caught} of {tried} caught; missed: {}", missed.join(", "));
}

/// Writes today's picture and ours of the named cases side by side into the folder in `FL_AB_DIR` (for the board's looks):
/// `FL_AB_DIR=/some/dir cargo test -p fl-render --test vello_goldens -- --ignored ab_pictures`. `FL_AB_CASES` is a comma list.
#[test]
#[ignore]
fn ab_pictures() {
    let Ok(dir) = std::env::var("FL_AB_DIR") else { return };
    let want: Vec<String> = std::env::var("FL_AB_CASES").unwrap_or_else(|_| "fx-pixelate,fx-pixelate-odd".into()).split(',').map(str::to_string).collect();
    let cases = Cases::load().unwrap();
    for name in want {
        let case = cases.case(&name).unwrap();
        let (_, img) = render(case, &cases);
        let ours = img.unwrap();
        ours.write_png(&std::path::Path::new(&dir).join(format!("{name}-native.png"))).unwrap();
        case.golden().unwrap().write_png(&std::path::Path::new(&dir).join(format!("{name}-electron.png"))).unwrap();
    }
}

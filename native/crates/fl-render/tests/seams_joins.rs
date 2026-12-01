//! The seam fix on every kind of join (`samples::joins_in`), measured against the true coverage (`measure`): where shapes meet
//! end to end, along only part of each other's edge (a T), as gradients, as see-through shapes and inside a group, the page's colour
//! must not show through the joins, in either theme. "Before" is the fix as it was, which only found matching edges of flat shapes.

use fl_render::measure::{draw, leak, truth};
use fl_render::samples::{joins_in, JOINS, JOINS_SIZE};
use fl_render::{build_scene, render_cpu, CpuOptions, RenderOptions, View};

#[test]
fn no_join_lets_the_page_show_through_and_the_kinds_the_old_fix_missed_are_closed() {
    let (w, h) = JOINS_SIZE;
    for kind in JOINS {
        for dark in [false, true] {
            let doc = joins_in(kind, dark);
            let name = format!("{kind} ({})", if dark { "dark" } else { "light" });
            let t = truth(&doc);
            let none = leak(&draw(&doc, 1.0, &RenderOptions { seams: false, ..Default::default() }), &t);
            let now = leak(&draw(&doc, 1.0, &RenderOptions::default()), &t);
            // The old fix, run over the drawing's ops.
            let view = View::export(w as f64, h as f64, 1.0);
            let mut scene = build_scene(&doc, 0.0, &RenderOptions { seams: false, ..Default::default() }, &view);
            let bare = build_scene(&doc, 0.0, &RenderOptions { background: false, seams: false, ..Default::default() }, &view);
            let start = scene.ops.len() - bare.ops.len();
            fl_render::seams::fix_legacy(&mut scene.ops, start, &[]);
            let was = leak(&render_cpu(&scene, CpuOptions::default()).unwrap(), &t);
            assert!(none.lines > 100, "{name}: with no fix there are lines to close: {none:?}");
            assert_eq!(now.lines, 0, "{name}: a line is left: {now:?}");
            assert!(now.furthest < 12.0, "{name}: {now:?}");
            assert!(now.mean <= was.mean + 0.02, "{name}: worse than before: {now:?} against {was:?}");
            if kind != "grid" {
                assert!(was.lines > 100 || kind == "translucent" || kind == "nested" || kind == "gradient", "{name}: the old fix should have missed this: {was:?}");
                assert!(now.mean * 2.0 < was.mean, "{name}: not closed enough: {now:?} against {was:?}");
            }
        }
    }
}

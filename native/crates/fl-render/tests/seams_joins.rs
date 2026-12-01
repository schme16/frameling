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
                assert!(was.lines > 100 || ["translucent", "nested", "gradient", "amounts", "triangles", "fades"].contains(&kind), "{name}: the old fix should have missed this: {was:?}");
                assert!(now.mean * 2.0 < was.mean, "{name}: not closed enough: {now:?} against {was:?}");
            }
        }
    }
}

/// The three kinds of see-through join the fix did not close before (see-through shapes of different amounts, see-through gradients,
/// and see-through shapes whose boxes overlap although the shapes do not) are measured against the fix as it stood before, and no kind
/// gets worse.
#[test]
fn the_see_through_joins_are_closed_and_no_kind_is_worse_than_before() {
    for kind in JOINS {
        for dark in [false, true] {
            let doc = joins_in(kind, dark);
            let name = format!("{kind} ({})", if dark { "dark" } else { "light" });
            let t = truth(&doc);
            let before = leak(&fl_render::seams::before_seethrough(|| draw(&doc, 1.0, &RenderOptions::default())), &t);
            let now = leak(&draw(&doc, 1.0, &RenderOptions::default()), &t);
            assert!(now.mean <= before.mean + 1e-9 && now.lines <= before.lines && now.furthest <= before.furthest + 1e-9, "{name}: worse than before: {now:?} against {before:?}");
            if ["amounts", "triangles", "fades"].contains(&kind) {
                assert!(before.lines > 100, "{name}: the fix as it was should leave lines here: {before:?}");
                assert_eq!(now.lines, 0, "{name}: a line is left: {now:?}");
                assert!(now.furthest < 6.0 && now.mean * 3.0 < before.mean, "{name}: not closed enough: {now:?} against {before:?}");
            }
        }
    }
}

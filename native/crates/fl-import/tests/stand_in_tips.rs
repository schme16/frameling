//! The tips drawn to stand in for Procreate's own built in shapes (`standInTip.ts`, held to the same checks as `test/brushes/standInTip.test.ts`).

use fl_import::brushes::stand_in::{StandInTip, stand_in_tip};

fn grid(t: &StandInTip) -> Vec<Vec<f64>> {
    (0..t.h).map(|y| (0..t.w).map(|x| (t.paint)(x, y) / 255.0).collect()).collect()
}

/// The mean difference between neighbours along x (`across` false: along each row) or y (down each column), over the painted part.
fn roughness(g: &[Vec<f64>], down: bool) -> f64 {
    let (mut sum, mut n) = (0.0, 0.0);
    for y in 1..g.len() - 1 {
        for x in 1..g[0].len() - 1 {
            let (here, next) = (g[y][x], if down { g[y + 1][x] } else { g[y][x + 1] });
            if here > 0.0 || next > 0.0 {
                sum += (here - next).abs();
                n += 1.0;
            }
        }
    }
    sum / f64::max(1.0, n)
}

const NAMED: [&str; 6] = ["Brush-Preset-Mess.jpg", "Brush-Preset-Flat-Brush2.jpg", "Brush-Preset-Chinese-Ink.jpg", "Brush-Preset-Paint-Dab-2.jpg", "Acrylic-Dab-6.jpg", "Brush-Preset-Flat-Marker.jpg"];

#[test]
fn every_named_shape_is_drawn_the_same_each_time_with_paint_and_bare_places() {
    for name in NAMED {
        let a = stand_in_tip(name, false).unwrap_or_else(|| panic!("{name}"));
        let b = stand_in_tip(name, false).unwrap();
        let (ga, gb) = (grid(&a), grid(&b));
        assert_eq!(ga, gb, "{name}");
        let flat: Vec<f64> = ga.concat();
        assert!(flat.iter().cloned().fold(0.0, f64::max) > 0.5, "{name}");
        assert!(flat.iter().filter(|v| **v == 0.0).count() as f64 > flat.len() as f64 * 0.02, "{name}");
    }
}

#[test]
fn bristle_tips_run_their_streaks_along_the_stroke() {
    for name in ["Brush-Preset-Mess.jpg", "Brush-Preset-Flat-Brush2.jpg", "Brush-Preset-Flat-Marker.jpg"] {
        let t = stand_in_tip(name, false).unwrap();
        assert!(t.streaks, "{name}");
        let g = grid(&t);
        assert!(roughness(&g, true) > roughness(&g, false) * 2.0, "{name}");
    }
    for name in ["Brush-Preset-Chinese-Ink.jpg", "Brush-Preset-Paint-Dab-2.jpg", "Acrylic-Dab-6.jpg", "Brush-Preset-Blotch.jpg"] {
        assert!(!stand_in_tip(name, false).unwrap().streaks, "{name}");
    }
    let flat = stand_in_tip("Brush-Preset-Flat-Brush2.jpg", false).unwrap();
    assert!(flat.h > flat.w);
}

#[test]
fn oval_is_only_drawn_under_a_soft_paper_and_the_plain_presets_not_at_all() {
    assert!(stand_in_tip("Brush-Preset-Oval.png", false).is_none());
    assert!(stand_in_tip("Brush-Preset-Oval.png", true).is_some());
    for name in ["Brush-Preset-Soft.png", "Brush-Preset-Hard.png", "Brush-Preset-Medium-Hard.png"] {
        assert!(stand_in_tip(name, false).is_none(), "{name}");
    }
}

#[test]
fn the_flat_brush_has_weak_bristles_besides_the_bare_ones() {
    let t = stand_in_tip("Brush-Preset-Flat-Brush2.jpg", false).unwrap();
    // The strongest paint on each row of hairs (4 rows a hair).
    let peaks: Vec<f64> = (0..t.h / 4).map(|hair| (0..t.w).flat_map(|x| (0..4).map(move |k| (x, hair * 4 + k))).map(|(x, y)| (t.paint)(x, y) / 255.0).fold(0.0, f64::max)).collect();
    let top = peaks.iter().cloned().fold(0.0, f64::max);
    let bare = peaks.iter().filter(|p| **p == 0.0).count();
    let weak = peaks.iter().filter(|p| **p > 0.0 && **p < 0.55 * top).count();
    // Not every bristle at one strength: a few at half, and only a few bare rows (Procreate's picture has two thin dotted lines).
    assert!(weak >= 1, "weak {weak}");
    assert!(bare <= peaks.len() / 10, "bare {bare} of {}", peaks.len());
}

#[test]
fn the_dry_papers_are_drawn_the_same_each_time_and_let_most_paint_through() {
    use fl_import::brushes::stand_in::paper_bytes;
    for which in ["dry_acrylic", "clay"] {
        let a = paper_bytes(which);
        assert_eq!(a, paper_bytes(which), "{which}");
        assert_eq!(a.len(), 256 * 256);
        // The paint rises above the paper where its level is lower than the paint: most of the sheet is low, a tail is high.
        let low = a.iter().filter(|v| **v < 128).count() as f64 / a.len() as f64;
        assert!(low > 0.4 && low < 0.95, "{which} low share {low}");
        assert!(a.iter().any(|v| *v > 230) && a.iter().any(|v| *v < 25), "{which}");
    }
}

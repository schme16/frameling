//! A debug check for widget ids used twice. In a debug build egui paints a red box and a "Double use of widget ID" line over a widget
//! whose id another widget already used in the same frame, which looks like a broken overlay to anyone using the app. The words go
//! into the frame's shapes, so a test that draws a panel can read them back and fail when they are there.

use egui::epaint::ClippedShape;
use egui::Shape;

/// The id clash warnings in what a frame drew (one string each), empty when every widget id was its own.
pub fn clashes(shapes: &[ClippedShape]) -> Vec<String> {
    let mut found = Vec::new();
    for s in shapes {
        collect(&s.shape, &mut found);
    }
    found
}

fn collect(shape: &Shape, found: &mut Vec<String>) {
    match shape {
        Shape::Text(t) => {
            let text = t.galley.text();
            if is_warning(text) {
                found.push(text.to_string());
            }
        }
        Shape::Vec(list) => list.iter().for_each(|s| collect(s, found)),
        _ => {}
    }
}

/// egui's two lines: "First use of widget ID ..." and "Double use of widget ID ...", each after a fire mark.
fn is_warning(text: &str) -> bool {
    text.starts_with('\u{1F525}') && (text.contains("Double use of") || text.contains("First use of"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Id, RawInput, Rect, Sense};

    fn run(ids: [&'static str; 2]) -> Vec<String> {
        let ctx = egui::Context::default();
        let mut found = Vec::new();
        for _ in 0..2 {
            let raw = RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(300.0, 200.0))), ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                for id in ids.iter() {
                    let (r, _) = ui.allocate_exact_size(vec2(80.0, 20.0), Sense::hover());
                    ui.interact(r, Id::unique(id), Sense::click());
                }
            });
            found = clashes(&out.shapes);
            out.textures_delta.clear();
        }
        found
    }

    #[test]
    fn two_widgets_with_one_id_are_caught_and_two_with_their_own_are_not() {
        assert!(!run(["same", "same"]).is_empty(), "the clash egui paints is found");
        assert!(run(["one", "two"]).is_empty());
    }

    /// Ids that are the same on purpose: a key for something kept in egui's data, a layer drawn from two places, or the two sides of an
    /// if and else that never both show.
    const SAME_ON_PURPOSE: &[&str] = &["farewell-gone", "dock-context-menu", "help-asked", "help-window", "quest-ring", "rail-scroll-to-tool"];

    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// The cheap half of the check, for the panels a test cannot draw: no file writes the same `Id::unique("words")` for two widgets.
    #[test]
    fn no_file_gives_two_widgets_the_same_written_id() {
        let mut files = Vec::new();
        rust_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut clashes = Vec::new();
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
            for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
                for part in line.split("Id::unique(\"").skip(1) {
                    if let Some(end) = part.find("\")").filter(|e| !part[..*e].contains('"')) {
                        *seen.entry(&part[..end]).or_default() += 1;
                    }
                }
            }
            for (id, n) in seen {
                if n > 1 && !SAME_ON_PURPOSE.contains(&id) {
                    clashes.push(format!("{}: \"{id}\" x{n}", f.display()));
                }
            }
        }
        assert!(clashes.is_empty(), "the same Id::unique words twice in one file: {clashes:?}");
    }
}

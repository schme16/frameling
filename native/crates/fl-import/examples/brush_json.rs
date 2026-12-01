//! Prints what a brush file reads as: `cargo run -p fl-import --example brush_json -- file.abr [index]` writes the saved JSON of one brush
//! (the first, or the one at `index`) and the notes to stderr. For pictures and scripts (`FRAMELING_DAB_DEMO`).
use fl_import::brushes::{ImportResult, read_brush_file};

fn main() {
    let mut a = std::env::args().skip(1);
    let path = a.next().expect("a brush file");
    let at: usize = a.next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let name = std::path::Path::new(&path).file_name().unwrap().to_string_lossy().to_string();
    match read_brush_file(&std::fs::read(&path).unwrap(), &name) {
        ImportResult::Ok { brushes, set_name, .. } => {
            eprintln!("{set_name}: {} brushes, using {}", brushes.len(), brushes[at].name);
            println!("{}", brushes[at].dab);
        }
        ImportResult::Err { error, .. } => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}

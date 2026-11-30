//! Frameling, native. The canvas for now: open a drawing and look at it, pan, zoom, turn, step through the frames and play.

mod app;

use app::canvas::args;
use app::canvas::host::CanvasApp;

fn main() -> eframe::Result {
    env_logger::init();
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let (w, h) = args.size.unwrap_or((1280.0, 800.0));
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default().with_inner_size([w, h]).with_title("Frameling"),
        ..Default::default()
    };
    eframe::run_native("Frameling", options, Box::new(move |cc| Ok(Box::new(CanvasApp::new(cc, args.clone())))))
}

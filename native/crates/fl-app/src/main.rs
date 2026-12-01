//! Frameling, native. The shell (menus, palette, keys, themes) around the canvas: open a drawing and look at it, pan, zoom, turn,
//! step through the frames and play.

mod app;

use app::canvas::args;
use app::host::App;

fn main() -> eframe::Result {
    // The line breaker has no dictionary for Thai or Japanese words and says so in every line; the text is still laid out right.
    env_logger::Builder::from_default_env().filter_module("icu_provider", log::LevelFilter::Off).init();
    // Exporting from the command line needs no window: `frameling drawing.frameling --export out.png`.
    match app::export::cli::parse(std::env::args().skip(1)) {
        Ok(Some(cmd)) => std::process::exit(app::export::cli::run(&cmd)),
        Ok(None) => {}
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    }
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    // FRAMELING_WINDOW=WxH is the shell's screenshot harness asking for a size.
    let env = std::env::var("FRAMELING_WINDOW").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))));
    let (w, h) = args.size.or(env).unwrap_or((1400.0, 900.0));
    // FRAMELING_NO_VSYNC=1 shows frames as soon as they are made, for measuring what the app can do apart from the screen's own pace
    // (a virtual screen under xvfb paces the swap chain; nothing else sets this).
    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    if std::env::var_os("FRAMELING_NO_VSYNC").is_some() {
        wgpu_options.surface.present_mode = eframe::wgpu::PresentMode::AutoNoVsync;
    }
    let options = eframe::NativeOptions {
        wgpu_options,
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default().with_inner_size([w, h]).with_title("Frameling"),
        ..Default::default()
    };
    eframe::run_native("Frameling", options, Box::new(move |cc| Ok(Box::new(App::new(cc, args.clone())))))
}

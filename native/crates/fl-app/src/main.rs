//! Frameling, native. The shell (menus, palette, keys, themes) around the canvas: open a drawing and look at it, pan, zoom, turn,
//! step through the frames and play.

mod app;

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

use app::canvas::args;
use app::host::App;

fn main() -> eframe::Result {
    app::prof::mark_launch();
    // The line breaker has no dictionary for Thai or Japanese words and says so in every line; the text is still laid out right.
    env_logger::Builder::from_default_env().filter_module("icu_provider", log::LevelFilter::Off).init();
    // What git runs for a drawing (`--git-text`, `--git-merge`) needs no window either, and comes first: it is run a lot.
    match app::files::git_cli::parse(std::env::args_os().skip(1)) {
        Ok(Some(cmd)) => std::process::exit(app::files::git_cli::run(&cmd)),
        Ok(None) => {}
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    }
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
    // Hardware drawing switched off (the setting, the gpu-off file or FRAMELING_GPU=off): ask for a software adapter when there is one.
    if app::perf::report::started_off() {
        if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = &mut wgpu_options.wgpu_setup {
            c.native_adapter_selector = Some(std::sync::Arc::new(|adapters, _| {
                adapters.iter().find(|a| a.get_info().device_type == eframe::wgpu::DeviceType::Cpu).or_else(|| adapters.first()).cloned().ok_or_else(|| "no graphics adapter found".to_string())
            }));
        }
    }
    let options = eframe::NativeOptions {
        wgpu_options,
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default().with_inner_size([w, h]).with_title("Frameling"),
        ..Default::default()
    };
    let out = eframe::run_native("Frameling", options, Box::new(move |cc| Ok(Box::new(App::new(cc, args.clone())))));
    // Restart now (Preferences > Performance): the same program, with the same arguments, once this one has closed.
    if app::perf::report::RESTART.load(std::sync::atomic::Ordering::SeqCst) {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).env("FRAMELING_RESTARTED", "1").args(app::help_cmds::restart_args(std::env::args_os().skip(1).collect())).spawn();
        }
    }
    out
}

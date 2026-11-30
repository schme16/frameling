//! Frameling, native. The window, with the shell (themes, menus, palette, keys) in it; the canvas joins it next.

mod app;

use app::shell::Shell;

fn main() -> eframe::Result {
    env_logger::init();
    let size = std::env::var("FRAMELING_WINDOW").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)))).unwrap_or((1400.0, 900.0));
    let options = eframe::NativeOptions { renderer: eframe::Renderer::Wgpu, viewport: egui::ViewportBuilder::default().with_inner_size([size.0, size.1]).with_title("Frameling"), ..Default::default() };
    eframe::run_native("Frameling", options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))))
}

struct App {
    shell: Shell,
}

impl App {
    fn new(ctx: &egui::Context) -> App {
        let mut shell = Shell::new(ctx);
        // For pictures of the shell: a few commands that work, beside the greyed ones.
        if let Some(v) = std::env::var_os("FRAMELING_SHELL_DEMO") {
            shell.register_demo(v == "all", |id| log::info!("ran {id}"));
        }
        App { shell }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shell.begin(&ctx);
        self.shell.top_bar(ui);
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(self.shell.palette().canvas_bg)).show(ui, |_ui| {});
        self.shell.overlays(&ctx);
    }
}

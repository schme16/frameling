//! Frameling, native. For now just an empty window: the app grows here once the file and the renderer are in.

fn main() -> eframe::Result {
    env_logger::init();
    let options = eframe::NativeOptions { renderer: eframe::Renderer::Wgpu, ..Default::default() };
    eframe::run_native("Frameling", options, Box::new(|_cc| Ok(Box::new(App))))
}

struct App;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.heading("Frameling");
    }
}

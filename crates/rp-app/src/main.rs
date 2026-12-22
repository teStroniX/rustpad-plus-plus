#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

struct App;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.label("Rustpad++");
    }
}

fn main() -> eframe::Result {
    eframe::run_native(
        "Rustpad++",
        eframe::NativeOptions::default(),
        Box::new(|_| Ok(Box::new(App))),
    )
}

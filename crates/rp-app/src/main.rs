#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod app;
mod cli;
mod commands;
mod compare;
mod complete;
mod csv;
mod diff;
mod documents;
mod files;
mod filetypes;
mod filter;
mod folder_replace;
mod folder_search;
mod follow;
mod fonts;
mod fsutil;
mod fuzzy;
mod git;
mod history;
mod http;
mod i18n;
mod icon;
mod input;
mod instance;
mod jobs;
mod json;
mod jwt;
mod lifecycle;
#[cfg(target_os = "macos")]
mod macos;
mod macros;
mod markdown;
mod outline;
mod pick;
mod platform;
mod prompts;
mod quick;
mod quick_open;
mod relocate;
mod rename;
mod run;
mod scm;
mod sealing;
mod search;
mod session;
mod settings;
mod shell;
mod sidebar;
mod snippets;
mod terminal;
#[cfg(test)]
mod tests;
mod theme;
mod themes;
mod tidy;
mod toasts;
mod ui;
mod update;
mod vault;

use app::{App, Config};
use std::time::Duration;

fn main() -> eframe::Result {
    #[cfg(not(windows))]
    platform::learn_path();
    let data_dir = settings::data_dir(|k| std::env::var_os(k));
    let cwd = std::env::current_dir().unwrap_or_default();
    let mut args = cli::parse(std::env::args_os().skip(1), &cwd);
    // Yeni sürüm eski bir pencereye katılmaz.
    args.new_window |= update::wait_for_previous();
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        std::thread::spawn(move || update::clean(&exe));
    }
    let server = match instance::start(&data_dir, &args.targets, args.new_window) {
        instance::Start::Forwarded => return Ok(()),
        instance::Start::Own(server) => server,
    };
    // Pencere boyutu uygulamadan önce gerekir.
    let state = settings::load::<settings::MachineState>(&data_dir.join("state.toml")).value;
    let [w, h] = state
        .window
        .filter(|s| s.iter().all(|v| (300.0..=20_000.0).contains(v)))
        .unwrap_or([1100.0, 720.0]);
    #[cfg(target_os = "macos")]
    macos::install();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rustpad++")
            .with_app_id("rustpad-plus-plus")
            .with_inner_size([w, h])
            .with_min_inner_size([480.0, 300.0])
            .with_maximized(state.maximized)
            .with_icon(if cfg!(target_os = "macos") {
                // Dock, uygulama paketinin simgesini gösterir.
                egui::IconData::default()
            } else {
                icon::app_icon()
            }),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Rustpad++",
        options,
        Box::new(move |cc| {
            Ok(Box::new(App::new(
                &cc.egui_ctx,
                Config {
                    data_dir,
                    targets: args.targets,
                    server,
                    dialogs: Box::new(files::NativeDialogs),
                    watch_interval: Duration::from_secs(2),
                },
            )))
        }),
    );
    update::restart();
    result
}

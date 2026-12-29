#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod gamepad;
mod launcher;
mod model;
mod scan;

fn main() -> eframe::Result<()> {
    let path = directories::ProjectDirs::from("com", "Rudze", "GameLibrary")
        .map(|d| d.config_dir().join("library.json"))
        .unwrap_or_else(|| "library.json".into());
    let lib = model::Library::load(&path);

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Game Library")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 500.0])
            .with_fullscreen(lib.settings.start_fullscreen),
        ..Default::default()
    };
    eframe::run_native(
        "Game Library",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, lib, path)))),
    )
}

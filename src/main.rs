#![cfg_attr(windows, windows_subsystem = "windows")]

mod anim;
mod app;
mod eglantine;
mod gamepad;
mod islands;
mod launcher;
mod model;
mod nca;
mod riot;
mod scan;
mod system;
mod theme;

fn main() -> eframe::Result<()> {
    // GAMELIB_LIBRARY lets you use another library file (tests, screenshots).
    let path = std::env::var_os("GAMELIB_LIBRARY").map(std::path::PathBuf::from).unwrap_or_else(|| {
        directories::ProjectDirs::from("com", "Rudze", "GameLibrary")
            .map(|d| d.config_dir().join("library.json"))
            .unwrap_or_else(|| "library.json".into())
    });
    let lib = model::Library::load(&path);

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Game Library")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 500.0])
            .with_fullscreen(lib.settings.start_fullscreen || lib.settings.return_home)
            // macOS: content under a transparent title bar, like native apps.
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false),
        ..Default::default()
    };
    eframe::run_native(
        "Game Library",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, lib, path)))),
    )
}

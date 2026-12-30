#![cfg_attr(windows, windows_subsystem = "windows")]

mod ambient;
mod anim;
mod app;
mod audio;
mod eglantine;
mod fulldex;
mod gamepad;
mod islands;
mod launcher;
mod model;
mod nca;
mod riot;
mod scan;
mod sound;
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

    let fullscreen = lib.settings.start_fullscreen || lib.settings.return_home;
    let mut viewport = eframe::egui::ViewportBuilder::default();
    if !fullscreen {
        // On Windows this size would also shrink the fullscreen window.
        viewport = viewport.with_inner_size(app::WINDOW_SIZE);
    }
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_title("Game Library")
            .with_min_inner_size([800.0, 500.0])
            .with_fullscreen(fullscreen)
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

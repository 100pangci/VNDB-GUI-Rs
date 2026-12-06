#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod app_version;
mod appearance;
mod config;
mod context_menu;
mod dialogs;
mod filename;
mod fonts;
mod releases;
mod view;
mod vndb;

use cpui::{Bitmap, Options};

fn main() -> Result<(), cpui::Error> {
    let app = app::Generator::new(config::load().unwrap_or_default());
    let version = app_version::get_app_version();
    let title = format!("VNDB 文件名生成器 v{}", version.trim_start_matches('v'));
    let (light, dark) = app.themes();
    let mut options = Options::new(title)
        .size(960, 820)
        .min_size(840, 740)
        .locale(cpui::Locale::zh_cn())
        .fonts(fonts::desktop_fonts())
        .appearance(app.appearance)
        .themes(light, dark);
    if let Ok(icon) = Bitmap::from_png(include_bytes!("../icons/64x64.png")) {
        options = options.icon(icon);
    }
    cpui::run(options, app)
}

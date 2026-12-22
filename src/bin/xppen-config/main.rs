//! xppen-config: settings window for xppen-driver.
//!
//! An outline of the tablet sits in the middle; click a control to change
//! what it does. The profile picked at the top is the one the tablet uses.
//! Changes are written to ~/.config/xppen-driver/config.toml as they are
//! made, and the running driver reloads the file.

mod app;
mod bars;
mod binding;
mod editor;
mod service;
mod tablet;
#[cfg(test)]
mod tests;
mod theme;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("XP-Pen Tablet Settings")
            .with_app_id("xppen-config")
            .with_inner_size([1280.0, 760.0])
            .with_min_inner_size([1100.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native(
        "xppen-config",
        options,
        Box::new(|cc| {
            theme::install(&cc.egui_ctx);
            Ok(Box::new(app::App::new(xppen_driver::config::default_path())))
        }),
    )
}

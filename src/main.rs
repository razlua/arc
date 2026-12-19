#![windows_subsystem = "windows"]
mod app;
mod desktop;
mod gpu;
mod media;
mod movie;
mod settings;
mod tray;
mod ui;

use app::Clip;
fn main() {
    if let Err(e) = app::run() {
        rfd::MessageDialog::new()
            .set_title("Arc")
            .set_description(format!("{e:#}"))
            .show();
    }
}

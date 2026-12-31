//! The Radium Notebook window: input, drawing, files and threads (plan Section 11).

// Release builds on Windows open without a console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "app is the only crate that may use files and processes (Section 11)"
)]

mod app;
mod calc_thread;
mod canvas;
mod check_list;
mod commands;
mod comment_dialog;
mod dialogs;
mod export;
mod files;
mod image_dialog;
mod info_dialog;
mod inline_dialog;
mod links;
mod number_dialog;
mod numbering_dialog;
mod page_dialog;
mod page_thread;
mod preview;
mod recovery;
mod reference_dialog;
mod session;
mod strip;
mod theme_dialog;
mod unit_menu;

use eframe::egui;

use app::RadiumApp;
use recovery::{INTERVAL, Recovery};

/// The name that the user sees.
const APP_NAME: &str = "Radium Notebook";
/// Wayland desktops find the icon through the `.desktop` file of this name, so it
/// must match `assets/linux/radium-notebook.desktop`.
const APP_ID: &str = "radium-notebook";
/// The window icon on X11, Windows and macOS. Wayland does not use it.
const ICON: &[u8] =
    include_bytes!("../../../assets/icon/linux/hicolor/256x256/apps/radium-notebook.png");

fn main() -> eframe::Result {
    // A document can be named on the command line, which is also how the operating
    // system opens a file with this app.
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let recovery = recovery::folder(|name| std::env::var_os(name));
    let icon = eframe::icon_data::from_png_bytes(ICON).expect("the built-in icon is a valid PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(APP_ID)
            .with_icon(icon)
            .with_inner_size([1100.0, 800.0]),
        ..eframe::NativeOptions::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|creation| {
            let recovery = Recovery::new(recovery.as_deref(), INTERVAL);
            Ok(Box::new(RadiumApp::new(&creation.egui_ctx, file, recovery)))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plt_01_the_window_icon_can_be_read() {
        let icon = eframe::icon_data::from_png_bytes(ICON).unwrap();
        assert_eq!((icon.width, icon.height), (256, 256));
    }

    #[test]
    fn plt_01_the_desktop_file_matches_the_app() {
        // The path holds the app ID too: Wayland compares it with the file name.
        let path = format!("../../assets/linux/{APP_ID}.desktop");
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
        let text = std::fs::read_to_string(path).unwrap();
        let has = |line: String| text.lines().any(|l| l == line);
        assert!(has(format!("Name={APP_NAME}")));
        assert!(has(format!("Icon={APP_ID}")));
        assert!(has(format!("StartupWMClass={APP_ID}")));
    }
}

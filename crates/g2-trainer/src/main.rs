//! Grounded 2 trainer window (port of `src/G2.Trainer`).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod controller;
mod hotkeys;
mod icon;
mod keyboard_hook;
mod theme;
mod view;
mod win;

use std::sync::Arc;

use eframe::egui;

use crate::controller::Controller;

const TITLE: &str = "Grounded 2 Trainer";
const ERROR_TITLE: &str = "Grounded 2 Trainer - unexpected error";

/// Stops the host however `main` is left (normal return or a panic unwinding through it).
struct ShutdownGuard(Arc<Controller>);

impl Drop for ShutdownGuard {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

fn main() {
    // Like the C# App's unhandled-exception handler: show the error instead of vanishing silently.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        let thread = std::thread::current();
        // Panics on the worker threads are caught and reported in the footer; only the UI thread is fatal.
        if thread.name() == Some("main") {
            win::error_box(ERROR_TITLE, &info.to_string());
        }
    }));

    let controller = Controller::new();
    let guard = ShutdownGuard(controller.clone());

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size([theme::WINDOW_W, theme::WINDOW_H])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_decorations(false);
    if let Some(icon) = icon::window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };

    let app_controller = controller.clone();
    let result = eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(app::TrainerApp::new(cc, app_controller)))),
    );

    // Closing the window (title-bar button, Alt+F4, taskbar) ends run_native: switch everything off and restore
    // the game's code before the process exits. Also done from App::on_exit; shutdown is idempotent.
    drop(guard);

    if let Err(e) = result {
        win::error_box(ERROR_TITLE, &format!("The window could not be created: {e}"));
        std::process::exit(1);
    }
}

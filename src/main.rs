//! Russian draughts: a game against the computer. Entry point of the application
//! (desktop executable and browser WebAssembly build).
//!
//! All game logic is in the `rucheckers` library and is tested without a window; here
//! there is only the window/canvas, drawing, sound and dialogs.

// A release build for Windows is a windowed program: it opens no console next to the
// window. Debug builds keep the console for diagnostic output.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod gui;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    // A failure has already been reported to the user in their language.
    match gui::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => std::process::ExitCode::FAILURE,
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    gui::run_web();
}

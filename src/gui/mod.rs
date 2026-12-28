//! Graphical interface: the window (or browser canvas), board drawing, side panel,
//! dialogs and sound.

mod app;
mod audio;
mod board;
mod files;
mod fonts;
#[cfg(not(target_arch = "wasm32"))]
mod icon;
mod theme;
#[cfg(not(target_arch = "wasm32"))]
mod window;

#[cfg(not(target_arch = "wasm32"))]
use eframe::egui;
#[cfg(not(target_arch = "wasm32"))]
use rucheckers::i18n::{tr, Lang, Text};
#[cfg(not(target_arch = "wasm32"))]
use rucheckers::settings::{default_settings_path, system_locale, Settings, MIN_WINDOW_SIZE};
#[cfg(not(target_arch = "wasm32"))]
use std::ffi::OsStr;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;

/// The language of the user's account as the operating system reports it.
///
/// Windows and macOS do not put the language into environment variables for programs
/// started from the desktop, so the system is asked directly.
#[cfg(any(windows, target_os = "macos"))]
fn account_locale() -> Option<String> {
    sys_locale::get_locale()
}

/// On Linux the environment variables are the system's way to name the language.
#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
const fn account_locale() -> Option<String> {
    None
}

/// Runs the desktop application and returns after the window is closed.
///
/// # Errors
///
/// Returns the error of the windowing or graphics system if the window cannot be
/// opened. The user has been told about it by then.
#[cfg(not(target_arch = "wasm32"))]
pub fn run() -> eframe::Result<()> {
    let settings_path = default_settings_path();
    // Environment variables come first on every system: they are how a user overrides
    // the language for one program.
    let locale = system_locale().or_else(account_locale);
    let base = Settings::for_locale(locale.as_deref());
    let settings = match &settings_path {
        Some(path) => Settings::load(path, base),
        None => base,
    };
    let lang = settings.lang;

    // An optional command line argument is a game file to open.
    let initial_file = std::env::args_os()
        .nth(1)
        .filter(|arg| !(cfg!(target_os = "macos") && is_process_serial_number(arg)))
        .map(PathBuf::from);

    let viewport = egui::ViewportBuilder::default()
        .with_title(tr(lang, settings.game.text_key()))
        .with_app_id("rucheckers")
        .with_min_inner_size(MIN_WINDOW_SIZE.map(|side| side as f32))
        .with_icon(Arc::new(icon::app_icon()));
    let options = eframe::NativeOptions {
        viewport: window::restore(viewport, &settings.window),
        ..Default::default()
    };
    eframe::run_native(
        "rucheckers",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::CheckersApp::new(
                cc,
                settings,
                settings_path,
                initial_file,
            )))
        }),
    )
    .inspect_err(|error| report_failure(lang, error))
}

/// Whether an argument is the process serial number that older versions of macOS pass
/// to an application started from Finder (`-psn_0_12345`). It is not a file to open.
#[cfg(not(target_arch = "wasm32"))]
fn is_process_serial_number(arg: &OsStr) -> bool {
    arg.as_encoded_bytes().starts_with(b"-psn_")
}

/// Tells the user why the program could not start.
#[cfg(not(target_arch = "wasm32"))]
fn report_failure(lang: Lang, error: &eframe::Error) {
    let message = format!("{}\n\n{error}", tr(lang, Text::StartFailed));
    eprintln!("rucheckers: {message}");
    // A windowed program on Windows has no console to print to.
    #[cfg(windows)]
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(tr(lang, Text::AppTitle))
        .set_description(message)
        .show();
}

// ---------------------------------------------------------------------------
// Browser entrypoint, storage and document helpers (`wasm32`)
// ---------------------------------------------------------------------------

#[cfg(target_arch = "wasm32")]
pub(crate) mod web {
    use super::app;
    use rucheckers::i18n::{tr, Lang, Text};
    use rucheckers::settings::Settings;
    use wasm_bindgen::JsCast;

    /// `localStorage` key for user settings.
    const SETTINGS_STORAGE_KEY: &str = "rucheckers.settings";
    /// Canvas element ID in `index.html`.
    const CANVAS_ID: &str = "rucheckers_canvas";
    /// Loading indicator element ID in `index.html`.
    const LOADING_ID: &str = "loading";
    /// Minimum spare span (alongside or below the square board) needed to show the panel
    /// by default on the first visit.
    const MIN_PANEL_SPAN: f64 = 220.0;
    /// Minimum shorter viewport side needed to show the panel by default on the first visit.
    const MIN_VIEWPORT_SHORT_SIDE: f64 = 340.0;

    /// Starts the application inside the browser canvas.
    pub fn run() {
        let locale = browser_locale();
        let mut base = Settings::for_locale(locale.as_deref());
        if viewport_lacks_panel_room() {
            base.panel = false;
        }
        let settings = load_settings(base);
        let lang = settings.lang;
        set_document_title(tr(lang, settings.game.text_key()));

        wasm_bindgen_futures::spawn_local(async move {
            let Some(canvas) = find_canvas() else {
                show_startup_error(tr(lang, Text::StartFailed), "Canvas element not found");
                return;
            };
            let focus_target = canvas.clone();
            let web_options = eframe::WebOptions::default();
            let result = eframe::WebRunner::new()
                .start(
                    canvas,
                    web_options,
                    Box::new(move |cc| Ok(Box::new(app::CheckersApp::new(cc, settings, None, None)))),
                )
                .await;
            match result {
                Ok(()) => {
                    remove_loading_overlay();
                    // Give the canvas keyboard focus so Enter/Esc work immediately in the
                    // startup dialog without requiring an initial pointer click.
                    let _ = focus_target.focus();
                }
                Err(error) => {
                    let details = format!("{error:?}");
                    web_sys::console::error_1(&format!("rucheckers: {details}").into());
                    show_startup_error(tr(lang, Text::StartFailed), &details);
                }
            }
        });
    }

    /// Reads the preferred UI locale from `navigator.languages` / `navigator.language`.
    fn browser_locale() -> Option<String> {
        let navigator = web_sys::window()?.navigator();
        let languages = navigator.languages();
        for i in 0..languages.length() {
            if let Some(code) = languages.get(i).as_string() {
                if Lang::of_locale(&code).is_some() {
                    return Some(code);
                }
            }
        }
        navigator.language()
    }

    fn viewport_lacks_panel_room() -> bool {
        let Some(window) = web_sys::window() else {
            return false;
        };
        let Some(w) = window.inner_width().ok().and_then(|v| v.as_f64()) else {
            return false;
        };
        let Some(h) = window.inner_height().ok().and_then(|v| v.as_f64()) else {
            return false;
        };
        let short = w.min(h);
        let spare = w.max(h) - short;
        short < MIN_VIEWPORT_SHORT_SIDE || spare < MIN_PANEL_SPAN
    }

    fn local_storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    /// Loads settings from `localStorage`, falling back to `base`.
    pub fn load_settings(base: Settings) -> Settings {
        let Some(storage) = local_storage() else {
            return base;
        };
        match storage.get_item(SETTINGS_STORAGE_KEY) {
            Ok(Some(text)) => Settings::from_text(&text, base),
            _ => base,
        }
    }

    /// Saves settings to `localStorage`.
    pub fn save_settings(settings: &Settings) -> Result<(), String> {
        let Some(storage) = local_storage() else {
            return Err("localStorage is unavailable".to_string());
        };
        storage
            .set_item(SETTINGS_STORAGE_KEY, &settings.to_text())
            .map_err(|err| format!("{err:?}"))
    }

    /// Updates the browser tab title.
    pub fn set_document_title(title: &str) {
        if let Some(document) = web_sys::window().and_then(|w| w.document()) {
            document.set_title(title);
        }
    }

    fn find_canvas() -> Option<web_sys::HtmlCanvasElement> {
        web_sys::window()?
            .document()?
            .get_element_by_id(CANVAS_ID)?
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .ok()
    }

    fn remove_loading_overlay() {
        if let Some(el) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(LOADING_ID))
        {
            el.remove();
        }
    }

    fn show_startup_error(heading: &str, details: &str) {
        if let Some(el) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(LOADING_ID))
        {
            el.set_text_content(Some(&format!("{heading}\n\n{details}")));
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub fn run_web() {
    web::run();
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn the_process_serial_number_is_not_a_file() {
        assert!(is_process_serial_number(OsStr::new("-psn_0_12345")));
        for file in ["game.pdn", "/Users/me/-psn_0_1.pdn", "-psn", "psn_0_1", ""] {
            assert!(!is_process_serial_number(OsStr::new(file)), "{file}");
        }
    }
}

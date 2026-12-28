//! System file dialogs (desktop) and browser file picker/download (`wasm32`).
//!
//! On macOS the dialog must be opened on the main thread and runs the event loop itself.
//! On other desktop systems it runs in a separate thread so the window keeps repainting.
//! In the browser it uses a hidden `<input type="file">` for opening and a `Blob` anchor
//! download for saving.

/// Extension of game files.
pub const EXTENSION: &str = "pdn";

/// What to do with the chosen file.
pub enum FileAction {
    Open,
    /// Save the prepared PDN text.
    Save(String),
}

/// Result of a file dialog and its I/O operation.
pub enum FileJobState {
    /// The user is still choosing or the browser is still reading/writing the file.
    Pending,
    /// The dialog was closed without a choice.
    Cancelled,
    /// A file was chosen and read into memory.
    Opened { label: String, bytes: Vec<u8> },
    /// Reading the chosen file failed.
    OpenFailed { label: String, error: String },
    /// The file was saved successfully.
    Saved,
    /// Writing the chosen file failed.
    SaveFailed { label: String, error: String },
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::{FileAction, FileJobState, EXTENSION};
    use rucheckers::i18n::{tr, Lang, Text};
    use std::path::PathBuf;
    use std::sync::mpsc::{channel, Receiver, TryRecvError};

    /// An open file dialog.
    pub struct FileJob {
        receiver: Receiver<FileJobState>,
    }

    impl FileJob {
        /// Opens the dialog. `default_name` is the file name suggested for saving.
        pub fn start(action: FileAction, lang: Lang, default_name: &str) -> Self {
            let (sender, receiver) = channel();
            let title = tr(
                lang,
                match &action {
                    FileAction::Save(_) => Text::SaveTitle,
                    FileAction::Open => Text::OpenTitle,
                },
            )
            .to_string();
            let filter = tr(lang, Text::PdnFilter).to_string();
            let name = default_name.to_string();
            let run = move || {
                let dialog = rfd::FileDialog::new()
                    .set_title(title)
                    .add_filter(filter, &[EXTENSION]);
                let state = match action {
                    FileAction::Open => match dialog.pick_file() {
                        None => FileJobState::Cancelled,
                        Some(path) => match std::fs::read(&path) {
                            Ok(bytes) => FileJobState::Opened {
                                label: path.display().to_string(),
                                bytes,
                            },
                            Err(error) => FileJobState::OpenFailed {
                                label: path.display().to_string(),
                                error: error.to_string(),
                            },
                        },
                    },
                    FileAction::Save(text) => match dialog.set_file_name(name).save_file() {
                        None => FileJobState::Cancelled,
                        Some(path) => {
                            let path = with_extension(path);
                            match std::fs::write(&path, text) {
                                Ok(()) => FileJobState::Saved,
                                Err(error) => FileJobState::SaveFailed {
                                    label: path.display().to_string(),
                                    error: error.to_string(),
                                },
                            }
                        }
                    },
                };
                let _ = sender.send(state);
            };
            #[cfg(target_os = "macos")]
            run();
            #[cfg(not(target_os = "macos"))]
            {
                // If the thread cannot be created, the channel closes and the dialog counts as
                // cancelled.
                let _ = std::thread::Builder::new()
                    .name("rucheckers-dialog".to_string())
                    .spawn(run);
            }
            Self { receiver }
        }

        /// Checks whether the dialog has finished.
        pub fn poll(&self) -> FileJobState {
            match self.receiver.try_recv() {
                Ok(state) => state,
                Err(TryRecvError::Disconnected) => FileJobState::Cancelled,
                Err(TryRecvError::Empty) => FileJobState::Pending,
            }
        }
    }

    /// Adds the `.pdn` extension if the user gave none.
    fn with_extension(mut path: PathBuf) -> PathBuf {
        if path.extension().is_none() {
            path.set_extension(EXTENSION);
        }
        path
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::{FileAction, FileJobState, EXTENSION};
    use rucheckers::i18n::Lang;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;
    use web_sys::{Blob, BlobPropertyBag, Event, HtmlAnchorElement, HtmlInputElement, Url};

    /// Delay (ms) after the browser window regains focus before treating an unchanged
    /// `<input type="file">` as cancelled (needed for browsers that do not emit `cancel`).
    const FOCUS_CANCEL_DELAY_MS: i32 = 500;
    /// Delay (ms) before revoking a download object URL so asynchronous browser downloads
    /// (Safari, Firefox) have started reading the `Blob`.
    const REVOKE_URL_DELAY_MS: i32 = 30_000;

    type TimerCallback = Closure<dyn FnMut()>;

    /// An active browser file picker or download job.
    pub struct FileJob {
        state: Rc<RefCell<FileJobState>>,
        input: Option<HtmlInputElement>,
        _on_change: Option<Closure<dyn FnMut(Event)>>,
        _on_cancel: Option<Closure<dyn FnMut(Event)>>,
        on_focus: Option<Closure<dyn FnMut(Event)>>,
        focus_timeout: Rc<Cell<Option<i32>>>,
        _focus_timer_cb: Rc<RefCell<Option<TimerCallback>>>,
    }

    impl FileJob {
        /// Starts picking or downloading a PDN file in the browser.
        pub fn start(action: FileAction, _lang: Lang, default_name: &str) -> Self {
            match action {
                FileAction::Save(text) => Self::save_download(default_name, &text),
                FileAction::Open => Self::open_picker(),
            }
        }

        fn save_download(default_name: &str, text: &str) -> Self {
            let name = ensure_extension(default_name);
            let outcome = match trigger_download(&name, text) {
                Ok(()) => FileJobState::Saved,
                Err(error) => FileJobState::SaveFailed { label: name, error },
            };
            Self::finished(outcome)
        }

        fn open_picker() -> Self {
            let Some(window) = web_sys::window() else {
                return Self::finished(FileJobState::Cancelled);
            };
            let Some(document) = window.document() else {
                return Self::finished(FileJobState::Cancelled);
            };
            let Ok(element) = document.create_element("input") else {
                return Self::finished(FileJobState::Cancelled);
            };
            let Ok(input) = element.dyn_into::<HtmlInputElement>() else {
                return Self::finished(FileJobState::Cancelled);
            };
            input.set_type("file");
            input.set_accept(&format!(".{EXTENSION},text/plain"));
            let _ = input.set_attribute("style", "display:none");
            if let Some(body) = document.body() {
                let _ = body.append_child(&input);
            }

            let state = Rc::new(RefCell::new(FileJobState::Pending));
            let chosen = Rc::new(Cell::new(false));

            let state_change = Rc::clone(&state);
            let chosen_change = Rc::clone(&chosen);
            let input_change = input.clone();
            let on_change = Closure::wrap(Box::new(move |_event: Event| {
                chosen_change.set(true);
                let Some(file) = input_change.files().and_then(|files| files.get(0)) else {
                    *state_change.borrow_mut() = FileJobState::Cancelled;
                    return;
                };
                let label = file.name();
                let slot = Rc::clone(&state_change);
                wasm_bindgen_futures::spawn_local(async move {
                    let result = match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
                        Ok(buf) => {
                            let bytes = js_sys::Uint8Array::new(&buf).to_vec();
                            FileJobState::Opened { label, bytes }
                        }
                        Err(err) => FileJobState::OpenFailed {
                            label,
                            error: format!("{err:?}"),
                        },
                    };
                    *slot.borrow_mut() = result;
                });
            }) as Box<dyn FnMut(Event)>);

            let state_cancel = Rc::clone(&state);
            let on_cancel = Closure::wrap(Box::new(move |_event: Event| {
                *state_cancel.borrow_mut() = FileJobState::Cancelled;
            }) as Box<dyn FnMut(Event)>);

            let focus_timeout = Rc::new(Cell::new(None));
            let focus_timer_cb: Rc<RefCell<Option<TimerCallback>>> = Rc::new(RefCell::new(None));
            let state_focus = Rc::clone(&state);
            let chosen_focus = Rc::clone(&chosen);
            let timeout_slot = Rc::clone(&focus_timeout);
            let timer_cb_slot = Rc::clone(&focus_timer_cb);
            let on_focus = Closure::wrap(Box::new(move |_event: Event| {
                if chosen_focus.get() || timeout_slot.get().is_some() {
                    return;
                }
                let state_after_delay = Rc::clone(&state_focus);
                let chosen_after_delay = Rc::clone(&chosen_focus);
                let timeout_done = Rc::clone(&timeout_slot);
                let cb = Closure::wrap(Box::new(move || {
                    timeout_done.set(None);
                    if !chosen_after_delay.get()
                        && matches!(*state_after_delay.borrow(), FileJobState::Pending)
                    {
                        *state_after_delay.borrow_mut() = FileJobState::Cancelled;
                    }
                }) as Box<dyn FnMut()>);
                if let Some(win) = web_sys::window() {
                    if let Ok(handle) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                        cb.as_ref().unchecked_ref(),
                        FOCUS_CANCEL_DELAY_MS,
                    ) {
                        timeout_slot.set(Some(handle));
                    }
                }
                *timer_cb_slot.borrow_mut() = Some(cb);
            }) as Box<dyn FnMut(Event)>);

            let _ = input.add_event_listener_with_callback("change", on_change.as_ref().unchecked_ref());
            let _ = input.add_event_listener_with_callback("cancel", on_cancel.as_ref().unchecked_ref());
            let _ = window.add_event_listener_with_callback("focus", on_focus.as_ref().unchecked_ref());
            input.click();

            Self {
                state,
                input: Some(input),
                _on_change: Some(on_change),
                _on_cancel: Some(on_cancel),
                on_focus: Some(on_focus),
                focus_timeout,
                _focus_timer_cb: focus_timer_cb,
            }
        }

        fn finished(outcome: FileJobState) -> Self {
            Self {
                state: Rc::new(RefCell::new(outcome)),
                input: None,
                _on_change: None,
                _on_cancel: None,
                on_focus: None,
                focus_timeout: Rc::new(Cell::new(None)),
                _focus_timer_cb: Rc::new(RefCell::new(None)),
            }
        }

        /// Checks whether the browser file operation has completed.
        pub fn poll(&self) -> FileJobState {
            std::mem::replace(&mut *self.state.borrow_mut(), FileJobState::Pending)
        }
    }

    impl Drop for FileJob {
        fn drop(&mut self) {
            if let Some(input) = self.input.take() {
                input.remove();
            }
            if let Some(window) = web_sys::window() {
                if let Some(on_focus) = self.on_focus.take() {
                    let _ = window
                        .remove_event_listener_with_callback("focus", on_focus.as_ref().unchecked_ref());
                }
                if let Some(handle) = self.focus_timeout.take() {
                    window.clear_timeout_with_handle(handle);
                }
            }
        }
    }

    fn trigger_download(file_name: &str, text: &str) -> Result<(), String> {
        let window = web_sys::window().ok_or_else(|| "window unavailable".to_string())?;
        let document = window
            .document()
            .ok_or_else(|| "document unavailable".to_string())?;
        let parts = js_sys::Array::of1(&wasm_bindgen::JsValue::from_str(text));
        let bag = BlobPropertyBag::new();
        bag.set_type("text/plain;charset=utf-8");
        let blob = Blob::new_with_str_sequence_and_options(&parts, &bag).map_err(|err| format!("{err:?}"))?;
        let url = Url::create_object_url_with_blob(&blob).map_err(|err| format!("{err:?}"))?;
        let anchor: HtmlAnchorElement = document
            .create_element("a")
            .map_err(|err| format!("{err:?}"))?
            .dyn_into()
            .map_err(|err| format!("{err:?}"))?;
        anchor.set_href(&url);
        anchor.set_download(file_name);
        let _ = anchor.set_attribute("style", "display:none");
        if let Some(body) = document.body() {
            let _ = body.append_child(&anchor);
            anchor.click();
            anchor.remove();
        } else {
            anchor.click();
        }
        // Revoke asynchronously: in Safari and Firefox `anchor.click()` starts reading the
        // Blob URL on a later event-loop turn, so immediate revocation breaks the download.
        let revoke = Closure::once_into_js(move || {
            let _ = Url::revoke_object_url(&url);
        });
        if window
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                revoke.unchecked_ref(),
                REVOKE_URL_DELAY_MS,
            )
            .is_err()
        {
            // Nothing else can be done if timers are unavailable.
        }
        Ok(())
    }

    fn ensure_extension(name: &str) -> String {
        if name.to_ascii_lowercase().ends_with(&format!(".{EXTENSION}")) {
            name.to_string()
        } else {
            format!("{name}.{EXTENSION}")
        }
    }
}

pub use imp::FileJob;

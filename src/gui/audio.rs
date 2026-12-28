//! Sound playback. The signals are synthesized in the library (`rucheckers::sound`);
//! here they are only sent to the sound device.
//!
//! On desktop targets the device is opened in a separate thread at the first sound.
//! In the browser (`wasm32`) sounds are played through the Web Audio API, unlocked on
//! the first DOM user gesture so delayed landing sounds and the computer's opening move
//! are audible in Safari, iOS Safari, Chrome and Firefox.

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use rodio::buffer::SamplesBuffer;
    use rodio::{OutputStream, OutputStreamHandle};
    use rucheckers::sound::{synthesize, Sound, SAMPLE_RATE};
    use std::collections::HashMap;
    use std::sync::mpsc::{channel, Sender};
    use std::thread;
    use std::time::{Duration, Instant};

    /// Pause between attempts to open the sound device after a failure.
    const RETRY_AFTER: Duration = Duration::from_secs(10);

    /// Sound player.
    pub struct Audio {
        sender: Option<Sender<Sound>>,
    }

    impl Audio {
        /// Creates a player. The sound device is not opened yet.
        pub fn new() -> Self {
            let (sender, receiver) = channel::<Sound>();
            let worker = move || {
                let bank: HashMap<Sound, Vec<f32>> = Sound::ALL.iter().map(|&s| (s, synthesize(s))).collect();
                // The output stream must live while a sound plays, and it cannot leave its thread.
                let mut output: Option<(OutputStream, OutputStreamHandle)> = None;
                let mut last_failure: Option<Instant> = None;
                for sound in receiver {
                    if output.is_none() && last_failure.is_none_or(|at| at.elapsed() >= RETRY_AFTER) {
                        match OutputStream::try_default() {
                            Ok(pair) => output = Some(pair),
                            Err(_) => last_failure = Some(Instant::now()),
                        }
                    }
                    let Some((_, handle)) = &output else { continue };
                    let Some(samples) = bank.get(&sound) else { continue };
                    let source = SamplesBuffer::new(1, SAMPLE_RATE, samples.clone());
                    if handle.play_raw(source).is_err() {
                        // The device is gone: it will be opened again at the next sound.
                        output = None;
                        last_failure = Some(Instant::now());
                    }
                }
            };
            let spawned = thread::Builder::new()
                .name("rucheckers-audio".to_string())
                .spawn(worker);
            Self {
                sender: spawned.ok().map(|_| sender),
            }
        }

        /// Informs the player whether sound is enabled (used on `wasm32` for gesture unlock).
        #[allow(clippy::unused_self)]
        pub const fn set_enabled(&self, _enabled: bool) {}

        /// Queues a sound for playback.
        pub fn play(&self, sound: Sound) {
            if let Some(sender) = &self.sender {
                let _ = sender.send(sound);
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use rucheckers::sound::{synthesize, Sound, SAMPLE_RATE};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;
    use web_sys::{AudioBuffer, AudioContext, AudioContextState, Event};

    const GESTURE_EVENTS: [&str; 3] = ["pointerdown", "touchend", "keydown"];

    struct WebAudioState {
        context: Option<AudioContext>,
        buffers: HashMap<Sound, AudioBuffer>,
        enabled: bool,
        primed: bool,
        failed: bool,
    }

    impl WebAudioState {
        fn ensure_context(&mut self) -> Option<AudioContext> {
            if self.failed {
                return None;
            }
            if self.context.is_none() {
                if let Ok(ctx) = AudioContext::new() {
                    self.context = Some(ctx);
                } else {
                    self.failed = true;
                    return None;
                }
            }
            self.context.clone()
        }

        /// Creates/resumes the `AudioContext` inside a user gesture and plays a 1-sample
        /// silent buffer once so iOS/macOS Safari unlocks audio output before delayed move
        /// sounds fire. Returns `true` once the context has reached `Running`.
        fn unlock(&mut self) -> bool {
            if !self.enabled || self.failed {
                return false;
            }
            let Some(ctx) = self.ensure_context() else {
                return false;
            };
            if ctx.state() == AudioContextState::Suspended {
                let _ = ctx.resume();
            }
            if !self.primed {
                if let Ok(silent) = ctx.create_buffer(1, 1, SAMPLE_RATE as f32) {
                    if let Ok(source) = ctx.create_buffer_source() {
                        source.set_buffer(Some(&silent));
                        if source.connect_with_audio_node(&ctx.destination()).is_ok()
                            && source.start().is_ok()
                        {
                            self.primed = true;
                        }
                    }
                }
            }
            ctx.state() == AudioContextState::Running
        }
    }

    type EventCallback = Closure<dyn FnMut(Event)>;

    /// Sound player backed by the browser Web Audio API.
    pub struct Audio {
        state: Rc<RefCell<WebAudioState>>,
        gesture_listener: Rc<RefCell<Option<EventCallback>>>,
    }

    impl Audio {
        /// Creates a player and attaches a lightweight DOM user-gesture unlocker.
        pub fn new() -> Self {
            let state = Rc::new(RefCell::new(WebAudioState {
                context: None,
                buffers: HashMap::new(),
                enabled: true,
                primed: false,
                failed: false,
            }));
            let gesture_listener: Rc<RefCell<Option<EventCallback>>> = Rc::new(RefCell::new(None));

            if let Some(window) = web_sys::window() {
                let state_for_gesture = Rc::clone(&state);
                let holder = Rc::clone(&gesture_listener);
                let closure = Closure::wrap(Box::new(move |_event: Event| {
                    let running = state_for_gesture.try_borrow_mut().is_ok_and(|mut s| s.unlock());
                    if running {
                        if let Some(cb) = holder.borrow_mut().take() {
                            if let Some(win) = web_sys::window() {
                                for name in GESTURE_EVENTS {
                                    let _ = win.remove_event_listener_with_callback_and_bool(
                                        name,
                                        cb.as_ref().unchecked_ref(),
                                        true,
                                    );
                                }
                            }
                        }
                    }
                }) as Box<dyn FnMut(Event)>);

                for name in GESTURE_EVENTS {
                    let _ = window.add_event_listener_with_callback_and_bool(
                        name,
                        closure.as_ref().unchecked_ref(),
                        true,
                    );
                }
                *gesture_listener.borrow_mut() = Some(closure);
            }

            Self {
                state,
                gesture_listener,
            }
        }

        /// Updates whether sound is enabled so muted sessions never open an `AudioContext`.
        pub fn set_enabled(&self, enabled: bool) {
            if let Ok(mut state) = self.state.try_borrow_mut() {
                state.enabled = enabled;
                if enabled {
                    let _ = state.unlock();
                }
            }
        }

        /// Plays a synthesized sound immediately.
        pub fn play(&self, sound: Sound) {
            let Ok(mut state) = self.state.try_borrow_mut() else {
                return;
            };
            let Some(ctx) = state.ensure_context() else {
                return;
            };
            if ctx.state() == AudioContextState::Suspended {
                let _ = ctx.resume();
            }
            let buffer = if let Some(existing) = state.buffers.get(&sound) {
                existing.clone()
            } else {
                let samples = synthesize(sound);
                let Ok(buf) = ctx.create_buffer(1, samples.len() as u32, SAMPLE_RATE as f32) else {
                    return;
                };
                if buf.copy_to_channel(&samples, 0).is_err() {
                    return;
                }
                state.buffers.insert(sound, buf.clone());
                buf
            };
            let Ok(source) = ctx.create_buffer_source() else {
                return;
            };
            source.set_buffer(Some(&buffer));
            if source.connect_with_audio_node(&ctx.destination()).is_ok() {
                let _ = source.start();
            }
        }
    }

    impl Drop for Audio {
        fn drop(&mut self) {
            if let Some(cb) = self.gesture_listener.borrow_mut().take() {
                if let Some(window) = web_sys::window() {
                    for name in GESTURE_EVENTS {
                        let _ = window.remove_event_listener_with_callback_and_bool(
                            name,
                            cb.as_ref().unchecked_ref(),
                            true,
                        );
                    }
                }
            }
        }
    }
}

pub use imp::Audio;

//! Sound playback. The signals are synthesized in the library (`rucheckers::sound`);
//! here they are only sent to the sound device.
//!
//! On desktop targets the device is opened in a separate thread at the first sound.
//! In the browser (`wasm32`) sounds are played directly through the Web Audio API.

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
    use web_sys::{AudioBuffer, AudioContext, AudioContextState};

    struct WebAudioState {
        context: Option<AudioContext>,
        buffers: HashMap<Sound, AudioBuffer>,
        failed: bool,
    }

    /// Sound player backed by the browser Web Audio API.
    pub struct Audio {
        state: RefCell<WebAudioState>,
    }

    impl Audio {
        /// Creates a player. The `AudioContext` is opened lazily on the first sound.
        pub fn new() -> Self {
            Self {
                state: RefCell::new(WebAudioState {
                    context: None,
                    buffers: HashMap::new(),
                    failed: false,
                }),
            }
        }

        /// Plays a synthesized sound immediately.
        pub fn play(&self, sound: Sound) {
            let mut state = self.state.borrow_mut();
            if state.failed {
                return;
            }
            if state.context.is_none() {
                if let Ok(ctx) = AudioContext::new() {
                    state.context = Some(ctx);
                } else {
                    state.failed = true;
                    return;
                }
            }
            let Some(ctx) = state.context.clone() else {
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
}

pub use imp::Audio;

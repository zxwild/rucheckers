//! Dedicated Web Worker binary for running AI search off the browser UI thread.
//!
//! On desktop targets this binary is an empty stub; the desktop executable spawns OS
//! threads directly.

#[cfg(target_arch = "wasm32")]
fn main() {
    use rucheckers::games::worker::{handle_worker_request, WORKER_MSG_READY, WORKER_MSG_RESULT};
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;
    use web_sys::{DedicatedWorkerGlobalScope, MessageEvent};

    let Ok(scope) = js_sys::global().dyn_into::<DedicatedWorkerGlobalScope>() else {
        return;
    };

    let scope_for_msg = scope.clone();
    let on_message = Closure::wrap(Box::new(move |event: MessageEvent| {
        let Ok(array) = event.data().dyn_into::<js_sys::Uint8Array>() else {
            return;
        };
        let bytes = array.to_vec();
        if bytes.len() < 4 {
            return;
        }
        let job_id = &bytes[..4];
        let payload = &bytes[4..];
        let Some(answer) = handle_worker_request(payload) else {
            return;
        };
        let mut out = Vec::with_capacity(1 + 4 + answer.len());
        out.push(WORKER_MSG_RESULT);
        out.extend_from_slice(job_id);
        out.extend_from_slice(&answer);
        let reply = js_sys::Uint8Array::from(out.as_slice());
        let _ = scope_for_msg.post_message(&reply);
    }) as Box<dyn FnMut(MessageEvent)>);

    scope.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    on_message.forget();

    // Tell the main thread that WASM initialization is complete and messages will be received.
    let ready = js_sys::Uint8Array::from(&[WORKER_MSG_READY][..]);
    let _ = scope.post_message(&ready);
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {}

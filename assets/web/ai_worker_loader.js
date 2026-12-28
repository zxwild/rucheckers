// Classic Web Worker bootstrapper for the Rust AI engine (ai_worker.js + ai_worker_bg.wasm).
// Paths are relative so the bundle works both at root and under a GitHub Pages subpath.
// Byte [2] (`WORKER_MSG_ERROR`) notifies the main thread if initialization fails so the
// game falls back instead of leaving "Computer is thinking..." running forever.
try {
    importScripts("./ai_worker.js");
    wasm_bindgen({ module_or_path: "./ai_worker_bg.wasm" }).catch((err) => {
        console.error("rucheckers ai_worker failed to initialize:", err);
        self.postMessage(new Uint8Array([2]));
    });
} catch (err) {
    console.error("rucheckers ai_worker failed to load:", err);
    self.postMessage(new Uint8Array([2]));
}

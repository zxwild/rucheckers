// Classic Web Worker bootstrapper for the Rust AI engine (ai_worker.js + ai_worker_bg.wasm).
// Paths are relative so the bundle works both at root and under a GitHub Pages subpath.
importScripts("./ai_worker.js");
wasm_bindgen({ module_or_path: "./ai_worker_bg.wasm" }).catch((err) => {
    console.error("rucheckers ai_worker failed to initialize:", err);
});

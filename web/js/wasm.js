export function withBytes(wasm, bytes, fn) {
  const ptr = wasm.alloc(bytes.length);
  if (!ptr && bytes.length) throw Error("Insufficient memory (内存不足)");
  try {
    new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
    return fn(ptr, bytes.length);
  } finally {
    wasm.dealloc(ptr, bytes.length);
  }
}

// A trap stops the module in the middle of a call. Nothing works after it, only
// sram_ptr and sram_len still find what the game has saved. The other calls do
// nothing from then on, instead of trapping again wherever the page makes one:
// it has to stay usable for saving, exporting and saying what happened.
export function guard(exports, stopped) {
  let running = true;
  const calls = {};
  for (const [name, call] of Object.entries(exports)) {
    calls[name] = typeof call !== "function" || name === "sram_ptr" || name === "sram_len" ? call : (...args) => {
      if (!running) return 0;
      try { return call(...args); }
      catch (e) {
        running = false;
        stopped(e);
        throw e;
      }
    };
  }
  return calls;
}

function text(wasm, ptr, len) {
  return new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, ptr, len));
}

export function lastError(wasm) {
  return Error(text(wasm, wasm.last_error_ptr(), wasm.last_error_len()));
}

// What is missing from the game's file, or "".
export function damage(wasm) {
  return text(wasm, wasm.damage_ptr(), wasm.damage_len());
}

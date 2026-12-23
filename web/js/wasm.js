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

export function lastError(wasm) {
  return Error(new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, wasm.last_error_ptr(), wasm.last_error_len())));
}

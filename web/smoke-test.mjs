import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { performance } from "node:perf_hooks";

const root = new URL("../", import.meta.url);
const [binary, rom] = await Promise.all([
  readFile(new URL("dist/web/nes_web.wasm", root)),
  readFile(new URL("test-roms/ntr/instr_test-v5/rom_singles/01-basics.nes", root))
]);
const { instance } = await WebAssembly.instantiate(binary);
const w = instance.exports;
function load(data) {
  const ptr = w.alloc(data.length);
  assert.ok(ptr);
  try {
    new Uint8Array(w.memory.buffer, ptr, data.length).set(data);
    return w.load_rom(ptr, data.length);
  } finally { w.dealloc(ptr, data.length); }
}
assert.notEqual(load(Uint8Array.of(0)), 0);
assert.ok(w.last_error_len() > 0);
assert.equal(load(rom), 0);
assert.equal(w.last_error_len(), 0);
assert.equal(w.frame_rate_milli(), 60099);
w.audio_init(48000);
let sampleCount = 0;
const start = performance.now();
for (let i = 0; i < 120; i++) {
  w.run_frame();
  sampleCount += w.audio_take();
}
const elapsed = performance.now() - start;
const fps = 120000 / elapsed;
const frame = new Uint32Array(w.memory.buffer, w.frame_ptr(), 256 * 240);
const colors = new Set(frame).size;
assert.ok(colors > 1, "The last frame should contain more than one color");
assert.ok(sampleCount > 90000 && sampleCount < 100000, "Expected about two seconds of mono audio");
assert.equal(w.audio_take(), 0, "Taking audio should drain the buffer");
console.log(`01-basics.nes · 120 frames · ${colors} colors · ${sampleCount} samples · ${fps.toFixed(1)} FPS (48 kHz audio enabled)`);
assert.ok(fps > 60, "Emulation was slower than real time");


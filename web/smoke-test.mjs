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
function load(data, fn = w.load_rom) {
  const ptr = w.alloc(data.length);
  assert.ok(ptr);
  try {
    new Uint8Array(w.memory.buffer, ptr, data.length).set(data);
    return fn(ptr, data.length);
  } finally { w.dealloc(ptr, data.length); }
}
assert.notEqual(load(Uint8Array.of(0)), 0);
assert.ok(w.last_error_len() > 0);
// A disk image without the FDS BIOS asks for it (2); a European file name means PAL.
const disk = new Uint8Array(16 + 65500);
disk.set([0x46, 0x44, 0x53, 0x1a, 1]);
disk.set([1, ...new TextEncoder().encode("*NINTENDO-HVC*")], 16);
assert.equal(load(disk), 2);
const european = new TextEncoder().encode("Game (Europe).nes");
assert.equal(load(european, (namePtr, nameLen) => load(rom, (ptr, len) => w.load_rom(ptr, len, namePtr, nameLen))), 0);
assert.equal(w.frame_rate_milli(), 50007);
assert.equal(w.flip_disk(), -1);
assert.equal(load(rom), 0);
assert.equal(w.last_error_len(), 0);
assert.equal(w.frame_rate_milli(), 60099);
w.audio_init(48000);
let sampleCount = 0;
function snapshot() {
  const len = w.state_save();
  assert.ok(len > 0);
  return new Uint8Array(w.memory.buffer, w.state_ptr(), len).slice();
}
let saved, savedFrame;
assert.equal(w.frame_width(), 256);
const pixels = () => new Uint32Array(w.memory.buffer, w.frame_ptr(), w.frame_width() * 240);
const start = performance.now();
for (let i = 0; i < 120; i++) {
  w.run_frame();
  sampleCount += w.audio_take();
  if (i === 59) {
    saved = snapshot();
    savedFrame = pixels().slice();
  }
}
const elapsed = performance.now() - start;
const fps = 120000 / elapsed;
const frame = pixels().slice();
const endState = snapshot();
assert.notDeepEqual(saved, endState);
const colors = new Set(frame).size;
assert.ok(colors > 1, "The last frame should contain more than one color");
assert.ok(sampleCount > 90000 && sampleCount < 100000, "Expected about two seconds of mono audio");
assert.equal(w.audio_take(), 0, "Taking audio should drain the buffer");
assert.notEqual(load(saved.subarray(1), w.state_load), 0);
assert.ok(w.last_error_len());
assert.deepEqual(pixels(), frame);
assert.equal(load(saved, w.state_load), 0);
assert.equal(w.last_error_len(), 0);
assert.deepEqual(pixels(), savedFrame);
assert.deepEqual(snapshot(), saved);
for (let i = 0; i < 60; i++) { w.run_frame(); w.audio_take(); }
assert.deepEqual(pixels(), frame);
assert.deepEqual(snapshot(), endState);
w.set_ntsc(true);
assert.equal(w.frame_width(), 512);
const filtered = pixels().slice();
assert.ok(new Set(filtered).size > colors);
assert.deepEqual(snapshot(), endState);
assert.equal(load(saved, w.state_load), 0);
for (let i = 0; i < 60; i++) { w.run_frame(); w.audio_take(); }
assert.deepEqual(pixels(), filtered);
w.set_ntsc(false);
assert.equal(w.frame_width(), 256);
assert.deepEqual(pixels(), frame);
assert.equal(w.get_device(0), 0);
assert.equal(w.get_device(1), 0);
w.set_device(1, 1);
w.set_zapper(1, 255, 239, true);
const aimed = snapshot();
w.set_zapper(1, -1, -1, false);
assert.notDeepEqual(snapshot(), aimed);
w.set_device(1, 2);
w.set_vaus(1, 197, true);
const paddle = snapshot();
w.set_vaus(1, 64, false);
assert.notDeepEqual(snapshot(), paddle);
for (const [state, device] of [[aimed, 1], [paddle, 2]]) {
  assert.equal(load(state, w.state_load), 0);
  assert.equal(w.get_device(0), 0);
  assert.equal(w.get_device(1), device);
  assert.deepEqual(snapshot(), state);
}
console.log("Save-state replay matched frames 60 and 120");
console.log(`01-basics.nes · 120 frames · ${colors} colors · ${sampleCount} samples · ${fps.toFixed(1)} FPS (48 kHz audio enabled)`);
assert.ok(fps > 60, "Emulation was slower than real time");


import test from "node:test";
import assert from "node:assert/strict";
import { guard, withBytes } from "../js/wasm.js";

test("after a trap only the battery RAM is still asked for", () => {
  const calls = [], told = [];
  let broken = false;
  const call = (name, result) => (...args) => {
    calls.push(name);
    if (broken) throw new WebAssembly.RuntimeError("unreachable");
    return result ?? args.length;
  };
  const memory = { buffer: new ArrayBuffer(16) };
  const wasm = guard({
    memory, run_frame: call("run_frame"), alloc: call("alloc", 8), dealloc: call("dealloc"),
    sram_ptr: () => 3, sram_len: () => 2
  }, e => told.push(e));
  assert.equal(wasm.memory, memory);
  assert.equal(wasm.run_frame(1, 2), 2);
  assert.equal(withBytes(wasm, Uint8Array.of(7, 7), (ptr, length) => ptr + length), 10);
  assert.deepEqual([...new Uint8Array(memory.buffer, 8, 2)], [7, 7]);
  broken = true;
  assert.throws(() => wasm.run_frame(), WebAssembly.RuntimeError, "whoever made the call hears of it");
  calls.length = 0;
  assert.equal(wasm.run_frame(), 0);
  assert.equal(wasm.alloc(4), 0);
  assert.deepEqual([calls, told.length], [[], 1]);
  assert.deepEqual([wasm.sram_ptr(), wasm.sram_len()], [3, 2]);
});

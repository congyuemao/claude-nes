// Sound that does not start at the first press of a button.
import test from "node:test";
import assert from "node:assert/strict";
import { createPage } from "./dom.js";
import { createAudio } from "../js/audio.js";

// `faults` says which part fails at the first, second, ... attempt.
function start(faults, { worklet = true } = {}) {
  const get = createPage(), started = [], open = new Set(), speakers = [], heard = [];
  let attempts = 0;
  globalThis.AudioContext = class {
    constructor() {
      this.fault = faults[attempts++];
      if (this.fault === "constructor") throw Error("No sound card");
      open.add(this);
      this.state = "suspended";
      this.sampleRate = 48000;
      this.destination = {};
      if (worklet) {
        this.audioWorklet = {
          addModule: async () => {
            // Takes a while, so that whatever else goes wrong comes first.
            await new Promise(done => setImmediate(done));
            if (this.fault === "module") throw Error("Not loaded");
          }
        };
      }
    }
    async resume() {
      if (this.fault === "resume") throw Error("Not allowed");
      this.state = "running";
    }
    createGain() {
      if (this.fault === "gain") throw Error("Out of parts");
      return { gain: { setTargetAtTime() {} }, connect: to => { heard.push(to === this.destination); } };
    }
    async close() {
      if (this.state === "closed") throw Error("Closed already");
      this.state = "closed";
      open.delete(this);
    }
  };
  globalThis.AudioWorkletNode = class {
    constructor(context) { this.port = { postMessage() {} }; speakers.push(context); }
    connect(next) { return next; }
  };
  const taken = { samples: 0 };
  const wasm = {
    memory: { buffer: new ArrayBuffer(64) }, audio_ptr: () => 0,
    audio_init: rate => started.push(rate), audio_take() { taken.samples += 8; return 8; }
  };
  const audio = createAudio({ wasm });
  return { audio, get, started, open, speakers, taken, heard, attempts: () => attempts };
}

test("the sound goes to the loudspeaker", async () => {
  const { audio, heard } = start([]);
  await audio.unlockAudio();
  assert.deepEqual(heard, [true]);
});

for (const fault of ["constructor", "module", "gain", "resume"]) {
  test("sound that fails once (" + fault + ") is there at the next press", async t => {
    t.mock.timers.enable({ apis: ["setTimeout"] });
    const { audio, get, started, open, speakers, attempts } = start([fault]);
    // One click is two events, and both find the same failure.
    await Promise.all([audio.unlockAudio(), audio.unlockAudio()]);
    t.mock.timers.tick(400);
    assert.equal(get("audio-note").hidden, fault === "constructor", "the constructor worked for the second event");
    for (let i = 0; i < 4; i++) await audio.unlockAudio();
    t.mock.timers.tick(400);
    assert.equal(get("audio-note").hidden, true, "the note goes away");
    assert.deepEqual([open.size, attempts()], [1, 2], "one context is left, and no more were tried than needed");
    assert.equal(speakers.filter(context => open.has(context)).length, 1, "with one loudspeaker");
    await new Promise(done => setImmediate(done));
    assert.equal(speakers.length, fault === "gain" ? 2 : 1, "none for a context that is gone");
    assert.equal(started.length, 1, "and the core hears of it once");
  });
}

test("sound that keeps failing is tried now and then", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let now = 1000;
  t.mock.method(performance, "now", () => now);
  const { audio, get, open, attempts } = start(Array(100).fill("module"));
  for (let i = 0; i < 50; i++) await audio.unlockAudio();
  t.mock.timers.tick(400);
  assert.equal(get("audio-note").hidden, false);
  assert.deepEqual([open.size, attempts()], [0, 4]);
  now += 11000;
  for (let i = 0; i < 50; i++) await audio.unlockAudio();
  assert.equal(attempts(), 5);
});

test("a browser that has no sound to offer is asked once", async () => {
  const { audio, open, attempts } = start([], { worklet: false });
  for (let i = 0; i < 9; i++) await audio.unlockAudio();
  assert.deepEqual([open.size, attempts()], [0, 1]);
  delete globalThis.AudioContext;
  createPage();
  await createAudio({ wasm: {} }).unlockAudio();
});

test("sound the browser has taken away comes back with the next press", async () => {
  const { audio, started, open, attempts } = start([]);
  await audio.unlockAudio();
  await [...open][0].close();
  await audio.unlockAudio();
  assert.deepEqual([started.length, open.size, attempts()], [2, 1, 2]);
});

test("what nobody hears doesn't pile up in the core", async () => {
  const { audio, open, taken } = start([undefined, ...Array(9).fill("resume")]);
  audio.sendAudio();
  await audio.unlockAudio();
  audio.sendAudio();
  await [...open][0].close();
  audio.sendAudio();
  await audio.unlockAudio();
  audio.sendAudio();
  audio.sendAudio(true);
  assert.equal(taken.samples, 5 * 8);
});

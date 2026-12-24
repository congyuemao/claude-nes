// The browser's speaker without a browser: a stub for AudioWorkletProcessor,
// and samples taken in blocks of 128 as the browser does.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(new URL("../speaker-worklet.js", import.meta.url), "utf8");

function speaker(sampleRate) {
  let Speaker;
  class Processor { port = {}; }
  new Function("AudioWorkletProcessor", "registerProcessor", "sampleRate", source)(
    Processor, (name, type) => { Speaker = type; }, sampleRate);
  const device = new Speaker();
  const out = [[new Float32Array(128)]];
  return {
    device,
    send(data) { device.port.onmessage({ data }); },
    play(blocks) {
      const heard = [];
      for (let i = 0; i < blocks; i++) { device.process([], out); heard.push(...out[0][0]); }
      return heard;
    }
  };
}

const RATE = 48000, HZ = 440, LOUD = .2;
// The steepest step of the tone itself, and a little for the slide after a break.
const STEP = LOUD * 2 * Math.PI * HZ / RATE + LOUD * .01;

function game() {
  let made = 0;
  return length => Float32Array.from({ length }, () => LOUD * Math.sin(2 * Math.PI * HZ * made++ / RATE));
}
const largestStep = heard => heard.reduce((most, x, i) => i ? Math.max(most, Math.abs(x - heard[i - 1])) : 0, 0);

test("starting, flushing and running dry do not click", () => {
  const { send, play } = speaker(RATE), frame = game();
  const heard = [];
  for (let i = 0; i < 4; i++) send(frame(799));
  heard.push(...play(7));
  send("flush");
  heard.push(...play(10));
  assert.ok(heard.slice(-128).every(x => Math.abs(x) < 1e-3), "silent after a flush");
  for (let i = 0; i < 4; i++) send(frame(799));
  heard.push(...play(60));
  assert.ok(heard.some(x => Math.abs(x) > LOUD * .9));
  assert.ok(largestStep(heard) < STEP, `a step of ${largestStep(heard)}`);
});

test("a burst that overfills the ring drops the oldest samples without a click", () => {
  const { send, play } = speaker(RATE), frame = game();
  for (let i = 0; i < 4; i++) send(frame(799));
  const heard = play(4);
  for (let i = 0; i < 3; i++) send(frame(799));
  heard.push(...play(10));
  assert.ok(largestStep(heard) < STEP, `a step of ${largestStep(heard)}`);
});

// Ten minutes in which the sound card is 100 millionths faster or slower than the
// page. The game makes a frame of 798.7 samples every 16.64 ms of the page's time.
for (const drift of [-100e-6, 100e-6]) {
  test(`a sound card ${drift * 1e6} millionths off neither starves nor drops samples`, () => {
    const { device, send, play } = speaker(RATE);
    const silence = new Float32Array(799);
    let due = 0, owed = 0, starts = 0, primed = false, least = Infinity, most = 0;
    for (let frame = 1; frame <= 36_000; frame++) {
      const length = Math.round(frame * 798.685) - Math.round((frame - 1) * 798.685);
      const before = device.count;
      send(silence.subarray(0, length));
      assert.equal(device.count, before + length, `samples dropped in frame ${frame}`);
      owed += 798.685 * (1 + drift);
      for (; due + 128 <= owed; due += 128) {
        play(1);
        if (device.primed && !primed) starts++;
        primed = device.primed;
      }
      if (frame > 600) { least = Math.min(least, device.count); most = Math.max(most, device.count); }
    }
    assert.equal(starts, 1, "ran dry");
    assert.ok(least > RATE * .02 && most < RATE * .08, `${least} to ${most} samples waiting`);
  });
}

// Keys and fingers, and what the game gets to see of them.
import test from "node:test";
import assert from "node:assert/strict";
import { createPage } from "./dom.js";
import { createInput, possible } from "../js/input.js";

const A = 1, B = 2, up = 16, down = 32, left = 64, right = 128;
function start() {
  const get = createPage(), seen = [], shots = [], typed = [], memory = new Uint8Array(64);
  // Whether the game looks at its ports in every frame. As in the core, only a
  // look after the last input counts.
  const game = { looks: true }, read = [false, false];
  const wasm = {
    port_read: port => read[port],
    memory: { buffer: memory.buffer }, alloc: () => 8, dealloc() {}, get_device: () => 0, set_device() {},
    keyboard_release() { typed.push("release"); },
    keyboard_key(ptr, len, pressed) {
      typed.push(new TextDecoder().decode(memory.slice(ptr, ptr + len)) + (pressed ? " down" : " up"));
      return true;
    },
    set_buttons(port, bits) { read[port] = false; if (port === 0) seen.push(bits); },
    set_zapper(port, x, y, fire) { read[port] = false; shots.push(fire); },
    set_vaus(port, x, fire) { read[port] = false; shots.push([x, fire]); }
  };
  const input = createInput({ game: {}, wasm }, { flush() {} });
  const screen = get("screen");
  document.activeElement = screen;
  const finger = (id, type, x = 90, pointerId = 1) => get(id).dispatchEvent(Object.assign(new Event(type, { cancelable: true }),
    { isPrimary: true, pointerId, pointerType: "touch", clientX: x, clientY: 50, button: 0, buttons: type === "pointerdown" ? 1 : 0 }));
  return {
    get, input, seen, shots, typed, finger, game, wasm,
    // A finger that goes up: the page loses its capture as well.
    lift: (id, pointerId = 1) => { finger(id, "pointerup", 90, pointerId); finger(id, "lostpointercapture", 90, pointerId); },
    key: (type, code, more) => document.dispatchEvent(Object.assign(new Event(type, { cancelable: true }), { code, ...more })),
    // What the game sees at its next looks.
    looks(times) {
      seen.length = 0;
      for (let i = 0; i < times; i++) {
        input.pollInput();
        input.aim();
        read.fill(game.looks);
      }
      return [...seen];
    }
  };
}

test("a finger that holds a button is seen until it goes up", () => {
  const { finger, lift, looks } = start();
  assert.deepEqual(looks(1), [0]);
  finger("ab", "pointerdown");
  assert.deepEqual(looks(3), [A, A, A]);
  lift("ab");
  assert.deepEqual(looks(2), [0, 0]);
});

test("a tap between two looks is seen once, by finger and by key", () => {
  const { finger, lift, looks, key } = start();
  finger("ab", "pointerdown");
  lift("ab");
  assert.deepEqual(looks(3), [A, 0, 0]);
  key("keydown", "KeyX");
  key("keyup", "KeyX");
  assert.deepEqual(looks(3), [A, 0, 0]);
  // Two taps are still one look: there is no time in between.
  for (let i = 0; i < 2; i++) { finger("ab", "pointerdown"); lift("ab"); }
  assert.deepEqual(looks(2), [A, 0]);
  // A press that was seen does not come back when it ends, nor does a key that repeats.
  key("keydown", "KeyX");
  assert.deepEqual(looks(1), [A]);
  key("keydown", "KeyX", { repeat: true });
  key("keyup", "KeyX");
  assert.deepEqual(looks(1), [0]);
});

test("a tap waits for a game that is too busy to look, but not for long", () => {
  const { get, finger, lift, looks, key, game, shots, typed } = start();
  const tap = () => { finger("ab", "pointerdown"); lift("ab"); };
  game.looks = false;
  tap();
  assert.deepEqual(looks(3), [A, A, A]);
  game.looks = true;
  assert.deepEqual(looks(3), [A, 0, 0], "until it has looked");
  game.looks = false;
  tap();
  assert.deepEqual(looks(9), [A, A, A, A, A, A, 0, 0, 0]);
  // What is held needs no such help, and ends at once.
  finger("ab", "pointerdown");
  assert.equal(looks(9).at(-1), A);
  lift("ab");
  assert.deepEqual(looks(1), [0]);
  // The same for the Zapper and the game's own keyboard.
  get("port2").value = "1";
  shots.length = 0;
  game.looks = false;
  looks(1);
  finger("screen", "pointerdown");
  finger("screen", "pointerup");
  looks(3);
  game.looks = true;
  looks(3);
  assert.deepEqual(shots, [false, true, true, true, true, false, false]);
  get("port2").value = "3";
  game.looks = false;
  typed.length = 0;
  key("keydown", "KeyQ");
  key("keyup", "KeyQ");
  looks(4);
  game.looks = true;
  looks(1);
  assert.deepEqual(typed, ["KeyQ down"]);
  looks(1);
  assert.deepEqual(typed, ["KeyQ down", "KeyQ up"]);
});

test("a core that can't tell whether the game has looked gets one frame", () => {
  const { finger, lift, looks, wasm } = start();
  delete wasm.port_read;
  finger("ab", "pointerdown");
  lift("ab");
  assert.deepEqual(looks(2), [A, 0]);
});

test("taps of several fingers come together, on top of what is held", () => {
  const { finger, lift, looks } = start();
  finger("dpad", "pointerdown", 100, 1);
  finger("ab", "pointerdown", 90, 2);
  lift("ab", 2);
  finger("ab", "pointerdown", 10, 3);
  lift("ab", 3);
  assert.deepEqual(looks(2), [right | A | B, right]);
  lift("dpad", 1);
  assert.deepEqual(looks(1), [0]);
});

test("a finger that slides before the first look counts where it ended", () => {
  const { finger, lift, looks } = start();
  finger("dpad", "pointerdown", 0);
  finger("dpad", "pointermove", 100);
  lift("dpad");
  assert.deepEqual(looks(2), [right, 0]);
  // Two quick taps in opposite directions: no controller can do both at once.
  finger("dpad", "pointerdown", 0, 1);
  lift("dpad", 1);
  finger("dpad", "pointerdown", 100, 2);
  assert.deepEqual(looks(2), [0, right]);
  assert.deepEqual([left | right | A, up | down | right, up | left, 255].map(possible), [A, right, up | left, 15]);
});

test("a touch the browser takes away, a pause and a lost focus are no taps", () => {
  const { finger, looks, input, key } = start();
  finger("ab", "pointerdown");
  finger("ab", "pointercancel");
  finger("ab", "lostpointercapture");
  assert.deepEqual(looks(1), [0]);
  for (const stop of [input.clearInput, () => window.dispatchEvent(new Event("blur"))]) {
    finger("ab", "pointerdown");
    key("keydown", "KeyZ");
    stop();
    assert.deepEqual(looks(1), [0]);
    finger("ab", "lostpointercapture");
    key("keyup", "KeyZ");
    assert.deepEqual(looks(1), [0]);
  }
});

test("taps from a time in which the game stood still are not for the game, but what is held is", () => {
  const { finger, lift, looks, input } = start();
  finger("ab", "pointerdown", 90, 1);
  lift("ab", 1);
  finger("ab", "pointerdown", 10, 2);
  input.forgetTaps();
  assert.deepEqual(looks(2), [B, B]);
});

test("a quick shot of the Zapper is one shot", () => {
  const { get, finger, looks, shots } = start();
  get("port2").value = "1";
  finger("screen", "pointerdown");
  finger("screen", "pointerup");
  looks(3);
  assert.deepEqual(shots, [true, false, false]);
});

test("a quick click with the paddle does not take the knob back to where it was", () => {
  const { get, looks, shots, game } = start();
  get("port2").value = "2";
  const mouse = (type, x, buttons) => get("screen").dispatchEvent(Object.assign(new Event(type, { cancelable: true }),
    { isPrimary: true, pointerId: 1, pointerType: "mouse", clientX: x, clientY: 50, button: 0, buttons }));
  for (const looking of [true, false]) {
    game.looks = looking;
    shots.length = 0;
    mouse("pointermove", 10, 0);
    looks(1);
    mouse("pointerdown", 20, 1);
    mouse("pointerup", 20, 0);
    for (const x of [30, 40, 50]) {
      mouse("pointermove", x, 0);
      looks(1);
    }
    const at = [10, 30, 40, 50].map(x => Math.floor(x * 256 / 100));
    assert.deepEqual(shots, at.map((x, i) => [x, i === 1 || i > 1 && !looking]));
    looks(6);
  }
});

test("a quick key of the game's own keyboard stays down for one look", () => {
  const { get, input, typed, key, looks } = start();
  get("port2").value = "3";
  const look = () => { looks(1); return typed.splice(0); };
  key("keydown", "KeyQ");
  key("keyup", "KeyQ");
  assert.deepEqual(look(), ["KeyQ down"]);
  assert.deepEqual([look(), look()], [["KeyQ up"], []]);
  // A slow one ends when it ends.
  key("keydown", "KeyQ");
  look();
  key("keyup", "KeyQ");
  assert.deepEqual([look(), look()], [["KeyQ up"], []]);
  // Down again before the look: it is still down.
  for (const type of ["keydown", "keyup", "keydown"]) key(type, "KeyQ");
  assert.deepEqual([look(), look()], [["KeyQ down", "KeyQ down"], []]);
  key("keyup", "KeyQ");
  assert.deepEqual(look(), ["KeyQ up"]);
  // Nothing is left over after a pause.
  key("keydown", "KeyQ");
  key("keyup", "KeyQ");
  input.clearInput();
  assert.deepEqual([look(), look()], [["KeyQ down", "release"], []]);
});

import { $, focusScreen } from "./ui.js";
import { createTouch } from "./touch.js";
import { createPresses, isOver } from "./presses.js";
import { withBytes } from "./wasm.js";

// The devices of port 2, as the player's core numbers them.
const CONTROLLER = "0", ZAPPER = "1", KEYBOARD = "3";

// Reserve both surviving indices before filling either empty port.
export function assignPads(ports, gamepads) {
  const pads = Array.from(gamepads).filter(pad => pad?.connected && pad.mapping === "standard");
  const assigned = ports.map(index => pads.find(pad => pad.index === index) ?? null);
  for (const pad of pads) {
    const free = assigned.indexOf(null);
    if (free < 0) break;
    if (!assigned.includes(pad)) assigned[free] = pad;
  }
  return assigned;
}

// No controller can be pushed left and right, or up and down, at once, and some
// games go wrong if it seems so. The desktop player does the same.
export function possible(bits) {
  for (const pair of [48, 192]) if ((bits & pair) === pair) bits &= ~pair;
  return bits;
}

export function createInput(player, { flush, quickState, resetGame, togglePause }) {
  const screen = $("screen");
  const keys = new Map(Object.entries({
    KeyX: 1, KeyK: 1, KeyZ: 2, KeyJ: 2, ShiftLeft: 4, ShiftRight: 4, Enter: 8,
    ArrowUp: 16, KeyW: 16, ArrowDown: 32, KeyS: 32, ArrowLeft: 64, KeyA: 64, ArrowRight: 128, KeyD: 128
  }));
  const held = createPresses();
  const { touches, clear } = createTouch();
  // Keys of the game's own keyboard that it has not looked at since they went
  // down, with the frames they have been shown, and those that are up again but
  // wait for that look.
  const unseen = new Map(), letGo = new Set();
  let fast = false; // Hold Tab on the game screen: 4x speed, muted (as on desktop).
  function setFast(value) {
    if (fast !== value) flush();
    fast = value;
  }
  const port2 = $("port2");
  let pointer = null, pendingPress = null, shots = 0, shotSeen = false, paddle = 128;
  // Shows what is connected: an arcade cabinet takes no other device, and a
  // loaded state can bring one.
  function showDevice() {
    if (player.game) port2.value = String(player.wasm.get_device(1));
    screen.dataset.device = port2.value;
    $("typing-note").hidden = port2.value !== KEYBOARD;
    pointer = pendingPress = null;
  }
  function selectDevice() {
    paddle = 128;
    if (player.game) player.wasm.set_device(1, Number(port2.value));
    showDevice();
  }
  // A game that needs the keyboard comes with it. Otherwise the device chosen
  // before stays, but not the keyboard, which would take all keys.
  function gameOpened() {
    if (String(player.wasm.get_device(1)) === KEYBOARD) port2.value = KEYBOARD;
    else if (port2.value === KEYBOARD) port2.value = CONTROLLER;
    selectDevice();
  }
  port2.onchange = () => {
    clearInput();
    selectDevice();
    if (player.game) focusScreen();
  };
  const points = () => port2.value !== CONTROLLER && port2.value !== KEYBOARD;
  // Whether the key belongs to the game's keyboard.
  function typed(code, pressed) {
    return withBytes(player.wasm, new TextEncoder().encode(code), (ptr, len) => player.wasm.keyboard_key(ptr, len, pressed));
  }
  function pointerInput(sample = pointer) {
    if (!points()) return;
    // The canvas rectangle already includes integer scaling, aspect and fullscreen.
    const rect = screen.getBoundingClientRect();
    const x = sample ? Math.floor((sample.x - rect.left) * 256 / rect.width) : -1;
    const y = sample ? Math.floor((sample.y - rect.top) * 240 / rect.height) : -1;
    const fire = !!sample?.fire;
    if (port2.value === ZAPPER) {
      player.wasm.set_zapper(1, x, y, fire);
    } else {
      if (sample) paddle = Math.min(255, Math.max(0, x));
      player.wasm.set_vaus(1, paddle, fire);
    }
  }
  function trackPointer(e) {
    if (!e.isPrimary || !points()) return;
    pointer = { x: e.clientX, y: e.clientY, fire: !!(e.buttons & 1) };
  }
  screen.addEventListener("pointerenter", trackPointer);
  screen.addEventListener("pointermove", trackPointer);
  screen.addEventListener("pointerdown", e => {
    if (!e.isPrimary || e.button !== 0 || !points()) return;
    e.preventDefault();
    focusScreen();
    screen.setPointerCapture(e.pointerId);
    trackPointer(e);
    pendingPress = pointer; // A quick tap can begin and end between two looks of the game.
    shots = 0;
  });
  screen.addEventListener("pointerup", e => {
    if (e.pointerType === "mouse") trackPointer(e);
    else if (e.isPrimary) pointer = null;
  });
  screen.addEventListener("pointerleave", e => { if (e.isPrimary) pointer = null; });
  screen.addEventListener("pointercancel", e => { if (e.isPrimary) pointer = pendingPress = null; });
  function clearInput() {
    setFast(false);
    held.clear();
    clear();
    unseen.clear();
    letGo.clear();
    pointer = pendingPress = null;
    if (player.game) {
      player.wasm.set_buttons(0, 0);
      player.wasm.set_buttons(1, 0);
      player.wasm.keyboard_release();
      pointerInput();
    }
  }
  let padsAllowed = true;
  let ports = [null, null];
  function gamepadBits(pad) {
    if (!pad) return 0;
    let bits = 0;
    [0, 1, 8, 9, 12, 13, 14, 15].forEach((n, i) => { if (pad.buttons[n]?.pressed) bits |= 1 << i; });
    const [x, y] = pad.axes;
    if (x < -.5) bits |= 64;
    if (x > .5) bits |= 128;
    if (y < -.5) bits |= 16;
    if (y > .5) bits |= 32;
    return bits;
  }
  // Whether the game has looked at a port since it last got its input here (or
  // the core, an older one from the browser's cache, can't tell).
  const seen = port => !!(player.wasm.port_read?.(port) ?? true);
  function pollInput() {
    let pads = [];
    const looked = seen(0), bits = held.look(looked) | touches.look(looked);
    // The buttons of port 2 are input for that port, too: ask before.
    shotSeen ||= seen(1);
    for (const [code, shown] of unseen) {
      if (isOver(shown, shotSeen)) unseen.delete(code);
      else unseen.set(code, shown + 1);
    }
    for (const code of letGo) if (!unseen.has(code)) { typed(code, false); letGo.delete(code); }
    if (padsAllowed && navigator.getGamepads) {
      try {
        pads = assignPads(ports, navigator.getGamepads());
        ports = pads.map(pad => pad?.index ?? null);
      } catch { padsAllowed = false; } // Some iframe permissions policies disable this API.
    }
    player.wasm.set_buttons(0, possible(bits | gamepadBits(pads[0])));
    player.wasm.set_buttons(1, possible(gamepadBits(pads[1])));
  }
  // What was tapped while the game stood still is not for the game.
  function forgetTaps() {
    held.forgetTaps();
    touches.forgetTaps();
  }
  document.addEventListener("keydown", e => {
    if (!player.game || player.stopped || e.metaKey) return;
    // Typing: Tab and Esc keep their meaning, everything else is the game's.
    if (port2.value === KEYBOARD && document.activeElement === screen && !player.busy && !player.held && !player.paused &&
        e.code !== "Tab" && e.code !== "Escape" && typed(e.code, true)) {
      e.preventDefault();
      unseen.set(e.code, 0);
      letGo.delete(e.code);
      return;
    }
    if (e.altKey) return;
    if (!e.ctrlKey && (e.code === "F5" || e.code === "F8")) {
      e.preventDefault();
      if (!e.repeat) quickState(e.code === "F5");
      return;
    }
    if (player.busy || player.held) return;
    if (e.code === "KeyP" && !e.ctrlKey || e.code === "KeyR" && e.ctrlKey) {
      e.preventDefault();
      if (!e.repeat) { if (e.ctrlKey) resetGame(); else togglePause(); }
    } else if (e.code === "Tab" && !e.shiftKey && !e.ctrlKey && !player.paused && document.activeElement === screen) {
      e.preventDefault();
      setFast(true);
    } else if (e.code === "Escape" && document.activeElement === screen && !document.fullscreenElement) {
      $("open").focus(); // Tab belongs to the game, so this is the keyboard's way out.
    } else if (!e.ctrlKey && document.activeElement === screen && keys.has(e.code)) {
      e.preventDefault();
      held.press(e.code, keys.get(e.code));
    }
  });
  document.addEventListener("keyup", e => {
    held.release(e.code);
    if (player.game && port2.value === KEYBOARD) {
      if (unseen.has(e.code)) letGo.add(e.code);
      else typed(e.code, false);
    }
    if (e.code === "Tab") setFast(false);
  });
  screen.addEventListener("blur", clearInput);
  window.addEventListener("blur", clearInput);

  // Before every frame, after pollInput.
  function aim() {
    if (isOver(shots, shotSeen || seen(1))) pendingPress = null;
    shots++;
    shotSeen = false;
    // A mouse goes on moving after a quick click; only a finger is gone.
    pointerInput(pendingPress ? { ...pointer ?? pendingPress, fire: true } : pointer);
  }
  return { aim, clearInput, forgetTaps, pollInput, gameOpened, showDevice, get fast() { return fast; } };
}

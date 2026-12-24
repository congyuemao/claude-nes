"use strict";
(() => {
const modules = Object.create(null);
modules["ui.js"] = (() => {
function $(id) {
  return document.getElementById(id);
}

function focusScreen() {
  $("screen").focus({ preventScroll: true });
}

function error(title, cause) {
  $("error-title").textContent = title;
  $("error-text").textContent = cause.message || String(cause);
  $("error").hidden = false;
}

// A yes-or-no question over the page; closing it means no. Not confirm(): a
// sandboxed frame answers that with no before anyone has seen it.
function ask(text, chinese, yes) {
  const dialog = $("question");
  $("question-text").textContent = text;
  $("question-text-zh").textContent = chinese;
  $("question-yes").textContent = yes;
  return new Promise(resolve => {
    dialog.returnValue = "no";
    dialog.onclose = () => resolve(dialog.returnValue === "yes");
    dialog.showModal();
    $("question-no").focus();
  });
}

return { $, focusScreen, error, ask };
})();
modules["cartridge-art.js"] = (() => {
const { $ } = modules["ui.js"];

// A native-resolution cartridge with a printed sunset label on the idle monitor.
function drawCartridge() {
  const c = $("cartridge-art").getContext("2d");
  const rect = (color, x, y, w, h) => { c.fillStyle = color; c.fillRect(x, y, w, h); };
  rect("#0b100b", 9, 49, 46, 2);
  rect("#111911", 5, 48, 54, 1);
  rect("#4a5840", 13, 5, 39, 40);
  rect("#68785a", 12, 4, 39, 40);
  rect("#b3c2a1", 10, 3, 39, 40);
  rect("#d5dfc8", 11, 2, 37, 1);
  rect("#d5dfc8", 10, 4, 1, 38);
  rect("#818f72", 47, 3, 2, 40);
  rect("#96a487", 12, 42, 35, 2);
  for (let y = 5; y < 22; y += 3) {
    rect("#69765d", 12, y, 9, 1);
    rect("#ced8c3", 12, y + 1, 9, 1);
  }
  rect("#68765b", 24, 3, 19, 24);
  rect("#263623", 25, 3, 17, 23);
  rect("#455d36", 26, 4, 15, 17);
  rect("#c3ef83", 34, 6, 5, 5);
  rect("#c3ef83", 33, 7, 7, 3);
  for (let x = 0; x < 15; x++) {
    const ridge = Math.min(6 + Math.abs(x - 4), 8 + Math.abs(x - 11));
    rect("#778f54", 26 + x, 4 + ridge, 1, 17 - ridge);
    const near = Math.min(12 + Math.abs(x - 1), 9 + Math.abs(x - 10));
    rect("#30442d", 26 + x, 4 + near, 1, 17 - near);
  }
  rect("#c8e8a0", 27, 22, 8, 1);
  rect("#86a367", 27, 24, 5, 1);
  rect("#7b896c", 13, 32, 31, 1);
  rect("#cbd6bb", 13, 33, 31, 1);
  for (let x = 0; x < 3; x++) rect("#738266", 26 + x, 36 + x, 5 - 2 * x, 1);
  rect("#4b5942", 16, 43, 28, 2);
  rect("#212c1d", 18, 44, 24, 2);
  for (let x = 19; x < 42; x += 2) rect("#a29c64", x, 44, 1, 1);
}

return { drawCartridge };
})();
modules["display.js"] = (() => {
const { $ } = modules["ui.js"];

function createDisplay(player) {
  const screen = $("screen");
  const glass = $("glass");
  const gfx = screen.getContext("2d", { alpha: false });
  let image;

  function fitScreen() {
    const width = 256 * ($("aspect").checked ? 8 / 7 : 1);
    const fit = Math.min(glass.clientWidth / width, glass.clientHeight / 240);
    const scale = fit >= 1 ? Math.floor(fit) : fit;
    screen.style.width = Math.round(width * scale) + "px";
    screen.style.height = Math.round(240 * scale) + "px";
  }
  new ResizeObserver(fitScreen).observe(glass);
  let aspectPreference;
  $("aspect").onchange = () => {
    aspectPreference = $("aspect").checked;
    fitScreen();
  };

  const ntsc = $("ntsc");
  try { ntsc.checked = localStorage.getItem("nes.ntsc") === "1"; } catch {}
  function applyFilter() {
    const { wasm, game } = player;
    if (!wasm) return;
    wasm.set_ntsc(ntsc.checked);
    screen.width = wasm.frame_width();
    screen.style.imageRendering = ntsc.checked ? "auto" : "";
    $("aspect").checked = aspectPreference ?? ntsc.checked;
    $("resolution").textContent = screen.width + " × " + screen.height;
    image = null;
    fitScreen();
    if (game) render();
  }
  ntsc.onchange = () => {
    try { localStorage.setItem("nes.ntsc", ntsc.checked ? "1" : "0"); } catch {}
    applyFilter();
  };

  function render() {
    const { wasm } = player;
    const ptr = wasm.frame_ptr();
    if (!image || image.data.buffer !== wasm.memory.buffer || image.data.byteOffset !== ptr) {
      const { width, height } = screen;
      image = new ImageData(new Uint8ClampedArray(wasm.memory.buffer, ptr, width * height * 4), width, height);
    }
    gfx.putImageData(image, 0, 0);
  }

  return { applyFilter, render };
}

return { createDisplay };
})();
modules["audio.js"] = (() => {
const { $ } = modules["ui.js"];

function createAudio(player) {
  let audio, speaker, gain, settingUp, audioBlocked = false;
  function volume() {
    const n = Number($("volume").value);
    $("level").textContent = n + "%";
    $("volume").style.setProperty("--level", n + "%");
    if (gain) gain.gain.setTargetAtTime($("mute").checked ? 0 : n / 100, audio.currentTime, .008);
  }
  $("volume").oninput = volume;
  $("mute").onchange = volume;
  async function setupAudio() {
    if (!audio.audioWorklet) throw Error("AudioWorklet unavailable");
    // The speaker lives in speaker-worklet.js; the build also embeds its text in
    // the page. Hosted multi-file builds load the file (works under strict CSPs);
    // the single-file build, and pages that can't fetch it, use blob: or data: URLs.
    const source = $("speaker-worklet")?.textContent ?? "";
    const url = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
    const candidates = $("nes-wasm") ? [] : ["speaker-worklet.js"];
    if (source) candidates.push(url, "data:text/javascript," + encodeURIComponent(source));
    try {
      let loaded = false, last;
      for (const candidate of candidates) {
        try { await audio.audioWorklet.addModule(candidate); loaded = true; break; }
        catch (e) { last = e; }
      }
      if (!loaded) throw last;
    } finally { URL.revokeObjectURL(url); }
    speaker = new AudioWorkletNode(audio, "nes-speaker", { numberOfInputs: 0, outputChannelCount: [1] });
    gain = audio.createGain();
    volume();
    speaker.connect(gain).connect(audio.destination);
    init();
  }
  async function unlockAudio() {
    if (audioBlocked || (speaker && audio.state === "running")) return;
    try {
      audio ??= new AudioContext({ latencyHint: "interactive" });
      // Issue resume inside the activation event, before awaiting module loading.
      const resume = audio.state === "running" ? undefined : audio.resume();
      settingUp ??= setupAudio();
      await Promise.all([resume, settingUp]);
    } catch {
      audioBlocked = true;
      $("audio-note").textContent = "Audio unavailable here (当前环境无法播放声音)";
      $("audio-note").hidden = false;
    }
  }
  function sendAudio(mute = false) {
    if (!speaker) return;
    const { wasm } = player;
    const n = wasm.audio_take();
    if (mute || !n || audio.state !== "running") return;
    const samples = new Float32Array(wasm.memory.buffer, wasm.audio_ptr(), n).slice();
    speaker.port.postMessage(samples, [samples.buffer]);
  }
  document.addEventListener("pointerdown", unlockAudio, { capture: true });
  document.addEventListener("pointerup", unlockAudio, { capture: true });
  document.addEventListener("keydown", unlockAudio, { capture: true });

  function init() {
    if (speaker) player.wasm?.audio_init(audio.sampleRate);
  }
  function flush() {
    speaker?.port.postMessage("flush");
  }
  return { init, flush, sendAudio, unlockAudio };
}

return { createAudio };
})();
modules["touch.js"] = (() => {
const { $ } = modules["ui.js"];

function createTouch() {
  const touches = new Map();
  // Touch pad. Each finger owns the zone it first touched and may slide. The
  // D-pad reads the direction from its center (straight directions get 60°
  // each, the corners between them give diagonals); the A/B zone reads which
  // button is under the finger, and the gap between them presses both.
  const touchZones = {
    dpad(e, rect) {
      const dx = e.clientX - (rect.left + rect.width / 2), dy = e.clientY - (rect.top + rect.height / 2);
      if (Math.hypot(dx, dy) < rect.width * 0.12) return 0;
      const angle = Math.atan2(dy, dx) * 180 / Math.PI; // 0 = right, 90 = down
      const near = to => Math.abs(((angle - to) % 360 + 540) % 360 - 180) <= 30;
      if (near(0)) return 128;
      if (near(90)) return 32;
      if (near(180)) return 64;
      if (near(270)) return 16;
      return (dx > 0 ? 128 : 64) | (dy > 0 ? 32 : 16);
    },
    ab(e, rect) {
      const x = (e.clientX - rect.left) / rect.width;
      return x < 0.4 ? 2 : x > 0.6 ? 1 : 3;
    }
  };
  function showTouch() {
    let bits = 0;
    for (const bit of touches.values()) bits |= bit;
    for (const el of $("touch").querySelectorAll("[data-bit]")) el.classList.toggle("held", (bits & Number(el.dataset.bit)) !== 0);
  }
  function touchZone(zone, read) {
    const update = e => {
      touches.set(e.pointerId, read(e, zone.getBoundingClientRect()));
      showTouch();
    };
    zone.addEventListener("pointerdown", e => {
      e.preventDefault();
      zone.setPointerCapture(e.pointerId);
      update(e);
    });
    zone.addEventListener("pointermove", e => { if (zone.hasPointerCapture(e.pointerId)) update(e); });
    zone.addEventListener("lostpointercapture", e => {
      touches.delete(e.pointerId);
      showTouch();
    });
  }
  for (const [id, read] of Object.entries(touchZones)) touchZone($(id), read);
  for (const button of $("touch").querySelectorAll("button")) touchZone(button, () => Number(button.dataset.bit));

  return {
    touches,
    clear() { touches.clear(); showTouch(); }
  };
}

return { createTouch };
})();
modules["input.js"] = (() => {
const { $, focusScreen } = modules["ui.js"];
const { createTouch } = modules["touch.js"];

// Reserve both surviving indices before filling either empty port.
function assignPads(ports, gamepads) {
  const pads = Array.from(gamepads).filter(pad => pad?.connected && pad.mapping === "standard");
  const assigned = ports.map(index => pads.find(pad => pad.index === index) ?? null);
  for (const pad of pads) {
    const free = assigned.indexOf(null);
    if (free < 0) break;
    if (!assigned.includes(pad)) assigned[free] = pad;
  }
  return assigned;
}

function createInput(player, { flush, quickState, resetGame, togglePause }) {
  const screen = $("screen");
  const keys = new Map(Object.entries({
    KeyX: 1, KeyK: 1, KeyZ: 2, KeyJ: 2, ShiftLeft: 4, ShiftRight: 4, Enter: 8,
    ArrowUp: 16, KeyW: 16, ArrowDown: 32, KeyS: 32, ArrowLeft: 64, KeyA: 64, ArrowRight: 128, KeyD: 128
  }));
  const held = new Set();
  const { touches, clear } = createTouch();
  let fast = false; // Hold Tab on the game screen: 4x speed, muted (as on desktop).
  function setFast(value) {
    if (fast !== value) flush();
    fast = value;
  }
  const port2 = $("port2");
  let pointer = null, pendingPress = null, paddle = 128;
  function selectDevice() {
    pointer = pendingPress = null;
    paddle = 128;
    screen.dataset.device = port2.value;
    if (player.game) player.wasm.set_device(1, Number(port2.value));
  }
  port2.onchange = () => {
    selectDevice();
    if (player.game) focusScreen();
  };
  function pointerInput(sample = pointer) {
    if (port2.value === "0") return;
    // The canvas rectangle already includes integer scaling, aspect and fullscreen.
    const rect = screen.getBoundingClientRect();
    const x = sample ? Math.floor((sample.x - rect.left) * 256 / rect.width) : -1;
    const y = sample ? Math.floor((sample.y - rect.top) * 240 / rect.height) : -1;
    const fire = !!sample?.fire;
    if (port2.value === "1") {
      player.wasm.set_zapper(1, x, y, fire);
    } else {
      if (sample) paddle = Math.min(255, Math.max(0, x));
      player.wasm.set_vaus(1, paddle, fire);
    }
  }
  function trackPointer(e) {
    if (!e.isPrimary || port2.value === "0") return;
    pointer = { x: e.clientX, y: e.clientY, fire: !!(e.buttons & 1) };
  }
  screen.addEventListener("pointerenter", trackPointer);
  screen.addEventListener("pointermove", trackPointer);
  screen.addEventListener("pointerdown", e => {
    if (!e.isPrimary || e.button !== 0 || port2.value === "0") return;
    e.preventDefault();
    focusScreen();
    screen.setPointerCapture(e.pointerId);
    trackPointer(e);
    pendingPress = pointer; // A quick tap can begin and end between emulated frames.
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
    pointer = pendingPress = null;
    if (player.game) { player.wasm.set_buttons(0, 0); player.wasm.set_buttons(1, 0); pointerInput(); }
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
  function pollInput() {
    let bits = 0, pads = [];
    for (const code of held) bits |= keys.get(code);
    for (const bit of touches.values()) bits |= bit;
    if (padsAllowed && navigator.getGamepads) {
      try {
        pads = assignPads(ports, navigator.getGamepads());
        ports = pads.map(pad => pad?.index ?? null);
      } catch { padsAllowed = false; } // Some iframe permissions policies disable this API.
    }
    player.wasm.set_buttons(0, bits | gamepadBits(pads[0]));
    player.wasm.set_buttons(1, gamepadBits(pads[1]));
  }
  document.addEventListener("keydown", e => {
    if (!player.game || e.metaKey || e.altKey) return;
    if (!e.ctrlKey && (e.code === "F5" || e.code === "F8")) {
      e.preventDefault();
      if (!e.repeat) quickState(e.code === "F5");
      return;
    }
    if (player.busy || player.asking) return;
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
      held.add(e.code);
    }
  });
  document.addEventListener("keyup", e => {
    held.delete(e.code);
    if (e.code === "Tab") setFast(false);
  });
  screen.addEventListener("blur", clearInput);
  window.addEventListener("blur", clearInput);

  function aim() {
    pointerInput(pointer?.fire ? pointer : pendingPress ?? pointer);
    pendingPress = null;
  }
  function restoreDevice() {
    port2.value = String(player.wasm.get_device(1));
    screen.dataset.device = port2.value;
    pointer = pendingPress = null;
  }
  return { aim, clearInput, pollInput, selectDevice, restoreDevice, get fast() { return fast; } };
}

return { assignPads, createInput };
})();
modules["storage.js"] = (() => {
function createStorage() {
  // Open on demand for either battery RAM or a quick state.
  let database;
  function getDatabase() {
    if (!database) {
      database = new Promise((resolve, reject) => {
        const request = indexedDB.open("claude-nes", 3);
        request.onupgradeneeded = () => {
          const db = request.result;
          for (const name of ["sram", "states", "bios"]) {
            if (!db.objectStoreNames.contains(name)) db.createObjectStore(name);
          }
        };
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
        request.onblocked = () => reject(Error("Storage busy"));
      }).catch(e => { database = null; throw e; });
    }
    return database;
  }
  async function idbGet(store, key) {
    const db = await getDatabase();
    return new Promise((resolve, reject) => {
      const req = db.transaction(store).objectStore(store).get(key);
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
  }
  return { getDatabase, idbGet };
}

// Starts the transaction synchronously (it must, during pagehide) and
// resolves once it has committed.
function idbPut(db, store, key, value) {
  return new Promise((resolve, reject) => {
    const tx = db.transaction(store, "readwrite");
    tx.objectStore(store).put(value, key);
    tx.oncomplete = resolve;
    tx.onabort = () => reject(tx.error || Error("Save aborted"));
  });
}

return { createStorage, idbPut };
})();
modules["wasm.js"] = (() => {
function withBytes(wasm, bytes, fn) {
  const ptr = wasm.alloc(bytes.length);
  if (!ptr && bytes.length) throw Error("Insufficient memory (内存不足)");
  try {
    new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
    return fn(ptr, bytes.length);
  } finally {
    wasm.dealloc(ptr, bytes.length);
  }
}

function lastError(wasm) {
  return Error(new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, wasm.last_error_ptr(), wasm.last_error_len())));
}

return { withBytes, lastError };
})();
modules["battery.js"] = (() => {
const { idbPut } = modules["storage.js"];
const { withBytes } = modules["wasm.js"];

const failed = "Couldn’t save in this browser. Export the in-game save before leaving. " +
  "(浏览器无法保存，离开前请导出游戏内存档。)";

function batteryRam(wasm) {
  return new Uint8Array(wasm.memory.buffer, wasm.sram_ptr(), wasm.sram_len());
}

function createBattery(player, storage, notice, ask) {
  async function restore() {
    const { wasm, game } = player;
    notice("");
    if (!wasm.sram_len()) return;
    try {
      const saved = await storage.idbGet("sram", game.crc);
      // Players up to v0.3.0 stored less for some boards, always from the start.
      // A longer save would lose its end, so leave that one alone.
      if (saved !== undefined && (!(saved instanceof Uint8Array) || saved.length > wasm.sram_len() ||
          withBytes(wasm, saved, wasm.sram_load) === 1)) {
        notice("Stored save doesn’t fit. Export the in-game save to keep new progress. " +
          "(原存档不匹配，请导出游戏内存档保留新进度。)");
        return;
      }
      game.db = await storage.getDatabase();
    } catch {
      notice("Battery storage unavailable. Export the in-game save. (无法访问存档，请导出游戏内存档。)");
    } finally {
      game.stored = batteryRam(wasm).slice();
    }
  }

  async function persist(force = false) {
    const { wasm, game } = player;
    if (!game?.stored) return true;
    // Only a confirmed import can replace a save we couldn't restore.
    if (force) game.needsWrite = true;
    if (force && !game.db) {
      try { game.db = await storage.getDatabase(); } catch { /* Report below. */ }
    }
    const current = batteryRam(wasm);
    const baseline = game.queued ?? game.stored;
    const unchanged = current.length === baseline.length && current.every((v, i) => v === baseline[i]);
    if (!force && unchanged && (!game.needsWrite || game.queued)) {
      return game.pending ?? true;
    }
    if (!game.db) {
      notice(failed);
      return false;
    }
    // IndexedDB orders writes. Start the transaction synchronously even on pagehide.
    const snapshot = current.slice();
    game.queued = snapshot;
    game.pending = idbPut(game.db, "sram", game.crc, snapshot).then(() => {
      game.stored = snapshot;
      if (game.queued === snapshot) {
        game.needsWrite = false;
        if (game === player.game) notice("In-game save kept in this browser (游戏内存档已保存在浏览器)");
      }
      return true;
    }).catch(() => {
      if (game === player.game) notice(failed);
      return false;
    }).finally(() => {
      if (game.queued === snapshot) { game.queued = null; game.pending = null; }
    });
    return game.pending;
  }

  async function canSwitch() {
    if (await persist()) return true;
    if (await ask("This browser couldn’t save the game’s progress. Open another game anyway and lose it? " +
      "Cancel to keep playing and export your in-game save.",
    "浏览器没能存下这个游戏的进度。仍要打开别的游戏、丢掉这些进度吗？取消可以继续玩，并导出游戏内存档。",
    "Lose it (丢掉)")) return true;
    notice("Kept the current game. Export the in-game save. (已保留当前游戏，请导出游戏内存档。)");
    return false;
  }
  return { restore, persist, canSwitch };
}

return { batteryRam, createBattery };
})();
modules["saves.js"] = (() => {
const { $, focusScreen } = modules["ui.js"];
const { withBytes, lastError } = modules["wasm.js"];
const { idbPut } = modules["storage.js"];
const { batteryRam } = modules["battery.js"];

function saveKind(name) {
  if (/\.(sav|srm)$/i.test(name)) return "battery";
  if (/\.state[1-4]?$/i.test(name)) return "state";
  return null;
}

function exportName(rom, kind) {
  let name = rom.split(/[\\/]/).pop().replace(/[<>:"|?*\x00-\x1f]/g, "").replace(/[ .]+$/, "");
  if (/^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\.|$)/i.test(name)) name = "_" + name;
  return (name || "game") + (kind === "state" ? ".state1" : ".sav");
}

function download(name, bytes) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([bytes], { type: "application/octet-stream" }));
  link.download = name;
  document.body.append(link);
  try { link.click(); }
  finally {
    link.remove();
    setTimeout(() => URL.revokeObjectURL(link.href), 30000);
  }
}

function snapshot(wasm) {
  const length = wasm.state_save();
  if (!length) throw lastError(wasm);
  return new Uint8Array(wasm.memory.buffer, wasm.state_ptr(), length).slice();
}

function createSaves(player, storage, battery, { status, stateLoaded, resetGame, ask }) {
  // Quick saves and dropped files report next to the game, the buttons below
  // it where they are.
  const beside = $("state-note"), panel = $("transfer-note");
  const picker = $("save-file");
  const openFirst = "Open the game first, then import the save. (请先打开游戏，再导入存档。)";

  function load(bytes) {
    const { wasm } = player;
    if (!(bytes instanceof Uint8Array)) throw Error("Invalid state (存档无效)");
    if (withBytes(wasm, bytes, wasm.state_load) !== 0) {
      const error = lastError(wasm);
      if (error.message.includes("different ROM")) error.message += " (存档属于其他游戏)";
      else if (error.message.includes("Unsupported save-state version")) error.message += " (不支持此存档版本)";
      else error.message += " (无法读取此即时存档)";
      throw error;
    }
    stateLoaded();
  }

  async function run(note, action, task) {
    if (!player.game) { note.textContent = openFirst; return; }
    if (player.busy || player.statePending) return;
    player.statePending = true;
    note.textContent = "";
    status();
    try {
      note.textContent = await task(player.wasm, player.game);
    } catch (e) {
      note.textContent = action + " · " + (e.message || e);
    } finally {
      player.statePending = false;
      status();
      focusScreen();
    }
  }

  function quickState(save) {
    return run(beside, save ? "Save failed (存档失败)" : "Load failed (读档失败)", async (wasm, game) => {
      if (save) {
        const bytes = snapshot(wasm);
        await idbPut(await storage.getDatabase(), "states", game.crc, bytes);
        return "State saved (已存档)";
      }
      const saved = await storage.idbGet("states", game.crc);
      if (saved === undefined) throw Error("No state saved for this ROM (此游戏尚无存档)");
      load(saved);
      return "State loaded (已读档)";
    });
  }

  function exportSave(kind) {
    const note = panel;
    try {
      const { game, wasm } = player;
      const name = exportName(game.name, kind);
      download(name, kind === "state" ? snapshot(wasm) : batteryRam(wasm));
      note.textContent = "Download started (已开始下载) · " + name;
    } catch (e) {
      note.textContent = "Export failed (导出失败) · " + (e.message || e);
    }
  }

  function importSave(file, note = beside) {
    return run(note, "Import failed (导入失败)", async wasm => {
      const kind = saveKind(file.name);
      if (!kind) throw Error("Choose a .sav or .state file (请选择 .sav 或 .state 存档)");
      if (kind === "battery" && !wasm.sram_len()) throw Error("This game does not save by itself (此游戏本身没有存档功能)");
      const bytes = new Uint8Array(await file.arrayBuffer());
      if (kind === "state") {
        load(bytes);
        return "State imported. Press F5 to keep it. (已导入即时存档，按 F5 保存。)";
      }
      if (!await ask("Replace this game’s in-game save with “" + file.name + "” and restart the game? This cannot be undone.",
        "要用“" + file.name + "”替换这个游戏现在的游戏内存档，并重新开始游戏吗？替换后无法撤销。", "Replace (替换)")) {
        return "Import cancelled (已取消导入)";
      }
      const fit = withBytes(wasm, bytes, wasm.sram_load);
      if (fit !== 0 && fit !== 2) throw Error("Wrong save size. Nothing changed. (存档大小不符，未做更改。)");
      resetGame();
      const saved = await battery.persist(true);
      const result = fit === 2
        ? "Size differs. Imported the part that fits and reset. (大小不符，已导入匹配的部分并重置。)"
        : "In-game save imported and game reset. (已导入游戏内存档并重置游戏。)";
      return saved ? result : result + " Not saved here. Export the in-game save. (未能保存，请导出游戏内存档。)";
    });
  }

  $("save-state").onclick = () => quickState(true);
  $("load-state").onclick = () => quickState(false);
  $("export-state").onclick = () => exportSave("state");
  $("export-battery").onclick = () => exportSave("battery");
  $("import-save").onclick = () => {
    if (player.game) picker.click();
    else panel.textContent = openFirst;
  };
  picker.onchange = () => {
    const file = picker.files[0];
    picker.value = "";
    if (file) importSave(file, panel);
  };
  return { quickState, importSave };
}

return { saveKind, exportName, createSaves };
})();
modules["zip.js"] = (() => {
const decode = new TextDecoder();
const maxRom = 64 * 1024 * 1024;

// Most ZIPs store sizes in the local header. Streaming writers put sizes in
// the central directory and follow each payload with an optional signed descriptor.
function directorySizes(v) {
  const u16 = p => v.getUint16(p, true);
  const u32 = p => v.getUint32(p, true);
  const sizes = new Map();
  for (let end = v.byteLength - 22; end >= Math.max(0, v.byteLength - 65557); end--) {
    if (u32(end) !== 0x06054b50 || end + 22 + u16(end + 20) !== v.byteLength) continue;
    let at = u32(end + 16);
    for (let i = 0; i < u16(end + 10); i++) {
      if (at + 46 > end || u32(at) !== 0x02014b50) throw Error("Invalid ZIP directory (目录损坏)");
      sizes.set(u32(at + 42), [u32(at + 20), u32(at + 24), u32(at + 16)]);
      at += 46 + u16(at + 28) + u16(at + 30) + u16(at + 32);
    }
    return sizes;
  }
  throw Error("Missing ZIP directory (缺少目录)");
}
const crcTable = Uint32Array.from({ length: 256 }, (_, n) => {
  for (let i = 0; i < 8; i++) n = (n >>> 1) ^ (n & 1 ? 0xedb88320 : 0);
  return n;
});
async function unzip(bytes) {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const u16 = p => v.getUint16(p, true);
  const u32 = p => v.getUint32(p, true);
  let at = 0, sizes, rom;
  while (at + 4 <= bytes.length && u32(at) === 0x04034b50) {
    if (at + 30 > bytes.length) throw Error("Incomplete ZIP header (文件头不完整)");
    const flags = u16(at + 6), method = u16(at + 8), nameLen = u16(at + 26);
    const start = at + 30 + nameLen + u16(at + 28);
    let packed = u32(at + 18), length = u32(at + 22), crc = u32(at + 14);
    if (flags & 8) {
      sizes ??= directorySizes(v);
      if (!sizes.has(at)) throw Error("Invalid ZIP entry (条目损坏)");
      [packed, length, crc] = sizes.get(at);
    }
    const end = start + packed;
    if (end > bytes.length) throw Error("Incomplete ZIP payload (文件不完整)");
    const name = decode.decode(bytes.subarray(at + 30, at + 30 + nameLen));
    if (/\.(nes|fds)$/i.test(name) && !/(^|\/)__MACOSX\/|(^|\/)\._/.test(name)) {
      if (rom) throw Error("Choose a ZIP with exactly one game file (仅限单个游戏)");
      if (flags & 1) throw Error("Encrypted ZIP (加密压缩包)");
      if (method !== 0 && method !== 8) throw Error("ZIP must use Store or Deflate (压缩格式不支持)");
      if (length > maxRom) throw Error("ROM exceeds 64 MiB (卡带过大)");
      rom = { name: name.split(/[\\/]/).pop(), data: bytes.subarray(start, end), length, crc, method };
    }
    at = end;
    if (flags & 8) at += (end + 4 <= bytes.length && u32(end) === 0x08074b50) ? 16 : 12;
    if (at > bytes.length) throw Error("Truncated ZIP descriptor (文件不完整)");
  }
  if (!rom) throw Error("No .nes or .fds file in this ZIP (未找到游戏)");
  let data = rom.data;
  if (rom.method === 8) {
    const reader = new Blob([data]).stream().pipeThrough(new DecompressionStream("deflate-raw")).getReader();
    data = new Uint8Array(rom.length);
    let pos = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (pos + value.length > data.length) {
        await reader.cancel();
        throw Error("Incorrect ZIP length (长度不符)");
      }
      data.set(value, pos);
      pos += value.length;
    }
    if (pos !== data.length) throw Error("Incomplete ZIP member (文件不完整)");
  }
  let crc = -1;
  for (const byte of data) crc = crcTable[(crc ^ byte) & 255] ^ (crc >>> 8);
  if (data.length !== rom.length || (~crc >>> 0) !== rom.crc) throw Error("ZIP checksum mismatch (校验失败)");
  return { name: rom.name, data };
}
async function readCartridge(file) {
  const zipped = /\.zip$/i.test(file.name);
  if (!zipped && !/\.(nes|fds)$/i.test(file.name)) throw Error("Choose a .nes, .fds or .zip file (请选择游戏文件)");
  if (file.size > (zipped ? 2 * maxRom : maxRom)) throw Error("File too large (文件过大)");
  const bytes = new Uint8Array(await file.arrayBuffer());
  return zipped ? unzip(bytes) : { name: file.name, data: bytes };
}

return { unzip, readCartridge };
})();
modules["main.js"] = (() => {
const { $, ask, error, focusScreen } = modules["ui.js"];
const { drawCartridge } = modules["cartridge-art.js"];
const { createDisplay } = modules["display.js"];
const { createAudio } = modules["audio.js"];
const { createInput } = modules["input.js"];
const { createStorage, idbPut } = modules["storage.js"];
const { createBattery } = modules["battery.js"];
const { createSaves, saveKind } = modules["saves.js"];
const { withBytes, lastError } = modules["wasm.js"];
const { readCartridge } = modules["zip.js"];

// Embedded as base64 in the single-file build, a file next to the page otherwise.
async function asset(id, url) {
  const embedded = $(id);
  if (embedded) return Uint8Array.from(atob(embedded.textContent.trim()), c => c.charCodeAt(0));
  const response = await fetch(url);
  if (!response.ok) throw Error(url + " · HTTP " + response.status);
  return new Uint8Array(await response.arrayBuffer());
}

function main() {
  const player = { wasm: null, game: null, busy: false, paused: false, asking: false, statePending: false };
  const display = createDisplay(player);
  const audio = createAudio(player);
  const storage = createStorage();
  const { idbGet, getDatabase } = storage;
  const battery = createBattery(player, storage, message => {
    const note = $("save-note");
    if (note.textContent !== message) note.textContent = message;
  }, askPlayer);
  const saves = createSaves(player, storage, battery, { status, stateLoaded, resetGame, ask: askPlayer });
  const input = createInput(player, { flush: audio.flush, quickState: saves.quickState, resetGame, togglePause });
  let frameMs = 1000 / 60, previous = null, credit = 0, fpsStart = 0, frames = 0;
  let request = 0;
  $("dismiss").onclick = () => { $("error").hidden = true; };
  drawCartridge();
  setInterval(battery.persist, 4000);

  // The game waits for the answer.
  async function askPlayer(...question) {
    player.asking = true;
    input.clearInput();
    try { return await ask(...question); }
    finally {
      player.asking = false;
      clockReset();
    }
  }
  function stateLoaded() {
    input.restoreDevice();
    frameMs = 1e6 / player.wasm.frame_rate_milli();
    clockReset();
    display.render();
  }
  function clockReset() {
    previous = null;
    credit = frames = 0;
    fpsStart = performance.now();
    $("fps").textContent = "— FPS";
    audio.flush();
  }
  function status() {
    const { game, busy, paused, statePending, wasm } = player;
    const mode = busy ? "loading" : !game ? "idle" : paused ? "paused" : "playing";
    const labels = { loading: "Loading (载入中)", idle: "Standby (待机)", paused: "Paused (暂停)", playing: "Playing (运行中)" };
    if ($("state").dataset.mode !== mode) {
      $("state").textContent = labels[mode];
      $("state").dataset.mode = mode;
    }
    $("open").disabled = $("drop-hint").disabled = $("builtin").disabled = $("builtin-side").disabled =
      !wasm || busy || statePending;
    $("import-save").disabled = busy || statePending;
    $("export-battery").hidden = !game || !wasm.sram_len();
    for (const id of ["save-state", "load-state", "export-state", "export-battery"]) {
      $(id).disabled = !game || busy || statePending;
    }
    $("reset").disabled = $("pause").disabled = $("disk").disabled = !game || busy;
    showDisk();
    $("pause").lastElementChild.textContent = paused ? "Resume (继续)" : "Pause (暂停)";
    $("pause").firstElementChild.textContent = paused ? "▷" : "Ⅱ";
  }
  function togglePause() {
    player.paused = !player.paused;
    input.clearInput();
    clockReset();
    status();
    focusScreen();
  }
  function resetGame() {
    player.wasm.reset();
    input.clearInput();
    clockReset();
    display.render();
    focusScreen();
  }
  $("pause").onclick = togglePause;
  $("reset").onclick = resetGame;
  $("full").onclick = async () => {
    try {
      if (document.fullscreenElement) await document.exitFullscreen();
      else await $("monitor").requestFullscreen();
      if (player.game) focusScreen();
    } catch (e) { error("Fullscreen unavailable (无法全屏)", e); }
  };
  function tick(now) {
    const { game, paused, busy, asking, wasm } = player;
    if (game && !paused && !busy && !asking && !document.hidden) {
      if (previous !== null) credit = Math.min(credit + Math.max(0, now - previous), 3 * frameMs);
      previous = now;
      if (credit >= frameMs) {
        input.pollInput();
        while (credit >= frameMs) {
          for (let i = input.fast ? 4 : 1; i > 0; i--) {
            input.aim();
            wasm.run_frame();
            audio.sendAudio(input.fast);
            frames++;
          }
          credit -= frameMs;
        }
        display.render();
      }
      if (now - fpsStart >= 1000) {
        $("fps").textContent = (frames * 1000 / (now - fpsStart)).toFixed(1) + " FPS";
        showDisk();
        fpsStart = now;
        frames = 0;
      }
    }
    requestAnimationFrame(tick);
  }
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) { battery.persist(); input.clearInput(); }
    clockReset();
  });
  window.addEventListener("pagehide", () => { battery.persist(); input.clearInput(); clockReset(); });

  // `label` replaces the file name on screen, not in exported saves.
  async function openFile(file, label) {
    const { wasm } = player;
    if (!file || player.busy || player.statePending || !wasm) return;
    request++;
    player.busy = true;
    $("error").hidden = true;
    status();
    input.clearInput();
    clockReset();
    try {
      const { name, data } = await readCartridge(file);
      if (!await battery.canSwitch()) return;
      const fileName = new TextEncoder().encode(name);
      const result = withBytes(wasm, fileName, (namePtr, nameLen) =>
        withBytes(wasm, data, (ptr, len) => wasm.load_rom(ptr, len, namePtr, nameLen)));
      if (result === 2) {
        // A disk image and no BIOS yet: ask for it, then open this file again.
        diskWaiting = file;
        $("bios-prompt").hidden = false;
        return;
      }
      if (result !== 0) {
        throw lastError(wasm);
      }
      diskWaiting = null;
      $("bios-prompt").hidden = true;
      $("state-note").textContent = "";
      player.game = { name, crc: wasm.rom_crc32() >>> 0 };
      input.selectDevice();
      player.paused = false;
      frameMs = 1e6 / wasm.frame_rate_milli();
      $("rom-name").textContent = $("rom-name").title = label ?? name;
      $("mapper").textContent = wasm.disk_sides() ? "FDS · " + wasm.disk_sides() + (wasm.disk_sides() > 1 ? " sides" : " side") : "Mapper " + wasm.mapper_id();
      $("monitor").classList.add("loaded");
      $("idle").hidden = true;
      $("touch").hidden = false;
      await battery.restore();
      display.render();
      focusScreen();
    } catch (e) { error("Couldn’t open cartridge (无法载入游戏)", e); }
    finally { player.busy = false; clockReset(); status(); }
  }
  $("open").onclick = $("drop-hint").onclick = () => $("file").click();

  // Famicom Disk System: the BIOS is the player's own file, kept in IndexedDB.
  let diskWaiting = null;
  async function storedBios() {
    try { return await idbGet("bios", "disksys"); } catch { return undefined; }
  }
  $("bios-pick").onclick = () => $("bios-file").click();
  $("bios-file").onchange = async () => {
    const { wasm } = player;
    const file = $("bios-file").files[0];
    $("bios-file").value = "";
    if (!file) return;
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (withBytes(wasm, bytes, wasm.set_fds_bios) !== 0) {
      error("Not an FDS BIOS (不是磁碟机 BIOS)", "The disk system BIOS is exactly 8192 bytes (应为 8192 字节)");
      return;
    }
    try { await idbPut(await getDatabase(), "bios", "disksys", bytes); } catch {}
    $("bios-prompt").hidden = true;
    if (diskWaiting) openFile(diskWaiting);
  };
  function sideName(side) {
    return side < 0 ? "—" : (Math.floor(side / 2) + 1) + (side % 2 ? "B" : "A");
  }
  function showDisk() {
    const { game, wasm } = player;
    const sides = game ? wasm.disk_sides() : 0;
    $("disk").hidden = !sides;
    if (sides) $("disk-side").textContent = sideName(wasm.disk_inserted());
  }
  $("disk").onclick = () => {
    if (player.wasm.flip_disk() < 0) return;
    showDisk();
    focusScreen();
  };

  // A later file selection wins even if the download finishes last.
  $("builtin").onclick = $("builtin-side").onclick = async () => {
    const id = ++request;
    try {
      const bytes = await asset("builtin-rom", "star-basket.nes");
      if (id === request) openFile(new File([bytes], "star-basket.nes"), "Star Basket (接星星)");
    } catch (e) {
      if (id === request) error("Couldn’t open the built-in game (无法载入内置游戏)", e);
    }
  };
  function handleFile(file) {
    if (file && saveKind(file.name)) {
      request++;
      saves.importSave(file);
    } else openFile(file);
  }
  $("file").onchange = () => {
    const file = $("file").files[0];
    $("file").value = "";
    handleFile(file);
  };
  let dragDepth = 0;
  function fileDrag(e) { return Array.from(e.dataTransfer.types).includes("Files"); }
  window.addEventListener("dragenter", e => {
    if (fileDrag(e)) { e.preventDefault(); dragDepth++; $("drop-cover").hidden = false; }
  });
  window.addEventListener("dragover", e => {
    if (fileDrag(e)) { e.preventDefault(); e.dataTransfer.dropEffect = "copy"; }
  });
  window.addEventListener("dragleave", e => {
    if (fileDrag(e) && --dragDepth <= 0) { dragDepth = 0; $("drop-cover").hidden = true; }
  });
  window.addEventListener("drop", e => {
    e.preventDefault();
    dragDepth = 0;
    $("drop-cover").hidden = true;
    audio.unlockAudio();
    if (e.dataTransfer.files.length > 1) error("One file at a time (一次选择一个文件)", "Choose a game or save (请选择游戏或存档)");
    else handleFile(e.dataTransfer.files[0]);
  });

  async function boot() {
    const { instance } = await WebAssembly.instantiate(await asset("nes-wasm", "nes_web.wasm"), {});
    const wasm = instance.exports;
    const bios = await storedBios();
    if (bios instanceof Uint8Array) withBytes(wasm, bios, wasm.set_fds_bios);
    player.wasm = wasm;
    display.applyFilter();
    audio.init();
    status();
    requestAnimationFrame(tick);
  }
  boot().catch(e => {
    $("state").textContent = "Unavailable (不可用)";
    error("Player failed to start (启动失败)", e);
  });
}

main();

return {  };
})();
})();

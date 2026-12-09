"use strict";

(() => {
  const $ = id => document.getElementById(id);
  const screen = $("screen");
  const glass = $("glass");
  const gfx = screen.getContext("2d", { alpha: false });
  const decode = new TextDecoder();
  const maxRom = 64 * 1024 * 1024;
  let wasm, game, image, busy = false, paused = false;
  let frameMs = 1000 / 60, previous = null, credit = 0, fpsStart = 0, frames = 0;

  function error(title, cause) {
    $("error-title").textContent = title;
    $("error-text").textContent = cause.message || String(cause);
    $("error").hidden = false;
  }
  $("dismiss").onclick = () => { $("error").hidden = true; };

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
  drawCartridge();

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

  function withBytes(bytes, fn) {
    const ptr = wasm.alloc(bytes.length);
    if (!ptr && bytes.length) throw Error("Insufficient memory (内存不足)");
    try {
      new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
      return fn(ptr, bytes.length);
    } finally {
      wasm.dealloc(ptr, bytes.length);
    }
  }
  function render() {
    const ptr = wasm.frame_ptr();
    if (!image || image.data.buffer !== wasm.memory.buffer || image.data.byteOffset !== ptr) {
      const { width, height } = screen;
      image = new ImageData(new Uint8ClampedArray(wasm.memory.buffer, ptr, width * height * 4), width, height);
    }
    gfx.putImageData(image, 0, 0);
  }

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

  // The worklet owns its ring. Prime about 55 ms before playback, keep at most
  // 75 ms, and discard the oldest samples if a catch-up burst overfills it.
  function workletModule() {
    class Speaker extends AudioWorkletProcessor {
      constructor() {
        super();
        this.ring = new Float32Array(Math.ceil(sampleRate * .075));
        this.prime = Math.ceil(sampleRate * .055);
        this.clear();
        this.port.onmessage = ({ data }) => {
          if (data === "flush") { this.clear(); return; }
          const src = data.subarray(Math.max(0, data.length - this.ring.length));
          const tail = Math.min(src.length, this.ring.length - this.write);
          this.ring.set(src.subarray(0, tail), this.write);
          this.ring.set(src.subarray(tail), 0);
          this.write = (this.write + src.length) % this.ring.length;
          this.count = Math.min(this.ring.length, this.count + src.length);
        };
      }
      clear() { this.write = 0; this.count = 0; this.primed = false; }
      process(_, outputs) {
        const out = outputs[0][0];
        if (!out) return true;
        out.fill(0);
        if (this.count >= this.prime) this.primed = true;
        if (!this.primed) return true;
        const n = Math.min(this.count, out.length);
        const start = (this.write - this.count + this.ring.length) % this.ring.length;
        const tail = Math.min(n, this.ring.length - start);
        out.set(this.ring.subarray(start, start + tail));
        out.set(this.ring.subarray(0, n - tail), tail);
        this.count -= n;
        if (n < out.length) this.primed = false;
        return true;
      }
    }
    registerProcessor("nes-speaker", Speaker);
  }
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
    const source = "(" + workletModule.toString() + ")()";
    const blob = new Blob([source], { type: "text/javascript" });
    const url = URL.createObjectURL(blob);
    // Hosted multi-file builds ship the worklet as its own file (works under strict CSPs);
    // the single-file build falls back to blob: and data: URLs.
    const candidates = $("nes-wasm") ? [url] : ["speaker-worklet.js", url];
    candidates.push("data:text/javascript," + encodeURIComponent(source));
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
    wasm?.audio_init(audio.sampleRate);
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
    const n = wasm.audio_take();
    if (mute || !n || audio.state !== "running") return;
    const samples = new Float32Array(wasm.memory.buffer, wasm.audio_ptr(), n).slice();
    speaker.port.postMessage(samples, [samples.buffer]);
  }
  document.addEventListener("pointerdown", unlockAudio, { capture: true });
  document.addEventListener("pointerup", unlockAudio, { capture: true });
  document.addEventListener("keydown", unlockAudio, { capture: true });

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
  let statePending = false;
  function lastError() {
    return Error(decode.decode(new Uint8Array(wasm.memory.buffer, wasm.last_error_ptr(), wasm.last_error_len())));
  }
  async function quickState(save) {
    if (!game || busy || statePending) return;
    statePending = true;
    status();
    const note = $("state-note");
    try {
      let snapshot;
      if (save) {
        const length = wasm.state_save();
        if (!length) throw lastError();
        snapshot = new Uint8Array(wasm.memory.buffer, wasm.state_ptr(), length).slice();
      }
      const db = await getDatabase();
      if (save) {
        await new Promise((resolve, reject) => {
          const tx = db.transaction("states", "readwrite");
          tx.objectStore("states").put(snapshot, game.crc);
          tx.oncomplete = resolve;
          tx.onabort = () => reject(tx.error || Error("Save aborted"));
        });
        note.textContent = "State saved (已存档)";
      } else {
        const saved = await new Promise((resolve, reject) => {
          const req = db.transaction("states").objectStore("states").get(game.crc);
          req.onsuccess = () => resolve(req.result);
          req.onerror = () => reject(req.error);
        });
        if (saved === undefined) throw Error("No state saved for this ROM (此游戏尚无存档)");
        if (!(saved instanceof Uint8Array)) throw Error("Invalid state (存档无效)");
        if (withBytes(saved, wasm.state_load) !== 0) throw lastError();
        port2.value = String(wasm.get_device(1));
        screen.dataset.device = port2.value;
        frameMs = 1e6 / wasm.frame_rate_milli();
        clockReset();
        render();
        note.textContent = "State loaded (已读档)";
      }
    } catch (e) {
      note.textContent = (save ? "Save failed (存档失败) · " : "Load failed (读档失败) · ") + (e.message || e);
    } finally {
      statePending = false;
      status();
      focusScreen();
    }
  }
  $("save-state").onclick = () => quickState(true);
  $("load-state").onclick = () => quickState(false);
  function ram() {
    const n = wasm.sram_len();
    return new Uint8Array(wasm.memory.buffer, wasm.sram_ptr(), n);
  }
  function saveNotice(message) {
    $("save-note").textContent = message;
    $("save-note").hidden = !message;
  }
  async function restore(session) {
    if (!wasm.sram_len()) return;
    try {
      const db = await getDatabase();
      const saved = await new Promise((resolve, reject) => {
        const req = db.transaction("sram").objectStore("sram").get(session.crc);
        req.onsuccess = () => resolve(req.result);
        req.onerror = () => reject(req.error);
      });
      if (saved !== undefined && (!(saved instanceof Uint8Array) || withBytes(saved, wasm.sram_load) !== 0)) {
        throw Error("Incompatible save");
      }
      session.db = db;
      session.stored = ram().slice();
    } catch {
      saveNotice("Battery save unavailable for this game (此游戏的存档不可用)");
    }
  }
  function persist() {
    const session = game;
    if (!session?.db) return Promise.resolve();
    const current = ram();
    // Compare against the latest queued write; IndexedDB orders transactions
    // on this store. Start the transaction synchronously even during pagehide.
    const baseline = session.queued ?? session.stored;
    if (current.every((v, i) => v === baseline[i])) return session.pending ?? Promise.resolve();
    const snapshot = current.slice();
    session.queued = snapshot;
    session.pending = new Promise((resolve, reject) => {
      const tx = session.db.transaction("sram", "readwrite");
      tx.objectStore("sram").put(snapshot, session.crc);
      tx.oncomplete = resolve;
      tx.onabort = () => reject(tx.error);
    }).then(() => {
      session.stored = snapshot;
      if (game === session) saveNotice("");
    }).catch(() => {
      if (game === session) saveNotice("Retrying battery save (将重试存档)");
    }).finally(() => {
      if (session.queued === snapshot) { session.queued = null; session.pending = null; }
    });
    return session.pending;
  }
  setInterval(persist, 4000);

  const keys = new Map(Object.entries({
    KeyX: 1, KeyK: 1, KeyZ: 2, KeyJ: 2, ShiftLeft: 4, ShiftRight: 4, Enter: 8,
    ArrowUp: 16, KeyW: 16, ArrowDown: 32, KeyS: 32, ArrowLeft: 64, KeyA: 64, ArrowRight: 128, KeyD: 128
  }));
  const held = new Set(), touches = new Map();
  let fast = false; // Hold Tab on the game screen: 4x speed, muted (as on desktop).
  const focusScreen = () => screen.focus({ preventScroll: true });
  const port2 = $("port2");
  let pointer = null, pendingPress = null, paddle = 128;
  function selectDevice() {
    pointer = pendingPress = null;
    paddle = 128;
    screen.dataset.device = port2.value;
    if (game) wasm.set_device(1, Number(port2.value));
  }
  port2.onchange = () => {
    selectDevice();
    if (game) focusScreen();
  };
  function pointerInput(sample = pointer) {
    if (port2.value === "0") return;
    // The canvas rectangle already includes integer scaling, aspect and fullscreen.
    const rect = screen.getBoundingClientRect();
    const x = sample ? Math.floor((sample.x - rect.left) * 256 / rect.width) : -1;
    const y = sample ? Math.floor((sample.y - rect.top) * 240 / rect.height) : -1;
    const fire = !!sample?.fire;
    if (port2.value === "1") {
      wasm.set_zapper(1, x, y, fire);
    } else {
      if (sample) paddle = Math.min(255, Math.max(0, x));
      wasm.set_vaus(1, paddle, fire);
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
    fast = false;
    held.clear();
    touches.clear();
    pointer = pendingPress = null;
    showTouch();
    if (game) { wasm.set_buttons(0, 0); wasm.set_buttons(1, 0); pointerInput(); }
  }
  let padsAllowed = true;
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
      try { pads = Array.from(navigator.getGamepads()).filter(p => p?.connected && p.mapping === "standard"); }
      catch { padsAllowed = false; } // Some iframe permissions policies disable this API.
    }
    wasm.set_buttons(0, bits | gamepadBits(pads[0]));
    wasm.set_buttons(1, gamepadBits(pads[1]));
  }
  document.addEventListener("keydown", e => {
    if (!game || e.metaKey || e.altKey) return;
    if (!e.ctrlKey && (e.code === "F5" || e.code === "F8")) {
      e.preventDefault();
      if (!e.repeat) quickState(e.code === "F5");
      return;
    }
    if (busy) return;
    if (e.code === "KeyP" && !e.ctrlKey || e.code === "KeyR" && e.ctrlKey) {
      e.preventDefault();
      if (!e.repeat) { if (e.ctrlKey) resetGame(); else togglePause(); }
    } else if (e.code === "Tab" && !e.shiftKey && !e.ctrlKey && !paused && document.activeElement === screen) {
      e.preventDefault(); // Shift+Tab still leaves the screen.
      fast = true;
    } else if (!e.ctrlKey && document.activeElement === screen && keys.has(e.code)) {
      e.preventDefault();
      held.add(e.code);
    }
  });
  document.addEventListener("keyup", e => {
    held.delete(e.code);
    if (e.code === "Tab") fast = false;
  });
  screen.addEventListener("blur", clearInput);
  window.addEventListener("blur", clearInput);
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

  function clockReset() {
    previous = null;
    credit = frames = 0;
    fpsStart = performance.now();
    $("fps").textContent = "— FPS";
    speaker?.port.postMessage("flush");
  }
  function status() {
    const mode = busy ? "loading" : !game ? "idle" : paused ? "paused" : "playing";
    const labels = { loading: "Loading (载入中)", idle: "Standby (待机)", paused: "Paused (暂停)", playing: "Playing (运行中)" };
    $("state").textContent = labels[mode];
    $("state").dataset.mode = mode;
    $("open").disabled = $("drop-hint").disabled = $("builtin").disabled = $("builtin-side").disabled =
      !wasm || busy || statePending;
    $("save-state").disabled = $("load-state").disabled = !game || busy || statePending;
    $("reset").disabled = $("pause").disabled = $("disk").disabled = !game || busy;
    showDisk();
    $("pause").lastElementChild.textContent = paused ? "Resume (继续)" : "Pause (暂停)";
    $("pause").firstElementChild.textContent = paused ? "▷" : "Ⅱ";
  }
  function togglePause() {
    paused = !paused;
    clearInput();
    clockReset();
    status();
    focusScreen();
  }
  function resetGame() {
    wasm.reset();
    clearInput();
    clockReset();
    render();
    focusScreen();
  }
  $("pause").onclick = togglePause;
  $("reset").onclick = resetGame;
  $("full").onclick = async () => {
    try {
      if (document.fullscreenElement) await document.exitFullscreen();
      else await $("monitor").requestFullscreen();
      if (game) focusScreen();
    } catch (e) { error("Fullscreen unavailable (无法全屏)", e); }
  };
  function tick(now) {
    if (game && !paused && !busy && !document.hidden) {
      if (previous !== null) credit = Math.min(credit + Math.max(0, now - previous), 3 * frameMs);
      previous = now;
      if (credit >= frameMs) {
        pollInput();
        while (credit >= frameMs) {
          for (let i = fast ? 4 : 1; i > 0; i--) {
            pointerInput(pointer?.fire ? pointer : pendingPress ?? pointer);
            pendingPress = null;
            wasm.run_frame();
            sendAudio(fast);
            frames++;
          }
          credit -= frameMs;
        }
        render();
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
    if (document.hidden) { persist(); clearInput(); }
    clockReset();
  });
  window.addEventListener("pagehide", () => { persist(); clearInput(); clockReset(); });

  async function openFile(file) {
    if (!file || busy || statePending || !wasm) return;
    busy = true;
    $("error").hidden = true;
    status();
    clearInput();
    clockReset();
    try {
      const { name, data } = await readCartridge(file);
      await persist();
      const result = withBytes(data, wasm.load_rom);
      if (result === 2) {
        // A disk image and no BIOS yet: ask for it, then open this file again.
        diskWaiting = file;
        $("bios-prompt").hidden = false;
        return;
      }
      if (result !== 0) {
        throw lastError();
      }
      diskWaiting = null;
      $("bios-prompt").hidden = true;
      withBytes(new TextEncoder().encode(name), wasm.apply_name_region);
      $("state-note").textContent = "";
      game = { crc: wasm.rom_crc32() >>> 0 };
      selectDevice();
      paused = false;
      frameMs = 1e6 / wasm.frame_rate_milli();
      $("rom-name").textContent = $("rom-name").title = name;
      $("mapper").textContent = wasm.disk_sides() ? "FDS · " + wasm.disk_sides() + (wasm.disk_sides() > 1 ? " sides" : " side") : "Mapper " + wasm.mapper_id();
      $("monitor").classList.add("loaded");
      $("idle").hidden = true;
      $("touch").hidden = false;
      saveNotice("");
      await restore(game);
      render();
      focusScreen();
    } catch (e) { error("Couldn’t open cartridge (无法载入游戏)", e); }
    finally { busy = false; clockReset(); status(); }
  }
  $("open").onclick = $("drop-hint").onclick = () => $("file").click();

  // Famicom Disk System: the BIOS is the player's own file, kept in IndexedDB.
  let diskWaiting = null;
  async function storedBios() {
    try {
      const db = await getDatabase();
      return await new Promise((resolve, reject) => {
        const req = db.transaction("bios").objectStore("bios").get("disksys");
        req.onsuccess = () => resolve(req.result);
        req.onerror = () => reject(req.error);
      });
    } catch { return undefined; }
  }
  $("bios-pick").onclick = () => $("bios-file").click();
  $("bios-file").onchange = async () => {
    const file = $("bios-file").files[0];
    $("bios-file").value = "";
    if (!file) return;
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (withBytes(bytes, wasm.set_fds_bios) !== 0) {
      error("Not an FDS BIOS (不是磁碟机 BIOS)", "The disk system BIOS is exactly 8192 bytes (应为 8192 字节)");
      return;
    }
    try {
      const db = await getDatabase();
      db.transaction("bios", "readwrite").objectStore("bios").put(bytes, "disksys");
    } catch {}
    $("bios-prompt").hidden = true;
    if (diskWaiting) openFile(diskWaiting);
  };
  function sideName(side) {
    return side < 0 ? "—" : (Math.floor(side / 2) + 1) + (side % 2 ? "B" : "A");
  }
  function showDisk() {
    const sides = game ? wasm.disk_sides() : 0;
    $("disk").hidden = !sides;
    if (sides) $("disk-side").textContent = sideName(wasm.disk_inserted());
  }
  $("disk").onclick = () => {
    const sides = wasm.disk_sides();
    if (!sides) return;
    const side = wasm.disk_inserted();
    wasm.insert_disk(side < 0 ? 0 : (side + 1) % sides);
    showDisk();
    focusScreen();
  };
  // The built-in cartridge: Star Basket, an original game made for this player (games/star-basket).
  async function builtinCartridge() {
    const embedded = $("builtin-rom");
    let bytes;
    if (embedded) bytes = Uint8Array.from(atob(embedded.textContent.trim()), c => c.charCodeAt(0));
    else {
      const response = await fetch("star-basket.nes");
      if (!response.ok) throw Error("star-basket.nes · HTTP " + response.status);
      bytes = new Uint8Array(await response.arrayBuffer());
    }
    return new File([bytes], "Star Basket (接星星).nes");
  }
  $("builtin").onclick = $("builtin-side").onclick = () => {
    if (busy || statePending || !wasm) return;
    builtinCartridge().then(openFile, e => error("Couldn’t open the built-in game (无法载入内置游戏)", e));
  };
  $("file").onchange = () => {
    const file = $("file").files[0];
    $("file").value = "";
    openFile(file);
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
    unlockAudio();
    if (e.dataTransfer.files.length > 1) error("One cartridge at a time (请选择一个游戏)", "Choose a .nes, .fds or .zip file (请选择游戏文件)");
    else openFile(e.dataTransfer.files[0]);
  });

  async function boot() {
    const embedded = $("nes-wasm");
    let bytes;
    if (embedded) {
      const binary = atob(embedded.textContent.trim());
      bytes = Uint8Array.from(binary, c => c.charCodeAt(0));
    } else {
      const response = await fetch("nes_web.wasm");
      if (!response.ok) throw Error("nes_web.wasm · HTTP " + response.status);
      bytes = await response.arrayBuffer();
    }
    const { instance } = await WebAssembly.instantiate(bytes, {});
    wasm = instance.exports;
    const bios = await storedBios();
    if (bios instanceof Uint8Array) withBytes(bios, wasm.set_fds_bios);
    applyFilter();
    if (speaker) wasm.audio_init(audio.sampleRate);
    status();
    requestAnimationFrame(tick);
  }
  boot().catch(e => {
    $("state").textContent = "Unavailable (不可用)";
    error("Player failed to start (启动失败)", e);
  });
})();

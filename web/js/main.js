import { $, ask, error, focusScreen } from "./ui.js";
import { drawCartridge } from "./cartridge-art.js";
import { createDisplay } from "./display.js";
import { createAudio } from "./audio.js";
import { createInput } from "./input.js";
import { createStorage, idbPut } from "./storage.js";
import { createBattery } from "./battery.js";
import { createSaves, saveKind } from "./saves.js";
import { withBytes, lastError } from "./wasm.js";
import { readCartridge } from "./zip.js";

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

import { $, ask, error, focusScreen } from "./ui.js";
import { drawCartridge } from "./cartridge-art.js";
import { createDisplay } from "./display.js";
import { createAudio } from "./audio.js";
import { createInput } from "./input.js";
import { createStorage, createTransactions } from "./storage.js";
import { createBattery } from "./battery.js";
import { createSaves, saveKind } from "./saves.js";
import { withBytes, guard, lastError, damage } from "./wasm.js";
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
  const player = { wasm: null, game: null, busy: false, paused: false, held: 0, statePending: false, stopped: false };
  const display = createDisplay(player);
  const audio = createAudio(player);
  const storage = createStorage();
  const transact = createTransactions(storage);
  const battery = createBattery(player, storage, message => {
    const note = $("save-note");
    if (note.textContent !== message) note.textContent = message;
  }, askPlayer, { conflict, changed: () => saves.refresh() });
  const saves = createSaves(player, storage, battery, { status, stateLoaded, resetGame, stopped, ask: askPlayer, hold });
  const input = createInput(player, { flush: audio.flush, quickState: saves.quickState, resetGame, togglePause });
  let frameMs = 1000 / 60, previous = null, credit = 0, fpsStart = 0, frames = 0;
  let request = 0;
  $("dismiss").onclick = () => { $("error").hidden = true; };
  drawCartridge();
  setInterval(battery.autosave, 1000);

  // The game waits, for an answer or while one save takes another's place.
  async function hold(task) {
    player.held++;
    input.clearInput();
    try { return await task(); }
    finally {
      player.held--;
      clockReset();
    }
  }
  function askPlayer(...question) {
    return hold(() => ask(...question));
  }

  // Two pages have saved this game. The choice shows over everything, even in
  // fullscreen, with the game paused; put off, it moves below the console.
  let pausedFor = false;
  function conflict(on) {
    const box = $("conflict");
    if (on && player.stopped) return;
    if (on) {
      box.hidden = $("keep-later").hidden = false;
      if (box.showPopover) {
        box.popover = "manual";
        box.showPopover();
      }
      if (!player.paused) { pausedFor = true; setPaused(true); }
      // Not on a button: the player may be in the middle of pressing keys.
      box.focus({ preventScroll: true });
    } else {
      box.popover = null;
      box.hidden = true;
      playOn();
    }
  }
  function playOn() {
    if (pausedFor && player.paused) setPaused(false);
    pausedFor = false;
  }
  $("keep-later").onclick = () => {
    $("conflict").popover = null;
    $("keep-later").hidden = true;
    playOn();
    focusScreen();
  };
  function stateLoaded() {
    input.showDevice();
    frameMs = 1e6 / player.wasm.frame_rate_milli();
    clockReset();
    display.render();
  }
  function clockReset() {
    previous = null;
    credit = frames = 0;
    fpsStart = performance.now();
    $("fps").textContent = "— FPS";
    input.forgetTaps();
    audio.flush();
  }
  function status() {
    const { game, busy, paused, statePending, wasm } = player;
    const { stopped } = player;
    const mode = stopped ? "stopped" : !wasm ? "starting" : busy ? "loading" : !game ? "idle" : paused ? "paused" : "playing";
    const labels = {
      starting: "Starting (启动中)", loading: "Loading (载入中)", idle: "Standby (待机)", paused: "Paused (暂停)", playing: "Playing (运行中)", stopped: "Stopped (已停止)"
    };
    if ($("state").dataset.mode !== mode) {
      $("state").textContent = labels[mode];
      $("state").dataset.mode = mode;
    }
    $("open").disabled = $("drop-hint").disabled = $("builtin").disabled = $("builtin-side").disabled =
      !wasm || busy || statePending || stopped;
    $("import-save").disabled = busy || statePending || stopped;
    $("bios-replace").disabled = $("bios-remove").disabled = !wasm || busy || statePending || stopped;
    $("export-battery").hidden = !game || !wasm.sram_len();
    for (const id of ["save-state", "load-state", "export-state", "export-battery", "earlier", "keep-other", "keep-mine"]) {
      $(id).disabled = !game || busy || statePending || stopped && !["export-battery", "earlier"].includes(id);
    }
    $("reset").disabled = $("pause").disabled = $("disk").disabled = !game || busy || stopped;
    showDisk();
    $("pause").lastElementChild.textContent = paused ? "Resume (继续)" : "Pause (暂停)";
    $("pause").firstElementChild.textContent = paused ? "▷" : "Ⅱ";
  }
  function setPaused(paused) {
    player.paused = paused;
    input.clearInput();
    clockReset();
    status();
  }
  function togglePause() {
    pausedFor = false;
    setPaused(!player.paused);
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
    requestAnimationFrame(tick);
    try { play(now); }
    catch (e) {
      if (player.stopped) return;
      // Not a frozen picture without a word.
      error("The game stopped. If it doesn’t resume, reload the page to go on from the last save " +
        "(游戏中断，如果无法继续，请刷新页面，从上次存档接着玩)", e);
      setPaused(true);
    }
  }
  // The core has crashed. What the game has saved is still in its memory.
  const reload = "Reload the page and open the game again. To be safe, export the in-game save first. " +
    "(请刷新页面，重新打开游戏；保险起见可以先导出游戏内存档。)";
  function stopped(e) {
    player.stopped = player.paused = true;
    // While a game is being opened the RAM may be that of another one already.
    // The last game has been saved by then.
    if (player.busy) player.game = null;
    console.error(e);
    // The call that failed has yet to return to whoever made it.
    setTimeout(() => {
      audio.flush();
      status();
      error("The emulator has stopped (模拟器已停止)", reload);
      battery.persist();
    });
  }
  function play(now) {
    const { game, paused, busy, held, wasm } = player;
    if (game && !paused && !busy && !held && !document.hidden) {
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
  }
  function lookAround() {
    if (!player.game) return;
    battery.check();
    saves.refresh();
  }
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) { battery.leave(); input.clearInput(); }
    else lookAround();
    clockReset();
  });
  window.addEventListener("pagehide", () => { battery.leave(true); input.clearInput(); clockReset(); });
  // Back from the browser's memory of recent pages, or from another window.
  window.addEventListener("pageshow", e => { if (e.persisted) lookAround(); });
  window.addEventListener("focus", lookAround);
  // Signs that the player is about to leave: the pointer on its way to the
  // tabs, Ctrl or Cmd held down. Without a change this does nothing.
  window.addEventListener("blur", () => { battery.persist(); });
  document.documentElement.addEventListener("mouseleave", () => { battery.persist(); });
  window.addEventListener("keydown", e => { if (e.key === "Control" || e.key === "Meta") battery.persist(); });

  // `label` replaces the file name on screen, not in exported saves.
  async function openFile(file, label) {
    const { wasm } = player;
    if (!file || player.busy || player.statePending || !wasm) return;
    if (player.stopped) { error("The emulator has stopped (模拟器已停止)", reload); return; }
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
      conflict(false);
      player.game = { name, crc: wasm.rom_crc32() >>> 0, twin: wasm.twin_crc32() >>> 0, reopen: () => openFile(file, label) };
      input.gameOpened();
      if (wasm.is_vs_system()) {
        $("state-note").textContent = "Arcade game: Select drops a coin, Start begins. (街机游戏：Select 投币，Start 开始。)";
      }
      if (damage(wasm)) error("Damaged game file (游戏文件不完整)", damage(wasm));
      player.paused = false;
      frameMs = 1e6 / wasm.frame_rate_milli();
      $("rom-name").textContent = $("rom-name").title = label ?? name;
      $("mapper").textContent = wasm.disk_sides() ? "FDS · " + wasm.disk_sides() + (wasm.disk_sides() > 1 ? " sides" : " side") : "Mapper " + wasm.mapper_id();
      $("monitor").classList.add("loaded");
      $("idle").hidden = true;
      $("touch").hidden = false;
      await battery.restore();
      await saves.refresh();
      display.render();
      focusScreen();
    } catch (e) { error("Couldn’t open cartridge (无法载入游戏)", e); }
    finally { player.busy = false; clockReset(); status(); }
  }
  $("open").onclick = $("drop-hint").onclick = () => $("file").click();

  // Famicom Disk System: the BIOS is the player's own file, kept in IndexedDB.
  // Any that could be one is taken, so it may turn out not to work: it can
  // always be replaced or removed.
  let diskWaiting = null;
  async function storedBios() {
    try { return await storage.idbGet("bios", "disksys"); } catch { return undefined; }
  }
  $("bios-pick").onclick = $("bios-replace").onclick = () => $("bios-file").click();
  $("bios-file").onchange = async () => {
    const { wasm } = player;
    const file = $("bios-file").files[0];
    $("bios-file").value = "";
    if (!file) return;
    const notOne = why => error("Not an FDS BIOS (不是磁碟机 BIOS)", why);
    if (file.size !== 8192) { notOne("The disk system BIOS is exactly 8192 bytes (应为 8192 字节)"); return; }
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (player.busy || player.stopped) return;
    if (withBytes(wasm, bytes, wasm.set_fds_bios) !== 0) {
      notOne("The size is right, but nothing could start with this file (大小对，但用这个文件无法开机)");
      return;
    }
    let done = "BIOS chosen. (已选择 BIOS。)";
    try { await transact("bios", tx => { tx.objectStore("bios").put(bytes, "disksys"); }); }
    catch { done += " This browser couldn’t keep it and will ask again next time. (浏览器没能存下它，下次还会再问。)"; }
    $("bios-prompt").hidden = $("error").hidden = true;
    $("bios").hidden = false;
    if (diskWaiting) await openFile(diskWaiting);
    else if (player.game && wasm.disk_sides() && await askPlayer("Start this game again with the new BIOS? It goes on from its in-game save.",
      "要用新的 BIOS 重新开始这个游戏吗？会从游戏内存档接着玩。", "Start again (重新开始)")) await player.game.reopen();
    $("state-note").textContent = done;
  };
  $("bios-remove").onclick = async () => {
    try { await transact("bios", tx => { tx.objectStore("bios").delete("disksys"); }); }
    catch (e) { error("Couldn’t remove the BIOS (无法移除 BIOS)", e); return; }
    player.wasm.forget_fds_bios();
    $("bios").hidden = true;
    $("state-note").textContent = "BIOS removed from this browser. All saves are still here. (已从本浏览器移除 BIOS，存档都还在。)";
    focusScreen();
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

  // Firefox keeps buttons enabled over a reload, before there is anything to
  // do what they say.
  status();
  async function boot() {
    const { instance } = await WebAssembly.instantiate(await asset("nes-wasm", "nes_web.wasm"), {});
    const wasm = guard(instance.exports, stopped);
    const bios = await storedBios();
    if (bios instanceof Uint8Array) withBytes(wasm, bios, wasm.set_fds_bios);
    $("bios").hidden = bios === undefined;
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

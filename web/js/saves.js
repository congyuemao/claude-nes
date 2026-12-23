import { $, focusScreen } from "./ui.js";
import { withBytes, lastError } from "./wasm.js";
import { idbPut } from "./storage.js";
import { batteryRam } from "./battery.js";

export function saveKind(name) {
  if (/\.(sav|srm)$/i.test(name)) return "battery";
  if (/\.state[1-4]?$/i.test(name)) return "state";
  return null;
}

export function exportName(rom, kind) {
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

export function createSaves(player, storage, battery, { status, stateLoaded, resetGame, ask }) {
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

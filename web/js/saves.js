import { $, focusScreen } from "./ui.js";
import { withBytes, lastError } from "./wasm.js";
import { createTransactions } from "./storage.js";
import { same, readCopies, addCopies, keepCopies } from "./copies.js";
import { createEarlier } from "./earlier.js";

export function saveKind(name) {
  // With `.bak`: the backups that the desktop player makes.
  if (/\.(sav|srm)(\.bak\d*)?$/i.test(name)) return "battery";
  if (/\.state[1-4]?(\.bak\d*)?$/i.test(name)) return "state";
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

export function createSaves(player, storage, battery, { status, stateLoaded, resetGame, stopped, ask, hold }) {
  const transact = createTransactions(storage);
  // Quick saves and dropped files report next to the game, the buttons below
  // it where they are.
  const beside = $("state-note"), panel = $("transfer-note");
  const picker = $("save-file");
  const openFirst = "Open the game first, then import the save. (请先打开游戏，再导入存档。)";
  const keptBelow = " The in-game save it replaced is under “Earlier saves”. (被替换的游戏内存档在“之前的存档”里。)";
  const earlier = createEarlier(player, storage, { restore: restoreCopy, save: exportCopy });

  async function run(note, action, task) {
    if (!player.game) { note.textContent = openFirst; return; }
    if (player.stopped) { note.textContent = "The emulator has stopped. Reload the page first. (模拟器已停止，请先刷新页面。)"; return; }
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

  // `change` replaces what is in the battery RAM, alone or with all the rest.
  // What was there is kept, and with it `moment`, the state of right now, if the
  // player wants to be able to come back to it. All of that or nothing: first
  // the core has to accept the new save, then one transaction keeps the old one
  // and lets go of the oldest. Without room for that the player decides, with
  // everything as it was until then.
  async function exchange(wasm, change, why, moment) {
    const now = snapshot(wasm);
    const back = () => {
      if (withBytes(wasm, now, wasm.state_load) === 0) return;
      // Nothing to go on from: the game must not run on in what was refused.
      const e = lastError(wasm);
      stopped(e);
      throw e;
    };
    const { saved, kept, same } = await battery.swap(change, back, why, moment);
    if (saved) return { saved, kept };
    const [what, whatZh] = moment ? ["this moment and its in-game save", "此刻的进度和游戏内存档"]
      : ["the in-game save you have now", "你现在的游戏内存档"];
    if (await ask("This browser couldn’t keep " + what + ". Go on and lose it? Cancel to stay where you are and export it.",
      "浏览器没能留下" + whatZh + "。仍要继续、丢掉它吗？取消可以留在原处，先导出它。", "Lose it (丢掉)")) {
      change();
      return { saved: same || await battery.persist(why) };
    }
    throw Error("Nothing changed (未做更改)");
  }

  async function load(wasm, bytes, moment) {
    if (!(bytes instanceof Uint8Array)) throw Error("Invalid state (存档无效)");
    const { kept } = await exchange(wasm, () => {
      if (withBytes(wasm, bytes, wasm.state_load) === 0) return;
      const error = lastError(wasm);
      if (error.message.includes("different ROM")) error.message += " (存档属于其他游戏)";
      else if (error.message.includes("Unsupported save-state version")) error.message += " (不支持此存档版本)";
      else error.message += " (无法读取此即时存档)";
      throw error;
    }, "state", moment);
    stateLoaded();
    return kept ? keptBelow : "";
  }

  async function loadBattery(wasm, bytes, why) {
    let fit;
    const { saved, kept } = await exchange(wasm, () => {
      fit = withBytes(wasm, bytes, wasm.sram_load);
      if (fit !== 0 && fit !== 2) throw Error("Wrong save size. Nothing changed. (存档大小不符，未做更改。)");
    }, why);
    resetGame();
    if (!saved) return { fit, more: " Not saved here. Export the in-game save. (未能保存，请导出游戏内存档。)" };
    return { fit, more: kept ? keptBelow : "" };
  }

  // A released player writes over the quick state without looking. So the last
  // one this code knew of has a record of its own (copies.js).
  function overwritten(last, main) {
    return last === undefined || same(last, main) ? [] : [{ bytes: last, why: "old" }];
  }
  async function keepOverwritten() {
    const { game } = player;
    if (!game) return;
    try {
      await transact("states", tx => {
        const store = tx.objectStore("states"), main = store.get(game.crc), last = store.get([game.crc]);
        last.onsuccess = () => {
          const replaced = overwritten(last.result, main.result);
          if (!replaced.length) return;
          keepCopies(store, game.crc, replaced);
          if (main.result === undefined) store.delete([game.crc]);
          else store.put(main.result, [game.crc]);
        };
      });
    } catch { /* No room for it now. The record stays until there is. */ }
  }
  async function refresh() {
    await keepOverwritten();
    await earlier.refresh();
  }

  function quickState(save) {
    return run(beside, save ? "Save failed (存档失败)" : "Load failed (读档失败)", async (wasm, game) => {
      if (save) {
        const bytes = snapshot(wasm);
        const { kept } = await transact("states", (tx, out) => {
          const store = tx.objectStore("states"), main = store.get(game.crc), last = store.get([game.crc]);
          readCopies(store, game.crc, copies => {
            const replaced = overwritten(last.result, main.result);
            if (main.result !== undefined && !same(main.result, bytes)) replaced.push({ bytes: main.result, why: "newer" });
            out.kept = replaced.length;
            if (out.kept) addCopies(store, game.crc, copies, replaced);
            store.put(bytes, game.crc);
            store.put(bytes, [game.crc]);
            tx.commit?.();
          });
        });
        if (kept) earlier.refresh();
        return "State saved (已存档)";
      }
      return hold(async () => {
        const saved = await storage.idbGet("states", game.crc) ?? (game.twin && await storage.idbGet("states", game.twin));
        if (!saved) throw Error("No state saved for this ROM (此游戏尚无存档)");
        return "State loaded (已读档)" + await load(wasm, saved);
      });
    });
  }

  // From the list of earlier saves.
  function restoreCopy(kind, key, when) {
    return run(panel, "Couldn’t restore (恢复失败)", async (wasm, game) => {
      const bytes = await earlier.read(kind, key);
      if (kind === "sram") {
        if (!await ask("Go back to the in-game save from " + when + " and restart the game? The one you have now stays in the list.",
          "要换回 " + when + " 的游戏内存档，并重新开始游戏吗？现在的存档会留在列表里。", "Go back (换回)")) return "";
        const { more } = await hold(() => loadBattery(wasm, bytes, "restore"));
        return "In-game save restored and game reset. (已恢复游戏内存档并重置游戏。)" + more;
      }
      return hold(async () => {
        const entry = { bytes: snapshot(wasm), why: "moment" };
        const moment = { store: "states", work: tx => keepCopies(tx.objectStore("states"), game.crc, [entry], bytes) };
        try {
          const more = await load(wasm, bytes, moment);
          return "State loaded. Press F5 to make it the quick state. (已读取，按 F5 设为即时存档。)" + more;
        } finally { earlier.refresh(); }
      });
    });
  }

  async function exportCopy(kind, key) {
    try {
      const { game } = player, name = exportName(game.name, kind === "states" ? "state" : "battery");
      download(name, await earlier.read(kind, key));
      panel.textContent = "Download started (已开始下载) · " + name;
    } catch (e) {
      panel.textContent = "Export failed (导出失败) · " + (e.message || e);
    }
  }

  // Two pages have saved the same game: this page's save, or the other's?
  function choose(mine) {
    return run(beside, "Couldn’t switch saves (切换存档失败)", wasm => hold(async () => {
      if (mine) {
        const { saved } = await battery.swap(() => {}, () => {}, "choice");
        if (!saved) throw Error("Both saves are still there (两份存档都还在)");
        return "This page’s save is the main one now. The other is under “Earlier saves”. " +
          "(已改用本页的存档，另一份在“之前的存档”里。)";
      }
      if (!await battery.takeOther()) throw Error("Both saves are still there (两份存档都还在)");
      resetGame();
      return "Went over to the other page’s save. This page’s is under “Earlier saves”. " +
        "(已改用另一个页面的存档，本页的在“之前的存档”里。)";
    }));
  }

  function exportSave(kind) {
    const note = panel;
    try {
      const { game, wasm } = player;
      const name = exportName(game.name, kind);
      download(name, kind === "state" ? snapshot(wasm) : battery.ram());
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
      if (!file.size) throw Error("The file is empty (文件是空的)");
      if (file.size > 16 * 1024 * 1024) throw Error("File too large for a save (文件过大，不是存档)");
      const bytes = new Uint8Array(await file.arrayBuffer());
      if (kind === "state") {
        return "State imported. Press F5 to keep it. (已导入即时存档，按 F5 保存。)" + await hold(() => load(wasm, bytes));
      }
      if (withBytes(wasm, bytes, wasm.sram_of_another_game)) {
        throw Error("This save is the disk of another game. Nothing changed. (这是另一张磁碟的存档，未做更改。)");
      }
      const [disk, diskZh] = wasm.disk_sides() ? ["For a disk game that is the whole disk. ", "磁碟游戏的存档是整张磁碟。"] : ["", ""];
      if (!await ask("Replace this game’s in-game save with “" + file.name + "” and restart the game? " + disk +
        "The save you have now stays on this page, under “Earlier saves”.",
      "要用“" + file.name + "”替换这个游戏现在的游戏内存档，并重新开始游戏吗？" + diskZh + "现在的存档会留在本页的“之前的存档”里。",
      "Replace (替换)")) {
        return "Import cancelled (已取消导入)";
      }
      const { fit, more } = await hold(() => loadBattery(wasm, bytes, "import"));
      return (fit === 2
        ? "Size differs. Imported the part that fits, with nothing left of the save before, and reset. " +
          "(大小不符，已导入匹配的部分，没有混入原来的存档，并重置了游戏。)"
        : "In-game save imported and game reset. (已导入游戏内存档并重置游戏。)") + more;
    });
  }

  $("save-state").onclick = () => quickState(true);
  $("load-state").onclick = () => quickState(false);
  $("export-state").onclick = () => exportSave("state");
  $("export-battery").onclick = () => exportSave("battery");
  $("keep-other").onclick = () => choose(false);
  $("keep-mine").onclick = () => choose(true);
  $("import-save").onclick = () => {
    if (player.game) picker.click();
    else panel.textContent = openFirst;
  };
  picker.onchange = () => {
    const file = picker.files[0];
    picker.value = "";
    if (file) importSave(file, panel);
  };
  return { quickState, importSave, refresh };
}

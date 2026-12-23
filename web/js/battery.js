import { idbPut } from "./storage.js";
import { withBytes } from "./wasm.js";

const failed = "Couldn’t save in this browser. Export the in-game save before leaving. " +
  "(浏览器无法保存，离开前请导出游戏内存档。)";

export function batteryRam(wasm) {
  return new Uint8Array(wasm.memory.buffer, wasm.sram_ptr(), wasm.sram_len());
}

export function createBattery(player, storage, notice) {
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
    if (confirm("Couldn’t save. Discard unsaved progress and open another game? " +
      "Cancel to keep playing and export your in-game save.\n" +
      "保存失败。要丢弃未保存的进度并打开其他游戏吗？取消可继续当前游戏并导出游戏内存档。")) return true;
    notice("Kept the current game. Export the in-game save. (已保留当前游戏，请导出游戏内存档。)");
    return false;
  }
  return { restore, persist, canSwitch };
}

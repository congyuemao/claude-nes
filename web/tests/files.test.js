import test from "node:test";
import assert from "node:assert/strict";
import { exportName, saveKind } from "../js/saves.js";
import { assignPads } from "../js/input.js";
import { createBattery } from "../js/battery.js";

test("exports use the game leaf name, including its extension", () => {
  assert.equal(exportName("Zelda.nes", "state"), "Zelda.nes.state1");
  assert.equal(exportName("folder/游戏 (Japan).fds", "battery"), "游戏 (Japan).fds.sav");
  assert.equal(exportName('a\\b\\Test<>:"|?*\x01.nes', "battery"), "Test.nes.sav");
  assert.equal(exportName("CON.nes", "state"), "_CON.nes.state1");
});

test("only the final extension identifies a save, regardless of case", () => {
  for (const ext of ["sav", "SRM", "SaV"]) assert.equal(saveKind("Game.nes." + ext), "battery");
  for (const ext of ["state", "STATE1", "state2", "State3", "state4"]) {
    assert.equal(saveKind("Game.nes." + ext), "state");
  }
  for (const name of ["game.nes", "a.sav.bak", "state", "a.state0", "a.state5", "a.state12", "a.srm.zip"]) {
    assert.equal(saveKind(name), null);
  }
});

test("unplugging player one leaves player two in place and frees the first port", () => {
  const pad = index => ({ index, connected: true, mapping: "standard" });
  const a = pad(1), b = pad(3), c = pad(0);
  assert.deepEqual(assignPads([null, null], [null, a, null, b]), [a, b]);
  assert.deepEqual(assignPads([1, 3], [null, null, null, b]), [null, b]);
  assert.deepEqual(assignPads([null, 3], [c, b]), [c, b]);
  assert.deepEqual(assignPads([1, 3], [c, a, b]), [a, b]);
  assert.deepEqual(assignPads([1, 3], [c, { ...a, connected: false }, b]), [c, b]);
  assert.deepEqual(assignPads([1, 3], [a, { ...b, mapping: "" }]), [a, null]);
});

function batteryFixture(saved) {
  const ram = Uint8Array.of(1, 2);
  const notices = [], writes = [];
  const db = {
    transaction() {
      const tx = {
        objectStore: () => ({ put: bytes => writes.push({ bytes, tx }) })
      };
      return tx;
    }
  };
  const storage = { idbGet: async () => saved, getDatabase: async () => db };
  const wasm = {
    memory: { buffer: ram.buffer },
    sram_ptr: () => 0,
    sram_len: () => ram.length
  };
  const battery = createBattery({ game: { crc: 42 }, wasm }, storage, message => notices.push(message));
  return { ram, battery, notices, writes, wasm };
}

test("a shorter save from an older player still loads", async () => {
  const { battery, notices, wasm } = batteryFixture(Uint8Array.of(9));
  let loaded = 0;
  Object.assign(wasm, { alloc: () => 1, dealloc() {}, sram_load: (ptr, length) => { loaded = length; return 2; } });
  await battery.restore();
  assert.equal(loaded, 1);
  assert.deepEqual(notices, [""]);
});

test("a longer stored save is untouched until a confirmed import", async () => {
  const { ram, battery, notices, writes } = batteryFixture(Uint8Array.of(9, 9, 9));
  await battery.restore();
  assert.match(notices.at(-1), /doesn’t fit/);
  assert.deepEqual([...ram], [1, 2]);
  ram[0] = 3;
  assert.equal(await battery.persist(), false);
  assert.equal(writes.length, 0);
  const imported = battery.persist(true);
  await Promise.resolve();
  assert.deepEqual([...writes[0].bytes], [3, 2]);
  writes[0].tx.oncomplete();
  assert.equal(await imported, true);
});

test("switch waits for the pending write and keeps the game on failure unless discarded", async t => {
  const { ram, battery, notices, writes } = batteryFixture();
  await battery.restore();
  let discard = false;
  const original = globalThis.confirm;
  globalThis.confirm = () => discard;
  t.after(() => {
    if (original === undefined) delete globalThis.confirm;
    else globalThis.confirm = original;
  });
  ram[1] = 7;
  const autosave = battery.persist();
  const switching = battery.canSwitch();
  assert.equal(writes.length, 1);
  writes[0].tx.onabort();
  assert.equal(await autosave, false);
  assert.equal(await switching, false);
  assert.match(notices.at(-1), /Kept.*Export the in-game save/);
  discard = true;
  const retry = battery.canSwitch();
  writes[1].tx.onabort();
  assert.equal(await retry, true);
  assert.deepEqual([...ram], [1, 7]);
});

test("a failed explicit import retries even when the bytes match initial RAM", async () => {
  const { battery, notices, writes } = batteryFixture();
  await battery.restore();
  const imported = battery.persist(true);
  writes[0].tx.onabort();
  assert.equal(await imported, false);
  assert.match(notices.at(-1), /Export the in-game save/);
  const retry = battery.persist();
  writes[1].tx.oncomplete();
  assert.equal(await retry, true);
  assert.equal(await battery.persist(), true);
  assert.equal(writes.length, 2);
});

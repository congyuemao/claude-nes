import test from "node:test";
import assert from "node:assert/strict";
import { exportName, saveKind } from "../js/saves.js";
import { assignPads } from "../js/input.js";
import { createBrowser } from "./browser.js";

test("exports use the game leaf name, including its extension", () => {
  assert.equal(exportName("Zelda.nes", "state"), "Zelda.nes.state1");
  assert.equal(exportName("folder/游戏 (Japan).fds", "battery"), "游戏 (Japan).fds.sav");
  assert.equal(exportName('a\\b\\Test<>:"|?*\x01.nes', "battery"), "Test.nes.sav");
  assert.equal(exportName("CON.nes", "state"), "_CON.nes.state1");
});

test("the extension identifies a save, regardless of case and with .bak after it", () => {
  for (const ext of ["sav", "SRM", "SaV"]) assert.equal(saveKind("Game.nes." + ext), "battery");
  for (const ext of ["state", "STATE1", "state2", "State3", "state4"]) {
    assert.equal(saveKind("Game.nes." + ext), "state");
  }
  // The desktop player's backups.
  for (const name of ["a.nes.sav.bak", "a.sav.bak2", "a.SAV.BAK17"]) assert.equal(saveKind(name), "battery");
  assert.equal(saveKind("a.nes.state1.bak"), "state");
  for (const name of ["game.nes", "a.nes.bak", "a.sav.back", "state", "a.state0", "a.state5", "a.state5.bak", "a.state12", "a.srm.zip"]) {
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

// One page over the IndexedDB stand-in; `saved` is what an older player stored.
async function batteryFixture(saved) {
  const browser = createBrowser();
  if (saved) browser.plant("sram", 42, saved);
  const page = await browser.open(42);
  return { browser, page, battery: page.battery, notices: page.notes, main: () => browser.main(42) };
}
const failure = () => new DOMException("Disk", "UnknownError");

test("a shorter save from an older player still loads", async () => {
  const { page, notices, main } = await batteryFixture(Uint8Array.of(9));
  assert.deepEqual([...page.ram], [9, 0]);
  assert.deepEqual(notices, [""]);
  assert.deepEqual(main(), [9]);
});

test("a longer stored save is untouched until a confirmed import", async () => {
  const { page, battery, browser, notices, main } = await batteryFixture(Uint8Array.of(9, 9, 9));
  assert.match(notices.at(-1), /doesn’t fit/);
  assert.deepEqual([...page.ram], [0, 0]);
  assert.equal(await page.press(3, 0), false);
  assert.match(notices.at(-1), /doesn’t fit/);
  assert.deepEqual(main(), [9, 9, 9]);
  assert.deepEqual(browser.copies(42).map(copy => copy.bytes), [[3, 0]]);
  assert.deepEqual(page.conflicts, [], "there is no choice between a save that fits and one that doesn't");
  assert.equal(await battery.persist(true), true);
  assert.deepEqual(main(), [3, 0]);
  assert.deepEqual(browser.copies(42).map(copy => copy.bytes), [[9, 9, 9]]);
});

test("after an import over a save that doesn't fit, everything is as usual", async () => {
  const { page, browser, main } = await batteryFixture(Uint8Array.of(9, 9, 9));
  assert.equal((await page.swap([3, 0], "import")).saved, true);
  assert.deepEqual(main(), [3, 0]);
  browser.oldPageSaves(42, 7, 7);
  await page.battery.check();
  assert.deepEqual(page.conflicts, [true]);
});

test("switch waits for the pending write and keeps the game on failure unless discarded", async () => {
  const { page, battery, browser, notices, main } = await batteryFixture();
  let open;
  browser.gate = new Promise(resolve => { open = resolve; });
  const autosave = page.press(1, 7);
  let switched = "waiting";
  const switching = battery.canSwitch().then(result => { switched = result; });
  await browser.settled();
  assert.equal(switched, "waiting");
  browser.failNext = failure();
  browser.gate = null;
  open();
  assert.equal(await autosave, false);
  await switching;
  assert.equal(switched, false);
  assert.match(notices.at(-1), /Kept.*Export the in-game save/);
  page.answer = true;
  browser.failNext = failure();
  assert.equal(await battery.canSwitch(), true);
  assert.deepEqual([...page.ram], [1, 7]);
  assert.equal(main(), undefined);
});

test("a failed explicit import retries even when the bytes match initial RAM", async () => {
  const { battery, browser, notices, main } = await batteryFixture();
  browser.failNext = failure();
  assert.equal(await battery.persist(true), false);
  assert.match(notices.at(-1), /Export the in-game save/);
  assert.equal(main(), undefined);
  assert.equal(await battery.persist(), true);
  assert.deepEqual(main(), [0, 0]);
  const { commits } = browser;
  assert.equal(await battery.persist(), true);
  assert.equal(browser.commits, commits);
});

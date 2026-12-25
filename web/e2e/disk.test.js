// Disk games: the BIOS the player brings, saves of other disks, damaged files.
import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { startServer, launch, profile, ready, press, inGame, exported, answer, says, list, button } from "./setup.js";
import { makeBios, makeDisk, makeGame } from "./game.js";

let browser, host;
before(async () => { [browser, host] = await Promise.all([launch(), startServer()]); });
after(async () => { await browser?.close(); host?.server.close(); });

const visible = (page, id) => page.locator("#" + id).isVisible();
const plays = (page, name) => page.waitForFunction(name => document.querySelector("#rom-name").textContent === name &&
  document.querySelector("#state").dataset.mode === "playing", name);
const colour = page => page.evaluate(() => [...document.querySelector("#screen").getContext("2d").getImageData(9, 9, 1, 1).data].join());
async function shows(page, want) {
  for (let i = 0; i < 200 && await colour(page) !== want; i++) await page.waitForTimeout(30);
  assert.equal(await colour(page), want);
}
// The colour of the BIOS in use, once it is there to stay. Before that all is
// grey or black, and for one frame whatever the palette holds.
async function shown(page, but) {
  let now, last;
  for (let i = 0; i < 100; i++) {
    [last, now] = [now, await colour(page)];
    const [r, g, b] = now.split(",");
    if (now === last && now !== but && !(r === g && g === b)) return now;
    await page.waitForTimeout(150);
  }
  throw Error("The screen stays " + now);
}
async function openDisk(page, disk) {
  await ready(page);
  await page.setInputFiles("#file", disk);
  await plays(page, disk.name);
}

test("a BIOS that doesn't work can be replaced and removed, also after a reload, and no save goes with it", async () => {
  const { context, open, saved, records, close } = await profile(browser, host.origin);
  const page = await open();
  await press(page, "A");
  await saved(1, 0);
  assert.equal(await visible(page, "bios"), false, "of no interest to anyone else");
  const disk = makeDisk();
  await page.setInputFiles("#file", disk);
  await page.locator("#bios-prompt").waitFor();
  // Files that can't be one are refused, and the question stays.
  for (const [buffer, why] of [[Buffer.alloc(0x2000), "nothing could start"], [Buffer.alloc(100), "exactly 8192"]]) {
    await page.setInputFiles("#bios-file", { ...makeBios(), buffer });
    await says(page, "error-text", why);
    assert.ok(await visible(page, "bios-prompt"));
    assert.equal(await visible(page, "bios"), false);
  }
  await page.setInputFiles("#bios-file", makeBios(0x16));
  await plays(page, disk.name);
  assert.equal(await visible(page, "bios-prompt") || await visible(page, "error"), false);
  const first = await shown(page);

  await page.reload();
  await openDisk(page, disk);
  assert.equal(await visible(page, "bios-prompt"), false, "asked for once");
  await shows(page, first);
  // Replaced: first for later, then at once.
  await page.setInputFiles("#bios-file", makeBios(0x2a));
  await answer(page, false);
  await says(page, "state-note", "BIOS chosen");
  assert.equal(await colour(page), first);
  await page.setInputFiles("#bios-file", makeBios(0x2a));
  await answer(page, true);
  await page.waitForFunction(() => document.querySelector("#state").dataset.mode === "playing");
  const second = await shown(page, first);
  await page.reload();
  await openDisk(page, disk);
  await shows(page, second);

  await page.locator("#bios-remove").click();
  await says(page, "state-note", "BIOS removed");
  assert.equal(await visible(page, "bios"), false);
  await page.waitForFunction(() => document.querySelector("#state").dataset.mode === "playing");
  await page.reload();
  await ready(page);
  assert.equal(await visible(page, "bios"), false);
  await page.setInputFiles("#file", disk);
  await page.locator("#bios-prompt").waitFor();
  assert.deepEqual((await records()).main, [1, 0]);
  await context.pages()[0].close();
  await close();
});

test("a BIOS from a released player that never worked doesn't get in the way", async () => {
  const { open, close } = await profile(browser, host.origin);
  // It took everything of the right size.
  const old = await open("v0.4.0", null);
  await ready(old);
  await old.evaluate(() => new Promise((resolve, reject) => {
    const request = indexedDB.open("claude-nes", 3);
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const tx = request.result.transaction("bios", "readwrite");
      tx.objectStore("bios").put(new Uint8Array(0x2000), "disksys");
      tx.oncomplete = () => { request.result.close(); resolve(); };
    };
  }));
  await old.close();
  const page = await open("web", null);
  await ready(page);
  assert.ok(await visible(page, "bios"), "there is one, so it can be removed");
  await page.setInputFiles("#file", makeDisk());
  await page.locator("#bios-prompt").waitFor();
  await page.setInputFiles("#bios-file", makeBios());
  await plays(page, "Disk ONE.fds");
  await close();
});

test("the disk of another game is not imported, the same one from another kind of file is", async () => {
  const { open, close } = await profile(browser, host.origin);
  const page = await open("web", null);
  await ready(page);
  await page.setInputFiles("#file", makeDisk("TWO"));
  await page.locator("#bios-prompt").waitFor();
  await page.setInputFiles("#bios-file", makeBios());
  await plays(page, "Disk TWO.fds");
  const other = (await exported(page)).all;
  await openDisk(page, makeDisk("ONE"));
  const own = (await exported(page)).all, state = (await exported(page, page.locator("#export-state"))).all;
  assert.equal(own.length, other.length);
  const file = (name, buffer) => ({ name, mimeType: "application/octet-stream", buffer });
  await page.setInputFiles("#save-file", file("taken along.sav", other));
  await says(page, "transfer-note", "disk of another game");
  assert.ok((await exported(page)).all.equals(own));
  // A save made on this disk, 100 bytes from its end.
  const played = Buffer.from(own);
  played.fill(0x5a, own.length - 100);
  await page.setInputFiles("#save-file", file("taken along.sav", played));
  await page.locator("#question-text", { hasText: "the whole disk" }).waitFor();
  await answer(page, true);
  await says(page, "transfer-note", "In-game save imported");
  assert.ok((await exported(page)).all.equals(played));
  await page.waitForTimeout(500);

  // The same disk without a header: it goes on from there and takes the state.
  await openDisk(page, { ...makeDisk("ONE", { header: 0 }), name: "Bare.fds" });
  assert.ok((await exported(page)).all.equals(played));
  await page.setInputFiles("#save-file", file("Disk ONE.fds.state1", state));
  await says(page, "transfer-note", "State imported");
  assert.ok((await exported(page)).all.equals(own));
  await list(page).filter({ hasText: "replaced by loading a state" }).waitFor();
  assert.ok((await exported(page, button(list(page).first(), /Export/))).all.equals(played));
  await close();
});

test("a disk image with a side missing says so and plays", async () => {
  const { open, close } = await profile(browser, host.origin);
  const page = await open("web", null);
  await ready(page);
  await page.setInputFiles("#file", makeDisk("ONE", { header: 2 }));
  await page.locator("#bios-prompt").waitFor();
  await page.setInputFiles("#bios-file", makeBios());
  await plays(page, "Disk ONE.fds");
  await says(page, "error-text", "of its 2 sides, side 2 can't be read");
  assert.equal(await page.locator("#mapper").textContent(), "FDS · 1 side");
  await page.setInputFiles("#file", makeGame());
  await plays(page, "Game 0.nes");
  assert.equal(await visible(page, "error"), false);
  assert.equal((await inGame(page)).length, 2);
  await close();
});

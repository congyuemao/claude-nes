// No progress is lost without a word: two pages with one game, a released
// player beside this one, imports, loaded states, and leaving the page.
import { test, describe, before, after } from "node:test";
import assert from "node:assert/strict";
import { startServer, launch, profile, openGame, press, inGame, exported, list, button, answer, says, browserName, isChromium } from "./setup.js";
import { makeGame, makeSave } from "./game.js";

let browser, host;
before(async () => { [browser, host] = await Promise.all([launch(), startServer()]); });
after(async () => { await browser?.close(); host?.server.close(); });

const conflict = page => page.locator("#conflict");
const lookAt = page => page.evaluate(() => window.dispatchEvent(new Event("focus")));
// The save in the game, and what the list of earlier ones hands out. There is
// always one in these tests; the list may take a moment to show it.
async function recoverable(page) {
  const found = [await inGame(page)], rows = list(page).filter({ hasText: "In-game save" });
  await rows.first().waitFor();
  for (const row of await rows.all()) {
    found.push((await exported(page, button(row, /Export/))).bytes);
  }
  return found.map(String);
}

describe("two pages with the same game", { concurrency: 3 }, () => {
  for (const existing of [false, true]) {
    for (const choice of ["other", "mine"]) {
      const start = existing ? 1 : 0;
      test(`the later one ${choice === "mine" ? "goes on with its own" : "takes over the other"} save, ` +
        (existing ? "over an existing one" : "from nothing"), async () => {
        const { open, records, saved, close } = await profile(browser, host.origin);
        if (existing) {
          const before = await open();
          await press(before, "A");
          await saved(1, 0);
          await before.close();
        }
        const a = await open(), b = await open();
        assert.deepEqual(await inGame(b), [start, 0]);
        await press(a, "A", 2);
        await saved(start + 2, 0);
        await press(b, "B", 1);
        await conflict(b).waitFor({ state: "visible" });
        assert.equal(await b.locator("#state").getAttribute("data-mode"), "paused");
        await says(b, "save-note", "Another page saved this game");
        assert.deepEqual((await records()).main, [start + 2, 0], "the first page's save stays");
        assert.deepEqual((await records()).copies, [{ bytes: [start, 1], why: "page", open: true }]);
        assert.equal(await conflict(a).isVisible(), false);

        await b.locator(choice === "mine" ? "#keep-mine" : "#keep-other").click();
        await conflict(b).waitFor({ state: "hidden" });
        const [mine, other] = [[start, 1], [start + 2, 0]];
        await says(b, "state-note", "Earlier saves");
        assert.deepEqual(await inGame(b), choice === "mine" ? mine : other);
        assert.deepEqual((await records()).main, choice === "mine" ? mine : other);
        assert.equal(await b.locator("#state").getAttribute("data-mode"), "playing");
        assert.deepEqual((await recoverable(b)).sort(), [mine, other].map(String).sort());

        // The other one comes back with the button, and again nothing is lost.
        await button(list(b).first(), /Restore/).click();
        await answer(b, true);
        await says(b, "transfer-note", "In-game save restored");
        assert.deepEqual(await inGame(b), choice === "mine" ? other : mine);
        assert.deepEqual([...new Set(await recoverable(b))].sort(), [mine, other].map(String).sort());
        await press(b, "B");
        await close();
      });
    }
  }

  test("the choice can wait, the game goes on, and closing keeps both", async () => {
    const { open, records, saved, close } = await profile(browser, host.origin);
    const a = await open(), b = await open();
    await press(a, "A");
    await saved(1, 0);
    await press(b, "B");
    await conflict(b).waitFor({ state: "visible" });
    await b.locator("#keep-later").click();
    assert.equal(await b.locator("#state").getAttribute("data-mode"), "playing");
    assert.equal(await conflict(b).isVisible(), true, "still there, below the console");
    await press(b, "B", 2);
    // Another game: first a question, and no is no.
    await b.setInputFiles("#file", makeGame(3));
    await answer(b, false);
    assert.deepEqual(await inGame(b), [0, 3]);
    await b.close();
    assert.deepEqual((await records()).main, [1, 0]);
    const c = await open();
    assert.deepEqual((await recoverable(c)).sort(), ["0,3", "1,0"]);
    await close();
  });

  test("another game after the question leaves the first one's progress in its list", async () => {
    const { open, saved, close } = await profile(browser, host.origin);
    const a = await open(), b = await open();
    await press(a, "A");
    await saved(1, 0);
    await press(b, "B");
    await conflict(b).waitFor({ state: "visible" });
    await b.setInputFiles("#file", makeGame(3));
    await answer(b, true);
    await b.waitForFunction(() => document.querySelector("#rom-name").textContent === "Game 3.nes" &&
      document.querySelector("#state").dataset.mode === "playing");
    assert.equal(await conflict(b).isVisible(), false);
    assert.equal(await b.locator("#save-note").textContent(), "");
    assert.equal(await list(b).count(), 0);
    await openGame(b);
    assert.deepEqual((await recoverable(b)).sort(), ["0,1", "1,0"]);
    await close();
  });

  test("a page that is looked at again says at once that there is a newer save", async () => {
    const { open, saved, close } = await profile(browser, host.origin);
    const a = await open(), b = await open();
    await lookAt(b);
    await b.waitForTimeout(300);
    assert.equal(await conflict(b).isVisible(), false);
    await press(a, "A");
    await saved(1, 0);
    await lookAt(b);
    await conflict(b).waitFor({ state: "visible" });
    await close();
  });

  test("the choice works with the keyboard alone and doesn't take keys meant for the game", async () => {
    const { open, saved, close } = await profile(browser, host.origin);
    const a = await open(), b = await open();
    await press(a, "A");
    await saved(1, 0);
    await press(b, "B");
    await conflict(b).waitFor({ state: "visible" });
    await b.bringToFront();
    for (const key of ["Enter", "x", " "]) await b.keyboard.press(key);
    assert.equal(await conflict(b).isVisible(), true);
    await b.keyboard.press("Tab");
    assert.equal(await b.evaluate(() => document.activeElement.id), "keep-other");
    await b.keyboard.press("Tab");
    await b.keyboard.press("Enter");
    await says(b, "state-note", "This page’s save is the main one");
    assert.deepEqual(await inGame(b), [0, 1]);
    const row = list(b).first();
    await button(row, /Restore/).focus();
    await b.keyboard.press("Enter");
    await b.locator("#question").waitFor({ state: "visible" });
    assert.equal(await b.evaluate(() => document.activeElement.id), "question-no");
    await b.keyboard.press("Tab");
    await b.keyboard.press("Enter");
    await says(b, "transfer-note", "In-game save restored");
    assert.deepEqual(await inGame(b), [1, 0]);
    await close();
  });
});

describe("a released player in another tab", { concurrency: 3 }, () => {
  test("that writes over a newer save: the page notices, and both are there", async () => {
    const { open, saved, close } = await profile(browser, host.origin);
    const old = await open("v0.4.0"), page = await open();
    await press(page, "A", 2);
    await saved(2, 0);
    await press(old, "B");
    await saved(0, 1);
    await lookAt(page);
    await conflict(page).waitFor({ state: "visible" });
    await page.locator("#keep-other").click();
    await says(page, "state-note", "Earlier saves");
    assert.deepEqual((await recoverable(page)).sort(), ["0,1", "2,0"]);
    await close();
  });

  test("that writes over a save when its page is long closed: the next start has both", async () => {
    const { open, saved, close } = await profile(browser, host.origin);
    const old = await open("v0.4.0"), page = await open();
    await press(page, "A", 2);
    await saved(2, 0);
    await page.close();
    await press(old, "B");
    await saved(0, 1);
    const next = await open();
    await says(next, "save-note", "Earlier saves");
    assert.deepEqual((await recoverable(next)).sort(), ["0,1", "2,0"]);
    await button(list(next).first(), /Restore/).click();
    await answer(next, true);
    await saved(2, 0);
    // The released player reads what this one wrote.
    const again = await open("v0.4.0");
    assert.deepEqual(await inGame(again), [2, 0]);
    await close();
  });

  test("that writes over a quick state when its page is long closed: the next start has both", async () => {
    const { open, records, saved, close } = await profile(browser, host.origin);
    const old = await open("v0.4.0"), page = await open();
    await press(page, "A");
    await saved(1, 0);
    await page.keyboard.press("F5");
    await says(page, "state-note", "State saved");
    await page.close();
    await press(old, "B");
    await saved(0, 1);
    await old.keyboard.press("F5");
    await says(old, "state-note", "State saved");
    await old.close();
    const next = await open(), state = list(next).filter({ hasText: "State," });
    await button(state, /Restore/).click();
    await says(next, "transfer-note", "State loaded");
    assert.deepEqual(await inGame(next), [1, 0]);
    assert.equal((await records("states")).copies.filter(copy => copy.why === "old").length, 1);
    await close();
  });

  test("that keeps a newer version from changing the database: games start all the same", async () => {
    const { context, open, close } = await profile(browser, host.origin);
    await open("v0.4.0");
    const newer = await context.newPage();
    await newer.goto(host.origin + "/empty");
    await newer.evaluate(() => new Promise((resolve, reject) => {
      const request = indexedDB.open("claude-nes", 4);
      request.onblocked = resolve;
      request.onsuccess = () => reject(Error("the released page was to hold it up"));
    }));
    const page = await open();
    await says(page, "save-note", "Battery storage unavailable");
    await press(page, "A");
    assert.deepEqual(await inGame(page), [1, 0]);
    await close();
  });

  test("that has saved first: its save stays, and so does this page's", async () => {
    const { open, records, saved, close } = await profile(browser, host.origin);
    const old = await open("v0.4.0"), page = await open();
    await press(old, "A", 2);
    await saved(2, 0);
    await press(page, "B");
    await conflict(page).waitFor({ state: "visible" });
    assert.deepEqual((await records()).main, [2, 0]);
    await page.locator("#keep-mine").click();
    await says(page, "state-note", "Earlier saves");
    assert.deepEqual((await recoverable(page)).sort(), ["0,1", "2,0"]);
    assert.equal((await records()).version, 3);
    await close();
  });
});

describe("leaving the page right after a change", { concurrency: 3 }, () => {
  const ways = {
    "closing the tab": async page => {
      // Firefox drops some writes of a busy page that is being closed. There it
      // takes the pointer on its way to the tab, which comes well before.
      if (browserName === "firefox") {
        await page.evaluate(() => document.documentElement.dispatchEvent(new MouseEvent("mouseleave")));
        await page.waitForTimeout(100);
      }
      await page.close();
    },
    "reloading": page => page.reload(),
    "going to another page": page => page.goto(host.origin + "/empty"),
    "following a link": page => page.evaluate(() => { location.href = "/empty"; })
  };
  for (const [name, leave] of Object.entries(ways)) {
    test(name + " keeps it", async () => {
      const { context, open, close } = await profile(browser, host.origin);
      await context.addInitScript(() => { window.autosaveEvery = 1e6; });
      const page = await open();
      await press(page, "A", 3);
      await leave(page);
      const next = await open();
      assert.deepEqual(await inGame(next), [3, 0]);
      assert.equal(await list(next).count(), 0);
      assert.equal(await next.locator("#save-note").textContent(), "");
      // Also from a second round, on top of a stored save.
      await press(next, "B", 2);
      await leave(next);
      const last = await open();
      assert.deepEqual(await inGame(last), [3, 2]);
      await close();
    });
  }

  test("does not overturn a later choice of an older save", async () => {
    const { context, open, saved, close } = await profile(browser, host.origin);
    const first = await open();
    await press(first, "A");
    await saved(1, 0);
    await first.keyboard.press("F5");
    await says(first, "state-note", "State saved");
    await context.addInitScript(() => { window.autosaveEvery = 1e6; });
    const gone = await open();
    await press(gone, "B");
    await gone.evaluate(() => { location.href = "/empty"; });
    await gone.waitForURL("**/empty");
    await press(first, "A", 2);
    await saved(3, 0);
    // Back to the very bytes that the page left behind came from.
    await first.keyboard.press("F8");
    await saved(1, 0);
    await first.close();
    const next = await open();
    assert.deepEqual(await inGame(next), [1, 0]);
    assert.deepEqual((await recoverable(next)).sort(), ["1,0", "1,1", "3,0"]);
    await close();
  });

  test("keeps this page's progress in a conflict too", async () => {
    const { open, saved, close } = await profile(browser, host.origin);
    const a = await open(), b = await open();
    await press(a, "A");
    await saved(1, 0);
    await press(b, "B");
    await conflict(b).waitFor({ state: "visible" });
    await b.locator("#keep-later").click();
    await press(b, "B", 2);
    await b.reload();
    await openGame(b);
    assert.deepEqual((await recoverable(b)).sort(), ["0,3", "1,0"]);
    await close();
  });
});

test("back from the back/forward cache the page goes on saving, or tells of a newer save", { skip: !isChromium && "tested in Chromium" }, async () => {
  // The headless shell has no such cache, the whole browser does.
  const own = await launch({ channel: browserName, ignoreDefaultArgs: ["--disable-back-forward-cache"] });
  try {
    const { open, saved, close } = await profile(own, host.origin);
    const page = await open();
    await press(page, "A");
    const away = async () => {
      await page.evaluate(() => { location.href = "/empty"; });
      await page.waitForURL("**/empty");
    };
    const back = async () => {
      await page.goBack({ waitUntil: "commit" });
      assert.equal(await page.locator("#rom-name").textContent(), "Game 0.nes", "the page itself came back");
    };
    await away();
    await back();
    await press(page, "A");
    await saved(2, 0);
    assert.equal(await list(page).count(), 0);
    await away();
    const other = await open();
    assert.deepEqual(await inGame(other), [2, 0]);
    await press(other, "B");
    await saved(2, 1);
    await back();
    await conflict(page).waitFor({ state: "visible" });
    await close();
  } finally { await own.close(); }
});

describe("imports and states", { concurrency: 3 }, () => {
  const pick = (page, file) => page.setInputFiles("#save-file", file);

  test("an import keeps what it replaces, even what was not stored yet", async () => {
    const { context, open, records, saved, close } = await profile(browser, host.origin);
    await context.addInitScript(() => { window.autosaveEvery = 1e6; });
    const page = await open();
    await press(page, "A", 3);
    await pick(page, makeSave(9, 9));
    await page.locator("#question-text", { hasText: "stays on this page" }).waitFor();
    await answer(page, true);
    await says(page, "transfer-note", "In-game save imported");
    await saved(9, 9);
    assert.deepEqual((await recoverable(page)).sort(), ["3,0", "9,9"]);
    assert.deepEqual((await records()).copies.map(copy => copy.why), ["import"]);
    await close();
  });

  test("cancelling, wrong files and empty ones change nothing", async () => {
    const { open, records, saved, close } = await profile(browser, host.origin);
    const page = await open();
    await press(page, "A");
    await saved(1, 0);
    await pick(page, makeSave(9, 9));
    await answer(page, false);
    await says(page, "transfer-note", "Import cancelled");
    await pick(page, { ...makeSave(9), name: "photo.png" });
    await says(page, "transfer-note", "Choose a .sav or .state");
    await pick(page, { ...makeSave(), buffer: Buffer.alloc(0) });
    await says(page, "transfer-note", "The file is empty");
    await pick(page, { ...makeSave(), buffer: Buffer.alloc(17 * 1024 * 1024) });
    await says(page, "transfer-note", "File too large");
    await pick(page, { ...makeSave(9), name: "x.state" });
    await says(page, "transfer-note", "Import failed");
    const other = await open("web", makeGame(4));
    const state = await exported(other, other.locator("#export-state"));
    await pick(page, { name: "other.state1", mimeType: "application/octet-stream", buffer: state.all });
    await says(page, "transfer-note", "different ROM");
    assert.deepEqual(await inGame(page), [1, 0]);
    await press(page, "A");
    await saved(2, 0);
    assert.deepEqual((await records()).copies, []);
    await close();
  });

  test("F5 over an older state and F8 to an older in-game save keep both", async () => {
    const { open, records, saved, close } = await profile(browser, host.origin);
    const page = await open();
    await press(page, "A");
    await page.keyboard.press("F5");
    await says(page, "state-note", "State saved");
    await press(page, "A");
    await page.keyboard.press("F5");
    await list(page).filter({ hasText: "replaced by a newer one" }).waitFor();
    assert.equal((await records("states")).copies.length, 1);
    await press(page, "B");
    await saved(2, 1);
    await page.keyboard.press("F8");
    await says(page, "state-note", "Earlier saves");
    assert.deepEqual(await inGame(page), [2, 0]);
    await saved(2, 0);
    assert.deepEqual((await recoverable(page)).sort(), ["2,0", "2,1"]);
    // And the first state, from the list.
    await button(list(page).filter({ hasText: "replaced by a newer one" }), /Restore/).click();
    await says(page, "transfer-note", "State loaded");
    assert.deepEqual(await inGame(page), [1, 0]);
    await list(page).filter({ hasText: "the moment before you went back" }).waitFor();
    // An earlier state exported and imported again is the same one.
    const file = await exported(page, button(list(page).filter({ hasText: "replaced by a newer one" }), /Export/));
    assert.match(file.name, /^Game[ _]0\.nes\.state1$/); // WebKit on Linux doesn't like spaces.
    await press(page, "B", 3);
    await pick(page, { name: file.name, mimeType: "application/octet-stream", buffer: file.all });
    await says(page, "transfer-note", "State imported");
    assert.deepEqual(await inGame(page), [1, 0]);
    await close();
  });
});

describe("storage that fails", { concurrency: 3 }, () => {
  test("without any storage the game still plays, imports and exports, and asks before losing progress", async () => {
    const { context, open, close } = await profile(browser, host.origin);
    await context.addInitScript(() => {
      Object.defineProperty(window, "indexedDB", { value: { open() { throw new DOMException("Not here", "SecurityError"); } } });
      Object.defineProperty(window, "localStorage", { get() { throw new DOMException("Not here", "SecurityError"); } });
    });
    const page = await open();
    await says(page, "save-note", "Battery storage unavailable");
    await press(page, "A", 2);
    await says(page, "save-note", "Couldn’t save in this browser");
    assert.deepEqual(await inGame(page), [2, 0]);
    await page.setInputFiles("#save-file", makeSave(9, 9));
    await answer(page, true);
    await page.locator("#question-text", { hasText: "couldn’t keep the in-game save" }).waitFor();
    await answer(page, false);
    await says(page, "transfer-note", "Nothing changed");
    assert.deepEqual(await inGame(page), [2, 0]);
    await press(page, "A");
    await page.setInputFiles("#save-file", makeSave(9, 9));
    await answer(page, true);
    await page.locator("#question-text", { hasText: "couldn’t keep the in-game save" }).waitFor();
    await answer(page, true);
    await says(page, "transfer-note", "Not saved here");
    assert.deepEqual(await inGame(page), [9, 9]);
    await page.keyboard.press("F5");
    await says(page, "state-note", "Save failed");
    await page.setInputFiles("#file", makeGame(2));
    await page.locator("#question-text", { hasText: "lose it" }).waitFor();
    await answer(page, false);
    assert.equal(await page.locator("#rom-name").textContent(), "Game 0.nes");
    await close();
  });

  test("a full disk leaves the stored save alone, and saving starts again when there is room", async () => {
    const { context, open, records, saved, close } = await profile(browser, host.origin);
    // As when the browser finds no room: accepted at first, then undone.
    await context.addInitScript(() => {
      const { put } = IDBObjectStore.prototype, { commit } = IDBTransaction.prototype;
      IDBObjectStore.prototype.put = function (...args) {
        const request = put.apply(this, args);
        if (window.noRoom) request.addEventListener("success", () => { try { this.transaction.abort(); } catch { /* Done already. */ } });
        return request;
      };
      IDBTransaction.prototype.commit = function () { if (!window.noRoom) commit.call(this); };
    });
    const page = await open();
    await press(page, "A");
    await saved(1, 0);
    await page.evaluate(() => { window.noRoom = true; });
    await press(page, "A");
    await says(page, "save-note", "Couldn’t save in this browser");
    const asked = async () => {
      await page.setInputFiles("#save-file", makeSave(9, 9));
      await answer(page, true);
      await page.locator("#question-text", { hasText: "couldn’t keep the in-game save" }).waitFor();
    };
    await asked();
    await answer(page, false);
    await says(page, "transfer-note", "Nothing changed");
    assert.deepEqual((await records()).main, [1, 0]);
    // While the question is open again, there is room: for the game's progress,
    // not for the import nobody has agreed to lose anything for.
    await asked();
    await page.evaluate(() => { window.noRoom = false; });
    await saved(2, 0);
    await page.waitForTimeout(1000);
    assert.deepEqual(await records(), { version: 3, main: [2, 0], all: [[2, 0]], copies: [] });
    await answer(page, true);
    await says(page, "transfer-note", "In-game save imported");
    await saved(9, 9);
    assert.deepEqual((await recoverable(page)).sort(), ["2,0", "9,9"]);
    await close();
  });

  test("site data cleared under an open page, and the next autosave works again", async () => {
    const { open, saved, close } = await profile(browser, host.origin);
    const page = await open();
    await press(page, "A");
    await saved(1, 0);
    // Deleting asks every open page to let go of the database first.
    await page.evaluate(() => new Promise((resolve, reject) => {
      const request = indexedDB.deleteDatabase("claude-nes");
      request.onsuccess = resolve;
      request.onerror = request.onblocked = reject;
    }));
    await press(page, "A");
    await saved(2, 0);
    await close();
  });
});

test("at its real pace, autosave has the save within a few seconds", async () => {
  const { context, open, records, close } = await profile(browser, host.origin);
  await context.addInitScript(() => { window.autosaveEvery = 1000; });
  const page = await open();
  await press(page, "A");
  await says(page, "save-note", "In-game save kept");
  assert.deepEqual((await records()).main, [1, 0]);
  await close();
});

test("the pointer leaving the page, or Ctrl held down, saves at once", async () => {
  const { context, open, saved, close } = await profile(browser, host.origin);
  await context.addInitScript(() => { window.autosaveEvery = 1e6; });
  const page = await open();
  await press(page, "A");
  await page.evaluate(() => document.documentElement.dispatchEvent(new MouseEvent("mouseleave")));
  await saved(1, 0);
  await press(page, "A");
  await page.keyboard.down("Control");
  await saved(2, 0);
  await page.keyboard.up("Control");
  await close();
});

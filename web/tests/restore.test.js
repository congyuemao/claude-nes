// Going back to a state from the list of earlier saves: all of it or nothing.
// The page around it is a stand-in, the core one byte of state that is also the
// first of the battery RAM.
import test from "node:test";
import assert from "node:assert/strict";
import { createBrowser } from "./browser.js";
import { createSaves } from "../js/saves.js";

function createDocument() {
  const elements = new Map();
  const create = () => ({
    children: [], dataset: {}, focus() {}, setAttribute() {},
    append(...more) { this.children.push(...more); },
    replaceChildren(...children) { this.children = children; }
  });
  const get = id => {
    if (!elements.has(id)) elements.set(id, create());
    return elements.get(id);
  };
  globalThis.document = { getElementById: get, createElement: create };
  return get;
}

// A game at 6 with the states 1 to 5 in its list, the newest first.
async function start({ battery = true, answer = false } = {}) {
  const get = createDocument(), browser = createBrowser();
  const page = await browser.open(1, battery ? {} : { size: 0 });
  const { wasm } = page.player, asked = [];
  const memory = new Uint8Array(wasm.memory.buffer);
  page.refuse = false;
  Object.assign(wasm, {
    state_save: () => 1, state_ptr: () => 0,
    state_load(ptr) {
      if (page.refuse) return 1;
      memory[0] = memory[ptr];
      return 0;
    },
    last_error_ptr: () => 0, last_error_len: () => 0
  });
  memory[0] = 6;
  if (battery) await page.battery.persist();
  for (let i = 1; i <= 5; i++) browser.plant("states", [1, i, i / 10], { bytes: Uint8Array.of(i), time: i, why: "newer" });
  const saves = createSaves(page.player, page.storage, page.battery, {
    status() {}, stateLoaded() {}, resetGame() {}, hold: action => action(),
    ask: async text => { asked.push(text); await page.asking?.(); return answer; }
  });
  await saves.refresh();
  const rows = () => get("earlier-list").children;
  return {
    browser, page, asked, rows, note: () => get("transfer-note").textContent,
    now: () => memory[0],
    // Every row has a text, Restore and Export.
    restore: async at => { await rows()[at].children[1].onclick(); await browser.settled(); },
    everything: () => structuredClone(["sram", "states"].map(store => browser.data.stores.get(store))),
    states: () => browser.copies(1, "states").map(copy => copy.bytes[0]).sort()
  };
}

test("going back to a state keeps the moment before, and lets go of the oldest", async () => {
  const { browser, asked, rows, note, now, restore, states } = await start();
  assert.equal(rows().length, 5);
  await restore(0);
  assert.equal(now(), 5);
  assert.deepEqual(states(), [2, 3, 4, 5, 6]);
  assert.deepEqual(browser.main(1), [5, 0]);
  assert.deepEqual(browser.copies(1).map(({ bytes, why }) => [bytes, why]), [[[6, 0], "state"]]);
  assert.match(note(), /^State loaded.*Earlier saves/);
  assert.equal(rows().length, 6, "five states and the in-game save");
  assert.deepEqual([asked, browser.uncaught], [[], []]);
});

for (const battery of [true, false]) {
  const kind = battery ? "" : " of a game that does not save by itself";
  test("a state" + kind + " that the core refuses changes nothing", async () => {
    const { browser, page, asked, rows, note, now, restore, everything } = await start({ battery });
    const before = everything();
    page.refuse = true;
    await restore(0);
    assert.match(note(), /^Couldn’t restore/);
    assert.equal(now(), 6);
    assert.deepEqual(everything(), before);
    assert.equal(rows().length, 5);
    assert.deepEqual([asked, browser.uncaught], [[], []]);
  });

  for (const answer of [false, true]) {
    test("without room for a state" + kind + " the player is asked and " + (answer ? "goes on" : "stays"), async () => {
      const { browser, page, asked, rows, note, now, restore, everything } = await start({ battery, answer });
      const before = everything();
      let during;
      page.asking = () => { during = [now(), everything()]; };
      browser.room = 0;
      await restore(0);
      assert.deepEqual(during, [6, before], "nothing is decided while the question is open");
      assert.equal(asked.length, 1);
      assert.match(asked[0], /couldn’t keep this moment/);
      assert.equal(now(), answer ? 5 : 6);
      assert.match(note(), answer ? /^State loaded/ : /Nothing changed/);
      assert.deepEqual(everything(), before);
      assert.equal(rows().length, 5);
      assert.deepEqual(browser.uncaught, []);
      // The list still works, now that there is room.
      browser.room = Infinity;
      await restore(1);
      assert.equal(now(), 4);
      assert.equal(browser.copies(1, "states").length, 5);
    });
  }
}

test("a page that dies in the middle of going back has either all of it or nothing", async () => {
  for (let turns = 0; turns < 60; turns++) {
    const { browser, page, rows, states } = await start();
    rows()[0].children[1].onclick();
    for (let i = 0; i < turns; i++) await new Promise(resolve => setImmediate(resolve));
    await page.close({ survive: "nothing survives", silent: true });
    const done = browser.main(1)[0] === 5;
    assert.deepEqual(states(), done ? [2, 3, 4, 5, 6] : [1, 2, 3, 4, 5], "after " + turns);
    assert.deepEqual(browser.copies(1).map(copy => copy.bytes), done ? [[6, 0]] : []);
  }
});

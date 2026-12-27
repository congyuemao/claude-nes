// Going back to a state from the list of earlier saves: all of it or nothing.
// The page around it is a stand-in, the core one byte of state that is also the
// first of the battery RAM.
import test from "node:test";
import assert from "node:assert/strict";
import { createBrowser } from "./browser.js";
import { createSaves } from "../js/saves.js";
import { turnKey } from "../js/copies.js";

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
async function start({ battery = true, answer = false, twin = 0 } = {}) {
  const get = createDocument(), browser = createBrowser();
  const page = await browser.open(1, battery ? { twin } : { size: 0, twin });
  const { wasm } = page.player, asked = [];
  const memory = new Uint8Array(wasm.memory.buffer);
  page.refuse = false;
  page.stops = 0;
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
    status() {}, stateLoaded() {}, resetGame() {}, stopped() { page.stops++; }, hold: action => action(),
    ask: async text => { asked.push(text); await page.asking?.(); return answer; }
  });
  await saves.refresh();
  const rows = () => get("earlier-list").children;
  return {
    browser, page, asked, rows, saves, get, note: () => get("transfer-note").textContent,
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

test("a game that does not save by itself keeps the moment as well", async () => {
  const { browser, note, now, restore, states } = await start({ battery: false });
  await restore(0);
  assert.equal(now(), 5);
  assert.deepEqual(states(), [2, 3, 4, 5, 6]);
  assert.match(note(), /^State loaded/);
  assert.deepEqual(browser.data.stores.get("sram"), []);
});

test("a state with the same in-game save is no decision about it, even without room for the moment", async () => {
  const { browser, page, asked, restore, now } = await start({ answer: true });
  const turn = () => browser.data.stores.get("sram").find(([key]) => String(key) === String(turnKey(1)))[1];
  await restore(0);
  const before = turn();
  // The list has the in-game save and the moment from just now first, then 5.
  browser.room = 0;
  await restore(2);
  assert.deepEqual([now(), asked.length], [5, 1]);
  browser.room = Infinity;
  page.battery.autosave();
  await page.battery.persist();
  await browser.settled();
  assert.equal(turn(), before);
});

test("a quick state that an older player writes over is kept once", async () => {
  const { browser, page, saves } = await start();
  browser.data.stores.set("states", []);
  const F5 = async value => { page.ram[0] = value; await saves.quickState(true); await browser.settled(); };
  const copies = () => browser.copies(1, "states").map(({ bytes, why }) => [bytes[0], why]);
  await F5(20);
  // Noticed when the player looks at the page again, or opens the game.
  browser.plant("states", 1, Uint8Array.of(9));
  await saves.refresh();
  await saves.refresh();
  assert.deepEqual([browser.main(1, "states"), copies()], [[9], [[20, "old"]]]);
  // Or not before the next F5, which replaces the other one as well.
  await F5(21);
  browser.plant("states", 1, Uint8Array.of(8));
  await F5(22);
  assert.deepEqual(browser.main(1, "states"), [22]);
  assert.deepEqual(copies().sort(), [[20, "old"], [21, "old"], [8, "newer"], [9, "newer"]].sort());
  await saves.refresh();
  assert.equal(copies().length, 4);
  assert.deepEqual(browser.uncaught, []);
});

test("a core that does not take back what it had does not run on in something else", async () => {
  const { browser, page, restore, note } = await start();
  // The state goes in, then there is no room to keep what it replaces, and
  // then the way back is barred.
  const { wasm } = page.player, load = wasm.state_load;
  let loads = 0;
  wasm.state_load = (...args) => {
    if (++loads > 1) return 1;
    browser.failNext = new DOMException("Full", "QuotaExceededError");
    return load(...args);
  };
  await restore(0);
  assert.deepEqual([loads, page.stops], [2, 1]);
  assert.match(note(), /^Couldn’t restore/);
  assert.deepEqual([...page.battery.ram()], [6, 0], "the player's progress, and not the state's");
  await page.battery.persist();
  assert.deepEqual(browser.main(1), [6, 0]);
});

test("F8 finds the state made with another file of the same disk, but its own first", async () => {
  const { browser, saves, get, now } = await start({ twin: 2 });
  await saves.quickState(false);
  assert.match(get("state-note").textContent, /No state saved/);
  browser.plant("states", 2, Uint8Array.of(9));
  await saves.quickState(false);
  assert.equal(now(), 9);
  browser.plant("states", 1, Uint8Array.of(7));
  await saves.quickState(false);
  assert.equal(now(), 7);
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

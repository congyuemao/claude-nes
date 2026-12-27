import test from "node:test";
import assert from "node:assert/strict";
import { createBrowser } from "./browser.js";
import { createStorage, createTransactions } from "../js/storage.js";
import { keepCopies, readCopies, addCopies, copyKey } from "../js/copies.js";

const u8 = (...bytes) => Uint8Array.from(bytes);
const bytesOf = copies => copies.map(copy => copy.bytes);
// Every save a player could still get at: the main one and the copies.
const reachable = (browser, crc = 1) => [browser.main(crc), ...bytesOf(browser.copies(crc))];
function has(browser, bytes, crc = 1) {
  assert.ok(reachable(browser, crc).some(save => save?.join() === bytes.join()),
    `[${bytes}] is not among ${JSON.stringify(reachable(browser, crc))}`);
}

for (const seed of [[1, 2], null]) {
  const first = seed ?? [0, 0];
  test("the second of two pages stands beside the first, " + (seed ? "with an existing save" : "with a first save"), async () => {
    const browser = createBrowser();
    if (seed) browser.oldPageSaves(1, ...seed);
    const a = await browser.open(), b = await browser.open();
    assert.deepEqual([[...a.ram], [...b.ram]], [first, first]);
    assert.equal(await a.press(9, first[1]), true);
    assert.equal(await b.battery.persist(), true, "nothing to save yet");
    assert.equal(await b.press(first[0], 7), false);
    assert.deepEqual(browser.main(1), [9, first[1]]);
    assert.deepEqual([...b.ram], [first[0], 7]);
    assert.deepEqual(bytesOf(browser.copies(1)), [[first[0], 7]]);
    assert.match(b.note(), /Another page saved this game/);
    assert.deepEqual([a.conflicts, b.conflicts], [[], [true]]);
    // It goes on being saved, in the same place, and the player is told once.
    assert.equal(await b.press(first[0], 8), false);
    assert.equal(await b.press(first[0], 9), false);
    assert.equal(await b.battery.persist(), false);
    assert.deepEqual(bytesOf(browser.copies(1)), [[first[0], 9]]);
    assert.deepEqual(b.conflicts, [true]);
    // The first page doesn't notice any of this.
    assert.equal(await a.press(10, 10), true);
    assert.deepEqual(browser.main(1), [10, 10]);
  });
}

test("closing the page beside loses nothing, whatever survives of its last write", async () => {
  for (const survive of ["committed survive", "nothing survives"]) {
    const browser = createBrowser(), a = await browser.open(), b = await browser.open();
    await a.press(9, 0);
    await b.press(0, 7);
    b.set(0, 8);
    await b.close({ survive });
    const c = await browser.open();
    assert.deepEqual([...c.ram], [9, 0]);
    assert.deepEqual(bytesOf(browser.copies(1)), [[0, 8]], survive);
    assert.equal(browser.copies(1)[0].open, undefined, "a copy like any other now");
  }
});

test("an unresolved conflict asks before another game is opened and keeps this one's progress", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(9, 0);
  await b.press(0, 7);
  assert.equal(await b.battery.canSwitch(), false);
  assert.match(b.asked[0], /stays under “Earlier saves”/);
  b.answer = true;
  assert.equal(await b.battery.canSwitch(), true);
  await browser.settled();
  assert.deepEqual(browser.main(1), [9, 0]);
  assert.deepEqual(browser.copies(1).map(({ bytes, open }) => [bytes, open]), [[[0, 7], false]]);
});

test("going on with this page's save keeps the other page's latest", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(9, 0);
  await b.press(0, 7);
  await a.press(10, 0); // Arrives while the player of B is thinking.
  assert.deepEqual(await b.battery.swap(() => {}, () => {}, "choice"), { saved: true, kept: 1 });
  assert.deepEqual(browser.main(1), [0, 7]);
  assert.deepEqual(bytesOf(browser.copies(1)), [[10, 0]]);
  assert.deepEqual(b.conflicts, [true, false]);
  assert.equal(b.changes, 2, "the list was drawn again for the conflict and for the choice");
  assert.equal(await b.press(0, 8), true);
  assert.deepEqual(browser.main(1), [0, 8]);
  // Now A is the page that finds an unknown save.
  assert.equal(await a.press(11, 0), false);
  assert.deepEqual(a.conflicts, [true]);
  assert.deepEqual(browser.main(1), [0, 8]);
  has(browser, [11, 0]);
});

test("going on with the other page's save keeps this page's", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(9, 0);
  await b.press(0, 7);
  await a.press(10, 0);
  b.set(0, 8); // Not written yet.
  assert.equal(await b.battery.takeOther(), true);
  assert.deepEqual([...b.ram], [10, 0]);
  assert.deepEqual(browser.main(1), [10, 0]);
  assert.deepEqual(bytesOf(browser.copies(1)), [[0, 8]]);
  assert.deepEqual(b.conflicts, [true, false]);
  assert.equal(await b.battery.persist(), true);
  assert.equal(await b.press(11, 0), true, "the page knows the save it took over");
});

test("another page's save that the game refuses is not written over later", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(9, 0);
  await b.press(0, 7);
  b.player.wasm.sram_load = () => 1;
  assert.equal(await b.battery.takeOther(), false);
  assert.match(b.note(), /doesn’t fit/);
  assert.equal(await b.press(0, 8), false);
  assert.deepEqual(browser.main(1), [9, 0]);
  has(browser, [0, 7]);
  has(browser, [0, 8]);
});

test("another page's save that is too long for this one is not taken", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(9, 0);
  await b.press(0, 7);
  browser.oldPageSaves(1, 9, 9, 9);
  assert.equal(await b.battery.takeOther(), false);
  assert.deepEqual([browser.main(1), [...b.ram]], [[9, 9, 9], [0, 7]]);
  assert.equal(await b.press(0, 8), false);
  assert.deepEqual([browser.main(1), browser.uncaught], [[9, 9, 9], []]);
});

test("a choice that can't be stored changes nothing", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(9, 0);
  await b.press(0, 7);
  browser.failNext = new DOMException("Full", "QuotaExceededError");
  assert.equal(await b.battery.takeOther(), false);
  assert.deepEqual([...b.ram], [0, 7]);
  browser.failNext = new DOMException("Full", "QuotaExceededError");
  assert.equal((await b.battery.swap(() => {}, () => {}, "choice")).saved, false);
  assert.deepEqual(browser.main(1), [9, 0]);
  has(browser, [0, 7]);
  assert.deepEqual(b.conflicts, [true], "the choice is still open");
  assert.equal(await b.battery.persist(), false);
});

test("nobody says that both saves are kept before they are", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(9, 0);
  browser.failNext = new DOMException("Full", "QuotaExceededError");
  assert.equal(await b.press(0, 7), false);
  assert.match(b.note(), /couldn’t keep this page’s progress/);
  assert.deepEqual(b.conflicts, []);
  assert.equal(await b.battery.canSwitch(), false);
  assert.deepEqual(b.conflicts, [true], "the next try worked");
  browser.failNext = new DOMException("Full", "QuotaExceededError");
  await b.press(0, 8);
  assert.match(b.note(), /couldn’t keep this page’s progress/);
  await b.battery.persist();
  has(browser, [0, 8]);
  assert.deepEqual(b.conflicts, [true]);
});

test("the same progress in two pages is no conflict", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(5, 5);
  assert.equal(await b.press(5, 5), true);
  assert.equal(await b.press(5, 6), true);
  assert.deepEqual(browser.copies(1), []);
  assert.deepEqual(b.conflicts, []);
});

test("a page that saves again and again follows its own writes", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 2);
  const a = await browser.open();
  a.set(9, 2);
  const first = a.battery.persist();
  a.set(9, 4);
  const second = a.battery.persist();
  a.set(1, 2); // Back to what the record held at first.
  const third = a.battery.persist();
  assert.equal(a.battery.persist() instanceof Promise, true);
  assert.deepEqual(await Promise.all([first, second, third]), [true, true, true]);
  assert.deepEqual(browser.main(1), [1, 2]);
  assert.deepEqual(a.conflicts, []);
  assert.deepEqual(browser.copies(1), []);
});

test("a failed write breaks neither the ones after it nor the next try", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 2);
  const a = await browser.open();
  browser.failNext = new DOMException("Disk", "UnknownError");
  a.set(3, 0);
  const first = a.battery.persist();
  a.set(4, 0);
  const second = a.battery.persist();
  assert.deepEqual(await Promise.all([first, second]), [false, true]);
  assert.deepEqual(browser.main(1), [4, 0]);
  browser.failNext = new DOMException("Disk", "UnknownError");
  assert.equal(await a.press(5, 0), false);
  assert.match(a.note(), /Couldn’t save/);
  assert.deepEqual(browser.main(1), [4, 0]);
  assert.equal(await a.battery.persist(), true);
  assert.deepEqual(browser.main(1), [5, 0]);
});

test("nothing counts as saved before the transaction is complete", async () => {
  const browser = createBrowser(), a = await browser.open();
  let open;
  browser.gate = new Promise(resolve => { open = resolve; });
  let done = false;
  const saving = a.press(3, 3).then(saved => { done = saved; });
  await browser.settled();
  assert.equal(done, false);
  assert.equal(a.note(), "");
  browser.gate = null;
  open();
  await saving;
  assert.equal(done, true);
  assert.match(a.note(), /kept in this browser/);
});

test("a finished save is written within two seconds, a restless one every four", async () => {
  const browser = createBrowser(), a = await browser.open(), saves = [];
  const second = async () => {
    a.battery.autosave();
    await browser.settled();
    saves.push(browser.main(1)?.[0] ?? 0);
  };
  await second();
  a.set(5, 0);
  await second();
  await second();
  await second();
  assert.deepEqual(saves, [0, 0, 5, 5]);
  saves.length = 0;
  for (let i = 10; i < 19; i++) { a.set(i, 0); await second(); }
  assert.deepEqual(saves, [5, 5, 5, 13, 13, 13, 13, 17, 17]);
  await second();
  assert.equal(saves.at(-1), 18);
});

test("without changes nothing is written", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1); // A short one from an old player; the RAM is longer.
  const a = await browser.open(), { commits } = browser;
  assert.deepEqual([...a.ram], [1, 0]);
  await a.battery.persist();
  for (let i = 0; i < 9; i++) a.battery.autosave();
  a.battery.leave();
  a.battery.leave(true);
  await browser.settled();
  assert.equal(browser.commits, commits);
  assert.deepEqual(browser.main(1), [1]);
  assert.deepEqual(browser.words, {});
  assert.equal(await a.press(1, 3), true);
  assert.deepEqual(browser.main(1), [1, 3]);
});

test("an import keeps the stored save, or the progress that comes after it", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 1);
  assert.deepEqual(await a.swap([50, 0], "import"), { saved: true, kept: 1 });
  assert.deepEqual([browser.main(1), browser.copies(1).map(({ bytes, why }) => [bytes, why])], [[50, 0], [[[1, 1], "import"]]]);
  a.set(51, 0); // Not stored when the next import comes.
  await a.swap([60, 0], "import");
  assert.deepEqual(browser.main(1), [60, 0]);
  has(browser, [51, 0]);
  has(browser, [1, 1]);
  assert.equal(browser.copies(1).length, 2);
});

test("an import keeps progress whose autosave failed", async () => {
  const browser = createBrowser(), a = await browser.open();
  browser.failNext = new DOMException("Disk", "UnknownError");
  assert.equal(await a.press(5, 0), false);
  await a.swap([60, 0], "import");
  assert.deepEqual(browser.main(1), [60, 0]);
  has(browser, [5, 0]);
  const { commits } = browser;
  assert.equal(await a.battery.persist(), true);
  assert.equal(browser.commits, commits, "all is stored");
});

test("an import keeps a version that another page stored after the question", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(1, 1);
  b.set(0, 5);
  // B's player has said yes, and in this moment A saves again.
  await a.press(2, 2);
  await b.swap([70, 0], "import");
  assert.deepEqual(browser.main(1), [70, 0]);
  has(browser, [2, 2]);
  has(browser, [0, 5]);
  assert.deepEqual(b.conflicts, []);
});

test("a first import into a game that never saved keeps no empty save", async () => {
  const browser = createBrowser(), a = await browser.open(1, { blank: 255 });
  assert.deepEqual(await a.swap([50, 0], "import"), { saved: true, kept: 0 });
  assert.deepEqual(browser.copies(1), []);
});

test("without room for the copy the original stays", async () => {
  const browser = createBrowser(), a = await browser.open(1, { size: 100 });
  await a.press(1, 1);
  browser.room = browser.data.size();
  const { saved } = await a.swap([50, 0], "import");
  assert.equal(saved, false);
  assert.deepEqual(browser.main(1).slice(0, 2), [1, 1]);
  assert.deepEqual(browser.copies(1), []);
  assert.deepEqual([...a.ram].slice(0, 2), [1, 1], "nor does the game have the import");
  // The player takes it anyway: from now on it is tried with every autosave.
  a.set(50, 0);
  assert.equal(await a.battery.persist("import"), false);
  assert.equal(await a.battery.persist(), false);
  assert.deepEqual(browser.main(1).slice(0, 2), [1, 1]);
  browser.room = Infinity;
  assert.equal(await a.battery.persist(), true);
  assert.deepEqual(browser.main(1).slice(0, 2), [50, 0]);
  assert.deepEqual(bytesOf(browser.copies(1)).map(bytes => bytes[0]), [1]);
});

test("progress beside another page's save is kept even when an import that found no room is taken", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(9, 0);
  await b.press(0, 7);
  browser.failNext = new DOMException("Full", "QuotaExceededError");
  assert.equal((await b.swap([50, 0], "import")).saved, false);
  b.set(50, 0);
  assert.equal(await b.battery.persist("import"), true);
  assert.deepEqual(browser.main(1), [50, 0]);
  has(browser, [9, 0]);
  has(browser, [0, 7]);
});

for (const why of ["import", "state"]) {
  test("giving up progress for a " + why + " does not give up the save that a released player has just written over", async () => {
    const browser = createBrowser(), a = await browser.open();
    await a.press(2, 2);
    a.set(2, 4);
    browser.failNext = new DOMException("Full", "QuotaExceededError");
    assert.equal((await a.swap([5, 5], why)).saved, false);
    // While the player is asked whether to lose [2, 4]:
    browser.oldPageSaves(1, 6, 6);
    a.set(5, 5);
    await a.battery.persist(why);
    await a.close();
    await browser.open();
    has(browser, [2, 2]);
    has(browser, [6, 6]);
    has(browser, [5, 5]);
  });

  test("closing with a " + why + " that was taken but not stored keeps what was stored beside", async () => {
    const browser = createBrowser(), a = await browser.open(), b = await browser.open();
    await a.press(9, 0);
    await b.press(0, 7);
    browser.failNext = new DOMException("Full", "QuotaExceededError");
    await b.swap([50, 0], why);
    b.set(50, 0);
    browser.failNext = new DOMException("Full", "QuotaExceededError");
    assert.equal(await b.battery.persist(why), false);
    await b.close();
    const next = await browser.open();
    assert.deepEqual([...next.ram], [9, 0]);
    has(browser, [0, 7]);
    has(browser, [50, 0]);
    // The same when the page lives on: hidden, and then there is room.
    const c = await browser.open();
    await a.press(9, 1);
    await c.press(0, 8);
    browser.failNext = new DOMException("Full", "QuotaExceededError");
    await c.swap([60, 0], why);
    c.set(60, 0);
    browser.failNext = new DOMException("Full", "QuotaExceededError");
    await c.battery.persist(why);
    c.battery.leave();
    await browser.settled();
    for (const save of [[9, 1], [0, 8], [60, 0]]) has(browser, save);
    assert.deepEqual([browser.copies(1).filter(copy => copy.bases), { ...browser.words }], [[], {}]);
  });
}

test("a state loaded beside another page's save does not pass for progress on this page's older one", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(2, 2);
  a.set(3, 3);
  browser.failNext = new DOMException("Full", "QuotaExceededError");
  await a.swap([1, 1], "state");
  a.set(1, 1); // [3, 3] is given up, [2, 2] is not.
  browser.oldPageSaves(1, 4, 4);
  assert.equal(await a.battery.persist("state"), false);
  await a.battery.takeOther();
  assert.deepEqual(browser.main(1), [4, 4]);
  has(browser, [2, 2]);
  has(browser, [1, 1]);
});

test("an import that could not be stored doesn't push out the save when the page closes", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 1);
  browser.failNext = new DOMException("Full", "QuotaExceededError");
  await a.swap([50, 0], "import");
  a.set(50, 0);
  browser.failNext = new DOMException("Full", "QuotaExceededError");
  await a.battery.persist("import");
  await a.close({ survive: "nothing survives" });
  await browser.open();
  assert.deepEqual(browser.main(1), [1, 1]);
  has(browser, [50, 0]);
});

test("while the player is asked about an import that found no room, autosave keeps to the game's progress", async () => {
  for (const leaving of [false, true]) {
    const browser = createBrowser(), a = await browser.open();
    await a.press(1, 1);
    a.set(2, 2);
    browser.failNext = new DOMException("Full", "QuotaExceededError");
    assert.equal((await a.swap([50, 0], "import")).saved, false);
    // The question is open now, and there is room again.
    for (let i = 0; i < 3; i++) a.battery.autosave();
    if (leaving) a.battery.leave(true);
    await browser.settled();
    assert.deepEqual(browser.main(1), [2, 2]);
    assert.ok(!reachable(browser).some(save => save[0] === 50));
    // "Lose it": there is no need to any more.
    a.set(50, 0);
    assert.equal(await a.battery.persist("import"), true);
    assert.deepEqual(browser.main(1), [50, 0]);
    has(browser, [2, 2]);
  }
});

for (const survive of ["committed survive", "nothing survives"]) {
  test("closing in the middle of an import keeps the last moments before it, " + survive, async () => {
    for (const progress of [[1, 1], [2, 2]]) {
      const browser = createBrowser(), a = await browser.open();
      await a.press(1, 1);
      a.set(...progress);
      a.swap([50, 0], "import");
      await a.close({ survive });
      const next = await browser.open();
      assert.deepEqual([...next.ram], progress, "the import never came about");
      assert.deepEqual([browser.main(1), browser.copies(1), { ...browser.words }], [progress, [], {}]);
    }
  });

  test("closing just after an import has what it replaced once, " + survive, async () => {
    const browser = createBrowser(), a = await browser.open();
    await a.press(1, 1);
    a.set(2, 2);
    const { commits } = browser;
    a.swap([50, 0], "import");
    a.battery.leave(true);
    while (browser.commits === commits) await new Promise(resolve => setImmediate(resolve));
    await a.close({ survive, silent: true });
    const next = await browser.open();
    assert.deepEqual([...next.ram], [50, 0]);
    assert.deepEqual(bytesOf(browser.copies(1)), [[2, 2]]);
    assert.deepEqual([next.note(), { ...browser.words }], ["", {}]);
  });
}

test("a page that is hidden in the middle of an import clears away what it left", async () => {
  for (const fails of [false, true]) {
    const browser = createBrowser(), a = await browser.open();
    await a.press(1, 1);
    a.set(2, 2);
    if (fails) browser.failNext = new DOMException("Full", "QuotaExceededError");
    const importing = a.swap([50, 0], "import");
    a.battery.leave();
    assert.equal((await importing).saved, !fails);
    await browser.settled();
    assert.deepEqual(browser.main(1), fails ? [2, 2] : [50, 0]);
    assert.deepEqual(bytesOf(browser.copies(1)), fails ? [] : [[2, 2]]);
    assert.deepEqual({ ...browser.words }, {});
  }
});

test("nothing is saved while a replacement is under way", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 1);
  let open;
  browser.gate = new Promise(resolve => { open = resolve; });
  const importing = a.swap([50, 0], "import");
  const saving = a.battery.persist();
  for (let i = 0; i < 3; i++) a.battery.autosave();
  a.battery.check();
  await browser.settled();
  assert.equal(browser.data.queue.length, 1, "only the replacement");
  browser.failNext = new DOMException("Full", "QuotaExceededError");
  browser.gate = null;
  open();
  assert.deepEqual([(await importing).saved, await saving], [false, false]);
  await browser.settled();
  assert.deepEqual([browser.main(1), browser.copies(1)], [[1, 1], []]);
});

test("a core that crashes on a state does not leave the state's older save behind", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(5, 5);
  a.set(5, 6);
  await assert.rejects(a.battery.swap(() => { a.set(2, 2); throw Error("unreachable"); }, () => {}, "state"), /unreachable/);
  assert.deepEqual([...a.battery.ram()], [5, 6], "also for the export");
  assert.equal(await a.battery.persist(), true);
  assert.deepEqual([browser.main(1), browser.copies(1)], [[5, 6], []]);
  await a.close();
  await browser.open();
  assert.deepEqual(browser.main(1), [5, 6]);
  // One that is merely refused changes nothing, and the game goes on.
  const b = await browser.open();
  await assert.rejects(b.battery.swap(() => { throw Error("different ROM"); }, () => {}, "state"), /different/);
  assert.equal(await b.press(5, 7), true);
  assert.deepEqual(browser.main(1), [5, 7]);
});

test("a loaded state with an older save keeps the newer one", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(5, 5);
  assert.deepEqual(await a.swap([2, 2], "state"), { saved: true, kept: 1 });
  assert.deepEqual(browser.main(1), [2, 2]);
  assert.deepEqual(browser.copies(1).map(({ bytes, why }) => [bytes, why]), [[[5, 5], "state"]]);
  const { commits } = browser;
  await a.swap([2, 2], "state");
  assert.equal(browser.commits, commits, "the same save needs no write");
});

test("loading a state is no decision about another page's save", async () => {
  for (const noticed of [true, false]) {
    const browser = createBrowser(), a = await browser.open(), b = await browser.open();
    await a.press(9, 0);
    if (noticed) await b.press(0, 7);
    else b.set(0, 7);
    await b.swap([0, 3], "state");
    assert.deepEqual(browser.main(1), [9, 0]);
    has(browser, [0, 7]);
    has(browser, [0, 3]);
    assert.deepEqual(b.conflicts, [true]);
    assert.equal(await b.press(0, 4), false);
    assert.deepEqual(browser.main(1), [9, 0]);
    has(browser, [0, 7]);
    has(browser, [0, 4]);
  }
});

test("copies are the newest ten different ones, and only they are cleared away", async () => {
  const browser = createBrowser(), a = await browser.open(), other = await browser.open(2);
  const beside = await browser.open(), idle = await browser.open(2);
  await other.press(199, 0);
  await other.swap([200, 0], "import");
  await idle.press(0, 201); // An open conflict in another game…
  await a.press(1, 0);
  await beside.press(0, 77); // … and one in this game.
  for (let i = 2; i <= 30; i++) await a.swap([i, 0], "import");
  assert.deepEqual(browser.main(1), [30, 0]);
  const settled = browser.copies(1).filter(copy => !copy.open).sort((x, y) => y.time - x.time);
  assert.deepEqual(settled.map(copy => copy.bytes[0]), [29, 28, 27, 26, 25, 24, 23, 22, 21, 20]);
  assert.deepEqual(browser.copies(1).filter(copy => copy.open).map(copy => copy.bytes), [[0, 77]]);
  assert.deepEqual([browser.main(2), browser.copies(2).length], [[200, 0], 2]);
  has(browser, [199, 0], 2);
  has(browser, [0, 201], 2);
  // Back and forth between two saves takes no more than two places.
  for (let i = 0; i < 6; i++) await a.swap([i % 2 ? 30 : 20, 0], "restore");
  const left = bytesOf(browser.copies(1).filter(copy => !copy.open)).map(bytes => bytes[0]).sort((x, y) => x - y);
  assert.deepEqual(left, [20, 22, 23, 24, 25, 26, 27, 28, 29, 30]);
});

test("many imports don't clear away what a closed page left", async () => {
  const browser = createBrowser();
  browser.noLocalStorage = true;
  const a = await browser.open(), b = await browser.open();
  b.set(0, 77);
  await b.close();
  await a.press(1, 0);
  for (let i = 2; i <= 15; i++) await a.swap([i, 0], "import");
  has(browser, [0, 77]);
  await browser.open();
  has(browser, [0, 77]);
});

test("the claim of a page that crashed runs out after a month", async t => {
  t.mock.timers.enable({ apis: ["Date"], now: 1e12 });
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(1, 0);
  await b.press(0, 77);
  await b.close({ silent: true });
  const imports = async from => { for (let i = from; i < from + 12; i++) await a.swap([i, 0], "import"); };
  t.mock.timers.setTime(1e12 + 29 * 864e5);
  await imports(20);
  has(browser, [0, 77]);
  t.mock.timers.setTime(1e12 + 31 * 864e5);
  await imports(40);
  assert.ok(!reachable(browser).some(save => save[1] === 77));
  assert.equal(browser.copies(1).length, 10);
});

test("the copy that is brought back is not the one to go", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 0);
  for (let i = 2; i <= 11; i++) await a.swap([i, 0], "import");
  assert.equal(browser.copies(1).length, 10);
  await a.swap([1, 0], "restore"); // The oldest of all.
  assert.equal(browser.copies(1).length, 10);
  await a.press(1, 1);
  has(browser, [1, 0]);
});

test("copies from loading states leave room for the others", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 0);
  for (let i = 2; i <= 4; i++) await a.swap([i, 0], "import");
  for (let i = 100; i < 120; i++) {
    await a.press(i, 0);
    await a.swap([4, 0], "state");
  }
  const left = why => browser.copies(1).filter(copy => copy.why === why).map(copy => copy.bytes[0]).sort((x, y) => x - y);
  assert.deepEqual([left("import"), left("state")], [[1, 2, 3], [115, 116, 117, 118, 119]]);
});

test("a copy that another open page still changes does not stand in for a kept one", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(9, 9);
  await b.press(0, 7); // B's own record now holds [0, 7] …
  await a.swap([0, 7], "import");
  await a.swap([60, 0], "import"); // … and so did the main one, until here.
  await b.press(0, 8);
  has(browser, [0, 7]);
});

test("a clock put back does not push out the newest copy", async t => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 0);
  for (let i = 2; i <= 12; i++) await a.swap([i, 0], "import");
  t.mock.timers.enable({ apis: ["Date"], now: 1000 });
  await a.swap([13, 0], "import");
  await a.swap([14, 0], "import");
  has(browser, [12, 0]);
  has(browser, [13, 0]);
});

test("a released player that writes over a newer save doesn't destroy it", async () => {
  // While the page is open.
  let browser = createBrowser(), a = await browser.open();
  await a.press(9, 9);
  browser.oldPageSaves(1, 1, 7);
  assert.equal(await a.press(9, 10), false);
  assert.deepEqual(browser.main(1), [1, 7]);
  has(browser, [9, 10]);
  // After it was closed: the next start finds out.
  browser = createBrowser();
  a = await browser.open();
  await a.press(9, 9);
  await a.close();
  browser.oldPageSaves(1, 1, 7);
  const b = await browser.open();
  assert.deepEqual([...b.ram], [1, 7]);
  assert.deepEqual(browser.copies(1).map(({ bytes, why }) => [bytes, why]), [[[9, 9], "old"]]);
  assert.match(b.note(), /Earlier saves/);
  // Once is enough.
  await b.close();
  const c = await browser.open();
  assert.equal(browser.copies(1).length, 1);
  assert.equal(c.note(), "");
});

test("a start without room still remembers what a released player has overwritten", async () => {
  for (const act of [page => page.press(1, 8), page => page.swap([50, 0], "import")]) {
    const browser = createBrowser(), a = await browser.open();
    await a.press(9, 9);
    await a.close();
    browser.oldPageSaves(1, 1, 7);
    browser.room = 0;
    const b = await browser.open();
    browser.room = Infinity;
    await act(b);
    has(browser, [9, 9]);
    if (browser.main(1)[0] === 50) has(browser, [1, 7]);
  }
});

test("a save that was only looked at is remembered as well", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 9, 9);
  const a = await browser.open();
  await a.close();
  browser.oldPageSaves(1, 1, 7);
  await browser.open();
  has(browser, [9, 9]);
});

test("a third page's save under a released player's is kept by any choice", async () => {
  for (const choose of [page => page.battery.takeOther(), page => page.battery.swap(() => {}, () => {}, "choice")]) {
    const browser = createBrowser(), a = await browser.open(), b = await browser.open();
    await a.press(9, 9);
    browser.oldPageSaves(1, 1, 7);
    await b.press(0, 5);
    await choose(b);
    for (const save of [[9, 9], [1, 7], [0, 5]]) has(browser, save);
  }
});

// Pages C and P have the save [1, 1]. P goes on to [2, 2] and is closed so soon
// that its last word is still waiting. With `autosaved`, that is just when an
// autosave has made [2, 2] the main save: the word can follow either.
async function leftBehind(browser, { autosaved = false, survive }) {
  browser.oldPageSaves(1, 1, 1);
  const c = await browser.open(), p = await browser.open();
  p.set(2, 2);
  if (autosaved) {
    const { commits } = browser;
    p.battery.persist();
    p.battery.leave(true);
    while (browser.commits === commits) await new Promise(resolve => setImmediate(resolve));
  }
  await p.close({ survive, silent: autosaved });
  // Whatever the player decides comes later, not in the same millisecond.
  while (Date.now() <= p.player.game.time) await new Promise(resolve => setImmediate(resolve));
  return c;
}

for (const survive of ["committed survive", "nothing survives"]) {
  test("what a closed page left does not overturn the player's choice of a save, " + survive, async () => {
    const browser = createBrowser(), c = await leftBehind(browser, { autosaved: true, survive });
    await c.battery.check();
    assert.deepEqual(c.conflicts, [true]);
    assert.equal((await c.battery.swap(() => {}, () => {}, "choice")).saved, true);
    assert.deepEqual(browser.main(1), [1, 1], "bytes that the closed page once knew");
    await c.close();
    const next = await browser.open();
    assert.deepEqual([...next.ram], [1, 1]);
    assert.deepEqual(browser.main(1), [1, 1]);
    assert.deepEqual(browser.copies(1).map(({ bytes, why }) => [bytes, why]), [[[2, 2], "choice"]]);
    assert.equal(next.note(), "", "it is in the list since the choice");
  });

  for (const why of ["state", "restore"]) {
    test(`nor a return to an older save (${why}), ${survive}`, async () => {
      const browser = createBrowser(), c = await leftBehind(browser, { survive });
      await c.press(3, 3);
      await c.swap([1, 1], why);
      assert.deepEqual(browser.main(1), [1, 1]);
      await c.close();
      const next = await browser.open();
      assert.deepEqual([...next.ram], [1, 1]);
      for (const save of [[2, 2], [3, 3]]) has(browser, save);
    });
  }

  test("nor what a page leaves only after the choice, " + survive, async () => {
    const browser = createBrowser();
    browser.oldPageSaves(1, 1, 1);
    const c = await browser.open(), p = await browser.open();
    await c.press(3, 3);
    await c.swap([1, 1], "restore");
    p.set(2, 2);
    await p.close({ survive });
    const next = await browser.open();
    assert.deepEqual([...next.ram], [1, 1]);
    has(browser, [2, 2]);
  });
}

test("a page with older progress asks after a choice in another one, a page without goes along", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 1);
  const c = await browser.open(), p = await browser.open(), quiet = await browser.open();
  await c.press(3, 3);
  await c.swap([1, 1], "restore");
  assert.equal(await p.press(2, 2), false);
  assert.deepEqual(p.conflicts, [true]);
  assert.deepEqual(browser.main(1), [1, 1]);
  const state = await browser.open();
  await c.swap([3, 3], "restore");
  await c.swap([1, 1], "restore");
  await quiet.battery.check();
  assert.deepEqual(quiet.conflicts, []);
  assert.equal(await quiet.press(1, 2), true);
  assert.deepEqual(browser.main(1), [1, 2]);
  await c.swap([1, 1], "import");
  // Not even looked, and F8 pressed: still nothing to ask.
  await state.swap([0, 5], "state");
  assert.deepEqual([state.conflicts, browser.main(1)], [[], [0, 5]]);
});

test("nor does a page that loaded a short save from an old player, when that is chosen again", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1);
  const quiet = await browser.open(), c = await browser.open();
  await c.press(5, 5);
  browser.oldPageSaves(1, 1);
  assert.equal(await c.press(5, 6), false);
  assert.equal(await c.battery.takeOther(), true);
  await quiet.battery.check();
  assert.deepEqual([quiet.conflicts, browser.main(1)], [[], [1]]);
  assert.equal(await quiet.press(1, 2), true);
});

test("a page that stood beside another's save is not made the main one by being closed", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 1);
  const a = await browser.open(), b = await browser.open();
  await a.press(9, 9);
  await b.press(2, 2);
  await a.press(1, 1); // The game itself saves the same as at first.
  b.set(2, 3);
  await b.close({ survive: "nothing survives" });
  const next = await browser.open();
  assert.deepEqual([...next.ram], [1, 1]);
  has(browser, [2, 3]);
});

test("progress taken over without room does not hide a choice made since", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 2);
  const a = await browser.open(), c = await browser.open();
  a.set(3, 3);
  await a.close({ survive: "nothing survives" });
  browser.room = 0;
  const b = await browser.open();
  assert.deepEqual([...b.ram], [3, 3]);
  browser.room = Infinity;
  await c.press(4, 4);
  await c.swap([1, 2], "restore");
  await b.swap([50, 0], "import");
  for (const save of [[1, 2], [3, 3], [4, 4]]) has(browser, save);
});

test("a page that saves while it looks does not go along with the choice unasked", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 1);
  const c = await browser.open(), p = await browser.open();
  await c.press(3, 3);
  await c.swap([1, 1], "restore");
  const looking = p.battery.check();
  p.set(2, 2);
  await looking;
  assert.equal(await p.battery.persist(), false);
  assert.deepEqual([p.conflicts, browser.main(1)], [[true], [1, 1]]);
});

test("of two last words in the same moment the later one counts, wherever it is", async t => {
  t.mock.timers.enable({ apis: ["Date"], now: 1e12 });
  for (const later of ["localStorage", "the database"]) {
    const browser = createBrowser(), a = await browser.open();
    a.set(3, 3);
    a.battery.leave();
    browser.noLocalStorage = later === "the database";
    a.set(3, 4);
    await a.close({ survive: later === "localStorage" ? "nothing survives" : "committed survive" });
    const next = await browser.open();
    assert.deepEqual([...next.ram], [3, 4], later);
    assert.deepEqual(browser.copies(1), []);
  }
});

test("a page goes on saving after its site data was cleared", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 1);
  await a.swap([5, 5], "import");
  for (const rows of browser.data.stores.values()) rows.length = 0;
  a.set(6, 6);
  const saving = a.battery.persist();
  a.set(7, 7);
  assert.deepEqual([await saving, await a.battery.persist()], [true, true]);
  assert.deepEqual([browser.main(1), a.conflicts], [[7, 7], []]);
});

test("an import keeps this page's save under the one a released player has just written", async () => {
  for (const why of ["import", "restore"]) {
    const browser = createBrowser(), a = await browser.open();
    await a.press(9, 9);
    browser.oldPageSaves(1, 1, 7);
    await a.swap([50, 0], why); // Before the page has looked again.
    assert.deepEqual(browser.main(1), [50, 0]);
    has(browser, [9, 9]);
    has(browser, [1, 7]);
  }
});

for (const [how, survive, noLocalStorage] of [
  ["in the database", "committed survive", true],
  ["in localStorage", "nothing survives", false],
  ["in both", "committed survive", false]
]) {
  test("the last moments before closing are there at the next start, left " + how, async () => {
    const browser = createBrowser();
    browser.noLocalStorage = noLocalStorage;
    browser.oldPageSaves(1, 1, 2);
    const a = await browser.open();
    a.set(3, 3);
    await a.close({ survive });
    assert.deepEqual(browser.main(1), [1, 2], "no second turn for the page");
    const b = await browser.open();
    assert.deepEqual([...b.ram], [3, 3]);
    assert.deepEqual(browser.main(1), [3, 3]);
    assert.deepEqual([browser.copies(1), { ...browser.words }], [[], {}], "nothing left over");
    assert.equal(b.note(), "");
  });

  test("closing right after an autosave began keeps what came after it, left " + how, async () => {
    const browser = createBrowser();
    browser.noLocalStorage = noLocalStorage;
    const a = await browser.open();
    a.set(3, 3);
    a.battery.persist();
    a.set(3, 4);
    await a.close({ survive });
    const b = await browser.open();
    assert.deepEqual([...b.ram], [3, 4]);
    assert.deepEqual([browser.copies(1), { ...browser.words }], [[], {}]);
  });

  test("what was left " + how + " never replaces a save made since", async () => {
    const browser = createBrowser();
    browser.noLocalStorage = noLocalStorage;
    browser.oldPageSaves(1, 1, 2);
    const a = await browser.open(), b = await browser.open();
    a.set(3, 3);
    await a.close({ survive });
    await b.press(1, 5);
    const c = await browser.open();
    assert.deepEqual([...c.ram], [1, 5]);
    assert.deepEqual(bytesOf(browser.copies(1)), [[3, 3]]);
    assert.match(c.note(), /Earlier saves/);
    assert.deepEqual({ ...browser.words }, {});
  });
}

test("an autosave that has looked needs nothing more from its page", async () => {
  const browser = createBrowser(), a = await browser.open();
  a.set(3, 3);
  a.battery.persist();
  while (!browser.data.queue[0]?.committing) await new Promise(resolve => setImmediate(resolve));
  await a.close({ silent: true });
  assert.deepEqual(browser.main(1), [3, 3]);
});

test("what is left in localStorage goes with the next save, also if the database had no room for it", async () => {
  const browser = createBrowser(), a = await browser.open();
  a.set(3, 3);
  browser.failNext = new DOMException("Full", "QuotaExceededError");
  a.battery.leave();
  await browser.settled();
  assert.deepEqual(browser.main(1), [3, 3]);
  assert.deepEqual([browser.copies(1), { ...browser.words }], [[], {}]);
});

test("what is left for one game is not taken for another's", async () => {
  const browser = createBrowser();
  for (const crc of [1, 12]) {
    const page = await browser.open(crc);
    page.set(crc, crc);
    await page.close({ survive: "nothing survives" });
  }
  assert.equal(Object.keys(browser.words).length, 2);
  assert.deepEqual([...(await browser.open(1)).ram], [1, 1]);
  assert.deepEqual([browser.copies(1), Object.keys(browser.words).length], [[], 1]);
  assert.deepEqual([...(await browser.open(12)).ram], [12, 12]);
  assert.deepEqual({ ...browser.words }, {});
});

// A phone hides the page, shows it again, hides it again and then kills it.
// Whatever has been stored by then, the last word is the one that counts.
for (const times of [2, 3]) for (let commits = 0; commits < 6; commits++) {
  test(`a page killed after leaving ${times} times has its last progress, ${commits} transactions later`, async () => {
    const browser = createBrowser(), a = await browser.open();
    await a.press(1, 1);
    const before = browser.commits;
    for (let i = 1; i <= times; i++) {
      a.battery.check();
      a.set(1 + i, 1 + i);
      a.battery.leave();
    }
    for (let i = 0; i < 300 && browser.commits < before + commits; i++) await new Promise(resolve => setImmediate(resolve));
    await a.close({ survive: "nothing survives", silent: true });
    const b = await browser.open();
    assert.deepEqual([...b.ram], [1 + times, 1 + times]);
    assert.deepEqual({ ...browser.words }, {});
    assert.deepEqual(browser.uncaught, []);
  });
}

test("a word left while an earlier write makes the page stand beside another counts as the later one", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await b.press(9, 9);
  a.set(2, 2);
  a.battery.persist();
  a.set(3, 3);
  a.battery.leave();
  // The first write has found the other page's save; the second never got there.
  const before = browser.commits;
  while (browser.commits === before) await new Promise(resolve => setImmediate(resolve));
  await a.close({ survive: "nothing survives", silent: true });
  const c = await browser.open();
  assert.deepEqual([...c.ram], [9, 9]);
  has(browser, [3, 3]);
});

// Page A is hidden and leaves word, but its save finds no room. Page B goes on
// from that word, without room to tidy up. Then A is back, plays on, is hidden
// again and killed before its save is through, and B gets to save at last.
for (const where of ["localStorage", "the database"]) {
  test("progress taken over from a page that is alive after all does not cost that page its next, in " + where, async () => {
    const browser = createBrowser(), inDatabase = where === "the database";
    const commit = async () => {
      const { commits } = browser;
      while (browser.commits === commits) await new Promise(resolve => setImmediate(resolve));
    };
    browser.oldPageSaves(1, 1, 1);
    const a = await browser.open();
    browser.noLocalStorage = inDatabase;
    if (!inDatabase) browser.room = 0;
    a.set(2, 2);
    a.battery.leave();
    if (inDatabase) await commit();
    browser.room = 0;
    await browser.settled();
    const b = await browser.open();
    assert.deepEqual([...b.ram], [2, 2]);
    if (inDatabase) browser.room = Infinity;
    a.set(3, 3);
    a.battery.leave();
    if (inDatabase) await commit();
    await a.close({ survive: "nothing survives", silent: true });
    browser.room = Infinity;
    browser.noLocalStorage = false;
    await b.press(2, 7);
    await b.close();
    await browser.open();
    has(browser, [3, 3]);
    has(browser, [2, 7]);
    assert.deepEqual({ ...browser.words }, {});
  });
}

test("a page that is hidden but lives on clears away what it left", async () => {
  const browser = createBrowser(), a = await browser.open();
  a.set(3, 3);
  a.battery.leave();
  await browser.settled();
  assert.deepEqual(browser.main(1), [3, 3]);
  assert.deepEqual([browser.copies(1), { ...browser.words }], [[], {}]);
  // The same when the autosave was already under way.
  a.set(4, 4);
  a.battery.persist();
  a.battery.leave();
  await browser.settled();
  assert.deepEqual(browser.main(1), [4, 4]);
  assert.deepEqual([browser.copies(1), { ...browser.words }], [[], {}]);
});

test("back from the back/forward cache, the page finds its save or the other page's", async () => {
  const browser = createBrowser(), a = await browser.open();
  a.set(3, 3);
  a.battery.leave(true);
  await browser.settled();
  await a.battery.check();
  assert.equal(await a.press(3, 4), true);
  a.set(3, 5);
  a.battery.leave(true);
  await browser.settled();
  const b = await browser.open();
  await b.press(8, 8);
  await a.battery.check();
  assert.deepEqual(a.conflicts, [true]);
  assert.deepEqual(browser.main(1), [8, 8]);
  has(browser, [3, 5]);
  // Leaving in the middle of the conflict and coming back claims the record again.
  a.battery.leave(true);
  await browser.settled();
  assert.deepEqual(browser.copies(1).map(copy => copy.open), [false]);
  await a.battery.check();
  assert.deepEqual(browser.copies(1).map(copy => copy.open), [true]);
});

test("looking again tells about another page's save before anything is played", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 2);
  const a = await browser.open(), b = await browser.open(), { commits } = browser;
  await a.battery.check();
  assert.deepEqual([a.conflicts, a.note()], [[], ""]);
  assert.ok(browser.commits <= commits + 1);
  assert.deepEqual(browser.main(1), [1, 2]);
  await b.press(4, 4);
  await a.battery.check();
  await a.battery.check();
  assert.deepEqual(a.conflicts, [true]);
  assert.equal(browser.copies(1).length, 1);
  assert.equal(await a.battery.persist(), false);
});

test("a look that fails is no reason to worry the player", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 1);
  const note = a.note();
  browser.failNext = new DOMException("Disk", "UnknownError");
  await a.battery.check();
  assert.equal(a.note(), note);
  assert.equal(await a.battery.canSwitch(), true);
});

test("a page beside takes the main save up again when that holds its own progress", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(9, 0);
  await b.press(0, 7);
  await a.press(0, 7);
  assert.equal(await b.press(0, 8), true);
  assert.deepEqual([browser.main(1), browser.copies(1)], [[0, 8], []]);
  assert.deepEqual(b.conflicts, [true, false]);
});

test("a page beside keeps its progress when the main save returns to one it knew", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 2);
  const a = await browser.open(), b = await browser.open();
  await a.press(9, 9);
  await b.press(1, 7);
  await a.press(1, 2);
  await b.battery.check();
  has(browser, [1, 7]);
});

test("a closed connection is opened again for the next save", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 1);
  // Without a word (some browsers), with a close event, and for an upgrade.
  a.connections.at(-1).close();
  assert.equal(await a.press(2, 2), true);
  const closing = a.connections.at(-1);
  closing.close();
  closing.onclose();
  assert.equal(await a.press(3, 3), true);
  a.connections.at(-1).onversionchange();
  assert.equal(a.connections.at(-1).closed, true, "makes way for a newer player");
  assert.equal(await a.press(4, 4), true);
  assert.deepEqual(browser.main(1), [4, 4]);
  assert.deepEqual([...await a.storage.idbGet("sram", 1)], [4, 4]);
  a.connections.at(-1).close();
  a.battery.leave(true);
  assert.equal(await a.press(5, 5), true);
});

test("a newer player can upgrade while this one has the database open", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 1);
  const upgraded = await new Promise(resolve => {
    const request = indexedDB.open("claude-nes", 4);
    let blocked = false;
    request.onblocked = () => { blocked = true; };
    request.onupgradeneeded = () => {};
    request.onsuccess = () => resolve({ db: request.result, blocked });
  });
  assert.equal(upgraded.blocked, false);
  upgraded.db.close();
  assert.equal(await a.press(2, 2), false, "and is told instead of losing it");
  assert.match(a.note(), /Export the in-game save/);
});

test("storage that comes back works without a reload", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 2);
  browser.failOpen = new DOMException("Not now", "UnknownError");
  const a = await browser.open();
  assert.match(a.note(), /Battery storage unavailable/);
  assert.equal(await a.press(0, 5), false);
  assert.equal(await a.battery.canSwitch(), false);
  assert.match(a.asked[0], /couldn’t save/);
  browser.failOpen = null;
  assert.equal(await a.battery.persist(), false);
  assert.deepEqual(browser.main(1), [1, 2], "a save the page never read is not overwritten");
  assert.deepEqual(a.conflicts, [true]);
  has(browser, [0, 5]);
});

test("a database that is blocked is tried again and leaves no connection behind", async () => {
  const browser = createBrowser();
  const stuck = await new Promise(resolve => {
    const request = indexedDB.open("claude-nes", 2);
    request.onsuccess = () => resolve(request.result);
  });
  const storage = createStorage();
  await assert.rejects(storage.getDatabase(), /Storage busy/);
  stuck.close();
  await browser.settled();
  assert.equal(browser.data.connections.size, 0);
  await storage.getDatabase();
});

test("a start without room to tidy up still finds the save", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 2);
  browser.room = 0;
  const a = await browser.open();
  assert.deepEqual([...a.ram], [1, 2]);
  assert.equal(a.note(), "");
});

for (const [where, survive, noLocalStorage] of [
  ["localStorage", "nothing survives", false], ["the database", "committed survive", true], ["both", "committed survive", false]
]) {
  test("a start without room goes on with what a closed page left in " + where, async () => {
    const browser = createBrowser();
    browser.noLocalStorage = noLocalStorage;
    browser.oldPageSaves(1, 1, 2);
    const a = await browser.open();
    a.set(3, 3);
    await a.close({ survive });
    browser.room = 0;
    let b = await browser.open();
    assert.deepEqual([...b.ram], [3, 3]);
    assert.deepEqual(browser.main(1), [1, 2]);
    assert.equal(await b.battery.persist(), false);
    assert.match(b.note(), /Couldn’t save/);
    await b.close({ silent: true });
    // Nothing was lost by looking, and a page can go on from there.
    b = await browser.open();
    assert.deepEqual([...b.ram], [3, 3]);
    b.set(3, 5);
    if (!noLocalStorage) await b.close({ survive });
    else { browser.room = Infinity; await b.close({ survive }); browser.room = 0; }
    b = await browser.open();
    assert.deepEqual([...b.ram], [3, 5]);
    // When there is room it becomes the save.
    browser.room = Infinity;
    assert.equal(await b.press(3, 4), true);
    assert.deepEqual(browser.main(1), [3, 4]);
    assert.deepEqual([browser.copies(1), { ...browser.words }], [[], {}]);
    assert.deepEqual(b.conflicts, []);
  });
}

test("the answer to a save of one game is not shown in the next", async () => {
  const browser = createBrowser(), a = await browser.open();
  let open;
  browser.gate = new Promise(resolve => { open = resolve; });
  for (const failure of [null, new DOMException("Disk", "UnknownError")]) {
    const game = a.player.game;
    const saving = a.press(3, failure ? 1 : 2);
    a.player.game = { crc: 5 };
    a.notes.length = 0;
    browser.failNext = failure;
    browser.gate = null;
    open();
    await saving;
    assert.deepEqual([a.notes, a.conflicts], [[], []]);
    a.player.game = game;
  }
  assert.deepEqual(browser.main(5), undefined);
});

test("a conflict found after a quick change of games stays with its game", async () => {
  const browser = createBrowser(), a = await browser.open(), b = await browser.open();
  await a.press(9, 0);
  const saving = b.press(0, 7);
  b.player.game = { crc: 5 };
  b.notes.length = 0;
  assert.equal(await saving, false);
  assert.deepEqual([b.notes, b.conflicts, b.changes], [[], [], 0]);
  assert.deepEqual(browser.main(1), [9, 0]);
  has(browser, [0, 7]);
  assert.deepEqual([browser.main(5), browser.copies(5)], [undefined, []]);
});

test("released players still find what they know", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 2);
  browser.plant("states", 1, u8(7));
  browser.plant("bios", "disksys", u8(8));
  const a = await browser.open(), b = await browser.open();
  await a.press(3, 3);
  await b.press(0, 7);
  await b.swap([4, 4], "import");
  a.battery.leave(true);
  await browser.settled();
  assert.equal(browser.data.version, 3);
  assert.deepEqual([...browser.data.stores.keys()], ["sram", "states", "bios"]);
  const record = await new Promise(resolve => {
    const request = indexedDB.open("claude-nes", 3);
    request.onsuccess = () => {
      const get = request.result.transaction("sram").objectStore("sram").get(1);
      get.onsuccess = () => resolve(get.result);
    };
  });
  assert.ok(record instanceof Uint8Array);
  assert.deepEqual([...record], [4, 4]);
  assert.deepEqual([browser.main(1, "states"), browser.main("disksys", "bios")], [[7], [8]]);
});

test("quick states keep five earlier ones", async () => {
  const browser = createBrowser(), transact = createTransactions(createStorage());
  for (let i = 0; i < 9; i++) {
    await transact("states", tx => keepCopies(tx.objectStore("states"), 1, [{ bytes: u8(i), why: "newer" }]));
  }
  assert.deepEqual(bytesOf(browser.copies(1, "states")).sort(), [[4], [5], [6], [7], [8]]);
  const added = async (...values) => (await transact("states", (tx, out) => {
    const store = tx.objectStore("states");
    readCopies(store, 1, copies => { out.count = addCopies(store, 1, copies, values.map(value => ({ bytes: u8(value), why: "newer" }))); });
  })).count;
  assert.deepEqual([await added(8, 20), await added(8, 20)], [1, 0], "says how many are new");
  assert.equal(copyKey(3)[0], 3);
});

test("a transaction reports what went wrong inside it and leaves the store alone", async () => {
  const browser = createBrowser(), storage = createStorage(), transact = createTransactions(storage);
  await transact("sram", tx => { tx.objectStore("sram").put(u8(1), 1); });
  await assert.rejects(transact("sram", tx => {
    tx.objectStore("sram").put(u8(2), 1);
    throw Error("Oh");
  }), /Oh/);
  await assert.rejects(transact("sram", tx => { tx.objectStore("sram").put(() => {}, 1); }), { name: "DataCloneError" });
  assert.deepEqual(browser.main(1), [1]);
});

// The same disk in a file with a header (1) and in one without (2).
test("a disk goes on with the save made with another file of it, which stays where it is", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(2, 4, 4);
  const a = await browser.open(1, { twin: 2 });
  assert.deepEqual([[...a.ram], a.note()], [[4, 4], ""]);
  assert.deepEqual([browser.main(1), browser.main(2), browser.copies(1)], [[4, 4], [4, 4], []]);
  await a.press(5, 5);
  await a.close();
  // The other file has its own save, and hears about the newer one once.
  const b = await browser.open(2, { twin: 1 });
  assert.deepEqual([...b.ram], [4, 4]);
  assert.match(b.note(), /Earlier saves/);
  assert.deepEqual(browser.copies(2).map(({ bytes, why }) => [bytes, why]), [[[5, 5], "twin"]]);
  await b.close();
  const c = await browser.open(2, { twin: 1 });
  assert.deepEqual([[...c.ram], c.note(), browser.copies(2).length], [[4, 4], "", 1]);
  assert.deepEqual([browser.main(1), browser.main(2)], [[5, 5], [4, 4]]);
});

test("two files of a disk that both have a save keep both, and the player chooses", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 1);
  browser.oldPageSaves(2, 2, 2);
  const a = await browser.open(1, { twin: 2 });
  assert.deepEqual([...a.ram], [1, 1]);
  assert.deepEqual(browser.copies(1).map(copy => copy.bytes), [[2, 2]]);
  assert.equal((await a.swap([2, 2], "restore")).saved, true);
  has(browser, [1, 1]);
  await a.close();
  // Now they are the same: nothing more to say.
  const b = await browser.open(2, { twin: 1 });
  assert.deepEqual([[...b.ram], b.note(), browser.copies(2)], [[2, 2], "", []]);
  await b.press(3, 3);
  await b.close();
  const c = await browser.open(1, { twin: 2 });
  assert.deepEqual([...c.ram], [2, 2]);
  has(browser, [3, 3]);
  has(browser, [1, 1]);
});

test("a released player that saves with one file of a disk is heard of with the other", async () => {
  const browser = createBrowser();
  const a = await browser.open(1, { twin: 2 });
  await a.press(1, 1);
  await a.close();
  for (const save of [[7, 7], [8, 8]]) {
    browser.oldPageSaves(2, ...save);
    const next = await browser.open(1, { twin: 2 });
    assert.deepEqual([...next.ram], [1, 1]);
    has(browser, save);
    await next.close();
  }
});

test("a disk without room to tidy up still starts from the save of its other file", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(2, 4, 4);
  browser.room = 0;
  const a = await browser.open(1, { twin: 2 });
  assert.deepEqual([...a.ram], [4, 4]);
  assert.equal(browser.main(1), undefined);
  assert.equal(await a.press(5, 5), false);
  browser.room = Infinity;
  await a.battery.persist();
  assert.deepEqual([browser.main(1), browser.main(2)], [[5, 5], [4, 4]]);
});

test("a save erased in the game does not come back because the page said goodbye twice before", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 1);
  a.set(2, 2);
  a.battery.leave(); // The page is hidden,
  a.battery.leave(true); // and goes to the browser's memory of recent pages.
  await browser.settled();
  assert.deepEqual([browser.copies(1), { ...browser.words }], [[], {}]);
  await a.battery.check();
  await a.press(1, 1);
  await a.close();
  const b = await browser.open();
  assert.deepEqual([[...b.ram], b.note(), browser.copies(1)], [[1, 1], "", []]);
});

test("a page does not go on from what it left before something else", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 1);
  const word = (bytes, bases, time, id) => browser.plant("sram", [1, 5, id], { bytes: u8(...bytes), bases: bases.map(base => u8(...base)), time, why: "page" });
  word([2, 2], [[3, 3]], 10, .1);
  word([3, 3], [[1, 1]], 20, .2);
  const a = await browser.open();
  assert.deepEqual([...a.ram], [3, 3]);
  has(browser, [2, 2]);
});

// Hidden twice. The save of the first time gets through, that of the second,
// with more progress, does not: only what the page left behind has it.
async function hiddenTwice(why) {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 1);
  if (why) {
    // The player has taken an import that could not be stored yet.
    browser.room = 0;
    await a.swap([2, 2], why);
    a.set(2, 2);
    assert.equal(await a.battery.persist(why), false);
    browser.room = Infinity;
  }
  a.set(2, 2);
  const { commits } = browser;
  a.battery.leave();
  a.set(3, 3);
  a.battery.leave();
  while (browser.commits < commits + 3) await new Promise(resolve => setImmediate(resolve));
  browser.failNext = new DOMException("Full", "QuotaExceededError");
  await browser.settled();
  assert.deepEqual(browser.main(1), [2, 2]);
  return { browser, a };
}
for (const why of [undefined, "import"]) {
  const after = why ? " after an " + why : "";
  test("what a page could not store" + after + " is there when it is killed", async () => {
    const { browser, a } = await hiddenTwice(why);
    await a.close({ survive: "nothing survives", silent: true });
    await browser.open();
    has(browser, [3, 3]);
  });

  test("what a page could not store" + after + " goes with its next save", async () => {
    const { browser, a } = await hiddenTwice(why);
    assert.equal(await a.press(4, 4), true);
    await browser.settled();
    assert.deepEqual(bytesOf(browser.copies(1)).filter(bytes => String(bytes) === "3,3"), []);
    assert.deepEqual([browser.main(1), { ...browser.words }], [[4, 4], {}]);
    await a.close();
    const b = await browser.open();
    assert.deepEqual([[...b.ram], b.note()], [[4, 4], ""]);
  });
}

test("a disk that went on from its other file's save doesn't hear of that save again", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(2, 4, 4);
  const a = await browser.open(1, { twin: 2 });
  await a.press(5, 5);
  await a.close();
  const b = await browser.open(1, { twin: 2 });
  assert.deepEqual([[...b.ram], b.note(), browser.copies(1)], [[5, 5], "", []]);
});

test("a page that starts does not clear away a word that another has just renewed", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(1, 1);
  a.set(2, 2);
  browser.room = 0;
  a.battery.leave();
  await browser.settled();
  browser.room = Infinity;
  // Page B reads that word and begins to put things in order. Page A renews it
  // and is killed before the database hears of it.
  const opening = browser.open();
  a.set(3, 3);
  a.battery.leave();
  await a.close({ survive: "nothing survives", silent: true });
  await opening;
  await browser.open();
  has(browser, [3, 3]);
});

test("a later queued save cannot authorize an earlier overwrite", async () => {
  const browser = createBrowser();
  const a = await browser.open(), b = await browser.open();
  await a.press(5, 0);
  const first = b.press(4, 0);
  b.press(5, 0);
  await first;
  await b.close({ silent: true, survive: "nothing survives" });
  await browser.open();
  has(browser, [5, 0]);
  has(browser, [4, 0]);
  assert.deepEqual(browser.uncaught, []);
});

test("a later queued save is no reason to write over an equal one, with the page alive to the end", async () => {
  const browser = createBrowser();
  const a = await browser.open(), b = await browser.open();
  await a.press(5, 0);
  const first = b.press(4, 0);
  await Promise.all([first, b.press(5, 0)]);
  await browser.settled();
  has(browser, [5, 0]);
  assert.deepEqual(browser.uncaught, []);
});

test("a trap while undoing a failed state keeps the original RAM", async () => {
  const browser = createBrowser(), a = await browser.open();
  await a.press(5, 5);
  a.set(5, 6);
  browser.failNext = new DOMException("Full", "QuotaExceededError");
  await assert.rejects(
    a.battery.swap(() => a.set(2, 2), () => { throw new WebAssembly.RuntimeError("unreachable"); }, "state"), /unreachable/);
  assert.deepEqual([...a.battery.ram()], [5, 6]);
  assert.equal(await a.battery.persist(), true);
  await a.close();
  const next = await browser.open();
  assert.deepEqual([...next.ram], [5, 6]);
  assert.deepEqual(browser.copies(1), []);
});

test("choosing mine keeps the other save even if it returned to the base", async () => {
  const browser = createBrowser();
  browser.oldPageSaves(1, 1, 1);
  const a = await browser.open(), b = await browser.open();
  await a.press(9, 9);
  await b.press(1, 7);
  assert.deepEqual(b.conflicts, [true]);
  await a.press(1, 1);
  const result = await b.battery.swap(() => {}, () => {}, "choice");
  assert.equal(result.saved, true);
  assert.deepEqual(browser.main(1), [1, 7]);
  has(browser, [1, 1]);
  assert.deepEqual(b.conflicts, [true, false]);
});

test("the other disk format finds a closing page's last progress", async () => {
  for (const localOnly of [false, true]) {
    const browser = createBrowser();
    browser.noLocalStorage = !localOnly;
    const a = await browser.open(1, { twin: 2 });
    a.set(3, 4);
    await a.close({ survive: localOnly ? "nothing survives" : "committed survive" });
    const b = await browser.open(2, { twin: 1 });
    assert.deepEqual([...b.ram], [3, 4], localOnly ? "localStorage" : "database");
    assert.deepEqual(browser.main(2), [3, 4]);
    const again = await browser.open(1, { twin: 2 });
    assert.deepEqual([...again.ram], [3, 4]);
  }
});

test("a database that never opens is given up on, and opening it again works", { timeout: 10000 }, async t => {
  const browser = createBrowser(), storage = createStorage();
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { open } = indexedDB, requests = [];
  indexedDB.open = () => { const request = {}; requests.push(request); return request; };
  const waiting = storage.getDatabase();
  assert.equal(storage.getDatabase(), waiting, "one request for all who wait");
  t.mock.timers.tick(5000);
  assert.equal(requests.length, 1);
  t.mock.timers.tick(5000);
  await assert.rejects(waiting, /Storage busy/);
  let closed = 0;
  requests[0].result = { close: () => closed++ };
  requests[0].onsuccess();
  assert.equal(closed, 1, "it comes too late for anybody");
  indexedDB.open = open;
  await storage.getDatabase();
  assert.equal(browser.data.connections.size, 1);
});

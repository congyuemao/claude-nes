// Random players: up to five pages with one game, among them a released one,
// that play, save, import, load states, choose between saves, disappear at any
// moment and run into a full disk. Every save is a number and knows which one
// it was made from. In the end a new page must still find each save that had a
// right to survive, or one that was made from it.
//
// RUNS=5000 tries more of them, SEED=17 one alone and tells what happened.
import test from "node:test";
import assert from "node:assert/strict";
import { createBrowser } from "./browser.js";

const encode = id => [id >> 8, id & 255], decode = bytes => bytes[0] << 8 | bytes[1];
const runs = Number(process.env.RUNS ?? 400), only = Number(process.env.SEED ?? 0);

async function run(seed) {
  let state = seed * 2654435761 >>> 0;
  const random = below => {
    state ^= state << 13; state >>>= 0;
    state ^= state >>> 17;
    state ^= state << 5; state >>>= 0;
    return state % below;
  };
  const browser = createBrowser(), log = [], pages = [];
  const parent = new Map([[0, null]]), born = new Map();
  const mustSurvive = new Map(), givenUp = new Set(), chosen = new Map();
  let time = 0, copies = 0, last = 0;
  const make = from => { parent.set(++last, from); born.set(last, ++time); return last; };
  const comesFrom = (id, ancestor) => {
    for (; id !== null && id !== undefined; id = parent.get(id)) if (id === ancestor) return true;
    return false;
  };
  const fails = random(3) === 0, room = () => { if (fails && !random(3)) browser.failNext = new DOMException("Full", "QuotaExceededError"); };
  const now = page => decode(page.ram), stored = page => decode(page.player.game.stored);
  const note = (page, why) => mustSurvive.set(stored(page), `${why} by ${page.name}`);
  const wait = async turns => { for (let i = 0; i < turns; i++) await new Promise(resolve => setImmediate(resolve)); };

  async function open() {
    const page = await browser.open();
    page.name = "P" + pages.length;
    pages.push(page);
    log.push(`${page.name} opens at ${now(page)}`);
  }
  // Import, F8, Restore or "This page's": from what the page has to `after`.
  async function replace(page, after, why) {
    const before = now(page), safe = stored(page);
    log.push(`${page.name} ${why} ${before} -> ${after}`);
    copies++;
    page.busy = true;
    mustSurvive.set(safe, "stored before " + why);
    room();
    const { saved } = await page.swap(encode(after), why);
    if (page.gone) return;
    if (saved) {
      mustSurvive.set(before, `replaced by ${why} in ${page.name}`);
      mustSurvive.set(after, why);
      chosen.set(after, ++time);
    } else if (why !== "choice") {
      assert.equal(now(page), before, "a failed replacement leaves the RAM alone");
      // "Lose it?" stays open for a while, and the page lives on.
      for (let i = random(4); i > 0; i--) { page.battery.autosave(); await wait(random(9)); }
      if (page.gone) return;
      if (random(2)) {
        log.push(`${page.name} gives up ${before}`);
        givenUp.add(before);
        page.set(...encode(after));
        if (await page.battery.persist(why)) note(page, why);
      }
    }
    page.busy = false;
  }

  async function ends(page, how) {
    const at = now(page), safe = stored(page), { busy } = page;
    log.push(`${page.name} closes at ${at}, ${how}`);
    page.gone = true;
    browser.noLocalStorage = how === "only the database";
    await page.close({ survive: random(2) && how !== "only localStorage" && how !== "killed" || how === "only the database" || how === "both"
      ? "committed survive" : "nothing survives", silent: how === "killed" });
    browser.noLocalStorage = false;
    mustSurvive.set(safe, "stored before closing " + page.name);
    if (how !== "killed" && !busy && !(fails && how === "only the database")) mustSurvive.set(at, "left by " + page.name);
    // Hidden pages are the ones that get killed, without another word.
    if (how === "killed" && page.away && !busy) mustSurvive.set(at, "left by " + page.name + " when it was hidden");
  }

  if (random(2)) { const id = make(null); browser.oldPageSaves(1, ...encode(id)); mustSurvive.set(id, "there at the start"); }
  await open();
  if (random(3)) await open();
  let old = null;
  for (let steps = 6 + random(18); steps > 0; steps--) {
    const here = pages.filter(page => !page.gone), page = here[random(here.length)], act = random(20);
    if (!page || act === 0) { if (pages.length < 5) await open(); }
    else if (act === 1) {
      // Closed, or the browser is killed: what survives depends on the browser.
      await ends(page, ["both", "only the database", "only localStorage", "killed"][random(4)]);
    } else if (act === 2) {
      // A released player reads once and writes without looking.
      if (old === null) { old = decode(browser.main(1) ?? [0, 0]); log.push(`the old player opens at ${old}`); }
      else {
        const id = old = make(old);
        log.push(`the old player writes ${id}`);
        const db = await new Promise(resolve => { const request = indexedDB.open("claude-nes", 3); request.onsuccess = () => resolve(request.result); });
        const tx = db.transaction("sram", "readwrite");
        tx.objectStore("sram").put(Uint8Array.from(encode(id)), 1);
        tx.oncomplete = () => mustSurvive.set(id, "written by the old player");
      }
    } else if (page.busy) await wait(random(4));
    else if (page.away) {
      if (act < 12) { page.away = false; log.push(`${page.name} is back`); page.battery.check(); }
    } else if (act < 8) {
      const id = make(now(page));
      page.set(...encode(id));
      log.push(`${page.name} plays to ${id}`);
      if (random(2)) { room(); page.battery.persist().then(() => note(page, "saved")); }
    } else if (act === 8) {
      page.away = true;
      log.push(`${page.name} goes away`);
      page.battery.leave(!!random(2));
      page.battery.leave();
      // Back for a moment and away again, with the first writes still under way.
      for (let times = random(4); times > 1; times--) {
        await wait(random(9));
        page.battery.check();
        const id = make(now(page));
        page.set(...encode(id));
        log.push(`${page.name} comes back, plays to ${id} and goes away`);
        page.battery.leave();
      }
      if (!random(3)) {
        await wait(random(16));
        await ends(page, "killed");
      }
    }
    else if (act === 9) page.battery.check();
    else if (act === 10) page.battery.autosave();
    else if (act < 17 && copies < 7) {
      const saves = browser.copies(1).filter(copy => !copy.bases), before = [];
      for (let id = parent.get(now(page)); id !== null; id = parent.get(id)) before.push(id);
      if (act === 11) replace(page, make(null), "import");
      else if (act < 14 && before.length) replace(page, before[random(before.length)], "state");
      else if (act === 14 && saves.length) replace(page, decode(saves[random(saves.length)].bytes), "restore");
      else if (page.conflicts.at(-1) && act === 15) replace(page, now(page), "choice");
      else if (page.conflicts.at(-1) && act === 16) {
        const mine = now(page);
        copies++;
        page.busy = true;
        log.push(`${page.name} takes the other save instead of ${mine}`);
        room();
        page.battery.takeOther().then(taken => { if (taken) mustSurvive.set(mine, "not chosen"); page.busy = false; });
      }
    }
    if (!random(2)) await wait(random(12));
  }
  browser.failNext = null;
  for (let i = 0; i < 8; i++) await browser.settled();
  browser.failNext = null;
  for (const page of pages.filter(page => !page.gone)) {
    page.battery.leave(true);
    mustSurvive.set(now(page), "in the end left by " + page.name);
    log.push(`${page.name} ends at ${now(page)}`);
    await browser.settled();
    await page.close({ silent: true });
  }
  const next = await browser.open();
  const found = [browser.main(1), ...browser.copies(1).map(copy => copy.bytes)].filter(Boolean).map(decode);
  const lost = [...mustSurvive].filter(([id]) => id && !givenUp.has(id) && !found.some(save => comesFrom(save, id)));
  // What the player went back to counts itself, or what was made from it after
  // that; what had been made from it before is the very thing they left.
  for (const [id, when] of chosen) {
    const since = save => save === id || comesFrom(save, id) && (() => {
      while (parent.get(save) !== id) save = parent.get(save);
      return born.get(save) > when;
    })();
    if (id && !givenUp.has(id) && !found.some(since)) lost.push([id, "chosen"]);
  }
  const problems = [...lost.map(([id, why]) => `${id} is lost (${why})`), ...browser.uncaught.map(String)];
  if (Object.keys(browser.words).length || browser.copies(1).some(copy => copy.bases)) problems.push("something waits forever");
  if (browser.main(1) && String(browser.main(1)) !== String([...next.ram])) problems.push("the game doesn't have the main save");
  return problems.length ? `seed ${seed}: ${problems.join(", ")}; there are ${found}\n  ${log.join("\n  ")}` : "";
}

test(only ? "seed " + only : runs + " random stories lose nothing", async () => {
  const bad = [];
  for (let seed = only || 1; seed <= (only || runs); seed++) {
    const report = await run(seed);
    if (report) bad.push(report);
  }
  assert.equal(bad.length, 0, bad.length + " went wrong, such as\n" + bad.slice(0, 3).join("\n"));
});

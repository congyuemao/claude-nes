// Random stories of one player with one page at a time, who plays, goes back to
// what was there before, hides the page, comes back and is cut off at any
// moment. The next start must have the latest progress and nothing to say about
// any other: there is none.
//
// RUNS=5000 tries more of them, SEED=17 one alone and tells what happened.
import test from "node:test";
import assert from "node:assert/strict";
import { createBrowser } from "./browser.js";

const runs = Number(process.env.RUNS ?? 500), only = Number(process.env.SEED ?? 0);

async function run(seed) {
  let state = seed * 2654435761 >>> 0;
  const random = below => {
    state ^= state << 13; state >>>= 0;
    state ^= state >>> 17;
    state ^= state << 5; state >>>= 0;
    return state % below;
  };
  const browser = createBrowser(), log = [], seen = [0];
  const wait = async turns => { for (let i = 0; i < turns; i++) await new Promise(resolve => setImmediate(resolve)); };
  const tell = problem => `seed ${seed}: ${problem}\n  ${log.join("\n  ")}`;
  let last = 0, now = 0;
  for (let session = 0; session < 4; session++) {
    const page = await browser.open(), leave = closing => { page.battery.leave(closing); log.push("leaves"); };
    log.push(`opens at ${page.ram[0]} ${page.note()}`);
    if (page.ram[0] !== now) return tell(`${page.ram[0]} instead of ${now}`);
    if (page.note() || browser.copies(1).length) return tell("there is no other progress");
    for (let steps = 3 + random(8); steps > 0; steps--) {
      const act = random(6);
      if (act < 3) {
        now = random(3) ? ++last : seen[random(seen.length)];
        seen.push(now);
        page.set(now, now);
        log.push("plays to " + now);
        if (random(2)) { page.battery.persist(); log.push("saves"); }
      } else if (act === 3) page.battery.autosave();
      else if (act === 4) {
        leave(!!random(2));
        if (random(2)) { await wait(random(6)); leave(true); }
        await wait(random(14));
        page.battery.check();
        log.push("is back");
      }
      if (random(2)) await wait(random(12));
    }
    leave();
    if (random(2)) leave(true);
    await wait(random(16));
    await page.close({ silent: true, survive: random(2) ? "committed survive" : "nothing survives" });
    log.push("is cut off");
  }
  return browser.uncaught.length ? tell(browser.uncaught) : "";
}

test(only ? "seed " + only : runs + " random stories of one page have the latest progress", async () => {
  const bad = [];
  for (let seed = only || 1; seed <= (only || runs); seed++) {
    const report = await run(seed);
    if (report) bad.push(report);
  }
  assert.equal(bad.length, 0, bad.length + " went wrong, such as\n" + bad.slice(0, 3).join("\n"));
});

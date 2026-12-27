// The built players start, play, save and load, from a server and from a file.
import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { startServer, launch, profile, ready, openGame, press, inGame, answer, says, dist, list, button, canPlaySound } from "./setup.js";
import { makeGame, makeSave, makeTypingGame, makeArcadeGame } from "./game.js";

let browser, host;
before(async () => { [browser, host] = await Promise.all([launch(), startServer()]); });
after(async () => { await browser?.close(); host?.server.close(); });

const file = pathToFileURL(path.join(dist, "web-single", "index.html")).href;
for (const [name, site] of [["the hosted player", "web"], ["the single file, hosted", "single"], ["the single file from disk", file]]) {
  test(name + " plays the built-in game, pauses, and saves over a reload", async () => {
    const { open, close } = await profile(browser, host.origin);
    const page = await open(site, null);
    const start = async () => {
      await ready(page);
      await page.locator("#builtin").click();
      await page.waitForFunction(() => document.querySelector("#state").dataset.mode === "playing");
      await page.waitForFunction(() => parseFloat(document.querySelector("#fps").textContent) > 5);
    };
    await start();
    assert.equal(await page.locator("#rom-name").textContent(), "Star Basket (接星星)");
    assert.equal(await page.locator("#earlier").isVisible(), false);
    await page.keyboard.press("p");
    await page.waitForFunction(() => document.querySelector("#state").dataset.mode === "paused");
    const picture = () => page.evaluate(() => document.querySelector("#screen").toDataURL());
    const paused = await picture();
    await page.keyboard.press("F5");
    await says(page, "state-note", "State saved");
    await page.reload();
    await start();
    await page.keyboard.press("p");
    await page.waitForFunction(() => document.querySelector("#state").dataset.mode === "paused");
    await page.keyboard.press("F8");
    await says(page, "state-note", "State loaded");
    assert.equal(await picture(), paused, "the very moment of F5");
    assert.equal(await page.locator("#error").isVisible(), false);
    await close();
  });
}

test("after a reload the buttons wait for the core", async () => {
  const { context, open, close } = await profile(browser, host.origin);
  const page = await open("web", null);
  await ready(page);
  await page.locator("#volume").fill("30");
  let load;
  const asked = new Promise(resolve => { load = resolve; });
  await context.route("**/nes_web.wasm", async route => { await asked; await route.continue(); });
  await page.reload({ waitUntil: "domcontentloaded" });
  assert.equal(await page.locator("#state").textContent(), "Starting (启动中)");
  for (const id of ["open", "drop-hint", "builtin", "builtin-side", "pause", "reset", "save-state", "load-state", "export-state"]) {
    assert.equal(await page.locator("#" + id).isDisabled(), true, id);
  }
  assert.equal(await page.locator("#level").textContent(), await page.locator("#volume").inputValue() + "%");
  load();
  await ready(page);
  await page.locator("#builtin").click();
  await page.waitForFunction(() => document.querySelector("#state").dataset.mode === "playing");
  await close();
});

test("a phone gets everything within its width, and choices big enough to touch", async () => {
  const { open, saved, close } = await profile(browser, host.origin,
    { viewport: { width: 375, height: 812 }, hasTouch: true });
  const a = await open(), b = await open();
  await a.setInputFiles("#save-file", makeSave(5));
  await answer(a, true);
  await saved(5, 0);
  await b.evaluate(() => window.dispatchEvent(new Event("focus")));
  const notice = b.locator("#conflict");
  await notice.waitFor({ state: "visible" });
  const fits = () => b.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
  assert.ok(await fits());
  const box = await notice.boundingBox();
  assert.ok(box.x >= 0 && box.x + box.width <= 375 && box.y >= 0 && box.y + box.height <= 812, JSON.stringify(box));
  for (const id of ["keep-other", "keep-mine", "keep-later"]) {
    const { width, height } = await b.locator("#" + id).boundingBox();
    assert.ok(width >= 44 && height >= 34, id + " is " + width + "×" + height);
  }
  await b.locator("#keep-other").tap();
  await says(b, "state-note", "other page’s save");
  // Import once more, so that the list has something in it here as well.
  await b.setInputFiles("#save-file", makeSave(6));
  await answer(b, true);
  await says(b, "transfer-note", "In-game save imported");
  const row = list(b).filter({ hasText: "replaced by an import" });
  await row.waitFor();
  await row.scrollIntoViewIfNeeded();
  assert.ok(await fits());
  const restore = await button(row, /Restore/).boundingBox();
  assert.ok(restore.height >= 34 && restore.x + restore.width <= 375);
  await close();
});

test("a frame that fails stops the game with a word, not the page", async () => {
  const { open, close } = await profile(browser, host.origin);
  const page = await open();
  await page.evaluate(() => {
    const { putImageData } = CanvasRenderingContext2D.prototype;
    CanvasRenderingContext2D.prototype.putImageData = function () {
      CanvasRenderingContext2D.prototype.putImageData = putImageData;
      throw Error("Lost picture");
    };
  });
  await page.locator("#error-text", { hasText: "Lost picture" }).waitFor();
  assert.equal(await page.locator("#state").getAttribute("data-mode"), "paused");
  await page.locator("#pause").click();
  await press(page, "A");
  await close();
});

test("the core's memory can grow at any time, and the game goes on", async () => {
  const { context, open, saved, close } = await profile(browser, host.origin);
  await context.addInitScript(() => {
    const { instantiate } = WebAssembly;
    WebAssembly.instantiate = async (...args) => {
      const made = await instantiate.apply(WebAssembly, args);
      window.core = made.instance.exports;
      return made;
    };
  });
  const page = await open();
  for (const ntsc of [false, true]) {
    await page.locator("#ntsc").setChecked(ntsc);
    const grown = await page.evaluate(async () => {
      const size = () => core.memory.buffer.byteLength, before = size();
      for (let i = 0; i < 60; i++) {
        core.alloc(65536 * (1 + i % 5));
        // Work for the garbage collector: it takes what only looks unused.
        for (let k = 0; k < 40; k++) new Uint8Array(200000).fill(k);
        if (i % 3 === 0) await new Promise(done => requestAnimationFrame(done));
        if (i % 7 === 0) await new Promise(done => setTimeout(done, 20));
      }
      return size() - before;
    });
    assert.ok(grown > 5e6, "grown by " + grown);
    assert.equal(await page.locator("#error").isVisible(), false, await page.locator("#error-text").textContent());
  }
  await press(page, "A", 2);
  await saved(2, 0);
  await close();
});

test("after a crash of the core the game's save can still be taken along", async () => {
  const { context, open, saved, errors } = await profile(browser, host.origin);
  // A core that behaves as after a panic (nes-web has a test for the real one):
  // every call traps, but the two that find the game's save. Provoking a trap
  // with a bad address takes the whole page along in some browsers.
  await context.addInitScript(() => {
    window.autosaveEvery = 1e6;
    const { instantiate } = WebAssembly;
    WebAssembly.instantiate = async (...args) => {
      const { module, instance } = await instantiate.apply(WebAssembly, args);
      const exports = Object.fromEntries(Object.entries(instance.exports).map(([name, call]) => [name,
        typeof call !== "function" || name === "sram_ptr" || name === "sram_len" ? call : (...values) => {
          if (window.crashed) throw new WebAssembly.RuntimeError("unreachable");
          return call(...values);
        }]));
      return { module, instance: { exports } };
    };
  });
  const page = await open();
  await press(page, "A", 3);
  await page.evaluate(() => { window.crashed = true; });
  const works = async () => {
    await page.locator("#error-title", { hasText: "The emulator has stopped" }).waitFor();
    assert.equal(await page.locator("#state").getAttribute("data-mode"), "stopped");
    for (const id of ["open", "save-state", "load-state", "import-save", "pause", "reset"]) {
      assert.equal(await page.locator("#" + id).isDisabled(), true, id);
    }
    assert.deepEqual(await inGame(page), [3, 0]);
  };
  await works();
  await saved(3, 0);
  // Files dropped on the page and the switches of the screen don't lock it up.
  await page.locator("#dismiss").click();
  await page.setInputFiles("#file", makeGame(3));
  await works();
  await page.setInputFiles("#save-file", makeSave(9));
  await says(page, "transfer-note", "Reload the page first");
  await page.locator("#ntsc").check();
  await works();
  assert.deepEqual(errors, []);
  await page.reload();
  await openGame(page);
  assert.deepEqual(await inGame(page), [3, 0]);
  await context.close();
});

test("the game is heard, and pausing ends the sound", async t => {
  const { context, open, close } = await profile(browser, host.origin);
  // Listen in between the player and the loudspeaker.
  await context.addInitScript(() => {
    if (!window.AudioNode) return;
    const { connect } = AudioNode.prototype;
    AudioNode.prototype.connect = function (to, ...rest) {
      if (to instanceof AudioDestinationNode) {
        window.ear = new AnalyserNode(this.context, { fftSize: 2048 });
        connect.call(this, window.ear);
      }
      return connect.call(this, to, ...rest);
    };
  });
  const page = await open("web", null);
  await ready(page);
  await page.locator("#builtin").click();
  const loudest = () => page.evaluate(() => {
    if (window.ear?.context.state !== "running" || !window.ear.context.currentTime) return -1;
    const heard = new Float32Array(2048);
    window.ear.getFloatTimeDomainData(heard);
    return heard.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
  });
  const wait = async good => {
    let now;
    for (let i = 0; i < 100 && !good(now = await loudest()); i++) await page.waitForTimeout(50);
    return now;
  };
  if (!await canPlaySound(context, host.origin)) t.skip("this browser has no sound here");
  else {
    await page.bringToFront();
    assert.ok(await wait(level => level >= 0) >= 0, "nothing goes to the loudspeaker");
    await page.locator("#screen").focus();
    await page.keyboard.press("Enter", { delay: 100 });
    assert.ok(await wait(level => level > .01) > .01, "nothing to hear");
    await page.keyboard.press("p");
    assert.ok(await wait(level => level < 1e-4) < 1e-4, "still sounding while paused");
    await page.keyboard.press("p");
    assert.ok(await wait(level => level > .01) > .01, "no sound after the pause");
  }
  await close();
});

test("the games of a page don't mix", async () => {
  const { open, close } = await profile(browser, host.origin);
  const page = await open("web", makeGame(1));
  await page.keyboard.press("F5");
  await says(page, "state-note", "State saved");
  // Asked for together: the state of game 1 must not turn up in game 2.
  await page.setInputFiles("#file", makeGame(2));
  await page.keyboard.press("F8");
  await page.waitForFunction(() => document.querySelector("#rom-name").textContent === "Game 2.nes" &&
    document.querySelector("#state").dataset.mode === "playing");
  await page.keyboard.press("F8");
  await says(page, "state-note", "No state saved for this ROM");
  await close();
});

test("a game with a keyboard gets the keys, until the player takes it away", async () => {
  const { open, close } = await profile(browser, host.origin);
  const page = await open("web", makeTypingGame());
  const device = page.locator("#port2"), mode = () => page.locator("#state").getAttribute("data-mode");
  const red = () => page.evaluate(() => document.querySelector("#screen").getContext("2d").getImageData(99, 99, 1, 1).data[1]);
  assert.equal(await device.inputValue(), "3");
  assert.ok(await page.locator("#typing-note").isVisible());
  const up = await red();
  const becomes = async want => {
    for (let i = 0; i < 100 && (await red() === up) !== want; i++) await page.waitForTimeout(20);
    assert.equal(await red() === up, want);
  };
  await page.keyboard.down("a");
  await becomes(false);
  await page.keyboard.up("a");
  await becomes(true);
  // These are keys of the game now, not of the player.
  for (const key of ["p", "F5", "F8", "Control+r"]) await page.keyboard.press(key, { delay: 40 });
  assert.equal(await mode(), "playing");
  assert.equal(await page.locator("#state-note").textContent(), "");
  // A key held while the window loses the focus does not stay down.
  await page.keyboard.down("a");
  await becomes(false);
  await page.locator("#volume").focus();
  await becomes(true);
  await page.keyboard.up("a");
  await device.selectOption("0");
  assert.equal(await page.locator("#typing-note").isVisible(), false);
  await page.keyboard.press("p");
  assert.equal(await mode(), "paused");
  // The next game does not inherit a keyboard.
  await page.keyboard.press("p");
  await device.selectOption("3");
  await page.setInputFiles("#file", makeGame(3));
  await page.waitForFunction(() => document.querySelector("#rom-name").textContent === "Game 3.nes");
  assert.equal(await device.inputValue(), "0");
  await close();
});

test("an arcade game says how to begin and keeps its own controls", async () => {
  const { open, close } = await profile(browser, host.origin);
  const page = await open("web", makeArcadeGame());
  await says(page, "state-note", "Select drops a coin");
  for (const device of ["1", "2", "3"]) {
    await page.locator("#port2").selectOption(device);
    assert.equal(await page.locator("#port2").inputValue(), "0");
  }
  await close();
});

// Serves the built players from one address, the way the public site has the
// current page and every release, and drives them in a real browser.
import assert from "node:assert/strict";
import http from "node:http";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import * as playwright from "playwright";
import { makeGame } from "./game.js";

const here = fileURLToPath(new URL("./", import.meta.url));
export const dist = path.join(here, "../../dist");
// BROWSER is chromium (the default), firefox, webkit, or an installed browser
// that Playwright knows as a channel: msedge, chrome.
export const browserName = process.env.BROWSER || "chromium";
const engine = ["firefox", "webkit"].includes(browserName) ? browserName : "chromium";
export const isChromium = engine === "chromium";

const types = {
  ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8", ".wasm": "application/wasm"
};
// v0.4.0 is the released page and script; the rest it needs has not changed.
const folders = {
  web: [path.join(dist, "web")],
  single: [path.join(dist, "web-single")],
  "v0.4.0": [path.join(here, "v0.4.0"), path.join(dist, "web")]
};

export async function startServer() {
  const server = http.createServer(async (request, response) => {
    const [, site, name = "index.html"] = /^\/([^/?]+)\/([\w.-]+)?/.exec(request.url) ?? [];
    for (const folder of folders[site] ?? []) {
      try {
        const body = await readFile(path.join(folder, name));
        response.setHeader("content-type", types[path.extname(name)] ?? "application/octet-stream");
        response.end(body);
        return;
      } catch { /* Try the next one. */ }
    }
    if (request.url !== "/empty") response.statusCode = 404;
    response.setHeader("content-type", types[".html"]);
    response.end("<!doctype html><title>empty</title>");
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  return { server, origin: "http://127.0.0.1:" + server.address().port };
}

export function launch(options = {}) {
  const channel = isChromium && browserName !== "chromium" ? { channel: browserName } : {};
  return playwright[engine].launch({ ...channel, ...options });
}

// A context is one browser profile: its pages share the stored saves. It fails
// the test if any of them has an uncaught error.
export async function profile(browser, origin, options = {}) {
  const context = await browser.newContext({ locale: "en-GB", ...options });
  context.setDefaultTimeout(30000);
  const errors = [];
  context.on("weberror", error => errors.push(String(error.error())));
  // Autosave looks every second, every four in v0.4.0. Tests are in a hurry, or
  // want none at all.
  await context.addInitScript(() => {
    const real = window.setInterval;
    window.setInterval = (task, time, ...rest) => real(task, time === 1000 || time === 4000 ? window.autosaveEvery ?? 200 : time, ...rest);
    // The player looks for a newer save whenever its window gets the focus, and
    // some browsers hand that around between the pages of a test. Only the focus
    // a test announces itself counts.
    window.addEventListener("focus", e => { if (e.isTrusted && e.target === window) e.stopImmediatePropagation(); }, true);
  });

  async function open(site = "web", file = makeGame()) {
    const page = await context.newPage();
    await page.goto(site.includes(":") ? site : origin + "/" + site + "/index.html");
    if (file) await openGame(page, file);
    return page;
  }
  // Read past the players, straight from the database.
  let reader;
  async function records(store = "sram") {
    if (!reader) {
      reader = await context.newPage();
      await reader.goto(origin + "/empty");
    }
    return reader.evaluate(name => new Promise((resolve, reject) => {
        const request = indexedDB.open("claude-nes");
        request.onerror = () => reject(request.error);
        request.onsuccess = () => {
          const db = request.result;
          if (!db.objectStoreNames.contains(name)) { db.close(); resolve({ version: db.version, copies: [] }); return; }
          const from = db.transaction(name).objectStore(name), keys = from.getAllKeys(), values = from.getAll();
          values.onsuccess = () => {
            const rows = keys.result.map((key, i) => ({ key, value: values.result[i] }));
            const main = rows.filter(row => typeof row.key === "number").map(({ value }) => [...value.slice(0, 2)]);
            const copies = rows.filter(row => row.key.length === 3)
              .map(({ value: { bytes, why, open } }) => ({ bytes: [...bytes.slice(0, 2)], why, open }));
            db.close();
            resolve({ version: db.version, main: main[0], all: main, copies });
          };
        };
      }), store);
  }
  const saved = async (...bytes) => {
    let now;
    for (let i = 0; i < 150; i++) {
      now = (await records()).main;
      if (String(now) === String(bytes)) return;
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    assert.deepEqual(now, bytes, "the main save");
  };
  async function close() {
    await context.close();
    assert.deepEqual(errors, [], "uncaught errors in the page");
  }
  return { context, open, records, saved, close, errors };
}

// Whether this browser can do something here, without the player: a test must
// not take a fault of the player's for one of the browser. Chromium has to be
// able to, so that at least one browser really runs the test.
async function can(context, origin, attempt) {
  const page = await context.newPage();
  await page.goto(origin + "/empty");
  await page.evaluate(attempt => {
    document.body.innerHTML = "<button>Try</button>";
    document.querySelector("button").onclick = () => { window.outcome = eval(attempt)().then(() => true, () => false); };
  }, String(attempt));
  await page.locator("button").click();
  const able = await page.evaluate(() => Promise.race([window.outcome, new Promise(done => setTimeout(done, 5000, false))]));
  await page.close();
  assert.ok(able || !isChromium, "Chromium can do this");
  return able;
}
export const canFullscreen = (context, origin) => can(context, origin, async () => {
  await document.body.requestFullscreen();
  if (!document.fullscreenElement) throw Error("No");
});
export const canPlaySound = (context, origin) => can(context, origin, async () => {
  const sound = new AudioContext();
  await sound.audioWorklet.addModule(URL.createObjectURL(new Blob([""], { type: "text/javascript" })));
  const tone = new OscillatorNode(sound);
  tone.connect(sound.destination);
  tone.start();
  await sound.resume();
  while (!sound.currentTime) await new Promise(done => setTimeout(done, 20));
});

export async function ready(page) {
  await page.waitForFunction(() => !document.querySelector("#open").disabled);
}
export async function openGame(page, file = makeGame()) {
  await ready(page);
  await page.setInputFiles("#file", file);
  await page.waitForFunction(name => document.querySelector("#rom-name").textContent === name &&
    document.querySelector("#state").dataset.mode === "playing", file.name);
  await page.locator("#screen").focus();
  // The first key starts the sound. Where there is none, as in WebKit here, a
  // note appears and moves the buttons below it; let that be over.
  await page.keyboard.press("F2");
  if (engine === "webkit") await page.waitForTimeout(600);
  if (!/^(Game|Typing)/.test(file.name)) return;
  // Grey before the first frame and in Typing's first one, then dark until the
  // game sets its colour.
  const waiting = ([r, g, b]) => r + g + b < 110 || r === g && g === b && r < 100;
  for (let tries = 0; waiting(await pixel(page)); tries++) {
    assert.ok(tries < 500, "the game doesn't start");
    await page.waitForTimeout(20);
  }
}

const pixel = page => page.evaluate(() => [...document.querySelector("#screen").getContext("2d").getImageData(99, 99, 1, 1).data].slice(0, 3));
const colour = async page => (await pixel(page)).join();
const keys = { A: "KeyX", B: "KeyZ" };
// Presses a button of the test game until the screen shows it. The page lets go
// of all keys when its window loses the focus, and tests running side by side
// take it from each other, so a press may need another try. Installed browsers
// slow down pages that are not in front.
export async function press(page, button, times = 1) {
  await page.bringToFront();
  for (let i = 0; i < times; i++) {
    const before = await colour(page);
    for (let tries = 0; await colour(page) === before; tries++) {
      assert.ok(tries < 20, "the game doesn't react");
      await page.locator("#screen").focus();
      await page.keyboard.down(keys[button]);
      for (let wait = 0; wait < 30 && await colour(page) === before; wait++) await page.waitForTimeout(10);
      await page.keyboard.up(keys[button]);
      await page.waitForTimeout(60); // At least one frame without the button.
    }
  }
}

// What the page has in its battery RAM: its own export button knows.
export async function exported(page, button = page.locator("#export-battery")) {
  const [download] = await Promise.all([page.waitForEvent("download"), button.click()]);
  const bytes = await readFile(await download.path());
  return { name: download.suggestedFilename(), bytes: [...bytes.subarray(0, 2)], all: bytes };
}
export const inGame = async page => (await exported(page)).bytes;

// The rows of "Earlier saves" as the player reads them.
export const list = page => page.locator("#earlier-list li:visible");
export const button = (row, name) => row.getByRole("button", { name });
export async function answer(page, yes) {
  await page.locator("#question").waitFor({ state: "visible" });
  await page.locator(yes ? "#question-yes" : "#question-no").click();
}
export async function says(page, id, text) {
  try {
    await page.waitForFunction(([id, text]) => document.getElementById(id).textContent.includes(text), [id, text]);
  } catch (e) {
    // What does it say instead, and what else is going on?
    const now = await page.evaluate(() => {
      const texts = Object.fromEntries(["state", "state-note", "save-note", "transfer-note", "error-text", "question-text"]
        .map(id => [id, document.getElementById(id).textContent]));
      const { open, returnValue } = document.getElementById("question");
      return { ...texts, asking: open, answered: returnValue, waiting: document.getElementById("open").disabled, focus: document.activeElement?.id };
    }).catch(String);
    throw Error("#" + id + " doesn't say “" + text + "” but " + JSON.stringify(now), { cause: e });
  }
}

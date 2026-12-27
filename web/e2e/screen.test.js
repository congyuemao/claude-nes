// The picture and the touch buttons over it, in fullscreen on screens of all shapes.
import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { startServer, launch, profile, ready, press, inGame, canFullscreen, browserName, isChromium } from "./setup.js";

let browser, host;
before(async () => { [browser, host] = await Promise.all([launch(), startServer()]); });
after(async () => { await browser?.close(); host?.server.close(); });

const measure = page => page.evaluate(() => {
  const box = id => {
    const { left, top, right, bottom, width, height } = document.getElementById(id).getBoundingClientRect();
    return { left, top, right, bottom, width, height };
  };
  return {
    screen: box("screen"), glass: box("glass"), buttons: ["dpad", "ab", "touch-system"].map(box), width: innerWidth, height: innerHeight
  };
});
const apart = (a, b) => a.right <= b.left + 1 || b.right <= a.left + 1 || a.bottom <= b.top + 1 || b.bottom <= a.top + 1;
const frames = (page, count) => page.evaluate(async count => {
  while (count--) await new Promise(done => requestAnimationFrame(done));
}, count);

// On both sides of the page's 760 pixels, a small and a large phone, a tablet.
// Fullscreen in Firefox is as large as the computer's screen, whatever the test
// says about it, so there it is one size.
const firefox = browserName === "firefox";
const sizes = [[844, 390], [760, 390], [761, 390], [932, 430], [667, 375], [390, 844], [1024, 768]].slice(0, firefox ? 1 : 7);
for (const [width, height] of sizes) {
  test(`fullscreen at ${width} × ${height} shows the whole picture, turned as well`, async t => {
    const { context, open, close } = await profile(browser, host.origin,
      { viewport: { width, height }, deviceScaleFactor: 3, hasTouch: true, ...isChromium && { isMobile: true } });
    const page = await open();
    const touch = await page.locator("#touch").isVisible();
    if (isChromium) assert.ok(touch, "a phone has touch buttons");
    const enter = async () => {
      await page.locator("#full").click();
      return page.waitForFunction(() => document.fullscreenElement, null, { timeout: 5000 }).then(() => true, () => false);
    };
    const leave = async () => {
      await page.evaluate(() => document.exitFullscreen());
      await page.waitForFunction(() => !document.fullscreenElement);
    };
    if (!await canFullscreen(context, host.origin)) { t.skip("no fullscreen in this browser"); await close(); return; }
    await page.bringToFront();
    assert.ok(await enter(), "the button does nothing");
    for (const turned of firefox ? [false] : [false, true]) {
      let [w, h] = turned ? [height, width] : [width, height];
      // A phone is turned without leaving fullscreen. Only Chromium can act that.
      if (turned && isChromium) {
        const phone = await context.newCDPSession(page);
        await phone.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 3, mobile: true });
      } else if (turned) {
        await leave();
        await page.setViewportSize({ width: w, height: h });
        assert.ok(await enter());
      }
      if (firefox) {
        await page.waitForTimeout(500);
        [w, h] = await page.evaluate(() => [innerWidth, innerHeight]);
      } else await page.waitForFunction(([w, h]) => innerWidth === w && innerHeight === h, [w, h]);
      for (const aspect of [false, true]) for (const ntsc of [false, true]) {
        // The switches are out of sight now.
        await page.evaluate(([aspect, ntsc]) => {
          for (const [id, on] of [["ntsc", ntsc], ["aspect", aspect]]) {
            const box = document.getElementById(id);
            if (box.checked !== on) box.click();
          }
        }, [aspect, ntsc]);
        await frames(page, 2);
        const now = await measure(page), { screen, glass, buttons } = now, about = JSON.stringify({ aspect, ntsc, ...now });
        for (const box of [screen, glass, ...touch ? buttons : []]) {
          assert.ok(box.left >= -.5 && box.top >= -.5 && box.right <= w + .5 && box.bottom <= h + .5, about);
        }
        const wide = aspect ? 2048 / 7 : 256;
        assert.ok(Math.abs(screen.width / screen.height - wide / 240) < .01, about);
        const scale = screen.height / 240;
        assert.ok(Math.abs(scale * 3 - Math.round(scale * 3)) < .02, "uneven pixels: " + about);
        if (touch && w > h) for (const box of buttons) assert.ok(apart(screen, box), about);
        else assert.ok(scale > Math.min(w / wide, h / 240) - 1 / 3 - .01, "smaller than it has to be: " + about);
        if (w > h && h > 380) assert.ok(scale > 1.3, "no larger than on the page: " + about);
        for (const [i, box] of buttons.entries()) if (touch) for (const other of buttons.slice(i + 1)) assert.ok(apart(box, other), about);
      }
    }
    await leave();
    await press(page, "A");
    assert.deepEqual(await inGame(page), [1, 0]);
    await close();
  });
}

test("a game that is opened in fullscreen makes room for the touch buttons it brings", async t => {
  const { context, open, close } = await profile(browser, host.origin,
    { viewport: { width: 1024, height: 768 }, deviceScaleFactor: 2, hasTouch: true, ...isChromium && { isMobile: true } });
  if (!await canFullscreen(context, host.origin)) t.skip("no fullscreen in this browser");
  else {
    const page = await open("web", null);
    await ready(page);
    await page.locator("#full").click();
    await page.waitForFunction(() => document.fullscreenElement, null, { timeout: 5000 });
    await page.locator("#builtin").click();
    await page.waitForFunction(() => document.querySelector("#state").dataset.mode === "playing");
    await frames(page, 3);
    const { screen, buttons } = await measure(page);
    assert.ok(screen.height > 240);
    if (await page.locator("#touch").isVisible()) for (const box of buttons) assert.ok(apart(screen, box), JSON.stringify({ screen, box }));
  }
  await close();
});

test("a tap on the touch buttons that is over between two frames reaches the game", async () => {
  const { open, close } = await profile(browser, host.origin,
    { viewport: { width: 390, height: 844 }, hasTouch: true, ...isChromium && { isMobile: true } });
  const page = await open();
  const colour = () => page.evaluate(() => [...document.querySelector("#screen").getContext("2d").getImageData(99, 99, 1, 1).data].join());
  // Down and up in one go, as after a frame that took long.
  const tap = async (id, at) => {
    const before = await colour();
    await page.evaluate(([id, at]) => {
      const zone = document.getElementById(id), { left, top, width, height } = zone.getBoundingClientRect();
      zone.setPointerCapture = () => {};
      for (const type of ["pointerdown", "pointerup", "lostpointercapture"]) {
        zone.dispatchEvent(new PointerEvent(type, {
          pointerId: 77, pointerType: "touch", isPrimary: true, bubbles: true, cancelable: true,
          clientX: left + width * at, clientY: top + height / 2, buttons: type === "pointerdown" ? 1 : 0
        }));
      }
    }, [id, at]);
    for (let wait = 0; wait < 200 && await colour() === before; wait++) await page.waitForTimeout(20);
    await frames(page, 8); // The game has to see the button up again, however slow this is.
  };
  for (let times = 1; times <= 5; times++) await tap("ab", .9);
  await tap("ab", .1);
  assert.deepEqual(await inGame(page), [5, 1]);
  await close();
});

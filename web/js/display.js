import { $ } from "./ui.js";

export function createDisplay(player) {
  const screen = $("screen");
  const glass = $("glass");
  const gfx = screen.getContext("2d", { alpha: false });
  // A picture of our own, into which each one is copied. It must not look into
  // the core's memory itself: that moves when it grows, at any time, and in
  // WebKit a picture left behind can't even be asked whether it still is there.
  let image;

  // In fullscreen the touch buttons lie over the glass, in its lower corners.
  // When it is wide, the picture stays clear of them.
  function roomBeside() {
    const box = glass.getBoundingClientRect(), pad = $("dpad").getBoundingClientRect(), ab = $("ab").getBoundingClientRect();
    if (!document.fullscreenElement || !pad.width || box.width < box.height) return box.width;
    return box.width - 2 * Math.max(pad.right - box.left, box.right - ab.left);
  }
  function fitScreen() {
    const width = 256 * ($("aspect").checked ? 8 / 7 : 1);
    const fit = Math.min(roomBeside() / width, glass.clientHeight / 240);
    // Pixels of the same size need a whole number of the screen's own, and a
    // phone has two or three of those to each one of the page.
    const dots = window.devicePixelRatio || 1;
    const scale = fit >= 1 ? Math.max(Math.floor(fit), Math.floor(fit * dots) / dots) : fit;
    screen.style.width = (width * scale).toFixed(3) + "px";
    screen.style.height = (240 * scale).toFixed(3) + "px";
  }
  // The touch buttons come with the first game, maybe in fullscreen already.
  const sizes = new ResizeObserver(fitScreen);
  sizes.observe(glass);
  sizes.observe($("touch"));
  let aspectPreference;
  $("aspect").onchange = () => {
    aspectPreference = $("aspect").checked;
    fitScreen();
  };

  const ntsc = $("ntsc");
  try { ntsc.checked = localStorage.getItem("nes.ntsc") === "1"; } catch {}
  function applyFilter() {
    const { wasm, game } = player;
    if (!wasm || player.stopped) return;
    wasm.set_ntsc(ntsc.checked);
    screen.width = wasm.frame_width();
    screen.style.imageRendering = ntsc.checked ? "auto" : "";
    $("aspect").checked = aspectPreference ?? ntsc.checked;
    $("resolution").textContent = screen.width + " × " + screen.height;
    image = null;
    fitScreen();
    if (game) render();
  }
  ntsc.onchange = () => {
    try { localStorage.setItem("nes.ntsc", ntsc.checked ? "1" : "0"); } catch {}
    applyFilter();
  };

  function render() {
    const { wasm } = player;
    const { width, height } = screen;
    image ??= new ImageData(width, height);
    image.data.set(new Uint8ClampedArray(wasm.memory.buffer, wasm.frame_ptr(), width * height * 4));
    gfx.putImageData(image, 0, 0);
  }

  return { applyFilter, render };
}

import { $ } from "./ui.js";

export function createDisplay(player) {
  const screen = $("screen");
  const glass = $("glass");
  const gfx = screen.getContext("2d", { alpha: false });
  let image;

  function fitScreen() {
    const width = 256 * ($("aspect").checked ? 8 / 7 : 1);
    const fit = Math.min(glass.clientWidth / width, glass.clientHeight / 240);
    const scale = fit >= 1 ? Math.floor(fit) : fit;
    screen.style.width = Math.round(width * scale) + "px";
    screen.style.height = Math.round(240 * scale) + "px";
  }
  new ResizeObserver(fitScreen).observe(glass);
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
    const ptr = wasm.frame_ptr();
    if (!image || image.data.buffer !== wasm.memory.buffer || image.data.byteOffset !== ptr) {
      const { width, height } = screen;
      image = new ImageData(new Uint8ClampedArray(wasm.memory.buffer, ptr, width * height * 4), width, height);
    }
    gfx.putImageData(image, 0, 0);
  }

  return { applyFilter, render };
}

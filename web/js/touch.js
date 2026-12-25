import { $ } from "./ui.js";
import { createPresses } from "./presses.js";

export function createTouch() {
  const touches = createPresses();
  // Touch pad. Each finger owns the zone it first touched and may slide. The
  // D-pad reads the direction from its center (straight directions get 60°
  // each, the corners between them give diagonals); the A/B zone reads which
  // button is under the finger, and the gap between them presses both.
  const touchZones = {
    dpad(e, rect) {
      const dx = e.clientX - (rect.left + rect.width / 2), dy = e.clientY - (rect.top + rect.height / 2);
      if (Math.hypot(dx, dy) < rect.width * 0.12) return 0;
      const angle = Math.atan2(dy, dx) * 180 / Math.PI; // 0 = right, 90 = down
      const near = to => Math.abs(((angle - to) % 360 + 540) % 360 - 180) <= 30;
      if (near(0)) return 128;
      if (near(90)) return 32;
      if (near(180)) return 64;
      if (near(270)) return 16;
      return (dx > 0 ? 128 : 64) | (dy > 0 ? 32 : 16);
    },
    ab(e, rect) {
      const x = (e.clientX - rect.left) / rect.width;
      return x < 0.4 ? 2 : x > 0.6 ? 1 : 3;
    }
  };
  function showTouch() {
    const bits = touches.held();
    for (const el of $("touch").querySelectorAll("[data-bit]")) el.classList.toggle("held", (bits & Number(el.dataset.bit)) !== 0);
  }
  function touchZone(zone, read) {
    const update = e => {
      touches.press(e.pointerId, read(e, zone.getBoundingClientRect()));
      showTouch();
    };
    zone.addEventListener("pointerdown", e => {
      e.preventDefault();
      zone.setPointerCapture(e.pointerId);
      update(e);
    });
    zone.addEventListener("pointermove", e => { if (zone.hasPointerCapture(e.pointerId)) update(e); });
    zone.addEventListener("pointercancel", e => {
      touches.cancel(e.pointerId);
      showTouch();
    });
    zone.addEventListener("lostpointercapture", e => {
      touches.release(e.pointerId);
      showTouch();
    });
  }
  for (const [id, read] of Object.entries(touchZones)) touchZone($(id), read);
  for (const button of $("touch").querySelectorAll("button")) touchZone(button, () => Number(button.dataset.bit));

  return {
    touches,
    clear() { touches.clear(); showTouch(); }
  };
}

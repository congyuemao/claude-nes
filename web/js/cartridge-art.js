import { $ } from "./ui.js";

// A native-resolution cartridge with a printed sunset label on the idle monitor.
export function drawCartridge() {
  const c = $("cartridge-art").getContext("2d");
  const rect = (color, x, y, w, h) => { c.fillStyle = color; c.fillRect(x, y, w, h); };
  rect("#0b100b", 9, 49, 46, 2);
  rect("#111911", 5, 48, 54, 1);
  rect("#4a5840", 13, 5, 39, 40);
  rect("#68785a", 12, 4, 39, 40);
  rect("#b3c2a1", 10, 3, 39, 40);
  rect("#d5dfc8", 11, 2, 37, 1);
  rect("#d5dfc8", 10, 4, 1, 38);
  rect("#818f72", 47, 3, 2, 40);
  rect("#96a487", 12, 42, 35, 2);
  for (let y = 5; y < 22; y += 3) {
    rect("#69765d", 12, y, 9, 1);
    rect("#ced8c3", 12, y + 1, 9, 1);
  }
  rect("#68765b", 24, 3, 19, 24);
  rect("#263623", 25, 3, 17, 23);
  rect("#455d36", 26, 4, 15, 17);
  rect("#c3ef83", 34, 6, 5, 5);
  rect("#c3ef83", 33, 7, 7, 3);
  for (let x = 0; x < 15; x++) {
    const ridge = Math.min(6 + Math.abs(x - 4), 8 + Math.abs(x - 11));
    rect("#778f54", 26 + x, 4 + ridge, 1, 17 - ridge);
    const near = Math.min(12 + Math.abs(x - 1), 9 + Math.abs(x - 10));
    rect("#30442d", 26 + x, 4 + near, 1, 17 - near);
  }
  rect("#c8e8a0", 27, 22, 8, 1);
  rect("#86a367", 27, 24, 5, 1);
  rect("#7b896c", 13, 32, 31, 1);
  rect("#cbd6bb", 13, 33, 31, 1);
  for (let x = 0; x < 3; x++) rect("#738266", 26 + x, 36 + x, 5 - 2 * x, 1);
  rect("#4b5942", 16, 43, 28, 2);
  rect("#212c1d", 18, 44, 24, 2);
  for (let x = 19; x < 42; x += 2) rect("#a29c64", x, 44, 1, 1);
}

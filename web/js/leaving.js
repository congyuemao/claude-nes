// The last seconds before a page goes away. A write that looks first needs an
// answer from the database, and a page that is being closed may not live to
// hear it. So it leaves word of its progress in two places, each in one go, and
// the next start of the game takes it from there (battery.js). Two, because no
// browser is sure to keep both. Measured with writes made while leaving:
//
//                         Chromium, Edge     Firefox           WebKit
//   closing the tab       both               the database      localStorage
//   going to a page       localStorage       both              localStorage
//
// In Firefox the database has to come first, because a page that is being closed
// does not get past its write to localStorage. Even then a busy page can lose
// it (about one in three), so main.js also saves at signs of leaving.
//
// A page that is hidden, comes back and is hidden again leaves word more than
// once in the same place, while the writes of the first time may still be under
// way. So every word has a `time`, later than that of the one before, and
// whoever clears it away says up to which one.
const prefix = crc => "claude-nes.left." + crc + ".";

export function behindId(key) {
  return key.slice(1).join(".");
}

function pack(bytes) {
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x2000) text += String.fromCharCode(...bytes.subarray(i, i + 0x2000));
  return btoa(text);
}

function unpack(text) {
  return Uint8Array.from(atob(text), c => c.charCodeAt(0));
}

export function leaveBehind(crc, id, { bytes, bases, ...rest }) {
  try {
    localStorage.setItem(prefix(crc) + id, JSON.stringify({ ...rest, bytes: pack(bytes), bases: bases.map(pack) }));
  } catch { /* No room, or no storage here at all. */ }
}

export function clearBehind(crc, id, time) {
  try {
    const name = prefix(crc) + id, word = localStorage.getItem(name);
    if (word !== null && !(timeIn(word) > time)) localStorage.removeItem(name);
  } catch { /* No storage. */ }
}

function timeIn(word) {
  try { return JSON.parse(word).time; } catch { /* Cut short: of no use to anyone. */ }
}

export function readBehind(crc) {
  const found = [];
  let names = [];
  try { names = Object.keys(localStorage).filter(name => name.startsWith(prefix(crc))); } catch { /* No storage. */ }
  for (const name of names) {
    try {
      const { bytes, bases, ...rest } = JSON.parse(localStorage.getItem(name));
      found.push({ ...rest, id: name.slice(prefix(crc).length), bytes: unpack(bytes), bases: bases.map(unpack) });
    } catch { /* Cut short or not ours. */ }
  }
  return found;
}

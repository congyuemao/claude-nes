// The records of a game. In both stores the main one is at the game's checksum,
// as plain bytes: every released player reads and writes it there, and none of
// them ever lists keys. So the others can live beside it, where one transaction
// covers them all, at keys that only this code looks for:
//
//   crc                     the save (in "sram") or the quick state ("states")
//   [crc]                   only in "sram": the save this code last knew of. If
//                           the main one is different, a released player, which
//                           overwrites without looking, has been there since
//   [crc, "turn"]           only in "sram": a random number, another one after
//                           every time the player decided between saves
//   [crc, other]            only in "sram": { seen }, the save of the same disk in
//                           another kind of file as this one last saw it
//   [crc, created, random]  a copy: { bytes, time, why, open, … }
//
// `open` marks the progress of a page that is still open. What a page left
// behind on its way out (leaving.js) has three more: the `bases` it can follow,
// the `turn` it knew, and `instead`, which names what it took over from others.

export function same(a, b) {
  if (!(a instanceof Uint8Array && b instanceof Uint8Array) || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

export function copyKey(crc) {
  return [crc, Date.now(), Math.random()];
}

export function turnKey(crc) {
  return [crc, "turn"];
}

// `then` runs inside the transaction.
export function readCopies(store, crc, then) {
  const range = IDBKeyRange.bound([crc], [crc, []], true);
  const keys = store.getAllKeys(range), values = store.getAll(range);
  values.onsuccess = () => then(keys.result.map((key, i) => ({ ...values.result[i], key }))
    .filter(copy => copy.bytes instanceof Uint8Array));
}

// The only record of somebody's progress: not to be merged with another or
// cleared away. A page that crashed never says goodbye, so its claim runs out
// after a month.
function claimed(copy) {
  return copy.bases || copy.open && Date.now() - copy.time < 30 * 864e5;
}

// Adds `entries` to the `copies` just read in this transaction and lets the
// oldest go, but not the one that holds the same as `spare`. F8 is pressed
// often, so saves replaced by loading a state get only half of the places.
// Returns how many there were not before.
export function addCopies(store, crc, copies, entries, spare) {
  const settled = copies.filter(copy => !claimed(copy)).map(copy => ({ ...copy, stays: same(copy.bytes, spare) }));
  // New ones are the newest, even if the clock has been put back.
  let next = settled.reduce((time, copy) => Math.max(time, copy.time + 1), Date.now()), found = 0;
  for (const { bytes, why, time = next++ } of entries) {
    const twin = settled.findIndex(copy => same(copy.bytes, bytes));
    if (twin >= 0) {
      if (settled[twin].time >= time) continue;
      store.delete(settled.splice(twin, 1)[0].key);
    } else found++;
    const key = copyKey(crc);
    store.put({ bytes, time, why }, key);
    settled.push({ bytes, time, why, key, stays: true });
  }
  const places = store.name === "states" ? 5 : 10;
  let taken = 0, loads = 0;
  settled.sort((a, b) => b.stays - a.stays || b.time - a.time);
  for (const { key, why, stays } of settled) {
    if (!stays && (taken >= places || why === "state" && loads >= places / 2)) store.delete(key);
    else {
      taken++;
      if (why === "state") loads++;
    }
  }
  return found;
}

export function keepCopies(store, crc, entries, spare) {
  readCopies(store, crc, copies => addCopies(store, crc, copies, entries, spare));
}

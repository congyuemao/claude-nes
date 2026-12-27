import { createTransactions } from "./storage.js";
import { same, copyKey, turnKey, readCopies, addCopies, keepCopies } from "./copies.js";
import { leaveBehind, readBehind, clearBehind, behindId } from "./leaving.js";
import { withBytes } from "./wasm.js";

const failed = "Couldn’t save in this browser. Export the in-game save before leaving. " +
  "(浏览器无法保存，离开前请导出游戏内存档。)";
const misfit = "Stored save doesn’t fit. Export the in-game save to keep new progress. " +
  "(原存档不匹配，请导出游戏内存档保留新进度。)";
const beside = "Another page saved this game. This page’s progress is kept beside it. " +
  "(另一个页面也存了这个游戏，本页的进度已另外保存。)";
const besideFailed = "Another page saved this game, and this browser couldn’t keep this page’s progress as well. " +
  "Export the in-game save before leaving. (另一个页面也存了这个游戏，浏览器没能另外保存本页的进度，离开前请导出游戏内存档。)";

export function batteryRam(wasm) {
  return new Uint8Array(wasm.memory.buffer, wasm.sram_ptr(), wasm.sram_len());
}

// Keeps the battery RAM of the running game in the browser. Several pages can
// have the same game open, so a page never writes over a save it doesn't know:
// it stands beside that one, with its own progress in a record of its own,
// until the player says which of the two to go on with. Whatever such a choice,
// an import or a loaded state takes the place of is kept as a copy, in the same
// transaction (see copies.js for the records).
//
// On `player.game`:
//   stored           the battery RAM as last loaded or stored: this much is safe
//   bases            what the main record can hold without another page having
//                    been there: as last read or written, then this page's
//                    writes under way, which may or may not come to pass
//   turn             the player's last decision between saves that this page
//                    knows of. A decision can bring back bytes that were there
//                    before, so `bases` alone would not show it
//   queued, pending  the latest write under way and its outcome
//   unsafe           the latest write failed: try again even without a change
//   adopted          { words, keys } of what closed pages left, while this page
//                    has loaded it but could not store it yet as the main save.
//                    `words` has the time of each by its id: such a page can be
//                    alive after all and leave something newer in the same place
//   act, aside       why the RAM is to replace the save whatever that is, as
//                    long as this could not be stored, and the key of the
//                    record that a page leaves of it
//   beside, own      the main record is another page's; this page's progress is
//                    in the record at `own`
//   left             what this page has left behind and not taken back yet: the
//                    key and time of each by its id. Whatever it stores as the
//                    main save later on stands for all of that. So does a later
//                    word for those that were `progress` like itself, and not
//                    about a replacement
//   told             the player has been asked which one to go on with
//   misfit           the main record can't be loaded by this game
//   swap, before     a replacement under way, and the RAM it began with
//   rescued          this page's progress, if the core's RAM is not that any more
//   seen, turns      the RAM at the last autosave, and how many found it changed
//   time             of the last record this page made. A record has the time at
//                    which its bytes were read, not that of its transaction, so
//                    that the later of two is the one with more progress
//
// `page.conflict(on)` shows or hides the choice between two saves,
// `page.changed()` says that there are other copies now.
export function createBattery(player, storage, notice, ask, page = {}) {
  const transact = createTransactions(storage);
  const { conflict = () => {}, changed = () => {} } = page;
  // A core that crashed while loading may have left another save in its RAM.
  const ram = () => player.game?.rescued ?? batteryRam(player.wasm);

  async function restore() {
    const { wasm, game } = player;
    notice("");
    game.bases = [];
    if (!wasm.sram_len()) return;
    try {
      const { stored, main = stored, found, turn, adopted } = await start(game);
      game.turn = turn;
      // An empty record says nothing. Players up to v0.3.0 stored less for some
      // boards, always from the start. A longer save would lose its end, so
      // leave that one alone.
      if (main !== undefined && main.length !== 0 && (!(main instanceof Uint8Array) ||
          main.length > wasm.sram_len() || withBytes(wasm, main, wasm.sram_load) === 1)) {
        game.misfit = true;
        notice(misfit);
        return;
      }
      if (stored !== undefined) game.bases.push(stored);
      // The next autosave tries again, and says so if it can't either.
      game.unsafe = !!adopted;
      game.adopted = adopted;
      if (found) {
        notice("There is other progress in this game: see “Earlier saves” below. " +
          "(这个游戏还有另一份进度，在下面的“之前的存档”里。)");
      }
    } catch {
      notice("Battery storage unavailable. Export the in-game save. (无法访问存档，请导出游戏内存档。)");
    } finally {
      game.stored = batteryRam(wasm).slice();
    }
  }

  // Resolves to the save to begin with and what the main record holds, which is
  // something else only if the one could not be written over the other.
  async function start({ crc, twin }) {
    const words = readBehind(crc), out = {};
    const twins = twin ? readBehind(twin) : [], other = {};
    try {
      await transact("sram", tx => {
        const store = tx.objectStore("sram"), own = () => settle(store, crc, twin, words, out);
        // First what closed pages left of the same disk in its other file: that
        // is part of the save there, which this one looks at.
        if (twin) settle(store, twin, 0, twins, other, own);
        else own();
      }, "readwrite", out);
      for (const { id, time } of words) clearBehind(crc, id, time);
      for (const { id, time } of twins) clearBehind(twin, id, time);
      return { stored: out.main, turn: out.turn, found: out.found };
    } catch {
      // There may be no room to tidy up. What a closed page left still counts.
      if (out.adopted?.taken) return { ...out, found: 0 };
      const stored = await storage.idbGet("sram", crc), empty = stored === undefined && twin;
      return {
        stored, main: !empty ? stored : other.adopted?.taken ? other.main : await storage.idbGet("sram", twin),
        turn: await storage.idbGet("sram", turnKey(crc))
      };
    }
  }

  // Can this page's progress have come from these bytes? For a write that means
  // `progress`, the bytes it was asked for: what the game reached after that is
  // in `bases` as well by the time the database answers, and is no reason to
  // think that an equal save of another page's came before.
  const has = (game, bytes, progress) => {
    const at = progress ? game.bases.indexOf(progress) : -1;
    return same(bytes, game.stored) || (at < 0 ? game.bases : game.bases.slice(0, at + 1)).some(base => same(bytes, base));
  };
  // The same, unless the player has decided something since, in another page.
  const knows = (game, turn, progress) => bytes => turn === game.turn && has(game, bytes, progress);
  // A released player has overwritten the last save this code knew of, and this
  // page doesn't have it either.
  const lost = (last, now, known) => last !== undefined && !same(last, now) && !known(last);

  // Tells which of two records of the same page is the later one.
  function timeOf(game) {
    return game.time = Math.max(Date.now(), (game.time ?? 0) + 1);
  }

  // What to know about a write: `own` is the page's own record and `time` the
  // moment as of when it was asked for. What the page leaves behind after that
  // is newer, and comes after this transaction.
  function outcome(game) {
    return { own: game.own, time: timeOf(game), left: [...game.left ?? []] };
  }

  // The main record has this page's progress, or needs none of it.
  function dropLeft(store, out) {
    if (out.own) store.delete(out.own);
    for (const [, { key }] of out.left) store.delete(key);
  }

  function forgetLeft(game, id, time) {
    clearBehind(game.crc, id, time);
    if (game.left?.get(id)?.time <= time) game.left.delete(id);
  }

  function standBeside(store, out, game, bytes) {
    out.beside = true;
    out.own = game.own ??= copyKey(game.crc);
    store.put({ bytes, time: out.time, why: "page", open: true }, out.own);
  }

  // The records of closed pages that this one has taken over, for `setMain`. To
  // be called before whatever that waits for.
  function readAdopted(store, game) {
    return (game.adopted?.keys ?? []).map(key => ({ key, time: game.adopted.words[behindId(key)], now: store.get(key) }));
  }

  function setMain(store, out, game, bytes, adopted) {
    dropLeft(store, out);
    for (const { key, time, now } of adopted) if (!(now.result?.time > time)) store.delete(key);
    store.put(bytes, [game.crc]);
    store.put(bytes, game.crc);
    out.main = bytes;
    out.wrote = true;
  }

  // An autosave. An idle one has nothing to write and only looks.
  function save(tx, out, game, bytes, idle) {
    const store = tx.objectStore("sram"), main = store.get(game.crc), adopted = readAdopted(store, game);
    const turn = store.get(turnKey(game.crc)), last = store.get([game.crc]);
    last.onsuccess = () => {
      const now = main.result, known = knows(game, turn.result, bytes);
      // A page that has nothing else goes along with a decision made in another
      // one, but not if the game has saved again since this transaction began.
      out.turn = now === undefined || same(ram(), bytes) ? turn.result : game.turn;
      if (now !== undefined && !known(now) && !same(now, bytes) && !(idle && has(game, now, bytes))) {
        try { standBeside(store, out, game, bytes); }
        catch (e) { out.error = e; }
      } else if (idle) {
        dropLeft(store, out);
        out.main = now;
      } else {
        setMain(store, out, game, bytes, adopted);
        if (lost(last.result, now, known)) {
          keepCopies(store, game.crc, [{ bytes: last.result, why: "old" }]);
          return;
        }
      }
      tx.commit?.(); // Nothing more to come; a page that closes now has saved.
    };
  }

  // The player decided: from `before`, which this page had, to `after`, or
  // without that to the main record. It is read here and not when the player
  // was asked, so a version that arrived meanwhile is kept like any other.
  // Without `before`, the page's progress has been given up already, but what
  // it had in a record of its own is still there to be kept.
  function replace(tx, out, game, before, after, why) {
    const store = tx.objectStore("sram"), main = store.get(game.crc), adopted = readAdopted(store, game);
    const turn = store.get(turnKey(game.crc)), last = store.get([game.crc]);
    readCopies(store, game.crc, copies => {
      const now = main.result, known = knows(game, turn.result, after);
      const quiet = before && !game.beside && !game.unsafe && same(before, game.stored);
      const ours = known(now) || quiet && has(game, now), strange = now !== undefined && !ours;
      const had = before ?? copies.find(copy => copy.key[2] === out.own?.[2])?.bytes;
      const next = after ?? now, replaced = [];
      if (!(next instanceof Uint8Array) || !after && next.length > before.length) {
        out.error = Error("No save to go on with");
        tx.abort();
        return;
      }
      if (why === "state" && strange) {
        // Loading a state is no word about the other page's save.
        if (had) replaced.push({ bytes: had, why });
        standBeside(store, out, game, next);
      } else {
        // Progress that has been given up does not stand for the save under it.
        if (lost(last.result, now, before ? known : () => false)) replaced.push({ bytes: last.result, why: "old" });
        // The player who chooses between two saves has been told that the other
        // one stays, also if by now it is one that this page's came from.
        if (strange || now !== undefined && (!before || why === "choice")) replaced.push({ bytes: now, why });
        // This page's progress comes after the save it knows and stands for
        // both, also if a released player has written over that. Without either
        // it is just the RAM of a game that never saved.
        if (had && (ours || !quiet || has(game, last.result))) replaced.push({ bytes: had, why });
        setMain(store, out, game, next, adopted);
        // From here on nobody's older progress may take this one's place just
        // because it once came from the same bytes.
        store.put(out.turn = Math.random(), turnKey(game.crc));
      }
      const entries = replaced.filter(({ bytes }) => !same(bytes, next));
      addCopies(store, game.crc, copies, entries, next);
      out.kept = entries.length;
      tx.commit?.();
    });
  }

  // After a write: is the main record this page's, or another's? The question
  // promises that both are kept, so it has to wait until that is true.
  function stand(game, out, safe) {
    const news = !!game.beside !== !!out.beside;
    game.beside = !!out.beside;
    if (!out.beside) {
      if (out.own) forgetLeft(game, behindId(out.own), out.time);
      for (const [id] of out.left) forgetLeft(game, id, out.time);
      if (out.own === game.own) game.own = null;
      if (out.wrote) {
        for (const [id, time] of Object.entries(game.adopted?.words ?? {})) clearBehind(game.crc, id, time);
        game.adopted = null;
      }
    }
    if (game !== player.game) return;
    if (game.told ? !game.beside : game.beside && safe && !game.misfit) {
      game.told = game.beside;
      conflict(game.told);
    }
    if (news || out.kept) changed();
  }

  function write(look = false) {
    const { game } = player;
    const bytes = ram().slice(), out = outcome(game), { act } = game;
    const idle = look && !act && !game.unsafe && !game.beside && same(bytes, game.stored);
    // This begins at once: the page may be on its way out.
    const written = transact("sram", tx => {
      if (act) replace(tx, out, game, null, bytes, act);
      else save(tx, out, game, bytes, idle);
    });
    game.queued = bytes;
    game.bases.push(bytes);
    game.pending = written.then(() => !out.error, () => false).then(safe => {
      const at = game.bases.indexOf(bytes), later = game.bases.slice(at + 1);
      if (act && out.beside) game.bases = later;
      else if (!safe || out.beside) game.bases.splice(at, 1);
      else game.bases = out.main === undefined ? later : [out.main, ...later];
      if (game.queued === bytes) {
        game.queued = game.pending = null;
        game.unsafe = !safe && !(idle && !out.beside);
      }
      if (safe) {
        game.stored = bytes;
        if (!out.beside) {
          game.misfit = false;
          game.turn = out.turn;
        }
        if (game.act === act) game.act = null;
      }
      const was = game.beside;
      if (safe || out.beside) stand(game, out, safe);
      if (game === player.game) {
        if (out.beside) notice(!safe ? besideFailed : game.misfit ? misfit : beside);
        else if (!safe && !idle) notice(failed);
        else if (safe && (was || !idle)) notice("In-game save kept in this browser (游戏内存档已保存在浏览器)");
      }
      return !out.beside && (safe || idle);
    });
    return game.pending;
  }

  // Resolves to true once the progress of the running game is its main save.
  // `act` says that the player wants the RAM to be the save, whatever that is.
  async function persist(act) {
    const { game } = player;
    if (!game?.stored) return true;
    if (game.swap) return game.swap;
    if (act) game.act = act;
    const unchanged = same(ram(), game.queued ?? game.stored);
    if (!act && unchanged && (game.queued || !game.unsafe && !game.act)) return game.pending ?? !game.beside;
    return write();
  }

  // Once a second. A save is written as soon as the game is done with it. Some
  // games change their RAM all the time; those are saved every four seconds.
  function autosave() {
    const { game } = player;
    if (!game?.stored) return;
    const bytes = ram(), done = same(bytes, game.seen);
    if (!done) game.seen = bytes.slice();
    game.turns = done ? 0 : (game.turns ?? 0) + 1;
    if (done || game.turns % 4 === 0) persist();
  }

  // The player is back at this page. Better to hear now than after an hour of
  // play that another page has saved this game meanwhile.
  async function check() {
    const { game } = player;
    if (game?.stored && !game.swap && !game.queued && !game.misfit) await write(true);
  }

  // The page may be gone before the database answers. So first leave word for
  // the next start (leaving.js), then save as always and take it back.
  function leave(closing = false) {
    const { game } = player;
    if (!game?.stored) return;
    // While a replacement is under way, the RAM is not this page's progress.
    const { swap } = game, bytes = swap ? game.before : ram().slice();
    const news = game.queued || game.unsafe || !same(bytes, game.stored);
    if (!news && (swap || !closing || !game.beside)) return;
    // A save that was put in and not stored yet does not come from what is in
    // this page's own record, so it must not take its place, nor later that of
    // the main one: it could not keep them.
    const own = swap ? copyKey(game.crc) : game.act ? game.aside ??= copyKey(game.crc) : game.own ??= copyKey(game.crc);
    const id = behindId(own), progress = !swap && !game.act, beside = game.beside && progress;
    const instead = { ...game.adopted?.words }, left = game.left ??= new Map();
    if (progress) for (const [other, word] of left) if (word.progress) instead[other] = word.time;
    const word = {
      bytes, time: timeOf(game), why: "page", bases: game.beside || game.act ? [] : [...game.bases],
      turn: game.turn, instead
    };
    left.set(id, { key: own, time: word.time, progress });
    transact("sram", tx => {
      tx.objectStore("sram").put(beside ? { ...word, bases: undefined, open: !closing } : word, own);
      tx.commit?.();
    }).then(() => clearBehind(game.crc, id, word.time), () => {});
    leaveBehind(game.crc, id, word);
    if (beside) return;
    const takeBack = () => transact("sram", tx => {
      const store = tx.objectStore("sram"), now = store.get(own);
      now.onsuccess = () => { if (!(now.result?.time > word.time)) store.delete(own); };
    }).then(() => forgetLeft(game, id, word.time), () => {});
    // The page may still be here. After a replacement its progress is a copy,
    // or in the RAM again.
    const current = () => game === player.game;
    const stored = swap ? swap.then(async saved => current() && await persist() || saved) : persist();
    stored.then(kept => {
      if (own === game.aside && !game.act) {
        game.aside = null;
        kept = true;
      }
      if (kept) takeBack();
      else if (own === game.own && current()) check();
    }, () => {}); // The core has crashed: the word stays.
  }

  // `change` puts another save into the RAM. Keeps what it replaces and
  // resolves to { saved, kept }. If that failed, `undo` has put the RAM back:
  // the autosave goes on, and must not take the new save for progress made in
  // the game. Whoever wants it all the same changes the RAM again and calls
  // persist(why), unless this RAM is the `same`. The game must not run meanwhile.
  //
  // `also` is { store, work }, to be done in another store if and only if all of
  // this comes to pass. It has to be content with one round of reading: the
  // transaction ends with what is done here.
  async function swap(change, undo, why, also) {
    const { wasm, game } = player;
    const before = ram().slice();
    try { change(); }
    catch (e) {
      // Refused, with nothing changed, unless the core crashed on it halfway.
      if (!same(batteryRam(wasm), before)) game.rescued = before;
      throw e;
    }
    const after = ram().slice(), out = outcome(game);
    const changed = game.stored && (why !== "state" || !same(before, after));
    const work = tx => {
      also?.work(tx);
      if (changed) replace(tx, out, game, before, after, why);
    };
    const stores = [...changed ? ["sram"] : [], ...also ? [also.store] : []];
    if (stores.length && !await swapping(game, before, work, stores, undo)) {
      return { saved: false, kept: out.kept, same: !changed };
    }
    if (!changed) return { saved: true };
    if (!out.beside) game.misfit = false;
    swapped(game, out, after);
    return { saved: true, kept: out.kept };
  }

  async function swapping(game, before, work, stores = "sram", undo = () => {}) {
    game.before = before;
    // Whoever hears that it failed finds the RAM as it was.
    game.swap = transact(stores, work).then(() => true, () => {
      try { undo(); }
      catch (e) { game.rescued = before; throw e; } // The core has crashed on it.
      return false;
    });
    try { return await game.swap; }
    finally { game.swap = game.before = null; }
  }

  // Go on with the other page's save; this page's becomes a copy. The game must
  // not run meanwhile. Resolves to false if nothing changed.
  async function takeOther() {
    const { wasm, game } = player;
    const before = ram().slice(), out = outcome(game);
    if (!await swapping(game, before, tx => replace(tx, out, game, before, undefined, "choice"))) return false;
    game.misfit = withBytes(wasm, out.main, wasm.sram_load) === 1;
    swapped(game, out, ram().slice());
    return !game.misfit;
  }

  function swapped(game, out, ram) {
    game.stored = ram;
    game.unsafe = false;
    game.act = null;
    // The RAM now comes from the save that was chosen, or from none known here.
    game.bases = game.misfit || out.beside ? [] : [out.main];
    if (!out.beside) game.turn = out.turn;
    stand(game, out, true);
    notice(game.misfit ? misfit : out.beside ? beside : "");
  }

  async function canSwitch() {
    const { game } = player;
    if (await persist()) return true;
    if (game.beside && !game.unsafe) {
      if (!await ask("This page’s progress is not the main save of this game. It stays under “Earlier saves”. " +
        "Open another game now?",
      "本页的进度不是这个游戏的主存档，会留在“之前的存档”里。现在打开别的游戏吗？", "Open it (打开)")) return false;
      leave(true);
      return true;
    }
    if (await ask("This browser couldn’t save the game’s progress. Open another game anyway and lose it? " +
      "Cancel to keep playing and export your in-game save.",
    "浏览器没能存下这个游戏的进度。仍要打开别的游戏、丢掉这些进度吗？取消可以继续玩，并导出游戏内存档。",
    "Lose it (丢掉)")) return true;
    notice("Kept the current game. Export the in-game save. (已保留当前游戏，请导出游戏内存档。)");
    return false;
  }
  return { ram, restore, persist, autosave, check, leave, swap, takeOther, canSwitch };
}

// The start of a game. Progress that a page left behind becomes the main save
// if nothing else was saved since. What has no place there is kept as a copy.
//
// `twin` is the checksum of the same disk in another kind of file. Each file has
// its own save, where every released player looks for it. But the disk without
// one goes on with the other's, and what is new there since the last look
// becomes a copy here, for the player to choose. `then` runs at the end, in the
// same transaction.
function settle(store, crc, twin, words, out, then = () => {}) {
  const main = store.get(crc), turn = store.get(turnKey(crc)), last = store.get([crc]);
  const other = twin && store.get(twin), seen = twin && store.get([crc, twin]);
  readCopies(store, crc, copies => {
    const id = copy => copy.id ?? behindId(copy.key);
    const theirs = copies.filter(copy => copy.bases || words.some(word => word.id === id(copy)));
    // A page can leave word in both places. Only the latest counts, and none
    // that another page went on from.
    const left = [...words, ...theirs].sort((a, b) => b.time - a.time)
      .filter((copy, i, all) => all.findIndex(other => id(other) === id(copy)) === i &&
        !all.some(other => other.instead?.[id(copy)] >= copy.time));
    let save = main.result;
    // Progress goes on in time: what a page left before cannot come from this,
    // even if the game had the same bytes at some point before that.
    let since = 0;
    const follows = copy => copy.time > since && (save === undefined ||
      copy.turn === turn.result && copy.bases?.some(base => same(base, save)));
    const taken = {};
    for (let i; (i = left.findIndex(follows)) >= 0;) {
      const [copy] = left.splice(i, 1);
      Object.assign(taken, copy.instead, { [id(copy)]: copy.time });
      since = copy.time;
      save = copy.bytes;
    }
    const news = other?.result?.length && !same(other.result, seen.result?.seen) ? other.result : undefined;
    if (!save?.length) save = news ?? save;
    const entries = left.filter(copy => !same(copy.bytes, save)).map(({ bytes, time }) => ({ bytes, time, why: "page" }));
    if (news) {
      if (!same(news, save)) entries.push({ bytes: news, why: "twin" });
      store.put({ seen: news }, [crc, twin]);
    }
    // A released player has overwritten the last save this code knew of.
    if (last.result !== undefined && !same(last.result, main.result)) entries.push({ bytes: last.result, why: "old" });
    for (const copy of theirs) store.delete(copy.key);
    out.found = addCopies(store, crc, copies.filter(copy => !theirs.includes(copy)), entries);
    if (save instanceof Uint8Array) {
      if (!same(save, last.result)) store.put(save, [crc]);
      if (!same(save, main.result)) store.put(save, crc);
    }
    out.stored = main.result;
    out.main = save;
    out.turn = turn.result;
    out.adopted = {
      taken: Object.keys(taken).length, words: taken,
      keys: theirs.filter(copy => id(copy) in taken).map(copy => copy.key)
    };
    then();
  });
}

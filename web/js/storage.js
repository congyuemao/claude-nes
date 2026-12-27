// A database usually opens in milliseconds. But a request waits in a line, and
// nobody tells it if one before it never gets its turn.
const patience = 6000;

// The database is shared with every released player on this site, open at the
// same version, so neither its version nor its stores can change.
export function createStorage() {
  // Open on demand for either battery RAM or a quick state.
  let database, current;
  function forget(db) {
    if (db === current) database = current = null;
  }
  // `closed` is a connection the caller found closed, to be replaced.
  function getDatabase(closed) {
    if (closed) forget(closed);
    if (!database) {
      database = new Promise((resolve, reject) => {
        const request = indexedDB.open("claude-nes", 3);
        let late = false;
        const giveUp = () => { late = true; reject(Error("Storage busy")); };
        const timer = setTimeout(giveUp, patience);
        request.onupgradeneeded = () => {
          const db = request.result;
          for (const name of ["sram", "states", "bios"]) {
            if (!db.objectStoreNames.contains(name)) db.createObjectStore(name);
          }
        };
        request.onsuccess = () => {
          clearTimeout(timer);
          const db = request.result;
          if (late) { db.close(); return; }
          current = db;
          // Step aside for a future player that has to change the database.
          db.onversionchange = () => { db.close(); forget(db); };
          // The browser can close it too, for example when site data is cleared.
          db.onclose = () => forget(db);
          resolve(db);
        };
        request.onerror = () => { clearTimeout(timer); reject(request.error); };
        request.onblocked = () => { clearTimeout(timer); giveUp(); };
      }).catch(e => { database = null; throw e; });
    }
    return database;
  }
  const transact = createTransactions({ getDatabase });
  async function idbGet(store, key) {
    const { request } = await transact(store, (tx, out) => { out.request = tx.objectStore(store).get(key); }, "readonly");
    return request.result;
  }
  return { getDatabase, idbGet };
}

// Returns transact(stores, work, mode): runs `work(tx, out)` in a transaction and
// resolves to `out` once that has committed, never earlier. It begins at once
// while the connection is open (a page that is being closed gets no second
// turn), and opens another one if the browser has closed it.
export function createTransactions(storage) {
  let db = null;
  return async function transact(stores, work, mode = "readwrite", out = {}) {
    let tx;
    for (let tries = 0; !tx; tries++) {
      try { if (db) tx = db.transaction(stores, mode); }
      catch (e) { if (tries > 1) throw e; }
      if (!tx) db = await storage.getDatabase(db);
    }
    return finished(tx, work, out);
  };
}

function finished(tx, work, out = {}) {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve(out);
    tx.onabort = () => reject(out.error || tx.error || Error("Save aborted"));
    try { work(tx, out); }
    catch (e) {
      out.error = e;
      tx.abort();
    }
  });
}

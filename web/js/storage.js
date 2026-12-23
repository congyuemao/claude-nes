export function createStorage() {
  // Open on demand for either battery RAM or a quick state.
  let database;
  function getDatabase() {
    if (!database) {
      database = new Promise((resolve, reject) => {
        const request = indexedDB.open("claude-nes", 3);
        request.onupgradeneeded = () => {
          const db = request.result;
          for (const name of ["sram", "states", "bios"]) {
            if (!db.objectStoreNames.contains(name)) db.createObjectStore(name);
          }
        };
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
        request.onblocked = () => reject(Error("Storage busy"));
      }).catch(e => { database = null; throw e; });
    }
    return database;
  }
  async function idbGet(store, key) {
    const db = await getDatabase();
    return new Promise((resolve, reject) => {
      const req = db.transaction(store).objectStore(store).get(key);
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
  }
  return { getDatabase, idbGet };
}

// Starts the transaction synchronously (it must, during pagehide) and
// resolves once it has committed.
export function idbPut(db, store, key, value) {
  return new Promise((resolve, reject) => {
    const tx = db.transaction(store, "readwrite");
    tx.objectStore(store).put(value, key);
    tx.oncomplete = resolve;
    tx.onabort = () => reject(tx.error || Error("Save aborted"));
  });
}

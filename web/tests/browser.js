// Stand-ins for what the save code uses of a browser: IndexedDB with
// serialised transactions, and localStorage. Pages opened here share them the
// way tabs do, and can be closed in the middle of a transaction.
import { createStorage } from "../js/storage.js";
import { createBattery } from "../js/battery.js";

const rank = key => Array.isArray(key) ? 2 : typeof key === "string" ? 1 : 0;
export function compareKeys(a, b) {
  if (rank(a) !== rank(b)) return rank(a) - rank(b);
  if (!Array.isArray(a)) return a < b ? -1 : a > b ? 1 : 0;
  for (let i = 0; i < Math.min(a.length, b.length); i++) {
    const order = compareKeys(a[i], b[i]);
    if (order) return order;
  }
  return a.length - b.length;
}
function checkKey(key) {
  if (Array.isArray(key)) key.forEach(checkKey);
  else if (typeof key !== "string" && !(typeof key === "number" && key === key)) throw new DOMException("Bad key", "DataError");
}
const range = { bound: (lower, upper, lowerOpen = false, upperOpen = false) => ({ lower, upper, lowerOpen, upperOpen }) };
function inRange({ lower, upper, lowerOpen, upperOpen }, key) {
  const low = compareKeys(key, lower), high = compareKeys(key, upper);
  return (lowerOpen ? low > 0 : low >= 0) && (upperOpen ? high < 0 : high <= 0);
}
const turn = () => new Promise(resolve => setImmediate(resolve));
const weight = value => value instanceof Uint8Array ? value.length : value?.bytes?.length ?? 0;

class Database {
  constructor(browser) {
    this.browser = browser;
    this.version = 0;
    this.stores = new Map();
    this.connections = new Set();
    this.queue = []; // Transactions that are not finished, in order.
  }
  size() {
    let sum = 0;
    for (const rows of this.stores.values()) for (const [, value] of rows) sum += weight(value);
    return sum;
  }
  // Start every transaction that no earlier one with the same stores blocks.
  pump() {
    this.queue.forEach((tx, i) => {
      if (!tx.running && !this.queue.slice(0, i).some(before => before.names.some(name => tx.names.includes(name)))) tx.run();
    });
  }
}

class Transaction {
  constructor(connection, names, mode) {
    this.connection = connection;
    this.db = connection.data;
    this.names = [names].flat();
    this.mode = mode;
    this.requests = [];
    this.active = true;
    this.error = null;
    this.db.queue.push(this);
    setImmediate(() => { this.active = false; this.db.pump(); });
  }
  objectStore(name) {
    if (!this.names.includes(name)) throw new DOMException("Not in scope", "NotFoundError");
    const ask = (work, writes) => {
      if (!this.active || this.committing || this.done) throw new DOMException("Not active", "TransactionInactiveError");
      if (writes && this.mode !== "readwrite") throw new DOMException("Read only", "ReadOnlyError");
      const request = { result: undefined, error: null };
      this.requests.push({ request, work });
      return request;
    };
    const rows = () => this.db.stores.get(name);
    const find = key => rows().findIndex(([other]) => compareKeys(key, other) === 0);
    return {
      name,
      get: key => { checkKey(key); return ask(() => structuredClone(rows()[find(key)]?.[1])); },
      getAll: keys => ask(() => structuredClone(rows().filter(([key]) => inRange(keys, key)).map(row => row[1]))),
      getAllKeys: keys => ask(() => structuredClone(rows().filter(([key]) => inRange(keys, key)).map(row => row[0]))),
      put: (value, key) => {
        checkKey(key);
        const copy = structuredClone(value), at = structuredClone(key);
        return ask(() => {
          const i = find(at);
          if (i >= 0) rows()[i] = [at, copy];
          else { rows().push([at, copy]); rows().sort((a, b) => compareKeys(a[0], b[0])); }
        }, true);
      },
      delete: key => { checkKey(key); return ask(() => { const i = find(key); if (i >= 0) rows().splice(i, 1); }, true); }
    };
  }
  commit() {
    if (!this.active || this.done) throw new DOMException("Not active", "InvalidStateError");
    this.committing = true;
  }
  abort() {
    if (this.done) throw new DOMException("Finished", "InvalidStateError");
    this.aborted = true;
  }
  async run() {
    const { browser } = this.db;
    this.running = true;
    const before = this.names.map(name => [name, [...this.db.stores.get(name)]]);
    let i = 0;
    while (!this.aborted && i < this.requests.length) {
      const { request, work } = this.requests[i++];
      request.result = work();
      await turn();
      if (this.dead()) break;
      this.active = true;
      try { request.onsuccess?.({ target: request }); }
      catch (e) { browser.uncaught.push(e); this.aborted = true; }
      await turn(); // Lets promise reactions run while the transaction is active.
      this.active = false;
    }
    if (!this.aborted && !this.dead()) {
      await browser.gate;
      if (browser.failNext) { this.aborted = true; this.error = browser.failNext; browser.failNext = null; }
      else if (this.mode === "readwrite" && this.db.size() > browser.room) {
        this.aborted = true;
        this.error = new DOMException("Full", "QuotaExceededError");
      }
    }
    const dead = this.dead();
    if (this.aborted || dead) for (const [name, rows] of before) this.db.stores.set(name, rows);
    else if (this.mode === "readwrite") browser.commits++;
    this.done = true;
    this.db.queue.splice(this.db.queue.indexOf(this), 1);
    this.db.pump();
    if (this.connection.gone) return;
    if (this.aborted) this.onabort?.();
    else this.oncomplete?.();
  }
  // The page is gone. All that lives on is a commit already asked for, and in
  // some browsers not even that.
  dead() {
    return this.connection.gone && !(this.committing && this.connection.gone === "committed survive");
  }
}

class Connection {
  constructor(data, page) {
    this.data = data;
    this.page = page;
    data.connections.add(this);
  }
  get objectStoreNames() { return { contains: name => this.data.stores.has(name) }; }
  createObjectStore(name) { this.data.stores.set(name, []); }
  transaction(names, mode = "readonly") {
    if (this.closed) throw new DOMException("The connection is closed", "InvalidStateError");
    return new Transaction(this, names, mode);
  }
  close() { this.closed = true; this.data.connections.delete(this); }
}

export function createBrowser() {
  const browser = { room: Infinity, failNext: null, failOpen: null, gate: null, commits: 0, uncaught: [], opened: 0 };
  const data = new Database(browser);
  let page = null;
  browser.data = data;
  globalThis.IDBKeyRange = range;
  globalThis.indexedDB = {
    open(name, version) {
      const request = {}, owner = page;
      (async () => {
        await turn();
        if (browser.failOpen) { request.error = browser.failOpen; request.onerror?.(); return; }
        if (version < data.version) { request.error = new DOMException("Newer", "VersionError"); request.onerror?.(); return; }
        if (version > data.version) {
          for (const other of [...data.connections]) other.onversionchange?.();
          await turn();
          if (data.connections.size) request.onblocked?.();
          while (data.connections.size) await turn();
        }
        browser.opened++;
        request.result = new Connection(data, owner);
        owner?.connections.push(request.result);
        if (version > data.version) { data.version = version; request.onupgradeneeded?.(); }
        request.onsuccess?.();
      })();
      return request;
    }
  };
  const words = Object.create({
    getItem(name) { return Object.hasOwn(this, name) ? this[name] : null; },
    setItem(name, value) {
      if (browser.noLocalStorage) throw new DOMException("Full", "QuotaExceededError");
      this[name] = String(value);
    },
    removeItem(name) { delete this[name]; }
  });
  Object.defineProperty(globalThis, "localStorage", { value: words, configurable: true, writable: true });
  browser.words = words;

  const rows = store => data.stores.get(store) ?? [];
  browser.main = (crc, store = "sram") => {
    const found = rows(store).find(([key]) => key === crc)?.[1];
    return found && [...found];
  };
  browser.copies = (crc, store = "sram") => rows(store)
    .filter(([key]) => Array.isArray(key) && key[0] === crc && key.length === 3)
    .map(([key, value]) => ({ key, ...value, bytes: [...value.bytes] }));
  // Without a transaction of the code under test.
  browser.plant = (store, key, value) => {
    if (!data.version) {
      data.version = 3;
      for (const name of ["sram", "states", "bios"]) data.stores.set(name, []);
    }
    const all = rows(store).filter(([other]) => compareKeys(other, key) !== 0);
    data.stores.set(store, [...all, [key, value]].sort((a, b) => compareKeys(a[0], b[0])));
  };
  browser.settled = async () => { do for (let i = 0; i < 6; i++) await turn(); while (data.queue.length && !browser.gate); };

  // A page with a game that has `size` bytes of battery RAM.
  browser.open = async (crc = 1, { size = 2, blank = 0, twin = 0 } = {}) => {
    const memory = new Uint8Array(4096), ram = memory.subarray(0, size).fill(blank);
    const notes = [], asked = [], conflicts = [];
    const wasm = {
      memory: { buffer: memory.buffer }, alloc: () => 2048, dealloc() {},
      sram_ptr: () => 0, sram_len: () => size,
      sram_load(ptr, length) {
        if (!length) return 1;
        ram.set(memory.subarray(ptr, ptr + Math.min(length, size)));
        return length === size ? 0 : 2;
      }
    };
    const player = { wasm, game: { crc, twin } };
    const self = { player, ram, notes, asked, conflicts, connections: [], answer: false, changes: 0 };
    page = self;
    const storage = createStorage();
    // `page` tells the connections apart, also when one is opened later.
    const { getDatabase } = storage;
    storage.getDatabase = closed => { page = self; return getDatabase(closed); };
    self.storage = storage;
    self.battery = createBattery(player, storage, note => notes.push(note),
      async text => { asked.push(text); return self.answer; },
      { conflict: on => conflicts.push(on), changed: () => { self.changes++; } });
    self.set = (...bytes) => ram.set(bytes);
    self.note = () => notes.at(-1);
    self.press = async (...bytes) => { self.set(...bytes); return self.battery.persist(); };
    self.swap = (bytes, why) => {
      const before = [...ram];
      return self.battery.swap(() => self.set(...bytes), () => self.set(...before), why);
    };
    // The tab is closed: pagehide, and then nothing of the page runs any more.
    self.close = async ({ survive = "committed survive", silent = false } = {}) => {
      if (!silent) self.battery.leave(true);
      for (const connection of self.connections) { connection.gone = survive; connection.close(); }
      await browser.settled();
    };
    await self.battery.restore();
    return self;
  };
  // What every released player does: put, without looking.
  browser.oldPageSaves = (crc, ...bytes) => browser.plant("sram", crc, Uint8Array.from(bytes));
  return browser;
}

import { $ } from "./ui.js";
import { createTransactions } from "./storage.js";
import { readCopies } from "./copies.js";

const kinds = { sram: ["In-game save", "游戏内存档"], states: ["State", "即时存档"] };
const reasons = {
  page: ["from another page with this game", "来自另一个页面"],
  twin: ["from another file of this disk", "来自这张磁碟的另一个文件"],
  choice: ["not chosen when two pages had saved", "两个页面都存过，没有选它"],
  "import": ["replaced by an import", "导入时被替换"],
  restore: ["replaced by an earlier save", "恢复旧存档时被替换"],
  state: ["replaced by loading a state", "读档时被替换"],
  old: ["replaced by an older version of this player", "被旧版播放器替换"],
  newer: ["replaced by a newer one", "被新的存档替换"],
  moment: ["the moment before you went back", "换回之前的那一刻"]
};

// The list of earlier saves of the running game (records: copies.js).
export function createEarlier(player, storage, { restore, save }) {
  const transact = createTransactions(storage);
  let turn = 0, shown = "";

  async function refresh() {
    const { game } = player, mine = ++turn;
    let found = [];
    if (game) {
      try {
        const out = await transact(Object.keys(kinds), (tx, out) => {
          for (const kind of Object.keys(kinds)) readCopies(tx.objectStore(kind), game.crc, copies => { out[kind] = copies; });
        }, "readonly");
        // This page's own progress is in the game, and what a page has just
        // left behind is sorted out when a game starts.
        found = Object.keys(kinds).flatMap(kind => out[kind]
          .filter(copy => !copy.bases && copy.key[2] !== game.own?.[2])
          .map(({ key, time, why }) => ({ kind, key, time, why })));
      } catch { /* No storage, no list. */ }
    }
    if (mine !== turn) return;
    found.sort((a, b) => b.time - a.time);
    // Rows that stay the same keep the keyboard's focus.
    if (JSON.stringify(found) === shown) return;
    shown = JSON.stringify(found);
    $("earlier-list").replaceChildren(...found.map(row));
    $("earlier").hidden = !found.length;
  }

  function text(parent, tag, content, lang) {
    const element = document.createElement(tag);
    element.textContent = content;
    if (lang) element.lang = lang;
    parent.append(element);
    return element;
  }

  function row({ kind, key, time, why }, i) {
    const item = document.createElement("li"), about = text(item, "p", "");
    const [name, nameZh] = kinds[kind], [reason, reasonZh] = reasons[why] ?? ["", ""];
    const when = new Date(time).toLocaleString([], { dateStyle: "medium", timeStyle: "short" });
    about.id = "earlier-" + i;
    text(about, "time", when).dateTime = new Date(time).toISOString();
    text(about, "span", name + (reason && ", " + reason));
    text(about, "small", nameZh + (reasonZh && "，" + reasonZh), "zh");
    for (const [label, zh, act] of [["Restore", "恢复", restore], ["Export", "导出", save]]) {
      const button = text(item, "button", label + " ");
      text(button, "span", "(" + zh + ")", "zh");
      button.setAttribute("aria-describedby", about.id);
      button.onclick = () => act(kind, key, when);
    }
    return item;
  }

  // Another page may have cleared it away meanwhile, and the list may still be
  // that of the last game.
  async function read(kind, key) {
    const copy = key[0] === player.game.crc && await storage.idbGet(kind, key);
    if (!copy) {
      refresh();
      throw Error("This one is gone (这份存档已不在)");
    }
    return copy.bytes;
  }
  return { refresh, read };
}

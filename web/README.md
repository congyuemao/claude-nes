# claude-nes web player

From the Rust workspace root, with Node and the stable Rust `wasm32-unknown-unknown` target installed, run

```sh
node scripts/build-web.mjs
```

Open `dist/web-single/index.html` directly for offline play, or serve `dist/web/` with a static server. For example, run `python -m http.server 8000 --directory dist/web` and open `http://localhost:8000`. Use HTTPS or localhost for hosted audio. The build uses the Cargo target directory reported by `cargo metadata`. It needs no JS packages or Wasm binding generator.

Choose **Play Star Basket** for the built-in original game (`games/star-basket`), or choose **Open ROM** or drop a `.nes` or `.fds` file anywhere. A ZIP can contain one game, stored or Deflate-compressed, up to 64 MiB uncompressed. Disk games need your own 8 KiB FDS BIOS. The browser keeps it until you choose **Replace BIOS** or **Remove BIOS**.

Click the screen to give it keyboard focus. Use arrows or WASD to move, X/Z or K/J for A/B, Enter for Start and either Shift for Select. P pauses or resumes and Ctrl+R resets. Hold Tab over the focused screen for muted 4× play, or press Esc to move the focus to the Console. Two standard gamepads keep their player numbers when one disconnects. Another pad takes the free port. Touch controls appear on a touchscreen after loading a cartridge.

## Moving saves between players

F5 or **Save state (存档)** saves a quick state. F8 or **Load state (读档)** restores it, including the displayed frame. Each ROM has its own slot in this origin’s IndexedDB, shared by all pages with that game. The state an F5 replaces goes to **Earlier saves**.

**Export this moment** downloads the current state, even if you haven't pressed F5. **Export in-game save** downloads the game's own saved progress or the written disk. It appears only for games with battery storage.

Put the download beside the game file on desktop. For `Zelda.nes`, the desktop player reads `Zelda.nes.sav` on startup and loads `Zelda.nes.state1` with F8 in slot 1. ZIP exports use the game name inside the archive. If the browser changed the name or added a number to a duplicate download, rename the file to match. You can also open the game on desktop and drop a save onto its window. Importing a battery save there backs up the existing file as `.sav.bak` and resets the game.

To bring progress back, open the same game in the browser. Choose **Import a save** or drop the file on the page.

- A `.state` or `.state1` through `.state4` loads immediately. Press F5 to replace the browser's quick state. A different game's state or an unsupported version leaves the running game unchanged.
- A `.sav` or `.srm` replaces the battery save after confirmation and resets the game. Check the file name carefully. Battery files can lack a game identifier. If only part fits, the player says so, and what the file leaves out is as in a new cartridge. A disk save is the whole disk: it must match the size exactly, and one whose label names another game is refused.

## How battery saves are kept

The browser looks for battery changes every second and writes them once the game has finished them, or every four seconds in games that never stop. It also saves on game changes and when leaving the page. Saves that are too long for the board are left alone; shorter ones, from players up to v0.3.0, still load. Different sites and local files may use separate storage.

**The same game in two pages.** A page writes over the stored save only if that is still the one it loaded or wrote itself. Otherwise another page has saved, and this page keeps its own progress beside that save, in a record of its own. It pauses and asks once which of the two to go on with; **Decide later** plays on, still saving beside. A page also looks when you come back to it.

**Earlier saves (之前的存档)**, below the import button, lists what gave way: the save not chosen in such a case, the ones replaced by an import, by loading a state or by going back to an earlier save, replaced quick states, and saves that an older version of this player has written over. **Restore** brings one back and keeps the present one in the list; **Export** downloads it. The newest ten different battery saves and five states of each game stay. If a page of an older version writes over a quick state with its F5, this one notices when it looks again and puts the last state it knew into the list.

**Closing the page.** Progress from the last seconds is left in the browser on the way out and taken over at the next start of the game. If another page has saved in between, or you have chosen between saves since, it goes to the list instead.

If storage fails, the page says so and tries again with the next autosave. Use **Export in-game save** before closing the page. When switching games, cancel the discard prompt to stay in the current game and export. An import or a state that would replace a save the browser can't keep asks once more.

An iframe needs `allow-scripts` for play and `allow-downloads` for exports when sandboxed. With an opaque origin or blocked browser features, gameplay continues and the player reports unavailable save storage or audio. Fullscreen and gamepads depend on the host’s permissions.

### Records

The IndexedDB database `claude-nes`, version 3, has the stores `sram`, `states` and `bios`. Every release published at its own address (`/v0.4.0/` and so on) shares it. So its version must stay 3, and the main record of a game, at the key of its CRC-32 in `sram` and `states`, must stay a plain `Uint8Array`: the released players could not open or read anything else. They also write there without looking. None of them lists keys, so everything new is at array keys beside the main record; `web/js/copies.js` describes them. A replaced save and its replacement are always written in one transaction. `localStorage` holds `claude-nes.left.*` only between closing a page and the next start of its game (`web/js/leaving.js`).

## Development and tests

Edit the ES modules in `web/js/`. The build starts at `main.js` and emits a single classic `app.js` for the hosted player. It inlines the same script, Wasm, worklet, game and CSS for the local page. Use one-line named imports such as `import { unzip } from "./zip.js";` and named `export function` or `export async function` declarations. The bundler rejects unsupported module syntax, missing exports and cycles.

Run the JS tests without building or downloading any ROMs.

```sh
node --test web/tests/*.test.js
```

`web/tests/browser.js` stands in for IndexedDB, localStorage and pages that are closed in the middle of a write. `interleavings.test.js` plays 400 random stories of several pages with it; `RUNS=20000` tries more, and `SEED=17` tells one of them.

The tests in `web/e2e/` play the two built players in a real browser: starting, saving, two pages with one game, a page of v0.4.0 next to this one, leaving the page right after a change, imports, failing storage, disks and their BIOS, fullscreen on seven sizes of screen, quick taps and the single file from disk. They need [Playwright](https://playwright.dev), the only package here, and only for these tests. They bring their own tiny game, disk and BIOS.

```sh
node scripts/build-web.mjs
cd web/e2e
npm ci
npx playwright install chromium
npm test
```

`BROWSER=firefox` or `BROWSER=webkit` runs them in those browsers (install them the same way), `BROWSER=msedge` or `chrome` in the installed one. `web/e2e/v0.4.0/` is the page and script of that release as built from its tag; the other files it needs come from today’s build.

After building, run the Wasm smoke test in the workspace with the test ROMs present.

```sh
node web/smoke-test.mjs
```

The test runs 120 frames of `01-basics.nes`, saves at frame 60, verifies the restored image and the replayed frame 120, checks 48 kHz audio, and prints emulation FPS. The multi-file and single-file players share the same Wasm, JavaScript and CSS.


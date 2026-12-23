# claude-nes web player

From the Rust workspace root, with Node and the stable Rust `wasm32-unknown-unknown` target installed, run

```sh
node scripts/build-web.mjs
```

Open `dist/web-single/index.html` directly for offline play, or serve `dist/web/` with a static server. For example, run `python -m http.server 8000 --directory dist/web` and open `http://localhost:8000`. Use HTTPS or localhost for hosted audio. The build uses the Cargo target directory reported by `cargo metadata`. It needs no JS packages or Wasm binding generator.

Choose **Play Star Basket** for the built-in original game (`games/star-basket`), or choose **Open ROM** or drop a `.nes` or `.fds` file anywhere. A ZIP can contain one game, stored or Deflate-compressed, up to 64 MiB uncompressed. Disk games need your own 8 KiB FDS BIOS.

Click the screen to give it keyboard focus. Use arrows or WASD to move, X/Z or K/J for A/B, Enter for Start and either Shift for Select. P pauses or resumes and Ctrl+R resets. Hold Tab over the focused screen for muted 4× play, or press Esc to move the focus to the Console. Two standard gamepads keep their player numbers when one disconnects. Another pad takes the free port. Touch controls appear on a touchscreen after loading a cartridge.

## Moving saves between players

F5 or **Save state (存档)** saves a quick state. F8 or **Load state (读档)** restores it, including the displayed frame. Each ROM has its own slot in this origin’s IndexedDB.

**Export this moment** downloads the current state, even if you haven't pressed F5. **Export in-game save** downloads the game's own saved progress or the written disk. It appears only for games with battery storage.

Put the download beside the game file on desktop. For `Zelda.nes`, the desktop player reads `Zelda.nes.sav` on startup and loads `Zelda.nes.state1` with F8 in slot 1. ZIP exports use the game name inside the archive. If the browser changed the name or added a number to a duplicate download, rename the file to match. You can also open the game on desktop and drop a save onto its window. Importing a battery save there backs up the existing file as `.sav.bak` and resets the game.

To bring progress back, open the same game in the browser. Choose **Import a save** or drop the file on the page.

- A `.state` or `.state1` through `.state4` loads immediately. Press F5 to replace the browser's quick state. A different game's state or an unsupported version leaves the running game unchanged.
- A `.sav` or `.srm` replaces the battery save after confirmation and resets the game. Check the file name carefully. Battery files can lack a game identifier. If only part fits, the player says so. Disk saves must match the size exactly.

The browser checks for battery changes every four seconds, on game changes and when leaving the page. Saves that are too long for the board are left alone; shorter ones, from players up to v0.3.0, still load. If storage fails, use **Export in-game save** before closing the page. When switching games, cancel the discard prompt to stay in the current game and export. Different sites and local files may use separate storage.

An iframe needs `allow-scripts` for play and `allow-downloads` for exports when sandboxed. With an opaque origin or blocked browser features, gameplay continues and the player reports unavailable save storage or audio. Fullscreen and gamepads depend on the host’s permissions.

## Development and tests

Edit the ES modules in `web/js/`. The build starts at `main.js` and emits a single classic `app.js` for the hosted player. It inlines the same script, Wasm, worklet, game and CSS for the local page. Use one-line named imports such as `import { unzip } from "./zip.js";` and named `export function` or `export async function` declarations. The bundler rejects unsupported module syntax, missing exports and cycles.

Run the JS tests without building or downloading any ROMs.

```sh
node --test web/tests/*.test.js
```

After building, run the Wasm smoke test in the workspace with the test ROMs present.

```sh
node web/smoke-test.mjs
```

The test runs 120 frames of `01-basics.nes`, saves at frame 60, verifies the restored image and the replayed frame 120, checks 48 kHz audio, and prints emulation FPS. The multi-file and single-file players share the same Wasm, JavaScript and CSS.


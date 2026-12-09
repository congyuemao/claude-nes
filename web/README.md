# claude-nes web player

From the Rust workspace root, with Node and the stable Rust `wasm32-unknown-unknown` target installed, run

```sh
node scripts/build-web.mjs
```

Open `dist/web-single/index.html` directly for offline play, or serve `dist/web/` with a static server. For example, run `python -m http.server 8000 --directory dist/web` and open `http://localhost:8000`. Use HTTPS or localhost for hosted audio. The build uses the Cargo target directory reported by `cargo metadata`. It needs no JS packages or Wasm binding generator.

Choose **Play Star Basket** for the built-in original game (`games/star-basket`), or choose **Open ROM** or drop a `.nes` file anywhere. A ZIP can contain one ROM, stored or Deflate-compressed, up to 64 MiB uncompressed. Click the screen to give it keyboard focus. Use arrows or WASD to move, X/Z or K/J for A/B, Enter for Start and either Shift for Select. P pauses or resumes and Ctrl+R resets. Standard gamepads support two players. Touch controls appear on a touchscreen after loading a cartridge.

F5 or **Save state (存档)** saves a quick state. F8 or **Load state (读档)** restores it, including the displayed frame. Each ROM has its own slot in this origin’s IndexedDB.

Battery RAM is saved to the current origin’s IndexedDB when changed, every four seconds, on cartridge changes and when leaving the page. An iframe needs `allow-scripts` for play. With an opaque origin or blocked browser features, gameplay continues and the player reports unavailable save storage or audio. Fullscreen and gamepads depend on the host’s permissions.

After building, run the Wasm smoke test in the workspace with the test ROMs present.

```sh
node web/smoke-test.mjs
```

The test runs 120 frames of `01-basics.nes`, saves at frame 60, verifies the restored image and the replayed frame 120, checks 48 kHz audio, and prints emulation FPS. The multi-file and single-file players share the same Wasm, JavaScript and CSS.


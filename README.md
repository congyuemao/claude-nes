# claude-nes

A cycle-accurate NES / Famicom emulator written from scratch in Rust by **Claude** (Anthropic's AI),
with OpenAI **Codex** as a helper and independent reviewer. Built in one night (2026-12-09).

一个从零开始、由 AI（Claude）在一夜之间编写的周期级精确红白机模拟器。Codex 作为助手和独立审查者参与。[中文说明](docs/README.zh-CN.md)

[![tests](https://github.com/congyuemao/claude-nes/actions/workflows/ci.yml/badge.svg)](https://github.com/congyuemao/claude-nes/actions/workflows/ci.yml)

**Play in your browser / 在线试玩: <https://congyuemao.github.io/claude-nes/>**. Click **Play Star Basket**
for the built-in original game, or open or drop your own `.nes` or `.zip` file. Your files run entirely in
your browser and are never uploaded.

**The one-night version is frozen as [v0.1.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.1.0)**
(一夜版，不再改动): play it at <https://congyuemao.github.io/claude-nes/v0.1.0/>, or download it for Windows, macOS
or Linux. GitHub records the repository's creation at 2026-12-08 16:48 UTC; the last change before the release
landed 10 h 53 min later. Work on `main` continues after it.
[v0.2.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.2.0), about eight hours later, adds the Famicom
Disk System and the licensed-library results below: <https://congyuemao.github.io/claude-nes/v0.2.0/>.

## Scorecard / 成绩单

Every number below is reproducible: run `scripts/fetch-test-roms.sh`, then the commands in
[Reproduce](#reproduce). CI runs all of them on every push and publishes the full tables in the job
summary. Failures are listed, not hidden.

| Benchmark | Result | Notes |
|---|---|---|
| **nestest** (CPU, official + unofficial opcodes) | **8991 / 8991 log lines match**, including cycle counts | compared line by line against the reference log |
| **Test ROM suite** (blargg, kevtris, bisqwit, etc.) | **227 / 227 scored tests pass** | 232 ROMs run; 5 are not scorable, see below |
| **[TASVideos NES accuracy tests](https://tasvideos.org/EmulatorResources/NESAccuracyTests)** (156 ROMs) | **152 / 156** | the 4 missing are `dmc_tests`, which only make sound (see below). We count them as not passed rather than claim them |
| **AccuracyCoin** (147 hardware-verified tests) | **147 / 147** | version `a4807f1` (2026-12-03), ROM SHA-1 `e7d784e0...` |
| **Holy Mapperel** (board tests: banking, WRAM, CHR RAM/ROM, IRQ) | **40 / 40 pass** | every configuration in release v0.02 |
| **Sound vs. a real console** (volume_tests, 36 tones) | **4.4 % mean level error** against the NES-001 hardware recording | recordings bundled with the test, made with ~2010 emulator versions: FCEUX 9.5 %, Nintendulator 17 % |
| **Mapper coverage** | **120 iNES mappers and the Famicom Disk System** | every board used by the 2,028 licensed and 121 unlicensed cartridge dumps in the BootGod NesCartDB 2017 snapshot (100 %) has an implementation, plus V.R. Technology OneBus (NES 2.0 mapper 256) and Bandai Karaoke Studio (188); see limitations |
| **The licensed Famicom/NES library** (a public collection of 1,251 titles the project owner downloaded: 1,933 cartridge dumps and 264 Famicom Disk System disks; not in this repository) | **1,921 / 1,933 cartridges and 259 / 264 disks reach a correct-looking screen** | 30 s per cartridge and 2 min per disk with scripted Start/A presses; every final screenshot checked by eye (with three helper agents; everything they flagged re-checked). Disk sides change automatically. Start-up and first screens only, not play-throughs. The failures are listed under limitations |
| **392 Chinese-translated commercial games** (a public collection the project owner downloaded; not in this repository) | **389 / 392 reach a correct-looking screen** | 30 s per game with scripted Start/A presses, then every screenshot checked by eye. This checks start-up and the first screens, not full play-throughs. The 3 failures are listed under limitations |
| Expansion audio | Famicom Disk System (wavetable with modulation), VRC6, VRC7 (FM), Sunsoft 5B, Namco 163, MMC5 | |
| Speed | ~4x real time natively (230-280 fps with sound on the author's PC), ~200 fps in a browser (WebAssembly) | full accuracy; real time is 60 fps |

### Test ROM suite categories

| Group | Result |
|---|---|
| CPU instructions (instr_test v3/v5, nes_instr_test, cpu test5, instr_misc) | all pass |
| CPU timing (instr_timing, cpu_timing_test6, branch timing) | all pass |
| CPU interrupts, dummy reads/writes, exec space, reset | all pass |
| PPU vblank / NMI timing (ppu_vbl_nmi, vbl_nmi_timing) | all pass |
| PPU memory, open bus, read buffer, OAM read/stress | all pass |
| Sprite 0 hit (11) and sprite overflow (5, incl. timing) | all pass |
| APU (apu_test, blargg 2005 set, apu_reset, PAL APU tests) | all pass |
| APU mixer (square, triangle, DMC): the test tone and its inverse must cancel; the residual is measured | all pass (residual 2-3 % of the beep, limit 10 %) |
| APU channel balance against a hardware recording (volume_tests) | pass (4.4 % mean error, limit 6 %) |
| DMA (sprdma_and_dmc_dma, DMC DMA during reads) | all pass |
| Controllers: read_joy3 with scripted button presses, Arkanoid paddle (PaddleTest3) with a scripted knob | all pass |
| MMC3 / MMC3A / MMC6 IRQ (mmc3_test, mmc3_test_2, mmc3_irq_tests) | all pass |
| PPU / video demos (nmi_sync, scanline, scrolltest, palettes, dpcmletterbox, mmc5exram, nestest menu, tvpassfail with the NTSC filter) | all pass; each final frame was checked by eye against the ROM's documentation, then locked by CRC |
| Holy Mapperel board tests (40 configurations) | all pass |

Not scored, and why:

- `dmc_tests/*` (4): they make sounds and show nothing on screen, and we found no hardware recording to
  compare against. They run to completion. They are also the 4 TASVideos tests we do not claim.
- `apu_mixer/noise`: by design its noise fades in and out, so the silence measurement used for the other
  mixer tests does not apply.

How tests are graded, so nothing hides behind a judgment call: blargg's `$6000` result protocol or the
on-screen verdict text where a ROM prints one; documented correct values (`accept=` in
[tests/suite.txt](tests/suite.txt)) for ROMs that print numbers; audio measurements for the mixer and volume
tests; and a frame CRC, recorded after an eye check, for ROMs whose only output is a picture.

Three MMC3-family test ROMs (`6-MMC3_alt`, `5.MMC3_rev_A`, `6-MMC6`) test chip revisions that their iNES
headers cannot name. Like the game databases in other emulators, [crates/nes-cart/src/db.rs](crates/nes-cart/src/db.rs)
identifies them by CRC32 and sets the revision. NES 2.0 headers can name it directly (submapper 4 / 1).

Chinese translations and hacks were tested on emulators that are more forgiving than the original chips,
and they ship with old iNES 1.0 headers. For iNES 1.0 headers only, the emulator gives them what tracing
them showed they need. MMC3 PRG banks decode all 8 bits above 512 KiB (as FCEUX and Mesen do), and an image
whose size is not a power of two is decoded as a large chip plus a smaller one mirrored through the upper half.
The MMC3 `$A001` RAM switch is ignored (as FCEUX does), and 4 KiB of RAM answers at `$5000-$5FFF`. On 1 MiB
images, bit 2 of a write to `$5000` selects the upper 512 KiB (the engine of the 1 MiB RPG translations).
GxROM and BNROM have no bus conflict. NES 2.0 headers keep the exact hardware behaviour. For MMC1, the
SUROM outer-bank wiring now applies only to 512 KiB images: sizes between 256 and 512 KiB exist only as
expanded hacks, which expect the physically last bank fixed at `$C000`. None of the accuracy results above
changed. In the 392-game collection the plain 10-second start-up check went from 372 to 386 games.

The licensed collection turned up more iNES 1.0 headers that cannot describe their boards. Again for
iNES 1.0 only, and again without changing any accuracy result or any screenshot of the 392 translations:
Bandai mapper 16 tells an X24C01 from a 24C02 EEPROM by the first byte the game sends, treats the EEPROM's
data line as open drain, and maps CHR-RAM images to boards 153 or 157 (Datach). VRC2/VRC4 images without a
submapper keep RAM enabled and take the address-line wiring from the first CHR register write. A mapper 33
image that writes `$C000-$FFFF` is a TC0690 (mapper 48). MMC1 boards without a battery ignore the MMC1B's
RAM disable bit, which the MMC1A did not have. Also: 8 KiB-PRG NROM images, the copy-protected CNROM
(185) behind mapper 3, mapper 88 with the four-screen bit as 154, work RAM on Irem G-101, the Jaleco 140
latch on mapper 66 images that write `$6000`, the Nantettatte!! Baseball sub-cartridge (a 144 KiB mapper 68
image), battery RAM of mapper 153 starting as `$FF`, and one database entry (Family Circuit '91 is a Namco
175). Headers that do not name the TV system are taken as PAL when the file name carries a European-only
tag such as "(E)" or "(Europe)", as FCEUX does; 214 dumps in the collection have one.

### Known limitations

- This repository contains no commercial games. The licensed library was started, not played through.
  Cartridges that do not reach a correct screen: the 3 Vs. System dumps (Ninja Jajamaru-kun, Star Luster,
  TKO Boxing; not supported), 4 modern re-releases on boards that never existed as Famicom cartridges
  (Holy Diver, Metal Storm and The Empire Strikes Back on NES 2.0 mapper 268, a Switch "Ninja Jajamaru";
  their original cartridges all work), Minna no Taabou no Nakayoshi Daisakusen PRG0 (its first frame
  depends on power-on RAM not being zero; PRG1 works), Family Basic and Playbox Basic (they wait for the
  keyboard, which is not emulated), and 2 bad dumps. Arkanoid II was only checked with a standard pad, not
  its paddle. Disks: Baltron crashes, Exciting Billiard goes black after choosing a game, and Doremikko and
  Time Twist (2 files) wait for a disk change the automatic logic does not make (F7 or **Flip** does).
- The 392 Chinese translations above: three of them fail. Two depend on
  inaccuracies of older emulators and would fail on a real console too. 超级贪吃蛇 switches the APU frame
  interrupt on through a `$4016,X` controller strobe and needs the MMC3 scanline counter to tick with both
  pattern tables at `$0000`. 龙珠英雄's translation patch enables NMI 14 scanlines into vblank, which fires
  at once on hardware while the patch's own bank is mapped in. The third, 吞食天地2 (640 KiB), shows its
  Chinese text but draws stray tiles. Otherwise mapper support is verified by unit tests, test ROMs and
  freely distributable homebrew and demos.
- Vs. System and PlayChoice-10 are not supported yet.
- `Stars SE` (2000 demo) hangs: its ripped music driver executes `CLI` while the APU frame IRQ is
  pending and its IRQ handler never acknowledges it. Any emulator that implements frame IRQs does the same.

## Play

- **Desktop**: download a ready-to-run build from [Releases](https://github.com/congyuemao/claude-nes/releases), or
  `cargo run --release -p nes-desktop -- path/to/game.nes` (or drag a ROM onto the window).
  Arrows = D-pad, X = A, Z = B, Enter = Start, Shift = Select, P = pause, Ctrl+R = reset, Tab = fast-forward.
  Number keys 1–4 select a save slot (default 1). F5 saves and F8 loads `<rom>.state<N>` next to the ROM.
  F6 cycles port 2 through controller, Zapper and Arkanoid paddle. Move the mouse to aim or turn, and left-click to fire.
- **Famicom Disk System** (`.fds`): the disk system's BIOS is Nintendo's and is not included. Put your own
  `disksys.rom` (8 KiB) next to the game or next to `claude-nes`; the browser asks for it once and keeps it.
  Sides change by themselves when a game asks for another one (the BIOS header check picks the side, and a
  game waiting for a swap gets its disk ejected and reinserted). F7 on desktop or **Disk · Flip** in the
  browser turns the disk over by hand. Games save by writing to the disk, kept as `<game>.fds.sav`
  (desktop) or in the browser.
- **Browser**: play the hosted build at <https://congyuemao.github.io/claude-nes/> (rebuilt from `main` on
  every push), or run `node scripts/build-web.mjs`, then serve `dist/web/` or open `dist/web-single/index.html`.
  F5 saves and F8 loads one quick slot per ROM in this browser’s IndexedDB. Hold Tab to fast-forward (up to 4x, muted).
  On phones a touch pad appears under the picture and stays in fullscreen: slide on the D-pad to change
  direction, touch its corners for diagonals, and press between B and A for both.
  Choose a port 2 device under **Input**. Aim or turn on the game canvas with a mouse or touch. Press to fire.

F9 on desktop or **Display → NTSC filter (CRT 滤镜)** in the browser enables composite video.
The decoder outputs 512 × 240 samples with 8:7 NES pixel proportions by default. The browser’s
**8:7 pixels** switch overrides the aspect. With rendering on, the console's color carrier alternates
between two phases every frame, so the color fringes flip 30 times a second. A CRT viewer's eye blends
them; on an LCD they shimmer. Both players therefore show each frame blended with the previous frame's
phase, which is steady. Add `--ntsc` to `nes-headless shot` to capture the single-frame signal in a PNG.

Quick saves use CNES v3 and include the selected devices and composite scanline phases.
The player also reads v2 saves. Earlier CNES v1 quick saves require the previous player.

## Built-in game: Star Basket (接星星)

So that the web player has something to play without your own files, Claude also wrote an original NES game
for it from scratch: [games/star-basket](games/star-basket). Catch the falling stars in your basket, dodge the
meteors and climb nine levels. It has a title screen with a hand-drawn Chinese title, its own song and sound
effects, a high score kept in battery-backed RAM, pause, and an arcade-style demo in which an autopilot plays.

Everything in it was made for this repository: the 6502 assembly program, the tile art and font, the screen
layouts, the song, and the small two-pass 6502 assembler that builds it. Rebuilding needs only Python
(`python games/star-basket/build.py`). CI rebuilds it, checks that the result matches the committed ROM byte
for byte, and replays the demo and a scripted game against frame checksums (`tests/games.txt`). These checks
are not counted in the accuracy scorecard.

## Layout

| crate | purpose |
|---|---|
| `nes-core` | 2A03 CPU (bus-cycle accurate), 2C02 PPU (dot accurate), master-clock timing, OAM/DMC DMA |
| `nes-apu` | APU channels, frame counter, DMC, non-linear mixer, resampler |
| `nes-cart` | iNES / NES 2.0 parsing, bank mapping, 100+ mapper boards, expansion audio |
| `nes-headless` | test-ROM runner, nestest comparison, AccuracyCoin runner, screenshots, ROM scanner |
| `nes-desktop` | SDL3 desktop player |
| `nes-web` | WebAssembly player (no wasm-bindgen; plain C ABI) |

`games/star-basket` holds the built-in game, its art and music generator, and its assembler.

## Reproduce

```sh
sh scripts/fetch-test-roms.sh
cargo build --release -p nes-headless
./target/release/nes-headless nestest test-roms/ntr/other/nestest.nes test-roms/ntr/other/nestest.log
./target/release/nes-headless suite tests/suite.txt
./target/release/nes-headless suite tests/tasvideos.txt
# With Action 53 compo19.nes in test-roms/homebrew/a53-19/ as well:
cargo test --release -p nes-core --test input_roms -- --ignored
./target/release/nes-headless statetest test-roms/homebrew/nova.nes 120
./target/release/nes-headless accuracycoin test-roms/accuracycoin/AccuracyCoin.nes tests/accuracycoin_tests.tsv
# The built-in game: rebuild from source and compare, then replay its checks.
python games/star-basket/build.py --check
./target/release/nes-headless suite tests/games.txt
# Any folder of your own ROMs (found by their iNES header, any file name): start-up check with screenshots.
./target/release/nes-headless scan <folder> --frames 1800 --input "300=T;306=;600=T;606=;900=A;906=;1200=T;1206=" --shots shots/
```

## How it was built

Claude designed the architecture and wrote the CPU, PPU, bus/DMA timing, the test harness, the audio
calibration against the hardware recording and the integration. Codex (run as a background worker) wrote
the APU, most mapper boards, the desktop and web frontends, save states, the Zapper and Arkanoid
controllers and the NTSC filter, fixed the APU/DMA AccuracyCoin items, and performed an independent code
review whose findings were fixed. Every change was gated on the test ROMs above. See the commit history
for the full timeline.

Test ROMs are third-party works and are not included in this repository. The only ROM in it is
`games/star-basket/star-basket.nes`, which is original and built from the source next to it.

License: MIT.

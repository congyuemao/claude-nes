<div align="center">

<img src="docs/assets/banner.svg" alt="claude-nes" width="100%">

**A cycle-accurate NES / Famicom emulator, written from scratch in Rust by AI, in one night.**<br>
一个由 AI 在一夜之间从零写出的周期级精确红白机模拟器 · **[中文说明](docs/README.zh-CN.md)**

[![tests](https://github.com/congyuemao/claude-nes/actions/workflows/ci.yml/badge.svg)](https://github.com/congyuemao/claude-nes/actions/workflows/ci.yml)
[![release](https://img.shields.io/github/v/release/congyuemao/claude-nes?color=f4a340)](https://github.com/congyuemao/claude-nes/releases)
[![license: MIT](https://img.shields.io/badge/license-MIT-3fbf3f)](LICENSE)
![made with Rust](https://img.shields.io/badge/made%20with-Rust-b7410e?logo=rust)
![WebAssembly](https://img.shields.io/badge/WebAssembly-player-654ff0?logo=webassembly&logoColor=white)
![platforms](https://img.shields.io/badge/runs%20on-Windows%20·%20macOS%20·%20Linux%20·%20browser-16205a)

### [▶ Play in your browser](https://congyuemao.github.io/claude-nes/) &nbsp;·&nbsp; [⬇ Download](https://github.com/congyuemao/claude-nes/releases/latest) &nbsp;·&nbsp; [📊 Scorecard](#-scorecard) &nbsp;·&nbsp; [🌙 The one-night story](#-the-one-night-story)

<img src="docs/assets/hero.gif" width="512" alt="Star Basket, the original game built into the player, running in claude-nes: title screen, then the autopilot demo">

<sub>Star Basket (接星星), an original game Claude also wrote for the player. Your own `.nes`, `.fds` or `.zip` files run in your browser and are never uploaded.</sub>

</div>

<br>

<table align="center">
<tr>
<td align="center"><h2>8991 / 8991</h2>nestest CPU log lines,<br>cycle counts included</td>
<td align="center"><h2>147 / 147</h2>AccuracyCoin<br>hardware-verified tests</td>
<td align="center"><h2>231 / 231</h2>scored ROM tests<br>(blargg, kevtris, …)</td>
<td align="center"><h2>1,931 / 1,933</h2>licensed cartridges reach<br>a correct screen</td>
</tr>
</table>

## ✨ Highlights

- ⏱️ **Cycle-accurate.** The CPU runs bus cycle by bus cycle and the PPU dot by dot on one master clock, with
  DMA stealing cycles the way the hardware does: 231/231 scored ROM tests, 147/147 AccuracyCoin.
- 🧩 **124 mappers, the Famicom Disk System and the Vs. arcade cabinet.** Every board in the BootGod NesCartDB,
  from NROM to MMC5, plus disk sides that change by themselves when a game asks for another.
- 🔊 **Sound calibrated against a real console.** Mean relative level error of 4.4 % across 36 tones,
  [band-limited downsampling](docs/audio-resampling.md),
  and expansion audio from FDS, VRC6, VRC7 (FM), Sunsoft 5B, Namco 163 and MMC5.
- 📺 **CRT look on request.** An NTSC composite-signal decoder, with the 30 Hz color-fringe flicker of real
  hardware blended away so it stays still on an LCD.
- 🌐 **Anywhere.** A 1-file web player (WebAssembly, no install), and desktop builds for Windows, macOS and Linux.
- 💾 **Saves that travel, and stay.** Start a game in the browser, export the save, carry on in the desktop
  player, and bring it back. The same game open twice, a full disk or a crash in the middle of saving: the save
  you had is still there.
- 🎮 **The details.** Save states, battery saves, Zapper, Arkanoid paddle and the Family BASIC keyboard, two
  gamepads, touch controls on phones, fast-forward.
- 🔁 **Every number is reproducible, and says what it is worth.** CI reruns all the tests on every push, with fixed
  versions of every test ROM, and tells what a ROM decided itself from what we measured or compared.

<p align="center">
<img src="docs/assets/crt.png" width="760" alt="The Star Basket logo as plain pixels (left) and through the NTSC composite filter (right)"><br>
<sub>Plain pixels (left) and the NTSC composite filter (right, <kbd>F9</kbd> on desktop).</sub>
</p>

## 🌙 The one-night story

An experiment: can AI write software that is hard to get right and easy to check? An NES emulator is both.
Hundreds of test ROMs grade it, and any game shows at a glance whether it works.

| | |
|---|---|
| **2026-12-08 16:48 UTC** | GitHub records the repository's creation. |
| **+10 h 53 min** | Last change before **[v0.1.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.1.0)**, frozen as the one-night version ([play it](https://congyuemao.github.io/claude-nes/v0.1.0/)). |
| **+about 8 h more** | **[v0.2.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.2.0)**: the Famicom Disk System and the licensed-library results ([play it](https://congyuemao.github.io/claude-nes/v0.2.0/)). |
| **+about 15 h more** | **[v0.3.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.3.0)**: a cleanup for maintainability, with the same results and about 3 % more speed ([play it](https://congyuemao.github.io/claude-nes/v0.3.0/)). |
| **+about 14 days more** | **[v0.4.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.4.0)**: about three times as fast with the same results, saves that move between the browser and the desktop, and no more whine ([play it](https://congyuemao.github.io/claude-nes/v0.4.0/)). |
| **+about 3 days more** | **[v0.5.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.5.0)**: four rounds of independent review by Codex and other AIs, checked and fixed. Saves that nothing overwrites silently, stricter tests, and dozens of games that start, look right or keep their saves for the first time ([play it](https://congyuemao.github.io/claude-nes/v0.5.0/)). |
| **since** | Polishing on `main`. Every release stays playable at its own address. |

**Claude** (Anthropic) designed the architecture and wrote the CPU, PPU, bus and DMA timing, the test
harness, the audio calibration against the hardware recording and the integration. **Codex** (OpenAI), run
as a background worker, wrote the APU, most mapper boards, the desktop and web front ends, save states, the
Zapper and Arkanoid controllers and the NTSC filter, fixed the APU/DMA AccuracyCoin items, and reviewed the
code independently; its findings were fixed. Every change was gated on the test ROMs below. The commit
history has the full timeline.

## 📊 Scorecard

Every number below is reproducible: run `scripts/fetch-test-roms.sh`, then the commands in
[Reproduce](#-reproduce). CI runs all of them on every push and publishes the full tables in the job
summary. Failures are listed, not hidden.

| Benchmark | Result | Notes |
|---|---|---|
| **nestest** (CPU, official + unofficial opcodes) | **8991 / 8991 log lines match**, including cycle counts | compared line by line against the reference log |
| **Test ROM suite** (blargg, kevtris, bisqwit, etc.) | **231 / 231 scored tests pass** | 228 different ROMs, some with several inputs; one more is only observed |
| **[TASVideos NES accuracy tests](https://tasvideos.org/EmulatorResources/NESAccuracyTests)** (156 ROMs) | **155 of 156 pass, locally; 1 is not scored** | not an official score. 134 judge themselves, 2 print values their documentation gives; 9 only make sound and are measured by us, 10 only draw and are compared with a picture we checked by eye. v0.4.0 said 156 / 156. But 4 mixer ROMs counted as passed because they had finished, which proves nothing (now their sound is measured), and [`scanline`](tests/FRAMES.md) shows traces of its error marks in one frame of four; the list has two real consoles failing it too, so it is only observed |
| **AccuracyCoin** (147 hardware-verified tests) | **147 / 147** | version `a4807f1` (2026-12-03), ROM SHA-1 `e7d784e0...` |
| **Holy Mapperel** (board tests: banking, WRAM, CHR RAM/ROM, IRQ) | **40 / 40 pass** | every configuration in release v0.02 |
| **Sound vs. a real console** (volume_tests, 36 tones) | **4.4 % mean level error** against the NES-001 hardware recording | largest 11.5 % (17.8 % with the short noise); [tone by tone](docs/sound-levels.md). Recordings bundled with the test, made with ~2010 emulator versions: FCEUX 9.5 %, Nintendulator 17 % |
| **Mapper coverage** | **124 iNES mappers, the Famicom Disk System and the Vs. UniSystem** | every board used by the 2,028 licensed and 121 unlicensed cartridge dumps in the BootGod NesCartDB 2017 snapshot (100 %) has an implementation, plus V.R. Technology OneBus (NES 2.0 mapper 256), Bandai Karaoke Studio (188) and the AA6023 of modern re-releases (268); see limitations |
| **The licensed Famicom/NES library** (a public collection of 1,251 titles the project owner downloaded: 1,933 cartridge dumps and 264 Famicom Disk System disks; not in this repository) | **1,931 / 1,933 cartridges and 263 / 264 disks reach a correct-looking screen** | 30 s per cartridge and 2 min per disk with scripted Start/A presses; every final screenshot checked by eye (with three helper agents; everything they flagged re-checked). Disk sides change automatically. Start-up and first screens only, not play-throughs. For v0.5.0 the first 10 s of every cartridge and 20 s of every disk were compared with v0.4.0, frame by frame, and what differed was looked at again. The failures are listed under limitations |
| **392 Chinese-translated commercial games** (a public collection the project owner downloaded; not in this repository) | **391 / 392 reach a correct-looking screen** | 30 s per game with scripted Start/A presses, then every screenshot checked by eye. This checks start-up and the first screens, not full play-throughs. The failure is listed under limitations |
| Expansion audio | Famicom Disk System (wavetable with modulation), VRC6, VRC7 (FM), Sunsoft 5B, Namco 163, MMC5 | |
| Speed | 10-15x real time natively for most games (640-900 fps with sound on the author's PC; MMC5 games about 380), 430-560 fps in a browser (WebAssembly) | full accuracy; real time is 60 fps |

<details>
<summary><b>Test ROM suite by category, and what is not scored</b></summary>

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
| APU mixer (noise): it must fade in and out without a tone, at the right level and with the right bits | pass, by [a measurement of our own](docs/noise-test.md) based on the program and the published mixer formulas |
| DMC retention, latency, status and IRQ | all pass, by [our own waveform criteria](docs/dmc-tests.md) based on blargg's published hardware tests |
| APU channel balance against a hardware recording (volume_tests) | pass (4.4 % mean error, limit 6 %; no tone more than 20 % off, the short noise excepted) |
| DMA (sprdma_and_dmc_dma, DMC DMA during reads) | all pass |
| Controllers: read_joy3 with scripted button presses, Arkanoid paddle (PaddleTest3) with a scripted knob | all pass |
| MMC3 / MMC3A / MMC6 IRQ (mmc3_test, mmc3_test_2, mmc3_irq_tests) | all pass |
| PPU / video demos (nmi_sync, scrolltest, palettes, dpcmletterbox, mmc5exram, nestest menu, tvpassfail with the NTSC filter) | all pass; [several frames of each](tests/FRAMES.md), checked by eye against the ROM's documentation, then locked by CRC. That guards against changes; it is no evidence from hardware |
| Holy Mapperel board tests (40 configurations) | all pass |

**What a pass is worth.** The suite and the TASVideos list together use 235 different ROMs:

| ROMs | Who decides |
|---|---|
| 212 | the ROM itself, through blargg's `$6000` protocol or a verdict on the screen |
| 2 | the ROM prints a value; its documentation says which are right (`accept=`) |
| 9 | we measure the sound (DMC, mixer and volume tests); the ROM cannot hear itself |
| 11 | the picture is the one we checked by eye and recorded ([which, and what the check can't see](tests/FRAMES.md)) |
| 1 | nobody: `scanline.nes` is only observed |

The runner is strict about it: a misspelt tag, a missing file, a report that could not be written, a list without
scored tests, a console that has locked up, or a program that ends without saying "passed" never count as a pass.
Every test file is a [fixed version from a known source](tests/SOURCES.md) and is checked against
[a recorded SHA-256](tests/inputs.sha256) before CI runs it.

Three MMC3-family test ROMs (`6-MMC3_alt`, `5.MMC3_rev_A`, `6-MMC6`) test chip revisions that their iNES
headers cannot name. Like the game databases in other emulators, [crates/nes-cart/src/db.rs](crates/nes-cart/src/db.rs)
identifies them by CRC32 and sets the revision. NES 2.0 headers can name it directly (submapper 4 / 1).

</details>

<details>
<summary><b>How old iNES 1.0 headers are handled</b> (what the game collections needed, without changing any accuracy result)</summary>

Chinese translations and hacks were tested on emulators that are more forgiving than the original chips,
and they ship with old iNES 1.0 headers. For iNES 1.0 headers only, the emulator gives them what tracing
them showed they need. MMC3 PRG banks decode all 8 bits above 512 KiB (as FCEUX and Mesen do), and an image
whose size is not a power of two is decoded as a large chip plus a smaller one mirrored through the upper half.
The MMC3 `$A001` RAM switch is ignored (as FCEUX does), and 4 KiB of RAM answers at `$5000-$5FFF`. On 1 MiB
images, bit 2 of a write to `$5000` selects the upper 512 KiB (the engine of the 1 MiB RPG translations).
GxROM and BNROM have no bus conflict. NES 2.0 headers keep the exact hardware behaviour. For MMC1, the
SUROM outer-bank wiring applies only to 512 KiB images: sizes between 256 and 512 KiB exist only as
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
image), battery RAM of mapper 153 starting as `$FF`. A 70 or 80 image whose first writes set the mirroring bit is really a 152 or 207. A
header that claims more CHR ROM than the file has gets repeating banks. Headers that do not name the TV system
are taken as PAL when the file name carries a tag of a PAL country, such as "(E)", "(Europe)", "(F)" or "(A)";
238 dumps in the collection have one.

What cannot be told from the game comes from [a database of known dumps](crates/nes-cart/src/db.rs), by
CRC32, as in other emulators. It has the batteries that old headers forgot (until v0.5.0 more than 50 licensed
games of the collection, Dragon Quest IV and Ys III among them, never kept a save), MMC1 boards with 16 or
32 KiB of RAM, chips of the first MMC1 revision, wrong mirroring bits, the Famicom's own Arkanoid paddle, Vs.
cabinets, two Chinese games made for PAL consoles, and one game that hangs when the console's memory is all
zeros at power-on. The sources are the NesCartDB, the NES 2.0 header database and MAME; NES 2.0 headers are never
overridden.

</details>

### Known limitations

- This repository contains no commercial games. The licensed library was started, not played through. Two
  cartridge files do not reach a correct screen, both damaged: "Mario Bros. (W) [HL]" has no header, "Galaxian (J)
  (Evercade) [b1]" has the wrong one. One disk doesn't either: Baltron, a pirate conversion of the cartridge, freezes
  a second into the game, because its copy protection looks for values in memory that nothing on the disk or in the
  BIOS puts there. The cartridge version works.
- Of the 392 Chinese translations, 超级贪吃蛇 hangs: reading the controller, it writes to `$4017` by mistake and
  switches the APU frame interrupt on, which it never acknowledges, so it would hang on a real console too.
  吞食天地2 draws more new characters per frame than even a PAL console has time for and can leave a stray tile.
  龙珠英雄 is only known to work up to the publisher's code entry, which needs the manual.
- Vs. System: games for one console work (three were tried: Ninja Jajamaru-kun, Star Luster, TKO Boxing). The
  DualSystem, which has two, does not, and neither does the light gun of the cabinet. PlayChoice-10 dumps play as
  the ordinary game inside.
- Mapper 268 was tried with three games on two of its boards; the rest follows its documentation and unit tests.
- UNROM 512 (mapper 30, homebrew only): games that save by writing to the cartridge's flash chip can't, and may wait
  for it forever. CHR RAM with a battery is only saved on the one commercial board that has it (RacerMate).
- Mapper support in general is verified by unit tests, test ROMs and the start-up checks above, which is not the
  same as every game having been played.
- `Stars SE` (2000 demo) hangs: its ripped music driver executes `CLI` while the APU frame IRQ is
  pending and its IRQ handler never acknowledges it. Any emulator that implements frame IRQs does the same.

## 🎮 Play

**In the browser:** open **<https://congyuemao.github.io/claude-nes/>** (rebuilt from `main` whenever its tests have passed)
and click **Play Star Basket**, or open or drop a `.nes`, `.fds` or `.zip` file. On phones a touch pad
appears under the picture and stays in fullscreen: slide on the D-pad to change direction, touch its corners
for diagonals, and press between B and A for both.

**On the desktop:** download a build for Windows, macOS or Linux from
[Releases](https://github.com/congyuemao/claude-nes/releases), or run
`cargo run --release -p nes-desktop -- path/to/game.nes`, and drag games onto the window.

| | Desktop | Browser |
|---|---|---|
| D-pad / A / B | arrows / <kbd>X</kbd> / <kbd>Z</kbd> | arrows or WASD / <kbd>X</kbd> or <kbd>K</kbd> / <kbd>Z</kbd> or <kbd>J</kbd> |
| Start / Select | <kbd>Enter</kbd> / <kbd>Shift</kbd> | <kbd>Enter</kbd> / <kbd>Shift</kbd> |
| Player 2 | <kbd>I</kbd><kbd>J</kbd><kbd>K</kbd><kbd>L</kbd>, <kbd>N</kbd> / <kbd>M</kbd>, <kbd>Space</kbd>, right <kbd>Ctrl</kbd>, or a second gamepad | a second gamepad |
| Pause / reset / fast-forward | <kbd>P</kbd> / <kbd>Ctrl</kbd>+<kbd>R</kbd> / hold <kbd>Tab</kbd> | <kbd>P</kbd> / <kbd>Ctrl</kbd>+<kbd>R</kbd> / hold <kbd>Tab</kbd> (up to 4x, muted) |
| Save / load state | <kbd>F5</kbd> / <kbd>F8</kbd>, slots <kbd>1</kbd>–<kbd>4</kbd>, saved as `<rom>.state<N>` | <kbd>F5</kbd> / <kbd>F8</kbd>, one slot per game in the browser |
| Move a save | files next to the game; drop a `.sav` or `.state1` on the window to import one | **Take your save with you**: export and import, or drop the file on the page |
| Zapper / Arkanoid paddle | <kbd>F6</kbd> cycles port 2; aim or turn with the mouse, click to fire | **Input** menu; aim or turn with mouse or touch |
| Family BASIC keyboard | connected when the game needs it, and types right away; <kbd>F12</kbd> gives the keys back | the same; <kbd>Esc</kbd> leaves the screen |
| Vs. arcade games | Select drops a coin, Start begins | the same |
| Disk side | <kbd>F7</kbd> | **Disk · Flip** |
| NTSC filter | <kbd>F9</kbd> | **Display → NTSC filter (CRT 滤镜)** |
| Fullscreen | <kbd>F11</kbd> or <kbd>Alt</kbd>+<kbd>Enter</kbd> | the fullscreen button |

**Taking a save along.** The browser exports two kinds of file, named after the game: this very moment
(`Game.nes.state1`) and what the game itself saved (`Game.nes.sav`). Put them next to the game file and the
desktop player finds them: the `.sav` at once, the `.state1` with <kbd>F8</kbd>. The other way round, drop the
desktop player's files on the page with the game open. A state of another game, a damaged one or one from a newer
version is refused and changes nothing, and so is the save of another disk. A cartridge's `.sav` does not say which
game it belongs to, so that one is taken, and the save before it is kept. Most other emulators read the `.sav` too (many expect the name
`Game.sav`), except for disk games.

**No save is overwritten silently.** Whatever takes the place of a save, the one before it is kept:

| | Desktop, next to the game | Browser, under **Earlier saves** |
|---|---|---|
| The same game is open twice | the first to save keeps `Game.nes.sav`; the other says so once and goes on in `Game.nes (copy 1).sav` | both saves stay, and the page asks which one to go on with |
| An import | the old save becomes `Game.nes.sav.bak`, `.bak2`, … | in the list |
| Loading a state that brings an older in-game save | `Game.nes (replaced 1).sav` is the newest of five | in the list |
| <kbd>F5</kbd> over a state | `Game.nes.state1.bak`, unless this window saved it | in the list |
| Saving fails (full disk, read-only folder, storage turned off) | a message, another try every 10 seconds, and when you leave a copy under another name, if need be in Documents | a message, and another try with every autosave |

To go on from one of these files, open the game and drop the file onto the window; in the browser, choose
**Restore**. The list there holds ten saves and five states of each game. Players up to v0.4.0 know nothing of
all this: while one of them is open next to the new one, it still writes without looking.

**Famicom Disk System** (`.fds`): the disk system's BIOS is Nintendo's and is not included. Put your own
`disksys.rom` (8 KiB) next to the game or next to `claude-nes`; the browser asks for it once and keeps it
until you replace or remove it.
Sides change by themselves. When a game keeps looking at the drive, the emulator changes the disk in a copy of the
console running beside it, and does it for real only if that shows that the game is waiting for another side. This
can take a few seconds; <kbd>F7</kbd> or **Flip** changes it at once. Games save by writing to the disk, kept as
`<game>.fds.sav` (desktop) or in the browser. An `.fds` file with a header and one without are the same disk:
they share states, and in the browser the one without a save goes on from the other's. If both have one, new
progress in the other is under **Earlier saves**.

**NTSC filter:** the decoder outputs 512 × 240 samples with 8:7 NES pixel proportions by default; the
browser's **8:7 pixels** switch overrides the aspect. With rendering on, the console's color carrier
alternates between two phases every frame, so the color fringes flip 30 times a second. A CRT viewer's eye
blends them; on an LCD they shimmer. Both players therefore show each frame blended with the previous
frame's phase, which is steady. Add `--ntsc` to `nes-headless shot` to capture the single-frame signal.

Quick saves use CNES v4 to preserve pending audio corrections. The player reads v2 and v3 saves.
Players up to v0.3.0 cannot open v4 quick saves. On the desktop, use another slot (1-4) if you still switch
between versions. The web player has one quick save per game, shared by every version on the site, so saving
in the new player replaces the one the old pages read. The format of battery saves is unchanged, but some
cartridges now save all of their memory: MMC5 with an iNES 1.0 header and Datach since v0.4.0, four MMC1 games (Final
Fantasy I & II, both versions of Best Play Pro Yakyuu Special, and Dezaemon) since v0.5.0. Their old, shorter files
still load, while v0.3.0 cannot load the new ones in the browser. Earlier CNES v1 quick saves require the
previous player.

v0.5.0 reads the quick saves of v0.2.0 to v0.4.0, except of three arcade games with a protection chip, which those
could not play. v0.4.0 reads those of v0.5.0 except for games that got more memory, a keyboard or an arcade cabinet,
and disks with a side in the middle that can't be read.

## ⭐ Built-in game: Star Basket (接星星)

So that the web player has something to play without your own files, Claude also wrote an original NES game
for it from scratch: [games/star-basket](games/star-basket). Catch the falling stars in your basket, dodge the
meteors and climb nine levels. It has a title screen with a hand-drawn Chinese title, its own song and sound
effects, a high score kept in battery-backed RAM, pause, and an arcade-style demo in which an autopilot plays.

Everything in it was made for this repository: the 6502 assembly program, the tile art and font, the screen
layouts, the song, and the small two-pass 6502 assembler that builds it. Rebuilding needs only Python
(`python games/star-basket/build.py`). CI rebuilds it, checks that the result matches the committed ROM byte
for byte, and replays the demo and a scripted game against frame checksums (`tests/games.txt`). These checks
are not counted in the accuracy scorecard.

## 🏗️ Architecture

```mermaid
flowchart LR
    desktop["nes-desktop<br/>SDL3 player"] --> core
    web["nes-web<br/>WebAssembly player"] --> core
    headless["nes-headless<br/>tests · screenshots · scans"] --> core
    core["nes-core<br/>CPU · PPU · bus · DMA<br/>game loading"] --> apu["nes-apu<br/>sound"]
    core --> cart["nes-cart<br/>ROM headers · 124 mappers<br/>Famicom Disk System"]
```

| crate | purpose |
|---|---|
| `nes-core` | 2A03 CPU (bus-cycle accurate), 2C02 PPU (dot accurate), master-clock timing, OAM/DMC DMA, save states, controllers, NTSC decoder, and `load_game`: the one way every front end turns a file into a running console |
| `nes-apu` | APU channels, frame counter, DMC, non-linear mixer, resampler |
| `nes-cart` | iNES / NES 2.0 parsing, bank mapping, mapper boards, expansion audio, the Famicom Disk System |
| `nes-headless` | test-ROM grading and suites, nestest, AccuracyCoin, screenshots, folder scans, debugging traces |
| `nes-desktop` | SDL3 desktop player |
| `nes-web` | WebAssembly player (no wasm-bindgen; plain C ABI) |

`games/star-basket` holds the built-in game, its art and music generator, and its assembler.

<details>
<summary><b>How it can be exact and still fast</b></summary>

The simplest exact emulator runs everything in step: three PPU dots and one APU cycle for every CPU cycle. Up
to v0.3.0 this one did. Now a part may fall behind as long as nobody could tell.

- **The PPU catches up when someone looks**: at a register access, a write to the board, or the start or end of
  vertical blanking. It then draws whole tiles at a time. If the CPU changed something in the middle of a line, it
  goes back to one dot at a time around that point.
- **Boards say what they need** (`Mapper::hooks`). Most have no IRQ counter and no sound chip and are not asked in
  every cycle. The MMC3 counts scanlines by watching the PPU's address lines, so it reports how many lines are
  left before it could interrupt, and the PPU is caught up by then.
- **The APU skips the cycles in which it only counts down.**

"Nobody could tell" is tested, not assumed. Unit tests run each shortcut against the plain version, dot by dot,
with random register writes at random moments, and compare the whole internal state; random programs do the same on
every supported board. Each release is compared with the one before on 2,589 games (10 seconds per cartridge, 20 per
disk): every frame, every sound sample, moving each game through save states on the way.

</details>

## 🔬 Reproduce

```sh
sh scripts/fetch-test-roms.sh
cargo build --release -p nes-headless
./target/release/nes-headless inputs tests/inputs.sha256       # are these the files the results are about?
./target/release/nes-headless inventory tests/suite.txt tests/tasvideos.txt
./target/release/nes-headless nestest test-roms/ntr/other/nestest.nes test-roms/ntr/other/nestest.log
./target/release/nes-headless suite tests/suite.txt
./target/release/nes-headless suite tests/tasvideos.txt
# With Action 53 compo19.nes in test-roms/homebrew/a53-19/ as well:
cargo test --release -p nes-core --test input_roms -- --ignored
./target/release/nes-headless statetest games/star-basket/star-basket.nes 600
./target/release/nes-headless accuracycoin test-roms/accuracycoin/AccuracyCoin.nes tests/accuracycoin_tests.tsv
# The built-in game: rebuild from source and compare, then replay its checks.
python games/star-basket/build.py --check
./target/release/nes-headless suite tests/games.txt
# Unit tests, the browser player's, and those that play the built pages in a real browser (needs Playwright).
cargo test --workspace
node --test web/tests/*.test.js
node scripts/build-web.mjs && cd web/e2e && npm ci && npx playwright install chromium && npm test && cd ../..
# Any folder of your own games (found by their headers, any file name): start-up check with screenshots.
./target/release/nes-headless scan <folder> --frames 1800 --input "300=T;306=;600=T;606=;900=A;906=;1200=T;1206=" --shots shots/
```

`nes-headless` with no arguments lists every command, including frame sequences (`shot --every`), audio
recording to WAV and instruction traces.

Test ROMs are third-party works and are not included in this repository. The only ROM in it is
`games/star-basket/star-basket.nes`, which is original and built from the source next to it.

**License:** MIT.

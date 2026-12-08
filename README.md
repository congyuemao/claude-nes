# claude-nes

A cycle-accurate NES / Famicom emulator written from scratch in Rust by **Claude** (Anthropic's AI),
with OpenAI **Codex** as a helper and independent reviewer. Built in one night (2026-12-09).

一个从零开始、由 AI（Claude）在一夜之间编写的周期级精确红白机模拟器。Codex 作为助手和独立审查者参与。[中文说明](docs/README.zh-CN.md)

[![tests](https://github.com/congyuemao/claude-nes/actions/workflows/ci.yml/badge.svg)](https://github.com/congyuemao/claude-nes/actions/workflows/ci.yml)

## Scorecard / 成绩单

Every number below is reproducible: run `scripts/fetch-test-roms.sh`, then the commands in
[Reproduce](#reproduce). CI runs all of them on every push and publishes the full tables in the job
summary. Failures are listed, not hidden.

| Benchmark | Result | Notes |
|---|---|---|
| **nestest** (CPU, official + unofficial opcodes) | **8991 / 8991 log lines match**, including cycle counts | compared line by line against the reference log |
| **Test ROM suite** (blargg, kevtris, bisqwit, etc.) | **157 / 157 scored tests pass** | 165 ROMs run; see categories below |
| **Holy Mapperel** (board tests: banking, WRAM, CHR RAM/ROM, IRQ) | **40 / 40 pass** | every configuration in release v0.02 |
| **AccuracyCoin** (147 hardware-verified tests) | **133 / 147** | version `a4807f1` (2026-12-03); remaining 14 are listed below |
| **Mapper coverage** | **108+ iNES mappers** | covers **99.8 %** of the 2,028 licensed cartridge dumps in the BootGod NesCartDB 2017 snapshot (2,282 of 2,286 games); 90.9 % of unlicensed dumps |
| Expansion audio | VRC6, VRC7 (FM), Sunsoft 5B, Namco 163, MMC5 | |
| Speed | ~350 fps native, ~236 fps in a browser (WebAssembly) | real time is 60 fps |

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
| DMA (sprdma_and_dmc_dma, DMC DMA during reads) | all pass |
| MMC3 IRQ (mmc3_test_2, mmc3_irq_tests) | all pass for the MMC3B/C revision |

Not scored, and why:

- `dmc_tests/*` (4) and `dmc_dma_during_read4/{dma_2007_read,double_2007_read}` (2): these ROMs print
  raw values without a pass/fail criterion. They run without errors.
- `mmc3_test_2/6-MMC3_alt` and `mmc3_irq_tests/5.MMC3_rev_A`: they test the *older* MMC3A chip, whose
  IRQ behavior is mutually exclusive with the MMC3B/C behavior tested by their siblings (which pass).
  MMC3A behavior is used when a NES 2.0 header says submapper 4.

### AccuracyCoin: what still fails

All failures are deep PPU-internals research tests from 2025: `$2002 flag timing`, `Arbitrary sprite zero`
(misaligned OAM case), `Misaligned OAM behavior`, `OAM corruption`, `$2004 stress`, `$2007 stress`,
`Stale BG shift registers`, `BG serial in`, `ALE + read`, `Hybrid addresses`, `Sprites on scanline 0`,
`Stale sprite shift registers`, `Frozen OAM2 increment`, `Misaligned OAM2 address`.

### Known limitations

- Commercial games were not available to the author, so mapper support is verified by unit tests, test
  ROMs and freely distributable homebrew/demos, not by playing the commercial library.
- Famicom Disk System, Vs. System and PlayChoice-10 are not supported yet.
- No save states yet.
- `Stars SE` (2000 demo) hangs: its ripped music driver executes `CLI` while the APU frame IRQ is
  pending and its IRQ handler never acknowledges it. Any emulator that implements frame IRQs does the same.

## Play

- **Desktop**: `cargo run --release -p nes-desktop -- path/to/game.nes` (or drag a ROM onto the window).
  Arrows = D-pad, X = A, Z = B, Enter = Start, Shift = Select, P = pause, Ctrl+R = reset, Tab = fast-forward.
- **Browser**: `node scripts/build-web.mjs`, then serve `dist/web/` or open `dist/web-single/index.html`.

## Layout

| crate | purpose |
|---|---|
| `nes-core` | 2A03 CPU (bus-cycle accurate), 2C02 PPU (dot accurate), master-clock timing, OAM/DMC DMA |
| `nes-apu` | APU channels, frame counter, DMC, non-linear mixer, resampler |
| `nes-cart` | iNES / NES 2.0 parsing, bank mapping, 100+ mapper boards, expansion audio |
| `nes-headless` | test-ROM runner, nestest comparison, AccuracyCoin runner, screenshots, ROM scanner |
| `nes-desktop` | SDL3 desktop player |
| `nes-web` | WebAssembly player (no wasm-bindgen; plain C ABI) |

## Reproduce

```sh
sh scripts/fetch-test-roms.sh
cargo build --release -p nes-headless
./target/release/nes-headless nestest test-roms/ntr/other/nestest.nes test-roms/ntr/other/nestest.log
./target/release/nes-headless suite tests/suite.txt
./target/release/nes-headless accuracycoin test-roms/accuracycoin/AccuracyCoin.nes tests/accuracycoin_tests.tsv
```

## How it was built

Claude designed the architecture and wrote the CPU, PPU, bus/DMA timing, the test harness and the
integration. Codex (run as a background worker) wrote the APU, most mapper boards, the desktop and web
frontends, fixed the APU/DMA AccuracyCoin items, and performed an independent code review whose findings
were fixed. Every change was gated on the test ROMs above. See the commit history for the full timeline.

Test ROMs are third-party works and are not included in this repository.

License: MIT.

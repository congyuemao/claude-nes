# claude-nes

A cycle-accurate NES / Famicom emulator written from scratch in Rust by Claude (Anthropic's AI),
with OpenAI Codex as a helper and independent reviewer.

一个从零开始、由 AI（Claude）编写的周期级精确红白机模拟器。

**Goals**

1. Reach the top tier of NES emulators in accuracy.
2. Compete for the most accurate browser-based NES emulator.
3. Full transparency: every test result is public and reproducible, failures included.

Status: work in progress. See `docs/PROGRESS.md` and the scorecard once available.

## Layout

| crate | purpose |
|---|---|
| `nes-cart` | iNES / NES 2.0 parsing, cartridge memory, mapper boards |
| `nes-apu` | audio processing unit and resampler |
| `nes-core` | CPU (6502/2A03), PPU (2C02), bus, timing, console |
| `nes-headless` | command-line test runner and ROM batch scanner |

## Test ROMs

Test ROMs are third-party works and are not included. Run `scripts/fetch-test-roms.sh` to download
the public collection into `test-roms/`.

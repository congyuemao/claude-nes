# Where the test inputs come from

None of these files are part of this repository, except Star Basket and the files in this folder.
`sh scripts/fetch-test-roms.sh` downloads them, always the versions below, and compares every file the
tests use with [inputs.sha256](inputs.sha256). `nes-headless inputs tests/inputs.sha256` checks them again
at any time. The licence column repeats what the files themselves say; "none stated" means that no licence
was found next to them, so they are downloaded from their public place and not passed on.

| Folder in `test-roms/` | From | Version | Licence |
|---|---|---|---|
| `ntr/` | <https://github.com/christopherpow/nes-test-roms>, a collection of tests by many authors (below) | commit `95d8f621ae55cee0d09b91519a8989ae0e64753b` | none stated for the collection |
| `accuracycoin/` | <https://github.com/100thCoin/AccuracyCoin>, by Chris Siebert | commit `a4807f1cd4d0ef47e86a599b9acc04e5d09ab1b7` (2026-12-03) | MIT (`LICENSE`) |
| `holy-bin/` | <https://github.com/pinobatch/holy-mapperel>, by Damian Yerrick | release v0.02, `holy-mapperel-bin-0.02.7z`, SHA-256 `70f85671e21f293599baebb662faeb06a4c04e9c9ceb283d96d4197f09e4ce7a` | zlib (`README.md`, "Legal") |
| `extra/` | <http://www.slack.net/~ant/nes-hacks/full_nes_palette.nes>, from Shay Green's (blargg's) pages | SHA-256 `715494583c17c3884923e47032374da12f0a8aac3b5e68dc59a29fd02f005033` | none stated |

Inside `ntr/`, as far as the files name their authors:

| Folders | Author | Licence |
|---|---|---|
| `apu_*`, `blargg_*`, `branch_timing_tests`, `cpu_dummy_reads`, `cpu_interrupts_v2`, `cpu_reset`, `cpu_timing_test6`, `full_palette`, `instr_*`, `nes_instr_test`, `mmc3_*`, `nmi_sync`, `oam_*`, `pal_apu_tests`, `ppu_open_bus`, `ppu_vbl_nmi`, `sprite_*`, `vbl_nmi_timing` | Shay Green (blargg) | none stated |
| `cpu_dummy_writes`, `cpu_exec_space`, `ppu_read_buffer` | Joel Yliluoma (Bisqwit), on blargg's framework | none stated |
| `dmc_dma_during_read4`, `read_joy3`, `sprdma_and_dmc_dma`, `dmc_tests` | no name in the files. The first three use blargg's framework; blargg published the fourth, see [docs/dmc-tests.md](../docs/dmc-tests.md) | none stated |
| `other/nestest.nes` with its log | Kevin Horton (`nestest.txt`) | none stated |
| `volume_tests` with the recording `nes-001.ogg` | Damian Yerrick | zlib-style (`README.txt`, "Legal") |
| `dpcmletterbox` | Damian Yerrick | all-permissive (`README.txt`, "Legal") |
| `vaus-test` (used by `crates/nes-core/tests/input_roms.rs`) | Damian Yerrick | all-permissive (`README.txt`) |
| `tvpassfail` | Damian Yerrick | copyright notice that asks not to distribute the preview (`README.txt`, "Legal") |
| `exram` | Quietust, with code by Kevin Horton (`mmc5exram.asm`) | none stated |
| `scanline` | no name in the files | none stated |
| `scrolltest` | Cadaver (`scroll.s`) | free to use, no warranty (`scroll.s`) |
| `PaddleTest3` | Aaron Bottegal (`Info.txt`) | free to use, contact the author; no licence |

Files in this folder that were made from these: `accuracycoin_tests.tsv` (test names and result addresses, from
`AccuracyCoin.asm`) and `volume_reference_nes001.txt` (levels measured from `volume_tests/recordings/nes-001.ogg`).

A new version of any input is a new test. To change one: change the version in `scripts/fetch-test-roms.sh` and
here, download it, run `sha256sum` for the changed lines of `inputs.sha256`, and look at every result again.

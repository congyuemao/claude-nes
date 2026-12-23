# Scoring blargg's four DMC ROMs

The v0.3.0 score was 152/156. These four ROMs timed out under the generic
text grader. The new `dmc=<case>` tag selects a local, NTSC-only measurement
of the PCM returned by the existing headless audio recorder. The test checks
observable transitions. The ROMs print no verdict, so the pass criteria are
this project's own, derived from the sources below. They do not certify
analogue fidelity or claim an official TASVideos score.

## Independent evidence

[Blargg's Detailed DMC Operation](https://www.slack.net/~ant/nes-emu/dmc/)
describes experiments on NES hardware, names these ROMs and shows output
traces. See [retention](https://www.slack.net/~ant/nes-emu/dmc/buffer_retained.gif),
[variable latency](https://www.slack.net/~ant/nes-emu/dmc/latency.gif) and
[status](https://www.slack.net/~ant/nes-emu/dmc/status.gif). The author
identifies the IRQ variant alongside the polling example. The page supplies
one shared status illustration, no separate IRQ capture and no raw PCM.
The clock and sample rules come from NESdev's [CPU](https://www.nesdev.org/wiki/CPU_ALL),
[DMC](https://www.nesdev.org/wiki/APU_DMC), [DMA](https://www.nesdev.org/wiki/DMA),
[IRQ](https://www.nesdev.org/wiki/CPU_interrupts) and
[mixer](https://www.nesdev.org/wiki/APU_Mixer) descriptions.
The numeric tolerances below are engineering allowances, not measurements read off the GIFs.

The [author's archive](https://www.slack.net/~ant/nes-emu/dmc/dmc_tests.tar.gz)
and [nes-test-roms at 95d8f62](https://github.com/christopherpow/nes-test-roms/tree/95d8f621ae55cee0d09b91519a8989ae0e64753b/dmc_tests)
have byte-identical files. SHA-256 of the complete iNES files follows.
The runner checks PRG CRC32 to guard against wrong inputs, including a swapped
poll/IRQ pair. No output checksum contributes to a pass.

```text
32aaccfa2fda811d1127feeaf4dcf36cf1803cca866800c71815dfb86254daae  buffer_retained.nes
346c182ce408280a4fb14513f18ae519b135136a250ed3738abc295a6a1b2208  latency.nes
ef18582e0625dfe522bdf2f8b0b16cd221c630940fbc97c52c8cf23832ce92bd  status.nes
81013c38721e966f037969aae7c66a5f904fc706f96437910b93f7262cb77a70  status_irq.nes
```

## Derivation

The programs write DAC 32, wait, call the test at $E122, wait again, restore
DAC 32 and play an unrelated pulse tone. The delay at $E104 has 18 inner
iterations of 9 cycles minus the final untaken branch cycle. With the outer
loop, JSR and RTS it costs 179A + 11 cycles. The common A=250 delay D is
44,761 cycles. The sample at $E040 consists of $55 bytes, least significant
bit first. $4013=1 selects 17 bytes. Rate 0 gives T=428 CPU cycles per bit,
about 239.14 microseconds. The first bit follows the next byte boundary by
one period. Allow T through 9T + 64 cycles from the start marker (or D),
including setup. Check every alternating step against the first with at most
four cycles of cumulative error, without fixing the initial clock phase.

* **buffer_retained** enables and immediately disables the reader. Require
  exactly eight steps before 2D, including the last negative step.
* **latency** writes 36 and 32 around each of four runs. The binary uses
  A=22 then A=43, not the equal delays of the second illustration. The
  marker intervals before DMA are 22×179+25 and 43×179+30 cycles. Allow
  24 and 64 cycles respectively for stalls and alignment, and 64 cycles
  for the initial call. A run spans a little over nine bit periods while
  enabled, so one or two byte boundaries can pass. Including the buffered
  byte this gives 16 or 24 bits, ending 8T to 16T after the stop mark
  (allow −8/+16 for the separate stop write and DMA). All first bits must
  share a phase modulo 8T within four cycles. An odd count before a stop
  changes the drop from four to six DAC levels and the next rise likewise.
* **status** polls bit 4 via BIT $4015 / BNE. Fetching the last byte leaves
  two bytes to play. Require 120 bits, a fall to DAC zero, and 16 more
  uninterrupted bits. Allow 8–22 cycles from bit 120 for the final DMA,
  polling phase (seven-cycle loop) and exit (BNE, LDA, STA). Expect the
  restore D cycles after the mark, allowing 256 cycles for overhead.
* **status_irq** sets $4010 to $80. Its IRQ vector points at $E12E
  (PHA, LDA #0, STA $4010, STA $4011, PLA, RTI). The same 120+16 split
  must have a 21–36 cycle lag, allowing for DMA, instruction completion,
  seven cycles of IRQ entry and 13 handler cycles through the DAC write.
  The mainline runs another fixed delay instead of polling. Expect restore
  at 3D ±256 cycles from initialisation, including DMA and IRQ overhead.

## Measurement limits

Five frames capture the last restore. The runner requests 1,789,773 Hz,
roughly one PCM sample per NTSC CPU cycle, to separate neighbouring events.
The nominal capture rate slightly exceeds the NTSC clock, so no decimation
occurs. The separate [playback tests](audio-resampling.md) cover downsampling.
The detector cancels the current 14 kHz filter pole in the first difference, groups
changes over three samples and ignores per-cycle drift below 0.0001.
This assumes the present filter chain. A changed filter needs review.
An unresolved coincidence between a marker and a bit can fail conservatively.

The initial 0→32 jump must occur within 200 cycles, magnitude 0.12–0.26.
With the nonlinear TND curve, that jump is about 18 times a 32→34 step.
Normalise by it, require ordinary steps of ±1 within 0.40, latency marker
sizes of 2 or 3 within 0.45, and status drop/restore sizes of 18 within 2.
These windows separate event classes and allow for the larger steps near
zero. They are unsuitable for arbitrary WAVs or absolute volume tests.

## Reproduce from the repository root

```sh
sh scripts/fetch-test-roms.sh
cargo test --locked --release -p nes-headless
cargo build --locked --release -p nes-headless
runner=./target/release/nes-headless
"$runner" suite tests/tasvideos.txt --filter dmc_tests --json dmc.json
"$runner" suite tests/tasvideos.txt --json tasvideos.json
"$runner" suite tests/suite.txt --json suite.json
```

Inspect the four `audio-dmc` rows and their `text` fields. Check that the
filtered run actually selected four scored ROMs. The generic `run` command
does not parse suite tags. The regular suite retains `apu_mixer/noise` as
informational. Its entry in the TASVideos list uses the ROM result protocol.

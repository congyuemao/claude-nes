# NES APU timing notes

## CPU integration

Call `clock()` once before each CPU bus access, including the CPU reset sequence and stolen DMA cycles. This implementation assigns cycle 0 to DMA get, then alternates put and get. Silicon can power up in either alignment. The CPU's DMA arbiter must use the same choice. [NESdev DMA](https://www.nesdev.org/wiki/DMA)

Poll `dmc_dma_pending()` after every clock and register write. A true result is the first eligible halt attempt. The CPU owns the request until it delivers a byte on the DMA get cycle. A refused halt, dummy cycle, alignment cycle, OAM overlap, or repeated CPU read belongs to the bus implementation. Once polled, the address is latched across those cycles. A stop/restart during a refused halt discards the old completion. Reset discards outstanding requests on both sides of the interface. [NESdev DMA](https://www.nesdev.org/wiki/DMA)

Bit 5 of `$4015` is zero in the returned byte. The CPU bus supplies its open-bus bit. A debugger can call `peek_status()` without acknowledging the frame IRQ. [NESdev APU status](https://www.nesdev.org/wiki/APU_Status)

`clock()` does nothing but count while no unit has an event coming (`quiet.rs`). Register accesses and DMA completion settle the counters themselves. Anything else that looks inside, such as saving the state, needs a `settle()` first. The resampler works the same way for runs of equal levels.

## Frame sequencer

The table gives elapsed CPU cycles from the effective sequencer reset. The three middle columns show quarter-only, quarter-plus-half, and four-step IRQ events. Each sequence wraps one cycle after its final quarter-plus-half clock.

| Region and mode | Quarter only | Quarter and half | IRQ set | Sequence period |
| --- | --- | --- | --- | --- |
| NTSC / Dendy, four steps | 7457, 22371 | 14913, 29829 | 29828–29830 | 29830 |
| NTSC / Dendy, five steps | 7457, 22371 | 14913, 37281 | — | 37282 |
| PAL, four steps | 8313, 24939 | 16627, 33253 | 33252–33254 | 33254 |
| PAL, five steps | 8313, 24939 | 16627, 41565 | — | 41566 |

A put-cycle `$4017` write takes effect three CPU cycles later. A get-cycle write takes four. Bit 6 inhibits IRQs and clears the flag at the write itself. Until the delayed reset, the old sequence can still clock the channels. Five-step mode issues a quarter and half strobe at the reset point. The implementation merges overlapping strobes to the same unit. [NESdev APU Frame Counter](https://www.nesdev.org/wiki/APU_Frame_Counter)

The length counters sample halt before the CPU write. A reload on a half clock is discarded when the counter was nonzero going into the clock, including a decrement from one to zero. A counter that was already zero accepts the full reload. Other effects of the register write, such as restarting an envelope, still occur. The reference cases are `blargg_apu_2005.07.30/source/10.len_halt_timing.asm` and `11.len_reload_timing.asm`. [NESdev APU Length Counter](https://www.nesdev.org/wiki/APU_Length_Counter)

During the three-cycle IRQ window, a simultaneous `$4015` read observes the set flag and arms a clear on the next get. A new set on that get wins. Thus on NTSC's short write alignment, a read at write + 29832 leaves the next absolute read set, while a read at +29833 clears it by the next absolute read. The test exercises the accesses in `apu_test/source/6-irq_flag_timing.s` on both alignments. [NESdev APU status](https://www.nesdev.org/wiki/APU_Status)

## Reset, regions and sound

- The first `clock()` after power or reset is a CPU reset bus cycle. With the seven CPU reset cycles counted, the first opcode follows the implicit `$4017` write by about ten clocks, within the range measured by `apu_reset`. A soft reset reapplies the last mode and IRQ-inhibit setting, disables the channels, clears IRQs, preserves the triangle DAC phase, and retains bit zero of the DMC DAC. The model uses deterministic initial timer phases and a noise shift-register seed of one. Hardware revisions and reset-pulse duration can affect initial divider state. [NESdev CPU power-up state](https://www.nesdev.org/wiki/CPU_power_up_state)
- Dendy uses the NTSC frame, noise and DMC tables with the Dendy CPU frequency. That produces a frame counter rate near 59.45 Hz. A live region change preserves channel registers, pending DMA and the current countdown. A frame position past the end of the new sequence wraps into that sequence. [NESdev cycle reference chart](https://www.nesdev.org/wiki/Cycle_reference_chart)
- The triangle starts at sequencer step zero (DAC 15), holds its current value when gated, and steps at periods zero and one. Its ultrasonic waveform goes through the nonlinear mixer before resampling. [NESdev APU Triangle](https://www.nesdev.org/wiki/APU_Triangle)
- The resampler corrects fractional box averages with [band-limited DAC steps](../../docs/audio-resampling.md) when downsampling. A 37 Hz high-pass and a 14 kHz low-pass then approximate the console output. [NESdev APU Mixer](https://www.nesdev.org/wiki/APU_Mixer)

## ROM verification

The unit tests exercise single-cycle bus traces. The headless suites also exercise the CPU and bus, including [four DMC waveform checks](../../docs/dmc-tests.md).

- `apu_test/4-jitter`, `5-len_timing`, `6-irq_flag_timing`, and the corresponding 2005 timing tests depend on the CPU register access landing on the documented cycle. `08.irq_timing` additionally checks the CPU's interrupt sampling and instruction boundary. The unit tests observe the APU line and status register directly.
- `apu_reset/4017_timing` and `09.reset_timing` depend on where the CPU starts counting its reset cycles. The integrated emulator must clock the APU during those cycles. Revision-specific cold-start phase and the observed variability of the inhibit latch on reset still need hardware comparison.
- `apu_test/7-dmc_basics`, `8-dmc_rates`, and `dmc_tests` (particularly `latency` and `status_irq`) depend on the halt attempts and the cycle of byte delivery. The tests here exercise real sample lengths, all regional rates, buffer retention, address wrap, and IRQ on terminal fetch. The API models fetches for bytes remaining. Revision-specific aborted and duplicate DMA transactions near sample stop are outside that handshake. A `$4011` direct write coincident with a DAC clock uses the written value. [NESdev DMA bugs](https://www.nesdev.org/wiki/DMA#Bugs)

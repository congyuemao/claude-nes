# Scoring blargg's noise test

`apu_mixer/noise.nes` beeps, plays a test sound and beeps again. The ROM reports
"passed" when it has finished: it cannot hear itself. Its readme tells the
listener what to expect: "noise will fade in and out. There shouldn't be any
noticeable tone when heard through a speaker". The other three mixer tests must
be nearly silent between the beeps, and are measured that way. This one has a
measurement of its own, `audio-noise`, which checks that sentence: no tone, noise,
in, out, in the order and for the time the program prescribes.

## The program

The source comes with the ROM (`source/noise.s`, `source/common/vol_shell.inc`).
The noise channel runs at its shortest period, a new bit every 4 CPU cycles.
Its volume is switched between V and 0 every 896 cycles. That alone would be a
tone of 1789773 / 1792 = 998.8 Hz. The DMC DAC is written at the same moments
(4 cycles later) and stands higher while the noise is off, by the mean level of
the noise. Where both have the same mean, no tone is left.

| Part | Noise | DAC, noise on / off | Length |
|---|---|---|---|
| Beep | - | - | 300 ms, with 300 ms of silence on both sides |
| 1, fading in | volume 15 | 114 / 127 down to 0 / 13 | 115 steps of 60 periods |
| 2, fading out | volume 15, 14, ... 0 | 0 / 13 12 11 10 9 9 8 7 6 5 4 4 3 2 1 0 | 16 steps of 445 periods |
| Beep | - | - | as above |

The loop of part 2 counts 700 down, but the last subtraction before its branch is
that of the high byte. It ends when the counter falls below 256, after 445
rounds. From the end of one beep to the start of the other this makes
600 ms + (6900 + 7120) x 1792 cycles = 14,637.5 ms.

The beep is a square wave of channel 1 at volume 15 with the same period of 1792
cycles. It is the ruler for everything else: a component at 998.8 Hz passes the
same filters and the same volume control as the beep does.

## Independent evidence

- The integers in the program. They are the author's choice of the DAC levels
  that cancel the noise, made for hardware. Nothing in them comes from us.
- The [mixer formulas](https://www.nesdev.org/wiki/APU_Mixer), first published in
  the same author's [APU reference](https://www.nesdev.org/apu_ref.txt) after tests
  on a 1988 NES. Pulses: 95.88 / (8128 / p + 100). The rest:
  159.79 / (1 / (t / 8227 + n / 12241 + d / 22638) + 100).
- The [noise channel](https://www.nesdev.org/wiki/APU_Noise): the rule of the shift
  register, a long sequence of 32,767 bits and short ones of 93 or 31, output high
  while the lowest bit is 0, and the table of periods.
- One recording of a real console, `volume_tests/recordings/nes-001.ogg`, used
  only to see how far a console may be from the formulas ([Sound levels](sound-levels.md)).

The runner checks the PRG CRC32 (6FBCBBDC) to guard against a wrong input.
SHA-256 of the complete iNES file:

```text
47b637cc911dc4416f55891c67976780e0985b6729b339a3f1db277ef6bd4910  noise.nes
```

## What is measured

The program runs twice. The first recording is 48 kHz sound, as the player hears it.

**Order.** The strength at 998.8 Hz, in windows of two periods, finds the beeps:
runs of milliseconds above 75% of the strongest that lasts 20 ms. There must be
exactly two, 300 ms long and 14,637.5 ms apart, each within 5 ms. The windows of all
other measurements follow from the program and the end of the first beep, and stay
15 ms away from their neighbours. The pauses next to the beeps must be silent
(less than half of volume 1).

**Tone.** In five parts of the sweep (23 steps each) and at each volume, a Hann
window is projected on 998.8 Hz and its odd harmonics up to the 13th (12,984 Hz,
the last below the 14 kHz output filter). Noise adds to such a reading by chance.
Its share is known from the density next to each harmonic and is taken off. The
total is divided by that of the beep and expressed as the height of a square wave
in steps of the DAC, at the level the DAC has there.

**Noise.** The density in seven bands of 2 kHz around the harmonics, without the
harmonics, again relative to the beep. With two equally likely levels H apart, a
new one every 4 cycles, heard half of the time, the density is H²/1789773 per Hz.
The harmonics of a square wave of height B have the amplitudes 2B/(πk). So the
height H follows from the ratio alone, for each band, volume and part of the
sweep, and can be compared with the formula.

**Bits.** The second recording has a sample per CPU cycle, as for the
[DMC tests](dmc-tests.md). Undoing the two output filters gives back the level
of the DACs. Every gap filled by the DAC and every burst between two gaps is
found. In each burst the runs of equal levels must be multiples of 4 cycles. The
first 15 bits give the place in the long sequence, all others must follow from it,
and from burst to burst the sequence must have advanced by the time that passed:
the shift register does not stop while the volume is 0. The bursts are counted.
The program has 13,574 of them in 129 steps. The last step of the sweep and
volume 15 only differ in what comes first, so they count as one step and share a
burst.

## Limits

| Quantity | Limit | Result | Formulas alone |
|---|---:|---:|---:|
| Beeps apart, 14,637.5 ms | ±5 ms | 14,637 | |
| Tone, worst of 21 windows | 1.0 DAC step | 0.76 at volume 11 | 0.77 at volume 11 |
| Noise at volume 15 against the beep | ±1.5 dB | -0.02 dB | 0 |
| Each part of the sweep | ±0.6 dB | -0.05 to +0.03 dB | 0 |
| Volume read back from each of 16 steps | ±0.5 | worst 0.25 (14.25 for 14) | 0 |
| Bands around 1, 3, ... 13 kHz | ±1.5 dB | -0.02 to +0.03 dB | 0 |
| Bursts, steps | exact | 13,574 in 129 | |
| Bits not from the long sequence | 0 | 0 of 2.94 million | |

- *Tone.* The DAC has whole steps, so the author could only come within half a
  step of a perfect cancellation, on the author's own console. Another half step
  is an engineering allowance for the difference between that console and the formulas.
  Without anything being wrong, the formulas themselves give 0.70 steps
  at volume 11 (they ask for 9.7 where the program has 9). Together with the two
  spikes of 4 cycles in each period, between the write to the volume and that to
  the DAC, this makes 0.77. The tone without any noise would be 13 steps, and one
  step is 27 dB below the beep. In other words, the noise may be 8% weaker or 2%
  stronger against the DAC than the formulas say. The range is lopsided because
  the author's integers suit a noise about 3% weaker best.
- *Level.* Half of the 3 dB to the next noise period, so that no other period can
  pass. The noise of the recorded console is 1.3 dB weaker against its squares
  than in the formulas, and would just be accepted.
- *Sweep.* Half of the smallest distance between two parts (1.2 dB). The DAC
  attenuates the noise by 6.8 dB at the start and by nothing at the end.
  In the linear approximation of the mixer there is no fading in at all.
- *Volumes.* Each must be nearer to its own number than to its neighbours'. This
  is 0.27 dB between 14 and 15. The random error of a window is about 0.1 dB.
- *Bands.* As for the level.

No limit was fitted to our output, and nothing in it is compared with an earlier
result of this project.

## What must fail

The unit tests contain the program and the console a second time, without the
emulator, the resampler or the ROM. They check that these are refused, and for
the right reason: silence; the beeps alone; no noise; no DAC; DAC levels 25% too
high or too low; the linear mixer; a wrong volume curve whose tone is cancelled
perfectly; two volumes in the wrong order; the short sequence; twice the period;
a sound that ends early or falls silent early; a whine of -54 dBFS in the pauses;
NaN; missing periods, steps or cycles; a shift register that waits during the gaps.
Half or twice the gain must change nothing. With the ROM, eight programs with
changed bytes must fail as well:

```sh
sh scripts/fetch-test-roms.sh
cargo test --locked --release -p nes-headless noise
cargo test --locked --release -p nes-headless noise -- --ignored --nocapture
```

The second command needs `test-roms/ntr/apu_mixer/noise.nes`.

## What a pass does not prove

- That the noise is as loud as on any particular console. The formulas describe
  one NES of 1988 and a second one is known to differ by about 10%. A tone below
  one DAC step may be faintly audible through headphones, as the readme says.
- Anything about the console's filters. The beep cancels them, on purpose. The
  bit-by-bit part assumes the filters of `nes-apu/src/resampler.rs` and needs
  a review when they change.
- The other 15 noise periods, the short sequence (it is only told apart from the
  long one), the envelope, the length counter, PAL, or the state of the shift
  register at power-on.
- Playback: SDL, the browser and the sound card come after the samples measured here.
- It is not a verdict by the test's author. The limits are this project's own.

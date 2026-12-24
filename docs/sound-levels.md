# Sound levels against a real console

Damian Yerrick's `volume_tests` plays 12 tones, three times over, and comes with a
recording of them from a Nintendo Entertainment System (NES-001). The three
passes differ in the resting level of the DMC DAC: 0, 48 and 96. This page says
what the comparison shows, tone by tone, and what it can and cannot decide.

## Method

A tone is loud for at least 150 ms. Its level is the distance between the 5th and
the 95th percentile of its samples, over the middle 60% of its time, divided by
the level of tone 3 of the first pass (one square channel, 50% duty). The console
is measured in the same way. Its 36 levels are in `tests/volume_reference_nes001.txt`.

They were computed again from `recordings/nes-001.ogg` with a separate program
(Python, libsndfile 1.2.2). None differs by more than 0.0004, and the largest
relative difference is 0.05%. The same program puts the recordings of two emulators
of 2008-2009 at mean errors of 9.5% (FCEUX) and 17.0% (Nintendulator), and at
largest errors of 47% and 66%. The fourth recording, of Nestopia, has no silence
between the tones, so this method cannot separate them.

## Result

Error of each tone in percent, at 44.1 kHz:

| Tone | DMC at 0 | DMC at 48 | DMC at 96 |
|---|---:|---:|---:|
| Square, 12.5% | -6.1 | -6.0 | -4.6 |
| Square, 25% | -2.5 | -0.5 | +0.2 |
| Square, 50% | 0 | +1.7 | +2.9 |
| Square, 75% | -1.8 | -0.5 | +2.0 |
| Two squares, 12.5% | -5.0 | -3.4 | -2.5 |
| Two squares, 25% | -1.7 | -0.2 | -0.3 |
| Two squares, 50% | +0.0 | +1.6 | +2.6 |
| Two squares, 75% | -1.5 | +0.1 | +0.4 |
| Triangle | +5.7 | +11.2 | +10.7 |
| Noise, long sequence | +11.0 | +8.5 | +11.5 |
| Noise, short sequence | -0.4 | -15.1 | +11.7 |
| DMC, 30 levels | +9.7 | +7.1 | +7.3 |

The mean is 4.4% (limit 6%). The largest error is the short noise of the second
pass, 17.8% (counted as a ratio, so that too loud and too quiet weigh the same).
Without the short noise it is 11.5% (limit 20%). The suite prints all of this.

## Is something wrong with the mixer?

Triangle, long noise and DMC are all 6-12% louder than on this console. That is
one error, not three:

- The DMC square and channel 1 have the same proportions among their harmonics up to
  15 kHz, within 0.1 dB. The density of the noise is off by the same 1.4 ± 0.7 dB from
  100 Hz to 14 kHz. So it is a matter of level. The filters are not involved.
- Against the square, the amplitude of the DMC tone at 1 kHz is 1.0-1.2 dB too high, that
  of the triangle 0.6-1.0 dB. Triangle, noise and DMC agree better with each other.
- The squares leave the 2A03 on one pin, triangle, noise and DMC on another. Each
  has its own external
  [100 ohm resistor](https://www.nesdev.org/2A03%20technical%20reference.txt), and
  the board mixes the two. The balance of the two groups depends on those parts.

A second console disagrees with the first. The tables of blargg's `apu_mixer` were
made so that the DMC DAC cancels the other channels on the author's NES. With the
[published formulas](https://www.nesdev.org/wiki/APU_Mixer), the DAC steps in
`dmc.nes` are 1.000 ± 0.008 times as high as the square wave they cancel (82 levels),
those in `square.nes` 0.997 ± 0.007 times, and in `triangle.nes` 15 levels of the
triangle equal 41 of the DAC within 0.6%. Making this group 10% quieter would please
one console and leave a tone of 10% on the other. (The author published both the
formulas and the tables, so one may have been derived from the other. The readme
presents the cancellation as something to hear on a NES.)

The mixer therefore stays with the formulas. Two smaller things point the same way
in both sources and are left alone for want of better evidence: the noise is about 3%
too loud against the DMC, and on the console a high DMC level makes the squares up to
3% quieter, which the formulas do not provide for.

The 12.5% squares have the right amplitude at 1 kHz (within 1% in the first pass).
Only their percentiles are 6% low: a narrow pulse shows how sharp the recording is.

## The short noise

In its short mode the shift register repeats 93 bits, or 31. Which ones depends on
its state when the mode is selected. There are 352 different sequences of 93 bits and
one of 31. Measured as above, their levels range from 0.58 to 1.64 times the median, and
the middle 90% of them from 0.86 to 1.28 times. The state on the console was a matter
of chance. An error of 15% on this tone says nothing, and only the average counts it.

## The limit for a single tone

Without the short noise, no tone may be off by more than 20%. The recording cannot
support a narrow limit. It shows one console, a second one differs from it by 10% in the
balance of the two groups, and equal squares differ by up to 3% between its own passes.
Twice the known difference between two consoles is an engineering allowance, not a
measured tolerance. It is there to catch a channel with a wrong weight, which the
mean of 36 tones could hide: a single tone at half its level changes it by 2%.

## Host sample rates

`cargo test --release -p nes-apu rates` plays a square wave of 998.8 Hz and the
long noise at 8, 11.025, 22.05, 44.1, 48, 96, 192, 384 and 768 kHz. At each of them:

- the number of samples is exactly that of the CPU cycles, rounded down;
- pitch agrees within one millionth;
- the harmonics up to the 13th are within 0.05 dB of the mixer formula and the
  design of the two filters. Harmonics above a third of the sample rate are left out;
- up to 26 lines of the noise between 550 Hz and 13.2 kHz are within 0.05 dB of the spectrum
  that a sequence of 32,767 bits must have. This one is known exactly:
  each line has the amplitude √32768 / 32767 times the height of the noise;
- it makes no difference how often the samples are taken.

The 14 kHz filter has no place at 22.05 kHz and below, so treble is stronger
there than at 44.1 kHz: by 0.4 dB at 6 kHz. The step filter cuts everything
above about 0.4 of the sample rate.

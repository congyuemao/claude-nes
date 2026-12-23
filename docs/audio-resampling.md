# Band-limited audio playback

An NTSC triangle at timer zero advances once per CPU cycle and repeats every
32 steps. Its fundamental is 55,930.40 Hz. At 48 kHz the old box integrator
left a 7,930.40 Hz alias. Filtering that PCM at 14 kHz cannot remove a
component that has already folded into the audible band. The same problem
appears at 11,830.40 Hz with 44.1 kHz output. See [APU Triangle](https://www.nesdev.org/wiki/APU_Triangle)
and [APU Mixer](https://www.nesdev.org/wiki/APU_Mixer).

## Signal path

Keep the triangle sequencer, held DAC levels, nonlinear mixer, expansion
audio and CPU clock intact. During downsampling, every change in the mixed
level schedules a band-limited step correction at its fractional position
in the host sample. This works across channels and frequencies. There are
no ROM, register, period or frequency exceptions.

For a unit change at fraction p in the current output bin, the existing
box integrator contributes 1−p now and 1 in subsequent bins. The correction
for output bin j (starting at zero) is

    S(j + 1 − p) − min(j + 1 − p, 1)

where S is the integrated, normalised Blackman-windowed sinc. The correction
is multiplied by the change in level and accumulated before host filtering.
A constant DAC level requires no new step. The table uses a cutoff of 0.41
cycles per host sample, 32 samples of support and 128 fractional intervals
with linear interpolation, including both endpoints. The nominal group
delay of the kernel is 16 samples (0.33 ms at 48 kHz). No samples are added
or removed. Finite support implies a transition band near Nyquist.

The existing 37 Hz high-pass and 14 kHz low-pass run after the correction.
At equal or higher output rates the original integrator remains sufficient
for this signal path. The [four DMC timing tests](dmc-tests.md) capture at
1,789,773 Hz. The playback regressions below use ordinary host rates.

## Reproduce without external ROMs

```sh
cargo test --locked --release -p nes-core --test audio_alias -- --nocapture
cargo test --locked --release -p nes-apu
```

The test generates an NROM in memory, executes real register writes, runs
75 frames and measures the last second of float PCM. It uses a Hann-windowed
projection at the exact predicted frequency and checks broadband RMS as
well. To reproduce the old failure in an unmodified v0.3.0 tree, copy only
`crates/nes-core/tests/audio_alias.rs` into the same directory there and run
the first command with the filter `ultrasonic_triangle` before `--`.

| NTSC output | Measured component | v0.3.0 | Patched |
|---|---:|---:|---:|
| 44.1 kHz | 11,830.40 Hz | −35.88 dBFS | −155.48 dBFS |
| 48 kHz | 7,930.40 Hz | −37.62 dBFS | −139.52 dBFS |
| 96 kHz | 40,069.60 Hz | −42.78 dBFS | −141.04 dBFS |
| 192 kHz | 55,930.40 Hz, in band | −35.81 dBFS | −34.56 dBFS |

These are example Linux measurements. The regression limits are −80 dBFS
for both the fold and steady RMS when the source is above Nyquist. Timer 55
must still play with a peak amplitude between 0.09 and 0.12. At 192 kHz
the original ultrasonic tone must survive. Independent APU tests inject
passband tones and several unrelated out-of-band frequencies. These checks
do not measure speakers or certify subjective sound quality.

## In real games, and the cost

Scripted 25-second recordings of 15 commercial games at 48 kHz, v0.3.0
against this version, looking for a narrow peak at 7,930 Hz in half-second
windows:

| Game | Windows with the whine | Loudest, v0.3.0 | Same window, now |
|---|---:|---:|---:|
| Rockman | 10% | −38.0 dBFS | −86.3 dBFS |
| Rockman 2 | 17% | −37.8 dBFS | −73.5 dBFS |
| Bionic Commando | 7% | −40.5 dBFS | −90.3 dBFS |

The other 12 never showed it. Without the droop of the box average, 8-12 kHz
is about 0.5 dB stronger; below 4 kHz the change is under 0.05 dB. Emulation
with sound runs about 2-6% slower (four games, headless, one Windows PC).

## Quick saves

CNES v4 stores the previous mixed level, all pending corrections and the
filter priming flag. A same-rate restore reproduces the future PCM without
replaying already queued samples. CNES v2/v3 saves load with an empty
correction tail. Players up to v0.3.0 cannot read v4. The desktop player has
four slots, so an older save can be kept. The web player has one quick save
per game, shared by all versions on the site. Battery RAM is unchanged.
A different host sample rate starts a fresh audio interval, as before.

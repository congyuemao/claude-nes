//! Band-limited downsampling followed by the console's analog output filters.
//!
//! Historical calibration (before step correction): the commonly cited NES-001 chain (high-pass 90 Hz + 440 Hz,
//! low-pass 14 kHz, nesdev "APU Mixer") was compared against the hardware recording that
//! ships with tepples' volume_tests (`recordings/nes-001.ogg`). Measuring the relative
//! peak-to-peak level of all 36 test tones, a single 37 Hz high-pass plus the 14 kHz
//! low-pass matches the console best: 4.3% mean error, versus 8.7% for 90 + 440 Hz
//! (the 440 Hz stage made square waves overshoot and pushed DMC tones 33% too loud).

use crate::bandlimit::BandLimit;

/// Layout used in CNES v2/v3, before the step correction was added.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct LegacyAudioHistory {
    output_rate: u32,
    phase: f64,
    area: f64,
    /// High-pass, an unused slot (the removed 440 Hz stage; kept so save
    /// states keep their layout), low-pass.
    delays: [f64; 3],
}

/// In-flight contributions are needed even after the host queue is drained.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct AudioHistory {
    base: LegacyAudioHistory,
    primed: bool,
    band: BandLimit,
}

impl AudioHistory {
    /// A phase outside the interval would never leave the output loop, and one
    /// infinite level would silence the filters for good.
    fn plausible(&self, input_rate: f64) -> bool {
        let base = &self.base;
        let levels = [base.area / input_rate, base.delays[0], base.delays[1], base.delays[2]];
        (0.0..input_rate).contains(&base.phase)
            && levels.iter().all(|level| level.abs() <= 1000.0)
            && self.band.plausible()
    }
}

impl From<LegacyAudioHistory> for AudioHistory {
    fn from(base: LegacyAudioHistory) -> Self {
        Self {
            base,
            primed: true,
            band: BandLimit::default(),
        }
    }
}

/// A mono sample-rate converter. Each input sample holds for one CPU cycle.
pub struct AudioResampler {
    input_rate: f64,
    output_rate: f64,
    // One output interval spans input_rate units. Each input spans output_rate
    // units. Integer rates therefore have exact rational sample counts.
    phase: f64,
    area: f64,
    band: BandLimit,
    high_pass: Filter,
    low_pass: Filter,
    ready: Vec<f32>,
    // The high-pass state is primed from the first sample so the console's power-on DC
    // level (the triangle DAC idles at 15) does not produce a click.
    primed: bool,
    // The current level and for how many cycles it is still to be processed.
    held: f32,
    held_cycles: u32,
}

impl AudioResampler {
    /// Both rates must be positive and finite.
    pub fn new(input_rate_hz: f64, output_rate_hz: u32) -> Self {
        assert!(input_rate_hz.is_finite() && input_rate_hz > 0.0);
        assert!(output_rate_hz > 0);
        let rate = f64::from(output_rate_hz);
        Self {
            input_rate: input_rate_hz,
            output_rate: rate,
            phase: 0.0,
            area: 0.0,
            band: BandLimit::default(),
            high_pass: Filter::new(rate, 37.0, true),
            low_pass: Filter::new(rate, 14_000.0, false),
            ready: Vec::new(),
            primed: false,
            held: 0.0,
            held_cycles: 0,
        }
    }

    /// Everything needed to go on from here. Call `settle` first.
    pub fn history(&self) -> AudioHistory {
        debug_assert_eq!(self.held_cycles, 0);
        AudioHistory {
            base: LegacyAudioHistory {
                output_rate: self.output_rate as u32,
                phase: self.phase,
                area: self.area,
                delays: [self.high_pass.state, 0.0, self.low_pass.state],
            },
            primed: self.primed,
            band: self.band.clone(),
        }
    }

    /// Drop already played/queued samples. At a different host rate, or with
    /// a damaged history, start a new interval.
    pub fn restore_history(&mut self, input_rate: f64, history: Option<AudioHistory>) {
        self.input_rate = input_rate;
        self.held_cycles = 0;
        self.ready.clear();
        let history = history
            .filter(|h| h.base.output_rate == self.output_rate as u32 && h.plausible(input_rate))
            .unwrap_or_default();
        self.primed = history.primed;
        self.band = history.band;
        self.phase = history.base.phase;
        self.area = history.base.area;
        let [high, _, low] = history.base.delays;
        self.high_pass.state = high;
        self.low_pass.state = low;
    }

    /// Change the CPU clock while preserving elapsed audio time and filter history.
    pub fn set_input_rate(&mut self, input_rate_hz: f64) {
        assert!(input_rate_hz.is_finite() && input_rate_hz > 0.0);
        self.settle();
        // PAL/NTSC changes normally stay in the same mode. Crossing the
        // downsampling boundary invalidates the previous input edge.
        if (self.input_rate > self.output_rate) != (input_rate_hz > self.output_rate) {
            self.band = BandLimit::default();
        }
        let scale = input_rate_hz / self.input_rate;
        self.phase *= scale;
        self.area *= scale;
        self.input_rate = input_rate_hz;
    }

    /// The level during one CPU cycle. It rarely changes from one cycle to the
    /// next, so equal ones are only counted here and processed together.
    #[inline]
    pub fn push(&mut self, sample: f32) {
        if sample.to_bits() != self.held.to_bits() {
            self.settle();
            self.held = sample;
        }
        self.held_cycles += 1;
    }

    /// Process the cycles counted so far.
    pub fn settle(&mut self) {
        let cycles = std::mem::take(&mut self.held_cycles);
        if cycles == 0 {
            return;
        }
        // Only the first of them can be an edge. Schedule its correction
        // before reducing the sample rate.
        if self.output_rate < self.input_rate {
            self.band
                .push(f64::from(self.held), self.phase, self.input_rate);
        }
        let area = self.output_rate * f64::from(self.held);
        for _ in 0..cycles {
            if self.phase + self.output_rate >= self.input_rate {
                self.push_box(self.held);
            } else {
                self.phase += self.output_rate;
                self.area += area;
            }
        }
    }

    // The underlying integrator splits a cycle that crosses a bin boundary.
    pub(crate) fn push_box(&mut self, sample: f32) {
        let sample = f64::from(sample);
        let mut span = self.output_rate;
        while self.phase + span >= self.input_rate {
            let used = self.input_rate - self.phase;
            let value = (self.area + used * sample) / self.input_rate;
            let value = value + self.band.next_correction();
            if !self.primed {
                // Steady state of the high-pass for a constant input: output 0.
                self.high_pass.state = -self.high_pass.b0 * value;
                self.primed = true;
            }
            let value = self.low_pass.process(self.high_pass.process(value));
            self.ready.push(value as f32);
            span -= used;
            self.phase = 0.0;
            self.area = 0.0;
        }
        self.phase += span;
        self.area += span * sample;
    }

    /// Append all completed samples, retaining a partially filled output interval.
    pub fn drain(&mut self, out: &mut Vec<f32>) {
        self.settle();
        out.append(&mut self.ready);
    }
}

// Bilinear transform of a one-pole RC stage with a prewarped corner.
struct Filter {
    b0: f64,
    b1: f64,
    feedback: f64,
    state: f64,
}

/// In a silence the state halves every few milliseconds. It would end among the
/// denormal numbers and stay there, where each operation takes a hundred cycles.
/// It stops here instead: far below what a sample can hold, and with its sign, so
/// that not even the sign of a zero in the output depends on this.
const SILENCE: f64 = 1e-200;

impl Filter {
    fn new(rate: f64, cutoff: f64, high_pass: bool) -> Self {
        let k = (std::f64::consts::PI * (cutoff / rate).min(0.499)).tan();
        let gain = 1.0 / (1.0 + k);
        let b0 = if high_pass { gain } else { k * gain };
        Self {
            b0,
            b1: if high_pass { -b0 } else { b0 },
            feedback: (1.0 - k) * gain,
            state: 0.0,
        }
    }

    fn process(&mut self, input: f64) -> f64 {
        let output = self.b0 * input + self.state;
        self.state = self.b1 * input + self.feedback * output;
        if self.state != 0.0 && self.state.abs() < SILENCE {
            self.state = SILENCE.copysign(self.state);
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_silence_does_not_end_in_denormal_numbers() {
        for rate in [44_100, 192_000] {
            let mut resampler = AudioResampler::new(crate::NTSC_CPU_HZ, rate);
            for level in [0.5, 0.0] {
                for _ in 0..7_000_000 {
                    resampler.push(level);
                }
            }
            let mut pcm = Vec::new();
            resampler.drain(&mut pcm);
            assert!(pcm[pcm.len() / 2 + rate as usize..].iter().all(|&s| s == 0.0));
            for filter in [&resampler.high_pass, &resampler.low_pass] {
                assert!(filter.state.is_normal(), "{rate}: {:e}", filter.state);
            }
        }
    }
}

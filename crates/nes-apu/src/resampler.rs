//! Fractional box integration followed by the console's analog output filters.
//!
//! Output filter calibration: the commonly cited NES-001 chain (high-pass 90 Hz + 440 Hz,
//! low-pass 14 kHz, nesdev "APU Mixer") was compared against the hardware recording that
//! ships with tepples' volume_tests (`recordings/nes-001.ogg`). Measuring the relative
//! peak-to-peak level of all 36 test tones, a single 37 Hz high-pass plus the 14 kHz
//! low-pass matches the console best: 4.3% mean error, versus 8.7% for 90 + 440 Hz
//! (the 440 Hz stage made square waves overshoot and pushed DMC tones 33% too loud).

/// Only the uncompleted sample and filter delays affect future samples.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct AudioHistory {
    output_rate: u32,
    phase: f64,
    area: f64,
    delays: [f64; 3],
}

/// A mono sample-rate converter. Each input sample holds for one CPU cycle.
pub struct AudioResampler {
    input_rate: f64,
    output_rate: f64,
    // One output interval spans input_rate units. Each input spans output_rate
    // units. Integer rates therefore have exact rational sample counts.
    phase: f64,
    area: f64,
    filters: [Filter; 3],
    ready: Vec<f32>,
    // The high-pass state is primed from the first sample so the console's power-on DC
    // level (the triangle DAC idles at 15) does not produce a click.
    primed: bool,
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
            filters: [
                Filter::new(rate, 37.0, true),
                Filter::identity(),
                Filter::new(rate, 14_000.0, false),
            ],
            ready: Vec::new(),
            primed: false,
        }
    }

    pub fn history(&self) -> AudioHistory {
        AudioHistory {
            output_rate: self.output_rate as u32,
            phase: self.phase,
            area: self.area,
            delays: self.filters.each_ref().map(|filter| filter.state),
        }
    }

    /// Drop already played/queued samples. At a different host rate, start a new interval.
    pub fn restore_history(&mut self, input_rate: f64, history: Option<AudioHistory>) {
        self.input_rate = input_rate;
        self.ready.clear();
        let history = history.filter(|h| h.output_rate == self.output_rate as u32);
        self.phase = history.as_ref().map_or(0.0, |h| h.phase);
        self.area = history.as_ref().map_or(0.0, |h| h.area);
        self.primed = history.is_some();
        let delays = history.map_or([0.0; 3], |h| h.delays);
        for (filter, delay) in self.filters.iter_mut().zip(delays) {
            filter.state = delay;
        }
    }

    /// Change the CPU clock while preserving elapsed audio time and filter history.
    pub fn set_input_rate(&mut self, input_rate_hz: f64) {
        assert!(input_rate_hz.is_finite() && input_rate_hz > 0.0);
        let scale = input_rate_hz / self.input_rate;
        self.phase *= scale;
        self.area *= scale;
        self.input_rate = input_rate_hz;
    }

    /// Integrate one input. An input crossing a boundary contributes to both bins.
    pub fn push(&mut self, sample: f32) {
        let sample = f64::from(sample);
        let mut span = self.output_rate;
        while self.phase + span >= self.input_rate {
            let used = self.input_rate - self.phase;
            let mut value = (self.area + used * sample) / self.input_rate;
            if !self.primed {
                // Steady state of the high-pass for a constant input: output 0.
                self.filters[0].state = -self.filters[0].b0 * value;
                self.primed = true;
            }
            for filter in &mut self.filters {
                value = filter.process(value);
            }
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

    fn identity() -> Self {
        Self { b0: 1.0, b1: 0.0, feedback: 0.0, state: 0.0 }
    }

    fn process(&mut self, input: f64) -> f64 {
        let output = self.b0 * input + self.state;
        self.state = self.b1 * input + self.feedback * output;
        output
    }
}

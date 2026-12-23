//! Band-limited steps for a piecewise-constant DAC signal. Each change adds
//! a finite correction to the box averages. Constant levels cost no convolution.
use std::sync::OnceLock;

const TAPS: usize = 32;
const PHASES: usize = 128;
const CUTOFF: f64 = 0.41; // cycles per output sample

type Row = [f64; TAPS];

fn table() -> &'static [Row] {
    static TABLE: OnceLock<Vec<Row>> = OnceLock::new();
    TABLE.get_or_init(|| {
        // Integrate a Blackman-windowed sinc on a fine grid. Normalise the
        // integral so that the delayed step settles to exactly one.
        let n = TAPS * PHASES;
        let mut step = Vec::with_capacity(n + 1);
        step.push(0.0);
        let mut sum = 0.0;
        for i in 0..n {
            let u = (i as f64 + 0.5) / n as f64;
            let x = std::f64::consts::TAU * CUTOFF * TAPS as f64 * (u - 0.5);
            let a = std::f64::consts::TAU * u;
            let window = 0.42 - 0.5 * a.cos() + 0.08 * (2.0 * a).cos();
            sum += window * x.sin() / x;
            step.push(sum);
        }
        // A transition at phase p contributes 1-p to the current box
        // and one to every later box. Replace that with the filtered step.
        (0..=PHASES)
            .map(|p| {
                std::array::from_fn(|j| {
                    let t = (j + 1) * PHASES - p;
                    step[t] / sum - (t as f64 / PHASES as f64).min(1.0)
                })
            })
            .collect()
    })
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct BandLimit {
    previous: Option<f64>,
    pending: Row,
}

impl BandLimit {
    pub fn plausible(&self) -> bool {
        self.previous.iter().chain(&self.pending).all(|level| level.abs() <= 1000.0)
    }

    #[inline]
    pub fn push(&mut self, sample: f64, phase: f64, input_rate: f64) {
        let Some(prev) = self.previous.replace(sample) else {
            return;
        };
        if sample == prev {
            return;
        }
        let x = phase * PHASES as f64 / input_rate;
        let index = (x as usize).min(PHASES - 1);
        let fraction = x - index as f64;
        let rows = table();
        let (a, b) = (&rows[index], &rows[index + 1]);
        let delta = sample - prev;
        for i in 0..TAPS {
            self.pending[i] += delta * (a[i] + fraction * (b[i] - a[i]));
        }
    }

    #[inline]
    pub fn next_correction(&mut self) -> f64 {
        let out = self.pending[0];
        self.pending.copy_within(1.., 0);
        self.pending[TAPS - 1] = 0.0;
        out
    }
}
